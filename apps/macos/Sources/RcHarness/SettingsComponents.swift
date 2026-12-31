import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// Keeps an enabled switch visibly on even when its window is inactive.
struct SettingsSwitchStyle: ToggleStyle {
    let tint: Color
    var showsFocusRing = true

    func makeBody(configuration: Configuration) -> some View {
        SettingsSwitchBody(configuration: configuration, tint: tint, showsFocusRing: showsFocusRing)
    }
}

private struct SettingsSwitchBody: View {
    let configuration: ToggleStyleConfiguration
    let tint: Color
    let showsFocusRing: Bool
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.controlSize) private var controlSize
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @FocusState private var focused: Bool

    var body: some View {
        Button {
            configuration.isOn.toggle()
        } label: {
            LabeledContent {
                // Let the native switch supply metrics for the current control size.
                // Opacity keeps it laid out; hidden() would use fallback metrics.
                Toggle("", isOn: .constant(configuration.isOn))
                    .labelsHidden()
                    .toggleStyle(.switch)
                    .controlSize(controlSize)
                    .disabled(true)
                    .opacity(0)
                    .accessibilityHidden(true)
                    .overlay {
                        Capsule()
                            .fill(configuration.isOn ? tint : SettingsStyle.switchOff)
                            .overlay(alignment: configuration.isOn ? .trailing : .leading) {
                                Circle()
                                    .fill(.white)
                                    .shadow(color: .black.opacity(0.15), radius: 1, y: 1)
                                    .padding(2)
                            }
                            .opacity(isEnabled ? 1 : 0.5)
                            .animation(reduceMotion ? nil : .easeInOut(duration: 0.15), value: configuration.isOn)
                    }
            } label: {
                configuration.label
            }
            .fixedSize()
        }
        .buttonStyle(SettingsSwitchButtonStyle())
        .focusable(isEnabled)
        .focused($focused)
        .focusEffectDisabled()
        .overlay {
            if showsFocusRing && focused {
                RoundedRectangle(cornerRadius: SettingsStyle.controlRadius)
                    .strokeBorder(Color.accentColor, lineWidth: 2)
                    .padding(-3)
                    .allowsHitTesting(false)
            }
        }
        .onKeyPress(.space) {
            guard isEnabled else { return .ignored }
            configuration.isOn.toggle()
            return .handled
        }
        .accessibilityRepresentation {
            Toggle(configuration).toggleStyle(.switch)
        }
    }
}

/// The switch supplies its own state feedback; pressing must not dim its label.
private struct SettingsSwitchButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .contentShape(Rectangle())
    }
}

struct SettingsActionButtonStyle: ButtonStyle {
    let tint: Color
    var prominent = true
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        Action(configuration: configuration, tint: tint, prominent: prominent, enabled: enabled)
    }

    private struct Action: View {
        let configuration: ButtonStyle.Configuration
        let tint: Color
        let prominent: Bool
        let enabled: Bool
        @State private var hovered = false

        var body: some View {
            let shape = RoundedRectangle(cornerRadius: SettingsStyle.controlRadius)
            let foreground: Color = prominent ? .white : configuration.role == .destructive ? SettingsStyle.errorColor : .primary
            let feedback: Color = prominent ? .black : .primary
            configuration.label
                .font(SettingsStyle.Typography.body.weight(.medium))
                .foregroundStyle(foreground)
                .padding(.horizontal, SettingsStyle.Spacing.inline + 2)
                .frame(minWidth: 28, minHeight: 28)
                .background {
                    shape.fill(prominent ? tint : SettingsStyle.buttonBackground)
                        .overlay { shape.fill(feedback.opacity(configuration.isPressed ? 0.14 : hovered ? 0.06 : 0)) }
                }
                .contentShape(shape)
                .opacity(enabled ? 1 : 0.42)
                .onHover { hovered = $0 && enabled }
        }
    }
}

struct SettingsSidebarRowStyle: ButtonStyle {
    let selected: Bool
    let colorMode: AppColorMode

    func makeBody(configuration: ButtonStyleConfiguration) -> some View {
        Row(colorMode: colorMode, configuration: configuration, selected: selected)
    }

    private struct Row: View {
        let colorMode: AppColorMode
        let configuration: ButtonStyleConfiguration
        let selected: Bool
        @State private var hovered = false

        var body: some View {
            configuration.label
                .foregroundStyle(selected ? colorMode.tint : .primary)
                .background(selected ? colorMode.selectionBackground : .clear,
                            in: RoundedRectangle(cornerRadius: SettingsStyle.controlRadius))
                .overlay {
                    RoundedRectangle(cornerRadius: SettingsStyle.controlRadius)
                        .fill(Color.primary.opacity(configuration.isPressed ? 0.10 : hovered ? 0.055 : 0))
                        .allowsHitTesting(false)
                }
                .onHover { hovered = $0 }
        }
    }
}

struct SettingsWorkspace<Library: View, Detail: View>: View {
    @ViewBuilder let library: () -> Library
    @ViewBuilder let detail: () -> Detail

    var body: some View {
        HStack(spacing: 0) {
            library()
                .frame(width: SettingsStyle.libraryWidth)
                .frame(maxHeight: .infinity, alignment: .top)
                .background(SettingsStyle.libraryBackground)
            SettingsStyle.workspaceDivider.frame(width: 1)
            detail()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

struct SettingsLibraryHeader<Actions: View>: View {
    let title: String
    @ViewBuilder let actions: () -> Actions

    var body: some View {
        HStack(spacing: SettingsStyle.Spacing.inline) {
            Text(title).font(SettingsStyle.Typography.panelTitle)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            actions()
        }
        .padding(.horizontal, SettingsStyle.Spacing.groups)
        .frame(height: 48)
    }
}

struct SettingsSearchField: View {
    let colorMode: AppColorMode
    let prompt: String
    @Binding var query: String
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: SettingsStyle.Spacing.inline) {
            Image(systemName: "magnifyingglass")
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            TextField(prompt, text: $query)
                .textFieldStyle(.plain)
                .focused($focused)
            if !query.isEmpty {
                Button {
                    query = ""
                    focused = true
                } label: {
                    Image(systemName: "xmark.circle.fill")
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .accessibilityLabel(tr("清除搜索", "Clear search"))
                .help(tr("清除搜索", "Clear search"))
            }
        }
        .font(SettingsStyle.Typography.body)
        .padding(.horizontal, SettingsStyle.Spacing.inline)
        .frame(height: 30)
        .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: SettingsStyle.controlRadius))
        .overlay {
            RoundedRectangle(cornerRadius: SettingsStyle.controlRadius)
                .strokeBorder(focused ? colorMode.tint : SettingsStyle.workspaceDivider)
                .allowsHitTesting(false)
        }
    }
}

struct SettingsPanel<Content: View>: View {
    let title: String
    let symbol: String?
    let contentPadding: EdgeInsets
    let spacing: CGFloat
    @ViewBuilder var content: Content
    init(_ title: String = "", symbol: String? = nil,
         contentPadding: EdgeInsets = SettingsStyle.panelInsets,
         spacing: CGFloat = SettingsStyle.Spacing.groups,
         @ViewBuilder content: () -> Content) {
        self.title = title; self.symbol = symbol; self.contentPadding = contentPadding; self.content = content()
        self.spacing = spacing
    }
    var body: some View {
        VStack(alignment: .leading, spacing: spacing) {
            if !title.isEmpty {
                HStack(spacing: SettingsStyle.Spacing.inline) {
                    if let symbol { Image(systemName: symbol).foregroundStyle(.secondary).accessibilityHidden(true) }
                    Text(title).font(SettingsStyle.Typography.panelTitle)
                        .accessibilityAddTraits(.isHeader)
                }
            }
            content
        }
        .padding(contentPadding)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(SettingsStyle.panelBackground, in: RoundedRectangle(cornerRadius: SettingsStyle.panelRadius))
        .overlay {
            RoundedRectangle(cornerRadius: SettingsStyle.panelRadius)
                .strokeBorder(SettingsStyle.workspaceDivider)
                .allowsHitTesting(false)
        }
    }
}

struct SettingsStatus: View {
    @Environment(\.settingsSuccessColor) private var successColor
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var contrast
    let title: String
    var color: Color = .secondary
    var fixedWidth: CGFloat?

    init(title: String, color: Color = .secondary, fixedWidth: CGFloat? = nil) {
        self.title = title
        self.color = color
        self.fixedWidth = fixedWidth
    }

    var body: some View {
        let colors = badgeColors
        label
            .foregroundStyle(colors.text)
            .background(colors.fill, in: Capsule())
    }

    private var badgeColors: (text: Color, fill: Color) {
        if color == successColor, colorScheme == .light, contrast == .standard {
            return (color, SettingsStyle.lightSuccessBadgeFill)
        }
        if color == .secondary { return (SettingsStyle.secondaryText, color.opacity(0.07)) }
        return (color, color.opacity(0.10))
    }

    @ViewBuilder
    private var label: some View {
        if let fixedWidth {
            Text(title).font(SettingsStyle.Typography.caption.weight(.medium)).lineLimit(1)
                .padding(.horizontal, 9).padding(.vertical, 5)
                .frame(width: fixedWidth)
        } else {
            Text(title).font(SettingsStyle.Typography.caption.weight(.medium))
                .padding(.horizontal, 9).padding(.vertical, 5)
                .fixedSize()
        }
    }
}

struct SettingsEmpty: View {
    let symbol: String
    let title: String
    let detail: String
    var body: some View {
        VStack(spacing: SettingsStyle.Spacing.inline) {
            Image(systemName: symbol).font(.system(size: 32)).foregroundStyle(.tertiary).padding(.bottom, 5)
            Text(title).font(.headline)
            Text(detail).font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.center).frame(maxWidth: 360)
        }
        .frame(maxWidth: .infinity).padding(.vertical, 35)
    }
}

struct SettingsPreference<Control: View>: View {
    let symbol: String
    let title: String
    var detail = ""
    @ViewBuilder var control: Control
    var body: some View {
        HStack(spacing: SettingsStyle.Spacing.controls) {
            Image(systemName: symbol).font(.title3).foregroundStyle(.secondary).frame(width: 28)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                Text(title).font(SettingsStyle.Typography.listTitle)
                if !detail.isEmpty { Text(detail).font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText).fixedSize(horizontal: false, vertical: true).lineSpacing(1) }
            }
            .accessibilityElement(children: .combine)
            Spacer(minLength: 18)
            control
        }.padding(.vertical, 6)
    }
}

func openSystemSettings(_ url: String) {
    if let url = URL(string: url) { NSWorkspace.shared.open(url) }
}

func batteryPercentageText(for level: Float) -> String {
    "\(Int((level * 100).rounded()))%"
}

func batterySymbol(for level: Float) -> String {
    switch level {
    case 0.875...: return "battery.100percent"
    case 0.625...: return "battery.75percent"
    case 0.375...: return "battery.50percent"
    case 0.125...: return "battery.25percent"
    default: return "battery.0percent"
    }
}

enum AppInfo {
    static let chineseName = "逍遥控"
    static var displayName: String { tr(chineseName, "RcHarness") }
    static var fullName: String { tr("\(chineseName) · RcHarness", "RcHarness · \(chineseName)") }
    static var slogan: String { tr("小小遥控器，大大生产力", "A small remote for everyday tasks") }

    /// Single source of truth: the bundle's Info.plist (set by build_app.sh).
    static var version: String { displayVersion(Bundle.main.infoDictionary ?? [:]) }
    static func displayVersion(_ info: [String: Any]) -> String {
        guard let version = info["CFBundleShortVersionString"] as? String else { return tr("开发版本", "Development build") }
        guard let suffix = info["RcHarnessPrerelease"] as? String, !suffix.isEmpty else { return version }
        return "\(version)-\(suffix)"
    }
    static var build: String { Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "dev" }
    static let repository = URL(string: "https://github.com/tokenzz-vip/RcHarness")!
    static let website = URL(string: "https://rcharness.tokenzz.vip")!
    static let history = URL(string: "https://github.com/tokenzz-vip/RcHarness/releases")!
}

/// File and application pickers. Kept in the view layer so the model only
/// receives the chosen URL.
enum FilePanels {
    static func chooseApplication() -> URL? {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.application]
        panel.directoryURL = URL(fileURLWithPath: "/Applications")
        panel.canChooseDirectories = false
        return panel.runModal() == .OK ? panel.url : nil
    }

    static func chooseConfigurationDestination() -> URL? {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "RcHarness-settings.json"
        panel.allowedContentTypes = [.json]
        return panel.runModal() == .OK ? panel.url : nil
    }

    static func chooseConfigurationSource() -> URL? {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        return panel.runModal() == .OK ? panel.url : nil
    }
}

@MainActor
enum SettingsDialogs {
    static func presentCentered(_ alert: NSAlert, relativeTo parent: NSWindow? = nil) -> NSApplication.ModalResponse {
        let parent = parent ?? NSApp.windows.first {
            $0.isVisible && !$0.isMiniaturized && $0.windowController is DashboardWindowController
        }
        NSApp.activate(ignoringOtherApps: true)
        if let parent {
            alert.layout()
            let size = alert.window.frame.size
            alert.window.setFrameOrigin(NSPoint(x: parent.frame.midX - size.width / 2,
                                               y: parent.frame.midY - size.height / 2))
            // runModal repositions alerts that are not yet visible to the screen center.
            alert.window.orderFront(nil)
        }
        return alert.runModal()
    }

    /// Both the menu bar and mapping page use the same confirmation. Capture
    /// the target before the modal run loop, which can deliver profile changes.
    static func resetMapping(_ model: RemoteDashboardModel,
                             present: @MainActor (NSAlert) -> NSApplication.ModalResponse = {
                                 presentCentered($0)
                             }) {
        let remoteID = model.remoteProfile.id
        guard let profileID = model.selectedProfileID else { return }
        let harnesses = model.boundHarnesses(for: profileID)
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = tr("恢复「\(model.editingMappingName)」的默认映射？", "Reset “\(model.editingMappingName)” to its default mappings?")
        let preserved = model.remoteProfile.supportsVoiceInput ? tr("全局按键和语音快捷键", "Global buttons and voice shortcuts") : tr("全局按键", "Global buttons")
        alert.informativeText = tr("将覆盖此方案的自定义按键映射，且无法撤销。\(preserved)保持不变。", "This permanently replaces the custom mappings in this profile. \(preserved) will stay the same.")
        if !harnesses.isEmpty {
            alert.informativeText += tr("\n此方案已绑定：\(harnesses.map(\.name).joined(separator: "、"))。恢复后对这些应用同时生效。", "\nThis also affects the following apps using this profile: \(harnesses.map(\.name).joined(separator: ", ")).")
        }
        alert.addButton(withTitle: tr("取消", "Cancel"))
        let resetButton = alert.addButton(withTitle: tr("恢复所选方案", "Reset selected profile"))
        resetButton.hasDestructiveAction = true
        guard present(alert) == .alertSecondButtonReturn else { return }
        guard model.remoteProfile.id == remoteID, model.selectedProfileID == profileID else {
            model.postNotice(tr("当前遥控器或按键方案已切换，未恢复默认映射", "The remote or profile changed. No mappings were reset."), level: .warning)
            return
        }
        model.resetMapping()
    }
}

/// Remote artwork that follows pressed keys. Observes only the live status so
/// presses do not re-render the surrounding page.
struct LiveRemoteArtwork: View {
    @ObservedObject var live: RemoteLiveStatus
    var highlightedInput: ControllerInput? = nil
    var onHoverInput: ((ControllerInput?) -> Void)? = nil
    var onSelectInput: ((ControllerInput) -> Void)? = nil
    var focusedInput: FocusState<ControllerInput?>.Binding? = nil
    var profile: RemoteProfile = RemoteProfiles.xiaomiRC003
    var body: some View {
        RemoteArtworkView(
            pressedInputs: live.pressedInputs, connected: true, highlightedInput: highlightedInput,
            onHoverInput: onHoverInput, onSelectInput: onSelectInput, focusedInput: focusedInput, profile: profile
        )
    }
}

struct LivePressIndicator: View {
    @Environment(\.settingsSuccessColor) private var successColor
    @ObservedObject var live: RemoteLiveStatus
    let input: ControllerInput
    var body: some View {
        if live.pressedInputs.contains(input) { Circle().fill(successColor).frame(width: 6, height: 6) }
    }
}

struct ShortcutBindingEditor: View {
    @Binding var shortcut: RecordedShortcut?
    let onChooseKeyboard: (Binding<RecordedShortcut?>) -> Void
    @State private var capturing = false
    @State private var recordingAttempt = 0
    @State private var progress: ShortcutRecordingSession.Progress = .waiting

    init(shortcut: Binding<RecordedShortcut?>, onChooseKeyboard: @escaping (Binding<RecordedShortcut?>) -> Void) {
        _shortcut = shortcut
        self.onChooseKeyboard = onChooseKeyboard
    }

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
            HStack {
                Text(shortcut?.localizedLabel ?? tr("尚未设置快捷键", "No shortcut set")).font(.system(size: 13, design: .monospaced))
                Spacer()
                Button(tr("键盘选键", "On-screen keyboard")) {
                    capturing = false
                    onChooseKeyboard($shortcut)
                }
                Button(capturing ? tr("取消录制", "Cancel") : tr("录制快捷键", "Record shortcut")) {
                    progress = .waiting
                    if !capturing { recordingAttempt += 1 }
                    capturing.toggle()
                }
            }
            if capturing {
                HStack {
                    Text(recordingHint)
                        .font(.caption).foregroundStyle(Color.accentColor).fixedSize(horizontal: false, vertical: true)
                    Spacer()
                    if progress != .waiting {
                        Button(tr("重新录制", "Record again")) {
                            progress = .waiting
                            recordingAttempt += 1
                        }
                        .font(.caption)
                    }
                }
                let attempt = recordingAttempt
                ShortcutCapture(onCapture: {
                    guard capturing, recordingAttempt == attempt else { return }
                    shortcut = $0
                    capturing = false
                }, onCancel: {
                    if recordingAttempt == attempt { capturing = false }
                }, onProgress: {
                    if capturing, recordingAttempt == attempt { progress = $0 }
                })
                .id(attempt)
                .frame(height: 1)
            }
        }
    }

    private var recordingHint: String {
        switch progress {
        case .waiting: tr("请按下并松开快捷键；离开窗口将取消录制。", "Press and release the shortcut. Leaving this window cancels recording.")
        case let .waitingForRelease(label): tr("已识别 \(label)，请松开按键。", "Detected \(RecordedShortcut.localizedLabel(label)). Release the keys.")
        case .tooManyKeys: tr("一次只能录制一个主键，请松开后重试。", "Use one main key at a time. Release the keys and try again.")
        }
    }
}

@MainActor
struct ShortcutCapture: NSViewRepresentable {
    var onCapture: (RecordedShortcut) -> Void
    var onCancel: () -> Void
    var onProgress: (ShortcutRecordingSession.Progress) -> Void = { _ in }

    func makeNSView(context: Context) -> CaptureField {
        let view = CaptureField()
        updateCallbacks(view)
        return view
    }

    func updateNSView(_ view: CaptureField, context: Context) { updateCallbacks(view) }

    private func updateCallbacks(_ view: CaptureField) {
        // Deliver outside the AppKit event / view update stack. A removed recording
        // field must not overwrite a newer recording's state with a late result.
        view.session.onCapture = { [weak view] shortcut in
            view?.completeRecording { onCapture(shortcut) }
        }
        view.onCancel = { [weak view] in
            view?.deliverIfAttached { onCancel() }
        }
        view.session.onProgress = { [weak view] progress in
            view?.deliverIfAttached { onProgress(progress) }
        }
    }

    static func dismantleNSView(_ view: CaptureField, coordinator: ()) { view.stopRecording() }

    @MainActor
    final class CaptureField: NSView {
        let session: ShortcutRecordingSession
        var onCancel: (() -> Void)?
        private var observers: [NSObjectProtocol] = []
        private var keyMonitor: Any?
        private var completed = false
        private var generation = 0
        override var acceptsFirstResponder: Bool { true }

        init(session: ShortcutRecordingSession) {
            self.session = session
            super.init(frame: .zero)
        }

        override init(frame: NSRect) {
            session = ShortcutRecordingSession()
            super.init(frame: frame)
        }

        required init?(coder: NSCoder) { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            stopRecording()
            guard let window else { return }
            for (name, object) in [(NSWindow.didResignKeyNotification, window as AnyObject),
                                   (NSApplication.didResignActiveNotification, NSApp as AnyObject)] {
                observers.append(NotificationCenter.default.addObserver(forName: name, object: object, queue: .main) { [weak self] _ in
                    MainActor.assumeIsolated { self?.cancelRecording() }
                })
            }
            let generation = generation
            DispatchQueue.main.async { [weak self, weak window] in
                guard let self, let window, self.window === window, self.generation == generation else { return }
                guard window.isKeyWindow, NSApp.isActive, window.makeFirstResponder(self) else {
                    self.cancelRecording()
                    return
                }
                self.session.start()
                self.keyMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp, .flagsChanged]) { [weak self] event in
                    let consumed = MainActor.assumeIsolated {
                        guard let self, let window = self.window, window.isKeyWindow,
                              event.window == nil || event.window === window else { return false }
                        return self.receive(event)
                    }
                    return consumed ? nil : event
                }
            }
        }

        override func keyDown(with event: NSEvent) { receive(event) }
        override func keyUp(with event: NSEvent) { receive(event) }
        override func flagsChanged(with event: NSEvent) { receive(event) }

        override func performKeyEquivalent(with event: NSEvent) -> Bool {
            guard window?.firstResponder === self, session.isRecording, event.type == .keyDown else { return false }
            return receive(event)
        }

        @discardableResult
        private func receive(_ event: NSEvent) -> Bool {
            guard window?.firstResponder === self, let cgEvent = event.cgEvent else { return false }
            return session.handle(cgEvent.type, event: cgEvent)
        }

        override func resignFirstResponder() -> Bool {
            cancelRecording()
            return super.resignFirstResponder()
        }

        func stopRecording() {
            generation += 1
            session.stop()
            completed = false
            removeKeyMonitor()
            for observer in observers { NotificationCenter.default.removeObserver(observer) }
            observers.removeAll()
        }

        private func removeKeyMonitor() {
            if let keyMonitor {
                NSEvent.removeMonitor(keyMonitor)
                self.keyMonitor = nil
            }
        }

        func deliverIfAttached(_ action: @escaping () -> Void) {
            let generation = generation
            DispatchQueue.main.async { [weak self] in
                guard let self, self.window != nil, self.generation == generation else { return }
                action()
            }
        }

        func completeRecording(_ action: @escaping () -> Void) {
            completed = true
            removeKeyMonitor()
            deliverIfAttached(action)
        }

        private func cancelRecording() {
            guard !completed else { return }
            stopRecording()
            onCancel?()
        }

        deinit {
            if let keyMonitor { NSEvent.removeMonitor(keyMonitor) }
            for observer in observers { NotificationCenter.default.removeObserver(observer) }
        }
    }
}
