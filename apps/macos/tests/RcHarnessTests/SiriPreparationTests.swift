import XCTest
@testable import RcHarness

@MainActor
final class SiriPreparationTests: XCTestCase {
    private let suite = "RcHarness.SiriPreparationTests." + UUID().uuidString
    private var defaults: UserDefaults!
    private let profile = RemoteProfiles.siriRemote4

    override func setUp() async throws {
        defaults = UserDefaults(suiteName: suite)!
    }

    override func tearDown() async throws {
        defaults.removePersistentDomain(forName: suite)
    }

    private func connected(service: SiriServiceRegistration.State = .enabled) -> RemoteDashboardModel {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: profile)
        model.siriService = SiriServiceRegistration(readState: { service }, register: { _ in XCTFail() },
                                                    inspect: { nil }, recoveryPending: { false })
        model.siriService.refresh()
        model.setConnected(true)
        model.inputGranted = true
        model.accessibilityGranted = true
        model.microphoneGranted = true
        return model
    }

    private func installationModel(readState: @escaping () -> SiriServiceRegistration.State,
                                   register: @escaping (Bool) throws -> Void,
                                   inspect: @escaping () -> SiriServiceRegistration.Conflict? = { nil },
                                   address: @escaping () -> String = { "01:23:45:67:89:AB" }) -> RemoteDashboardModel {
        let model = connected(service: .absent)
        let product = profile.productID!
        model.page = .connection
        model.siriService = SiriServiceRegistration(readState: readState, register: register, inspect: inspect,
            sources: { [SiriRemoteSource(productID: product, physicalID: "remote", address: address())] },
            recoveryPending: { false }, schedule: TestClock().schedule)
        model.siriService.refresh()
        return model
    }

    func testInstallationStartsOneSession() {
        var state = SiriServiceRegistration.State.absent
        var installs = 0
        var activations = 0
        let model = installationModel(readState: { state }, register: { install in
            XCTAssertTrue(install)
            installs += 1
            state = .enabled
        })
        model.onSiriLiveEnable = { activations += 1 }
        model.confirmSiriActivation(install: false)
        XCTAssertEqual(installs, 0)
        XCTAssertEqual(activations, 0)
        model.confirmSiriActivation(install: true)
        XCTAssertEqual(activations, 1)
        XCTAssertFalse(model.siriService.awaitingApproval)
        model.continueSiriInstallation()
        XCTAssertEqual(installs, 1)
        XCTAssertEqual(activations, 1)
    }

    func testInstalledServiceStartsOnlyOnExplicitActivation() {
        let model = installationModel(readState: { .enabled }, register: { _ in XCTFail() })
        var activations = 0
        model.onSiriLiveEnable = { activations += 1 }
        model.continueSiriInstallation()
        XCTAssertEqual(activations, 0)
        model.confirmSiriActivation(install: false)
        model.continueSiriInstallation()
        XCTAssertEqual(activations, 1)
    }

    func testPendingRegistrationContinuesOnceAfterApprovalEvenWhenRegisterThrowsEPERM() {
        for refreshFirst in [false, true] {
            var state = SiriServiceRegistration.State.absent
            var activations = 0
            let model = installationModel(readState: { state }, register: { _ in
                state = .pending
                throw NSError(domain: NSPOSIXErrorDomain, code: Int(EPERM))
            })
            model.onSiriLiveEnable = { activations += 1 }
            model.confirmSiriActivation(install: true)
            model.continueSiriInstallation()
            XCTAssertTrue(model.siriService.awaitingApproval)
            XCTAssertEqual(activations, 0)
            state = .enabled
            if refreshFirst { model.siriService.refresh() }
            XCTAssertEqual(activations, 0)
            model.continueSiriInstallation()
            model.continueSiriInstallation()
            XCTAssertEqual(activations, 1)
            XCTAssertFalse(model.siriService.awaitingApproval)
        }
    }

    func testPendingInstallationCannotBeReusedAfterCancellationOrChangedConditions() {
        enum Change: CaseIterable { case cancel, leavePage, remove, disconnect, profile, permission, replacement, conflict }
        for change in Change.allCases {
            var state = SiriServiceRegistration.State.absent
            var address = "01:23:45:67:89:AB"
            var conflict: SiriServiceRegistration.Conflict?
            let model = installationModel(readState: { state }, register: { state = $0 ? .pending : .absent },
                                          inspect: { conflict }, address: { address })
            model.onSiriLiveEnable = { XCTFail("Unexpected activation after \(change)") }
            model.confirmSiriActivation(install: true)
            XCTAssertTrue(model.siriService.awaitingApproval)
            switch change {
            case .cancel: model.siriService.cancelInstallation()
            case .leavePage: model.page = .mapping
            case .remove: model.removeSiriService()
            case .disconnect: model.setConnected(false)
            case .profile: model.selectRemoteProfile(RemoteProfiles.siriRemote3.id)
            case .permission: model.microphoneGranted = false
            case .replacement: address = "01:23:45:67:89:CD"
            case .conflict: conflict = .init(message: "文件跟踪已开启")
            }
            state = .enabled
            model.continueSiriInstallation()
            XCTAssertFalse(model.siriService.awaitingApproval, "\(change)")
            model.selectRemoteProfile(profile.id)
            model.setConnected(true)
            model.microphoneGranted = true
            address = "01:23:45:67:89:AB"
            conflict = nil
            model.continueSiriInstallation()
        }
    }

    func testInstallRequiresReadinessAndOnlyTheConfirmedSessionEnablesAudio() {
        var state = SiriServiceRegistration.State.absent
        let model = installationModel(readState: { state }, register: { _ in state = .enabled })
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: TestClock().schedule)
        voice.onStatus = { [weak model] in model?.setSiriMicrophoneStatus($0) }
        model.onSiriLiveEnable = { [weak model] in
            guard let model else { return }
            voice.enableLive(for: model.remoteProfile)
        }
        model.microphoneGranted = false
        model.confirmSiriActivation(install: true)
        XCTAssertEqual(state, .absent)
        model.microphoneGranted = true
        model.confirmSiriActivation(install: true)
        XCTAssertEqual(state, .enabled)
        XCTAssertTrue(model.siriMicrophoneAuthorizing)
        XCTAssertFalse(model.voiceReady)
        transport.live?(.authorizationCancelled)
        model.continueSiriInstallation()
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertFalse(model.voiceReady)

        model.confirmSiriActivation(install: false)
        transport.live?(.ready)
        XCTAssertEqual(model.siriMicrophoneStatus, .liveReady)
        XCTAssertTrue(model.voiceReady)
        XCTAssertEqual(transport.opens, 0)
    }

    func testFailedInstallationDoesNotAuthorizeALaterRegistration() {
        var state = SiriServiceRegistration.State.absent
        let model = installationModel(readState: { state }, register: { _ in
            throw NSError(domain: NSPOSIXErrorDomain, code: Int(EPERM))
        })
        model.onSiriLiveEnable = { XCTFail("Failed registration cannot start a session") }
        model.confirmSiriActivation(install: true)
        XCTAssertFalse(model.siriService.awaitingApproval)
        XCTAssertFalse(model.siriService.result.isEmpty)
        state = .enabled
        model.continueSiriInstallation()
    }

    func testNewSessionAlwaysRequiresExplicitActivation() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let model = connected()
        voice.onStatus = { [weak model] in model?.setSiriMicrophoneStatus($0) }
        model.resumePausedSiriMicrophone(using: voice)
        XCTAssertFalse(voice.enabled)
        XCTAssertEqual(transport.livePreparations, 0)
        XCTAssertTrue(model.canEnableSiriLive)

        voice.enableLive(for: profile)
        transport.live?(.ready)
        XCTAssertTrue(model.voiceReady)
        XCTAssertFalse(model.canEnableSiriLive)
        voice.disable()
        model.setConnected(false)
        model.setConnected(true)
        model.resumePausedSiriMicrophone(using: voice)
        XCTAssertFalse(model.voiceReady)
        XCTAssertTrue(model.canEnableSiriLive)
        let restarted = connected()
        restarted.resumePausedSiriMicrophone(using: voice)
        XCTAssertEqual(restarted.siriMicrophoneStatus, .disabled)
        XCTAssertFalse(voice.enabled)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.opens, 0)
    }

    func testSwitchingProfilesReusesOneSessionWhenCaptureConditionsReturn() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let model = connected()
        let other = RemoteProfiles.siriRemote3
        model.siriService = SiriServiceRegistration(readState: { .enabled }, register: { _ in XCTFail() },
                                                     recoveryPending: { false }, schedule: clock.schedule)
        voice.onStatus = { [weak model] in model?.setSiriMicrophoneStatus($0) }
        voice.onPausedProfileChange = { [weak model] in model?.pausedSiriProfile = $0 }
        voice.onFailure = { XCTFail($0) }
        var connectedOnSelection = true
        model.onRemoteProfileChange = { [weak model] _ in
            guard let model else { return }
            voice.leaveProfile()
            model.setConnected(connectedOnSelection)
            model.resumePausedSiriMicrophone(using: voice)
        }
        voice.enableLive(for: profile)
        transport.live?(.ready)
        model.selectRemoteProfile(other.id)
        XCTAssertNil(model.pausedSiriProfile)
        XCTAssertTrue(model.voiceReady)
        XCTAssertEqual(model.siriMicrophoneStatus, .liveReady)
        XCTAssertFalse(model.canEnableSiriLive)
        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        clock.advance(3 * 60 * 60)
        XCTAssertEqual(model.pausedSiriProfile, other)
        XCTAssertFalse(voice.enabled)
        connectedOnSelection = false
        model.selectRemoteProfile(profile.id)
        clock.advance(3 * 60 * 60)
        XCTAssertEqual(model.pausedSiriProfile, other)
        XCTAssertFalse(model.voiceReady)
        connectedOnSelection = true
        model.setConnected(true)
        model.resumePausedSiriMicrophone(using: voice)
        XCTAssertEqual(model.siriMicrophoneStatus, .liveReady)
        XCTAssertTrue(model.voiceReady)
        XCTAssertNil(model.pausedSiriProfile)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.revocations, 0)
        XCTAssertEqual(transport.opens, 0)

        model.selectRemoteProfile(other.id)
        model.microphoneGranted = false
        model.selectRemoteProfile(profile.id)
        XCTAssertEqual(model.pausedSiriProfile, other)
        XCTAssertFalse(model.voiceReady)
        XCTAssertEqual(transport.revocations, 0)
        model.microphoneGranted = true
        model.resumePausedSiriMicrophone(using: voice)
        XCTAssertNil(model.pausedSiriProfile)
        XCTAssertFalse(model.canEnableSiriLive)
        XCTAssertTrue(model.voiceReady)
        XCTAssertEqual(transport.revocations, 0)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.opens, 0)
    }

    func testFailedOrCancelledSessionWaitsForRestorationAndRechecksWithoutReauthorizing() {
        for status in [SiriMicrophoneStatus.cancelled, .authorizationFailed("failed"), .audioFailed("lost")] {
            let model = connected()
            let clock = TestClock()
            var pending = true
            var checks = 0
            model.siriService = SiriServiceRegistration(readState: { .enabled }, inspect: {
                checks += 1
                return nil
            }, recoveryPending: { pending }, schedule: clock.schedule)
            model.siriService.refresh()
            model.onSiriLiveEnable = { XCTFail("Automatic activation") }
            model.setSiriMicrophoneStatus(status == .audioFailed("lost") ? .liveReady : .waitingForService)
            model.setSiriMicrophoneStatus(status)
            clock.advance(1)
            XCTAssertFalse(model.canEnableSiriLive)
            XCTAssertEqual(checks, 0)
            pending = false
            clock.advance(0.25)
            XCTAssertTrue(model.canEnableSiriLive)
            XCTAssertEqual(checks, 1)
        }
    }

    func testManualEnableWaitsForServiceRestoration() {
        let clock = TestClock()
        let model = connected()
        var restoring = true
        var activations = 0
        model.onSiriLiveEnable = { activations += 1 }
        model.siriService = SiriServiceRegistration(readState: { .enabled }, inspect: { nil },
                                                    recoveryPending: { restoring }, schedule: clock.schedule)
        model.siriService.refresh()
        model.siriService.waitForLiveRestore()
        clock.advance(1)
        XCTAssertFalse(model.canEnableSiriLive)
        restoring = false
        clock.advance(0.25)
        XCTAssertTrue(model.canEnableSiriLive)
        XCTAssertFalse(model.voiceReady)
        restoring = true
        model.siriService.waitForLiveRestore()
        clock.advance(3)
        XCTAssertFalse(model.siriService.restoring)
        XCTAssertFalse(model.canEnableSiriLive)
        XCTAssertNotNil(model.siriService.conflict)
        XCTAssertNil(model.siriService.conflict?.clearable)
        XCTAssertEqual(SiriMicrophoneAction.primary(status: model.siriMicrophoneStatus, service: model.siriService.status,
                                                     conflict: model.siriService.conflict != nil), .recheck)
        model.siriService.reset()
        model.siriService.checkConfiguration()
        model.confirmSiriActivation(install: false)
        XCTAssertFalse(model.canEnableSiriLive)
        XCTAssertEqual(activations, 0)
        restoring = false
        model.siriService.checkConfiguration()
        XCTAssertNil(model.siriService.conflict)
        XCTAssertTrue(model.canEnableSiriLive)
        XCTAssertFalse(model.voiceReady)
        XCTAssertEqual(activations, 0)
        model.confirmSiriActivation(install: false)
        XCTAssertEqual(activations, 1)
    }

    func testManualRecheckResumesDeferredRecoveryWithoutRequestingActivation() {
        let clock = TestClock()
        let model = connected()
        var pending = true
        model.siriService = SiriServiceRegistration(readState: { .enabled }, inspect: { nil },
                                                    recoveryPending: { pending }, schedule: clock.schedule)
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        voice.onAttaching = model.setSiriAttaching
        let profile = model.remoteProfile
        model.siriService.onCheckSession = { [weak voice] in
            voice?.restoreLive(for: profile) { XCTFail("No session to resume") }
        }
        model.onSiriLiveEnable = { XCTFail("A recheck must never request authorization") }
        model.siriService.recheckConfiguration()
        XCTAssertTrue(model.siriService.attaching)
        transport.live?(.authorizationCancelled)
        XCTAssertTrue(model.siriService.restoring)
        model.siriService.recheckConfiguration()
        clock.advance(3)
        XCTAssertNotNil(model.siriService.conflict)
        XCTAssertEqual(transport.liveAttachments, 1)
        model.siriService.recheckConfiguration()
        transport.live?(.authorizationCancelled)
        pending = false
        clock.advance(0.25)
        XCTAssertTrue(model.canEnableSiriLive)
        XCTAssertNil(model.siriService.conflict)
        model.siriService.recheckConfiguration()
        XCTAssertEqual(transport.liveAttachments, 2)
        XCTAssertEqual(transport.livePreparations, 0)
        XCTAssertEqual(transport.opens, 0)
    }

    func testExistingJournalBlocksNewRequestsButAllowsPassiveAttachment() {
        let clock = TestClock()
        let model = connected()
        model.siriService = SiriServiceRegistration(readState: { .enabled }, inspect: { XCTFail(); return nil },
                                                    recoveryPending: { true }, schedule: clock.schedule)
        model.siriService.refresh()
        model.onSiriLiveEnable = { XCTFail("Must not request a new grant") }
        model.confirmSiriActivation(install: false)
        XCTAssertNotNil(model.siriService.conflict)
        XCTAssertFalse(model.canEnableSiriLive)

        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        voice.onAttaching = model.setSiriAttaching
        voice.onPausedProfileChange = { model.pausedSiriProfile = $0 }
        voice.onStatus = model.setSiriMicrophoneStatus
        let current = model.remoteProfile
        model.siriService.onCheckSession = { [weak voice, weak model] in
            voice?.restoreLive(for: current) { [weak voice, weak model] in
                if let voice { model?.resumePausedSiriMicrophone(using: voice) }
            }
        }
        model.siriService.recheckConfiguration()
        XCTAssertTrue(model.siriService.attaching)
        transport.live?(.ready)
        XCTAssertTrue(model.voiceReady)
        XCTAssertNil(model.pausedSiriProfile)
        XCTAssertEqual(transport.liveAttachments, 1)
        XCTAssertEqual(transport.livePreparations, 0)
        XCTAssertEqual(transport.opens, 0)
    }

    func testLiveHintKeepsDiagnosticStateSeparateFromCaptureRequirements() {
        let model = connected()
        model.setSiriMicrophoneStatus(.liveReady)
        let detail = SiriMicrophoneStatus.liveReady.detail
        XCTAssertEqual(model.siriLiveHint, detail)
        model.setConnected(false)
        XCTAssertTrue(model.siriLiveHint.hasPrefix(detail))
        XCTAssertTrue(model.siriLiveHint.contains("请先连接"))
        model.setConnectedRemoteProfiles([RemoteProfiles.siriRemote3.id])
        XCTAssertEqual(model.siriLiveHint, detail)
        model.pausedSiriProfile = RemoteProfiles.siriRemote3
        XCTAssertEqual(model.siriLiveHint, "实时诊断已启用。退出应用后仍会保留，可在此结束。")
        XCTAssertEqual(model.siriCaptureRequirement, "请切换到已连接的 Siri Remote。")
        model.pausedSiriProfile = nil
        model.setConnected(true)
        model.operationMode = .native
        XCTAssertTrue(model.siriLiveHint.hasPrefix(detail))
        XCTAssertTrue(model.siriLiveHint.contains("开启遥控器映射"))
        model.operationMode = .mapping
        for property in [\RemoteDashboardModel.inputGranted, \.accessibilityGranted, \.microphoneGranted] {
            model[keyPath: property] = false
            XCTAssertTrue(model.siriLiveHint.hasPrefix(detail))
            XCTAssertTrue(model.siriLiveHint.contains("暂时无法收音"))
            model[keyPath: property] = true
        }
        XCTAssertEqual(model.siriLiveHint, detail)
        XCTAssertTrue(model.voiceReady)
    }

    func testDisconnectCancelsCaptureAndNextPressUsesTheSameSession() throws {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let model = connected()
        let source = SiriRemoteSource(productID: profile.productID!, physicalID: "remote", address: "01:23:45:67:89:AB")
        voice.onStatus = model.setSiriMicrophoneStatus
        voice.onFailure = { XCTFail($0) }
        voice.enableLive(for: profile)
        transport.live?(.ready)
        voice.press(profile: profile, source: source, gainDB: 0)
        let oldPress = try XCTUnwrap(transport.receive)
        model.setConnected(false)
        voice.cancel()
        clock.advance(3 * 60 * 60)
        XCTAssertNil(transport.receive)
        XCTAssertTrue(model.voiceReady)
        XCTAssertEqual(model.siriMicrophoneStatus, .liveReady)
        model.setConnected(true)
        model.resumePausedSiriMicrophone(using: voice)
        XCTAssertEqual(transport.opens, 1)
        voice.press(profile: profile, source: source, gainDB: 0)
        oldPress(.failure("stale press"))
        XCTAssertNotNil(transport.receive)
        XCTAssertEqual(transport.opens, 2)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.revocations, 0)
    }

    func testResumingLiveSessionAlsoBacksUpTheNewReceiver() {
        let model = connected()
        model.setSiriMicrophoneStatus(.liveReady)
        model.selectRemoteProfile(RemoteProfiles.siriRemote2.id)
        model.setConnected(true)
        model.outputUID = "saved"
        model.setSiriMicrophoneStatus(.liveReady)
        model.outputUID = "trial"
        model.setSiriMicrophoneStatus(.audioFailed("timeout"))
        XCTAssertEqual(model.outputUID, "saved")
    }

    func testActivationRequiresServiceMappingPermissionsAndIdleAudio() {
        for state in [SiriServiceRegistration.State.absent, .pending] {
            XCTAssertFalse(connected(service: state).canEnableSiriLive)
        }
        let model = connected()
        model.operationMode = .native
        XCTAssertFalse(model.canEnableSiriLive)
        model.operationMode = .mapping
        for property in [\RemoteDashboardModel.inputGranted, \.accessibilityGranted, \.microphoneGranted] {
            model[keyPath: property] = false
            XCTAssertFalse(model.canEnableSiriLive)
            model[keyPath: property] = true
        }
        model.microphoneOperationInProgress = true
        XCTAssertFalse(model.canEnableSiriLive)
        model.microphoneOperationInProgress = false
        model.audioOutputState = .draining
        XCTAssertFalse(model.canEnableSiriLive)
        model.audioOutputState = .idle
        model.setConnected(false)
        XCTAssertFalse(model.canEnableSiriLive)
        model.setConnected(true)
        XCTAssertTrue(model.canEnableSiriLive)
        model.pausedSiriProfile = RemoteProfiles.siriRemote2
        XCTAssertFalse(model.canEnableSiriLive)
    }

    func testRemovingServiceDisablesMicrophoneBeforeUnregistering() {
        let model = connected()
        var state = SiriServiceRegistration.State.enabled
        model.siriService = SiriServiceRegistration(readState: { state }, register: { [weak model] install in
            XCTAssertFalse(install)
            XCTAssertEqual(model?.siriMicrophoneStatus, .disabled)
            state = .absent
        }, recoveryPending: { false })
        model.siriService.refresh()
        model.setSiriMicrophoneStatus(.liveReady)
        model.onSiriMicrophoneDisable = { [weak model] in model?.setSiriMicrophoneStatus(.disabled) }
        model.removeSiriService()
        XCTAssertEqual(model.siriService.status, .absent)
        XCTAssertFalse(model.canEnableSiriLive)
    }

    func testMainButtonGoesFromInstallationAndApprovalToLiveConsent() {
        func primary(_ status: SiriMicrophoneStatus, _ state: SiriServiceRegistration.State,
                     conflict: Bool = false) -> SiriMicrophoneAction {
            .primary(status: status, service: state, conflict: conflict)
        }
        for status in [SiriMicrophoneStatus.disabled, .cancelled, .needsConfirmation("expired"),
                       .authorizationFailed("denied"), .audioFailed("timeout")] {
            XCTAssertEqual(primary(status, .absent), .install)
            XCTAssertEqual(primary(status, .pending), .approve)
            XCTAssertEqual(primary(status, .enabled), .live)
            XCTAssertEqual(primary(status, .enabled, conflict: true), .recheck)
        }
        for status in [SiriMicrophoneStatus.checking, .waitingForAdmin, .waitingForService] {
            XCTAssertEqual(primary(status, .enabled), .cancel)
        }
        XCTAssertEqual(primary(.liveReady, .enabled, conflict: true), .disable)
    }
}
