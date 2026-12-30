import AppKit
import Darwin
import SwiftUI

@MainActor
struct FeedbackSheet: View {
    let model: RemoteDashboardModel
    var endpoint = IssueFeedback.endpoint

    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @FocusState private var titleFocused: Bool
    @State private var title = ""
    @State private var description = ""
    @State private var includesDiagnostics = false
    @State private var isSubmitting = false
    @State private var error: String?
    @State private var browserStatus: String?
    @State private var issue: IssueFeedback.CreatedIssue?

    init(model: RemoteDashboardModel, endpoint: URL? = IssueFeedback.endpoint, showsDiagnosticsInitially: Bool = false) {
        self.model = model
        self.endpoint = endpoint
        _includesDiagnostics = State(initialValue: showsDiagnosticsInitially)
    }

    private var environmentSummary: String {
        let os = ProcessInfo.processInfo.operatingSystemVersion
        return "\(AppInfo.fullName) \(AppInfo.version) (\(AppInfo.build)) · macOS \(os.majorVersion).\(os.minorVersion).\(os.patchVersion) · CPU \(Self.cpuArchitecture) · \(model.remoteProfile.model)"
    }

    private static let cpuArchitecture: String = {
        #if arch(arm64)
        return "arm64"
        #else
        var translated: Int32 = 0
        var size = MemoryLayout.size(ofValue: translated)
        let result = sysctlbyname("sysctl.proc_translated", &translated, &size, nil, 0)
        return result == 0 && translated == 1 ? "arm64" : "x86_64"
        #endif
    }()

    private var diagnostics: String {
        var lines = [
            tr("遥控器连接：\(model.isConnected ? "已连接" : "未连接")", "Remote: \(model.isConnected ? "connected" : "disconnected")"),
            tr("辅助功能：\(model.accessibilityGranted ? "已授权" : "未授权")", "Accessibility: \(model.accessibilityGranted ? "granted" : "not granted")"),
            tr("输入监控：\(model.inputGranted ? "已授权" : "未授权")", "Input Monitoring: \(model.inputGranted ? "granted" : "not granted")")
        ]
        if model.remoteProfile.supportsRemoteMicrophone {
            lines.append(tr("蓝牙：\(model.bluetoothGranted ? "已授权" : "未授权")", "Bluetooth: \(model.bluetoothGranted ? "granted" : "not granted")"))
            lines.append(tr("麦克风：\(model.microphoneGranted ? "已授权" : "未授权")", "Microphone: \(model.microphoneGranted ? "granted" : "not granted")"))
            lines.append(model.remoteProfile.supportsBLEVoice
                         ? tr("语音服务：\(model.voiceReady ? "已就绪" : "未就绪")", "Voice service: \(model.voiceReady ? "ready" : "not ready")")
                         : tr("Siri 键：\(model.voiceTarget.title)，遥控器麦克风：\(model.voiceReady ? "已授权" : "未启用")", "Siri button: \(model.voiceTarget.title), remote mic: \(model.voiceReady ? "granted" : "disabled")"))
            lines.append(tr("虚拟麦克风：\(model.microphoneInstalled ? "已安装" : "未安装")", "Virtual microphone: \(model.microphoneInstalled ? "installed" : "not installed")"))
        } else {
            lines.append(tr("遥控器输入：HID 按键，语音键触发快捷键，使用听写工具选择的麦克风", "HID buttons and dictation shortcut using the dictation app’s microphone"))
        }
        return lines.joined(separator: "\n")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.groups) {
            Text(tr("提交反馈", "Send feedback")).font(SettingsStyle.Typography.dialogTitle)
            if let issue {
                Text(tr("已创建 Issue #\(issue.number)", "Created issue #\(issue.number)"))
                HStack {
                    Link(tr("查看 GitHub Issue", "View GitHub issue"), destination: issue.url)
                    Spacer()
                    Button(tr("完成", "Done")) { dismiss() }.keyboardShortcut(.defaultAction)
                }
            } else {
                form
            }
        }
        .padding(SettingsStyle.pagePadding)
        .frame(width: 540)
        .fixedSize(horizontal: false, vertical: true)
        .interactiveDismissDisabled(isSubmitting)
        .onAppear { titleFocused = true }
    }

    private var form: some View {
        let trimmedTitle = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedDescription = description.trimmingCharacters(in: .whitespacesAndNewlines)
        let details = includesDiagnostics ? tr("\n\n### 诊断信息\n\n```text\n\(diagnostics)\n```", "\n\n### Diagnostics\n\n```text\n\(diagnostics)\n```") : ""
        let feedback = IssueFeedback(title: trimmedTitle, body: tr("\(trimmedDescription)\n\n### 运行环境\n\n\(environmentSummary)\(details)", "\(trimmedDescription)\n\n### Environment\n\n\(environmentSummary)\(details)"))
        let draft = endpoint == nil ? feedback.githubDraft : nil

        return VStack(alignment: .leading, spacing: SettingsStyle.Spacing.groups) {
            VStack(alignment: .leading, spacing: SettingsStyle.Spacing.controls) {
                VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
                    Text(tr("标题", "Title")).font(.callout.weight(.medium))
                    TextField(tr("简要概括问题或建议", "Summarize the problem or suggestion"), text: $title)
                        .accessibilityLabel(tr("标题", "Title"))
                        .focused($titleFocused)
                }
                VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
                    Text(tr("描述", "Description")).font(.callout.weight(.medium))
                    TextEditor(text: $description)
                        .font(.body)
                        .frame(height: 110)
                        .border(Color.secondary.opacity(0.25))
                        .accessibilityLabel(tr("描述", "Description"))
                    Text(model.remoteProfile.adapter == .g10sProBT
                         ? tr("报告按键问题时，请说明连接方式、按下的键和飞鼠开关状态。", "For button issues, include the connection type, the button you pressed and whether the air mouse was on.")
                         : tr("报告问题时，请尽量附上复现步骤。", "Please include steps to reproduce the issue.")).foregroundStyle(.secondary)
                }
                Text(environmentSummary).foregroundStyle(.secondary).textSelection(.enabled)
                Toggle(tr("附上诊断信息", "Include diagnostics"), isOn: $includesDiagnostics)
                    .toggleStyle(.checkbox)
                if includesDiagnostics {
                    Text(diagnostics)
                        .font(.system(.callout, design: .monospaced))
                        .lineSpacing(4)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(SettingsStyle.controlPadding)
                        .background(SettingsStyle.subtle, in: RoundedRectangle(cornerRadius: SettingsStyle.controlRadius))
                }
            }
            .disabled(isSubmitting)

            Text(draft == nil ? tr("提交内容会公开显示在 GitHub Issues。", "Your submission will be public on GitHub Issues.") : tr("内容会在你到 GitHub 确认发布后公开。", "Your feedback will be public once you confirm it on GitHub."))
                .foregroundStyle(.secondary)

            if let message = feedback.validationMessage ?? error {
                Text(message).foregroundStyle(SettingsStyle.errorColor)
            } else if let browserStatus {
                Text(browserStatus).foregroundStyle(.secondary)
            }
            HStack {
                if isSubmitting {
                    ProgressView().controlSize(.small)
                    Text(tr("正在提交", "Submitting")).foregroundStyle(.secondary)
                }
                Spacer()
                Button(tr("取消", "Cancel")) { dismiss() }.keyboardShortcut(.cancelAction).disabled(isSubmitting)
                Button(actionTitle(needsBodyPaste: draft?.needsBodyPaste == true)) {
                    if let endpoint {
                        submit(feedback, to: endpoint)
                    } else if let draft {
                        openDraft(draft, feedback: feedback)
                    }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(isSubmitting || trimmedTitle.isEmpty || trimmedDescription.isEmpty || feedback.validationMessage != nil)
            }
        }
        .font(.callout)
    }

    private func actionTitle(needsBodyPaste: Bool) -> String {
        if endpoint != nil { return tr("提交到 GitHub", "Submit to GitHub") }
        return needsBodyPaste ? tr("复制正文并前往 GitHub", "Copy text and open GitHub") : tr("前往 GitHub", "Open GitHub")
    }

    private func openDraft(_ draft: (url: URL, needsBodyPaste: Bool), feedback: IssueFeedback) {
        error = nil
        browserStatus = nil
        if draft.needsBodyPaste { model.copy(feedback.body) }
        openURL(draft.url) { accepted in
            if accepted {
                browserStatus = draft.needsBodyPaste ? tr("正文已复制，请粘贴到 GitHub 的描述栏后发布。", "Text copied. Paste it into the description on GitHub before submitting.") : tr("已打开 GitHub，请在浏览器中确认发布。", "Confirm your submission in the browser.")
            } else {
                error = tr("无法打开 GitHub，请检查默认浏览器后重试。", "Couldn’t open GitHub. Check your default browser and try again.")
            }
        }
    }

    private func submit(_ feedback: IssueFeedback, to endpoint: URL) {
        isSubmitting = true
        error = nil
        Task {
            defer { isSubmitting = false }
            do {
                issue = try await feedback.submit(to: endpoint)
            } catch IssueFeedback.SubmissionError.rateLimited {
                self.error = tr("提交过于频繁，请稍后重试。", "Too many submissions. Try again later.")
            } catch {
                self.error = tr("未能确认提交结果。请先查看 GitHub Issues，再决定是否重试。", "Couldn’t confirm submission. Check GitHub Issues before retrying.")
            }
        }
    }
}
