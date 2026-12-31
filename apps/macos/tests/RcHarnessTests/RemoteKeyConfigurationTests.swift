import XCTest
@testable import RcHarness

@MainActor
final class RemoteKeyConfigurationTests: XCTestCase {
    private var defaults: UserDefaults!
    private var suite: String!

    override func setUp() async throws {
        suite = "RcHarness.RemoteKeyConfigurationTests." + UUID().uuidString
        defaults = UserDefaults(suiteName: suite)!
    }

    override func tearDown() async throws {
        defaults.removePersistentDomain(forName: suite)
    }

    func testRemovedScreenshotActionDoesNotDiscardSavedRemoteConfigurations() throws {
        let original = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        original.saveProfile(name: "工作")
        let savedID = try XCTUnwrap(original.selectedProfileID)
        original.update(ButtonMapping(action: .paste), for: .buttonA, trigger: .single)
        original.bindProfile(savedID, to: "chatgpt")
        original.update(ButtonMapping(action: .copy), for: .power, trigger: .double)
        original.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        original.saveProfile(name: "Google 方案")
        let expected = original.keyConfigurationsForBackup()
        let data = try JSONEncoder().encode(expected)
        let oldJSON = String(decoding: data, as: UTF8.self)
            .replacingOccurrences(of: "\"action\":\"copy\"", with: "\"action\":\"screenshot\"")
        XCTAssertNotEqual(oldJSON, String(decoding: data, as: UTF8.self))
        try SettingsStorage.commitConfigurationValues(
            [SettingsKeys.Stored.remoteKeyConfigurations: Data(oldJSON.utf8)], recovery: nil, defaults: defaults
        )

        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.profiles, expected[RemoteProfiles.googleG9N9N.id]?.profiles)
        restored.selectRemoteProfile(RemoteProfiles.xiaomiRC003.id)
        XCTAssertEqual(restored.boundHarnesses(for: savedID).map(\.id), ["chatgpt"])
        XCTAssertEqual(restored.profiles.first { $0.id == savedID }?.mapping[.buttonA].action, .paste)
        XCTAssertEqual(restored.effectiveMapping[.power, .double].action, .disabled)
    }

    func testSchemesBindingsAndGlobalsAreIsolatedAndPersistWithoutSwitchingAway() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.saveProfile(name: "工作")
        let xiaomiID = try XCTUnwrap(model.selectedProfileID)
        model.update(ButtonMapping(action: .copy), for: .buttonA, trigger: .single)
        model.bindProfile(xiaomiID, to: "chatgpt")
        model.setGlobalInput(.menu)
        model.update(ButtonMapping(action: .paste), for: .menu, trigger: .double)
        model.activateHarness("chatgpt")
        let xiaomiSchemes = model.profiles

        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        XCTAssertFalse(model.profiles.contains { $0.id == xiaomiID })
        XCTAssertNil(model.profileNameError("工作"))
        XCTAssertFalse(model.bindProfile(xiaomiID, to: "chatgpt"))
        XCTAssertNil(model.duplicateProfile(xiaomiID))
        let selected = model.selectedProfileID
        model.activateProfile(xiaomiID)
        XCTAssertEqual(model.selectedProfileID, selected)
        XCTAssertEqual(model.globalButtons.input, .power)
        model.saveProfile(name: "工作")
        let googleID = try XCTUnwrap(model.selectedProfileID)
        model.update(ButtonMapping(action: .paste), for: .buttonA, trigger: .single)
        model.bindProfile(googleID, to: "chatgpt")
        model.setGlobalInput(.youtube)
        model.activateHarness("chatgpt")

        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.remoteProfile, RemoteProfiles.googleG9N9N)
        XCTAssertEqual(restored.selectedProfileID, googleID)
        XCTAssertEqual(restored.selectedHarnessID, "chatgpt")
        XCTAssertEqual(restored.mapping[.buttonA].action, .paste)
        XCTAssertEqual(restored.globalButtons.input, .youtube)
        restored.selectRemoteProfile(RemoteProfiles.xiaomiRC003.id)
        XCTAssertEqual(restored.profiles, xiaomiSchemes)
        XCTAssertEqual(restored.selectedProfileID, xiaomiID)
        XCTAssertEqual(restored.selectedHarnessID, "chatgpt")
        XCTAssertEqual(restored.mapping[.buttonA].action, .copy)
        XCTAssertEqual(restored.globalButtons.input, .menu)
        XCTAssertEqual(restored.effectiveMapping[.menu, .double].action, .paste)
        restored.matchApplication(nil, bundleIdentifier: "com.openai.codex")
        XCTAssertEqual(restored.runtimeProfileID, xiaomiID)
        XCTAssertEqual(restored.runtimeMapping[.buttonA].action, .copy)
        restored.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        XCTAssertEqual(restored.runtimeProfileID, googleID)
        XCTAssertEqual(restored.runtimeMapping[.buttonA].action, .paste)
    }

    func testDefaultMappingAndIntentionalUnbindingAreIndependent() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.update(ButtonMapping(action: .copy), for: .buttonA, trigger: .double)
        model.bindProfile(nil, to: "chatgpt")
        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        XCTAssertEqual(model.mapping[.buttonA, .double].action, .macro)
        XCTAssertNotNil(model.harnesses.first { $0.id == "chatgpt" }?.profileID)
        model.update(ButtonMapping(action: .paste), for: .buttonA, trigger: .double)
        model.selectRemoteProfile(RemoteProfiles.xiaomiRC003.id)
        XCTAssertEqual(model.mapping[.buttonA, .double].action, .copy)
        XCTAssertNil(model.harnesses.first { $0.id == "chatgpt" }?.profileID)
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertNil(restored.harnesses.first { $0.id == "chatgpt" }?.profileID)
        restored.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        XCTAssertEqual(restored.mapping[.buttonA, .double].action, .paste)
    }

    func testChangingDefaultMovesDeletionProtectionAndPreservesActiveHarness() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let remoteID = model.remoteProfile.id
        model.saveProfile(name: "新默认")
        let newDefault = try XCTUnwrap(model.selectedProfileID)
        model.update(ButtonMapping(action: .paste), for: .buttonA, trigger: .single)
        model.activateHarness("chatgpt")
        let harnessProfile = try XCTUnwrap(model.selectedProfileID)
        model.setDefaultProfile(newDefault)
        XCTAssertEqual(model.selectedHarnessID, "chatgpt")
        XCTAssertEqual(model.selectedProfileID, harnessProfile)
        XCTAssertFalse(model.deleteConfigurationObject(.profile(newDefault, remoteID: remoteID)))
        XCTAssertFalse(model.canDeleteProfile(SavedKeyProfile.defaultID))
        XCTAssertFalse(model.deleteConfigurationObject(.profile(SavedKeyProfile.defaultID, remoteID: remoteID)))

        model.matchApplication(nil, bundleIdentifier: "example.unbound")
        XCTAssertEqual(model.runtimeProfileID, newDefault)
        XCTAssertEqual(model.runtimeMapping[.buttonA].action, .paste)
        model.setDefaultProfile(SavedKeyProfile.defaultID)
        XCTAssertEqual(model.runtimeProfileID, SavedKeyProfile.defaultID)
        XCTAssertEqual(model.selectedProfileID, harnessProfile)
        XCTAssertTrue(model.canDeleteProfile(newDefault))
        model.setDefaultProfile(newDefault)
        model.saveProfile(name: "可删除方案")
        let deletableID = try XCTUnwrap(model.selectedProfileID)
        model.setDefaultProfile(deletableID)
        model.setDefaultProfile(newDefault)
        model.activateProfile(deletableID)
        XCTAssertTrue(model.deleteConfigurationObject(.profile(deletableID, remoteID: remoteID)))
        XCTAssertEqual(model.selectedProfileID, newDefault)

        let restarted = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restarted.defaultProfileID, newDefault)
        XCTAssertTrue(restarted.profiles.contains { $0.id == SavedKeyProfile.defaultID })
        XCTAssertFalse(restarted.canDeleteProfile(SavedKeyProfile.defaultID))
        XCTAssertFalse(restarted.profiles.contains { $0.id == deletableID })
        XCTAssertEqual(restarted.defaultMapping[.buttonA].action, .paste)
        model.undoDeletion()
        XCTAssertEqual(model.selectedProfileID, deletableID)
        XCTAssertEqual(model.defaultProfileID, newDefault)
    }

    func testLegacySchemesMigrateToSelectedRemoteOnly() throws {
        let legacy = SavedKeyProfile(name: "旧方案", mapping: .defaults)
        var chatgpt = HarnessConfiguration.defaults[0]
        chatgpt.profileID = legacy.id
        SettingsStorage.save([legacy], SettingsKeys.Stored.profiles, defaults: defaults)
        SettingsStorage.save([chatgpt], SettingsKeys.Stored.harnesses, defaults: defaults)
        defaults.set(RemoteProfiles.googleG9N9N.id, forKey: SettingsKeys.selectedRemoteProfileID)
        defaults.set(legacy.id.uuidString, forKey: SettingsKeys.selectedProfileID)
        defaults.set(2, forKey: SettingsKeys.profileBindingsVersion)
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(model.selectedProfileID, legacy.id)
        XCTAssertEqual(model.boundHarnesses(for: legacy.id).map(\.id), ["chatgpt"])
        model.selectRemoteProfile(RemoteProfiles.xiaomiRC003.id)
        XCTAssertFalse(model.profiles.contains { $0.id == legacy.id })
        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        XCTAssertTrue(model.profiles.contains(legacy))
    }

    func testBackupRestoresAllRemoteSchemesRegardlessOfSelectedRemote() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.saveProfile(name: "小米方案")
        let xiaomiID = try XCTUnwrap(model.selectedProfileID)
        model.bindProfile(xiaomiID, to: "cursor")
        model.setDefaultProfile(xiaomiID)
        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        XCTAssertEqual(model.defaultProfileID, SavedKeyProfile.defaultID)
        model.setDefaultProfile(xiaomiID)
        XCTAssertEqual(model.defaultProfileID, SavedKeyProfile.defaultID)
        model.saveProfile(name: "Google 方案")
        let googleID = try XCTUnwrap(model.selectedProfileID)
        model.bindProfile(googleID, to: "cursor")
        model.setDefaultProfile(googleID)
        model.setGlobalInput(.netflix)
        let backup = try JSONDecoder().decode(SettingsBackup.self, from: JSONEncoder().encode(model.configurationBackup()))
        XCTAssertEqual(backup.remoteKeyConfigurations?.count, 2)
        model.selectRemoteProfile(RemoteProfiles.xiaomiRC003.id)
        try model.applyConfiguration(backup)
        XCTAssertEqual(model.defaultProfileID, xiaomiID)
        XCTAssertEqual(model.selectedProfileID, xiaomiID)
        XCTAssertTrue(model.profiles.contains { $0.id == xiaomiID })
        XCTAssertFalse(model.profiles.contains { $0.id == googleID })
        XCTAssertEqual(model.boundHarnesses(for: xiaomiID).map(\.id), ["cursor"])
        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        XCTAssertEqual(model.defaultProfileID, googleID)
        XCTAssertFalse(model.canDeleteProfile(googleID))
        XCTAssertTrue(model.profiles.contains { $0.id == googleID })
        XCTAssertFalse(model.profiles.contains { $0.id == xiaomiID })
        XCTAssertEqual(model.boundHarnesses(for: googleID).map(\.id), ["cursor"])
        XCTAssertEqual(model.globalButtons.input, .netflix)
        model.selectRemoteProfile(RemoteProfiles.xiaomiRC001.id)
        try model.applyConfiguration(backup)
        XCTAssertFalse(model.profiles.contains { $0.id == googleID || $0.id == xiaomiID })
    }
}
