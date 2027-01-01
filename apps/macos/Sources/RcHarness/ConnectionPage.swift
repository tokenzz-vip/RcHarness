import SwiftUI

struct ConnectionPage: View {
    static let remotePanelWidth: CGFloat = 224
    @Environment(\.settingsSuccessColor) private var successColor
    private enum Section: Hashable { case audio, globalButtons }
    @ObservedObject var model: RemoteDashboardModel
    @Binding var revealGlobalButtons: Bool
    @State private var uninstallMicrophoneVisible = false
    @State private var remoteMenuHovered = false

    var body: some View {
        HStack(alignment: .top, spacing: SettingsStyle.Spacing.groups) {
            remotePanel
                .frame(width: Self.remotePanelWidth)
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
                Label(tr("Siri 键", "Siri button"), systemImage: "mic")
                    .font(SettingsStyle.Typography.panelTitle)
                    .labelStyle(ConnectionPanelLabelStyle())
                    .accessibilityAddTraits(.isHeader)
                SettingsStatus(title: model.voiceTarget.title)
                if model.voiceTarget == .dictation {
                    Text(model.voiceHoldShortcut.localizedLabel)
                        .font(SettingsStyle.Typography.caption)
                        .foregroundStyle(SettingsStyle.secondaryText)
                        .lineLimit(1)
                        .help(model.voiceHoldShortcut.localizedLabel)
                }
                Spacer(minLength: SettingsStyle.Spacing.inline)
                Button(tr("按键设置", "Edit button")) { model.openButtonEditor(.options) }
                    .controlSize(.small)
                    .fixedSize()
                    .help(tr("更改 Siri 键用途和听写快捷键", "Change the Siri button action and dictation shortcut"))
                    .accessibilityIdentifier("siri-key-settings")
            }
            SiriMicrophoneControls(model: model)
        }
    }

    private var remotePanel: some View {
        SettingsPanel {
            VStack(spacing: SettingsStyle.Spacing.groups) {
                VStack(spacing: 6) {
                    Text(model.remoteProfile.localizedShortName)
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
                RemotePairingHint(buttons: model.remoteProfile.pairingButtons)
                RemoteProfileMenu(model: model) {
                    HStack(spacing: SettingsStyle.Spacing.inline) {
                        Text(model.remoteProfile.localizedShortName)
                            .font(SettingsStyle.Typography.body.weight(.medium))
                            .lineLimit(1)
                            .minimumScaleFactor(0.88)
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
                .help(tr("更换遥控器", "Change remote"))
                .accessibilityLabel(tr("更换遥控器，当前：\(model.remoteProfile.localizedShortName)", "Change remote, currently \(model.remoteProfile.localizedShortName)"))
                .accessibilityHint(tr("选择要使用的遥控器型号", "Choose a remote model"))
            }
            .frame(maxWidth: .infinity)
        }
    }

    private var missingPermissionHint: String? {
        if !model.inputGranted || !model.accessibilityGranted {
            return tr("按键映射需要输入监控和辅助功能权限。", "Button mapping requires Input Monitoring and Accessibility.")
        }
        if model.remoteProfile.adapter == .g10sProBT, model.useRemoteMicrophone,
           !model.bluetoothGranted || !model.microphoneGranted {
            return tr("使用 G10 麦克风需要蓝牙和麦克风权限。", "The G10 microphone requires Bluetooth and Microphone access.")
        }
        return nil
    }

    private var connectionInfoPanel: some View {
        SettingsPanel {
            HStack(spacing: SettingsStyle.Spacing.controls) {
                Label(tr("连接信息", "Connection status"), systemImage: "antenna.radiowaves.left.and.right")
                    .font(SettingsStyle.Typography.panelTitle)
                    .labelStyle(ConnectionPanelLabelStyle())
                Spacer(minLength: 8)
                Button(tr("立即重新连接", "Reconnect")) { model.rescan() }
                    .buttonStyle(.bordered)
                Button(tr("打开蓝牙设置", "Bluetooth Settings")) {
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
                    Button(tr("打开设置 → 权限", "Open Permissions")) { model.openPermissions() }
                        .controlSize(.small)
                }
            }
            HStack(alignment: .top, spacing: SettingsStyle.Spacing.groups) {
                ConnectionInfoItem(
                    title: tr("按键连接", "Buttons"),
                    value: model.isConnected ? tr("已连接", "Connected") : tr("等待连接", "Waiting"),
                    color: model.isConnected ? successColor : .secondary
                )
                if model.remoteProfile.adapter == .g10sProBT, !model.useRemoteMicrophone {
                    ConnectionInfoItem(title: tr("遥控器麦克风", "Remote microphone"), value: tr("已关闭", "Off"), color: .secondary)
                } else if model.remoteProfile.supportsBLEVoice {
                    ConnectionInfoItem(
                        title: tr("语音连接", "Voice"),
                        value: model.voiceReady ? tr("已连接", "Connected") : tr("等待连接", "Waiting"),
                        color: model.voiceReady ? successColor : .secondary
                    )
                    .help(model.voiceStatus)
                } else if model.remoteProfile.adapter == .siriRemote {
                    let status = model.pausedSiriProfile == nil ? model.siriMicrophoneStatus : .liveReady
                    let showStatus = model.isConnected || status == .liveReady
                    ConnectionInfoItem(title: tr("遥控器麦克风", "Remote microphone"),
                                       value: showStatus ? status.title : tr("等待连接", "Waiting"),
                                       color: siriMicrophoneColor(status))
                        .help(status == .liveReady ? model.siriLiveHint : (model.isConnected ? status.detail : tr("请先连接遥控器",
                            "Connect the remote first")))
                }
                VStack(alignment: .leading, spacing: 4) {
                    Text(tr("电量", "Battery")).font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                    Label(model.batteryLevel.map(batteryPercentageText(for:)) ?? tr("未知", "Unknown"),
                          systemImage: batterySymbol(for: model.batteryLevel ?? 0))
                        .font(SettingsStyle.Typography.body.weight(.medium))
                        .foregroundStyle(.secondary)
                }
                .fixedSize(horizontal: true, vertical: false)
                .frame(minWidth: 62, alignment: .leading)
            }
            if model.remoteProfile.adapter == .g10sProBT, !model.isConnected {
                Text(model.remoteProfile.localizedPairingHint)
                    .font(SettingsStyle.Typography.body).fixedSize(horizontal: false, vertical: true)
            }
            if model.remoteProfile.adapter == .g10sProBT, !model.useRemoteMicrophone {
                Text(tr("当前使用听写工具选择的麦克风。可在「按键 → 语音键」中开启遥控器麦克风。",
                    "Using the microphone selected in your dictation app. To use the remote microphone, go to Buttons → Voice."))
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
        SettingsPanel(tr("虚拟麦克风组件", "Virtual microphone"), symbol: "mic") {
            HStack {
                Text(tr("组件状态", "Status")).font(SettingsStyle.Typography.body)
                Spacer()
                SettingsStatus(title: microphoneStatusTitle, color: model.microphoneInstalled && !model.microphoneUpdateAvailable ? successColor : SettingsStyle.warningColor)
            }
            Text(model.remoteProfile.supportsRemoteMicrophone ? VoiceSetupGuidance.systemDefault
                 : tr("此组件供其他支持语音输入的遥控器使用。卸载会影响这些遥控器。", "Other voice remotes use this microphone. Uninstalling it will affect them too."))
                .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
            HStack {
                Button(model.microphoneInstallTitle) { model.installMicrophone() }
                    .disabled(model.microphoneOperationInProgress)
                if model.microphoneComponentPresent {
                    Button(tr("卸载", "Uninstall")) { uninstallMicrophoneVisible = true }
                        .disabled(model.microphoneOperationInProgress)
                }
                Button(tr("系统默认输入",
                    "Sound Input Settings")) { openSystemSettings("x-apple.systempreferences:com.apple.Sound-Settings.extension?input") }
            }.controlSize(.small)
            .confirmationDialog(tr("卸载虚拟麦克风组件？",
                "Uninstall the virtual microphone?"), isPresented: $uninstallMicrophoneVisible, titleVisibility: .visible) {
                Button(tr("卸载", "Uninstall"), role: .destructive) { model.uninstallMicrophone() }
                Button(tr("取消", "Cancel"), role: .cancel) {}
            } message: {
                Text(tr("需要管理员授权，并会短暂重启系统音频服务。", "This requires administrator approval and briefly restarts the macOS audio service."))
            }
        }
    }

    private var microphoneStatusTitle: String {
        if model.microphoneOperationInProgress { return tr("正在处理", "Working…") }
        if model.microphoneUpdateAvailable { return tr("需要更新", "Update required") }
        return model.microphoneInstalled ? tr("已安装", "Installed") : tr("未安装", "Not installed")
    }

    private var audioPanel: some View {
        SettingsPanel(tr("遥控器语音", "Voice input"), symbol: "waveform") {
            Text(tr("遥控器麦克风 → 接收设备 → 目标语音应用", "Remote microphone → Receiver → Voice app"))
                .font(SettingsStyle.Typography.body).foregroundStyle(SettingsStyle.secondaryText)
            Picker(tr("接收设备", "Receiver"), selection: $model.outputUID) {
                if !model.selectedOutputAvailable {
                    Text(tr("所选设备不可用", "Selected device unavailable")).tag(model.outputUID)
                }
                ForEach(model.outputDevices) { device in Text(device.name).tag(device.id) }
            }.font(SettingsStyle.Typography.body)
            if model.voiceTarget == .siri {
                Button(tr("打开系统声音输入设置", "Open Sound Input Settings")) {
                    openSystemSettings("x-apple.systempreferences:com.apple.Sound-Settings.extension?input")
                }.controlSize(.small)
            }
            Text(model.voiceTarget == .siri ? tr("请在 Mac 上开启 Siri，并将系统声音输入设为上方接收设备。",
                "Enable Siri on your Mac and set the system audio input to this receiver.") : VoiceSetupGuidance.selectReceiver)
                .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: SettingsStyle.Spacing.controls) {
                Text(tr("增益", "Gain")).font(SettingsStyle.Typography.body)
                Slider(value: $model.gain, in: 0...24, step: 1)
                    .frame(maxWidth: 400)
                    .accessibilityLabel(tr("语音增益", "Microphone gain"))
                Text("\(Int(model.gain)) dB").font(.system(size: 12, design: .monospaced)).frame(width: 48, alignment: .trailing)
            }
            Text(tr("0 dB 不额外放大；音频仍会轻度降噪与限幅。增益会放大环境噪声，可从 6–12 dB 开始。",
                "At 0 dB, only noise reduction and limiting apply. Gain also amplifies background noise. Try 6–12 dB to start."))
                .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
            if case .failed(let message) = model.audioOutputState {
                Text(message).font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.errorColor)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Button(tr("刷新音频设备", "Refresh devices")) { model.refreshDevices(forceReload: true) }
                Button(tr("发送 1 秒测试音", "Play 1s test tone")) { model.playTestTone() }
                    .disabled(model.audioBusy || !model.selectedOutputAvailable)
                Spacer(minLength: 8)
                SettingsStatus(title: model.audioOutputDescription, color: audioStatusColor)
                    .accessibilityLabel(tr("音频状态：", "Audio status: ") + model.audioOutputDescription)
                    .help(tr("收音：\(model.voiceStatus)\n输出：\(model.audioOutputDescription)",
                        "Input: \(model.voiceStatus)\nOutput: \(model.audioOutputDescription)"))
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

struct RemotePairingHint: View {
    let buttons: [ControllerInput]

    var body: some View {
        if !buttons.isEmpty {
            HStack(spacing: 3) {
                Text(tr("长按", "Hold"))
                ForEach(buttons, id: \.self) { button in
                    if button != buttons.first { Text("+") }
                    Text(button == .buttonA ? "OK" : button.label)
                        .fontWeight(.semibold)
                        .foregroundStyle(Color.primary)
                        .padding(.horizontal, 4)
                        .padding(.vertical, 2)
                        .background(SettingsStyle.buttonBackground, in: RoundedRectangle(cornerRadius: SettingsStyle.itemRadius))
                }
                Text(tr("进行蓝牙配对", "to pair"))
            }
            .font(SettingsStyle.Typography.small)
            .foregroundStyle(SettingsStyle.secondaryText)
            .lineLimit(1)
            .accessibilityElement(children: .combine)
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
