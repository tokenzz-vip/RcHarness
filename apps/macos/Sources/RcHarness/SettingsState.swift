import Foundation

// Local settings are independent of the device adapters and never contain speech.
enum SettingsPage: String, CaseIterable, Identifiable {
    case mapping, harness, macros, profiles, connection, about, statistics, phrases
    var id: String { rawValue }
    static let navigation: [Self] = [.mapping, .harness, .profiles, .macros, .phrases, .connection, .about]
    var title: String {
        switch self {
        case .mapping: tr("按键映射", "Button mapping")
        case .harness: tr("应用绑定", "App bindings")
        case .macros: tr("组合动作", "Macros")
        case .profiles: tr("键位方案", "Profiles")
        case .connection: tr("连接与语音", "Connection & voice")
        case .about: tr("设置", "Settings")
        case .statistics: tr("使用统计", "Usage statistics")
        case .phrases: tr("常用语", "Phrases")
        }
    }
    var shortTitle: String {
        switch self {
        case .mapping: tr("按键", "Buttons")
        case .connection: tr("连接", "Connection")
        case .about: tr("设置", "Settings")
        case .statistics: tr("统计", "Statistics")
        default: title
        }
    }
    var symbol: String {
        switch self {
        case .mapping: "keyboard"
        case .harness: "square.grid.2x2"
        case .macros: "square.3.layers.3d"
        case .profiles: "rectangle.3.group"
        case .connection: "link"
        case .about: "gearshape"
        case .statistics: "chart.bar"
        case .phrases: "text.bubble"
        }
    }
}

enum ButtonTrigger: String, CaseIterable, Codable, Identifiable {
    case single, double, long
    var id: String { rawValue }
    var title: String {
        switch self { case .single: tr("单击", "Single"); case .double: tr("双击", "Double"); case .long: tr("长按", "Hold") }
    }
}

extension ControllerInput {
    var supportedTriggers: [ButtonTrigger] {
        ButtonTrigger.allCases
    }
}

extension RemoteMapping {
    subscript(_ input: ControllerInput, _ trigger: ButtonTrigger) -> ButtonMapping {
        get {
            guard input.supportedTriggers.contains(trigger) else { return ButtonMapping(action: .disabled) }
            return trigger == .single ? self[input] : buttons[input.rawValue + "." + trigger.rawValue] ?? ButtonMapping(action: .disabled)
        }
        set {
            guard input.supportedTriggers.contains(trigger) else { return }
            if trigger == .single { self[input] = newValue }
            else { buttons[input.rawValue + "." + trigger.rawValue] = newValue }
        }
    }
}

enum VoiceTriggerMode: String, Codable, CaseIterable {
    case hold, tap
}

enum VoiceKeyTarget: String, Codable {
    case siri, dictation

    var title: String { self == .siri ? tr("唤起 Siri", "Ask Siri") : tr("语音输入", "Dictation") }
}

/// One ordinary global-button binding. `input == nil` is used by additional
/// rows that have been added but not assigned yet.
struct GlobalButtonEntry: Codable, Equatable, Identifiable {
    var id = UUID()
    var input: ControllerInput?
    var single: ButtonMapping
    var double: ButtonMapping
    var long: ButtonMapping

    subscript(trigger: ButtonTrigger) -> ButtonMapping {
        get {
            switch trigger { case .single: single; case .double: double; case .long: long }
        }
        set {
            switch trigger {
            case .single: single = newValue
            case .double: double = newValue
            case .long: long = newValue
            }
        }
    }

    init(id: UUID = UUID(), input: ControllerInput? = nil,
         single: ButtonMapping = ButtonMapping(action: .disabled),
         double: ButtonMapping = ButtonMapping(action: .disabled),
         long: ButtonMapping = ButtonMapping(action: .disabled)) {
        self.id = id
        self.input = input
        self.single = single
        self.double = double
        self.long = long
    }

    private enum CodingKeys: String, CodingKey { case id, input, single, double, long }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        id = try values.decodeIfPresent(UUID.self, forKey: .id) ?? UUID()
        input = try values.decodeIfPresent(ControllerInput.self, forKey: .input)
        single = try values.decodeIfPresent(ButtonMapping.self, forKey: .single) ?? ButtonMapping(action: .disabled)
        double = try values.decodeIfPresent(ButtonMapping.self, forKey: .double) ?? ButtonMapping(action: .disabled)
        long = try values.decodeIfPresent(ButtonMapping.self, forKey: .long) ?? ButtonMapping(action: .disabled)
    }
}

/// Shared by one remote's key profiles; the physical voice key is reserved for voice triggering.
/// The first three entries are permanent. Only the first must have a key;
/// optional entries can keep their gestures while their key is unassigned.
struct GlobalButtonSettings: Codable, Equatable {
    static let requiredButtonCount = 3

    var buttons: [GlobalButtonEntry]
    var voiceTarget: VoiceKeyTarget = .dictation
    var voice = ButtonMapping(action: .fn)
    var voiceFnTap = false
    var voiceTapShortcut: RecordedShortcut? = .voiceTapDefault
    var voiceMode: VoiceTriggerMode? = .hold

    var input: ControllerInput {
        get { buttons.first?.input ?? .power }
        set {
            if buttons.isEmpty { buttons = [GlobalButtonEntry(input: newValue)] }
            else { buttons[0].input = newValue }
        }
    }
    var single: ButtonMapping {
        get { buttons.first?.single ?? ButtonMapping(action: .disabled) }
        set {
            if buttons.isEmpty { buttons = [GlobalButtonEntry(input: .power, single: newValue)] }
            else { buttons[0].single = newValue }
        }
    }
    var double: ButtonMapping {
        get { buttons.first?.double ?? ButtonMapping(action: .disabled) }
        set {
            if buttons.isEmpty { buttons = [GlobalButtonEntry(input: .power, double: newValue)] }
            else { buttons[0].double = newValue }
        }
    }
    var long: ButtonMapping {
        get { buttons.first?.long ?? ButtonMapping(action: .disabled) }
        set {
            if buttons.isEmpty { buttons = [GlobalButtonEntry(input: .power, long: newValue)] }
            else { buttons[0].long = newValue }
        }
    }

    init(input: ControllerInput = .power,
         single: ButtonMapping = ButtonMapping(action: .openHarnessSwitcher),
         double: ButtonMapping = ButtonMapping(action: .disabled),
         long: ButtonMapping = ButtonMapping(action: .switchToNativeMode),
         additionalButtons: [GlobalButtonEntry] = [],
         voiceTarget: VoiceKeyTarget = .dictation,
         voice: ButtonMapping = ButtonMapping(action: .fn),
         voiceFnTap: Bool = false,
         voiceTapShortcut: RecordedShortcut? = .voiceTapDefault,
         voiceMode: VoiceTriggerMode? = .hold) {
        buttons = [GlobalButtonEntry(input: input, single: single, double: double, long: long)] + additionalButtons
        self.voiceTarget = voiceTarget
        self.voice = voice
        self.voiceFnTap = voiceFnTap
        self.voiceTapShortcut = voiceTapShortcut
        self.voiceMode = voiceMode
    }

    init(buttons: [GlobalButtonEntry],
         voice: ButtonMapping = ButtonMapping(action: .fn),
         voiceFnTap: Bool = false,
         voiceTapShortcut: RecordedShortcut? = .voiceTapDefault,
         voiceMode: VoiceTriggerMode? = .hold) {
        self.buttons = buttons.isEmpty
            ? [GlobalButtonEntry(input: .power,
                                 single: ButtonMapping(action: .openHarnessSwitcher),
                                 double: ButtonMapping(action: .disabled),
                                 long: ButtonMapping(action: .switchToNativeMode))]
            : buttons
        self.voice = voice
        self.voiceFnTap = voiceFnTap
        self.voiceTapShortcut = voiceTapShortcut
        self.voiceMode = voiceMode
    }

    private enum CodingKeys: String, CodingKey {
        case buttons, input, single, double, long, voiceTarget, voice, voiceFnTap, voiceTapShortcut, voiceMode
    }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        if let decoded = try values.decodeIfPresent([GlobalButtonEntry].self, forKey: .buttons), !decoded.isEmpty {
            buttons = decoded
        } else {
            buttons = [GlobalButtonEntry(
                input: try values.decodeIfPresent(ControllerInput.self, forKey: .input) ?? .power,
                single: try values.decodeIfPresent(ButtonMapping.self, forKey: .single)
                    ?? ButtonMapping(action: .openHarnessSwitcher),
                double: try values.decodeIfPresent(ButtonMapping.self, forKey: .double)
                    ?? ButtonMapping(action: .disabled),
                long: try values.decodeIfPresent(ButtonMapping.self, forKey: .long)
                    ?? ButtonMapping(action: .switchToNativeMode)
            )]
        }
        // Before the target was selectable, every saved side key triggered dictation.
        voiceTarget = try values.decodeIfPresent(VoiceKeyTarget.self, forKey: .voiceTarget) ?? .dictation
        voice = try values.decodeIfPresent(ButtonMapping.self, forKey: .voice) ?? ButtonMapping(action: .fn)
        voiceFnTap = try values.decodeIfPresent(Bool.self, forKey: .voiceFnTap) ?? false
        voiceTapShortcut = try values.decodeIfPresent(RecordedShortcut.self, forKey: .voiceTapShortcut) ?? .voiceTapDefault
        voiceMode = try values.decodeIfPresent(VoiceTriggerMode.self, forKey: .voiceMode) ?? .hold
    }

    func encode(to encoder: Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        try values.encode(buttons, forKey: .buttons)
        // Keep the legacy fields in exported JSON so older RcHarness versions
        // continue to use the required first binding when they read a backup.
        try values.encode(input, forKey: .input)
        try values.encode(single, forKey: .single)
        try values.encode(double, forKey: .double)
        try values.encode(long, forKey: .long)
        try values.encode(voiceTarget, forKey: .voiceTarget)
        try values.encode(voice, forKey: .voice)
        try values.encode(voiceFnTap, forKey: .voiceFnTap)
        try values.encodeIfPresent(voiceTapShortcut, forKey: .voiceTapShortcut)
        try values.encodeIfPresent(voiceMode, forKey: .voiceMode)
    }

    var holdShortcut: RecordedShortcut { voice.shortcutForVoice ?? .voiceHoldDefault }

    private static var homeButton: GlobalButtonEntry {
        GlobalButtonEntry(input: .home,
                          single: ButtonMapping(action: .showDesktop),
                          double: ButtonMapping(action: .escape))
    }

    /// Seed each remote only when it has no saved global-button settings.
    static func defaults(for profile: RemoteProfile) -> Self {
        if profile.adapter == .siriRemote || profile.adapter == .g10sProBT {
            let siri = profile.adapter == .siriRemote
            // G10 reports Home as a long press of the physical Back key.
            var second = siri ? homeButton : GlobalButtonEntry(input: .buttonB, single: ButtonMapping(action: .escape))
            second.long = ButtonMapping(action: siri ? .switchToNativeMode : .showDesktop)
            return Self(long: ButtonMapping(action: siri ? .disabled : .switchToNativeMode), additionalButtons: [
                second,
                GlobalButtonEntry(input: siri ? .playPause : .menu, single: ButtonMapping(action: .playPause),
                                  double: ButtonMapping(action: .switchApplications),
                                  long: ButtonMapping(action: .showAllWindows))
            ], voiceTarget: siri ? .siri : .dictation, voiceMode: siri ? .hold : .tap)
        }
        let tapShortcut = profile.adapter == .chromecast
            ? VoiceShortcutChoice.pairs.first { $0.keys == [.function, .leftCommand] }!.shortcut
            : .voiceTapDefault
        return Self(double: ButtonMapping(action: .disabled), additionalButtons: [
            homeButton,
            GlobalButtonEntry(input: profile.adapter == .chromecast ? .inputSource : .buttonY,
                single: ButtonMapping(action: .switchApplications),
                double: ButtonMapping(action: .showAllWindows),
                long: ButtonMapping(action: .showDesktop))
        ], voiceTapShortcut: tapShortcut, voiceMode: profile.adapter == .chromecast ? .tap : .hold)
            .normalized(for: profile)
    }

    /// Older G10 settings assigned the firmware Home report on its own.
    /// Remove that assignment once, keeping edits to the combined key on later loads.
    mutating func migrateG10Home(for remote: RemoteProfile, profiles: inout [SavedKeyProfile]) {
        guard remote.adapter == .g10sProBT,
              let home = buttons.firstIndex(where: { $0.input == .home }) else { return }
        let action = buttons[home].single
        if let back = buttons.firstIndex(where: { $0.input == .buttonB }) {
            buttons[back].long = action
        } else {
            for index in profiles.indices {
                let previous = profiles[index].mapping.buttons[ControllerInput.home.rawValue]
                if previous == nil || previous?.action == .showDesktop {
                    profiles[index].mapping[.home] = action
                }
            }
        }
        buttons[home].input = nil
        if buttons[home].double.action == .disabled && buttons[home].long.action == .disabled {
            buttons[home].single = ButtonMapping(action: .escape)
            buttons[home].long = action
        }
        // The first row cannot be empty. Do not assign a former Home action to Power.
        if home == 0 {
            if let power = buttons.firstIndex(where: { $0.input == .power }) {
                buttons.swapAt(0, power)
            } else {
                buttons.insert(Self.defaults(for: remote).buttons[0], at: 0)
            }
        }
    }

    func normalized(for profile: RemoteProfile = RemoteProfiles.xiaomiRC003,
                    voiceTapAvailable: Bool? = nil) -> Self {
        var result = self
        if profile.adapter != .siriRemote { result.voiceTarget = .dictation }
        let voiceTapAvailable = profile.supportsBLEVoice && (voiceTapAvailable ?? profile.supportsVoiceTap)
        if result.buttons.isEmpty {
            result.buttons = [GlobalButtonEntry(input: .power,
                                                single: ButtonMapping(action: .openHarnessSwitcher),
                                                double: ButtonMapping(action: .disabled),
                                                long: ButtonMapping(action: .switchToNativeMode))]
        }
        // Upgrade the previous two-key defaults without changing either key's
        // gestures. Custom one/two-key configurations receive empty optional rows.
        let thirdInput: ControllerInput = profile.adapter == .chromecast ? .inputSource : .buttonY
        if (profile.adapter == .xiaomi || profile.adapter == .chromecast), result.buttons.count == 2,
           result.buttons[0].input == .power, result.buttons[1].input == thirdInput,
           !result.buttons.contains(where: { $0.input == .home }) {
            result.buttons.insert(Self.homeButton, at: 1)
        }
        while result.buttons.count < Self.requiredButtonCount {
            result.buttons.append(GlobalButtonEntry())
        }
        // Older configurations could assign the ordinary global role to the voice key.
        let keys = profile.physicalInputs
        if result.buttons[0].input == nil || result.input == .options || !keys.contains(result.input) {
            result.input = .power
        }
        var usedInputs: Set<ControllerInput> = [result.input]
        if result.buttons.count > 1 {
            for index in result.buttons.indices.dropFirst() {
                guard let input = result.buttons[index].input,
                      input != .options, keys.contains(input), usedInputs.insert(input).inserted else {
                    result.buttons[index].input = nil
                    continue
                }
            }
        }
        let hold = VoiceShortcutChoice.normalized(result.voice.shortcutForVoice, mode: .hold)
        if result.voice.shortcutForVoice != hold {
            result.voice = hold == .voiceHoldDefault ? ButtonMapping(action: .fn)
                : ButtonMapping(action: .recordedShortcut, shortcut: hold)
        }
        // The old Fn start/stop-tap switch is unrelated to latch-to-talk.
        result.voiceFnTap = false
        result.voiceTapShortcut = VoiceShortcutChoice.normalized(result.voiceTapShortcut, mode: .tap)
        if !profile.supportsVoiceHold { result.voiceMode = .tap }
        else if result.voiceMode == nil || !voiceTapAvailable { result.voiceMode = .hold }
        return result
    }

    static func migrating(_ mapping: RemoteMapping, voiceFnTap: Bool) -> Self {
        // Previously retired power gestures must stay off until explicitly configured.
        Self(single: mapping[.power], double: ButtonMapping(action: .disabled),
             long: ButtonMapping(action: .disabled), voice: mapping[.options], voiceFnTap: voiceFnTap)
    }

    func applying(to mapping: RemoteMapping, profile: RemoteProfile = RemoteProfiles.xiaomiRC003,
                  voiceTapAvailable: Bool? = nil) -> RemoteMapping {
        let settings = normalized(for: profile, voiceTapAvailable: voiceTapAvailable)
        var result = mapping
        for button in settings.buttons {
            guard let input = button.input else { continue }
            for target in profile.mappingTargets(for: input) {
                result[target.input, target.trigger] = button[profile.physicalTrigger(for: target)]
            }
        }
        // Mask unsupported gestures without erasing bindings when a global entry moves.
        for (input, triggers) in profile.triggerOverrides {
            for trigger in ButtonTrigger.allCases where !triggers.contains(trigger) {
                result[input, trigger] = ButtonMapping(action: .disabled)
            }
        }
        for trigger in ButtonTrigger.allCases { result[.options, trigger] = ButtonMapping(action: .disabled) }
        guard profile.supportsVoiceInput else { return result }
        if settings.voiceTarget == .siri {
            result[.options] = .siriLauncher
        } else if settings.voiceMode == .tap {
            result[.options] = ButtonMapping(action: .recordedShortcut, shortcut: settings.voiceTapShortcut)
        } else {
            result[.options] = settings.voice
        }
        return result
    }
}

struct SavedKeyProfile: Codable, Identifiable, Equatable {
    var id = UUID()
    var name: String
    var applicationPath = ""
    var mapping: RemoteMapping
    /// A name repair must retain the original built-in's reset/deletion rules.
    /// Absent in older backups; ordinary user-created suffixes do not inherit it.
    var protectedBuiltInID: String? = nil
    static let defaultID = UUID(uuidString: "00000000-0000-0000-0000-000000000001")!

    var displayName: String {
        guard AppLanguage.isEnglish else { return name }
        if id == Self.defaultID && name == "默认方案" { return "Default profile" }
        if let app = builtInHarness, name == app.initialProfileName { return app.name + " profile" }
        return name
    }

    var builtInHarness: HarnessConfiguration? {
        HarnessConfiguration.builtIn(matchingProfileName: name)
            ?? HarnessConfiguration.defaults.first { $0.id == protectedBuiltInID }
    }

    /// Repair names without changing profile IDs, mappings or array order.
    /// Reserve existing suffixes and give the default profile first choice.
    static func normalizingNames(in profiles: [Self]) -> [Self] {
        let profiles = profiles.map { profile in
            var profile = profile
            profile.name = HarnessConfiguration.migratingLegacyName(profile.name)
            profile.protectedBuiltInID = profile.protectedBuiltInID.map(HarnessConfiguration.migratingRenamedID)
            return profile
        }
        var result = profiles
        let reservedNames = profiles.map(\.name)
        var usedNames: [String] = []
        let order = profiles.indices.filter { profiles[$0].id == defaultID }
            + profiles.indices.filter { profiles[$0].id != defaultID }
        for index in order {
            let trimmed = profiles[index].name.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmed.isEmpty || usedNames.contains(where: { $0.caseInsensitiveCompare(trimmed) == .orderedSame }) {
                result[index].name = uniqueName(trimmed, existingNames: reservedNames + usedNames,
                    fallback: profiles[index].id == defaultID ? "默认方案" : "新方案")
            } else {
                result[index].name = trimmed
            }
            if HarnessConfiguration.builtIn(matchingProfileName: result[index].name) == nil,
               let builtIn = profiles[index].builtInHarness {
                result[index].protectedBuiltInID = builtIn.id
            }
            usedNames.append(result[index].name)
        }
        return result
    }
}

/// Key schemes and bindings belong to a remote model. App metadata, macros and
/// phrases stay shared; only these device-specific settings change on selection.
struct RemoteKeyConfiguration: Codable, Equatable {
    var profiles: [SavedKeyProfile]
    var harnessProfileIDs: [String: UUID]
    var initializedHarnessIDs: [String]
    var globalButtons: GlobalButtonSettings
    var selectedProfileID: UUID?
    var selectedHarnessID: String?
    var mouseSettings: RemoteMouseSettings? = nil
    var defaultProfileID: UUID? = nil

    static func normalized(_ configurations: [String: Self]) -> [String: Self] {
        var result = configurations.mapValues { $0.normalized() }
        let g10 = RemoteProfiles.g10sProBT
        if var config = result[g10.id] {
            config.globalButtons.migrateG10Home(for: g10, profiles: &config.profiles)
            config.globalButtons = config.globalButtons.normalized(for: g10)
            result[g10.id] = config
        }
        // Older backups can also contain tap mode on an inactive Siri Remote.
        for profile in RemoteProfiles.all where profile.adapter == .siriRemote {
            guard let buttons = result[profile.id]?.globalButtons else { continue }
            result[profile.id]?.globalButtons = buttons.normalized(for: profile)
        }
        return result
    }

    func normalized() -> Self {
        var result = self
        for (id, profileID) in harnessProfileIDs {
            let currentID = HarnessConfiguration.migratingRenamedID(id)
            guard currentID != id else { continue }
            result.harnessProfileIDs.removeValue(forKey: id)
            // An explicit binding or intentional unbinding of the replacement
            // wins over the old name's state when both are present.
            if result.harnessProfileIDs[currentID] == nil, !initializedHarnessIDs.contains(currentID) {
                result.harnessProfileIDs[currentID] = profileID
            }
        }
        var initialized = Set<String>()
        result.initializedHarnessIDs = initializedHarnessIDs.map(HarnessConfiguration.migratingRenamedID)
            .filter { initialized.insert($0).inserted }
        result.selectedHarnessID = selectedHarnessID.map(HarnessConfiguration.migratingRenamedID)
        result.profiles = SavedKeyProfile.normalizingNames(in: profiles)
        return result
    }
}
struct SavedPhrase: Codable, Identifiable, Equatable {
    var id = UUID()
    var title: String
    var text: String
    var englishTitle: String = ""
    var englishText: String = ""

    // The English preset title is already in the shared catalog. Never
    // substitute a custom phrase's second title or change its output order.
    private var showEnglishPreset: Bool {
        AppLanguage.isEnglish && !englishTitle.isEmpty && self == DefaultPhrases.byID[id]
    }

    var previewText: String {
        showEnglishPreset || text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? englishText : text
    }

    var displayTitle: String {
        if showEnglishPreset { return englishTitle }
        if !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return title }
        return englishTitle.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? tr("未命名常用语", "Untitled phrase") : englishTitle
    }

    private enum CodingKeys: String, CodingKey {
        case id, title, text, englishTitle, englishText
    }

    init(id: UUID = UUID(), title: String, text: String,
         englishTitle: String = "", englishText: String = "") {
        self.id = id
        self.title = title
        self.text = text
        self.englishTitle = englishTitle
        self.englishText = englishText
    }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        id = try values.decode(UUID.self, forKey: .id)
        title = try values.decode(String.self, forKey: .title)
        text = try values.decode(String.self, forKey: .text)
        // These fields were added after the original Chinese-only format.
        englishTitle = try values.decodeIfPresent(String.self, forKey: .englishTitle) ?? ""
        englishText = try values.decodeIfPresent(String.self, forKey: .englishText) ?? ""
    }
}
/// Shared slots for the modal phrase pad, independent of every key profile.
struct PhraseAssignments: Codable, Equatable {
    static let inputs: [ControllerInput] = [.dpadUp, .dpadDown, .dpadLeft, .dpadRight, .buttonA]
    var slots: [String: UUID] = [:]

    subscript(_ input: ControllerInput) -> UUID? {
        get { slots[input.rawValue] }
        set {
            guard Self.inputs.contains(input) else { return }
            slots[input.rawValue] = newValue
        }
    }
}

struct MacroStep: Codable, Identifiable, Equatable {
    var id = UUID()
    var mapping = ButtonMapping(action: .enter)
    var delay: Double = 0.15
}
struct SavedMacro: Codable, Identifiable, Equatable {
    var id = UUID()
    var name: String
    var steps: [MacroStep] = [MacroStep()]
    var tagIDs: Set<String> = [MacroTag.general.id]

    func matches(tagID: String?) -> Bool {
        tagID.map { tagIDs.contains($0) } ?? true
    }

    private enum CodingKeys: String, CodingKey { case id, name, steps, tagIDs }

    init(id: UUID = UUID(), name: String, steps: [MacroStep] = [MacroStep()],
         tagIDs: Set<String> = [MacroTag.general.id]) {
        self.id = id
        self.name = name
        self.steps = steps
        self.tagIDs = tagIDs
    }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        id = try values.decode(UUID.self, forKey: .id)
        name = try values.decode(String.self, forKey: .name)
        steps = try values.decode([MacroStep].self, forKey: .steps)
        // Only older records without this field receive labels. Explicit edits,
        // including clearing all labels, survive subsequent loads and imports.
        tagIDs = try values.decodeIfPresent(Set<String>.self, forKey: .tagIDs)
            ?? DefaultMacros.legacyTagIDs(for: id)
    }

    static func uniqueName(_ proposedName: String, existingNames: [String]) -> String {
        RcHarness.uniqueName(proposedName, existingNames: existingNames, fallback: "新组合动作")
    }

    /// Repair old names without changing the IDs used by button mappings.
    static func normalizingNames(in macros: [Self]) -> [Self] {
        var result = macros.map { macro in
            var macro = macro
            macro.name = HarnessConfiguration.migratingLegacyName(macro.name)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            macro.tagIDs = Set(macro.tagIDs.map(HarnessConfiguration.migratingRenamedID))
            return macro
        }
        // Stable sorting keeps the first spelling in each group. Use the exact
        // same comparison as the editor, including for non-ASCII names.
        let names = result.map(\.name)
        let order = names.indices.sorted { names[$0].caseInsensitiveCompare(names[$1]) == .orderedAscending }
        var repairs = names.indices.filter { names[$0].isEmpty }
        for (previous, current) in zip(order, order.dropFirst()) where !names[current].isEmpty {
            if names[previous].caseInsensitiveCompare(names[current]) == .orderedSame {
                repairs.append(current)
            }
        }
        // Preserve later, explicitly named suffixes and assign repairs in library order.
        var reserved = names
        for index in repairs.sorted() {
            result[index].name = uniqueName(names[index], existingNames: reserved)
            reserved.append(result[index].name)
        }
        return result
    }
}
struct UsageDay: Codable, Identifiable {
    var date: Date
    var presses: [String: Int] = [:]
    var voiceSeconds: Double = 0
    var id: Date { date }
    var count: Int { presses.values.reduce(0, +) }
}
struct VoiceUsageSession: Codable, Identifiable {
    var id = UUID()
    var date: Date
    var seconds: Double
}
struct LocalUsage: Codable {
    var days: [UsageDay] = []
    var sessions: [VoiceUsageSession] = []
    mutating func record(_ input: ControllerInput, at date: Date = Date()) {
        let index = dayIndex(date)
        days[index].presses[input.rawValue, default: 0] += 1
    }
    mutating func recordVoice(seconds: Double, at date: Date = Date()) {
        guard seconds.isFinite, seconds > 0 else { return }
        let index = dayIndex(date)
        days[index].voiceSeconds += seconds
        // Keep `sessions` sorted longest first. Retain enough daily entries
        // for every supported remote's ranking; a global limit would permanently
        // discard shorter sessions from recent days. Only the new session's
        // day can exceed its limit, so only that day is trimmed.
        let session = VoiceUsageSession(date: date, seconds: seconds)
        let position = sessions.firstIndex { $0.seconds < seconds } ?? sessions.endIndex
        sessions.insert(session, at: position)
        let calendar = Calendar.current
        let sameDay = sessions.indices.filter { calendar.isDate(sessions[$0].date, inSameDayAs: date) }
        if sameDay.count > Self.sessionsPerDay, let shortest = sameDay.last { sessions.remove(at: shortest) }
    }
    private static var sessionsPerDay: Int { RemoteProfiles.all.map { $0.inputs.count }.max() ?? 0 }
    private mutating func dayIndex(_ date: Date) -> Int {
        let start = Calendar.current.startOfDay(for: date)
        if let index = days.firstIndex(where: { $0.date == start }) { return index }
        days.append(UsageDay(date: start))
        return days.count - 1
    }
}

struct SettingsBackup: Codable, Equatable {
    var version = 3
    var mapping: RemoteMapping
    var profiles: [SavedKeyProfile]
    var macros: [SavedMacro]
    var phrases: [SavedPhrase]
    var phraseAssignments: PhraseAssignments? = nil
    var harnesses: [HarnessConfiguration]? = nil
    var globalButtons: GlobalButtonSettings? = nil
    var macroPresetsVersion: Int? = nil
    var remoteKeyConfigurations: [String: RemoteKeyConfiguration]? = nil
    var customMacroTags: [MacroTag]? = nil
}

/// Returns `proposedName` (trimmed, or `fallback` when blank), adding " 2",
/// " 3"… until it differs from every existing name, ignoring surrounding
/// whitespace and letter case.
func uniqueName(_ proposedName: String, existingNames: [String], fallback: String) -> String {
    let trimmed = proposedName.trimmingCharacters(in: .whitespacesAndNewlines)
    let base = trimmed.isEmpty ? fallback : trimmed
    var candidate = base
    var suffix = 2
    while existingNames.contains(where: { $0.trimmingCharacters(in: .whitespacesAndNewlines).caseInsensitiveCompare(candidate) == .orderedSame }) {
        candidate = "\(base) \(suffix)"
        suffix += 1
    }
    return candidate
}

/// Usage statistics, observed only by the statistics page. Saving encodes the
/// whole history, so writes are coalesced instead of happening on every press.
@MainActor
final class UsageStore: ObservableObject {
    @Published private(set) var usage: LocalUsage
    private let defaults: UserDefaults
    private let saveDelay: TimeInterval
    private var pendingSave: DispatchWorkItem?

    init(defaults: UserDefaults, saveDelay: TimeInterval = 5) {
        self.defaults = defaults
        self.saveDelay = saveDelay
        usage = SettingsStorage.load(LocalUsage.self, SettingsKeys.Stored.usage, defaults: defaults) ?? LocalUsage()
    }

    func record(_ input: ControllerInput, at date: Date = Date()) {
        usage.record(input, at: date)
        scheduleSave()
    }

    func recordVoice(seconds: Double, at date: Date = Date()) {
        usage.recordVoice(seconds: seconds, at: date)
        scheduleSave()
    }

    func clear() {
        pendingSave?.cancel()
        pendingSave = nil
        usage = LocalUsage()
        SettingsStorage.save(usage, SettingsKeys.Stored.usage, defaults: defaults)
    }

    func flush() {
        guard let pendingSave else { return }
        pendingSave.cancel()
        self.pendingSave = nil
        SettingsStorage.save(usage, SettingsKeys.Stored.usage, defaults: defaults)
    }

    private func scheduleSave() {
        guard pendingSave == nil else { return }
        let work = DispatchWorkItem { [weak self] in self?.flush() }
        pendingSave = work
        DispatchQueue.main.asyncAfter(deadline: .now() + saveDelay, execute: work)
    }
}
