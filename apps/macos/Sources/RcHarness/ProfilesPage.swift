import AppKit
import SwiftUI

@MainActor
struct ProfilesPage: View {
    @ObservedObject var model: RemoteDashboardModel
    let onRename: (UUID) -> Void
    let onNewProfile: () -> Void
    let onDuplicate: (UUID) -> Void

    @FocusState private var focusedRowID: UUID?
    @State private var query = ""
    @State private var previewedID: UUID?

    private let secondaryText = SettingsStyle.secondaryText

    private var secondaryButton: SettingsActionButtonStyle {
        SettingsActionButtonStyle(tint: model.colorMode.actionTint, prominent: false)
    }

    var body: some View {
        let bindings = Dictionary(grouping: model.harnesses, by: \.profileID)
        let profiles = matchingProfiles(bindings: bindings)
        let selected = profiles.first { $0.id == previewedID }
            ?? profiles.first { $0.id == model.selectedProfileID }
            ?? profiles.first
        let selectedID = selected?.id

        HStack(spacing: 0) {
            library(profiles, selectedID: selectedID, bindings: bindings)
                .frame(width: SettingsStyle.libraryWidth)
                .frame(maxHeight: .infinity)
                .background(SettingsStyle.libraryBackground)
            SettingsStyle.workspaceDivider.frame(width: 1)
                .accessibilityHidden(true)
            if let selected {
                ScrollView {
                    VStack(spacing: SettingsStyle.Spacing.groups) {
                        profileDetails(selected, bindings: bindings[selected.id] ?? [])
                        keyPreview(selected)
                    }
                    .frame(maxWidth: 880)
                    .padding(SettingsStyle.Spacing.groups)
                    .frame(maxWidth: .infinity)
                }
            } else {
                SettingsEmpty(symbol: "magnifyingglass", title: tr("没有匹配的方案", "No matching profiles"),
                              detail: tr("试试其他方案名称或绑定应用名称。", "Try another profile or app name."))
                    .padding(SettingsStyle.Spacing.groups)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(SettingsStyle.pageBackground)
        .clipShape(.rect(cornerRadius: SettingsStyle.panelRadius))
        .overlay {
            RoundedRectangle(cornerRadius: SettingsStyle.panelRadius)
                .strokeBorder(SettingsStyle.workspaceDivider)
                .allowsHitTesting(false)
        }
        .font(SettingsStyle.Typography.body)
        .onChange(of: model.remoteProfile.id) {
            query = ""
            previewedID = nil
            focusedRowID = nil
        }
    }

    private func matchingProfiles(bindings: [UUID?: [HarnessConfiguration]]) -> [SavedKeyProfile] {
        let search = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !search.isEmpty else { return model.profiles }
        return model.profiles.filter { profile in
            model.profileDisplayName(profile).localizedStandardContains(search)
                || (bindings[profile.id] ?? []).contains { $0.name.localizedStandardContains(search) }
        }
    }

    private func library(_ profiles: [SavedKeyProfile], selectedID: UUID?,
                         bindings: [UUID?: [HarnessConfiguration]]) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: SettingsStyle.Spacing.inline) {
                Text(tr("全部方案", "All profiles"))
                    .font(SettingsStyle.Typography.panelTitle)
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
                Button(action: onNewProfile) {
                    Image(systemName: "plus").frame(width: 20)
                }
                .buttonStyle(secondaryButton)
                .accessibilityLabel(tr("新建方案", "New profile"))
                .help(tr("新建方案", "New profile"))
            }
            .padding(.horizontal, SettingsStyle.Spacing.groups)
            .frame(height: 48)

            SettingsSearchField(colorMode: model.colorMode, prompt: tr("搜索方案或应用", "Search profiles or apps"), query: $query)
                .onExitCommand { query = "" }
                .padding(.horizontal, SettingsStyle.Spacing.groups)
                .padding(.bottom, SettingsStyle.Spacing.controls)
            Divider()
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 4) {
                        ForEach(profiles) { profile in
                            libraryRow(profile, selected: profile.id == selectedID, bindings: bindings[profile.id] ?? [])
                                .id(profile.id)
                                .onKeyPress(.upArrow) { browseLibrary(-1, in: profiles, using: proxy) }
                                .onKeyPress(.downArrow) { browseLibrary(1, in: profiles, using: proxy) }
                        }
                    }
                    .padding(SettingsStyle.Spacing.inline)
                }
                .onChange(of: selectedID, initial: true) { _, id in
                    if let id { proxy.scrollTo(id) }
                }
            }
        }
    }

    private func libraryRow(_ profile: SavedKeyProfile, selected: Bool, bindings: [HarnessConfiguration]) -> some View {
        let name = model.profileDisplayName(profile)
        let bindingSummary = bindings.isEmpty ? tr("未绑定应用", "No apps") : bindings.map(\.name).joined(separator: tr("、", ", "))
        let isDefault = profile.id == model.defaultProfileID
        let isActive = profile.id == model.selectedProfileID
        return Button {
            previewedID = profile.id
        } label: {
            HStack(spacing: SettingsStyle.Spacing.inline) {
                Image(systemName: bindings.isEmpty ? "keyboard" : "app")
                    .font(SettingsStyle.Typography.panelTitle)
                    .foregroundStyle(selected ? model.colorMode.tint : secondaryText)
                    .frame(width: 32, height: 32)
                    .background(SettingsStyle.buttonBackground, in: .rect(cornerRadius: SettingsStyle.controlRadius))
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 4) {
                    Text(name)
                        .font(SettingsStyle.Typography.body.weight(.medium))
                        .foregroundStyle(selected ? model.colorMode.tint : .primary)
                        .lineLimit(1)
                    Text(bindingSummary)
                        .font(SettingsStyle.Typography.caption)
                        .foregroundStyle(secondaryText)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
                if isActive {
                    Image(systemName: model.operationMode == .mapping ? "checkmark.circle.fill" : "pause.circle")
                        .foregroundStyle(model.operationMode == .mapping ? model.colorMode.tint : secondaryText)
                        .accessibilityLabel(model.operationMode == .mapping ? tr("当前生效", "Active") : tr("映射已暂停", "Paused"))
                }
                if isDefault {
                    Text(tr("默认", "Default"))
                        .font(SettingsStyle.Typography.caption)
                        .foregroundStyle(secondaryText)
                        .fixedSize()
                }
            }
            .padding(.horizontal, SettingsStyle.Spacing.inline)
            .frame(minHeight: 52)
        }
        .buttonStyle(ProfilePreviewButtonStyle(
            background: selected ? model.colorMode.selectionBackground : .clear,
            border: focusedRowID == profile.id ? model.colorMode.tint : .clear,
            radius: SettingsStyle.controlRadius
        ))
        .focused($focusedRowID, equals: profile.id)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .help("\(name) · \(bindingSummary)")
    }

    private func browseLibrary(_ offset: Int, in profiles: [SavedKeyProfile], using proxy: ScrollViewProxy) -> KeyPress.Result {
        guard let index = profiles.firstIndex(where: { $0.id == focusedRowID }) else { return .ignored }
        guard profiles.indices.contains(index + offset) else { return .handled }
        let id = profiles[index + offset].id
        proxy.scrollTo(id)
        previewedID = id
        focusedRowID = id
        return .handled
    }

    private func profileHeader(_ profile: SavedKeyProfile, iconHarness: HarnessConfiguration?) -> some View {
        let isDefault = profile.id == model.defaultProfileID
        let isActive = profile.id == model.selectedProfileID
        let isMapping = model.operationMode == .mapping
        return HStack(spacing: SettingsStyle.Spacing.groups) {
            profileIcon(iconHarness, size: 36)
                .frame(width: 48, height: 48)
                .accessibilityHidden(true)
            HStack(spacing: SettingsStyle.Spacing.inline) {
                Text(model.profileDisplayName(profile))
                    .font(SettingsStyle.Typography.dialogTitle)
                    .lineLimit(2)
                    .textSelection(.enabled)
                    .accessibilityAddTraits(.isHeader)
                if isDefault {
                    SettingsStatus(title: tr("默认", "Default"))
                        .fixedSize(horizontal: true, vertical: false)
                        .help(tr("前台应用没有绑定可用方案时，使用此方案。", "Used when the active app has no available profile."))
                }
                if isActive {
                    SettingsStatus(title: isMapping ? tr("当前生效", "Active") : tr("映射已暂停", "Paused"), color: isMapping ? model.colorMode.tint : SettingsStyle.warningColor)
                        .fixedSize(horizontal: true, vertical: false)
                }
            }
            Spacer(minLength: 0)
            Button(tr("编辑按键", "Edit buttons"), systemImage: "pencil") {
                model.activateProfile(profile.id)
                model.page = .mapping
            }
            .buttonStyle(SettingsActionButtonStyle(tint: model.colorMode.actionTint))
            .fixedSize()
        }
        .accessibilityElement(children: .contain)
    }

    /// Use the runtime mapping so that a global key only shows gestures
    /// the current remote can actually send.
    private func keyPreviewItems(profile: SavedKeyProfile) -> [KeyPreviewItem] {
        let remote = model.remoteProfile
        let effective = model.globalButtons.applying(to: profile.mapping, profile: remote)
        return remote.physicalInputs.filter { $0 != .options }.map { input in
            let assigned = remote.displayedTargets(for: input).compactMap { target -> (ButtonTrigger, String)? in
                if let action = remote.hardwareAction(for: target) { return (.long, action) }
                let value = effective[target.input, target.trigger]
                return value.action == .disabled ? nil : (remote.physicalTrigger(for: target), model.mappingTitle(value))
            }
            return KeyPreviewItem(id: input.rawValue, label: remote.mappingLabel(for: input), symbol: input.symbol,
                                  isGlobal: model.isGlobalInput(input), assigned: assigned)
        }
    }

    /// Read-only summary of regular and global buttons.
    /// Uses Grid so each row's height is driven by whichever cell is taller.
    private func keyPreview(_ profile: SavedKeyProfile) -> some View {
        let items = keyPreviewItems(profile: profile)
        let configured = items.filter { !$0.assigned.isEmpty }.count
        let half = (items.count + 1) / 2
        let left = Array(items.prefix(half))
        let right = Array(items.dropFirst(half))
        return SettingsPanel(spacing: SettingsStyle.Spacing.controls) {
            HStack(alignment: .firstTextBaseline, spacing: SettingsStyle.Spacing.controls) {
                HStack(spacing: SettingsStyle.Spacing.inline) {
                    Image(systemName: "keyboard")
                        .foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                    Text(tr("按键预览", "Button preview"))
                        .font(SettingsStyle.Typography.panelTitle)
                        .accessibilityAddTraits(.isHeader)
                }
                Text(tr("已设置 \(configured) / \(items.count) 个按键", "\(configured) of \(items.count) buttons mapped"))
                    .font(SettingsStyle.Typography.caption)
                    .foregroundStyle(secondaryText)
            }
            Grid(alignment: .topLeading, horizontalSpacing: 0, verticalSpacing: 0) {
                ForEach(0..<left.count, id: \.self) { i in
                    if i > 0 {
                        GridRow {
                            Rectangle()
                                .fill(SettingsStyle.workspaceDivider)
                                .frame(height: 0.5)
                                .gridCellColumns(3)
                        }
                    }
                    GridRow {
                        keyCell(left[i])
                        Rectangle()
                            .fill(SettingsStyle.workspaceDivider)
                            .frame(width: 0.5)
                        if i < right.count {
                            keyCell(right[i])
                        } else {
                            Color.clear
                        }
                    }
                }
            }
            .background(SettingsStyle.pageBackground,
                        in: .rect(cornerRadius: SettingsStyle.controlRadius))
            .overlay {
                RoundedRectangle(cornerRadius: SettingsStyle.controlRadius)
                    .strokeBorder(SettingsStyle.workspaceDivider)
                    .allowsHitTesting(false)
            }
        }
    }

    private func keyCell(_ item: KeyPreviewItem) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            ZStack(alignment: .topTrailing) {
                Label(item.label, systemImage: item.symbol)
                    .font(SettingsStyle.Typography.body.weight(.medium))
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if item.isGlobal {
                    Text(tr("全局", "Global"))
                        .font(SettingsStyle.Typography.small.weight(.medium))
                        .foregroundStyle(Color.accentColor)
                        .padding(.horizontal, 6).padding(.vertical, 2)
                        .background(model.colorMode.selectionBackground, in: Capsule())
                        .accessibilityHidden(true)
                }
            }
            if item.assigned.isEmpty {
                Text(tr("未设置", "Not set"))
                    .font(SettingsStyle.Typography.caption)
                    .foregroundStyle(secondaryText)
            } else {
                ForEach(item.assigned, id: \.0) { trigger, title in
                    HStack(spacing: 4) {
                        if item.assigned.count > 1 || trigger != .single {
                            Text(trigger.title)
                                .font(SettingsStyle.Typography.caption)
                                .foregroundStyle(secondaryText)
                                .frame(width: AppLanguage.isEnglish ? 46 : 24, alignment: .leading)
                        }
                        Text(title)
                            .font(SettingsStyle.Typography.caption)
                            .foregroundStyle(secondaryText)
                            .lineLimit(1)
                    }
                }
            }
        }
        .padding(.horizontal, SettingsStyle.Spacing.controls)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }

    private func profileDetails(_ profile: SavedKeyProfile, bindings: [HarnessConfiguration]) -> some View {
        let actions = profileActions(profile)

        return SettingsPanel(spacing: SettingsStyle.Spacing.controls) {
            profileHeader(profile, iconHarness: bindings.first)
            ViewThatFits(in: .horizontal) {
                HStack(spacing: SettingsStyle.Spacing.inline) {
                    profileBindings(bindings, scrollable: false)
                        .fixedSize(horizontal: true, vertical: false)
                    Spacer(minLength: 0)
                    actions
                }
                VStack(alignment: .leading, spacing: SettingsStyle.Spacing.controls) {
                    profileBindings(bindings, scrollable: true)
                    actions.frame(maxWidth: .infinity, alignment: .trailing)
                }
            }
        }
    }

    private func profileBindings(_ bindings: [HarnessConfiguration], scrollable: Bool) -> some View {
        let icons = HStack(spacing: SettingsStyle.Spacing.inline) {
            ForEach(bindings) { harness in
                let label = harness.isEnabled ? harness.name : tr("\(harness.name)（已停用）", "\(harness.name) (disabled)")
                ZStack(alignment: .bottomTrailing) {
                    profileIcon(harness, size: 24)
                        .frame(width: 28, height: 28)
                        .opacity(harness.isEnabled ? 1 : 0.65)
                    if !harness.isEnabled {
                        Image(systemName: "pause.circle.fill")
                            .font(SettingsStyle.Typography.small)
                            .foregroundStyle(secondaryText)
                            .background(SettingsStyle.pageBackground, in: Circle())
                    }
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(label)
                .help(label)
            }
        }

        return HStack(spacing: SettingsStyle.Spacing.inline) {
            Label(tr("绑定应用", "Linked apps"), systemImage: "link")
                .font(SettingsStyle.Typography.body.weight(.semibold))
                .accessibilityAddTraits(.isHeader)
                .fixedSize()
            if bindings.isEmpty {
                Text(tr("未绑定应用", "No apps"))
                    .foregroundStyle(secondaryText)
                    .fixedSize()
            } else if scrollable {
                ScrollView(.horizontal) { icons }
                    .scrollBounceBehavior(.basedOnSize)
                    .frame(height: 28)
            } else {
                icons
            }
        }
    }

    private func profileActions(_ profile: SavedKeyProfile) -> some View {
        HStack(spacing: SettingsStyle.Spacing.inline) {
            if profile.id != model.defaultProfileID {
                Button(tr("设为默认", "Set as default")) { model.setDefaultProfile(profile.id) }
            }
            Button(tr("复制方案", "Duplicate")) { onDuplicate(profile.id) }
            if model.canRenameProfile(profile.id) { Button(tr("重命名", "Rename")) { onRename(profile.id) } }
            if model.canDeleteProfile(profile.id) {
                Button(tr("删除方案", "Delete profile"), role: .destructive) {
                    model.requestDeletion(.profile(profile.id, remoteID: model.remoteProfile.id))
                }
            }
            Button(tr("管理绑定", "Manage bindings")) { model.page = .harness }
        }
        .buttonStyle(secondaryButton)
        .fixedSize()
    }

    private func profileIcon(_ harness: HarnessConfiguration?, size: CGFloat) -> some View {
        Group {
            if let url = harness?.installedApplicationURL {
                Image(nsImage: NSWorkspace.shared.icon(forFile: url.path))
                    .resizable()
                    .scaledToFit()
                    .frame(width: size, height: size)
            } else if harness != nil {
                HarnessIcon(size: size * 0.76)
                    .foregroundStyle(model.colorMode.tint)
            } else {
                Image(systemName: "keyboard")
                    .font(.system(size: size * 0.68))
                    .foregroundStyle(model.colorMode.tint)
            }
        }
        .accessibilityHidden(true)
    }
}

private struct KeyPreviewItem: Identifiable {
    let id: String
    let label: String
    let symbol: String
    let isGlobal: Bool
    let assigned: [(ButtonTrigger, String)]
}

private struct ProfilePreviewButtonStyle: ButtonStyle {
    let background: Color
    let border: Color
    let radius: CGFloat

    func makeBody(configuration: Configuration) -> some View {
        Surface(configuration: configuration, background: background, border: border, radius: radius)
    }

    private struct Surface: View {
        let configuration: ButtonStyleConfiguration
        let background: Color
        let border: Color
        let radius: CGFloat
        @State private var hovered = false

        var body: some View {
            let shape = RoundedRectangle(cornerRadius: radius)
            configuration.label
                .background(background, in: shape)
                .overlay {
                    shape.fill(Color.primary.opacity(configuration.isPressed ? 0.10 : hovered ? 0.055 : 0))
                        .overlay { shape.strokeBorder(border) }
                        .allowsHitTesting(false)
                }
                .contentShape(shape)
                .onHover { hovered = $0 }
        }
    }
}
