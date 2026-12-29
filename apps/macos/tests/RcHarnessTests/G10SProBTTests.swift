import Carbon.HIToolbox
import XCTest
@testable import RcHarness

final class G10SProBTTests: XCTestCase {
    private let profile = RemoteProfiles.g10sProBT
    private let bluetooth = "Bluetooth Low Energy"

    func testDiscoveryAndInputRequireLowEnergyBluetooth() throws {
        let matches = profile.hidMatching
        let transports = try matches.map { try XCTUnwrap($0["Transport"] as? String) }
        XCTAssertEqual(Set(transports), [bluetooth, "BluetoothLowEnergy"])
        for match in matches {
            XCTAssertEqual(match["VendorID"] as? Int, 0x620A)
            XCTAssertEqual(match["ProductID"] as? Int, 0x0407)
        }
        for transport in transports {
            XCTAssertTrue(profile.matchesHID(vendorID: profile.vendorID, productID: profile.productID,
                                             name: profile.model, transport: transport))
        }
        for transport in ["USB", "Bluetooth", "", nil] {
            let other = RemoteHIDPresence.Device(vendorID: profile.vendorID, productID: profile.productID,
                name: profile.model, transport: transport, physicalID: "other")
            XCTAssertFalse(profile.matchesHIDDevice(vendorID: other.vendorID, productID: other.productID, name: other.name,
                transport: transport, confirmedModelNumber: profile.model, deviceModelNumber: profile.model, isOnlyCandidate: true))
            XCTAssertTrue(RemoteHIDPresence.connectedProfiles(devices: [other], profiles: RemoteProfiles.all,
                confirmedModelNumber: profile.model).isEmpty)
        }
    }

    func testPresenceAndInputRequireBothNumericIdentityAndProductName() {
        XCTAssertEqual(profile.pairingButtons, [.buttonA, .buttonB])
        XCTAssertTrue(profile.supportsBLEVoice)
        XCTAssertTrue(profile.supportsVoiceInput)
        XCTAssertTrue(profile.supportsRemoteMicrophone)
        XCTAssertNil(profile.modelSubtitle)
        for name in ["G10_REMOTE", "  g10_remote\n", "G10S PRO BT", "G10S-Pro-BT"] {
            XCTAssertTrue(profile.matchesHIDDevice(vendorID: profile.vendorID, productID: profile.productID, name: name,
                transport: bluetooth, confirmedModelNumber: nil, deviceModelNumber: "hid_mouse", isOnlyCandidate: false))
            XCTAssertFalse(profile.matchesHID(vendorID: 0, productID: profile.productID, name: name, transport: bluetooth))
            XCTAssertFalse(profile.matchesHID(vendorID: profile.vendorID, productID: 0, name: name, transport: bluetooth))
        }
        let remote = RemoteHIDPresence.Device(vendorID: profile.vendorID, productID: profile.productID,
            name: "G10_REMOTE", transport: bluetooth, physicalID: "remote")
        for name in [nil, "T1-Remote", "G10", "G10S", "G10_REMOTE Keyboard", "hid_mouse"] as [String?] {
            var other = remote
            other.name = name
            other.physicalID = "keyboard"
            XCTAssertFalse(profile.matchesHIDDevice(vendorID: other.vendorID, productID: other.productID, name: other.name,
                transport: bluetooth, confirmedModelNumber: profile.model, deviceModelNumber: profile.model, isOnlyCandidate: true))
            XCTAssertTrue(RemoteHIDPresence.connectedProfiles(devices: [other], profiles: RemoteProfiles.all,
                confirmedModelNumber: profile.model).isEmpty)
            XCTAssertEqual(RemoteHIDPresence.connectedProfiles(devices: [other, remote], profiles: RemoteProfiles.all,
                confirmedModelNumber: nil), [profile.id])
        }
    }

    func testKeyboardConsumerVoiceAndPowerUsagesLeaveMouseNative() {
        let parser = XiaomiRemoteHIDParser(profile: profile)
        parser.voiceMode = .tap
        parser.voiceTapAvailable = true
        let usages: [(UInt32, UInt32, ControllerInput)] = [
            (7, 0x28, .buttonA), (7, 0x52, .dpadUp), (7, 0x51, .dpadDown),
            (7, 0x50, .dpadLeft), (7, 0x4F, .dpadRight), (7, 0x65, .menu),
            (7, 0x4B, .pageUp), (7, 0x4E, .pageDown), (7, 0x2A, .delete),
            (12, 0x224, .buttonB), (12, 0x223, .home), (12, 0xE2, .mute),
            (12, 0xE9, .rightShoulder), (12, 0xEA, .leftShoulder), (12, 0xCD, .playPause),
            (1, 0x81, .power), (12, 0x221, .options)
        ]
        XCTAssertEqual(Set(usages.map(\.2)), Set(profile.macOSInputs))
        let heldVoice: UInt64 = 0x7000000AA
        XCTAssertEqual(RemoteVolumeSuppression.sources(for: profile),
            (usages.map { UInt64($0.0) << 32 | UInt64($0.1) } + [heldVoice]).sorted())
        XCTAssertFalse(RemoteVolumeSuppression.sources.contains(heldVoice))
        XCTAssertFalse(RemoteVolumeSuppression.sources.contains(0x70000004B), "Legacy journals must not acquire Page Up")
        XCTAssertTrue(RemoteVolumeSuppression.inactiveVoiceSources(for: profile).isEmpty)
        for (page, usage, input) in usages {
            for pressed in [true, false] {
                XCTAssertEqual(parser.parse(usagePage: page, usage: usage, value: pressed ? 1 : 0),
                               [.init(input: input, isPressed: pressed)])
            }
        }
        let passthrough: [(UInt32, UInt32)] = [(1, 0x30), (1, 0x31), (1, 0x38), (9, 1), (9, 2),
            (7, 0xAA), (12, 0xCF), (7, .max), (0xFF00, 0)]
        for (page, usage) in passthrough {
            XCTAssertTrue(parser.parse(usagePage: page, usage: usage, value: 1).isEmpty)
        }
        XCTAssertTrue(parser.reset().isEmpty)
    }

    func testSearchPulseProducesOneTapAndIgnoresTheKeyboardAlias() {
        let parser = XiaomiRemoteHIDParser(profile: profile)
        for mode in [VoiceTriggerMode.tap, .hold] {
            parser.voiceMode = mode
            XCTAssertTrue(parser.parse(usagePage: 12, usage: 0x221, value: 0).isEmpty)
            XCTAssertEqual(parser.parse(usagePage: 12, usage: 0x221, value: 1), [.init(input: .options, isPressed: true)])
            XCTAssertTrue(parser.parse(usagePage: 12, usage: 0x221, value: 1).isEmpty)
            XCTAssertTrue(parser.parse(usagePage: 7, usage: 0xAA, value: 1).isEmpty)
            XCTAssertEqual(parser.parse(usagePage: 12, usage: 0x221, value: 0), [.init(input: .options, isPressed: false)])
            XCTAssertTrue(parser.parse(usagePage: 7, usage: 0xAA, value: 0).isEmpty)
            XCTAssertTrue(parser.reset().isEmpty)
        }
    }

    func testNativeDragButtonsBelongToTheirG10Interfaces() {
        let first = XiaomiRemoteHIDParser(profile: profile)
        let second = XiaomiRemoteHIDParser(profile: profile)
        let xiaomi = XiaomiRemoteHIDParser(profile: RemoteProfiles.xiaomiRC003)
        let sources = [first, second, xiaomi]
        XCTAssertEqual(xiaomi.parse(usagePage: 9, usage: 1, value: 1).first?.input, .buttonA)
        XCTAssertTrue(first.parse(usagePage: 9, usage: 3, value: 1).isEmpty)
        XCTAssertNil(XiaomiRemoteHIDParser.nativeDragButton(in: sources))

        XCTAssertTrue(first.parse(usagePage: 9, usage: 2, value: 1).isEmpty)
        XCTAssertTrue(second.parse(usagePage: 9, usage: 2, value: 1).isEmpty)
        XCTAssertTrue(first.parse(usagePage: 9, usage: 2, value: 0).isEmpty)
        XCTAssertEqual(XiaomiRemoteHIDParser.nativeDragButton(in: sources), .right)
        XCTAssertTrue(first.parse(usagePage: 9, usage: 1, value: 1).isEmpty)
        XCTAssertEqual(XiaomiRemoteHIDParser.nativeDragButton(in: sources), .left)
        XCTAssertEqual(XiaomiRemoteHIDParser.nativeDragButton(in: [second]), .right)
        XCTAssertTrue(first.reset().isEmpty)
        XCTAssertTrue(second.reset().isEmpty)
        XCTAssertNil(XiaomiRemoteHIDParser.nativeDragButton(in: sources))
    }

    @MainActor
    func testVoiceEditorAndMicrophoneChangesKeepTapOnly() throws {
        let suite = "RcHarness.G10VoiceTests." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: profile)
        XCTAssertTrue(profile.supportsVoiceTap)
        XCTAssertFalse(profile.supportsVoiceHold)
        let original = model.globalButtons
        model.openButtonEditor(.options)
        var draft = MappingEditorDraft(model: model)
        XCTAssertEqual(draft.voiceMode, .tap)
        draft.voiceMode = .hold
        draft.voiceHoldShortcut = VoiceShortcutChoice.singles[2].shortcut
        draft.voiceTapShortcut = VoiceShortcutChoice.pairs[6].shortcut
        XCTAssertTrue(model.saveMappingEditor(draft))
        XCTAssertEqual(model.voiceHoldShortcut, draft.voiceHoldShortcut)
        for remoteAudio in [true, false, true] {
            model.useRemoteMicrophone = remoteAudio
            model.voiceMode = .hold
            XCTAssertEqual(model.voiceMode, .tap)
            XCTAssertEqual(model.globalButtons.voiceMode, .tap)
            XCTAssertEqual(model.effectiveMapping[.options].shortcut, draft.voiceTapShortcut)
            XCTAssertEqual(model.effectiveMapping[.options, .double].action, .disabled)
            XCTAssertEqual(model.effectiveMapping[.options, .long].action, .disabled)
            XCTAssertEqual(model.globalButtons.buttons, original.buttons)
        }
        model.flushPendingWrites()
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: profile)
        XCTAssertEqual(restored.voiceHoldShortcut, draft.voiceHoldShortcut)
        XCTAssertEqual(restored.voiceMode, .tap)
        XCTAssertEqual(restored.effectiveMapping[.options].shortcut, draft.voiceTapShortcut)
    }

    @MainActor
    func testLegacyHoldIsMigratedOnLaunchAndImportEvenWhenG10IsInactive() throws {
        let suite = "RcHarness.G10MigrationTests." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        var legacy = GlobalButtonSettings.defaults(for: profile)
        legacy.voiceMode = .hold
        let shortcut = VoiceShortcutChoice.pairs[6].shortcut
        legacy.voiceTapShortcut = shortcut
        SettingsStorage.save(legacy, SettingsKeys.Stored.globalButtons, defaults: defaults)
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: profile)
        XCTAssertEqual(model.voiceMode, .tap)
        XCTAssertEqual(model.effectiveMapping[.options].shortcut, shortcut)
        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        model.voiceMode = .hold
        var backup = model.configurationBackup()
        backup.remoteKeyConfigurations?[profile.id]?.globalButtons.voiceMode = .hold
        try model.applyConfiguration(backup)
        XCTAssertEqual(model.voiceMode, .hold)
        XCTAssertEqual(model.configurationBackup().remoteKeyConfigurations?[profile.id]?.globalButtons.voiceMode, .tap)
        model.selectRemoteProfile(profile.id)
        XCTAssertEqual(model.voiceMode, .tap)
        XCTAssertEqual(model.effectiveMapping[.options].shortcut, shortcut)
        model.flushPendingWrites()
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.voiceMode, .tap)
        XCTAssertEqual(restored.voiceTapShortcut, shortcut)
        XCTAssertEqual(restored.globalButtons.buttons, legacy.buttons)
    }

    @MainActor
    func testVoiceConnectionChangesKeepG10AccessoryBattery() throws {
        let suite = "RcHarness.G10BatteryTests." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: profile)
        model.setConnected(true)
        model.setAccessoryBatteryLevel(0.76, for: profile)
        model.setVoice(status: "已连接", ready: true, battery: 0.15)
        XCTAssertTrue(model.voiceReady)
        XCTAssertEqual(model.batteryLevel, 0.76)
        model.setVoice(status: "断开", ready: false, battery: nil)
        XCTAssertFalse(model.voiceReady)
        XCTAssertEqual(model.batteryLevel, 0.76)
        model.setConnected(false)
        model.setConnected(true)
        XCTAssertNil(model.batteryLevel)
    }

    @MainActor
    func testDoubleBackUsesTwoShortReportsAndHomeStillFiresImmediately() {
        let clock = TestClock()
        let gestures = RemoteGestureController(schedule: clock.schedule)
        let parser = XiaomiRemoteHIDParser(profile: profile)
        var globals = GlobalButtonSettings.defaults(for: profile)
        let mapping = RemoteMapping.defaults(for: profile, macros: [])
        var actions: [RemoteAction] = []
        gestures.onOutput = { value, pressed, _ in
            if pressed { actions.append(value.action) }
        }
        func tap(_ usage: UInt32) {
            let effective = globals.applying(to: mapping, profile: profile)
            for value in [1, 0] {
                for event in parser.parse(usagePage: 12, usage: usage, value: value) {
                    gestures.handle(event.input, pressed: event.isPressed, mapping: effective)
                }
            }
        }
        tap(0x224)
        XCTAssertEqual(actions, [.escape], "Unassigned double tap must not delay Back")
        actions.removeAll()
        globals.buttons[1].double = ButtonMapping(action: .copy)
        tap(0x224)
        clock.advance(0.2)
        XCTAssertTrue(actions.isEmpty)
        tap(0x224)
        XCTAssertEqual(actions, [.copy])
        clock.advance(1)
        XCTAssertEqual(actions, [.copy])
        tap(0x224)
        clock.advance(RemoteGestureController.doubleTapWindow)
        XCTAssertEqual(actions, [.copy, .escape])
        tap(0x223)
        XCTAssertEqual(actions, [.copy, .escape, .showDesktop])
        clock.advance(1)
        XCTAssertEqual(actions, [.copy, .escape, .showDesktop])
    }

    @MainActor
    func testDefaultsSharedKeysAndSavedMappingsFollowSelectedRemote() throws {
        let suite = "RcHarness.G10SProBTTests." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: profile)
        XCTAssertTrue(model.voiceTapAvailable)
        XCTAssertEqual(model.voiceMode, .tap)
        XCTAssertTrue(model.useRemoteMicrophone)
        XCTAssertEqual(model.effectiveMapping[.options].shortcut, .voiceTapDefault)
        XCTAssertEqual(model.effectiveMapping[.buttonB].action, .escape)
        XCTAssertEqual(model.effectiveMapping[.home].action, .showDesktop)
        XCTAssertEqual(model.effectiveMapping[.delete].action, .backspace)
        XCTAssertEqual(model.effectiveMapping[.delete, .long].action, .rapidDelete)
        XCTAssertEqual(model.effectiveMapping[.pageUp].shortcut?.keyCode, UInt16(kVK_PageUp))
        XCTAssertEqual(model.effectiveMapping[.pageDown].shortcut?.keyCode, UInt16(kVK_PageDown))
        for key in [ControllerInput.buttonB, .home, .menu] {
            XCTAssertEqual(profile.supportedTriggers(for: key), key == .home ? [.single] : [.single, .double])
            model.openButtonEditor(key, trigger: .long)
            XCTAssertEqual(model.selectedTrigger, key == .menu ? .long : .single)
            model.editorVisible = false
        }
        // Moving a global entry onto the shared key cannot enable a held
        // action, and moving it back must restore the user's saved action.
        model.setGlobalInput(nil, at: 1)
        model.setGlobalInput(nil, at: 2)
        model.setGlobalInput(.buttonB)
        model.update(ButtonMapping(action: .paste), for: .buttonB, trigger: .double)
        XCTAssertEqual(model.effectiveMapping[.buttonB, .double].action, .paste)
        XCTAssertEqual(model.effectiveMapping[.buttonB, .long].action, .disabled)
        model.setGlobalInput(.menu)
        XCTAssertEqual(model.effectiveMapping[.menu, .double].action, .paste)
        XCTAssertEqual(model.effectiveMapping[.menu, .long].action, .disabled)
        model.setGlobalInput(.power)
        XCTAssertEqual(model.effectiveMapping[.power, .double].action, .paste)
        XCTAssertEqual(model.effectiveMapping[.buttonB, .double].action, .disabled)
        XCTAssertEqual(model.effectiveMapping[.power, .long].action, .switchToNativeMode)
        model.update(ButtonMapping(action: .paste), for: .pageDown, trigger: .double)
        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        XCTAssertTrue(model.useRemoteMicrophone)
        XCTAssertEqual(model.effectiveMapping[.pageDown, .double].action, .disabled)
        model.selectRemoteProfile(profile.id)
        model.flushPendingWrites()
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.remoteProfile, profile)
        XCTAssertEqual(restored.effectiveMapping[.pageDown, .double].action, .paste)
        XCTAssertTrue(restored.useRemoteMicrophone)
        XCTAssertTrue(restored.setup.allowsVoiceCapture)
    }

    @MainActor
    func testMenuDoubleTapDoesNotSendASingleOrExposeASoftwareHold() {
        let clock = TestClock()
        let gestures = RemoteGestureController(schedule: clock.schedule)
        let parser = XiaomiRemoteHIDParser(profile: profile)
        var globals = GlobalButtonSettings.defaults(for: profile)
        let mapping = RemoteMapping.defaults(for: profile, macros: [])
        globals.buttons[2].single = ButtonMapping(action: .copy)
        globals.buttons[2].double = ButtonMapping(action: .disabled)
        var actions: [RemoteAction] = []
        gestures.onOutput = { value, pressed, _ in
            if pressed { actions.append(value.action) }
        }
        func menuReport(_ value: Int) {
            let effective = globals.applying(to: mapping, profile: profile)
            for event in parser.parse(usagePage: 7, usage: 0x65, value: value) {
                gestures.handle(event.input, pressed: event.isPressed, mapping: effective)
            }
        }
        menuReport(1)
        XCTAssertEqual(actions, [.copy])
        menuReport(0)
        globals.buttons[2].double = ButtonMapping(action: .paste)
        menuReport(1)
        clock.advance(0.12)
        menuReport(0)
        clock.advance(0.15)
        XCTAssertEqual(actions, [.copy])
        menuReport(1)
        menuReport(0)
        clock.advance(1)
        XCTAssertEqual(actions, [.copy, .paste])
    }
}
