import XCTest
@testable import RcHarness

@MainActor
final class MappingEditorTests: XCTestCase {
    private var defaults: UserDefaults!
    private var suite: String!

    override func setUp() async throws {
        suite = "RcHarness.MappingEditorTests." + UUID().uuidString
        defaults = UserDefaults(suiteName: suite)!
    }

    override func tearDown() async throws {
        defaults.removePersistentDomain(forName: suite)
    }

    func testDraftPreservesAllTriggersWithoutChangingRuntimeOrStorageUntilSave() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.matchApplication(nil, bundleIdentifier: "other.app")
        for input in [ControllerInput.dpadDown, .power] {
            model.openButtonEditor(input, trigger: .long)
            let original = model.effectiveMapping
            var notifications = 0
            model.onMappingChange = { _ in notifications += 1 }
            var draft = MappingEditorDraft(model: model)
            draft.mapping[input, .long] = ButtonMapping(action: .copy)
            draft.selection = MappingTarget(input: input, trigger: .single)
            draft.mapping[input, .single] = ButtonMapping(action: .paste)
            draft.selection = MappingTarget(input: input, trigger: .double)
            draft.mapping[input, .double] = ButtonMapping(action: .disabled)
            XCTAssertEqual(model.effectiveMapping, original)
            model.flushPendingWrites()
            XCTAssertEqual(RemoteDashboardModel(mapping: .defaults, defaults: defaults).effectiveMapping, original)
            XCTAssertEqual(notifications, 0)

            // Cancel/dismiss leaves the live values intact, and reopening starts fresh.
            model.editorVisible = false
            model.openButtonEditor(input)
            XCTAssertEqual(MappingEditorDraft(model: model).mapping, original)
            XCTAssertTrue(model.saveMappingEditor(draft))
            let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
            for trigger in input.supportedTriggers {
                XCTAssertEqual(model.effectiveMapping[input, trigger], draft.mapping[input, trigger])
                XCTAssertEqual(restored.effectiveMapping[input, trigger], draft.mapping[input, trigger])
            }
            XCTAssertEqual(model.effectiveMapping[.buttonA], original[.buttonA])
            XCTAssertGreaterThan(notifications, 0)
        }
    }

    func testG10BackAndHomeShareOneEditorAndFollowTheSameProfileAfterUnbinding() {
        let profile = RemoteProfiles.g10sProBT
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: profile)
        model.setGlobalInput(nil, at: 1)
        let back = MappingTarget(input: .buttonB, trigger: .single)
        let double = MappingTarget(input: .buttonB, trigger: .double)
        let home = MappingTarget(input: .home, trigger: .single)
        let original = model.effectiveMapping
        model.openButtonEditor(.home)
        var draft = MappingEditorDraft(model: model)
        XCTAssertEqual(draft.targets, [back, double, home])
        XCTAssertEqual(draft.targets.map(profile.triggerTitle), ["短按（返回）", "双击", "长按（主页）"])
        XCTAssertEqual(draft.selection, home)
        XCTAssertFalse(draft.isGlobal)
        draft.mapping[.home] = ButtonMapping(action: .copy)
        draft.selection = double
        XCTAssertFalse(draft.isGlobal)
        draft.mapping[.buttonB, .double] = ButtonMapping(action: .showShortcuts)
        draft.selection = back
        XCTAssertFalse(draft.isGlobal)
        draft.mapping[.buttonB] = ButtonMapping(action: .paste)
        model.editorVisible = false
        model.openButtonEditor(.buttonB)
        let reopened = MappingEditorDraft(model: model)
        XCTAssertEqual(reopened.targets, [back, double, home])
        XCTAssertEqual(reopened.selection, back)
        XCTAssertEqual(reopened.mapping, original)

        XCTAssertTrue(model.saveMappingEditor(draft))
        model.flushPendingWrites()
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: profile)
        XCTAssertEqual(restored.effectiveMapping[.buttonB].action, .paste)
        restored.openButtonEditor(.buttonB, trigger: .double)
        XCTAssertEqual(MappingEditorDraft(model: restored).selection, double)
        XCTAssertEqual(restored.effectiveMapping[.buttonB, .double].action, .showShortcuts)
        XCTAssertEqual(restored.effectiveMapping[.home].action, .copy)
        XCTAssertEqual(restored.effectiveMapping[.buttonB, .long].action, .disabled)
        restored.activateHarness("chatgpt")
        XCTAssertEqual(restored.effectiveMapping[.home].action, .showDesktop)
        XCTAssertNotEqual(restored.effectiveMapping[.buttonB].action, .paste)
        XCTAssertEqual(restored.effectiveMapping[.buttonB, .double].action, .disabled)
    }

    func testG10GlobalBackControlsAllThreeActionsAsOneKey() {
        let remote = RemoteProfiles.g10sProBT
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: remote)
        XCTAssertEqual(model.globalButtons.buttons.map(\.input), [.power, .buttonB, .menu])
        XCTAssertEqual(model.globalButtons.buttons.compactMap(\.input).map(remote.mappingLabel(for:)),
                       ["电源键", "返回 / 主页", "菜单 / 背光"])
        XCTAssertFalse(model.isGlobalInput(.playPause))
        XCTAssertNil(model.mouseSettings.rightClick)
        XCTAssertFalse(model.globalInputChoices(at: 1).contains(.home))
        XCTAssertTrue(model.globalInputChoices(at: 1).contains(.buttonB))
        XCTAssertFalse(model.globalInputChoices(at: 2).contains(.buttonB))
        XCTAssertTrue(model.isGlobalInput(.home))
        XCTAssertTrue(model.isGlobalInput(.buttonB))
        let choices = RemoteMouseSettings.buttonChoices(for: remote, globals: model.globalButtons)
        XCTAssertFalse(choices.contains(.home))
        XCTAssertFalse(choices.contains(.buttonB))
        XCTAssertFalse(choices.contains(.menu))
        XCTAssertTrue(choices.contains(.playPause))
        model.openButtonEditor(.home)
        var draft = MappingEditorDraft(model: model)
        for target in draft.targets {
            draft.selection = target
            XCTAssertTrue(draft.isGlobal)
        }
        draft.mapping[.buttonB] = ButtonMapping(action: .paste)
        draft.mapping[.buttonB, .double] = ButtonMapping(action: .showShortcuts)
        draft.mapping[.home] = ButtonMapping(action: .copy)
        XCTAssertTrue(model.saveMappingEditor(draft))
        XCTAssertEqual(model.globalButtons.buttons[1].long.action, .copy)
        model.flushPendingWrites()
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: remote)
        restored.activateHarness("chatgpt")
        XCTAssertEqual(restored.effectiveMapping[.buttonB].action, .paste)
        XCTAssertEqual(restored.effectiveMapping[.buttonB, .double].action, .showShortcuts)
        XCTAssertEqual(restored.effectiveMapping[.home].action, .copy)
        XCTAssertEqual(restored.effectiveMapping[.buttonB, .long].action, .disabled)
        restored.setGlobalInput(nil, at: 1)
        XCTAssertFalse(restored.isGlobalInput(.home))
        XCTAssertEqual(restored.effectiveMapping[.home].action, .showDesktop)
        XCTAssertEqual(restored.effectiveMapping[.buttonB].action, .escape)
        XCTAssertEqual(restored.effectiveMapping[.buttonB, .double].action, .disabled)
    }

    func testG10MenuDisplaysTheLocalBacklightWithoutSavingItAsAMapping() {
        let remote = RemoteProfiles.g10sProBT
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: remote)
        let short = MappingTarget(input: .menu, trigger: .single)
        let double = MappingTarget(input: .menu, trigger: .double)
        let hold = MappingTarget(input: .menu, trigger: .long)
        let displayed = remote.displayedTargets(for: .menu)
        XCTAssertEqual(remote.mappingLabel(for: .menu), "菜单 / 背光")
        XCTAssertEqual(displayed, [short, double, hold])
        XCTAssertEqual(displayed.map(remote.triggerTitle), ["短按（菜单）", "双击", "长按（背光）"])
        XCTAssertEqual(remote.hardwareAction(for: hold), "切换背光")
        XCTAssertNil(RemoteProfiles.xiaomiRC003.hardwareAction(for: hold))
        XCTAssertEqual(model.effectiveMapping[.menu, .long].action, .disabled)
        model.openButtonEditor(.menu, trigger: .double)
        var draft = MappingEditorDraft(model: model)
        XCTAssertTrue(draft.isGlobal)
        XCTAssertEqual(draft.targets, [short, double])
        XCTAssertEqual(draft.selection, double)
        draft.mapping[.menu] = ButtonMapping(action: .copy)
        draft.mapping[.menu, .double] = ButtonMapping(action: .paste)
        draft.selection = hold
        draft.mapping[.menu, .long] = ButtonMapping(action: .recordedShortcut)
        XCTAssertEqual(draft.changedTargets, [short, double])
        XCTAssertTrue(model.saveMappingEditor(draft))
        model.flushPendingWrites()
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: remote)
        restored.activateHarness("claude")
        XCTAssertEqual(restored.effectiveMapping[.menu].action, .copy)
        XCTAssertEqual(restored.effectiveMapping[.menu, .double].action, .paste)
        XCTAssertEqual(restored.mapping[.menu, .long].action, .disabled)
        restored.setGlobalInput(nil, at: 2)
        XCTAssertEqual(restored.effectiveMapping[.menu], restored.mapping[.menu])
        XCTAssertEqual(restored.effectiveMapping[.menu, .double].action, .disabled)
    }

    func testG10ValidatesBothActionsBeforeSavingEither() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: RemoteProfiles.g10sProBT)
        model.openButtonEditor(.home)
        let original = model.effectiveMapping
        var draft = MappingEditorDraft(model: model)
        draft.mapping[.buttonB] = ButtonMapping(action: .recordedShortcut)
        draft.mapping[.home] = ButtonMapping(action: .copy)
        XCTAssertTrue(draft.hasIncompleteShortcut)
        XCTAssertFalse(model.saveMappingEditor(draft))
        XCTAssertEqual(model.effectiveMapping, original)

        draft.mapping[.buttonB] = ButtonMapping(action: .paste)
        model.setGlobalInput(nil, at: 1)
        let reassigned = model.effectiveMapping
        XCTAssertFalse(model.saveMappingEditor(draft))
        XCTAssertEqual(model.effectiveMapping, reassigned)
    }

    func testVoiceModeAndBothShortcutsOnlyApplyTogetherOnSave() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        model.openButtonEditor(.options)
        let original = model.globalButtons
        var notifications = 0
        model.onVoiceTriggerChange = { notifications += 1 }
        var draft = MappingEditorDraft(model: model)
        draft.voiceMode = .hold
        draft.voiceHoldShortcut = VoiceShortcutChoice.singles[2].shortcut
        draft.voiceTapShortcut = VoiceShortcutChoice.pairs[6].shortcut
        XCTAssertEqual(model.globalButtons, original)
        XCTAssertEqual(RemoteDashboardModel(mapping: .defaults, defaults: defaults).globalButtons, original)
        XCTAssertEqual(notifications, 0)
        XCTAssertTrue(model.saveMappingEditor(draft))
        XCTAssertEqual(notifications, 1)
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.voiceMode, .hold)
        XCTAssertEqual(restored.voiceHoldShortcut, draft.voiceHoldShortcut)
        XCTAssertEqual(restored.voiceTapShortcut, draft.voiceTapShortcut)
        XCTAssertEqual(restored.globalButtons.buttons, original.buttons)
    }

    func testG10MicrophoneDraftCanBeCancelledAndSavedWithoutChangingShortcuts() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: RemoteProfiles.g10sProBT)
        let original = model.globalButtons
        var notifications = 0
        model.onVoiceTriggerChange = { notifications += 1 }
        model.openButtonEditor(.options)
        var draft = MappingEditorDraft(model: model)
        draft.useRemoteMicrophone = false
        XCTAssertEqual(draft.voiceMode, .tap)
        model.editorVisible = false
        XCTAssertTrue(model.useRemoteMicrophone)
        XCTAssertTrue(defaults.bool(forKey: SettingsKeys.useRemoteMicrophone))
        XCTAssertEqual(notifications, 0)

        model.openButtonEditor(.options)
        var reopened = MappingEditorDraft(model: model)
        XCTAssertTrue(reopened.useRemoteMicrophone)
        reopened.useRemoteMicrophone = false
        XCTAssertTrue(model.saveMappingEditor(reopened))
        XCTAssertEqual(notifications, 1)
        XCTAssertFalse(model.useRemoteMicrophone)
        XCTAssertEqual(model.globalButtons, original)
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: RemoteProfiles.g10sProBT)
        XCTAssertFalse(restored.useRemoteMicrophone)
        XCTAssertEqual(restored.voiceMode, .tap)
    }

    func testXiaomiMicrophoneAndTapShortcutCommitTogether() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: RemoteProfiles.xiaomiRC003)
        model.openButtonEditor(.options)
        var draft = MappingEditorDraft(model: model)
        var notifications = 0
        model.onVoiceTriggerChange = { notifications += 1 }
        XCTAssertFalse(draft.voiceTapAvailable)
        draft.useRemoteMicrophone = false
        XCTAssertTrue(draft.voiceTapAvailable)
        draft.voiceMode = .tap
        draft.voiceTapShortcut = VoiceShortcutChoice.pairs[3].shortcut
        draft.useRemoteMicrophone = true
        XCTAssertEqual(draft.voiceMode, .hold)
        draft.useRemoteMicrophone = false
        XCTAssertEqual(draft.voiceMode, .tap)
        XCTAssertEqual(model.voiceMode, .hold)
        XCTAssertEqual(notifications, 0)
        XCTAssertTrue(model.saveMappingEditor(draft))
        XCTAssertEqual(notifications, 1)
        XCTAssertFalse(model.useRemoteMicrophone)
        XCTAssertEqual(model.voiceMode, .tap)
        XCTAssertEqual(model.effectiveMapping[.options].shortcut, draft.voiceTapShortcut)

        var next = MappingEditorDraft(model: model)
        next.useRemoteMicrophone = true
        XCTAssertFalse(next.voiceTapAvailable)
        XCTAssertEqual(next.voiceMode, .hold)
        XCTAssertEqual(model.voiceMode, .tap)
        XCTAssertTrue(model.saveMappingEditor(next))
        XCTAssertEqual(notifications, 2)
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: RemoteProfiles.xiaomiRC003)
        XCTAssertTrue(restored.useRemoteMicrophone)
        XCTAssertEqual(restored.voiceMode, .hold)
        XCTAssertEqual(restored.voiceTapShortcut, draft.voiceTapShortcut)
    }

    func testStaleDraftCannotWriteIntoAnotherProfileOrRemote() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.openButtonEditor(.dpadDown)
        var draft = MappingEditorDraft(model: model)
        draft.mapping[.dpadDown] = ButtonMapping(action: .copy)
        model.activateHarness("chatgpt")
        let original = model.effectiveMapping
        XCTAssertFalse(model.saveMappingEditor(draft))
        XCTAssertEqual(model.effectiveMapping, original)
        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        let otherRemoteMapping = model.effectiveMapping
        XCTAssertFalse(model.saveMappingEditor(draft))
        XCTAssertEqual(model.effectiveMapping, otherRemoteMapping)
    }

    func testIncompleteShortcutBlocksNewChangesButAllowsLegacyMappings() {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let blank = ButtonMapping(action: .recordedShortcut)
        let input = ControllerInput.dpadDown
        model.openButtonEditor(input)
        let original = model.effectiveMapping
        var draft = MappingEditorDraft(model: model)
        draft.mapping[input, .long] = blank
        draft.mapping[input, .single] = ButtonMapping(action: .copy)
        XCTAssertTrue(draft.hasIncompleteShortcut)
        XCTAssertFalse(model.saveMappingEditor(draft))
        XCTAssertEqual(model.effectiveMapping, original)

        model.update(blank, for: input, trigger: .long)
        draft = MappingEditorDraft(model: model)
        draft.mapping[input, .single] = ButtonMapping(action: .copy)
        XCTAssertFalse(draft.hasIncompleteShortcut)
        XCTAssertTrue(model.saveMappingEditor(draft))
        XCTAssertEqual(model.effectiveMapping[input, .long], blank)
    }
}
