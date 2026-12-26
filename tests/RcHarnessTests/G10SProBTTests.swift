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
        XCTAssertFalse(profile.supportsBLEVoice)
        XCTAssertFalse(profile.supportsVoiceInput)
        XCTAssertEqual(profile.validation, .hidPreview)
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

    func testKeyboardConsumerAndPowerUsagesLeaveMouseAndVoiceNative() {
        let parser = XiaomiRemoteHIDParser(profile: profile)
        let usages: [(UInt32, UInt32, ControllerInput)] = [
            (7, 0x28, .buttonA), (7, 0x52, .dpadUp), (7, 0x51, .dpadDown),
            (7, 0x50, .dpadLeft), (7, 0x4F, .dpadRight), (7, 0x65, .menu),
            (7, 0x4B, .pageUp), (7, 0x4E, .pageDown), (7, 0x2A, .delete),
            (12, 0x224, .buttonB), (12, 0x223, .home), (12, 0xE2, .mute),
            (12, 0xE9, .rightShoulder), (12, 0xEA, .leftShoulder), (12, 0xCD, .playPause),
            (1, 0x81, .power)
        ]
        XCTAssertEqual(Set(usages.map(\.2)), Set(profile.inputs))
        XCTAssertEqual(RemoteVolumeSuppression.sources(for: profile),
            usages.map { UInt64($0.0) << 32 | UInt64($0.1) }.sorted())
        XCTAssertFalse(RemoteVolumeSuppression.sources.contains(0x70000004B), "Legacy journals must not acquire Page Up")
        XCTAssertTrue(RemoteVolumeSuppression.inactiveVoiceSources(for: profile).isEmpty)
        for (page, usage, input) in usages {
            for pressed in [true, false] {
                XCTAssertEqual(parser.parse(usagePage: page, usage: usage, value: pressed ? 1 : 0),
                               [.init(input: input, isPressed: pressed)])
            }
        }
        let passthrough: [(UInt32, UInt32)] = [(1, 0x30), (1, 0x31), (1, 0x38), (9, 1), (9, 2),
            (7, 0xAA), (12, 0x221), (12, 0xCF), (7, .max), (0xFF00, 0)]
        for (page, usage) in passthrough {
            XCTAssertTrue(parser.parse(usagePage: page, usage: usage, value: 1).isEmpty)
        }
        XCTAssertTrue(parser.reset().isEmpty)
    }

    @MainActor
    func testDefaultsSharedKeysAndSavedMappingsFollowSelectedRemote() throws {
        let suite = "RcHarness.G10SProBTTests." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: profile)
        XCTAssertFalse(model.voiceTapAvailable)
        XCTAssertFalse(model.useRemoteMicrophone)
        XCTAssertEqual(model.effectiveMapping[.options].action, .disabled)
        XCTAssertEqual(model.effectiveMapping[.buttonB].action, .escape)
        XCTAssertEqual(model.effectiveMapping[.home].action, .showDesktop)
        XCTAssertEqual(model.effectiveMapping[.delete].action, .backspace)
        XCTAssertEqual(model.effectiveMapping[.delete, .long].action, .rapidDelete)
        XCTAssertEqual(model.effectiveMapping[.pageUp].shortcut?.keyCode, UInt16(kVK_PageUp))
        XCTAssertEqual(model.effectiveMapping[.pageDown].shortcut?.keyCode, UInt16(kVK_PageDown))
        for key in [ControllerInput.buttonB, .home, .menu] {
            XCTAssertEqual(profile.supportedTriggers(for: key), [.single])
            model.openButtonEditor(key, trigger: .long)
            XCTAssertEqual(model.selectedTrigger, .single)
            model.editorVisible = false
        }
        // Moving a global entry onto the shared key cannot enable a held
        // action, and moving it back must restore the user's saved action.
        model.setGlobalInput(.buttonB)
        XCTAssertEqual(model.effectiveMapping[.buttonB, .long].action, .disabled)
        model.setGlobalInput(.power)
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
        XCTAssertFalse(restored.setup.supportsVoiceInput)
    }
}
