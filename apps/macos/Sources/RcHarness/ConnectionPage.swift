import SwiftUI

struct ConnectionPage: View {
    @Environment(\.settingsSuccessColor) private var successColor
    private enum Section: Hashable { case audio, globalButtons }
    @ObservedObject var model: RemoteDashboardModel
    @Binding var revealGlobalButtons: Bool
    @State private var uninstallMicrophoneVisible = false
    @State private var remoteMenuHovered = false

    var body: some View {
        HStack(alignment: .top, spacing: SettingsStyle.Spacing.groups) {
            remotePanel
                .frame(width: 224)
                .padding([.leading, .vertical], SettingsStyle.pagePadding)
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(spacing: SettingsStyle.Spacing.groups) {
                        connectionInfoPanel
                        if model.remoteProfile.supportsRemoteMicrophone {
                            VStack(spacing: SettingsStyle.Spacing.groups) {
                                if model.remoteProfile.adapter == .siriRemote {
                                    siriKeyPanel
                                }
                                audioPanel
                            }
                            .id(Section.audio)
                            microphonePanel
                        }
                        GlobalButtonsPanel(model: model).id(Section.globalButtons)
                        MouseModePanel(model: model)
                        // An existing driver is shared across profiles. Keep
                        // its update and removal controls reachable.
                        if !model.remoteProfile.supportsRemoteMicrophone, model.microphoneComponentPresent {
                            microphonePanel.id(Section.audio)
                        }
                    }
                    .padding([.trailing, .vertical], SettingsStyle.pagePadding)
                }
                .onChange(of: revealGlobalButtons, initial: true) { _, reveal in
                    if reveal {
                        proxy.scrollTo(Section.globalButtons, anchor: .top)
                        revealGlobalButtons = false
                    }
                }
                .onChange(of: model.noticeNavigationRequest?.id, initial: true) { _, _ in
                    guard let request = model.noticeNavigationRequest, request.action == .connection else { return }
                    proxy.scrollTo(Section.audio, anchor: .top)
                    model.finishNoticeNavigation(request.id)
                }
            }
        }
    }

    private var siriKeyPanel: some View {
        SettingsPanel {
            HStack(spacing: SettingsStyle.Spacing.inline) {
                Label("Siri 键", systemImage: "mic")
                    .font(SettingsStyle.Typography.panelTitle)
                    .labelStyle(ConnectionPanelLabelStyle())
                    .accessibilityAddTraits(.isHeader)
                SettingsStatus(title: model.voiceTarget.title)
                if model.voiceTarget == .dictation {
                    Text(model.voiceHoldShortcut.label)
                        .font(SettingsStyle.Typography.caption)
                        .foregroundStyle(SettingsStyle.secondaryText)
                        .lineLimit(1)
                        .help(model.voiceHoldShortcut.label)
                }
                Spacer(minLength: SettingsStyle.Spacing.inline)
                Button("按键设置") { model.openButtonEditor(.options) }
                    .controlSize(.small)
                    .fixedSize()
                    .help("更改 Siri 键用途和听写快捷键")
                    .accessibilityIdentifier("siri-key-settings")
            }
            SiriMicrophoneControls(model: model)
        }
    }

    private var remotePanel: some View {
        SettingsPanel {
            VStack(spacing: SettingsStyle.Spacing.groups) {
                VStack(spacing: 6) {
                    Text(model.remoteProfile.shortName)
                        .font(.system(size: 14, weight: .semibold))
                        .multilineTextAlignment(.center)
                    if let subtitle = model.remoteProfile.modelSubtitle {
                        Text(subtitle)
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(.secondary)
                    }
                }
                LiveRemoteArtwork(live: model.live, profile: model.remoteProfile)
                    .frame(height: 400)
                RemoteProfileMenu(model: model) {
                    HStack(spacing: SettingsStyle.Spacing.inline) {
                        Text(model.remoteProfile.shortName)
                            .font(SettingsStyle.Typography.body.weight(.medium))
                            .lineLimit(1)
                        Spacer(minLength: 0)
                        Circle().fill(model.isConnected ? successColor : .secondary)
                            .frame(width: 6, height: 6)
                        Image(systemName: "chevron.down")
                            .font(.system(size: 10, weight: .semibold))
                            .foregroundStyle(.secondary)
                    }
                    .foregroundStyle(.primary)
                    .padding(.horizontal, 10)
                    .frame(height: 36)
                    .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: SettingsStyle.controlRadius))
                    .overlay {
                        RoundedRectangle(cornerRadius: SettingsStyle.controlRadius)
                            .fill(Color.primary.opacity(remoteMenuHovered ? 0.04 : 0))
                    }
                    .overlay {
                        RoundedRectangle(cornerRadius: SettingsStyle.controlRadius)
                            .strokeBorder(Color.primary.opacity(remoteMenuHovered ? 0.18 : 0.10))
                    }
                    .contentShape(RoundedRectangle(cornerRadius: SettingsStyle.controlRadius))
                }
                .onHover { remoteMenuHovered = $0 }
                .help("更换遥控器")
                .accessibilityLabel("更换遥控器，当前：\(model.remoteProfile.shortName)")
                .accessibilityHint("选择要使用的遥控器型号")
            }
            .frame(maxWidth: .infinity)
        }
    }

    private var missingPermissionHint: String? {
        if !model.inputGranted || !model.accessibilityGranted {
            return "按键映射需要输入监控和辅助功能权限。"
        }
        if model.remoteProfile.adapter == .g10sProBT, model.useRemoteMicrophone,
           !model.bluetoothGranted || !model.microphoneGranted {
            return "使用 G10 麦克风需要蓝牙和麦克风权限。"
        }
        return nil
    }

    private var connectionInfoPanel: some View {
        SettingsPanel {
            HStack(spacing: SettingsStyle.Spacing.controls) {
                Label("连接信息", systemImage: "antenna.radiowaves.left.and.right")
                    .font(SettingsStyle.Typography.panelTitle)
                    .labelStyle(ConnectionPanelLabelStyle())
                Spacer(minLength: 8)
                Button("立即重新连接") { model.rescan() }
                    .buttonStyle(.bordered)
                Button("打开蓝牙设置") {
                    openSystemSettings("x-apple.systempreferences:com.apple.BluetoothSettings")
                }
                .buttonStyle(.bordered)
            }
            .controlSize(.small)
            if let missingPermissionHint {
                HStack {
                    Text(missingPermissionHint)
                        .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                    Spacer(minLength: 8)
                    Button("打开设置 → 权限") { model.openPermissions() }
                        .controlSize(.small)
                }
            }
            HStack(alignment: .top, spacing: SettingsStyle.Spacing.groups) {
                ConnectionInfoItem(
                    title: "按键连接",
                    value: model.isConnected ? "已连接" : "等待连接",
                    color: model.isConnected ? successColor : .secondary
                )
                if model.remoteProfile.adapter == .g10sProBT, !model.useRemoteMicrophone {
                    ConnectionInfoItem(title: "遥控器麦克风", value: "已关闭", color: .secondary)
                } else if model.remoteProfile.supportsBLEVoice {
                    ConnectionInfoItem(
                        title: "语音连接",
                        value: model.voiceReady ? "已连接" : "等待连接",
                        color: model.voiceReady ? successColor : .secondary
                    )
                    .help(model.voiceStatus)
                } else if model.remoteProfile.adapter == .siriRemote {
                    let status = model.pausedSiriProfile == nil ? model.siriMicrophoneStatus : .liveReady
                    let showStatus = model.isConnected || status == .liveReady
                    ConnectionInfoItem(title: "遥控器麦克风",
                                       value: showStatus ? status.title : "等待连接",
                                       color: siriMicrophoneColor(status))
                        .help(status == .liveReady ? model.siriLiveHint : (model.isConnected ? status.detail : "请先连接遥控器"))
                }
                VStack(alignment: .leading, spacing: 4) {
                    Text("电量").font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                    Label(model.batteryLevel.map(batteryPercentageText(for:)) ?? "未知",
                          systemImage: batterySymbol(for: model.batteryLevel ?? 0))
                        .font(SettingsStyle.Typography.body.weight(.medium))
                        .foregroundStyle(.secondary)
                }
                .fixedSize(horizontal: true, vertical: false)
                .frame(minWidth: 62, alignment: .leading)
            }
            if model.remoteProfile.adapter == .g10sProBT, !model.isConnected {
                Text(model.remoteProfile.pairingHint)
                    .font(SettingsStyle.Typography.body).fixedSize(horizontal: false, vertical: true)
            }
            if model.remoteProfile.adapter == .g10sProBT, !model.useRemoteMicrophone {
                Text("当前使用听写工具选择的麦克风。可在「按键 → 语音键」中开启遥控器麦克风。")
                    .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
            }
        }
    }

    private func siriMicrophoneColor(_ status: SiriMicrophoneStatus) -> Color {
        guard model.isConnected else { return .secondary }
        switch status {
        case .liveReady: return model.pausedSiriProfile == nil && model.siriCaptureRequirement == nil ? successColor : .secondary
        case .authorizationFailed, .audioFailed: return SettingsStyle.errorColor
        case .checking, .waitingForAdmin, .waitingForService: return SettingsStyle.warningColor
        case .disabled, .cancelled, .needsConfirmation: return .secondary
        }
    }

    private var microphonePanel: some View {
        SettingsPanel("虚拟麦克风组件", symbol: "mic") {
            HStack {
                Text("组件状态").font(SettingsStyle.Typography.body)
                Spacer()
                SettingsStatus(title: microphoneStatusTitle, color: model.microphoneInstalled && !model.microphoneUpdateAvailable ? successColor : SettingsStyle.warningColor)
            }
            Text(model.remoteProfile.supportsRemoteMicrophone ? VoiceSetupGuidance.systemDefault
                 : "此组件供其他支持语音输入的遥控器使用。卸载会影响这些遥控器。")
                .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
            HStack {
                Button(microphoneInstallTitle) { model.installMicrophone() }
                    .disabled(model.microphoneOperationInProgress)
                if model.microphoneComponentPresent {
                    Button("卸载") { uninstallMicrophoneVisible = true }
                        .disabled(model.microphoneOperationInProgress)
                }
                Button("系统默认输入") { openSystemSettings("x-apple.systempreferences:com.apple.Sound-Settings.extension?input") }
            }.controlSize(.small)
            .confirmationDialog("卸载 RcHarness 麦克风组件？", isPresented: $uninstallMicrophoneVisible, titleVisibility: .visible) {
                Button("卸载", role: .destructive) { model.uninstallMicrophone() }
                Button("取消", role: .cancel) {}
            } message: {
                Text("需要管理员授权，并会短暂重启系统音频服务。")
            }
        }
    }

    private var microphoneStatusTitle: String {
        if model.microphoneOperationInProgress { return "正在处理" }
        if model.microphoneUpdateAvailable { return "需要更新" }
        return model.microphoneInstalled ? "已安装" : "未安装"
    }

    private var microphoneInstallTitle: String {
        if model.microphoneUpdateAvailable { return "更新麦克风组件" }
        return model.microphoneComponentPresent ? "重新安装麦克风组件" : "安装麦克风组件"
    }

    private var audioPanel: some View {
        SettingsPanel("遥控器语音", symbol: "waveform") {
            Text("遥控器麦克风 → 接收设备 → 目标语音应用")
                .font(SettingsStyle.Typography.body).foregroundStyle(SettingsStyle.secondaryText)
            Picker("接收设备", selection: $model.outputUID) {
                if !model.selectedOutputAvailable {
                    Text("所选设备不可用").tag(model.outputUID)
                }
                ForEach(model.outputDevices) { device in Text(device.name).tag(device.id) }
            }.font(SettingsStyle.Typography.body)
            if model.voiceTarget == .siri {
                Button("打开系统声音输入设置") {
                    openSystemSettings("x-apple.systempreferences:com.apple.Sound-Settings.extension?input")
                }.controlSize(.small)
            }
            Text(model.voiceTarget == .siri ? "请在 Mac 上开启 Siri，并将系统声音输入设为上方接收设备。" : VoiceSetupGuidance.selectReceiver)
                .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: SettingsStyle.Spacing.controls) {
                Text("增益").font(SettingsStyle.Typography.body)
                Slider(value: $model.gain, in: 0...24, step: 1)
                    .frame(maxWidth: 400)
                    .accessibilityLabel("语音增益")
                Text("\(Int(model.gain)) dB").font(.system(size: 12, design: .monospaced)).frame(width: 48, alignment: .trailing)
            }
            Text("0 dB 不额外放大；音频仍会轻度降噪与限幅。增益会放大环境噪声，可从 6–12 dB 开始。")
                .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
            if case .failed(let message) = model.audioOutputState {
                Text(message).font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.errorColor)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Button("刷新音频设备") { model.refreshDevices(forceReload: true) }
                Button("发送 1 秒测试音") { model.playTestTone() }
                    .disabled(model.audioBusy || !model.selectedOutputAvailable)
                Spacer(minLength: 8)
                SettingsStatus(title: model.audioOutputDescription, color: audioStatusColor)
                    .accessibilityLabel("音频状态：" + model.audioOutputDescription)
                    .help("收音：\(model.voiceStatus)\n输出：\(model.audioOutputDescription)")
            }.controlSize(.small)
            Text(VoiceSetupGuidance.checkInputLevel)
                .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var audioStatusColor: Color {
        switch model.audioOutputState {
        case .streaming: successColor
        case .preparing, .draining: SettingsStyle.warningColor
        case .failed: SettingsStyle.errorColor
        case .idle: model.selectedOutputAvailable ? successColor : .secondary
        }
    }
}

private struct ConnectionInfoItem: View {
    let title: String
    let value: String
    let color: Color

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
            HStack(spacing: 5) {
                Circle().fill(color).frame(width: 6, height: 6)
                Text(value).font(SettingsStyle.Typography.body.weight(.medium))
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct ConnectionPanelLabelStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: SettingsStyle.Spacing.inline) {
            configuration.icon.foregroundStyle(.secondary)
            configuration.title
        }
    }
}
