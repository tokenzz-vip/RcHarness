import AppKit
import XCTest
@testable import RcHarness

@MainActor
final class SiriRemoteTests: XCTestCase {
    private let remotes = [RemoteProfiles.siriRemote2, RemoteProfiles.siriRemote3, RemoteProfiles.siriRemote4]

    func testOnlyMatchingGenerationClaimsTheButtonInterfaceWithoutBLEConfirmation() {
        XCTAssertEqual(remotes.map(\.model), ["A2540", "A2854", "A3592"])
        for (remote, product) in zip(remotes, [0x0314, 0x0315, 0x0316]) {
            XCTAssertEqual(remote.hidMatching as? [[String: Int]], [[
                "VendorID": 0x004C, "ProductID": product, "PrimaryUsagePage": 12, "PrimaryUsage": 1
            ]])
            let device = RemoteHIDPresence.Device(vendorID: 0x004C, productID: product, name: "serial", physicalID: "1")
            XCTAssertEqual(RemoteHIDPresence.connectedProfiles(devices: [device], profiles: RemoteProfiles.all,
                                                              confirmedModelNumber: nil), [remote.id])
            XCTAssertTrue(remote.matchesHIDDevice(vendorID: device.vendorID, productID: product, name: nil,
                confirmedModelNumber: nil, deviceModelNumber: nil, isOnlyCandidate: false))
            XCTAssertFalse(remote.matchesHID(vendorID: 0x004C, productID: 0x026D, name: "Siri Remote"))
            XCTAssertFalse(remote.matchesHID(vendorID: 0x05AC, productID: product, name: "Apple TV Remote"))
            XCTAssertEqual(remote.pairingButtons, [.buttonB, .rightShoulder])
            XCTAssertFalse(remote.supportsBLEVoice)
            XCTAssertFalse(remote.supportsVoiceTap)
            XCTAssertFalse(remote.adapter.usesATVVVoiceButton)
        }
    }

    func testDiagnosticsReportSiriModelWithoutAValidationLabel() {
        let suite = "RcHarness.SiriDiagnostics." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        for remote in remotes {
            model.selectRemoteProfile(remote.id)
            XCTAssertTrue(model.diagnosticsText.contains("RemoteModel=\(remote.model)\nBluetooth="))
            XCTAssertFalse(model.diagnosticsText.contains("Validation="))
        }
        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        XCTAssertTrue(model.diagnosticsText.contains("Validation=语音已实测"))
    }

    func testAllThirteenButtonsIncludingSideKeyUseIndependentDownAndUpEvents() {
        let buttons: [(UInt32, UInt32, ControllerInput)] = [
            (1, 0x86, .buttonB), (12, 0x30, .power), (12, 0x80, .buttonA), (12, 0x60, .home),
            (12, 0x42, .dpadUp), (12, 0x43, .dpadDown), (12, 0x44, .dpadLeft), (12, 0x45, .dpadRight),
            (12, 0x04, .options), (12, 0xCD, .playPause), (12, 0xE2, .mute),
            (12, 0xE9, .rightShoulder), (12, 0xEA, .leftShoulder)
        ]
        for remote in remotes {
            XCTAssertEqual(Set(remote.inputs), Set(buttons.map { $0.2 }))
            let parser = XiaomiRemoteHIDParser(profile: remote)
            for mode: VoiceTriggerMode in [.hold, .tap] {
                parser.voiceMode = mode
                for value in [1, 0] {
                    for (page, usage, input) in buttons {
                        XCTAssertEqual(parser.parse(usagePage: page, usage: usage, value: value),
                                       [.init(input: input, isPressed: value == 1)], remote.id)
                    }
                }
                XCTAssertTrue(parser.reset().isEmpty)
                XCTAssertTrue(parser.parse(usagePage: 12, usage: 0xCF, value: 1).isEmpty)
                XCTAssertTrue(parser.parse(usagePage: 7, usage: 0x3E, value: 1).isEmpty)
            }
            let sources = RemoteVolumeSuppression.sources(for: remote)
            XCTAssertTrue(sources.contains(0xC00000004))
            XCTAssertFalse(sources.contains(0x70000003E))
            XCTAssertTrue(RemoteVolumeSuppression.inactiveVoiceSources(for: remote).isEmpty)
        }
        XCTAssertFalse(RemoteVolumeSuppression.sources.contains(0xC00000004))
    }

    func testSiriAudioSettingsStayWithEachGenerationAndLeaveLegacyKeysAlone() {
        let suite = "RcHarness.SiriAudioTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.outputUID = "original"
        model.gain = 6
        for (index, remote) in remotes.enumerated() {
            model.selectRemoteProfile(remote.id)
            XCTAssertEqual(model.outputUID, "original")
            XCTAssertEqual(model.gain, 6)
            model.outputUID = remote.id
            model.gain = 10 + Double(index)
        }
        XCTAssertEqual(defaults.string(forKey: SettingsKeys.outputUID), "original")
        XCTAssertEqual(defaults.double(forKey: SettingsKeys.gain), 6)
        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        XCTAssertEqual(model.outputUID, "original")
        XCTAssertEqual(model.gain, 6)
        for (index, remote) in remotes.enumerated() {
            model.selectRemoteProfile(remote.id)
            XCTAssertEqual(model.outputUID, remote.id)
            XCTAssertEqual(model.gain, 10 + Double(index))
        }
        model.selectRemoteProfile(RemoteProfiles.xiaomiRC003.id)
        XCTAssertEqual(model.outputUID, "original")
        XCTAssertEqual(model.gain, 6)
    }

    func testSiriAudioFailureAndInterruptedSessionRestoreOnlyThatReceiver() {
        let suite = "RcHarness.SiriAudioTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.selectRemoteProfile(RemoteProfiles.siriRemote3.id)
        model.outputUID = "saved"
        model.gain = 8
        for failure in [SiriMicrophoneStatus.cancelled, .authorizationFailed("denied"), .audioFailed("timeout")] {
            model.setSiriMicrophoneStatus(.checking)
            model.outputUID = "trial"
            model.gain = 18
            model.setSiriMicrophoneStatus(failure)
            XCTAssertEqual(model.outputUID, "saved")
            XCTAssertEqual(model.gain, 8)
        }
        model.setSiriMicrophoneStatus(.checking)
        model.setSiriMicrophoneStatus(.liveReady)
        model.gain = 11
        model.outputUID = "trial"
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.remoteProfile, RemoteProfiles.siriRemote3)
        XCTAssertEqual(restored.outputUID, "saved")
        XCTAssertEqual(restored.gain, 8)
        XCTAssertFalse(restored.voiceReady)
        XCTAssertNil(defaults.object(forKey: SettingsKeys.gain))
        XCTAssertNil(defaults.object(forKey: SettingsKeys.outputUID))
    }

    func testCleanSiriStopKeepsEditsAndAllowsManualRestore() {
        let suite = "RcHarness.SiriAudioTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.selectRemoteProfile(RemoteProfiles.siriRemote3.id)
        model.outputUID = "first"
        model.setSiriMicrophoneStatus(.checking)
        model.setSiriMicrophoneStatus(.liveReady)
        model.outputUID = "second"
        model.restoreSiriAudio()
        XCTAssertEqual(model.outputUID, "second")
        model.setSiriMicrophoneStatus(.disabled)
        XCTAssertTrue(model.canRestoreSiriAudio)
        XCTAssertEqual(model.outputUID, "second")
        model.restoreSiriAudio()
        XCTAssertEqual(model.outputUID, "first")
        XCTAssertFalse(model.canRestoreSiriAudio)
    }

    func testSiriAndDictationRequireRemoteAudioWithoutChangingOtherModelsPreferences() {
        let suite = "RcHarness.SiriRemoteTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.bluetoothGranted = false
        model.inputGranted = true
        model.accessibilityGranted = true
        model.useRemoteMicrophone = false
        model.outputUID = "loopback"
        model.outputDevices = [RemoteAudioDevice(id: model.outputUID, name: "Test mic")]
        for remote in remotes {
            model.selectRemoteProfile(remote.id)
            XCTAssertNotNil(remote.siriManagementMatching)
            XCTAssertFalse(model.setupReadiness.remote)
            model.setConnected(true)
            model.useRemoteMicrophone = false
            XCTAssertTrue(model.useRemoteMicrophone)
            XCTAssertFalse(model.voiceTapAvailable)
            XCTAssertTrue(model.setup.usesRemoteMicrophone)
            XCTAssertFalse(model.setupReadiness.remote)
            model.voiceReady = true
            model.microphoneGranted = false
            XCTAssertFalse(model.setupReadiness.ready)
            model.microphoneGranted = true
            XCTAssertTrue(model.setupReadiness.ready)
            XCTAssertEqual(model.voiceTarget, .siri)
            XCTAssertEqual(model.effectiveMapping[.options], .siriLauncher)
            XCTAssertNotNil(model.siriMicrophoneIssue(defaultInputUID: "internal"))
            XCTAssertNil(model.siriMicrophoneIssue(defaultInputUID: model.outputUID))
            model.voiceTarget = .dictation
            XCTAssertNil(model.siriMicrophoneIssue(defaultInputUID: "internal"))
            XCTAssertEqual(model.voiceMode, .hold)
            XCTAssertEqual(model.effectiveMapping[.options].action, .fn)
            model.voiceMode = .tap
            XCTAssertEqual(model.voiceMode, .hold)
            XCTAssertEqual(model.globalButtons.voiceMode, .hold)
            XCTAssertEqual(model.effectiveMapping[.options].action, .fn)
        }
        model.flushPendingWrites()
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.remoteProfile, remotes.last)
        XCTAssertTrue(restored.useRemoteMicrophone)
        XCTAssertFalse(restored.voiceReady)
        XCTAssertEqual(restored.voiceTarget, .dictation)
        XCTAssertEqual(restored.voiceMode, .hold)
        for profile in [RemoteProfiles.xiaomiRC003, RemoteProfiles.googleG9N9N] {
            restored.selectRemoteProfile(profile.id)
            XCTAssertFalse(restored.useRemoteMicrophone)
            XCTAssertTrue(restored.voiceTapAvailable)
            restored.voiceTarget = .siri
            XCTAssertEqual(restored.voiceTarget, .dictation)
            XCTAssertNil(profile.siriManagementMatching)
        }
    }

    func testEditorAndBackupKeepTargetAndUseOnlyTheHoldShortcutForDictation() throws {
        let suite = "RcHarness.SiriRemoteTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.selectRemoteProfile(remotes[1].id)
        model.page = .connection
        model.openButtonEditor(.options)
        XCTAssertTrue(model.editorVisible)
        XCTAssertEqual(model.selectedInput, .options)
        var draft = MappingEditorDraft(model: model)
        draft.voiceTarget = .dictation
        draft.voiceMode = .tap
        draft.voiceHoldShortcut = VoiceShortcutChoice.singles[2].shortcut
        draft.voiceTapShortcut = VoiceShortcutChoice.pairs[4].shortcut
        XCTAssertEqual(model.voiceTarget, .siri)
        XCTAssertTrue(model.saveMappingEditor(draft))
        XCTAssertEqual(model.page, .connection)
        XCTAssertEqual(model.voiceMode, .hold)
        XCTAssertEqual(model.effectiveMapping[.options].shortcut, draft.voiceHoldShortcut)
        model.voiceTarget = .siri
        XCTAssertEqual(model.effectiveMapping[.options], .siriLauncher)
        model.voiceTarget = .dictation
        model.selectRemoteProfile(remotes[2].id)
        XCTAssertEqual(model.voiceTarget, .siri)
        let data = try JSONEncoder().encode(model.configurationBackup())
        let backup = try JSONDecoder().decode(SettingsBackup.self, from: data)
        let prepared = try PreparedConfiguration(backup, remoteProfile: remotes[1])
        XCTAssertEqual(prepared.backup.globalButtons?.voiceTarget, .dictation)
        XCTAssertEqual(prepared.backup.globalButtons?.voiceMode, .hold)
        XCTAssertEqual(prepared.backup.globalButtons?.voiceTapShortcut, draft.voiceTapShortcut)
        XCTAssertEqual(prepared.backup.globalButtons?.holdShortcut, draft.voiceHoldShortcut)
        XCTAssertEqual(backup.remoteKeyConfigurations?[remotes[2].id]?.globalButtons.voiceTarget, .siri)
    }

    func testLegacyTapCannotOverrideHoldEvenWhenTapIsAllowedForOtherRemotes() throws {
        let legacy = try JSONDecoder().decode(GlobalButtonSettings.self, from: Data(#"{"voiceMode":"tap"}"#.utf8))
        for remote in remotes {
            let settings = legacy.normalized(for: remote, voiceTapAvailable: true)
            XCTAssertEqual(settings.voiceTarget, .dictation)
            XCTAssertEqual(settings.voiceMode, .hold)
            XCTAssertEqual(legacy.applying(to: .defaults, profile: remote, voiceTapAvailable: true)[.options].action, .fn)
        }
        XCTAssertEqual(legacy.normalized(for: RemoteProfiles.xiaomiRC003, voiceTapAvailable: true).voiceMode, .tap)
    }

    func testStartupAndImportMigrateTapForSelectedAndInactiveSiriRemotes() throws {
        let suite = "RcHarness.SiriRemoteTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let google = RemoteProfiles.googleG9N9N
        var configurations: [String: RemoteKeyConfiguration] = [:]
        for (index, remote) in (remotes + [google]).enumerated() {
            let hold = VoiceShortcutChoice.singles[index + 1].shortcut
            let globals = GlobalButtonSettings(voice: ButtonMapping(action: .recordedShortcut, shortcut: hold),
                voiceFnTap: true, voiceTapShortcut: VoiceShortcutChoice.pairs[4].shortcut, voiceMode: .tap)
            configurations[remote.id] = RemoteKeyConfiguration(profiles: [], harnessProfileIDs: [:],
                initializedHarnessIDs: [], globalButtons: globals, selectedProfileID: nil, selectedHarnessID: nil)
        }
        SettingsStorage.save(configurations, SettingsKeys.Stored.remoteKeyConfigurations, defaults: defaults)
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: remotes[1])
        let startup = model.configurationBackup()
        XCTAssertEqual(model.effectiveMapping[.options].shortcut, configurations[remotes[1].id]?.globalButtons.holdShortcut)

        model.voiceTarget = .siri
        let oldBackup = SettingsBackup(version: 4, mapping: .defaults, profiles: [], macros: [], phrases: [],
                                       remoteKeyConfigurations: configurations)
        try model.applyConfiguration(oldBackup)
        XCTAssertEqual(model.effectiveMapping[.options].shortcut, configurations[remotes[1].id]?.globalButtons.holdShortcut)
        for backup in [startup, model.configurationBackup()] {
            XCTAssertEqual(backup.globalButtons?.voiceMode, .hold)
            for remote in remotes {
                let globals = try XCTUnwrap(backup.remoteKeyConfigurations?[remote.id]?.globalButtons)
                XCTAssertEqual(globals.voiceTarget, .dictation)
                XCTAssertEqual(globals.voiceMode, .hold, remote.id)
                XCTAssertFalse(globals.voiceFnTap)
                XCTAssertEqual(globals.holdShortcut, configurations[remote.id]?.globalButtons.holdShortcut)
            }
            XCTAssertEqual(backup.remoteKeyConfigurations?[google.id]?.globalButtons.voiceMode, .tap)
        }
    }

    func testEachGenerationPackagesOnlyTheFrontViewAndRetainsItsConnectorCaption() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let script = try String(contentsOf: root.appendingPathComponent("scripts/build_app.sh"))
        XCTAssertEqual(remotes.map(\.modelCaption), ["A2540 · Lightning", "A2854 · USB-C", "A3592 · USB-C"])
        var images = Set<Data>()
        for (generation, remote) in zip(2...4, remotes) {
            let name = remote.artwork.assetName
            XCTAssertEqual(name, "controller-dashboard-siri-remote-\(generation).png")
            XCTAssertTrue(script.contains(name))
            let data = try Data(contentsOf: root.appendingPathComponent("assets/app/" + name))
            XCTAssertTrue(images.insert(data).inserted)
            let image = try XCTUnwrap(NSBitmapImageRep(data: data))
            let bounds = CGRect(x: 0, y: 0, width: image.pixelsWide, height: image.pixelsHigh)
            XCTAssertEqual(bounds.size, CGSize(width: 248, height: 945))
            XCTAssertEqual(RemoteArtworkView.artworkAspectRatio(for: remote.artwork), bounds.width / bounds.height)
            func hit(_ x: CGFloat, _ y: CGFloat) -> ControllerInput? {
                RemoteArtworkView.input(at: CGPoint(x: x, y: y), in: bounds, artwork: remote.artwork)
            }
            XCTAssertEqual(hit(218, 198), .dpadRight)
            XCTAssertEqual(hit(245, 198), .options)
            XCTAssertEqual(hit(174, 507), .rightShoulder)
            XCTAssertEqual(hit(174, 514), .leftShoulder)
            XCTAssertNil(hit(122, 920))
        }
    }

    func testDiagramCoversEveryControlOnceAndConnectorsHitTheirButtons() throws {
        for profile in remotes {
            let layout = MappingLayout(size: CGSize(width: 728, height: 532), profile: profile)
            let inputs = layout.leftInputs + layout.rightInputs + MappingLayout.directionInputs
            XCTAssertEqual(Set(inputs), Set(profile.inputs))
            XCTAssertEqual(inputs.count, 13)
            let bounds = RemoteArtworkView.artworkBounds(in: CGSize(width: 100, height: 400), artwork: profile.artwork)
            let connectors = RemoteArtworkView.connectorPositions(for: profile.artwork)
            for column in [layout.leftInputs, layout.rightInputs] {
                let heights = try column.map { try XCTUnwrap(connectors[$0]).y }
                XCTAssertEqual(heights, heights.sorted())
            }
            for positions in [connectors, RemoteArtworkView.markerPositions(for: profile.artwork)] {
                for input in inputs {
                    let marker = try XCTUnwrap(positions[input])
                    let p = CGPoint(x: bounds.minX + marker.x * bounds.width, y: bounds.minY + marker.y * bounds.height)
                    XCTAssertEqual(RemoteArtworkView.input(at: p, in: bounds, artwork: profile.artwork), input)
                }
            }
        }
    }
}
