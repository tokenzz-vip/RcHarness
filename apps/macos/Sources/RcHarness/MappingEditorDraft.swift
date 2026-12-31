import Foundation

/// A cell edits the input and trigger actually delivered to the mapping engine.
struct MappingTarget: Hashable {
    let input: ControllerInput
    let trigger: ButtonTrigger
}

extension RemoteProfile {
    func voiceTapAvailable(usingRemoteMicrophone: Bool) -> Bool {
        supportsBLEVoice && (supportsVoiceTap || !usingRemoteMicrophone)
    }

    // The G10 reports a hold as a separate Home event. For global bindings
    // and layout this is the long press of the same physical Back key.
    func physicalInput(for input: ControllerInput) -> ControllerInput {
        adapter == .g10sProBT && input == .home ? .buttonB : input
    }

    func physicalTrigger(for target: MappingTarget) -> ButtonTrigger {
        physicalInput(for: target.input) == target.input ? target.trigger : .long
    }

    var physicalInputs: [ControllerInput] {
        macOSInputs.filter { physicalInput(for: $0) == $0 }
    }

    private func sharesBackKey(_ input: ControllerInput) -> Bool {
        adapter == .g10sProBT && physicalInput(for: input) == .buttonB
    }

    func hasDualLegends(_ input: ControllerInput) -> Bool {
        sharesBackKey(input) || (adapter == .g10sProBT && input == .menu)
    }

    func mappingLabel(for input: ControllerInput) -> String {
        guard hasDualLegends(input) else { return label(for: input) }
        return input == .menu ? tr("菜单 / 背光", "Menu / Backlight") : tr("返回 / 主页", "Back / Home")
    }

    func mappingTargets(for input: ControllerInput) -> [MappingTarget] {
        let inputs: [ControllerInput] = sharesBackKey(input) ? [.buttonB, .home] : [input]
        return inputs.flatMap { key in
            supportedTriggers(for: key).map { MappingTarget(input: key, trigger: $0) }
        }
    }

    // The firmware-only action is visible in the UI but is never a stored binding.
    func hardwareAction(for target: MappingTarget) -> String? {
        adapter == .g10sProBT && target.input == .menu && target.trigger == .long ? tr("切换背光", "Backlight") : nil
    }

    func displayedTargets(for input: ControllerInput) -> [MappingTarget] {
        var targets = mappingTargets(for: input)
        let hold = MappingTarget(input: input, trigger: .long)
        if hardwareAction(for: hold) != nil { targets.append(hold) }
        return targets
    }

    func triggerTitle(for target: MappingTarget) -> String {
        guard hasDualLegends(target.input), target.trigger != .double else { return target.trigger.title }
        if target.input == .menu { return target.trigger == .single ? tr("短按（菜单）", "Tap (Menu)") : tr("长按（背光）", "Hold (Light)") }
        return target.input == .buttonB ? tr("短按（返回）", "Tap (Back)") : tr("长按（主页）", "Hold (Home)")
    }
}

/// A sheet owns its edits until Save; dismissing it simply discards this value.
@MainActor
struct MappingEditorDraft {
    let targets: [MappingTarget]
    let isGlobal: Bool
    var selection: MappingTarget
    var input: ControllerInput { selection.input }
    let remoteProfile: RemoteProfile
    let profileID: UUID?
    let mappingName: String
    let originalMapping: RemoteMapping
    let originalUseRemoteMicrophone: Bool
    let originalVoiceTarget: VoiceKeyTarget
    let originalVoiceMode: VoiceTriggerMode
    let originalVoiceHoldShortcut: RecordedShortcut
    let originalVoiceTapShortcut: RecordedShortcut
    var mapping: RemoteMapping
    var useRemoteMicrophone: Bool
    var voiceTapAvailable: Bool {
        remoteProfile.voiceTapAvailable(usingRemoteMicrophone: useRemoteMicrophone)
    }
    var voiceTarget: VoiceKeyTarget
    // Switching the microphone back before saving restores the draft's mode.
    private var preferredVoiceMode: VoiceTriggerMode
    var voiceMode: VoiceTriggerMode {
        get {
            if !remoteProfile.supportsVoiceHold { return .tap }
            return voiceTapAvailable ? preferredVoiceMode : .hold
        }
        set { preferredVoiceMode = newValue }
    }
    var voiceHoldShortcut: RecordedShortcut
    var voiceTapShortcut: RecordedShortcut

    var changedTargets: [MappingTarget] {
        targets.filter { mapping[$0.input, $0.trigger] != originalMapping[$0.input, $0.trigger] }
    }

    var hasIncompleteShortcut: Bool {
        input != .options && changedTargets.contains { target in
            let value = mapping[target.input, target.trigger]
            return value.action == .recordedShortcut && value.shortcut == nil
        }
    }

    init(model: RemoteDashboardModel) {
        let input = model.selectedInput
        let trigger = model.selectedTrigger
        targets = model.remoteProfile.mappingTargets(for: input)
        selection = MappingTarget(input: input, trigger: trigger)
        isGlobal = model.isGlobalInput(input)
        remoteProfile = model.remoteProfile
        profileID = model.selectedProfileID
        mappingName = model.editingMappingName
        originalUseRemoteMicrophone = model.useRemoteMicrophone
        useRemoteMicrophone = originalUseRemoteMicrophone
        originalMapping = model.effectiveMapping
        mapping = originalMapping
        if input != .options, targets.contains(selection), let id = model.macroBindingRequest {
            mapping[input, trigger] = ButtonMapping(action: .macro, referenceID: id.uuidString)
        }
        originalVoiceTarget = model.voiceTarget
        voiceTarget = originalVoiceTarget
        originalVoiceMode = model.voiceMode
        preferredVoiceMode = originalVoiceMode
        originalVoiceHoldShortcut = model.voiceHoldShortcut
        voiceHoldShortcut = originalVoiceHoldShortcut
        originalVoiceTapShortcut = model.voiceTapShortcut
        voiceTapShortcut = originalVoiceTapShortcut
    }
}
