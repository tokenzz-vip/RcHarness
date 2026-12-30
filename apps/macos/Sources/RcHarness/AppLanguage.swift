import Foundation
import Observation
import os

enum AppLanguage: String, CaseIterable, Identifiable {
    case system
    case simplifiedChinese = "zh-Hans"
    case english = "en"

    var id: String { rawValue }

    init(preference: String?) {
        self = preference.flatMap(Self.init(rawValue:)) ?? .system
    }

    var title: String {
        switch self {
        case .system: tr("跟随系统", "System")
        case .simplifiedChinese: "简体中文"
        case .english: "English"
        }
    }

    func resolved(system: String = Locale.preferredLanguages.first ?? "") -> Self {
        guard self == .system else { return self }
        let language = system.prefix { $0 != "-" && $0 != "_" }
        return language.lowercased() == "zh" ? .simplifiedChinese : .english
    }

    // All windows share one interface language. Tracking reads here also refreshes
    // views that don't own the dashboard model, without resetting their state.
    @Observable fileprivate final class Interface {
        // Audio callbacks may format an error off the main queue.
        private let value = OSAllocatedUnfairLock(initialState: AppLanguage.simplifiedChinese)
        var language: AppLanguage {
            get {
                access(keyPath: \.language)
                return value.withLock { $0 }
            }
            set {
                withMutation(keyPath: \.language) { value.withLock { $0 = newValue } }
            }
        }
    }
    private static let interface = Interface()
    static var current: AppLanguage { interface.language }
    static var locale: Locale { Locale(identifier: current.rawValue) }
    static var dateTime: Date.FormatStyle {
        Date.FormatStyle(date: .abbreviated, time: .shortened, locale: locale)
    }
    static var isEnglish: Bool { current == .english }

    @MainActor
    func apply() {
        let language = resolved()
        if Self.interface.language != language { Self.interface.language = language }
    }
}

/// Translate UI strings at presentation time. Stored names, identifiers and
/// the text sent by a shortcut or phrase must stay independent of this choice.
func tr(_ chinese: @autoclosure () -> String, _ english: @autoclosure () -> String) -> String {
    AppLanguage.isEnglish ? english() : chinese()
}

/// The Bluetooth adapter retains its last message between callbacks. Resolve
/// that message when it is shown so a language change doesn't require reconnecting.
func localizedVoiceStatus(_ status: String) -> String {
    guard AppLanguage.isEnglish else { return status }
    switch status {
    case "遥控器麦克风未连接": return "Remote microphone disconnected"
    case "遥控器麦克风未启用", "遥控器麦克风已关闭": return "Remote microphone off"
    case "正在连接遥控器麦克风": return "Connecting to remote microphone"
    case "遥控器麦克风已连接": return "Remote microphone connected"
    case "正在接收遥控器麦克风": return "Receiving audio"
    case "正在等待遥控器按键连接": return "Waiting for the remote’s buttons to connect"
    case "已连接多个遥控器，请只保留一台后再使用遥控器麦克风": return "Disconnect all but one remote to use its microphone."
    case "发现多个匹配的遥控器，无法确定语音设备": return "Multiple remotes match. Can’t identify the microphone."
    case "正在寻找遥控器语音服务": return "Looking for the remote’s voice service"
    case "遥控器麦克风连接超时；请按键唤醒": return "Connection timed out. Press a button to wake the remote."
    case "遥控器麦克风已断开，等待重连": return "Microphone disconnected. Waiting to reconnect."
    case "正在确认遥控器型号与 PnP 身份": return "Verifying the remote model and PnP identity"
    case "型号已确认，正在连接遥控器麦克风": return "Model verified. Connecting to the remote microphone."
    case "读取遥控器特征失败": return "Couldn’t read remote characteristics"
    case "遥控器语音协议不受支持": return "Unsupported remote voice protocol"
    case "遥控器返回了不受支持的语音格式": return "Unsupported audio format"
    case "蓝牙暂不可用": return "Bluetooth unavailable"
    case "读取遥控器语音服务失败": return "Couldn’t read the remote’s voice service"
    case "遥控器语音通知已失效": return "Remote voice notifications expired"
    default: return status
    }
}
