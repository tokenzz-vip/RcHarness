import SwiftUI
import ServiceManagement
import SiriRemoteSupport

@MainActor
struct SiriKeyTargetPicker: View {
    @Binding var target: VoiceKeyTarget

    var body: some View {
        Picker(tr("Siri 键用途", "Siri button"), selection: $target) {
            Text(VoiceKeyTarget.siri.title).tag(VoiceKeyTarget.siri)
            Text(VoiceKeyTarget.dictation.title).tag(VoiceKeyTarget.dictation)
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .accessibilityIdentifier("siri-key-target")
    }
}

@MainActor
struct SiriMicrophoneControls: View {
    @Environment(\.settingsSuccessColor) private var successColor
    @State private var confirmingRemoval = false
    @ObservedObject var model: RemoteDashboardModel
    @ObservedObject private var service: SiriServiceRegistration
    @State private var pendingClear: SiriDiagnosticConflict?

    init(model: RemoteDashboardModel) {
        self.model = model
        self.service = model.siriService
    }

    private var offersLive: Bool {
        model.pausedSiriProfile == nil && service.status == .enabled
            && !service.attaching && !service.restoring && !model.siriMicrophoneAuthorizing && !model.voiceReady
    }

    private var action: SiriMicrophoneAction {
        .primary(status: model.siriMicrophoneStatus, service: service.status, conflict: service.conflict != nil)
    }

    private func checkConfiguration() {
        if offersLive { service.checkConfiguration() }
    }

    private func performAction() {
        switch action {
        case .cancel, .disable: model.onSiriMicrophoneDisable?()
        case .approve: SMAppService.openSystemSettingsLoginItems()
        case .recheck: service.recheckConfiguration()
        case .install, .live:
            model.confirmSiriActivation(install: action == .install)
            if service.awaitingApproval { SMAppService.openSystemSettingsLoginItems() }
        }
    }

    private var hint: String {
        if service.clearing { return service.result }
        if action == .recheck, let conflict = service.conflict { return conflict.message }
        if model.isStreaming { return tr("正在收音，松开 Siri 键结束本次收音。", "Listening. Release the Siri button to stop.") }
        if action == .disable { return model.siriLiveHint }
        if action == .approve {
            return service.awaitingApproval ? tr("允许「\(AppInfo.displayName)」在后台运行后，返回这里继续启用。",
                "Allow \(AppInfo.displayName) to run in the background, then return here to continue.") : tr("请允许「\(AppInfo.displayName)」在后台运行。",
                "Allow \(AppInfo.displayName) to run in the background.")
        }
        if let requirement = model.siriCaptureRequirement { return requirement }
        if action == .install { return tr("需安装语音服务并通过管理员验证。退出应用后，蓝牙实时诊断仍会保留。",
            "Installing the voice service requires administrator approval. Live Bluetooth diagnostics stay on after you quit.") }
        if model.siriMicrophoneStatus == .disabled { return tr("启用需管理员验证。退出应用后，蓝牙实时诊断仍会保留，直至手动停用。",
            "Administrator approval is required. Live Bluetooth diagnostics stay on after you quit until you turn them off.") }
        return model.voiceStatus
    }

    private func microphoneRow<Actions: View>(_ detail: String, warning: Bool = false,
                                                @ViewBuilder actions: () -> Actions) -> some View {
        HStack(spacing: SettingsStyle.Spacing.groups) {
            VStack(alignment: .leading, spacing: 4) {
                Text(tr("遥控器麦克风", "Remote microphone"))
                    .font(SettingsStyle.Typography.listTitle)
                Text(detail)
                    .font(SettingsStyle.Typography.caption)
                    .foregroundStyle(warning ? SettingsStyle.warningColor : SettingsStyle.secondaryText)
                    .lineSpacing(1)
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            actions()
                .controlSize(.regular)
                .fixedSize()
        }
    }

    @ViewBuilder private var primaryAction: some View {
        if service.clearing {
            ProgressView().controlSize(.small)
            if service.canCancelClear { Button(tr("取消清除", "Cancel reset")) { service.cancel() } }
        } else if action == .cancel || action == .disable {
            if action == .cancel { ProgressView().controlSize(.small) }
            Button(action.title, action: performAction)
        } else {
            VStack(alignment: .trailing, spacing: SettingsStyle.Spacing.inline) {
                Button(action.title, action: performAction)
                    .buttonStyle(.borderedProminent)
                    .disabled((action == .install || action == .live) && !model.canPrepareSiriMicrophone)
                if action == .recheck, let clearable = service.conflict?.clearable {
                    Button(tr("清除冲突配置", "Clear conflicts")) { pendingClear = clearable }
                        .controlSize(.small)
                }
            }
        }
    }

    @ViewBuilder private var serviceControls: some View {
        if !model.voiceReady && !model.siriMicrophoneAuthorizing && !service.clearing {
            if service.status != .absent || model.canRestoreSiriAudio { Divider() }
            if service.status != .absent {
                HStack(spacing: SettingsStyle.Spacing.inline) {
                    let ready = service.status == .enabled
                    Image(systemName: ready ? "checkmark.circle.fill" : "clock")
                        .foregroundStyle(ready ? successColor : SettingsStyle.warningColor)
                        .accessibilityHidden(true)
                    Text(ready ? tr("语音服务已注册", "Voice service registered") : tr("等待后台许可", "Awaiting background approval"))
                        .foregroundStyle(SettingsStyle.secondaryText)
                    Spacer(minLength: SettingsStyle.Spacing.inline)
                    if service.awaitingApproval {
                        Button(tr("取消启用", "Cancel")) { service.cancelInstallation() }
                    }
                    Button(tr("移除服务", "Remove service")) { confirmingRemoval = true }
                        .buttonStyle(.borderless)
                        .foregroundStyle(SettingsStyle.secondaryText)
                        .help(tr("移除这台 Mac 上所有 Siri Remote 共用的语音服务。", "Remove the voice service shared by all Siri Remotes on this Mac."))
                        .confirmationDialog(tr("移除 Siri Remote 语音服务？", "Remove the Siri Remote voice service?"), isPresented: $confirmingRemoval,
                                            titleVisibility: .visible) {
                            Button(tr("移除服务", "Remove service"), role: .destructive) {
                                guard !model.voiceReady, !model.siriMicrophoneAuthorizing, model.pausedSiriProfile == nil,
                                      !service.attaching, !service.restoring, !service.clearing else { return }
                                model.removeSiriService()
                            }
                            Button(tr("取消", "Cancel"), role: .cancel) {}
                        } message: {
                            Text(tr("所有 Siri Remote 共用这项服务。下次启用麦克风时需重新安装服务，虚拟麦克风驱动会保留。",
                                "All Siri Remotes use this service. You’ll need to reinstall it next time you enable the microphone. The virtual microphone driver will remain installed."))
                        }
                }
            }
            if model.canRestoreSiriAudio {
                Button(tr("恢复启用前的接收设备和增益", "Restore previous receiver and gain")) { model.restoreSiriAudio() }
                    .help(tr("仅恢复 \(model.remoteProfile.localizedShortName) 的接收设备和增益。",
                        "Restore the receiver and gain only for \(model.remoteProfile.localizedShortName)."))
            }
        }
    }

    @ViewBuilder var body: some View {
        if model.pausedSiriProfile != nil {
            microphoneRow(model.siriLiveHint) {
                Button(tr("结束实时诊断", "Stop live diagnostics")) { model.onEndPausedSiriLive?() }
            }
        } else if service.attaching || service.restoring {
            microphoneRow(service.attaching ? tr("正在检查后台实时诊断", "Checking live diagnostics…") : tr("正在结束上次实时诊断", "Stopping previous diagnostics…")) {
                ProgressView().controlSize(.small)
            }
        } else {
            controls
        }
    }

    private var controls: some View {
        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.controls) {
            microphoneRow(hint, warning: model.isStreaming || (action == .recheck && !service.clearing)) {
                primaryAction
            }
            if model.siriMicrophoneStatus.detail == SiriDiagnosticLink.profileRequiredMessage {
                Link(tr("Apple 蓝牙诊断说明",
                    "Apple’s Bluetooth diagnostics guide"), destination: URL(string: "https://developer.apple.com/feedback-assistant/profiles-and-logs/?name=Bluetooth")!)
            }
            if !service.clearing && !service.result.isEmpty {
                Text(service.result).foregroundStyle(.secondary).textSelection(.enabled)
            }
            serviceControls
        }
        .controlSize(.small)
        .alert(tr("清除这台 Mac 的蓝牙诊断冲突配置？", "Clear conflicting Bluetooth diagnostics settings on this Mac?"), isPresented: Binding(
            get: { pendingClear != nil }, set: { if !$0 { pendingClear = nil } }
        ), presenting: pendingClear) { conflict in
            Button(tr("取消", "Cancel"), role: .cancel) {}
            Button(tr("验证并清除", "Authorize and clear"), role: .destructive) {
                guard offersLive, !service.clearing else { return }
                service.clearConflict(for: model.remoteProfile, confirmed: conflict)
            }
        } message: { _ in
            Text(tr("管理员验证后将关闭蓝牙诊断文件跟踪，恢复额外鉴权。此更改会影响其他应用的诊断，请先退出其他遥控器语音应用。已有日志会保留，麦克风保持关闭。",
                "With administrator approval, this turns off Bluetooth diagnostic file tracing and restores extra authentication. It affects other apps’ diagnostics. Quit other remote voice apps first. Existing logs are kept and the microphone stays off."))
        }
        .onAppear {
            service.refresh()
            checkConfiguration()
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            service.refresh()
            checkConfiguration()
        }
        .onChange(of: offersLive) { _, _ in checkConfiguration() }
        .onChange(of: model.remoteProfile.id) { _, _ in
            pendingClear = nil
            confirmingRemoval = false
            service.reset()
            checkConfiguration()
        }
        .onChange(of: service.status) { old, current in
            guard old == .enabled, current != .enabled, model.remoteProfile.adapter == .siriRemote else { return }
            if model.siriMicrophoneAuthorizing { model.onSiriMicrophoneDisable?() }
        }
        .onChange(of: model.isConnected) { _, connected in if !connected { service.cancel() } }
        .onDisappear { service.cancel() }
        .font(SettingsStyle.Typography.caption)
        .fixedSize(horizontal: false, vertical: true)
    }
}
