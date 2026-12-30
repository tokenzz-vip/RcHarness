import Foundation
import CoreGraphics
import IOKit.hid
import SiriRemoteSupport

enum RemoteAdapter: Equatable {
    case xiaomi, chromecast, g10sProBT, siriRemote

    var usesATVVVoiceButton: Bool { self == .chromecast }
}

enum SiriRemoteGeneration: Int {
    case second = 2, third, fourth

    var chargingPort: String {
        switch self {
        case .second: "Lightning"
        case .third, .fourth: "USB-C"
        }
    }
}

/// Hardware-specific identity lives in a profile so additional Bluetooth/HID
/// remotes can be added without changing the common mapping layer. HID
/// discovery, native-key suppression and BLE voice all match through it.
struct RemoteProfile: Identifiable, Equatable {
    let id: String
    let displayName: String
    /// Short name shown in the dashboard.
    let shortName: String
    let model: String
    /// Fixed, visible part of every key scheme name for this remote.
    let keyProfilePrefix: String
    let vendorID: Int?
    let productID: Int?
    /// BLE Device Information model numbers accepted for the voice service.
    /// Empty when the remote does not use ATVV.
    let voiceModelNumbers: Set<String>
    /// Whether this adapter permits voice sessions that outlive the key release.
    let supportsVoiceTap: Bool
    /// Normalized (trimmed, lowercased) Bluetooth names matched exactly.
    let bluetoothNames: Set<String>
    /// Normalized name fragments matched as substrings.
    let bluetoothNameFragments: [String]
    /// Base inputs exported to the shared device catalog.
    let inputs: [ControllerInput]
    /// The G10 voice key is handled by the Mac client only.
    var macOSInputs: [ControllerInput] { adapter == .g10sProBT ? inputs + [.options] : inputs }
    var adapter: RemoteAdapter = .xiaomi
    /// Exact IOHID Product strings for models whose VID/PID is not yet captured.
    var hidProductNames: [String] = []
    /// Physical appearance is independent of the shared HID/voice adapter.
    var artwork: RemoteArtwork = .xiaomi2Pro
    /// PnP vendor namespaces observed for this model's exact VID/PID.
    var voicePnPVendorIDSources: Set<UInt8> = [2]
    /// Physical buttons held together to enter Bluetooth pairing mode.
    var pairingButtons: [ControllerInput] = []
    var pairingHint: String = ""
    /// Limit software gestures when firmware handles a press itself.
    var triggerOverrides: [ControllerInput: [ButtonTrigger]] = [:]

    func supportedTriggers(for input: ControllerInput) -> [ButtonTrigger] {
        triggerOverrides[input] ?? input.supportedTriggers
    }

    var modelCaption: String {
        guard case .siriRemote(let generation) = artwork else { return model }
        return "\(model) · \(generation.chargingPort)"
    }

    var modelSubtitle: String? { modelCaption == shortName ? nil : modelCaption }

    var siriManagementMatching: [String: Int]? {
        guard adapter == .siriRemote, vendorID == SiriRemoteProfile.vendorID, let productID else { return nil }
        return SiriRemoteProfile(rawValue: productID)?.managementMatching
    }

    var siriAudioMatching: [String: Int]? {
        guard adapter == .siriRemote, let vendorID, let productID else { return nil }
        return ["VendorID": vendorID, "ProductID": productID,
                "PrimaryUsagePage": 0x0C, "PrimaryUsage": 0x04]
    }

    var siriTouchMatching: [String: Int]? {
        guard adapter == .siriRemote, let vendorID, let productID else { return nil }
        return ["VendorID": vendorID, "ProductID": productID,
                "PrimaryUsagePage": 0x0D, "PrimaryUsage": 0x01]
    }

    // IORegistry and the SDK use different spellings for the same BLE transport.
    private static let bleTransports = ["Bluetooth Low Energy", kIOHIDTransportBluetoothLowEnergyValue]
    var requiresBLEIdentity: Bool { adapter == .g10sProBT }

    var hidMatching: [[String: Any]] {
        guard requiresBLEIdentity, let vendorID, let productID else { return hidServiceMatching }
        return Self.bleTransports.map { ["VendorID": vendorID, "ProductID": productID, "Transport": $0] }
    }

    // hidutil services can inherit transport from a parent. Include every
    // candidate when checking that a native-key write targets a unique service.
    var hidServiceMatching: [[String: Any]] {
        if let vendorID, let productID {
            // AppleBluetoothRemote exposes separate button, audio, touch and
            // management interfaces with the same IDs. Only open the buttons.
            if adapter == .siriRemote {
                return [["VendorID": vendorID, "ProductID": productID,
                         "PrimaryUsagePage": 0x0C, "PrimaryUsage": 0x01]]
            }
            return [["VendorID": vendorID, "ProductID": productID]]
        }
        return hidProductNames.map { ["Product": $0] }
    }

    /// Shared VID/PIDs identify candidates, not a specific model. Confirm those
    /// through Device Information before enabling HID input; native-key
    /// suppression may begin earlier to prevent a mismatched voice key leak.
    var requiresHIDModelConfirmation: Bool {
        guard let vendorID, let productID else { return false }
        return RemoteProfiles.all.contains {
            $0.id != id && $0.vendorID == vendorID && $0.productID == productID
        }
    }

    func matchesHID(vendorID: Int?, productID: Int?, name: String?, transport: String? = nil,
                    modelNumber: String? = nil) -> Bool {
        if let vendor = self.vendorID, let product = self.productID {
            guard vendorID == vendor, productID == product else { return false }
            if requiresBLEIdentity {
                guard let transport, Self.bleTransports.contains(transport), matchesBluetoothName(name) else { return false }
            }
            return !requiresHIDModelConfirmation || acceptsVoiceModel(modelNumber)
        }
        return name.map { hidProductNames.contains($0) } ?? false
    }

    /// BLE confirms the selected model; each HID device must also belong to
    /// that model. Older systems without a device model can only fall back to
    /// BLE confirmation when there is a single physical candidate.
    func matchesHIDDevice(vendorID: Int?, productID: Int?, name: String?, transport: String? = nil,
                          confirmedModelNumber: String?, deviceModelNumber: String?, isOnlyCandidate: Bool) -> Bool {
        guard !requiresHIDModelConfirmation || acceptsVoiceModel(confirmedModelNumber) else { return false }
        let deviceModel = deviceModelNumber?.trimmingCharacters(in: .controlCharacters.union(.whitespacesAndNewlines))
        let model = deviceModel.flatMap { $0.isEmpty ? nil : $0 } ?? (isOnlyCandidate ? confirmedModelNumber : nil)
        return matchesHID(vendorID: vendorID, productID: productID, name: name, transport: transport, modelNumber: model)
    }

    var supportsVoiceInput: Bool { macOSInputs.contains(.options) }
    // G10 reports a short search pulse even when the voice button stays down.
    var supportsVoiceHold: Bool { adapter != .g10sProBT }
    var supportsRemoteMicrophone: Bool { supportsBLEVoice || adapter == .siriRemote }
    var supportsBLEVoice: Bool { adapter == .g10sProBT || !voiceModelNumbers.isEmpty }
    var usesAccessoryBattery: Bool { adapter == .siriRemote || adapter == .g10sProBT }
    var supportsVoicePnPIdentity: Bool {
        (adapter == .chromecast || adapter == .g10sProBT) && vendorID != nil && productID != nil
    }

    func label(for input: ControllerInput) -> String {
        if adapter == .g10sProBT && input == .home { return tr("主页（长按返回）", "Home (hold Back)") }
        if adapter == .siriRemote {
            if input == .home { return tr("TV / 主页", "TV / Home") }
            if input == .options { return tr("Siri 键", "Siri") }
        }
        return input.label
    }

    func matchesBluetoothName(_ name: String?) -> Bool {
        guard let name else { return false }
        let normalized = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return bluetoothNames.contains(normalized) || bluetoothNameFragments.contains { normalized.contains($0) }
    }

    func acceptsVoiceModel(_ model: String?) -> Bool {
        guard let model else { return false }
        return voiceModelNumbers.contains(model)
    }

    /// The Chromecast's model string varies by firmware. Its standard BLE PnP
    /// identity uses the same VID/PID as HID. Firmware 26.2 reports these
    /// identifiers with vendor source 1; retain source 2 compatibility as well.
    func acceptsVoicePnPID(_ data: Data) -> Bool {
        let bytes = Array(data)
        guard supportsVoicePnPIdentity, let vendorID, let productID,
              bytes.count == 7, voicePnPVendorIDSources.contains(bytes[0]) else { return false }
        return Int(bytes[1]) | Int(bytes[2]) << 8 == vendorID
            && Int(bytes[3]) | Int(bytes[4]) << 8 == productID
    }
}

extension RemoteProfile {
    var localizedShortName: String {
        guard AppLanguage.isEnglish else { return shortName }
        switch artwork {
        case .xiaomi2: return "Xiaomi Remote 2"
        case .xiaomi2Pro: return "Xiaomi Remote 2 Pro"
        case .chromecast: return "Chromecast Remote"
        case .siriRemote(let generation): return "Siri Remote \(generation.rawValue)"
        case .g10sProBT: return shortName
        }
    }

    var localizedDisplayName: String {
        adapter == .g10sProBT ? tr(displayName, "\(shortName) Air Mouse") : displayName
    }

    var localizedPairingHint: String {
        guard AppLanguage.isEnglish else { return pairingHint }
        switch adapter {
        case .xiaomi:
            return "Hold both buttons until the remote appears under Nearby Devices in Bluetooth settings. Release them and click Connect."
        case .chromecast:
            return "Hold both buttons for about 3 seconds until the light flashes. Select the remote in Bluetooth settings and click Connect."
        case .g10sProBT:
            return "Use Bluetooth directly. Hold OK and Back until the light flashes, then connect to G10_REMOTE in Bluetooth settings."
        case .siriRemote:
            return "Keep the remote near your Mac and hold both buttons for about 5 seconds. Connect to the new device in Bluetooth settings. It may appear as a serial number."
        }
    }
}

enum RemoteProfiles {
    /// Xiaomi Bluetooth Remote 2 (RC001-MS). RC001 and RC003 share the same
    /// HID identity and ATVV v1 transport; the Device Information model keeps
    /// the two products distinct during the BLE handshake.
    static let xiaomiRC001 = RemoteProfile(
        id: "xiaomi-rc001",
        displayName: "Xiaomi Bluetooth Remote 2 (RC001-MS)",
        shortName: "小米蓝牙遥控器 2",
        model: "RC001-MS",
        keyProfilePrefix: "RC1-",
        vendorID: 0x2717,
        productID: 0x32B8,
        voiceModelNumbers: ["RC001", "RC001-MS"],
        supportsVoiceTap: false,
        bluetoothNames: ["mi rc", "xiaomi bluetooth remote 2", "小米蓝牙语音遥控器", "小米蓝牙遥控器2"],
        bluetoothNameFragments: ["xiaomi bluetooth remote 2", "小米蓝牙遥控器"],
        inputs: [.buttonA, .buttonB, .buttonY, .options, .menu, .home, .power,
                 .dpadUp, .dpadDown, .dpadLeft, .dpadRight, .leftShoulder, .rightShoulder],
        artwork: .xiaomi2,
        pairingButtons: [.home, .menu],
        pairingHint: "保持同时长按，直到遥控器出现在蓝牙设置的“附近设备”中，再松开并点击“连接”。"
    )

    static let xiaomiRC003 = RemoteProfile(
        id: "xiaomi-rc003-ms",
        displayName: "Xiaomi Bluetooth Remote 2 Pro (RC003-MS)",
        shortName: "小米蓝牙遥控器 2 Pro",
        model: "RC003-MS",
        keyProfilePrefix: "RC3-",
        vendorID: 0x2717,
        productID: 0x32B8,
        voiceModelNumbers: ["RC003", "RC003-MS"],
        supportsVoiceTap: false,
        bluetoothNames: ["mi rc", "小米蓝牙语音遥控器", "xiaomi bluetooth voice remote"],
        bluetoothNameFragments: ["xiaomi bluetooth remote 2", "小米蓝牙遥控器"],
        inputs: [.buttonA, .buttonB, .buttonY, .options, .menu, .home, .power,
                 .dpadUp, .dpadDown, .dpadLeft, .dpadRight, .leftShoulder, .rightShoulder],
        pairingButtons: [.home, .menu],
        pairingHint: "保持同时长按，直到遥控器出现在蓝牙设置的“附近设备”中，再松开并点击“连接”。"
    )

    static let googleG9N9N = RemoteProfile(
        id: "google-g9n9n", displayName: "Google Chromecast Voice Remote (G9N9N)",
        shortName: "Chromecast 遥控器", model: "G9N9N",
        keyProfilePrefix: "G9N-",
        vendorID: 0x18D1, productID: 0x9450,
        voiceModelNumbers: ["G9N9N"], supportsVoiceTap: true,
        bluetoothNames: ["chromecast remote", "chromecast voice remote", "g9n9n"],
        bluetoothNameFragments: [],
        inputs: [.buttonA, .buttonB, .options, .home, .power,
                 .dpadUp, .dpadDown, .dpadLeft, .dpadRight, .leftShoulder, .rightShoulder,
                 .mute, .inputSource, .youtube, .netflix],
        adapter: .chromecast,
        artwork: .chromecast,
        voicePnPVendorIDSources: [1, 2],
        pairingButtons: [.buttonB, .home],
        pairingHint: "同时长按约 3 秒，直到指示灯开始闪烁，再在蓝牙设置中选择遥控器并点击“连接”。"
    )

    // The Bluetooth air mouse shares its numeric identity with T1-Remote.
    // Require a known product name for both input and native-key protection.
    static let g10sProBT = RemoteProfile(
        id: "g10s-pro-bt", displayName: "G10S PRO BT 飞鼠遥控器",
        shortName: "G10S PRO BT", model: "G10S PRO BT", keyProfilePrefix: "G10-",
        vendorID: 0x620A, productID: 0x0407,
        voiceModelNumbers: [], supportsVoiceTap: true,
        bluetoothNames: ["g10_remote", "g10-remote", "g10 remote", "g10s pro bt", "g10s-pro-bt", "g10s_pro_bt", "g10s pro"],
        bluetoothNameFragments: [],
        inputs: [.power, .playPause, .dpadUp, .dpadDown, .dpadLeft, .dpadRight, .buttonA,
                 .buttonB, .home, .menu, .pageUp, .pageDown, .rightShoulder, .leftShoulder, .delete, .mute],
        adapter: .g10sProBT, artwork: .g10sProBT,
        voicePnPVendorIDSources: [1],
        pairingButtons: [.buttonA, .buttonB],
        pairingHint: "仅支持蓝牙直连。同时长按 OK 和返回键，待指示灯闪烁后，在 Mac 蓝牙设置中连接 G10_REMOTE。",
        // Two Back reports can form a double tap. A hold reports Home instead.
        // Holding Menu toggles the backlight locally without a HID report.
        triggerOverrides: [.buttonB: [.single, .double], .home: [.single], .menu: [.single, .double]]
    )

    // AppleEmbeddedBluetoothButtons uses the Bluetooth SIG vendor ID.
    // The advertised product name can be the individual remote's serial.
    static let siriRemote2 = siriRemote(generation: .second, model: "A2540", productID: SiriRemoteProfile.second.rawValue)
    static let siriRemote3 = siriRemote(generation: .third, model: "A2854", productID: SiriRemoteProfile.third.rawValue)
    static let siriRemote4 = siriRemote(generation: .fourth, model: "A3592", productID: SiriRemoteProfile.fourth.rawValue)

    private static func siriRemote(generation: SiriRemoteGeneration, model: String, productID: Int) -> RemoteProfile {
        let number = generation.rawValue
        return RemoteProfile(
            id: "apple-siri-remote-\(number)",
            displayName: "Apple Siri Remote \(number) (\(model))",
            shortName: "Siri Remote 第 \(number) 代", model: model, keyProfilePrefix: "SR\(number)-",
            vendorID: SiriRemoteProfile.vendorID, productID: productID,
            voiceModelNumbers: [], supportsVoiceTap: false,
            bluetoothNames: [], bluetoothNameFragments: [],
            inputs: [.power, .dpadUp, .dpadDown, .dpadLeft, .dpadRight, .buttonA,
                     .buttonB, .home, .options, .playPause, .rightShoulder, .mute, .leftShoulder],
            adapter: .siriRemote, artwork: .siriRemote(generation),
            pairingButtons: [.buttonB, .rightShoulder],
            pairingHint: "将遥控器靠近 Mac，同时按住约 5 秒，在蓝牙设置中选择新出现的设备并连接。设备名可能是一串序列号。"
        )
    }

    static let all: [RemoteProfile] = [xiaomiRC001, xiaomiRC003, googleG9N9N, g10sProBT, siriRemote2, siriRemote3, siriRemote4]
}

enum ControllerInput: String, Hashable, CaseIterable, Codable {
    case buttonA, buttonB, buttonY, options, menu, home, power
    case dpadUp, dpadDown, dpadLeft, dpadRight
    case leftShoulder, rightShoulder
    case mute, inputSource, youtube, netflix, playPause
    case pageUp, pageDown, delete

    var label: String {
        switch self {
        case .power: tr("电源键", "Power")
        case .buttonA: tr("确认 OK", "OK")
        case .buttonB: tr("返回", "Back")
        case .buttonY: tr("自定义键", "Custom")
        case .options: tr("语音键", "Voice")
        case .menu: tr("菜单", "Menu")
        case .home: tr("主页", "Home")
        case .dpadUp: tr("上", "Up")
        case .dpadDown: tr("下", "Down")
        case .dpadLeft: tr("左", "Left")
        case .dpadRight: tr("右", "Right")
        case .leftShoulder: tr("音量 −", "Volume −")
        case .rightShoulder: tr("音量 +", "Volume +")
        case .mute: tr("静音", "Mute")
        case .inputSource: tr("输入源", "Input")
        case .youtube: "YouTube"
        case .netflix: "Netflix"
        case .playPause: tr("播放 / 暂停", "Play / Pause")
        case .pageUp: tr("上一页", "Page Up")
        case .pageDown: tr("下一页", "Page Down")
        case .delete: tr("删除", "Delete")
        }
    }

    /// SF Symbol shown for this input in the dashboard.
    var symbol: String {
        switch self {
        case .power: "power"
        case .buttonA: "circle.inset.filled"
        case .buttonB: "arrow.uturn.backward"
        case .buttonY: "tv"
        case .options: "mic"
        case .menu: "line.3.horizontal"
        case .home: "house"
        case .dpadUp: "chevron.up"
        case .dpadDown: "chevron.down"
        case .dpadLeft: "chevron.left"
        case .dpadRight: "chevron.right"
        case .leftShoulder: "speaker.minus"
        case .rightShoulder: "speaker.plus"
        case .mute: "speaker.slash"
        case .inputSource: "rectangle.on.rectangle"
        case .youtube: "play.rectangle"
        case .netflix: "film"
        case .playPause: "playpause"
        case .pageUp: "arrow.up.to.line"
        case .pageDown: "arrow.down.to.line"
        case .delete: "delete.left"
        }
    }
}

enum ControllerOperationMode: Hashable { case mapping, native }

enum HarnessFocusTarget: String {
    case chatGPT = "chatgpt", claude, cursor, deepSeek = "deepseek", workBuddy = "workbuddy", openCode = "opencode"
}

enum RemoteAction: String, CaseIterable, Codable, Identifiable, Hashable {
    case enter, backspace, rapidDelete, escape, arrowUp, arrowDown, arrowLeft, arrowRight
    // Preserve the stored value used by existing mappings and backups.
    case switchToNativeMode = "toggleMode"
    case toggleMouseMode
    case rightCommand, copy, paste, browserBack, browserForward
    case mouseLeft, mouseRight, pointerUp, pointerDown, pointerLeft, pointerRight
    case scrollUp, scrollDown, volumeUp, volumeDown, recordedShortcut, openApplication, disabled
    case leftCommand, fn, leftOption, rightOption, playPause, mute, phrase, macro
    case openHarnessSwitcher, openPhrases, showShortcuts, showAllWindows, switchApplications, showDesktop, focusChatGPT
    case focusClaude, focusCursor, focusDeepSeek, focusWorkBuddy, focusOpenCode

    static let harnessFocusActions: [Self] = [.focusChatGPT, .focusClaude, .focusCursor, .focusDeepSeek, .focusWorkBuddy, .focusOpenCode]
    static let interactiveActions: [Self] = [.switchToNativeMode, .toggleMouseMode, .switchApplications, .openHarnessSwitcher, .openPhrases, .showShortcuts]

    var harnessFocusTarget: HarnessFocusTarget? {
        switch self {
        case .focusChatGPT: .chatGPT
        case .focusClaude: .claude
        case .focusCursor: .cursor
        case .focusDeepSeek: .deepSeek
        case .focusWorkBuddy: .workBuddy
        case .focusOpenCode: .openCode
        default: nil
        }
    }

    static let voiceTriggerActions: [Self] = [.fn, .leftCommand, .rightCommand, .leftOption, .rightOption]

    init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let value = try container.decode(String.self)
        // Keep older mappings readable after removing the screenshot action.
        if value == "screenshot" {
            self = .disabled
        } else if let action = Self(rawValue: value) {
            self = action
        } else {
            throw DecodingError.dataCorruptedError(in: container, debugDescription: "Unknown remote action: \(value)")
        }
    }

    var id: String { rawValue }
    var label: String {
        switch self {
        case .enter: "Enter"
        case .backspace: "Backspace"
        case .rapidDelete: tr("快速删除（按住连续退格）", "Hold to delete")
        case .escape: "Escape"
        case .arrowUp: tr("方向键 ↑", "Arrow ↑")
        case .arrowDown: tr("方向键 ↓", "Arrow ↓")
        case .arrowLeft: tr("方向键 ←", "Arrow ←")
        case .arrowRight: tr("方向键 →", "Arrow →")
        case .switchToNativeMode: tr("停止遥控器映射", "Pause mapping")
        case .toggleMouseMode: tr("切换鼠标模式", "Toggle mouse mode")
        case .rightCommand: tr("按住右侧 Command", "Hold Right Command")
        case .showAllWindows: tr("查看所有窗口 (Control + ↑)", "Mission Control (⌃↑)")
        case .switchApplications: tr("切换应用 (⌘ Tab)", "Switch apps (⌘ Tab)")
        case .showDesktop: tr("显示桌面", "Show desktop")
        case .copy: tr("复制 (⌘C)", "Copy (⌘C)")
        case .paste: tr("粘贴 (⌘V)", "Paste (⌘V)")
        case .browserBack: tr("浏览器后退 (⌘[)", "Back (⌘[)")
        case .browserForward: tr("浏览器前进 (⌘])", "Forward (⌘])")
        case .mouseLeft: tr("鼠标左键", "Left click")
        case .mouseRight: tr("鼠标右键", "Right click")
        case .pointerUp: tr("移动指针 ↑", "Move pointer ↑")
        case .pointerDown: tr("移动指针 ↓", "Move pointer ↓")
        case .pointerLeft: tr("移动指针 ←", "Move pointer ←")
        case .pointerRight: tr("移动指针 →", "Move pointer →")
        case .scrollUp: tr("向上滚动", "Scroll up")
        case .scrollDown: tr("向下滚动", "Scroll down")
        case .volumeUp: tr("系统音量 +", "System volume +")
        case .volumeDown: tr("系统音量 −", "System volume −")
        case .recordedShortcut: tr("录制的快捷键", "Recorded shortcut")
        case .openApplication: tr("打开应用", "Open app")
        case .disabled: tr("未设置", "Not set")
        case .leftCommand: tr("按住左侧 Command", "Hold Left Command")
        case .fn: tr("按住 Fn / 地球键", "Hold Fn / Globe")
        case .leftOption: tr("按住左侧 Option", "Hold Left Option")
        case .rightOption: tr("按住右侧 Option", "Hold Right Option")
        case .playPause: tr("播放 / 暂停", "Play / Pause")
        case .mute: tr("系统静音", "Mute system audio")
        case .phrase: tr("输入常用语", "Insert phrase")
        case .macro: tr("执行组合动作", "Run macro")
        case .openHarnessSwitcher: tr("打开运行中的应用列表", "Show running apps")
        case .openPhrases: tr("唤出常用语", "Show phrases")
        case .showShortcuts: tr("查看快捷键", "View shortcuts")
        case .focusChatGPT: tr("打开聚焦ChatGPT", "Focus ChatGPT")
        case .focusClaude: tr("打开聚焦Claude", "Focus Claude")
        case .focusCursor: tr("打开聚焦Cursor", "Focus Cursor")
        case .focusDeepSeek: tr("打开聚焦DeepSeek", "Focus DeepSeek")
        case .focusWorkBuddy: tr("打开聚焦WorkBuddy", "Focus WorkBuddy")
        case .focusOpenCode: tr("打开聚焦OpenCode", "Focus OpenCode")
        }
    }
}

enum PhraseLanguage: String, Codable {
    case chinese, english
}

/// A keyboard shortcut recorded in the mapping editor. Named to avoid
/// confusion with SwiftUI.KeyboardShortcut; legacy JSON remains readable.
struct RecordedShortcut: Codable, Equatable, Hashable {
    let keyCode: UInt16
    let modifiers: UInt64
    let label: String
    /// Present for selected voice chords; nil preserves legacy shortcut JSON.
    var modifierKeyCodes: [UInt16]? = nil

    static let voiceHoldDefault = RecordedShortcut(keyCode: VirtualKey.function, modifiers: CGEventFlags.maskSecondaryFn.rawValue, label: "Fn / 地球键")
    static let voiceTapDefault = voiceHoldDefault
}

struct ButtonMapping: Codable, Equatable {
    var action: RemoteAction
    var shortcut: RecordedShortcut?
    var applicationPath: String?
    var referenceID: String?

    static let siriLauncher = ButtonMapping(action: .openApplication, applicationPath: "/System/Applications/Siri.app")

    /// Legacy modifier actions remain readable while new voice bindings store
    /// a recorded shortcut directly.
    var shortcutForVoice: RecordedShortcut? {
        switch action {
        case .recordedShortcut: return shortcut
        case .fn: return .voiceHoldDefault
        case .leftCommand: return RecordedShortcut(keyCode: 0x37, modifiers: 0x00100008, label: "左侧 Command")
        case .rightCommand: return RecordedShortcut(keyCode: 0x36, modifiers: 0x00100010, label: "右侧 Command")
        case .leftOption: return RecordedShortcut(keyCode: 0x3A, modifiers: 0x00080020, label: "左侧 Option")
        case .rightOption: return RecordedShortcut(keyCode: 0x3D, modifiers: 0x00080040, label: "右侧 Option")
        default: return nil
        }
    }
}

struct RemoteMapping: Codable, Equatable {
    var buttons: [String: ButtonMapping]

    subscript(_ input: ControllerInput) -> ButtonMapping {
        get { buttons[input.rawValue] ?? ButtonMapping(action: .disabled) }
        set { buttons[input.rawValue] = newValue }
    }

    static var defaults: RemoteMapping {
        var result = RemoteMapping(buttons: [:])
        let actions: [ControllerInput: RemoteAction] = [
            .buttonA: .enter, .buttonB: .backspace, .menu: .switchToNativeMode,
            .options: .rightCommand, .home: .escape,
            .dpadUp: .arrowUp, .dpadDown: .arrowDown,
            .dpadLeft: .arrowLeft, .dpadRight: .arrowRight,
            .leftShoulder: .volumeDown, .rightShoulder: .volumeUp,
            .buttonY: .disabled,
            .mute: .mute, .inputSource: .switchToNativeMode,
            .youtube: .copy, .netflix: .paste,
        ]
        for (input, action) in actions { result[input] = ButtonMapping(action: action) }
        return result
    }

    /// Mapping saved by versions that predate key profiles, used only as the
    /// first default profile when no profile has been saved yet.
    static func legacy(profileID: String, defaults: UserDefaults = .standard) -> RemoteMapping? {
        SettingsStorage.load(RemoteMapping.self, SettingsKeys.Stored.legacyMapping(profileID: profileID), defaults: defaults)
    }
}
