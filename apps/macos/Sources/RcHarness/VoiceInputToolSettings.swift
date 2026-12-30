import AppKit
import SwiftUI

enum VoiceInputTool: String, CaseIterable, Identifiable {
    case weChat, doubao, chatterfly

    private static let chatterflyVoiceAction = "scrollToRow:voiceShortcut"

    var id: String { rawValue }
    var title: String {
        switch self {
        case .weChat: tr("微信输入法设置", "WeType Settings")
        case .doubao: tr("豆包输入法设置", "Doubao Settings")
        case .chatterfly: tr("Chatterfly 设置", "Chatterfly Settings")
        }
    }
    var bundleIdentifier: String {
        switch self {
        case .weChat: "com.tencent.inputmethod.wetype"
        case .doubao: "com.bytedance.inputmethod.doubaoime"
        case .chatterfly: "com.tencent.inputmethod.chatterfly"
        }
    }
    var applicationName: String {
        switch self {
        case .weChat: "WeType.app"
        case .doubao: "DoubaoIme.app"
        case .chatterfly: "Chatterfly.app"
        }
    }
    var settingsBundleIdentifier: String {
        switch self {
        case .weChat: "com.tencent.WeTypeSettings"
        case .doubao: "com.bytedance.inputmethod.doubaoime.settings"
        case .chatterfly: "com.tencent.ChatterflyPreference"
        }
    }
    var settingsPaths: [String] {
        switch self {
        case .weChat: ["Contents/MacOS/WeTypeSettings.app"]
        case .doubao: ["Contents/Applications/DoubaoImeSettings.app", "Contents/DoubaoImeSettings.app"]
        case .chatterfly: ["Contents/ChatterflyPreference.app"]
        }
    }
    var arguments: [String] {
        switch self {
        case .weChat: ["--ShowVoiceInputShortcut"]
        case .doubao: ["--openTab", "voice"]
        case .chatterfly: ["-YBPreferenceAction=\(Self.chatterflyVoiceAction)"]
        }
    }

    // Launch arguments alone are ignored when a settings app is already running.
    var notificationName: Notification.Name {
        switch self {
        case .weChat: Notification.Name("WeType2Settings_channel")
        case .doubao: Notification.Name("DoubaoImeSettings.navigateToTab")
        case .chatterfly: Notification.Name("kYuanbaoYBPreferenceDidReceiveActivateRequestNotification")
        }
    }
    var notificationObject: String? { self == .weChat ? "ShowVoiceInputShortcut" : nil }
    var notificationUserInfo: [String: String]? {
        switch self {
        case .weChat: nil
        case .doubao: ["tab": "voice"]
        case .chatterfly: ["action": Self.chatterflyVoiceAction]
        }
    }
}

struct InstalledVoiceInputTool: Identifiable, Equatable {
    let tool: VoiceInputTool
    let settingsURL: URL
    var id: VoiceInputTool { tool }
}

@MainActor
enum VoiceInputToolSettings {
    static func installed(
        fileManager: FileManager = .default,
        directories: [URL]? = nil,
        applicationURL: (String) -> URL? = { NSWorkspace.shared.urlForApplication(withBundleIdentifier: $0) }
    ) -> [InstalledVoiceInputTool] {
        let roots = directories ?? [
            fileManager.homeDirectoryForCurrentUser.appendingPathComponent("Library/Input Methods"),
            URL(fileURLWithPath: "/Library/Input Methods", isDirectory: true),
        ]
        return VoiceInputTool.allCases.compactMap { tool in
            var candidates = roots.map { $0.appendingPathComponent(tool.applicationName, isDirectory: true) }
            if let registered = applicationURL(tool.bundleIdentifier) { candidates.append(registered) }
            for candidate in candidates {
                guard Bundle(url: candidate)?.bundleIdentifier == tool.bundleIdentifier else { continue }
                for path in tool.settingsPaths {
                    let settingsURL = candidate.appendingPathComponent(path, isDirectory: true)
                    guard let bundle = Bundle(url: settingsURL),
                          bundle.bundleIdentifier == tool.settingsBundleIdentifier,
                          let executable = bundle.executableURL,
                          fileManager.isExecutableFile(atPath: executable.path) else { continue }
                    return InstalledVoiceInputTool(tool: tool, settingsURL: settingsURL)
                }
            }
            return nil
        }
    }

    static func open(_ installed: InstalledVoiceInputTool) async throws {
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.arguments = installed.tool.arguments
        configuration.activates = true
        // Reuse the settings process; new instances produce duplicate windows.
        _ = try await NSWorkspace.shared.openApplication(at: installed.settingsURL, configuration: configuration)
        let tool = installed.tool
        DistributedNotificationCenter.default().postNotificationName(
            tool.notificationName, object: tool.notificationObject,
            userInfo: tool.notificationUserInfo, deliverImmediately: true
        )
    }
}

@MainActor
struct VoiceInputToolSettingsButtons: View {
    @Environment(\.scenePhase) private var scenePhase
    @State private var installed: [InstalledVoiceInputTool] = []
    @State private var opening: Set<VoiceInputTool> = []
    @State private var failure: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) { buttons }
                VStack(alignment: .leading, spacing: 10) { buttons }
            }
            if let failure {
                Text(failure).foregroundStyle(SettingsStyle.errorColor).fixedSize(horizontal: false, vertical: true)
            }
        }
        .onAppear { refresh() }
        .onChange(of: scenePhase) { _, phase in if phase == .active { refresh() } }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in refresh() }
    }

    @ViewBuilder private var buttons: some View {
        Button(tr("打开键盘设置", "Keyboard Settings")) { openSystemSettings("x-apple.systempreferences:com.apple.Keyboard-Settings.extension") }
        ForEach(installed) { inputTool in
            Button(inputTool.tool.title) {
                opening.insert(inputTool.tool)
                failure = nil
                Task { @MainActor in
                    defer { opening.remove(inputTool.tool) }
                    do { try await VoiceInputToolSettings.open(inputTool) }
                    catch {
                        Log.settings.error("Could not open voice input settings: \(error.localizedDescription, privacy: .public)")
                        failure = tr("无法打开\(inputTool.tool.title)，请从输入法菜单打开语音输入设置。",
                            "Couldn’t open \(inputTool.tool.title). Open voice input settings from your input method menu.")
                        refresh()
                    }
                }
            }
            .disabled(opening.contains(inputTool.tool))
            .help(tr("打开语音输入设置中的快捷键区域", "Open voice shortcut settings"))
            .accessibilityHint(tr("打开语音输入设置中的快捷键区域", "Open voice shortcut settings"))
        }
    }

    private func refresh() { installed = VoiceInputToolSettings.installed() }
}
