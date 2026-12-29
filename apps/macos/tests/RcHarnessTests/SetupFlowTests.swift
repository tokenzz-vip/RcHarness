import XCTest
@testable import RcHarness

@MainActor
final class SetupFlowTests: XCTestCase {
    private var defaults: UserDefaults!
    private var suite: String!
    private let ready = SetupReadiness(permissions: true, remote: true, audio: true)

    override func setUp() async throws {
        suite = "RcHarness.SetupFlowTests." + UUID().uuidString
        defaults = UserDefaults(suiteName: suite)!
    }

    override func tearDown() async throws { defaults.removePersistentDomain(forName: suite) }

    private func reach(_ step: SetupStep, flow: SetupFlow) {
        flow.present()
        while flow.step.index < step.index {
            _ = flow.consumes(.dpadUp, pressed: true)
            flow.toolConfigured = true
            if flow.step == .test {
                flow.observeVoice(.started)
                flow.observeSamples(20)
                flow.observeVoice(.ended)
                flow.transcriptConfirmed = true
            }
            let before = flow.step
            flow.advance(ready)
            if before == flow.step { XCTFail("Cannot advance from \(before)"); return }
        }
    }

    func testFirstLaunchPausesAndResumesWithoutCompleting() {
        let flow = SetupFlow(defaults: defaults)
        XCTAssertFalse(flow.isPresented)
        flow.startIfNeeded()
        XCTAssertTrue(flow.isPresented)
        flow.advance(ready)
        XCTAssertEqual(flow.step, .permissions)
        flow.pause()
        XCTAssertFalse(flow.isPresented)
        XCTAssertFalse(flow.completed)
        let restored = SetupFlow(defaults: defaults)
        restored.startIfNeeded()
        XCTAssertTrue(restored.isPresented)
        XCTAssertEqual(restored.step, .permissions)
    }

    func testNavigationRechecksPermissionsConnectionsAndFreshButtonInput() {
        let flow = SetupFlow(defaults: defaults)
        reach(.permissions, flow: flow)
        flow.advance(SetupReadiness())
        XCTAssertEqual(flow.step, .permissions)
        flow.advance(ready)
        XCTAssertEqual(flow.step, .remote)
        XCTAssertFalse(flow.canContinue(ready))
        XCTAssertTrue(flow.consumes(.options, pressed: true))
        XCTAssertTrue(flow.testedInputs.isEmpty)
        XCTAssertTrue(flow.consumes(.dpadUp, pressed: false))
        XCTAssertTrue(flow.testedInputs.isEmpty)
        XCTAssertTrue(flow.consumes(.dpadUp, pressed: true))
        XCTAssertFalse(flow.canContinue(SetupReadiness(permissions: true, remote: false, audio: true)))
        XCTAssertTrue(flow.canContinue(ready))
    }

    func testOnlyVoiceTrialRoutesVoiceInputAndAllOrdinaryActionsStayMuted() {
        let flow = SetupFlow(defaults: defaults)
        XCTAssertFalse(flow.consumes(.home, pressed: true))
        reach(.test, flow: flow)
        for input in ControllerInput.allCases {
            XCTAssertEqual(flow.consumes(input, pressed: true), input != .options)
            XCTAssertEqual(flow.consumes(input, pressed: false), input != .options)
        }
        XCTAssertTrue(flow.allowsVoiceCapture)
        flow.goBack(to: .voice)
        XCTAssertFalse(flow.allowsVoiceCapture)
        XCTAssertTrue(flow.consumes(.options, pressed: true))
        flow.pause()
        XCTAssertFalse(flow.consumes(.home, pressed: true))
        XCTAssertTrue(flow.allowsVoiceCapture)
    }

    func testVoiceTrialNeedsOneCompleteFreshAudioSessionAndUserConfirmation() {
        let flow = SetupFlow(defaults: defaults)
        reach(.test, flow: flow)
        flow.observeSamples(100)
        flow.observeVoice(.ended)
        XCTAssertFalse(flow.voiceTestSucceeded)
        flow.observeVoice(.started)
        flow.observeVoice(.ended)
        XCTAssertFalse(flow.voiceTestSucceeded)
        flow.observeVoice(.started)
        flow.observeSamples(100)
        flow.observeVoice(.cancelled)
        XCTAssertFalse(flow.voiceTestSucceeded)
        flow.observeVoice(.started)
        flow.observeSamples(100)
        flow.observeVoice(.ended)
        XCTAssertTrue(flow.voiceTestSucceeded)
        XCTAssertFalse(flow.canContinue(ready))
        flow.transcriptConfirmed = true
        XCTAssertTrue(flow.canContinue(ready))
        flow.observeVoice(.started)
        XCTAssertFalse(flow.transcriptConfirmed)
        XCTAssertFalse(flow.voiceTestSucceeded)
    }

    func testCompletionPersistsAndRerunningDoesNotClearConfigurationOrCompletion() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let backup = model.configurationBackup()
        reach(.complete, flow: model.setup)
        model.setup.advance(SetupReadiness())
        XCTAssertFalse(model.setup.completed)
        model.setup.advance(ready)
        XCTAssertTrue(model.setup.completed)
        XCTAssertFalse(model.setup.isPresented)
        let restored = SetupFlow(defaults: defaults)
        restored.startIfNeeded()
        XCTAssertFalse(restored.isPresented)
        restored.present()
        XCTAssertEqual(restored.step, .welcome)
        restored.pause()
        XCTAssertTrue(SetupFlow(defaults: defaults).completed)
        XCTAssertEqual(model.configurationBackup(), backup)
    }

    func testResumingLateStepRequiresNewHardwareEvidenceAndToolConfirmation() {
        let flow = SetupFlow(defaults: defaults)
        reach(.test, flow: flow)
        // Simulate termination without an orderly pause.
        let relaunched = SetupFlow(defaults: defaults)
        relaunched.startIfNeeded()
        XCTAssertEqual(relaunched.step, .remote)
        XCTAssertTrue(relaunched.testedInputs.isEmpty)
        XCTAssertFalse(relaunched.toolConfigured)
        XCTAssertFalse(relaunched.voiceTestSucceeded)
        flow.pause()
        flow.present()
        XCTAssertEqual(flow.step, .remote)
        XCTAssertTrue(flow.testedInputs.isEmpty)
    }

    func testEveryRoutingTransitionReleasesActionsAndGoingBackClearsTrial() {
        let flow = SetupFlow(defaults: defaults)
        var resets = 0
        flow.onRoutingChange = { resets += 1 }
        reach(.complete, flow: flow)
        XCTAssertEqual(resets, SetupStep.allCases.count)
        XCTAssertTrue(flow.voiceTestSucceeded)
        flow.goBack(to: .test)
        XCTAssertFalse(flow.voiceTestSucceeded)
        XCTAssertFalse(flow.transcriptConfirmed)
        XCTAssertEqual(resets, SetupStep.allCases.count + 1)
        flow.goBack(to: .complete)
        XCTAssertEqual(flow.step, .test)
        flow.pause()
        XCTAssertEqual(resets, SetupStep.allCases.count + 2)
    }

    func testCancellingRuntimeAfterAdvancingDoesNotInvalidateCompletedTrial() {
        let flow = SetupFlow(defaults: defaults)
        flow.onRoutingChange = { flow.observeVoice(.cancelled) }
        reach(.complete, flow: flow)
        XCTAssertTrue(flow.voiceTestSucceeded)
        XCTAssertTrue(flow.transcriptConfirmed)
        flow.advance(ready)
        XCTAssertTrue(flow.completed)
    }

    func testConnectionAndConfigurationChangesInvalidateEvidenceWithoutDependingOnTheView() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        reach(.complete, flow: model.setup)
        model.isConnected = true
        model.isConnected = false
        XCTAssertEqual(model.setup.step, .remote)
        XCTAssertTrue(model.setup.testedInputs.isEmpty)
        XCTAssertFalse(model.setup.voiceTestSucceeded)
        XCTAssertFalse(model.setup.toolConfigured)

        model.isConnected = true
        reach(.test, flow: model.setup)
        model.setup.observeVoice(.started)
        model.setup.observeSamples(100)
        model.setup.observeVoice(.ended)
        model.setup.transcriptConfirmed = true
        XCTAssertTrue(model.setup.voiceTestSucceeded)
        model.outputUID = "different-receiver"
        XCTAssertFalse(model.setup.voiceTestSucceeded)
        XCTAssertFalse(model.setup.transcriptConfirmed)

        model.setup.observeVoice(.started)
        model.setup.observeSamples(100)
        model.setup.observeVoice(.ended)
        model.microphoneGranted = false
        XCTAssertFalse(model.setup.voiceTestSucceeded)
    }

    func testDashboardIsIndependentOfHostPermissionsAndDevicesBeforeMonitoringStarts() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertFalse(model.inputGranted)
        XCTAssertFalse(model.accessibilityGranted)
        XCTAssertFalse(model.microphoneGranted)
        XCTAssertFalse(model.bluetoothGranted)
        XCTAssertFalse(model.loginEnabled)
        XCTAssertTrue(model.outputDevices.isEmpty)

        let receiver = RemoteAudioDevice(id: "fixture", name: "Test receiver")
        model.outputDevices = [receiver]
        NotificationCenter.default.post(name: .rcHarnessAudioDevicesChanged, object: nil)
        XCTAssertEqual(model.outputDevices, [receiver])
    }

    func testReadinessValidatesSelectedReceiverAndDriverUpdates() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.bluetoothGranted = true
        model.inputGranted = true
        model.accessibilityGranted = true
        model.microphoneGranted = true
        model.isConnected = true
        model.voiceReady = true
        model.outputUID = RemoteMicrophoneOutput.deviceUID
        model.outputDevices = [RemoteAudioDevice(id: model.outputUID, name: "Test receiver")]
        model.microphoneInstalled = true
        model.microphoneUpdateAvailable = false
        XCTAssertTrue(model.setupReadiness.ready)
        model.microphoneUpdateAvailable = true
        XCTAssertFalse(model.setupReadiness.audio)
        model.outputUID = "another-loopback"
        XCTAssertFalse(model.setupReadiness.audio)
        model.outputDevices = [RemoteAudioDevice(id: model.outputUID, name: "Other receiver")]
        XCTAssertTrue(model.setupReadiness.audio)
        model.microphoneOperationInProgress = true
        XCTAssertFalse(model.setupReadiness.audio)
        model.microphoneOperationInProgress = false
        model.audioOutputState = .failed("Test output failure")
        XCTAssertTrue(model.setupReadiness.audio, "Keep the audio setup reachable so the output can be retried")
        XCTAssertFalse(model.setupReadiness.outputHealthy)
        model.microphoneGranted = false
        XCTAssertFalse(model.setupReadiness.permissions)
    }

    func testHostMicrophoneModeDoesNotRequireRcHarnessPermissionVoiceOrLoopback() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.useRemoteMicrophone = false
        model.bluetoothGranted = true
        model.inputGranted = true
        model.accessibilityGranted = true
        model.microphoneGranted = false
        model.isConnected = true
        model.voiceReady = false
        model.outputUID = "missing-loopback"
        model.outputDevices = []

        XCTAssertTrue(model.setupReadiness.permissions)
        XCTAssertTrue(model.setupReadiness.remote)
        XCTAssertTrue(model.setupReadiness.audio)
    }

    func testG10SetupRequiresConnectionAndConfirmedTapTrialWithRemoteAudio() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: RemoteProfiles.g10sProBT)
        let flow = model.setup
        XCTAssertEqual(flow.steps, SetupStep.allCases)
        XCTAssertEqual(model.voiceMode, .tap)
        XCTAssertTrue(model.useRemoteMicrophone)
        XCTAssertTrue(flow.allowsVoiceCapture)
        flow.present()
        XCTAssertFalse(flow.allowsVoiceCapture)
        flow.advance(model.setupReadiness)
        model.inputGranted = true
        model.accessibilityGranted = true
        XCTAssertFalse(flow.canContinue(model.setupReadiness))
        model.bluetoothGranted = true
        XCTAssertFalse(flow.canContinue(model.setupReadiness))
        model.microphoneGranted = true
        flow.advance(model.setupReadiness)
        XCTAssertEqual(flow.step, .remote)

        model.setConnected(true)
        XCTAssertTrue(flow.consumes(.options, pressed: true))
        XCTAssertTrue(flow.testedInputs.isEmpty)
        XCTAssertTrue(flow.consumes(.dpadUp, pressed: true))
        XCTAssertFalse(flow.canContinue(model.setupReadiness))
        model.setConnected(false)
        model.setConnected(true)
        model.voiceReady = true
        XCTAssertFalse(flow.canContinue(model.setupReadiness))
        XCTAssertTrue(flow.consumes(.dpadUp, pressed: true))
        flow.advance(model.setupReadiness)
        XCTAssertEqual(flow.step, .audio)
        XCTAssertFalse(flow.canContinue(model.setupReadiness))
        model.outputUID = "loopback"
        model.outputDevices = [RemoteAudioDevice(id: model.outputUID, name: "Test receiver")]
        flow.advance(model.setupReadiness)
        XCTAssertEqual(flow.step, .voice)
        XCTAssertFalse(flow.canContinue(model.setupReadiness))
        flow.toolConfigured = true
        flow.advance(model.setupReadiness)
        XCTAssertEqual(flow.step, .test)
        XCTAssertTrue(flow.allowsVoiceCapture)
        XCTAssertFalse(flow.consumes(.options, pressed: true))
        flow.observeVoice(.started)
        flow.observeVoice(.ended)
        XCTAssertFalse(flow.voiceTestSucceeded)
        flow.observeVoice(.started)
        flow.observeSamples(160)
        flow.observeVoice(.ended)
        XCTAssertTrue(flow.voiceTestSucceeded)
        XCTAssertFalse(flow.canContinue(model.setupReadiness))
        flow.transcriptConfirmed = true
        flow.advance(model.setupReadiness)
        XCTAssertEqual(flow.step, .complete)
        XCTAssertEqual(flow.previousStep, .test)
        flow.advance(model.setupReadiness)
        XCTAssertFalse(flow.isPresented)
        XCTAssertTrue(flow.allowsVoiceCapture)
        XCTAssertTrue(SetupFlow(defaults: defaults).completed)
    }

    func testG10SetupRejectsHoldWithoutInvalidatingTapTrial() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: RemoteProfiles.g10sProBT)
        let flow = model.setup
        reach(.complete, flow: flow)
        XCTAssertEqual(flow.steps, SetupStep.allCases)
        XCTAssertFalse(model.remoteProfile.supportsVoiceHold)
        model.voiceMode = .hold
        XCTAssertEqual(model.voiceMode, .tap)
        XCTAssertTrue(flow.toolConfigured)
        XCTAssertTrue(flow.voiceTestSucceeded)
        XCTAssertTrue(flow.transcriptConfirmed)
    }

    func testG10DisconnectAfterButtonCheckRequiresANewPressBeforeVoiceSetup() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: RemoteProfiles.g10sProBT)
        let flow = model.setup
        model.inputGranted = true
        model.accessibilityGranted = true
        model.bluetoothGranted = true
        model.microphoneGranted = true
        model.outputUID = "loopback"
        model.outputDevices = [RemoteAudioDevice(id: model.outputUID, name: "Test receiver")]
        model.setConnected(true)
        model.voiceReady = true

        for step in [SetupStep.audio, .voice, .test, .complete] {
            reach(step, flow: flow)
            model.setConnected(false)
            XCTAssertEqual(flow.step, .remote)
            XCTAssertFalse(flow.allowsVoiceCapture)
            XCTAssertFalse(flow.toolConfigured)
            XCTAssertFalse(flow.transcriptConfirmed)
            XCTAssertFalse(flow.voiceTestSucceeded)

            // The BLE voice link can stay ready while the HID interface reconnects.
            model.setConnected(true)
            XCTAssertTrue(model.setupReadiness.ready)
            XCTAssertTrue(flow.consumes(.options, pressed: true))
            XCTAssertTrue(flow.consumes(.dpadUp, pressed: false))
            XCTAssertFalse(flow.canContinue(model.setupReadiness))
            XCTAssertTrue(flow.consumes(.dpadUp, pressed: true))
            flow.advance(model.setupReadiness)
            XCTAssertEqual(flow.step, .audio)
        }
    }

    func testG10HostMicrophoneTrialNeedsOnlyButtonConnectionAndShortcutSession() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: RemoteProfiles.g10sProBT)
        let flow = model.setup
        flow.present()
        flow.advance(model.setupReadiness)
        model.inputGranted = true
        model.accessibilityGranted = true
        model.useRemoteMicrophone = false
        XCTAssertEqual(model.voiceMode, .tap)
        flow.advance(model.setupReadiness)
        XCTAssertEqual(flow.step, .remote)
        model.setConnected(true)
        XCTAssertTrue(flow.consumes(.dpadRight, pressed: true))
        flow.advance(model.setupReadiness)
        XCTAssertEqual(flow.step, .audio)
        flow.advance(model.setupReadiness)
        XCTAssertEqual(flow.step, .voice)
        flow.toolConfigured = true
        flow.advance(model.setupReadiness)
        XCTAssertEqual(flow.step, .test)
        flow.observeVoice(.started)
        flow.observeVoice(.ended)
        // Returning from the dictation app refreshes both optional permissions.
        model.bluetoothGranted = false
        model.microphoneGranted = false
        XCTAssertTrue(flow.voiceTestSucceeded)
        flow.transcriptConfirmed = true
        flow.advance(model.setupReadiness)
        XCTAssertEqual(flow.step, .complete)
        flow.advance(model.setupReadiness)
        XCTAssertTrue(flow.completed)
    }

    func testSwitchingVoiceProfilesKeepsAllStepsAndRequiresANewConnectionCheck() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        for profile in [RemoteProfiles.g10sProBT, RemoteProfiles.googleG9N9N] {
            reach(.test, flow: model.setup)
            model.selectRemoteProfile(profile.id)
            XCTAssertEqual(model.setup.steps, SetupStep.allCases)
            XCTAssertEqual(model.setup.step, .remote)
            XCTAssertTrue(model.setup.testedInputs.isEmpty)
            XCTAssertFalse(model.setup.toolConfigured)
            XCTAssertFalse(model.setup.allowsVoiceCapture)
            XCTAssertFalse(model.setup.canContinue(ready))
        }
    }
}
