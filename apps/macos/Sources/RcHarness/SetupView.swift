import AppKit
import SwiftUI

/// Both routes share the main window, so closing and reopening it preserves the
/// guide's place and the settings window never sits behind a separate wizard.
@MainActor
struct HarnessRootView: View {
    @ObservedObject var model: RemoteDashboardModel
    @ObservedObject var setup: SetupFlow

    var body: some View {
        Group {
            if setup.isPresented {
                SetupView(model: model, setup: setup)
            } else {
                RemoteDashboardView(model: model)
            }
        }
    }
}

@MainActor
struct SetupView: View {
    @Environment(\.settingsSuccessColor) private var successColor
    @ObservedObject var model: RemoteDashboardModel
    @ObservedObject var setup: SetupFlow

    private var siriRemote: Bool { model.remoteProfile.adapter == .siriRemote }
    private var usesSiri: Bool { model.voiceTarget == .siri }
    private func title(_ step: SetupStep) -> String {
        siriRemote && step == .voice ? tr("Siri 键用途", "Siri button") : step.title
    }
    private var readiness: SetupReadiness { model.setupReadiness }

    var body: some View {
        VStack(spacing: 0) {
            stepHeader
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: SettingsStyle.Spacing.sections) {
                    VStack(alignment: .leading, spacing: 10) {
                        Text(title(setup.step)).font(SettingsStyle.Typography.pageTitle)
                            .accessibilityAddTraits(.isHeader)
                        Text(subtitle).font(.system(size: 13)).foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    content
                }
                .frame(maxWidth: 840, alignment: .leading)
                .padding(.horizontal, 36).padding(.vertical, 28)
                .frame(maxWidth: .infinity, minHeight: 480, alignment: .center)
            }
            .id(setup.step)
            Divider()
            footer
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(SettingsStyle.pageBackground)
        .frame(minWidth: SettingsStyle.minimumWindowSize.width, minHeight: SettingsStyle.minimumWindowSize.height)
        .settingsColors(model.colorMode)
        .ignoresSafeArea(.container, edges: .top)
        .overlay(alignment: .topTrailing) {
            if let notice = model.actionNotices.first {
                ActionNoticeBanner(notice: notice, count: model.actionNotices.count,
                    onDismiss: { model.dismissNotice(notice.id) }, onNext: model.showNextNotice,
                    onRecovery: { action in setup.pause(); model.performNoticeRecovery(action) },
                    onCopy: { model.copy(notice.message) })
                    .padding(.top, 120).padding(.trailing, 24)
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            model.refreshPermissions()
        }
        .onChange(of: readiness.ready) { _, ready in if !ready { setup.resetVoiceTest() } }
    }

    private var stepHeader: some View {
        HStack(alignment: .top, spacing: 0) {
            ForEach(Array(setup.steps.enumerated()), id: \.element.id) { index, step in
                stepButton(for: step, number: index + 1)
            }
        }
        .background(alignment: .top) { stepConnections }
        .frame(maxWidth: 900)
        .padding(.horizontal, 36).padding(.top, 28).padding(.bottom, 16)
        .frame(maxWidth: .infinity)
        .background(SettingsStyle.panelBackground)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(tr("设置向导进度", "Setup progress"))
    }

    // Keep these expressions separate so Xcode 16's SwiftUI type checker can
    // compile the progress header as well as newer toolchains do.
    private func stepButton(for step: SetupStep, number: Int) -> some View {
        let current = step == setup.step
        let previous = step.index < setup.step.index
        return Button { setup.goBack(to: step) } label: {
            VStack(spacing: 10) {
                stepIndicator(number: number, current: current, previous: previous)
                Text(title(step))
                    .font(.system(size: 12, weight: current ? .semibold : .regular))
                    .foregroundStyle(current ? Color.primary : Color.secondary)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity)
            .contentShape(Rectangle())
        }
        .buttonStyle(SetupStepButtonStyle())
        .disabled(step.index > setup.step.index)
        .accessibilityLabel(tr("第 \(number) 步，\(title(step))", "Step \(number), \(title(step))"))
        .accessibilityValue(current ? tr("当前步骤", "Current step") : previous ? tr("已完成，可返回", "Completed, go back") : tr("待完成", "Pending"))
        .accessibilityAddTraits(current ? .isSelected : [])
    }

    private func stepIndicator(number: Int, current: Bool, previous: Bool) -> some View {
        let fill = current ? model.colorMode.actionTint : previous ? model.colorMode.selectionBackground : SettingsStyle.panelBackground
        let border: Color = current ? model.colorMode.actionTint : previous ? model.colorMode.tint : .primary.opacity(0.18)
        let foreground: Color = current ? .white : previous ? .accentColor : .secondary
        return ZStack {
            Circle().fill(fill)
            Circle().strokeBorder(border, lineWidth: 1)
            if previous {
                Image(systemName: "checkmark")
                    .font(.system(size: 12, weight: .semibold))
            } else {
                Text("\(number)")
                    .font(.system(size: 12, weight: .semibold)).monospacedDigit()
            }
        }
        .foregroundStyle(foreground)
        .frame(width: 28, height: 28)
        .accessibilityHidden(true)
    }

    private var stepConnections: some View {
        GeometryReader { geometry in
            let column = geometry.size.width / CGFloat(setup.steps.count)
            ForEach(0..<(setup.steps.count - 1), id: \.self) { index in
                stepConnection(at: index, columnWidth: column)
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private func stepConnection(at index: Int, columnWidth: CGFloat) -> some View {
        let startCenter: CGFloat = CGFloat(index) + 0.5
        let endCenter: CGFloat = CGFloat(index) + 1.5
        let startX: CGFloat = columnWidth * startCenter + 22
        let endX: CGFloat = columnWidth * endCenter - 22
        let color: Color = index < setup.step.index ? .accentColor : .primary.opacity(0.12)
        return Path { path in
            path.move(to: CGPoint(x: startX, y: 14))
            path.addLine(to: CGPoint(x: endX, y: 14))
        }
        .stroke(color, style: StrokeStyle(lineWidth: 2, lineCap: .round))
    }

    private var footer: some View {
        VStack(alignment: .leading, spacing: 10) {
            if !setup.canContinue(readiness), let blockingHint {
                Label(blockingHint, systemImage: "info.circle")
                    .font(SettingsStyle.Typography.body).foregroundStyle(SettingsStyle.secondaryText)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack(spacing: SettingsStyle.Spacing.controls) {
                if let previous = setup.previousStep {
                    Button(tr("上一步", "Back")) { setup.goBack(to: previous) }
                }
                // Step counter removed — the step header already shows position clearly
                Spacer(minLength: 0)
                Spacer()
                Button(setup.completed ? tr("返回设置", "Back to Settings") : tr("稍后设置", "Set up later")) { setup.pause(); model.page = .about }
                let next = setup.step == .complete ? tr("开始使用", "Get started")
                    : setup.step == .welcome ? tr("开始设置", "Start setup") : tr("继续", "Continue")
                Button(next) {
                    setup.advance(readiness)
                    if !setup.isPresented { model.page = .mapping }
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
                .disabled(!setup.canContinue(readiness) || (setup.includesVoiceSteps && model.audioBusy))
            }.controlSize(.large)
        }
        .padding(.horizontal, 36).padding(.vertical, 20)
    }

    private var subtitle: String {
        switch setup.step {
        case .welcome: setup.includesVoiceSteps
            ? tr("用几步连接遥控器，配置按键和语音输入。你可以随时暂停，之后从设置中继续。",
                "Connect your remote and set up buttons and voice input. You can pause at any time and resume from Settings.")
            : tr("连接遥控器并检查按键。你可以随时暂停，之后从设置中继续。", "Connect your remote and test its buttons. You can pause at any time and resume from Settings.")
        case .permissions: tr("逐项授权后返回「\(AppInfo.displayName)」，状态会自动刷新。权限由 macOS 管理。",
            "Grant each permission in macOS. \(AppInfo.displayName) checks permissions again when you return.")
        case .remote: tr("选择手中的型号，在 macOS 蓝牙设置中完成配对，再按一下方向键。", "Choose your model, pair it in Bluetooth settings, then press a direction button.")
        case .audio: model.useRemoteMicrophone ? tr("把遥控器音频送到接收设备，再让语音应用使用同一个麦克风。",
            "Send audio from your remote to a receiver, then select that receiver as the microphone in your voice app.") : tr("在输入法或听写工具中选择收音设备。",
            "Choose a microphone in your input method or dictation app.")
        case .voice: siriRemote ? tr("选择 Siri 键的用途。两种用途都需要按住侧键说话。",
            "Choose what the Siri button does. In either mode, hold the side button to speak.") : tr("请在「\(AppInfo.displayName)」和输入法或听写工具中设置相同的语音快捷键。",
            "Set the same voice shortcut in \(AppInfo.displayName) and your input method or dictation app.")
        case .test: usesSiri ? tr("按住 Siri 键，向遥控器说一句话，确认 Siri 能听到你。",
            "Hold the Siri button and speak into the remote. Check that Siri can hear you.") : tr("打开目标应用的文本输入框，用遥控器说一句话。结束后返回这里确认结果。",
            "Click a text field in your app and speak into the remote. Return here to confirm the result.")
        case .complete: setup.includesVoiceSteps
            ? tr("连接和语音试用已确认。接下来可以使用默认按键，或为常用应用调整方案。",
                "Your connection and voice input are working. Use the default buttons or customize profiles for your apps.")
            : tr("按键检查已通过。接下来可以使用默认按键，或为常用应用调整方案。", "Your buttons are working. Use the default buttons or customize profiles for your apps.")
        }
    }

    @ViewBuilder private var content: some View {
        switch setup.step {
        case .welcome: welcome
        case .permissions:
            if model.remoteProfile.supportsBLEVoice {
                Toggle(tr("使用遥控器麦克风", "Use remote microphone"), isOn: $model.useRemoteMicrophone)
                    .toggleStyle(.switch)
            }
            PermissionsPanel(model: model)
            Button(tr("刷新权限状态", "Check permissions")) { model.refreshPermissions() }
            note(tr("如果输入监控授权后仍收不到按键，请退出并重新打开「\(AppInfo.displayName)」，向导会保留进度。",
                "If buttons still don’t work after you allow Input Monitoring, quit and reopen \(AppInfo.displayName). Setup will remember your progress."))
        case .remote: remote
        case .audio:
            if model.useRemoteMicrophone {
                audio
            } else {
                SettingsPanel(tr("选择麦克风", "Choose a microphone"), symbol: "mic") {
                    Text(tr("请在语音工具中选择要使用的麦克风。", "Choose a microphone in your voice app."))
                    VoiceInputToolSettingsButtons()
                }
            }
        case .voice:
            if siriRemote { SiriKeyTargetPicker(target: $model.voiceTarget) }
            if usesSiri {
                SettingsPanel(tr("唤起 Siri", "Ask Siri"), symbol: "mic") {
                    Text(tr("在 Mac 上开启 Siri，再将系统声音输入设为「\(receiverName)」。",
                        "Enable Siri on your Mac and set the system audio input to “\(receiverName)”."))
                    Button(tr("打开系统声音输入设置",
                        "Open Sound Input Settings")) { openSystemSettings("x-apple.systempreferences:com.apple.Sound-Settings.extension?input") }
                    Toggle(tr("已开启 Siri 并选择接收设备", "I enabled Siri and selected the receiver"), isOn: $setup.toolConfigured).toggleStyle(.checkbox)
                }
            } else { voice }
        case .test: trial
        case .complete: completion
        }
    }

    private var welcome: some View {
        VStack(spacing: SettingsStyle.Spacing.groups) {
            SettingsPanel(tr("用遥控器操作常用应用", "Control your favorite apps"), symbol: "appletvremote.gen4") {
                Text(tr("方向键、确认键和自定义动作，让你在 ChatGPT、Claude、Cursor 等应用中切换对话、发送常用语。",
                    "Use the direction buttons, OK, and custom actions to switch chats and send phrases in ChatGPT, Claude, Cursor, and other apps."))
                    .font(.system(size: 13)).fixedSize(horizontal: false, vertical: true)
                Divider()
                Label(tr("检查系统权限与设备连接", "Check permissions and connect the remote"), systemImage: "lock.shield")
                if setup.includesVoiceSteps {
                    Label(tr("选择麦克风与语音快捷键", "Choose a microphone and voice shortcut"), systemImage: "mic")
                }
                Label(tr("实际试用，再确认完成", "Test your settings and confirm"), systemImage: "checkmark.circle")
            }
            SettingsPanel(tr("开始前准备", "Before you begin"), symbol: "checklist") {
                remotePicker
                if setup.includesVoiceSteps {
                    Text(model.remoteProfile.supportsBLEVoice ? tr("准备好支持的蓝牙遥控器和一个语音输入工具。安装或更新麦克风组件时，macOS 会请求管理员授权，并短暂重启音频服务。",
                        "Have a supported Bluetooth remote and a dictation app ready. Installing or updating the microphone requires administrator approval and briefly restarts the macOS audio service.") : VoiceSetupGuidance.siriRemote)
                        .fixedSize(horizontal: false, vertical: true)
                    Text(siriRemote ? tr("可以选择唤起 Siri 或语音输入。使用遥控器麦克风需要安装语音服务和虚拟麦克风，并启用蓝牙实时诊断。退出应用后诊断仍会保留，可在「连接与语音」中停用。",
                        "You can use Siri or dictation. The remote microphone requires the voice service, virtual microphone, and live Bluetooth diagnostics. Diagnostics stay on after you quit. Turn them off in Connection.") : tr("\(AppInfo.displayName)负责连接遥控器和输入工具，语音识别由你选择的输入法或听写工具完成。",
                        "\(AppInfo.displayName) connects your remote to the input method or dictation app you choose for speech recognition."))
                        .foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                } else {
                    Text(tr("请准备好遥控器，按提示开启输入监控和辅助功能权限。", "Have your remote ready. Allow Input Monitoring and Accessibility when prompted."))
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }.font(.system(size: 13))
    }

    private var remotePicker: some View {
        Picker(tr("选择型号", "Model"), selection: Binding(get: { model.remoteProfile.id }, set: { model.selectRemoteProfile($0) })) {
            ForEach(model.availableRemoteProfiles) { Text($0.localizedShortName).tag($0.id) }
        }
    }

    private var remote: some View {
        HStack(alignment: .top, spacing: SettingsStyle.Spacing.sections) {
            LiveRemoteArtwork(live: model.live, profile: model.remoteProfile)
                .frame(width: 90, height: 356).padding(20)
                .accessibilityLabel(model.remoteProfile.localizedShortName)
            VStack(alignment: .leading, spacing: SettingsStyle.Spacing.groups) {
                SettingsPanel(tr("遥控器型号", "Remote model"), symbol: "appletvremote.gen4") {
                    remotePicker
                    if let subtitle = model.remoteProfile.modelSubtitle {
                        Text(subtitle)
                            .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                    }
                    if !model.remoteProfile.pairingButtons.isEmpty {
                        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
                            HStack(spacing: 8) {
                                Text(tr("蓝牙配对：同时长按", "To pair, hold both buttons"))
                                ForEach(Array(model.remoteProfile.pairingButtons.enumerated()), id: \.offset) { index, input in
                                    if index > 0 { Text("+").foregroundStyle(.secondary) }
                                    Label(input.label, systemImage: input.symbol)
                                        .fontWeight(.semibold)
                                        .padding(.horizontal, 8).padding(.vertical, 5)
                                        .background(.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: 6))
                                }
                            }
                            Text(model.remoteProfile.localizedPairingHint)
                                .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                                .fixedSize(horizontal: false, vertical: true)
                        }.font(.system(size: 13))
                    }
                    HStack(spacing: SettingsStyle.Spacing.inline) {
                        Button(tr("打开蓝牙设置", "Bluetooth Settings")) { openSystemSettings("x-apple.systempreferences:com.apple.BluetoothSettings") }
                        Button(tr("重新连接", "Reconnect")) { model.rescan() }
                    }
                }
                SettingsPanel(tr("连接与按键检查", "Connection and button test"), symbol: "antenna.radiowaves.left.and.right") {
                    status(tr("按键连接", "Buttons"), ready: model.isConnected)
                    if model.requiresBluetoothPermission {
                        status(model.useRemoteMicrophone ? tr("语音连接", "Voice") : tr("语音连接（可选）", "Voice (optional)"), ready: model.voiceReady)
                        Text(model.voiceStatus).font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                            .fixedSize(horizontal: false, vertical: true)
                    } else if siriRemote {
                        SiriMicrophoneControls(model: model)
                    }
                    Divider()
                    if setup.testedInputs.isEmpty {
                        Label {
                            let button = Text(setup.includesVoiceSteps ? tr("非语音键", "a non-voice button") : tr("方向键", "a direction button"))
                                .foregroundColor(SettingsStyle.errorColor).bold()
                            if AppLanguage.isEnglish {
                                Text("Press \(button) to test the connection.")
                            } else {
                                Text("按一下\(button)，检查按键是否能被接收。")
                            }
                        } icon: {
                            Image(systemName: "hand.tap")
                                .font(.system(size: 16, weight: .medium))
                                .foregroundStyle(.primary)
                        }
                        .fixedSize(horizontal: false, vertical: true)
                    } else {
                        let inputs = setup.testedInputs.sorted { $0.rawValue < $1.rawValue }
                            .map(\.label).joined(separator: tr("、", ", "))
                        Label(tr("已收到：\(inputs)", "Detected: \(inputs)"), systemImage: "checkmark.circle.fill")
                            .foregroundStyle(successColor)
                    }
                    Text(tr("此步骤中的按键仅用于检测，不执行已配置的动作。", "During this test, pressing a button won’t run its assigned action."))
                        .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                }.font(.system(size: 13))
            }
        }
    }

    private var audio: some View {
        VStack(spacing: SettingsStyle.Spacing.groups) {
            SettingsPanel(tr("虚拟麦克风组件", "Virtual microphone"), symbol: "mic") {
                let pending = model.microphoneOperationInProgress ? tr("正在处理", "Working…")
                    : model.microphoneUpdateAvailable ? tr("需要更新", "Update required") : tr("未就绪", "Not ready")
                status(RemoteMicrophoneOutput.deviceName, ready: model.microphoneInstalled && !model.microphoneUpdateAvailable,
                       pending: pending)
                Text(tr("如果还没有可用的回环设备，请安装随应用提供的麦克风组件。", "If you don’t have a loopback device, install the included virtual microphone."))
                    .font(.system(size: 13)).foregroundStyle(.secondary)
                Button(model.microphoneInstallTitle) {
                    model.installMicrophone()
                }.disabled(model.microphoneOperationInProgress)
                if model.microphoneOperationInProgress { ProgressView().controlSize(.small) }
            }
            SettingsPanel(tr("选择接收设备", "Choose a receiver"), symbol: "waveform") {
                Picker(tr("接收设备", "Receiver"), selection: $model.outputUID) {
                    if !model.outputDevices.contains(where: { $0.id == model.outputUID }) {
                        Text(tr("所选设备不可用", "Selected device unavailable")).tag(model.outputUID)
                    }
                    ForEach(model.outputDevices) { Text($0.name).tag($0.id) }
                }
                Text(siriRemote ? tr("请让 Siri 或听写工具使用上方接收设备。",
                    "Choose this receiver for Siri or your dictation app.") : VoiceSetupGuidance.selectReceiver).fixedSize(horizontal: false, vertical: true)
                Text(VoiceSetupGuidance.systemDefault).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                HStack {
                    Button(tr("刷新设备", "Refresh devices")) { model.refreshDevices(forceReload: true) }
                    Button(tr("系统声音设置",
                        "Sound Settings")) { openSystemSettings("x-apple.systempreferences:com.apple.Sound-Settings.extension?input") }
                }
            }.font(.system(size: 13))
        }
    }

    private var voice: some View {
        VStack(spacing: SettingsStyle.Spacing.groups) {
            SettingsPanel(tr("语音触发方式", "Voice activation"), symbol: "keyboard") {
                if model.remoteProfile.supportsBLEVoice {
                    Toggle(tr("使用遥控器麦克风", "Use remote microphone"), isOn: $model.useRemoteMicrophone)
                    Text(model.useRemoteMicrophone
                         ? tr("在语音工具中选择「\(receiverName)」作为麦克风。", "Select “\(receiverName)” as the microphone in your voice app.")
                         : tr("关闭后使用其他麦克风，需在语音工具内做调整。", "When this is off, choose another microphone in your voice app."))
                        .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                }
                if model.voiceTapAvailable && model.remoteProfile.supportsVoiceHold {
                    Picker(tr("触发方式", "Trigger"), selection: Binding(get: { model.voiceMode }, set: { model.voiceMode = $0 })) {
                        Text(tr("按住说话", "Hold to talk")).tag(VoiceTriggerMode.hold)
                        Text(tr("点按开始 / 结束", "Tap to start or stop")).tag(VoiceTriggerMode.tap)
                    }.pickerStyle(.segmented)
                }
                VoiceShortcutPicker(mode: model.voiceMode, shortcut: Binding(
                    get: { model.voiceMode == .hold ? model.voiceHoldShortcut : model.voiceTapShortcut },
                    set: { if model.voiceMode == .hold { model.voiceHoldShortcut = $0 } else { model.voiceTapShortcut = $0 } }
                ))
                Text(model.voiceMode == .hold ? tr("在语音工具中，把“按住说话”快捷键设为上方按键。",
                    "Set the hold-to-talk shortcut in your voice app to the key above.") : tr("在语音工具中，把“点按开始 / 结束”快捷键设为上方按键。",
                    "Set the tap-to-toggle shortcut in your voice app to match the shortcut above."))
                    .font(.system(size: 13)).fixedSize(horizontal: false, vertical: true)
                Text(voiceTriggerHint)
                    .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText).fixedSize(horizontal: false, vertical: true)
            }
            SettingsPanel(tr("在输入工具中检查", "Check your voice app"), symbol: "checklist") {
                let tool = Text(tr("输入法", "input method")).foregroundColor(SettingsStyle.errorColor).bold()
                if AppLanguage.isEnglish {
                    Text("1. Open voice settings in your \(tool) or dictation app.")
                } else {
                    Text("1. 打开\(tool)或听写工具的语音设置。")
                }
                Text(model.useRemoteMicrophone ? tr("2. 麦克风选择“\(receiverName)”。",
                    "2. Select “\(receiverName)” as the microphone.") : tr("2. 在语音工具内选择要使用的麦克风。",
                    "2. Select a microphone in your voice app."))
                Text(tr("3. 设置相同的快捷键和触发方式。", "3. Match the shortcut and trigger mode."))
                Text(tr("使用 Fn / 地球键时，检查系统键盘设置中该按键的用途，避免同时触发系统动作。",
                    "If you use Fn / Globe, check Keyboard settings to avoid triggering another system action."))
                    .foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                VoiceInputToolSettingsButtons()
                Divider()
                Toggle(tr("我已在目标工具中设置相同的麦克风和快捷键", "I set the same microphone and shortcut in my voice app"), isOn: $setup.toolConfigured)
                    .toggleStyle(.checkbox)
            }.font(.system(size: 13))
        }
    }

    private var voiceTriggerHint: String {
        if siriRemote { return VoiceSetupGuidance.siriHold }
        return model.voiceMode == .tap
            ? tr("点按语音键开始说话，再按一次结束。", "Tap the voice button to speak. Tap again to stop.")
            : tr("按住语音键说话，松开结束。", "Hold the voice button to speak. Release to stop.")
    }

    private var trial: some View {
        VStack(spacing: SettingsStyle.Spacing.groups) {
            SettingsPanel(tr("说一句话，检查整条链路", "Test voice input"), symbol: "waveform") {
                let key = model.remoteProfile.label(for: .options)
                Text(usesSiri ? tr("按住 Siri 键，对着遥控器问“现在几点了”，松开后确认 Siri 的回应。",
                    "Hold the Siri button and ask “What time is it?” Release the button and check Siri’s response.")
                     : model.voiceMode == .tap
                     ? tr("在目标应用中点击文本输入框，点按\(key)说“用遥控器开始工作”，再按一次结束。确认文字出现后，返回这里。",
                         "Click a text field in your app. Tap \(key), say “Start working with the remote”, then tap again. Check that the text appears and return here.")
                     : tr("在目标应用中点击文本输入框，按住\(key)说“用遥控器开始工作”，松开结束。确认文字出现后，返回这里。",
                         "Click a text field in your app. Hold \(key), say “Start working with the remote”, then release. Check that the text appears and return here."))
                    .font(.system(size: 13)).fixedSize(horizontal: false, vertical: true)
                Divider()
                status(tr("语音会话已开始", "Voice session started"), ready: setup.voiceStarted, pending: tr("等待按下语音键", "Press the voice button"))
                if model.useRemoteMicrophone {
                    status(tr("收到遥控器音频", "Audio received"), ready: setup.voiceSamplesReceived, pending: tr("等待遥控器音频", "Waiting for audio"))
                    status(tr("音频输出", "Audio output"), ready: readiness.audio && readiness.outputHealthy, pending: model.audioOutputDescription)
                }
                let pending = !usesSiri && model.voiceMode == .tap
                    ? tr("等待再次按键", "Press again") : tr("等待松开语音键", "Release the voice button")
                status(tr("语音会话已结束", "Voice session ended"), ready: setup.voiceEnded, pending: pending)
                Toggle(usesSiri ? tr("已确认 Siri 正确回应", "Siri responded correctly") : tr("已在目标应用中确认语音输入正常",
                    "Dictation worked in my app"), isOn: $setup.transcriptConfirmed)
                    .toggleStyle(.checkbox).disabled(!setup.voiceTestSucceeded)
            }
            let helpTitle = usesSiri ? tr("如果 Siri 没有回应", "If Siri doesn’t respond") : tr("如果没有出现文字", "If no text appears")
            SettingsPanel(helpTitle, symbol: "questionmark.circle") {
                if usesSiri {
                    Text(tr("检查 Mac 上的 Siri 是否已开启，系统声音输入是否为「\(receiverName)」。",
                        "Make sure Siri is on and the system audio input is set to “\(receiverName)”."))
                } else if model.useRemoteMicrophone {
                    Text(tr("返回上一步核对快捷键。也可以发送测试音，在目标语音应用中观察麦克风输入电平。",
                        "Go back a step to check the shortcut. You can also send a test tone and watch the microphone level in your voice app."))
                        .font(.system(size: 13)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    Button(tr("发送 1 秒测试音", "Play 1s test tone")) { model.playTestTone() }
                        .disabled(model.audioBusy || !model.outputDevices.contains { $0.id == model.outputUID })
                    Text(VoiceSetupGuidance.checkInputLevel).font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                        .fixedSize(horizontal: false, vertical: true)
                } else {
                    Text(tr("返回上一步核对快捷键，并检查听写工具的麦克风权限和输入设备。",
                        "Go back a step to check the shortcut. Check your dictation app’s microphone access and input device."))
                }
            }
        }
    }

    private var completion: some View {
        VStack(spacing: SettingsStyle.Spacing.groups) {
            SettingsPanel(tr("准备就绪", "Ready to use"), symbol: "checkmark.circle") {
                status(tr("系统权限", "Permissions"), ready: readiness.permissions)
                status(model.remoteProfile.localizedShortName, ready: readiness.remote)
                if setup.includesVoiceSteps {
                    if model.useRemoteMicrophone { status(receiverName, ready: readiness.audio) }
                    status(tr("语音试用已确认", "Voice input tested"), ready: setup.voiceTestSucceeded && setup.transcriptConfirmed)
                } else {
                    status(tr("按键检查", "Button test"), ready: !setup.testedInputs.isEmpty)
                }
            }
            SettingsPanel(tr("接下来可以做什么", "Next steps"), symbol: "keyboard") {
                Text(tr("在“按键”中查看默认映射，在“\(SettingsPage.harness.title)”中为各个应用选择按键方案。长按确认键可以唤出常用语。",
                    "Check your mappings in Buttons and select profiles for your apps in \(SettingsPage.harness.title). Hold OK to open Phrases."))
                    .font(.system(size: 13)).fixedSize(horizontal: false, vertical: true)
                Text(tr("关闭窗口后，\(AppInfo.displayName)仍在菜单栏运行。需要再次检查时，可从“设置”重新运行向导。",
                    "\(AppInfo.displayName) stays in the menu bar when you close the window. You can run setup again from Settings."))
                    .font(.system(size: 13)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var receiverName: String { model.outputDevices.first { $0.id == model.outputUID }?.name ?? tr("所选接收设备", "selected receiver") }

    private var blockingHint: String? {
        if !readiness.permissions { return tr("请完成系统权限授权；如已授权，可返回权限步骤刷新状态。",
            "Grant the required permissions. If you already did, return to Permissions and check again.") }
        if setup.step.index >= SetupStep.remote.index, !readiness.remote {
            return setup.includesVoiceSteps && model.useRemoteMicrophone ? tr("等待当前遥控器的按键和语音连接，可返回连接步骤重新检查。",
                "Waiting for the remote’s buttons and voice input. Return to Pair remote to check the connection.") : tr("等待当前遥控器的按键连接。",
                "Waiting for the remote’s buttons to connect.")
        }
        if setup.step == .remote { return nil }
        if !setup.includesVoiceSteps { return tr("请返回连接步骤，重新检查遥控器按键。", "Return to Pair remote to test the buttons again.") }
        if !readiness.audio { return tr("请检查麦克风组件和接收设备；如有错误，可刷新设备或重新安装组件。",
            "Check the virtual microphone and receiver. Try refreshing the device list or reinstalling the microphone.") }
        if setup.step == .voice { return nil }
        if !readiness.outputHealthy { return tr("音频输出失败，请检查接收设备后发送测试音重试。", "Audio output failed. Check the receiver and send another test tone.") }
        return usesSiri
            ? tr("请按住 Siri 键完成试用并确认回应。", "Hold the Siri button to test it and confirm the response.")
            : tr("请完成一次语音试用，并确认目标应用已正确收到文字。", "Test voice input and confirm the text appeared in your app.")
    }

    private func status(_ title: String, ready: Bool, pending: String = tr("待完成", "Pending")) -> some View {
        HStack(spacing: SettingsStyle.Spacing.controls) {
            Text(title).font(.system(size: 13))
            Spacer(minLength: 12)
            SettingsStatus(title: ready ? tr("已就绪", "Ready") : pending, color: ready ? successColor : SettingsStyle.warningColor)
        }
    }

    private func note(_ text: String) -> some View {
        Label(text, systemImage: "info.circle").font(.system(size: 13)).foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }

}

/// Future steps remain disabled without dimming their numbers and captions a
/// second time; their neutral colors already distinguish them from progress.
private struct SetupStepButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.opacity(configuration.isPressed ? 0.72 : 1)
    }
}
