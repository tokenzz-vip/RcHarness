import AppKit
import SwiftUI

enum ActionFilter: String, CaseIterable, Identifiable {
    case all, basic, system, custom
    var id: String { rawValue }
    var title: String {
        switch self {
        case .all: tr("全部", "All")
        case .basic: tr("基本按键", "Basic")
        case .system: tr("系统与媒体", "System & media")
        case .custom: tr("自定义", "Custom")
        }
    }
}

struct MappingLayout {
    static let directionInputs: [ControllerInput] = [.dpadUp, .dpadDown, .dpadLeft, .dpadRight]
    static let directionCardHeight: CGFloat = 72
    static let directionSectionHeight: CGFloat = 144
    let size: CGSize
    let profile: RemoteProfile
    static let maximumWidth: CGFloat = 1120

    // Chromecast and G10S PRO BT have at most six cards per column.
    private static let maximumRows: CGFloat = 6
    private static let maximumCardHeight: CGFloat = 68
    private static let widestArtworkAspectRatio = RemoteProfiles.all
        .map { RemoteArtworkView.artworkAspectRatio(for: $0.artwork) }.max()!
    private static let artworkLabelSpace: CGFloat = 24

    var leftInputs: [ControllerInput] {
        if profile.adapter == .g10sProBT { return [.power, .playPause, .buttonB, .pageUp, .pageDown, .delete] }
        if profile.adapter == .siriRemote { return [.buttonA, .buttonB, .playPause, .mute] }
        if profile.adapter == .chromecast {
            return [.buttonA, .buttonB, .home, .youtube, .power]
        }
        return [.power, .buttonB, .home, .menu]
    }
    var rightInputs: [ControllerInput] {
        if profile.adapter == .g10sProBT { return [.buttonA, .menu, .rightShoulder, .options, .leftShoulder, .mute] }
        if profile.adapter == .siriRemote { return [.power, .options, .home, .rightShoulder, .leftShoulder] }
        if profile.adapter == .chromecast {
            return [.rightShoulder, .leftShoulder, .options, .mute, .netflix, .inputSource]
        }
        return [.options, .buttonA, .rightShoulder, .leftShoulder, .buttonY]
    }
    private var rows: CGFloat { CGFloat(max(leftInputs.count, rightInputs.count)) }

    private var gaps: CGFloat { rows - 1 }
    var diagramHeight: CGFloat {
        min(max(0, size.height - Self.directionSectionHeight),
            Self.maximumRows * Self.maximumCardHeight + (Self.maximumRows - 1) * SettingsStyle.Spacing.controls)
    }
    var gridHeight: CGFloat {
        min(diagramHeight, rows * Self.maximumCardHeight + gaps * SettingsStyle.Spacing.controls)
    }
    var cardSpacing: CGFloat {
        let extraSpace = gridHeight - rows * Self.maximumCardHeight
        return min(SettingsStyle.Spacing.controls, max(SettingsStyle.Spacing.inline, extraSpace / gaps))
    }
    var cardHeight: CGFloat { max(0, (gridHeight - cardSpacing * gaps) / rows) }
    var centerColumnWidth: CGFloat { min(224, max(164, size.width * 0.21)) }
    var cardColumnWidth: CGFloat { (size.width - centerColumnWidth) / 2 }
    var remoteHeight: CGFloat {
        let availableHeight = min(diagramHeight - Self.artworkLabelSpace, diagramHeight * 0.83)
        let availableWidth = centerColumnWidth - 64
        return max(0, min(availableHeight, availableWidth / Self.widestArtworkAspectRatio))
    }
    var remoteWidth: CGFloat { remoteHeight * RemoteArtworkView.artworkAspectRatio(for: profile.artwork) }
    var remoteTop: CGFloat { max(0, (diagramHeight - remoteHeight - Self.artworkLabelSpace) / 2) }

    func rowCenter(_ index: Int) -> CGFloat {
        CGFloat(index) * (cardHeight + cardSpacing) + cardHeight / 2
    }
}

@MainActor
struct MappingPage: View {
    @ObservedObject var model: RemoteDashboardModel
    let onRenameProfile: () -> Void

    private var runtimeStatus: some View {
        let enabled = model.operationMode == .mapping
        let active = enabled && model.runtimeProfileID != nil
        let current = model.runtimeProfileID == model.selectedProfileID
        let name = model.runtimeMappingName
        let title = !enabled ? tr("映射已暂停", "Paused")
            : !active ? name
            : current ? tr("当前生效", "Active") : tr("生效中 · \(name)", "Active · \(name)")
        return Label(title, systemImage: active ? "checkmark.circle.fill" : "pause.circle")
            .font(SettingsStyle.Typography.body.weight(.semibold))
            .help(enabled ? name : tr("遥控器按原生方式工作", "The remote uses its default behavior"))
            .foregroundStyle(active ? model.colorMode.tint : .secondary)
            .lineLimit(1)
            .truncationMode(.middle)
    }

    var body: some View {
        let canRename = model.selectedProfileID.map { model.canRenameProfile($0) } ?? false
        VStack(spacing: SettingsStyle.Spacing.controls) {
            HStack(spacing: SettingsStyle.Spacing.controls) {
                Picker(tr("编辑方案", "Editing"), selection: Binding(get: { model.selectedProfileID }, set: { model.activateProfile($0) })) {
                    ForEach(model.profiles) { profile in Text(model.profileDisplayName(profile)).tag(Optional(profile.id)) }
                }
                .font(SettingsStyle.Typography.body)
                .tint(model.colorMode.actionTint)
                .frame(minWidth: 195, idealWidth: 270, maxWidth: 300)
                .help(tr("仅显示「\(model.remoteProfile.localizedShortName)」的按键方案", "Profiles for \(model.remoteProfile.localizedShortName) only"))
                Button(action: onRenameProfile) { Image(systemName: "pencil") }
                    .accessibilityLabel(tr("重命名编辑中的方案", "Rename selected profile"))
                    .help(tr("重命名编辑中的方案", "Rename selected profile"))
                    .disabled(!canRename)
                Divider().frame(height: 20)
                runtimeStatus
                Spacer(minLength: 0)
                ProfileBindingStatus(harnesses: model.selectedProfileID.map { model.boundHarnesses(for: $0) } ?? [])
                Button(tr("管理绑定", "Manage apps")) { model.page = .harness }
                    .fixedSize()
            }
            .buttonStyle(SettingsActionButtonStyle(tint: model.colorMode.actionTint, prominent: false))
            .padding(.horizontal, SettingsStyle.controlPadding)
            .padding(.vertical, SettingsStyle.Spacing.inline)
            .background(SettingsStyle.panelBackground, in: .rect(cornerRadius: SettingsStyle.panelRadius))
            .overlay {
                RoundedRectangle(cornerRadius: SettingsStyle.panelRadius)
                    .strokeBorder(SettingsStyle.workspaceDivider)
                    .allowsHitTesting(false)
            }
            MappingCanvas(model: model, live: model.live)
        }
        .frame(maxWidth: MappingLayout.maximumWidth, maxHeight: .infinity, alignment: .top)
    }
}

/// Share the remote diagram and mapping labels with the read-only shortcuts panel.
@MainActor
struct MappingCanvas: View {
    @ObservedObject var model: RemoteDashboardModel
    @ObservedObject var live: RemoteLiveStatus
    var readOnly = false
    @FocusState private var focusedTrigger: MappingTarget?
    @FocusState private var focusedArtworkInput: ControllerInput?
    @State private var hoveredCardInput: ControllerInput?
    @State private var hoveredArtworkInput: ControllerInput?

    private var displayedMapping: RemoteMapping {
        readOnly ? model.runtimeMapping : model.effectiveMapping
    }

    private var previewInput: ControllerInput? {
        if !readOnly, model.editorVisible { return model.selectedInput }
        return hoveredArtworkInput ?? hoveredCardInput ?? focusedArtworkInput ?? focusedTrigger?.input
    }

    private var physicalPresses: Set<ControllerInput> {
        Set(live.pressedInputs.map(model.remoteProfile.physicalInput))
    }

    private var emphasizedInputs: Set<ControllerInput> {
        RemoteArtworkView.highlightedInputs(
            pressed: physicalPresses,
            preview: previewInput.map(model.remoteProfile.physicalInput)
        )
    }

    var body: some View {
        GeometryReader { proxy in
            let layout = MappingLayout(size: proxy.size, profile: model.remoteProfile)
            VStack(spacing: 0) {
                ZStack(alignment: .topLeading) {
                    HStack(alignment: .top, spacing: 0) {
                        VStack(spacing: layout.cardSpacing) {
                            ForEach(layout.leftInputs, id: \.self) { mappingCard($0, height: layout.cardHeight) }
                        }.frame(width: layout.cardColumnWidth)
                        VStack(spacing: SettingsStyle.Spacing.inline) {
                            LiveRemoteArtwork(
                                live: live,
                                highlightedInput: previewInput,
                                onHoverInput: { input in
                                    guard !model.editorVisible else { return }
                                    hoveredArtworkInput = input
                                },
                                onSelectInput: readOnly ? nil : { input in
                                    clearHover()
                                    model.openButtonEditor(input)
                                },
                                focusedInput: $focusedArtworkInput,
                                profile: model.remoteProfile
                            )
                                .frame(width: layout.remoteWidth, height: layout.remoteHeight)
                                .shadow(color: .black.opacity(0.15), radius: 8, y: 4)
                            Text(model.remoteProfile.modelCaption)
                                .font(.system(size: SettingsStyle.Typography.smallSize, design: .monospaced))
                                .foregroundStyle(SettingsStyle.secondaryText)
                        }
                        .frame(width: layout.centerColumnWidth).padding(.top, layout.remoteTop)
                        VStack(spacing: layout.cardSpacing) {
                            ForEach(layout.rightInputs, id: \.self) { mappingCard($0, height: layout.cardHeight) }
                        }.frame(width: layout.cardColumnWidth)
                    }
                    MappingConnectors(
                        layout: layout,
                        emphasizedInputs: emphasizedInputs,
                        pressedInputs: physicalPresses
                    )
                }
                .frame(height: layout.diagramHeight)
                Spacer(minLength: SettingsStyle.Spacing.sections)
                directionSection
                    .padding(.bottom, SettingsStyle.Spacing.sections)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .onDisappear(perform: clearHover)
        .onChange(of: focusedTrigger) { _, focus in
            if focus != nil { clearHover() }
        }
        .onChange(of: focusedArtworkInput) { _, focus in
            if focus != nil { clearHover() }
        }
        .onChange(of: model.remoteProfile.id) {
            clearHover()
            focusedTrigger = nil
            focusedArtworkInput = nil
        }
        .onChange(of: model.editorVisible) { _, visible in
            if visible { clearHover() }
        }
    }

    private var directionSection: some View {
        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
            HStack(spacing: SettingsStyle.Spacing.inline) {
                Label(tr("方向键", "Direction buttons"), systemImage: "dpad")
                    .font(SettingsStyle.Typography.body.weight(.semibold))
                    .accessibilityAddTraits(.isHeader)
                if model.mouseModeEnabled {
                    Text(readOnly ? tr("鼠标模式", "Mouse mode") : tr("鼠标模式已开启", "Mouse mode on"))
                        .font(SettingsStyle.Typography.caption)
                        .foregroundStyle(.secondary)
                }
                Rectangle().fill(SettingsStyle.workspaceDivider).frame(height: 1)
                    .accessibilityHidden(true)
            }
            HStack(spacing: SettingsStyle.Spacing.inline) {
                ForEach(MappingLayout.directionInputs, id: \.self) { input in
                    mappingCard(input, height: MappingLayout.directionCardHeight)
                }
            }
        }
    }

    private func clearHover() {
        hoveredCardInput = nil
        hoveredArtworkInput = nil
    }

    private func pointerAction(for input: ControllerInput) -> RemoteAction? {
        guard readOnly, model.runtimeProfileID != nil, model.mouseModeEnabled, !model.isGlobalInput(input) else { return nil }
        return model.mouseSettings.pointerAction(for: input, mapping: displayedMapping)
    }

    private func mappingCard(_ input: ControllerInput, height: CGFloat) -> some View {
        let pressed = physicalPresses.contains(input)
        let emphasized = emphasizedInputs.contains(input)
        let shape = RoundedRectangle(cornerRadius: SettingsStyle.controlRadius)
        let background = emphasized ? model.colorMode.selectionBackground : SettingsStyle.panelBackground
        let border = emphasized ? Color.accentColor.opacity(pressed ? 0.82 : 0.5) : SettingsStyle.workspaceDivider
        return Group {
            if input == .options {
                let title = model.mappingTitle(displayedMapping[.options])
                summaryCard(input, title: model.remoteProfile.adapter == .siriRemote
                            ? (model.voiceTarget == .siri ? tr("唤起 Siri", "Ask Siri") : tr("语音输入 · ", "Dictation · ") + title) : title,
                            badge: tr("全局", "Global"), height: height)
            } else if !model.remoteProfile.hasDualLegends(input), let pointerAction = pointerAction(for: input) {
                summaryCard(input, title: pointerAction.label, badge: tr("鼠标模式", "Mouse mode"), height: height)
            } else {
                mappingButton(input, height: height)
            }
        }
        .background {
            shape.fill(background)
                .overlay { shape.fill(model.colorMode.tint.opacity(pressed ? 0.08 : 0)) }
        }
        .overlay {
            shape.strokeBorder(border, lineWidth: pressed ? 2 : 1)
                .allowsHitTesting(false)
        }
        .onHover { hovering in
            guard !model.editorVisible else { return }
            if hovering { hoveredCardInput = input }
            else if hoveredCardInput == input { hoveredCardInput = nil }
        }
    }

    private var globalButtonScopeLabel: some View {
        Text(tr("全局", "Global"))
            .font(SettingsStyle.Typography.small.weight(.medium))
            .foregroundStyle(Color.accentColor)
            .accessibilityHidden(true)
    }

    private func summaryCard(_ input: ControllerInput, title: String, badge: String, height: CGFloat) -> some View {
        let label = VStack(alignment: .leading, spacing: 4) {
            HStack {
                Label(model.remoteProfile.label(for: input), systemImage: input.symbol)
                    .font(.system(size: 12, weight: .semibold))
                Spacer()
                Text(badge).font(SettingsStyle.Typography.caption).foregroundStyle(Color.accentColor)
            }
            Text(title).font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                .lineLimit(readOnly ? 2 : 1)
        }
        .padding(SettingsStyle.Spacing.inline)
        .frame(maxWidth: .infinity, alignment: .leading)
        .frame(height: height)
        .contentShape(Rectangle())
        return Group {
            if readOnly {
                label.accessibilityElement(children: .ignore)
            } else {
                Button { model.openButtonEditor(input) } label: { label }
                    .buttonStyle(.plain)
                    .focused($focusedTrigger, equals: MappingTarget(input: input, trigger: .single))
            }
        }
        .help(title)
        .accessibilityLabel("\(model.remoteProfile.label(for: input)) · \(badge)")
        .accessibilityValue(title)
    }

    private func mappingButton(_ input: ControllerInput, height: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                Label(model.remoteProfile.mappingLabel(for: input), systemImage: input.symbol)
                    .fontWeight(.semibold)
                    .accessibilityHidden(true)
                Spacer(minLength: 0)
                if model.isGlobalInput(input) { globalButtonScopeLabel }
                if !model.remoteProfile.hasDualLegends(input) { LivePressIndicator(live: live, input: input) }
            }
            .font(SettingsStyle.Typography.caption)
            // A pointer click replaces both taps. Home and backlight remain independent.
            let targets = model.remoteProfile.displayedTargets(for: input).filter { target in
                target.trigger != .double || pointerAction(for: target.input) == nil
            }
            HStack(spacing: 0) {
                ForEach(targets, id: \.self) { target in
                    triggerCell(target, height: height)
                    if target != targets.last {
                        Rectangle()
                            .fill(SettingsStyle.workspaceDivider)
                            .frame(width: 1)
                            .padding(.horizontal, 1.5)
                            .padding(.vertical, 4)
                            .allowsHitTesting(false)
                            .accessibilityHidden(true)
                    }
                }
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .frame(height: height, alignment: .top)
    }

    private func triggerCell(_ target: MappingTarget, height: CGFloat) -> some View {
        let input = target.input
        let shared = model.remoteProfile.hasDualLegends(input)
        let hardwareAction = model.remoteProfile.hardwareAction(for: target)
        let pointer = shared && target.trigger == .single ? pointerAction(for: input) : nil
        let mapping = pointer.map { ButtonMapping(action: $0) } ?? displayedMapping[input, target.trigger]
        let inputLabel = model.remoteProfile.mappingLabel(for: input)
        let triggerTitle = model.remoteProfile.triggerTitle(for: target)
        let title = hardwareAction ?? model.mappingTitle(mapping)
        // The floating overview can be narrower than the settings window.
        // Its taller direction cards can fit two lines of compact action text.
        let overviewDirection = readOnly && MappingLayout.directionInputs.contains(input)
        let allowsExtraLine = height >= 76
        let detail = allowsExtraLine ? cardDetail(mapping.action) : nil
        let label = VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 4) {
                Text(triggerTitle)
                    .foregroundStyle(SettingsStyle.secondaryText)
                    .lineLimit(1)
                    .minimumScaleFactor(shared ? 0.82 : 1)
                if shared && target.trigger == .single { LivePressIndicator(live: live, input: input) }
            }
            if let hardwareAction {
                Label(hardwareAction, systemImage: "lock")
                    .fontWeight(.semibold)
                    .lineLimit(1)
            } else if mapping.action == .disabled {
                Image(systemName: readOnly ? "minus" : "plus")
                    .font(.system(size: 10, weight: .medium))
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
            } else {
                Text(cardTitle(mapping))
                    .font(overviewDirection ? SettingsStyle.Typography.small : SettingsStyle.Typography.caption)
                    .fontWeight(.semibold)
                    .foregroundStyle(.primary)
                    .lineLimit(overviewDirection || (allowsExtraLine && detail == nil) ? 2 : 1)
                    .truncationMode(.middle)
                    .minimumScaleFactor(0.92)
                    .fixedSize(horizontal: false, vertical: true)
                if let detail {
                    Text(detail)
                        .font(.system(size: 10, design: mapping.action == .rapidDelete ? .default : .monospaced))
                        .foregroundStyle(SettingsStyle.secondaryText)
                        .lineLimit(1)
                }
            }
        }
        .font(SettingsStyle.Typography.caption)
        .padding(.horizontal, 4)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .contentShape(.rect(cornerRadius: SettingsStyle.itemRadius))

        return Group {
            if readOnly {
                label.accessibilityElement(children: .ignore)
            } else {
                Button { model.openButtonEditor(input, trigger: target.trigger) } label: { label }
                    .buttonStyle(MappingTriggerButtonStyle(isFocused: focusedTrigger == target))
                    .focused($focusedTrigger, equals: target)
                    .focusEffectDisabled()
            }
        }
        .help(tr("\(inputLabel) · \(triggerTitle)：\(title)", "\(inputLabel) · \(triggerTitle): \(title)"))
        .accessibilityLabel("\(inputLabel) · \(triggerTitle)")
        .accessibilityValue(title)
    }

    private func cardTitle(_ mapping: ButtonMapping) -> String {
        switch mapping.action {
        case .openHarnessSwitcher: tr("应用列表", "App list")
        case .showShortcuts: tr(mapping.action.label, "Shortcuts")
        case .openPhrases: tr(mapping.action.label, "Phrases")
        case .volumeUp: tr(mapping.action.label, "Volume +")
        case .volumeDown: tr(mapping.action.label, "Volume −")
        case .mute: tr(mapping.action.label, "Mute")
        case .phrase where model.phrase(for: mapping.referenceID) == nil:
            tr(model.mappingTitle(mapping), "Set phrase")
        case .showDesktop: tr("显示桌面", "Desktop")
        case .switchToNativeMode: tr("停止映射", "Pause")
        case .toggleMouseMode: tr("鼠标模式", "Mouse mode")
        case .rapidDelete: tr("快速删除", "Delete")
        case .showAllWindows: tr("查看所有窗口", "Windows")
        case .switchApplications: tr("切换应用", "Switch apps")
        case .macro:
            if let macro = model.macro(for: mapping.referenceID) {
                DefaultMacros.cardTitle(for: macro, compact: true)
            } else {
                model.mappingTitle(mapping)
            }
        default: model.mappingTitle(mapping)
        }
    }

    private func cardDetail(_ action: RemoteAction) -> String? {
        switch action {
        case .rapidDelete: tr("按住连续退格", "Hold to repeat")
        case .showAllWindows: "⌃ ↑"
        case .switchApplications: "⌘ Tab"
        default: nil
        }
    }
}

private struct MappingTriggerButtonStyle: ButtonStyle {
    let isFocused: Bool

    func makeBody(configuration: Configuration) -> some View {
        TriggerButton(configuration: configuration, isFocused: isFocused)
    }

    private struct TriggerButton: View {
        let configuration: ButtonStyleConfiguration
        let isFocused: Bool
        @State private var isHovered = false

        var body: some View {
            let shape = RoundedRectangle(cornerRadius: 4)
            let fill = Color.accentColor.opacity(configuration.isPressed ? 0.15 : isHovered ? 0.08 : 0)
            configuration.label
                .background {
                    shape.fill(fill)
                        .overlay { shape.strokeBorder(isFocused ? Color.accentColor : .clear) }
                        .allowsHitTesting(false)
                }
                .onHover { isHovered = $0 }
        }
    }
}

private struct ProfileBindingStatus: View {
    let harnesses: [HarnessConfiguration]

    var body: some View {
        HStack(spacing: SettingsStyle.Spacing.inline) {
            if harnesses.isEmpty {
                bindingIcon(for: nil)
                Text(tr("未绑定应用", "No apps linked")).foregroundStyle(.secondary)
            } else {
                ViewThatFits(in: .horizontal) {
                    boundIcons.fixedSize(horizontal: true, vertical: false)
                    ScrollView(.horizontal) { boundIcons }
                        .frame(height: 26)
                }
                Text(tr("已绑定", "Linked"))
                    .foregroundStyle(.secondary)
                    .fixedSize()
            }
        }
        .font(SettingsStyle.Typography.body)
        .frame(maxWidth: 180, alignment: .trailing)
        .help(statusDescription)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(statusDescription)
    }

    private var statusDescription: String {
        guard !harnesses.isEmpty else { return tr("未绑定应用", "No apps linked") }
        let names = harnesses.map(\.name).joined(separator: tr("、", ", "))
        return tr("已绑定 \(harnesses.count) 个应用：\(names)", "Linked apps: \(names)")
    }

    private var boundIcons: some View {
        HStack(spacing: -4) {
            ForEach(harnesses) { harness in
                bindingIcon(for: harness)
            }
        }
    }

    private func bindingIcon(for harness: HarnessConfiguration?) -> some View {
        Group {
            if let url = harness?.installedApplicationURL {
                Image(nsImage: NSWorkspace.shared.icon(forFile: url.path))
                    .resizable().scaledToFit().padding(2)
            } else {
                HarnessIcon(size: 14).foregroundStyle(harness == nil ? Color.secondary : Color.accentColor)
            }
        }
        .frame(width: 20, height: 20)
        .background(Color(nsColor: .controlBackgroundColor), in: Circle())
        .overlay { Circle().strokeBorder(SettingsStyle.workspaceDivider) }
        .opacity(harness?.isEnabled == false ? 0.45 : 1)
    }
}

struct MappingFooter: View {
    @ObservedObject var model: RemoteDashboardModel
    let onGlobalButtons: () -> Void

    var body: some View {
        HStack(spacing: SettingsStyle.Spacing.controls) {
            if !model.accessibilityGranted {
                Button(tr("授权辅助功能", "Allow Accessibility")) { model.openPermissions() }
            }
            Spacer(minLength: SettingsStyle.Spacing.inline)
            Button(tr("设置全局按键", "Global buttons"), action: onGlobalButtons)
            Button(tr("恢复默认", "Reset"), role: .destructive) { SettingsDialogs.resetMapping(model) }
                .help(tr("恢复编辑中方案的默认映射", "Reset the selected profile to its default mappings"))
        }
        .buttonStyle(SettingsActionButtonStyle(tint: model.colorMode.actionTint, prominent: false))
        .frame(maxWidth: MappingLayout.maximumWidth)
        .padding(.horizontal, SettingsStyle.pagePadding)
        .padding(.vertical, SettingsStyle.Spacing.inline)
        .frame(maxWidth: .infinity)
        .background(SettingsStyle.panelBackground)
        .overlay(alignment: .top) { Divider() }
    }
}

@MainActor
struct MappingEditorSheet: View {
    @ObservedObject var model: RemoteDashboardModel
    @Binding var actionFilter: ActionFilter

    @State private var draft: MappingEditorDraft
    @State private var keyboardShortcut: Binding<RecordedShortcut?>?

    init(model: RemoteDashboardModel, actionFilter: Binding<ActionFilter>) {
        self.model = model
        _actionFilter = actionFilter
        _draft = State(initialValue: MappingEditorDraft(model: model))
    }

    private var editedMapping: Binding<ButtonMapping> {
        let target = draft.selection
        return Binding(get: { draft.mapping[target.input, target.trigger] },
                       set: { draft.mapping[target.input, target.trigger] = $0 })
    }

    private var hardwareAction: String? {
        model.remoteProfile.hardwareAction(for: draft.selection)
    }

    var body: some View {
        let outline = RoundedRectangle(cornerRadius: 20, style: .continuous)
        Group {
            if let shortcut = keyboardShortcut {
                ShortcutKeyboardPicker(shortcut: shortcut.wrappedValue, colorMode: model.colorMode, onCancel: { keyboardShortcut = nil }) { selection in
                    shortcut.wrappedValue = selection
                    keyboardShortcut = nil
                }
            } else {
                editor
            }
        }
        .background(Color(nsColor: .controlBackgroundColor))
        .clipShape(outline)
        .overlay {
            outline.strokeBorder(Color.primary.opacity(0.14))
                .allowsHitTesting(false)
        }
        .onExitCommand {
            if keyboardShortcut != nil { keyboardShortcut = nil }
            else { model.editorVisible = false }
        }
    }

    private var editor: some View {
        VStack(spacing: 0) {
            HStack(spacing: SettingsStyle.Spacing.controls) {
                Image(systemName: draft.input.symbol)
                    .font(.system(size: 22)).foregroundStyle(Color.accentColor)
                    .frame(width: 44, height: 44)
                    .background(Color.accentColor.opacity(0.1), in: RoundedRectangle(cornerRadius: SettingsStyle.controlRadius))
                VStack(alignment: .leading, spacing: 5) {
                    let triggerTitle = draft.input == .options ? tr("语音模式", "Activation")
                        : model.remoteProfile.triggerTitle(for: draft.selection)
                    let key = model.remoteProfile.mappingLabel(for: draft.input)
                    Text(model.remoteProfile.hasDualLegends(draft.input) ? key : "\(key) · \(triggerTitle)")
                        .font(SettingsStyle.Typography.dialogTitle)
                    Text(hardwareAction != nil ? tr("遥控器内置功能", "Built into the remote") :
                         draft.input == .options ? tr("固定语音触发 · 对当前遥控器的所有方案和应用生效", "Voice input for all profiles and apps on this remote") :
                         draft.isGlobal ? tr("全局按键 · 对当前遥控器的所有方案和应用生效",
                             "Global button for all profiles and apps on this remote") : tr("按键方案：\(draft.mappingName)",
                             "Profile: \(draft.mappingName)"))
                        .font(SettingsStyle.Typography.body).foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, SettingsStyle.pagePadding)
            .padding(.vertical, draft.input == .options ? 16 : SettingsStyle.pagePadding)
            Divider()
            if draft.input == .options {
                editorContent
            } else {
                ScrollView {
                    editorContent
                }
                .scrollIndicators(.hidden)
            }
            Divider()
            HStack {
                if draft.input != .options && hardwareAction == nil {
                    Button(tr("清除动作", "Clear action")) {
                        editedMapping.wrappedValue = ButtonMapping(action: .disabled)
                    }
                    .accessibilityIdentifier("mapping-editor-clear")
                }
                if draft.hasIncompleteShortcut {
                    Text(tr("请为所选触发方式设置快捷键。", "Choose a shortcut for this trigger."))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button(tr("取消", "Cancel"), role: .cancel) { model.editorVisible = false }
                    .keyboardShortcut(.cancelAction)
                    .accessibilityIdentifier("mapping-editor-cancel")
                Button(hardwareAction != nil && draft.changedTargets.isEmpty ? tr("完成", "Done") : tr("保存", "Save")) {
                    if model.saveMappingEditor(draft) { model.editorVisible = false }
                }
                    .accessibilityIdentifier("mapping-editor-save")
                    .buttonStyle(.borderedProminent).keyboardShortcut(.defaultAction)
                .disabled(draft.hasIncompleteShortcut)
            }
            .padding(.horizontal, SettingsStyle.pagePadding)
            .padding(.vertical, draft.input == .options ? 12 : 16)
        }
        .frame(width: 560, height: editorHeight)
    }

    @ViewBuilder
    private var editorContent: some View {
        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.groups) {
                    if draft.input == .options, model.remoteProfile.adapter == .siriRemote {
                        SiriKeyTargetPicker(target: $draft.voiceTarget)
                        if draft.voiceTarget == .siri {
                            Text(VoiceSetupGuidance.siriHold)
                                .fixedSize(horizontal: false, vertical: true)
                            Text(tr("在「连接与语音」启用遥控器麦克风，再把系统声音输入设为同一接收设备。收到音频后会唤起 Mac 上的 Siri。",
                                "Enable the remote microphone in Connection and select the same receiver as the system input. Siri opens when your Mac receives audio."))
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        } else {
                            Text(tr("请在输入法或听写工具中设置相同的“按住说话”快捷键。", "Use the same hold-to-talk shortcut in your dictation app."))
                                .foregroundStyle(.secondary)
                            voiceModeCard(.hold, title: tr("长按模式", "Hold"), detail: VoiceSetupGuidance.siriHold, shortcut: $draft.voiceHoldShortcut)
                            voiceModeCard(.tap, title: tr("点按模式", "Tap"), detail: tr("Siri Remote 系列仅支持长按模式。",
                                "Siri Remote supports only hold mode."), shortcut: $draft.voiceTapShortcut)
                        }
                    } else if draft.input == .options {
                        Text(tr("两种模式分别绑定快捷键，请与语音工具的设置保持一致。", "Set a shortcut for each mode to match your voice app."))
                            .font(SettingsStyle.Typography.body).foregroundStyle(.secondary)
                        if model.remoteProfile.supportsBLEVoice { remoteMicrophoneToggle }
                        voiceModeCard(.hold, title: tr("长按模式", "Hold"), detail: holdDetail, shortcut: $draft.voiceHoldShortcut)
                        voiceModeCard(.tap, title: tr("点按模式", "Tap"), detail: tr("按一次开始说话，再按语音键结束，也可按其他遥控器按键结束。",
                            "Tap to speak. Tap again or press another button to stop."), shortcut: $draft.voiceTapShortcut)
                        Text(voiceModeHint)
                            .font(.caption).foregroundStyle(.secondary)
                    } else {
                        let targets = model.remoteProfile.displayedTargets(for: draft.input)
                        if targets.count > 1 {
                            MappingEditorField(tr("触发方式", "Trigger")) {
                                Picker(tr("触发方式", "Trigger"), selection: $draft.selection) {
                                    ForEach(targets, id: \.self) { target in
                                        Text(model.remoteProfile.triggerTitle(for: target)).tag(target)
                                    }
                                }
                                .pickerStyle(.segmented)
                            }
                        }
                        if let hardwareAction {
                            MappingEditorField(tr("执行动作", "Action")) {
                                Label(hardwareAction, systemImage: "lock")
                                    .frame(maxWidth: .infinity, alignment: .leading)
                            }
                            Text(tr("长按可开关遥控器的按键背光。Mac 收不到长按信号，无法自定义此动作。",
                                "Hold to toggle the backlight. Your Mac receives no signal for this gesture, so its action is fixed."))
                                .font(SettingsStyle.Typography.body).foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        } else {
                            MappingEditorField(tr("动作分类", "Filter")) {
                                Picker(tr("动作分类", "Filter"), selection: $actionFilter) {
                                    ForEach(ActionFilter.allCases) { Text($0.title).tag($0) }
                                }
                                .pickerStyle(.segmented)
                            }
                            ActionMappingEditor(value: editedMapping, model: model, filter: actionFilter,
                                                onChooseKeyboard: { keyboardShortcut = $0 })
                                .id(draft.selection)
                        }
                    }
                }
            .padding(.horizontal, SettingsStyle.pagePadding)
            .padding(.vertical, draft.input == .options ? 16 : SettingsStyle.pagePadding)
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var remoteMicrophoneToggle: some View {
        HStack(alignment: .center, spacing: SettingsStyle.Spacing.controls) {
            Toggle(tr("使用遥控器麦克风", "Use remote microphone"), isOn: $draft.useRemoteMicrophone)
                .toggleStyle(.switch)
            Text(draft.useRemoteMicrophone
                 ? tr("请在输入法或听写工具中选择与「连接」页相同的接收设备。", "In your voice app, choose the receiver shown in Connection.")
                 : tr("请在输入法或听写工具中选择 Mac 上的麦克风。", "Select your Mac’s microphone in your voice app."))
                .font(.caption).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var editorHeight: CGFloat {
        if hardwareAction != nil { return 320 }
        if draft.input == .options, draft.voiceTarget == .siri { return 300 }
        if draft.input == .options, model.remoteProfile.adapter == .siriRemote { return 480 }
        if draft.input == .options { return 560 }
        return editedMapping.wrappedValue.action == .macro ? 460 : 420
    }

    private var holdDetail: String {
        guard draft.useRemoteMicrophone else { return tr("按住说话，松手结束。", "Hold to talk. Release to stop.") }
        return tr("按住说话，松手结束。尾音排空后释放快捷键。", "Hold to talk. The shortcut stays down until the last audio is sent.")
    }

    private var voiceModeHint: String {
        if !model.remoteProfile.supportsVoiceHold {
            return tr("\(model.remoteProfile.localizedShortName) 无法可靠报告松手，语音键仅支持点按模式。",
                "\(model.remoteProfile.localizedShortName) only supports taps because it can miss button releases.")
        }
        if !draft.voiceTapAvailable {
            return tr("使用遥控器麦克风时，\(model.remoteProfile.localizedShortName) 仅支持长按模式。关闭后可使用点按模式。",
                "\(model.remoteProfile.localizedShortName) only supports hold mode with its microphone on. Turn it off to use tap mode.")
        }
        return tr("点按模式需与输入法的点按快捷键一致。首次使用请确认松手后仍能收音，不兼容时可切回长按模式。",
            "Match the tap shortcut in your voice app. If recording stops when you release the button, switch to hold mode.")
    }

    private func voiceModeCard(_ mode: VoiceTriggerMode, title: String, detail: String, shortcut: Binding<RecordedShortcut>) -> some View {
        let unavailable = mode == .tap ? !draft.voiceTapAvailable : !model.remoteProfile.supportsVoiceHold
        return VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
            HStack {
                Button { draft.voiceMode = mode } label: {
                    Label(title, systemImage: draft.voiceMode == mode ? "largecircle.fill.circle" : "circle")
                        .font(.system(size: 14, weight: .semibold))
                }
                .buttonStyle(.plain)
                .disabled(unavailable)
                Spacer()
                if unavailable { Text(tr("此遥控器不可用", "Unavailable on this remote")).font(.caption).foregroundStyle(.secondary) }
            }
            Text(detail).font(.caption).foregroundStyle(.secondary)
            if !unavailable || model.remoteProfile.supportsBLEVoice {
                VoiceShortcutPicker(mode: mode, shortcut: shortcut)
                Text(mode == .hold ? tr("选择一个按键。", "Choose one key.") : tr("选择一个按键，或两个不同按键的组合。", "Choose one key or a pair of different keys."))
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .padding(10)
        .background(SettingsStyle.subtle, in: RoundedRectangle(cornerRadius: SettingsStyle.controlRadius))
    }
}

private struct MappingConnectors: View {
    private struct Connector: Identifiable {
        let id: ControllerInput
        let path: Path
    }

    @Environment(\.colorScheme) private var colorScheme
    let layout: MappingLayout
    let emphasizedInputs: Set<ControllerInput>
    let pressedInputs: Set<ControllerInput>

    var body: some View {
        // Stroked Paths avoid the Canvas renderer, which can abort on an Intel VM.
        ZStack {
            ForEach(connectors) { connector in
                let emphasized = emphasizedInputs.contains(connector.id)
                let color = emphasized ? Color.accentColor : Color.primary.opacity(colorScheme == .dark ? 0.20 : 0.12)
                let width: CGFloat = pressedInputs.contains(connector.id) ? 2 : emphasized ? 1.5 : 1
                connector.path
                    .stroke(color, style: StrokeStyle(lineWidth: width, lineCap: .round, lineJoin: .round))
                    .zIndex(emphasized ? 1 : 0)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private var connectors: [Connector] {
        let markers = RemoteArtworkView.connectorPositions(for: layout.profile.artwork)
        let column = layout.cardColumnWidth
        let artworkLeft = column + (layout.centerColumnWidth - layout.remoteWidth) / 2
        return [layout.leftInputs, layout.rightInputs].enumerated().flatMap { side, inputs in
            let fromLeft = side == 0
            let direction: CGFloat = fromLeft ? 1 : -1
            return inputs.enumerated().compactMap { index, input -> Connector? in
                guard let marker = markers[input] else { return nil }
                let start = CGPoint(x: fromLeft ? column + 2 : column + layout.centerColumnWidth - 2,
                                    y: layout.rowCenter(index))
                let end = CGPoint(x: artworkLeft + marker.x * layout.remoteWidth,
                                  y: layout.remoteTop + marker.y * layout.remoteHeight)
                let entry = CGPoint(x: fromLeft ? artworkLeft : artworkLeft + layout.remoteWidth, y: end.y)
                let lane = entry.x - direction * 12
                var path = Path()
                path.move(to: start)
                path.addCurve(to: entry, control1: CGPoint(x: lane, y: start.y),
                              control2: CGPoint(x: lane, y: entry.y))
                if emphasizedInputs.contains(input) {
                    path.addLine(to: end)
                    path.move(to: CGPoint(x: end.x - direction * 4, y: end.y - 2.5))
                    path.addLine(to: end)
                    path.addLine(to: CGPoint(x: end.x - direction * 4, y: end.y + 2.5))
                }
                return Connector(id: input, path: path)
            }
        }
    }
}

/// One label column shared by the sheet and its action-specific fields.
@MainActor
struct MappingEditorField<Content: View>: View {
    let title: String
    let content: Content

    init(_ title: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.content = content()
    }

    var body: some View {
        HStack(spacing: SettingsStyle.Spacing.inline) {
            Text(title)
                .frame(width: AppLanguage.isEnglish ? 64 : 52, alignment: .leading)
                .accessibilityHidden(true)
            content
                .labelsHidden()
                .frame(maxWidth: .infinity)
        }
        .font(SettingsStyle.Typography.body)
    }
}

struct ActionMappingEditor: View {
    @Binding var value: ButtonMapping
    @ObservedObject var model: RemoteDashboardModel
    var filter: ActionFilter
    var parentMacroID: UUID? = nil
    let onChooseKeyboard: (Binding<RecordedShortcut?>) -> Void
    @State private var selectedMacroTagIDs: Set<String> = []
    private var actions: [RemoteAction] {
        let basic: [RemoteAction] = [.enter, .backspace, .rapidDelete, .escape, .arrowUp, .arrowDown, .arrowLeft, .arrowRight, .copy, .paste, .browserBack, .browserForward]
        let system: [RemoteAction] = [.volumeUp, .volumeDown, .mute, .playPause, .showAllWindows] + RemoteAction.harnessFocusActions
            + (SystemDesktopController.shared.isSupported ? [.showDesktop] : [])
            + [.scrollUp, .scrollDown]
            + (parentMacroID == nil ? RemoteAction.interactiveActions : [])
        let custom: [RemoteAction] = [.recordedShortcut, .openApplication, .phrase, .macro]
        let filtered: [RemoteAction]
        switch filter {
        case .basic: filtered = basic
        case .system: filtered = system
        case .custom: filtered = custom
        case .all: filtered = custom + basic + system
        }
        var ordered = [.disabled] + custom + basic + system
        let canShowDesktop = SystemDesktopController.shared.isSupported
        if !ordered.contains(value.action), value.action != .showDesktop || canShowDesktop {
            ordered.append(value.action)
        }
        return ordered.filter { $0 == .disabled || $0 == value.action || filtered.contains($0) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.controls) {
            MappingEditorField(tr("执行动作", "Action")) {
                SettingsSingleSelectionPicker(selection: Binding(get: { value.action }, set: { value = ButtonMapping(action: $0) }),
                    options: actions.map {
                        SettingsSelectionOption(value: $0, title: $0.label)
                    }, accessibilityLabel: tr("执行动作", "Action"), identifier: "mapping-action-picker")
            }
            if value.action == .rapidDelete {
                Text(tr("按住连续退格，松开即停止。可绑定到长按手势，保留单击的原有动作；双击或组合动作中执行一次退格。",
                    "Hold to repeat Backspace. Assign this to Hold to keep the single press action. A double press or macro deletes once."))
                    .font(.caption).foregroundStyle(.secondary)
            }
            if value.action == .switchToNativeMode {
                Text(tr("关闭遥控器映射，恢复原生按键。返回映射模式时，请打开主面板的「遥控器映射」开关，或点击菜单栏的模式项。",
                    "Pause mapping to restore the remote’s original buttons. Resume mapping in the main window or menu bar."))
                    .font(.caption).foregroundStyle(.secondary)
            }
            if value.action == .toggleMouseMode {
                Text(tr("触发同一手势可进入或退出鼠标模式。绑定了切换手势的按键在两种模式中都执行其按键映射。",
                    "Use the same gesture to enter or exit mouse mode. This button keeps its mappings in both modes."))
                    .font(.caption).foregroundStyle(.secondary)
            }
            if value.action == .showDesktop && SystemDesktopController.shared.isSupported {
                Text(tr("通过 Dock 系统通知在显示桌面和恢复窗口之间切换。", "Use the Dock to show the desktop or restore your windows."))
                    .font(.caption).foregroundStyle(.secondary)
            }
            if value.action == .switchApplications {
                Text(tr("打开 macOS 应用切换器。同一按键每按一次切换一项，按住连续切换；停止操作 2 秒后自动进入，返回或主页取消。",
                    "Open the macOS app switcher. Press again to advance or hold to cycle. The selected app opens after 2 seconds. Press Back or Home to cancel."))
                    .font(.caption).foregroundStyle(.secondary)
            }
            if value.action == .openHarnessSwitcher {
                Text(tr("仅显示在「\(SettingsPage.harness.title)」中已启用且正在运行的应用。同一按键每按一次切换一项，按住连续切换；停止操作 2 秒后自动进入。左右键也可选择，确认 OK 立即进入，返回或主页取消。",
                    "Show running apps enabled in \(SettingsPage.harness.title). Press again to advance, hold to cycle, or use Left and Right. Wait 2 seconds or press OK to open the app. Press Back or Home to cancel."))
                    .font(.caption).foregroundStyle(.secondary)
            }
            if value.action == .openPhrases {
                Text(tr("唤出独立常用语浮层。上下左右和确认键各对应一条常用语，单击输入内容1，双击输入内容2；返回或主页关闭。",
                    "Open Phrases. Each direction and OK has a phrase. Press once for text 1 or twice for text 2. Press Back or Home to close."))
                    .font(.caption).foregroundStyle(.secondary)
            }
            if value.action == .showShortcuts {
                Text(tr("浮层显示当前生效方案的按键配置。再次触发同一手势即可关闭。", "Show the active profile’s button mappings. Repeat the gesture to close."))
                    .font(.caption).foregroundStyle(.secondary)
            }
            if value.action == .recordedShortcut {
                ShortcutBindingEditor(shortcut: Binding(get: { value.shortcut }, set: { shortcut in
                    if value.action == .recordedShortcut { value.shortcut = shortcut }
                }), onChooseKeyboard: onChooseKeyboard)
            }
            if value.action == .openApplication {
                HStack {
                    Text(value.applicationPath.map { URL(fileURLWithPath: $0).deletingPathExtension().lastPathComponent } ?? tr("尚未选择 App",
                        "No app selected"))
                        .font(SettingsStyle.Typography.body).foregroundStyle(.secondary)
                    Spacer()
                    Button(tr("选择 App", "Choose app")) { if let url = FilePanels.chooseApplication() { value.applicationPath = url.path } }
                }
            }
            if value.action == .phrase {
                MappingEditorField(tr("常用语", "Phrases")) {
                    SettingsSingleSelectionPicker(selection: Binding(get: { value.referenceID ?? "" }, set: { value.referenceID = $0 }),
                        options: [SettingsSelectionOption(value: "", title: tr("选择常用语", "Choose a phrase"))] + model.phrases.map {
                            SettingsSelectionOption(value: $0.id.uuidString, title: $0.displayTitle)
                        }, accessibilityLabel: tr("常用语", "Phrases"), identifier: "mapping-phrase-picker",
                        missingSelectionTitle: tr("已删除的常用语", "Deleted phrase"))
                }
                if let referenceID = value.referenceID, !referenceID.isEmpty,
                   model.phrase(for: referenceID) == nil {
                    Text(tr("引用的常用语已删除，请重新选择。", "This phrase was deleted. Choose another one."))
                        .font(.caption).foregroundStyle(SettingsStyle.errorColor)
                }
                Button(tr("管理常用语", "Manage phrases")) { model.page = .phrases }.buttonStyle(.link).font(.caption)
            }
            if value.action == .macro {
                MacroReferencePicker(referenceID: $value.referenceID, tagIDs: $selectedMacroTagIDs,
                                     model: model, parentMacroID: parentMacroID)
            }
        }
    }
}
