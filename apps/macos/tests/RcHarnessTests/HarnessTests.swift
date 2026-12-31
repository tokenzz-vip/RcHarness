import XCTest
@testable import RcHarness

@MainActor
final class HarnessTests: XCTestCase {
    private var defaults: UserDefaults!
    private var suiteName: String!

    override func setUp() async throws {
        suiteName = "RcHarness.HarnessTests." + UUID().uuidString
        defaults = UserDefaults(suiteName: suiteName)!
    }

    override func tearDown() async throws {
        defaults.removePersistentDomain(forName: suiteName)
    }

    private func makeProfile(_ model: RemoteDashboardModel, name: String = "工作") -> UUID {
        model.saveProfile(name: name)
        return model.selectedProfileID!
    }

    func testOpenCodeUpgradeImportAndForegroundMatchingPreserveExistingConfiguration() throws {
        var mapping = RemoteMapping.defaults
        mapping[.buttonA] = ButtonMapping(action: .copy)
        let profile = SavedKeyProfile(name: "已有方案", mapping: mapping)
        var previous = HarnessConfiguration.defaults.filter { $0.id != "opencode" }
        for index in previous.indices { previous[index].didInitializeDefaultProfile = true }
        previous[0].profileID = profile.id
        previous[1].isEnabled = false
        SettingsStorage.save([profile], SettingsKeys.Stored.profiles, defaults: defaults)
        SettingsStorage.save(previous, SettingsKeys.Stored.harnesses, defaults: defaults)
        defaults.set(2, forKey: SettingsKeys.profileBindingsVersion)
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let legacy = SettingsBackup(mapping: .defaults, profiles: [profile], macros: [], phrases: [], harnesses: previous)

        for importing in [false, true] {
            if importing { try model.applyConfiguration(legacy) }
            XCTAssertEqual(Array(model.harnesses.dropLast()), previous)
            XCTAssertEqual(model.profiles.first { $0.id == profile.id }, profile)
            let harness = try XCTUnwrap(model.harnesses.last)
            XCTAssertEqual(harness.id, "opencode")
            XCTAssertEqual(harness.bundleIdentifier, "ai.opencode.desktop")
            XCTAssertTrue(harness.isBuiltIn)
            XCTAssertTrue(harness.didInitializeDefaultProfile)
            let generated = try XCTUnwrap(model.profiles.first { $0.id == harness.profileID })
            XCTAssertEqual(generated.name, "OpenCode 按键方案")
            XCTAssertEqual(generated.mapping, harness.defaultMapping(macros: model.macros, remoteProfile: model.remoteProfile))
            XCTAssertEqual(model.profiles.filter { $0.name == generated.name }.count, 1)
            model.matchApplication("/Applications/OpenCode.app", bundleIdentifier: "AI.OPENCODE.DESKTOP")
            XCTAssertEqual(model.runtimeHarnessID, harness.id)
            XCTAssertEqual(model.runtimeProfileID, generated.id)
            XCTAssertEqual(model.runtimeMapping, model.globalButtons.applying(to: generated.mapping, profile: model.remoteProfile))
            XCTAssertFalse(harness.matches(applicationPath: "/Applications/OpenCode.app", bundleIdentifier: "other.app"))
        }
        let generatedID = try XCTUnwrap(model.harnesses.last?.profileID)
        XCTAssertTrue(model.bindProfile(nil, to: "opencode"))
        XCTAssertFalse(model.canDeleteProfile(generatedID))
        let backup = try JSONDecoder().decode(SettingsBackup.self, from: JSONEncoder().encode(model.configurationBackup()))
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        try restored.applyConfiguration(backup)
        XCTAssertEqual(restored.harnesses, model.harnesses)
        XCTAssertEqual(restored.profiles, model.profiles)
        XCTAssertNil(restored.harnesses.last?.profileID)
    }

    func testExistingCustomOpenCodeIsPreservedWithoutAddingDuplicateBuiltIn() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let profile = SavedKeyProfile(name: "我的 OpenCode", mapping: .defaults)
        let custom = HarnessConfiguration(id: "my-opencode", name: "我的工具", bundleIdentifier: "AI.OPENCODE.DESKTOP",
                                          applicationPath: "/Applications/OpenCode.app", isEnabled: false, profileID: profile.id)
        try model.applyConfiguration(SettingsBackup(mapping: .defaults, profiles: [profile], macros: [], phrases: [], harnesses: [custom]))
        XCTAssertEqual(model.harnesses.first, custom)
        XCTAssertFalse(model.harnesses.contains { $0.id == "opencode" })
        XCTAssertEqual(RemoteDashboardModel(mapping: .defaults, defaults: defaults).harnesses, model.harnesses)
    }

    func testWorkBuddyMatchesCurrentAndLegacyAppsAndPreservesBindingAfterRestart() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let harness = try XCTUnwrap(model.harnesses.first { $0.id == "workbuddy" })
        XCTAssertEqual(harness.bundleIdentifier, "com.tencent.workbuddy.mac")
        XCTAssertTrue(harness.isBuiltIn)
        XCTAssertTrue(harness.isEnabled)
        let initialProfileID = try XCTUnwrap(harness.profileID)
        let initialProfile = try XCTUnwrap(model.profiles.first { $0.id == initialProfileID })
        XCTAssertEqual(initialProfile.name, "WorkBuddy 按键方案")
        XCTAssertEqual(initialProfile.mapping, harness.defaultMapping(macros: model.macros, remoteProfile: model.remoteProfile))
        XCTAssertTrue(harness.didInitializeDefaultProfile)
        XCTAssertEqual(model.selectedProfileID, SavedKeyProfile.defaultID)
        let profile = makeProfile(model)
        model.update(ButtonMapping(action: .copy), for: .buttonA, trigger: .single)
        XCTAssertTrue(model.bindProfile(profile, to: harness.id))
        for identifier in ["com.tencent.workbuddy.mac", "COM.WORKBUDDY.WORKBUDDY"] {
            model.matchApplication("/Applications/WorkBuddy.app", bundleIdentifier: identifier)
            XCTAssertEqual(model.runtimeHarnessID, harness.id)
            XCTAssertEqual(model.runtimeProfileID, profile)
            XCTAssertEqual(model.runtimeMapping[.buttonA].action, .copy)
        }
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.harnesses, model.harnesses)
        XCTAssertNil(restored.runtimeHarnessID)
        XCTAssertNil(restored.runtimeProfileID)
        restored.setHarnessEnabled(harness.id, enabled: false)
        restored.matchApplication(nil, bundleIdentifier: "com.tencent.workbuddy.mac")
        XCTAssertNil(restored.runtimeHarnessID)
        XCTAssertEqual(restored.harnesses.first { $0.id == harness.id }?.profileID, profile)
        XCTAssertFalse(harness.matches(applicationPath: "/Applications/WorkBuddy.app", bundleIdentifier: "other.app"))
    }

    func testExistingConfigurationAndImportGainWorkBuddyOnlyOnce() throws {
        let profile = SavedKeyProfile(name: "已有方案", mapping: .defaults)
        var previous = HarnessConfiguration.defaults.filter { $0.id != "workbuddy" }
        previous[0].profileID = profile.id
        previous[1].isEnabled = false
        SettingsStorage.save([profile], SettingsKeys.Stored.profiles, defaults: defaults)
        SettingsStorage.save(previous, SettingsKeys.Stored.harnesses, defaults: defaults)
        defaults.set(2, forKey: SettingsKeys.profileBindingsVersion)
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        func assertPreviousHarnessesPreserved() throws {
            for original in previous {
                let current = try XCTUnwrap(model.harnesses.first { $0.id == original.id })
                var expected = original
                expected.didInitializeDefaultProfile = true
                if expected.profileID == nil {
                    expected.profileID = try XCTUnwrap(current.profileID)
                    XCTAssertEqual(model.profiles.first { $0.id == current.profileID }?.name, original.name + " 按键方案")
                }
                XCTAssertEqual(current, expected)
            }
        }
        try assertPreviousHarnessesPreserved()
        XCTAssertEqual(model.harnesses.last?.id, "workbuddy")
        let workBuddyProfileID = try XCTUnwrap(model.harnesses.last?.profileID)
        XCTAssertEqual(model.profiles.first { $0.id == workBuddyProfileID }?.name, "WorkBuddy 按键方案")
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.harnesses, model.harnesses)
        try model.applyConfiguration(SettingsBackup(mapping: .defaults, profiles: [profile], macros: [], phrases: [], harnesses: previous))
        try assertPreviousHarnessesPreserved()
        XCTAssertEqual(model.harnesses.last?.id, "workbuddy")
        XCTAssertEqual(model.profiles.filter { $0.name == "WorkBuddy 按键方案" }.count, 1)
        XCTAssertEqual(RemoteDashboardModel(mapping: .defaults, defaults: defaults).harnesses, model.harnesses)
    }

    func testPreviouslyAddedWorkBuddyGainsIndependentDefaultsWithoutChangingGlobalsOrSelection() throws {
        let profile = SavedKeyProfile(name: "我的输入", mapping: .defaults)
        var workBuddy = try XCTUnwrap(HarnessConfiguration.defaults.first { $0.id == "workbuddy" })
        workBuddy.isEnabled = false
        // Encode the previous schema, where WorkBuddy had no default-profile marker.
        var json = try XCTUnwrap(JSONSerialization.jsonObject(with: JSONEncoder().encode(workBuddy)) as? [String: Any])
        json.removeValue(forKey: "didInitializeDefaultProfile")
        defaults.set(try JSONSerialization.data(withJSONObject: [json]), forKey: "RcHarness.harnesses")
        SettingsStorage.save([profile], SettingsKeys.Stored.profiles, defaults: defaults)
        var globals = GlobalButtonSettings().normalized()
        globals.voice = ButtonMapping(action: .fn)
        globals.voiceFnTap = true
        SettingsStorage.save(globals, SettingsKeys.Stored.globalButtons, defaults: defaults)
        defaults.set(profile.id.uuidString, forKey: SettingsKeys.selectedProfileID)
        defaults.set(2, forKey: SettingsKeys.profileBindingsVersion)

        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let harness = try XCTUnwrap(model.harnesses.first)
        let generated = try XCTUnwrap(model.profiles.first { $0.id == harness.profileID })
        XCTAssertEqual(generated.name, "WorkBuddy 按键方案")
        XCTAssertEqual(generated.mapping, harness.defaultMapping(macros: model.macros, remoteProfile: model.remoteProfile))
        XCTAssertFalse(harness.isEnabled)
        XCTAssertEqual(model.selectedProfileID, profile.id)
        XCTAssertNil(model.selectedHarnessID)
        XCTAssertEqual(model.globalButtons, globals.normalized())
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.profiles, model.profiles)
        XCTAssertEqual(restored.harnesses, model.harnesses)
    }

    func testWorkBuddyInitializationPreservesExistingBindingAndConflictingProfileNames() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        var mapping = RemoteMapping.defaults
        mapping[.buttonA] = ButtonMapping(action: .paste)
        let existing = SavedKeyProfile(name: "WorkBuddy 按键方案", mapping: mapping)
        var harness = try XCTUnwrap(HarnessConfiguration.defaults.first { $0.id == "workbuddy" })
        harness.profileID = existing.id
        try model.applyConfiguration(SettingsBackup(mapping: .defaults, profiles: [existing], macros: [], phrases: [], harnesses: [harness]))
        XCTAssertEqual(model.profiles.count, HarnessConfiguration.defaults.count + 1)
        XCTAssertEqual(model.profiles.first { $0.id == existing.id }, existing)
        XCTAssertEqual(model.harnesses.first?.profileID, existing.id)
        XCTAssertEqual(model.harnesses.first?.didInitializeDefaultProfile, true)

        harness.profileID = nil
        try model.applyConfiguration(SettingsBackup(mapping: .defaults, profiles: [existing], macros: [], phrases: [], harnesses: [harness]))
        let generatedID = try XCTUnwrap(model.harnesses.first?.profileID)
        XCTAssertNotEqual(generatedID, existing.id)
        let generated = try XCTUnwrap(model.profiles.first { $0.id == generatedID })
        XCTAssertEqual(generated.name, "WorkBuddy 按键方案 2")
        XCTAssertEqual(generated.mapping, harness.defaultMapping(macros: model.macros, remoteProfile: model.remoteProfile))
        XCTAssertEqual(model.profiles.first { $0.id == existing.id }, existing)
    }

    func testUnboundWorkBuddyDefaultProfileRemainsProtectedAcrossRestartAndBackup() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let profileID = try XCTUnwrap(model.harnesses.first { $0.id == "workbuddy" }?.profileID)
        XCTAssertTrue(model.bindProfile(nil, to: "workbuddy"))
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertNil(restored.harnesses.first { $0.id == "workbuddy" }?.profileID)
        XCTAssertEqual(restored.profiles, model.profiles)
        let backup = try JSONDecoder().decode(SettingsBackup.self, from: JSONEncoder().encode(model.configurationBackup()))
        try model.applyConfiguration(backup)
        XCTAssertNil(model.harnesses.first { $0.id == "workbuddy" }?.profileID)
        XCTAssertEqual(model.profiles, restored.profiles)

        XCTAssertTrue(model.bindProfile(profileID, to: "workbuddy"))
        XCTAssertFalse(model.canDeleteProfile(profileID))
        model.deleteProfile(profileID)
        XCTAssertEqual(model.harnesses.first { $0.id == "workbuddy" }?.profileID, profileID)
        XCTAssertTrue(model.profiles.contains { $0.id == profileID })
        XCTAssertTrue(model.bindProfile(nil, to: "workbuddy"))
        XCTAssertFalse(model.canDeleteProfile(profileID))
        model.deleteProfile(profileID)
        XCTAssertEqual(model.profiles, restored.profiles)
        let afterUnbinding = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertNil(afterUnbinding.harnesses.first { $0.id == "workbuddy" }?.profileID)
        XCTAssertFalse(afterUnbinding.canDeleteProfile(profileID))
        afterUnbinding.deleteProfile(profileID)
        XCTAssertEqual(afterUnbinding.profiles, restored.profiles)
        try model.applyConfiguration(backup)
        XCTAssertFalse(model.canDeleteProfile(profileID))
        model.deleteProfile(profileID)
        XCTAssertEqual(model.profiles, restored.profiles)
    }

    func testUnboundBuiltInNamesAreProtectedAfterImportAndRestart() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let names = HarnessConfiguration.defaults.map(\.name)
        let profiles = names.flatMap { name in
            [name, name + " 按键方案", " \(name.lowercased()) \n", " \(name.lowercased()) 按键方案 \n"]
                .map { SavedKeyProfile(name: $0, mapping: .defaults) }
        }
        var harnesses = HarnessConfiguration.defaults
        for index in harnesses.indices {
            harnesses[index].isEnabled = false
            harnesses[index].didInitializeDefaultProfile = true
        }
        try model.applyConfiguration(SettingsBackup(mapping: .defaults, profiles: profiles, macros: [], phrases: [], harnesses: harnesses))
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        for dashboard in [model, restored] {
            let originalProfiles = dashboard.profiles
            for profile in profiles {
                XCTAssertTrue(dashboard.boundHarnesses(for: profile.id).isEmpty)
                XCTAssertFalse(dashboard.canDeleteProfile(profile.id), profile.name)
                dashboard.deleteProfile(profile.id)
            }
            XCTAssertEqual(dashboard.profiles, originalProfiles)
        }
    }

    func testExistingWorkBuddyEntriesArePreservedWithoutDuplicatesOnImportAndRestart() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let profile = SavedKeyProfile(name: "我的方案", mapping: .defaults)
        for identifier in ["com.tencent.workbuddy.mac", "COM.WORKBUDDY.WORKBUDDY"] {
            let existing = HarnessConfiguration(id: "my-workbuddy", name: "我的 WorkBuddy", bundleIdentifier: identifier,
                                                applicationPath: "/Applications/WorkBuddy.app", isEnabled: false, profileID: profile.id)
            try model.applyConfiguration(SettingsBackup(mapping: .defaults, profiles: [profile], macros: [], phrases: [], harnesses: [existing]))
            XCTAssertEqual(model.harnesses.filter { $0.id == existing.id }, [existing])
            XCTAssertFalse(model.harnesses.contains { $0.id == "workbuddy" })
            XCTAssertEqual(model.harnesses.count, HarnessConfiguration.defaults.count)
            XCTAssertEqual(RemoteDashboardModel(mapping: .defaults, defaults: defaults).harnesses, model.harnesses)
        }
    }

    func testRenamedBuiltInImportPreservesDisabledStateAndLegacyMapping() throws {
        var mapping = RemoteMapping.defaults
        mapping[.power] = ButtonMapping(action: .paste)
        let legacy = HarnessConfiguration(id: "codex", name: "Codex",
                                          bundleIdentifier: "com.openai.codex", isEnabled: false,
                                          legacyMapping: mapping, hasLegacyMapping: true)
        let backup = SettingsBackup(version: 1, mapping: .defaults, profiles: [], macros: [], phrases: [], harnesses: [legacy])
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        try model.applyConfiguration(backup)
        let harness = try XCTUnwrap(model.harnesses.first)
        XCTAssertEqual(harness.id, "chatgpt")
        XCTAssertFalse(harness.isEnabled)
        XCTAssertEqual(model.profiles.first(where: { $0.id == harness.profileID })?.mapping, mapping)
        model.matchApplication(nil, bundleIdentifier: "com.openai.codex")
        XCTAssertNil(model.runtimeHarnessID)
    }

    func testSchemeOwnsMappingsAndBindingRestoresAfterRestart() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.update(ButtonMapping(action: .paste), for: .buttonA, trigger: .single)
        let profile = makeProfile(model)
        XCTAssertTrue(model.bindProfile(profile, to: "chatgpt"))
        model.activateHarness("chatgpt")
        model.update(ButtonMapping(action: .copy), for: .buttonA, trigger: .single)
        model.update(ButtonMapping(action: .escape), for: .power, trigger: .single)
        XCTAssertEqual(model.profiles.first(where: { $0.id == profile })?.mapping[.power, .single].action, .disabled)
        XCTAssertEqual(model.effectiveMapping[.power, .single].action, .escape)
        // The legacy mapping stored on Harness is no longer edited or used.
        XCTAssertEqual(model.harnesses.first(where: { $0.id == "chatgpt" })?.legacyMapping[.buttonA].action, .enter)
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.selectedHarnessID, "chatgpt")
        XCTAssertEqual(restored.selectedProfileID, profile)
        XCTAssertEqual(restored.mapping[.buttonA].action, .copy)
        XCTAssertEqual(restored.effectiveMapping[.power, .single].action, .escape)
        restored.activateProfile(nil)
        XCTAssertEqual(restored.mapping[.buttonA].action, .paste)
    }

    func testSharedBindingAllowsEveryHarnessAndReplacementOrUnbindingIsIndependent() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let first = makeProfile(model, name: "方案一")
        let second = makeProfile(model, name: "方案二")
        for harness in model.harnesses {
            XCTAssertTrue(model.bindProfile(first, to: harness.id))
        }
        XCTAssertEqual(model.boundHarnesses(for: first).map(\.id), model.harnesses.map(\.id))
        model.activateHarness("chatgpt")
        XCTAssertTrue(model.bindProfile(second, to: "chatgpt"))
        XCTAssertEqual(model.selectedProfileID, second)
        XCTAssertEqual(model.boundHarnesses(for: first).map(\.id), ["claude", "cursor", "deepseek", "workbuddy", "opencode"])
        XCTAssertEqual(model.boundHarnesses(for: second).map(\.id), ["chatgpt"])
        XCTAssertTrue(model.bindProfile(nil, to: "cursor"))
        XCTAssertEqual(model.selectedHarnessID, "chatgpt")
        XCTAssertEqual(model.boundHarnesses(for: first).map(\.id), ["claude", "deepseek", "workbuddy", "opencode"])
        XCTAssertTrue(model.bindProfile(nil, to: "chatgpt"))
        XCTAssertNil(model.selectedHarnessID)
        XCTAssertEqual(model.selectedProfileID, SavedKeyProfile.defaultID)
        XCTAssertTrue(model.boundHarnesses(for: second).isEmpty)
        XCTAssertTrue(model.bindProfile(SavedKeyProfile.defaultID, to: "chatgpt"))
        XCTAssertTrue(model.bindProfile(SavedKeyProfile.defaultID, to: "claude"))
        XCTAssertFalse(model.bindProfile(UUID(), to: "chatgpt"))
        XCTAssertFalse(model.bindProfile(first, to: "missing-harness"))
        XCTAssertEqual(model.boundHarnesses(for: SavedKeyProfile.defaultID).map(\.id), ["chatgpt", "claude"])
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.harnesses, model.harnesses)
    }

    func testSharedProfileEditsApplyWhenSwitchingBetweenHarnesses() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let profile = makeProfile(model)
        model.bindProfile(profile, to: "chatgpt")
        model.bindProfile(profile, to: "cursor")
        model.matchApplication(nil, bundleIdentifier: "com.openai.codex")
        model.update(ButtonMapping(action: .copy), for: .buttonA, trigger: .double)
        var applied: RemoteMapping?
        model.onMappingChange = { applied = $0 }
        model.matchApplication(nil, bundleIdentifier: "com.todesktop.230313mzl4w4u92")
        XCTAssertEqual(model.runtimeHarnessID, "cursor")
        XCTAssertEqual(model.runtimeProfileID, profile)
        XCTAssertEqual(applied?[.buttonA, .double].action, .copy)
        model.update(ButtonMapping(action: .paste), for: .power, trigger: .single)
        model.matchApplication(nil, bundleIdentifier: "com.openai.codex")
        XCTAssertEqual(model.runtimeHarnessID, "chatgpt")
        XCTAssertEqual(applied?[.power, .single].action, .paste)
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.boundHarnesses(for: profile).map(\.id), ["chatgpt", "cursor"])
        restored.activateHarness("cursor")
        XCTAssertEqual(restored.mapping[.buttonA, .double].action, .copy)
        XCTAssertEqual(restored.effectiveMapping[.power, .single].action, .paste)
    }

    func testAutoSwitchUsesOnlyEnabledBoundHarnessAndFallsBackToDefault() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let profile = makeProfile(model)
        model.update(ButtonMapping(action: .copy), for: .buttonA, trigger: .single)
        XCTAssertTrue(model.bindProfile(profile, to: "chatgpt"))
        model.matchApplication("/Applications/ChatGPT.app", bundleIdentifier: "com.openai.codex")
        XCTAssertEqual(model.runtimeHarnessID, "chatgpt")
        XCTAssertEqual(model.runtimeProfileID, profile)
        XCTAssertEqual(model.runtimeMapping[.buttonA].action, .copy)
        XCTAssertTrue(model.bindProfile(nil, to: "cursor"))
        model.matchApplication("/Applications/Cursor.app", bundleIdentifier: "com.todesktop.230313mzl4w4u92")
        XCTAssertNil(model.runtimeHarnessID)
        XCTAssertEqual(model.runtimeProfileID, SavedKeyProfile.defaultID)
        model.activateHarness("chatgpt")
        model.setHarnessEnabled("chatgpt", enabled: false)
        model.matchApplication("/Applications/ChatGPT.app", bundleIdentifier: "com.openai.codex")
        XCTAssertEqual(model.runtimeProfileID, SavedKeyProfile.defaultID)
        XCTAssertEqual(model.boundHarnesses(for: profile).map(\.id).first, "chatgpt")
        model.setHarnessEnabled("chatgpt", enabled: true)
        model.matchApplication(nil, bundleIdentifier: "com.openai.codex")
        XCTAssertEqual(model.runtimeProfileID, profile)
        model.matchApplication(nil, bundleIdentifier: "other.app")
        XCTAssertEqual(model.runtimeProfileID, SavedKeyProfile.defaultID)
    }

    func testMappingEditorKeepsTargetStableWhileReceivingRemoteAndAppEvents() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let profile = makeProfile(model)
        model.bindProfile(profile, to: "chatgpt")
        model.activateHarness("chatgpt")
        model.matchApplication(nil, bundleIdentifier: "com.openai.codex")
        model.openButtonEditor(.dpadDown)
        var draft = MappingEditorDraft(model: model)
        XCTAssertFalse(draft.isGlobal)
        draft.mapping[.dpadDown] = ButtonMapping(action: .copy)
        model.setInput(.buttonA, pressed: true)
        model.matchApplication(nil, bundleIdentifier: "other.app")
        XCTAssertEqual(model.runtimeProfileID, model.defaultProfileID)
        XCTAssertEqual(model.selectedInput, .dpadDown)
        XCTAssertEqual(model.selectedTrigger, .single)
        XCTAssertTrue(model.pressedInputs.contains(.buttonA))
        XCTAssertEqual(model.selectedProfileID, profile)
        let foregroundMapping = model.runtimeMapping
        XCTAssertTrue(model.saveMappingEditor(draft))
        XCTAssertEqual(model.runtimeMapping, foregroundMapping)
        model.editorVisible = false
        model.setInput(.buttonA, pressed: false)
        model.setInput(.dpadUp, pressed: true)
        XCTAssertEqual(model.selectedInput, .dpadUp)
        XCTAssertEqual(model.runtimeProfileID, SavedKeyProfile.defaultID)
        XCTAssertEqual(model.effectiveMapping[.dpadDown, .single].action, .copy)
        model.matchApplication(nil, bundleIdentifier: "com.openai.codex")
        XCTAssertEqual(model.runtimeMapping[.dpadDown, .single].action, .copy)
    }

    func testBoundProfileCannotBeDeletedUntilAllHarnessesUnbind() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let profile = makeProfile(model)
        model.update(ButtonMapping(action: .copy), for: .buttonA, trigger: .single)
        model.bindProfile(profile, to: "chatgpt")
        model.bindProfile(profile, to: "cursor")
        let customID = model.addHarness(applicationURL: URL(fileURLWithPath: "/tmp/RcHarness-Test-Editor.app"))
        model.bindProfile(profile, to: customID)
        model.setHarnessEnabled(customID, enabled: false)
        model.activateHarness("chatgpt")
        let originalProfiles = model.profiles
        let originalHarnesses = model.harnesses
        var mappingChanges = 0
        model.onMappingChange = { _ in mappingChanges += 1 }
        XCTAssertFalse(model.canDeleteProfile(profile))
        model.deleteProfile(profile)
        XCTAssertEqual(model.profiles, originalProfiles)
        XCTAssertEqual(model.harnesses, originalHarnesses)
        XCTAssertEqual(model.selectedProfileID, profile)
        XCTAssertEqual(model.selectedHarnessID, "chatgpt")
        XCTAssertEqual(model.mapping[.buttonA].action, .copy)
        XCTAssertEqual(mappingChanges, 0)
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.profiles, originalProfiles)
        XCTAssertEqual(restored.harnesses, originalHarnesses)
        let backup = try JSONDecoder().decode(SettingsBackup.self, from: JSONEncoder().encode(model.configurationBackup()))
        try restored.applyConfiguration(backup)
        XCTAssertFalse(restored.canDeleteProfile(profile))
        restored.deleteProfile(profile)
        XCTAssertEqual(restored.profiles, originalProfiles)
        XCTAssertEqual(restored.harnesses, originalHarnesses)

        model.bindProfile(nil, to: "chatgpt")
        model.bindProfile(nil, to: "cursor")
        XCTAssertFalse(model.canDeleteProfile(profile))
        model.deleteProfile(profile)
        XCTAssertEqual(model.harnesses.first { $0.id == customID }?.profileID, profile)
        XCTAssertTrue(model.profiles.contains { $0.id == profile })
        model.bindProfile(nil, to: customID)
        XCTAssertTrue(model.canDeleteProfile(profile))
        model.activateProfile(profile)
        model.deleteProfile(profile)
        XCTAssertFalse(model.profiles.contains { $0.id == profile })
        XCTAssertEqual(model.selectedProfileID, SavedKeyProfile.defaultID)
        XCTAssertEqual(model.mapping, model.defaultMapping)
        XCTAssertFalse(RemoteDashboardModel(mapping: .defaults, defaults: defaults).profiles.contains { $0.id == profile })
    }

    func testDefaultProfileIsProtectedAndUnboundDuplicateCanBeDeleted() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let originalProfiles = model.profiles
        XCTAssertFalse(model.canDeleteProfile(SavedKeyProfile.defaultID))
        model.deleteProfile(SavedKeyProfile.defaultID)
        XCTAssertEqual(model.profiles, originalProfiles)
        let boundID = try XCTUnwrap(model.harnesses.first { $0.id == "workbuddy" }?.profileID)
        let copyID = try XCTUnwrap(model.duplicateProfile(boundID))
        XCTAssertTrue(model.canDeleteProfile(copyID))
        model.deleteProfile(copyID)
        XCTAssertEqual(model.profiles, originalProfiles)
        XCTAssertEqual(model.harnesses.first { $0.id == "workbuddy" }?.profileID, boundID)
    }

    func testDuplicateAppPreservesBindingAndRemovalKeepsScheme() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let profile = makeProfile(model)
        let url = URL(fileURLWithPath: "/tmp/RcHarness-Test-Editor.app")
        let id = model.addHarness(applicationURL: url)
        model.bindProfile(profile, to: id)
        model.activateHarness(id)
        model.update(ButtonMapping(action: .paste), for: .buttonA, trigger: .long)
        model.setHarnessEnabled(id, enabled: false)
        XCTAssertEqual(model.addHarness(applicationURL: url), id)
        XCTAssertEqual(model.boundHarnesses(for: profile).map(\.id).first, id)
        model.activateHarness(id)
        XCTAssertEqual(model.mapping[.buttonA, .long].action, .paste)
        model.removeHarness(id)
        XCTAssertNil(model.selectedHarnessID)
        XCTAssertTrue(model.boundHarnesses(for: profile).isEmpty)
        XCTAssertEqual(model.profiles.first(where: { $0.id == profile })?.mapping[.buttonA, .long].action, .paste)
        model.removeHarness("chatgpt")
        XCTAssertEqual(model.harnesses.count, HarnessConfiguration.defaults.count)
    }

    func testOldHarnessMappingsMigrateOnceWithoutLosingDefaultOrGestures() throws {
        var legacyDefault = RemoteMapping.defaults
        legacyDefault[.buttonA] = ButtonMapping(action: .paste)
        var harness = HarnessConfiguration.defaults[0]
        harness.legacyMapping[.buttonY, .double] = ButtonMapping(action: .copy)
        var oldHarness = try JSONSerialization.jsonObject(with: JSONEncoder().encode(harness)) as! [String: Any]
        oldHarness["mapping"] = try JSONSerialization.jsonObject(with: JSONEncoder().encode(harness.legacyMapping))
        defaults.set(try JSONSerialization.data(withJSONObject: [oldHarness]), forKey: "RcHarness.harnesses")
        SettingsStorage.save(legacyDefault, "baseMapping", defaults: defaults)
        defaults.set(harness.id, forKey: "RcHarness.selectedHarnessID")
        let model = RemoteDashboardModel(mapping: harness.legacyMapping, defaults: defaults)
        let profile = model.selectedProfileID!
        XCTAssertNotEqual(profile, SavedKeyProfile.defaultID)
        XCTAssertEqual(model.boundHarnesses(for: profile).map(\.id).first, harness.id)
        XCTAssertEqual(model.mapping[.buttonY, .double].action, .copy)
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.profiles, model.profiles)
        XCTAssertEqual(restored.selectedProfileID, profile)
        restored.activateProfile(nil)
        XCTAssertEqual(restored.mapping, legacyDefault)
    }

    func testLegacyProfileAppRelationshipMigratesToHarness() throws {
        var mapping = RemoteMapping.defaults
        mapping[.buttonA] = ButtonMapping(action: .copy)
        let profile = SavedKeyProfile(name: "旧应用方案", applicationPath: "/Applications/LegacyEditor.app", mapping: mapping)
        let backup = SettingsBackup(version: 1, mapping: .defaults, profiles: [profile], macros: [], phrases: [], harnesses: [])
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        try model.applyConfiguration(backup)
        XCTAssertEqual(model.profiles.first(where: { $0.id == profile.id })?.applicationPath, "")
        XCTAssertFalse(model.boundHarnesses(for: profile.id).isEmpty)
        model.matchApplication(profile.applicationPath)
        XCTAssertEqual(model.runtimeMapping, model.globalButtons.applying(to: mapping, profile: model.remoteProfile))
    }

    func testBackupRoundTripKeepsBindingsAndProfileMappings() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let profile = makeProfile(model)
        model.update(ButtonMapping(action: .copy), for: .buttonA, trigger: .double)
        model.bindProfile(profile, to: "chatgpt")
        model.bindProfile(profile, to: "cursor")
        let backup = try JSONDecoder().decode(SettingsBackup.self, from: JSONEncoder().encode(model.configurationBackup()))
        model.bindProfile(nil, to: "chatgpt")
        model.bindProfile(nil, to: "cursor")
        try model.applyConfiguration(backup)
        XCTAssertEqual(model.boundHarnesses(for: profile).map(\.id), ["chatgpt", "cursor"])
        model.activateHarness("cursor")
        XCTAssertEqual(model.selectedProfileID, profile)
        XCTAssertEqual(model.mapping[.buttonA, .double].action, .copy)
        XCTAssertEqual(backup.version, 4)
        let json = try JSONSerialization.jsonObject(with: JSONEncoder().encode(backup)) as! [String: Any]
        let exportedHarnesses = json["harnesses"] as! [[String: Any]]
        XCTAssertTrue(exportedHarnesses.allSatisfy { $0["mapping"] == nil })
    }

    func testImportPreservesSharedBindingsRepairsDanglingReferencesAndRejectsUnknownVersion() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let profile = SavedKeyProfile(name: "共享输入", mapping: .defaults)
        var harnesses = HarnessConfiguration.defaults
        harnesses[0].profileID = profile.id
        harnesses[1].profileID = profile.id
        harnesses[2].profileID = UUID()
        let backup = SettingsBackup(mapping: .defaults, profiles: [profile, profile], macros: [], phrases: [], harnesses: harnesses)
        try model.applyConfiguration(backup)
        XCTAssertEqual(model.harnesses.filter { $0.id == "chatgpt" || $0.id == "claude" }.compactMap(\.profileID), [profile.id, profile.id])
        let cursor = try XCTUnwrap(model.harnesses.first { $0.id == "cursor" })
        let cursorProfile = try XCTUnwrap(model.profiles.first { $0.id == cursor.profileID })
        XCTAssertNotEqual(cursorProfile.id, harnesses[2].profileID)
        XCTAssertEqual(cursorProfile.name, "Cursor 按键方案")
        XCTAssertEqual(cursorProfile.mapping, cursor.defaultMapping(macros: model.macros, remoteProfile: model.remoteProfile))
        let importedHarnesses = model.harnesses
        XCTAssertEqual(model.profiles.filter { $0.id == profile.id }.count, 1)
        var invalid = backup
        invalid.version = 99
        XCTAssertThrowsError(try model.applyConfiguration(invalid))
        XCTAssertEqual(model.harnesses, importedHarnesses)
    }

    func testFirstNamedProfileCopiesCurrentButtonsWithoutChangingSource() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.update(ButtonMapping(action: .copy), for: .buttonA, trigger: .single)
        let profile = makeProfile(model)
        model.renameProfile(profile, name: "已重命名方案")
        XCTAssertEqual(model.profiles.first(where: { $0.id == profile })?.name, "已重命名方案")
        model.update(ButtonMapping(action: .paste), for: .buttonA, trigger: .single)
        XCTAssertEqual(model.profiles.first(where: { $0.id == profile })?.mapping[.buttonA].action, .paste)
        model.activateProfile(nil)
        XCTAssertEqual(model.mapping[.buttonA].action, .copy)
        let duplicate = model.duplicateProfile(profile)
        XCTAssertNotNil(duplicate)
        XCTAssertEqual(model.profiles.first(where: { $0.id == duplicate })?.name, "已重命名方案的复制")
        XCTAssertTrue(model.boundHarnesses(for: duplicate!).isEmpty)
        XCTAssertEqual(model.mapping[.buttonA].action, .paste)
        let profilesBeforeInvalidName = model.profiles
        model.saveProfile(name: "   ")
        XCTAssertEqual(model.profiles, profilesBeforeInvalidName)
    }

    func testApplicationIdentityPrefersBundleIdentifierOverPath() {
        var harness = HarnessConfiguration.defaults[0]
        harness.applicationPath = "/Applications/ChatGPT.app"
        XCTAssertTrue(harness.matches(applicationPath: "/Other/ChatGPT.app", bundleIdentifier: "com.openai.codex"))
        XCTAssertFalse(harness.matches(applicationPath: harness.applicationPath, bundleIdentifier: "other.chatgpt"))
        XCTAssertTrue(harness.matches(applicationPath: harness.applicationPath, bundleIdentifier: nil))
        XCTAssertFalse(harness.matches(applicationPath: nil, bundleIdentifier: nil))
    }

    func testDisabledHarnessEditorOpensItsBoundProfileWithoutEnablingIt() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let profile = makeProfile(model)
        model.update(ButtonMapping(action: .copy), for: .buttonA, trigger: .single)
        model.bindProfile(profile, to: "chatgpt")
        model.setHarnessEnabled("chatgpt", enabled: false)
        model.activateProfile(nil)
        model.page = .harness
        model.editHarnessProfile("chatgpt")
        XCTAssertEqual(model.page, .mapping)
        XCTAssertEqual(model.selectedProfileID, profile)
        XCTAssertEqual(model.mapping[.buttonA].action, .copy)
        XCTAssertFalse(model.harnesses.first(where: { $0.id == "chatgpt" })!.isEnabled)
        XCTAssertNil(model.selectedHarnessID)
    }

    func testLegacyProfileMatchesBuiltInHarnessWhenBackupHasNoHarnesses() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let application = directory.appendingPathComponent("ChatGPT.app")
        let contents = application.appendingPathComponent("Contents")
        try FileManager.default.createDirectory(at: contents, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let plist = ["CFBundleIdentifier": "com.openai.codex", "CFBundlePackageType": "APPL"]
        try PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0)
            .write(to: contents.appendingPathComponent("Info.plist"))
        var mapping = RemoteMapping.defaults
        mapping[.buttonA] = ButtonMapping(action: .copy)
        let profile = SavedKeyProfile(name: "旧 ChatGPT 方案", applicationPath: application.path, mapping: mapping)
        let backup = SettingsBackup(version: 1, mapping: .defaults, profiles: [profile], macros: [], phrases: [])
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        try model.applyConfiguration(backup)
        model.matchApplication(application.path, bundleIdentifier: "com.openai.codex")
        XCTAssertEqual(model.runtimeProfileID, profile.id)
        XCTAssertEqual(model.runtimeMapping, model.globalButtons.applying(to: mapping, profile: model.remoteProfile))
        XCTAssertEqual(model.harnesses.first(where: { $0.id == "chatgpt" })?.profileID, profile.id)
    }

    func testOldBackupStillDecodesWithoutBindingFields() throws {
        let data = Data(#"{"version":1,"mapping":{"buttons":{}},"profiles":[],"macros":[],"phrases":[]}"#.utf8)
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        try model.applyConfiguration(JSONDecoder().decode(SettingsBackup.self, from: data))
        XCTAssertEqual(model.selectedProfileID, SavedKeyProfile.defaultID)
        XCTAssertFalse(model.profiles.isEmpty)
    }
}
