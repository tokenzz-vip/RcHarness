import XCTest
@testable import RcHarness

@MainActor
final class RemoteSelectionTests: XCTestCase {
    func testModelSubtitlesAvoidDuplicateNamesAndDiagnosticsKeepTheModel() {
        let suite = "RcHarness.RemoteSelectionTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        for remote in RemoteProfiles.all {
            model.selectRemoteProfile(remote.id)
            XCTAssertEqual(remote.modelSubtitle, remote == RemoteProfiles.g10sProBT ? nil : remote.modelCaption, remote.id)
            XCTAssertTrue(model.diagnosticsText.contains("RemoteModel=\(remote.model)\n"), remote.id)
            XCTAssertFalse(model.diagnosticsText.contains("Validation="), remote.id)
        }
    }

    func testBatteryPercentageMatchesAllValidBluetoothReadings() throws {
        for raw in UInt8(0)...100 {
            let level = try XCTUnwrap(XiaomiRemoteVoice.normalizedBatteryLevel(Data([raw])))
            XCTAssertEqual(batteryPercentageText(for: level), "\(raw)%")
        }
        XCTAssertNil(XiaomiRemoteVoice.normalizedBatteryLevel(Data([101])))
        XCTAssertNil(XiaomiRemoteVoice.normalizedBatteryLevel(Data()))
    }

    func testBatteryReportedBeforeHIDAppearsOnConnectionAndSurvivesHIDOnlyReconnect() {
        let suite = "RcHarness.RemoteSelectionTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let level = XiaomiRemoteVoice.normalizedBatteryLevel(Data([84]))

        model.setVoice(status: "正在连接", ready: false, battery: level)
        model.setVoice(status: "已连接", ready: true, battery: level)
        XCTAssertNil(model.batteryLevel)
        model.setConnected(true)
        XCTAssertEqual(model.batteryLevel, 0.84)

        model.setConnected(false)
        XCTAssertNil(model.batteryLevel)
        model.setConnected(true)
        XCTAssertEqual(model.batteryLevel, 0.84)

        model.setConnected(false)
        model.setVoice(status: "已断开", ready: false, battery: nil)
        model.setConnected(true)
        XCTAssertNil(model.batteryLevel)
        model.setVoice(status: "已连接", ready: true, battery: 0)
        XCTAssertEqual(model.batteryLevel, 0)
    }

    func testSiriBatteryFollowsTheConnectedRemoteAcrossMicrophoneChanges() {
        let suite = "RcHarness.RemoteSelectionTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)

        for remote in [RemoteProfiles.siriRemote2, RemoteProfiles.siriRemote3, RemoteProfiles.siriRemote4] {
            model.selectRemoteProfile(remote.id)
            model.setConnected(true)
            XCTAssertNil(model.batteryLevel, remote.id)
            model.setAccessoryBatteryLevel(0.72, for: remote)
            for status in [SiriMicrophoneStatus.checking, .liveReady, .disabled] {
                model.setSiriMicrophoneStatus(status)
                XCTAssertEqual(model.batteryLevel, 0.72, remote.id)
            }
        }

        model.setConnected(false)
        model.setConnected(true)
        XCTAssertNil(model.batteryLevel)
        model.setConnected(false)
        model.setAccessoryBatteryLevel(1, for: RemoteProfiles.siriRemote4)
        model.setConnected(true)
        XCTAssertNil(model.batteryLevel)
        model.setAccessoryBatteryLevel(0, for: RemoteProfiles.siriRemote4)
        XCTAssertEqual(model.batteryLevel, 0)
        model.setAccessoryBatteryLevel(nil, for: RemoteProfiles.siriRemote4)
        XCTAssertNil(model.batteryLevel)
    }

    func testSiriBatteryCallbacksCannotChangeOtherRemotesBLEReadings() {
        let suite = "RcHarness.RemoteSelectionTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        for remote in [RemoteProfiles.xiaomiRC001, RemoteProfiles.xiaomiRC003, RemoteProfiles.googleG9N9N] {
            model.selectRemoteProfile(remote.id)
            model.setConnected(true)
            model.setVoice(status: "已连接", ready: true, battery: 0.85)
            model.setAccessoryBatteryLevel(0.2, for: RemoteProfiles.siriRemote4)
            XCTAssertEqual(model.batteryLevel, 0.85, remote.id)
            model.setAccessoryBatteryLevel(nil, for: RemoteProfiles.siriRemote4)
            XCTAssertEqual(model.batteryLevel, 0.85, remote.id)
        }
    }

    func testSelectionClearsConnectionStatePersistsAndScopesKeyProfiles() {
        let suite = "RcHarness.RemoteSelectionTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let first = RemoteProfiles.xiaomiRC003
        let second = otherProfile()
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults,
                                         availableRemoteProfiles: [first, second])
        model.saveProfile(name: "仅第一款遥控器")
        let profiles = model.profiles
        model.setConnected(true)
        model.setInput(.buttonA, pressed: true)
        model.setVoice(status: "已连接", ready: true, battery: 0.78)
        model.setStreaming(true)
        model.editorVisible = true
        defaults.set(UUID().uuidString, forKey: SettingsKeys.voicePeripheralUUID)
        var switches: [String] = []
        model.onRemoteProfileChange = { profile in
            switches.append(profile.id)
            XCTAssertFalse(model.isConnected)
            XCTAssertFalse(model.voiceReady)
            XCTAssertFalse(model.isStreaming)
            XCTAssertNil(model.batteryLevel)
            XCTAssertTrue(model.pressedInputs.isEmpty)
            XCTAssertFalse(model.editorVisible)
        }

        model.selectRemoteProfile(second.id)
        XCTAssertEqual(switches, [second.id])
        XCTAssertEqual(model.remoteProfile, second)
        model.setConnected(true)
        XCTAssertNil(model.batteryLevel, "The new remote must not inherit the previous remote's battery")
        XCTAssertFalse(model.profiles.contains { $0.name == "仅第一款遥控器" })
        XCTAssertNil(defaults.string(forKey: SettingsKeys.voicePeripheralUUID))
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults,
                                            availableRemoteProfiles: [first, second])
        XCTAssertEqual(restored.remoteProfile, second)
        model.selectRemoteProfile(second.id)
        model.selectRemoteProfile("unknown-adapter")
        XCTAssertEqual(switches, [second.id])
        XCTAssertEqual(model.remoteProfile, second)
        model.selectRemoteProfile(first.id)
        XCTAssertEqual(model.profiles, profiles)
    }

    func testUnavailableSavedAdapterFallsBackToSupportedProfile() {
        let suite = "RcHarness.RemoteSelectionTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        defaults.set("google-gy3le", forKey: SettingsKeys.selectedRemoteProfileID)
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(model.remoteProfile, RemoteProfiles.xiaomiRC003)
        XCTAssertEqual(model.availableRemoteProfiles, RemoteProfiles.all)
        XCTAssertEqual(model.availableRemoteProfiles.map(\.id), [
            "xiaomi-rc001", "xiaomi-rc003-ms", "google-g9n9n", "g10s-pro-bt",
            "apple-siri-remote-2", "apple-siri-remote-3", "apple-siri-remote-4"
        ])
    }

    private func otherProfile() -> RemoteProfile {
        let reference = RemoteProfiles.xiaomiRC003
        return RemoteProfile(id: "test-adapter", displayName: "Test Remote", shortName: "Test Remote",
                             model: "Test", keyProfilePrefix: "TEST-", vendorID: reference.vendorID, productID: reference.productID,
                             voiceModelNumbers: [], supportsVoiceTap: false, bluetoothNames: [],
                             bluetoothNameFragments: [], inputs: reference.inputs)
    }
}
