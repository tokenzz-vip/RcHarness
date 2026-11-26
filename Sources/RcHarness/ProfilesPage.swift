import AppKit
import SwiftUI

@MainActor
struct ProfilesPage: View {
    @ObservedObject var model: RemoteDashboardModel
    let onRename: (UUID) -> Void
    let onNewProfile: () -> Void
    let onDuplicate: (UUID) -> Void

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @FocusState private var searchFocused: Bool
    @FocusState private var focusedRowID: UUID?
    @State private var query = ""
    @State private var previewedID: UUID?

    private let libraryWidth: CGFloat = 252
    private let secondaryText = Color.primary.opacity(0.78)

    private var secondaryButton: SettingsActionButtonStyle {
        SettingsActionButtonStyle(tint: model.colorMode.actionTint, prominent: false)
    }

    var body: some View {
        let bindings = Dictionary(grouping: model.harnesses, by: \.profileID)
        let profiles = matchingProfiles(bindings: bindings)
        let index = profiles.firstIndex { $0.id == previewedID }
            ?? profiles.firstIndex { $0.id == model.selectedProfileID }
            ?? profiles.startIndex
        let selectedID = profiles.indices.contains(index) ? profiles[index].id : nil

        HStack(spacing: 0) {
            library(profiles, selectedID: selectedID, bindings: bindings)
                .frame(width: libraryWidth)
                .frame(maxHeight: .infinity)
                .background(SettingsStyle.subtle)
                .background(SettingsStyle.pageBackground)
            SettingsStyle.workspaceDivider.frame(width: 1)
                .accessibilityHidden(true)
            if let selectedID {
                ScrollView {
                    VStack(spacing: SettingsStyle.Spacing.groups) {
                        preview(profiles, at: index, bindings: bindings)
                        details(profiles[index], bindings: bindings[selectedID] ?? [])
                    }
                    .frame(maxWidth: 880)
                    .padding(SettingsStyle.Spacing.groups)
                    .frame(maxWidth: .infinity)
                }
            } else {
                SettingsEmpty(symbol: "magnifyingglass", title: "没有匹配的方案",
                              detail: "试试其他方案名称或绑定应用名称。")
                    .padding(SettingsStyle.Spacing.groups)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(SettingsStyle.panelBackground)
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
                Text("全部方案")
                    .font(SettingsStyle.Typography.panelTitle)
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
                Button(action: onNewProfile) {
                    Image(systemName: "plus").frame(width: 20)
                }
                .buttonStyle(secondaryButton)
                .accessibilityLabel("新建方案")
                .help("新建方案")
            }
            .padding(.horizontal, SettingsStyle.Spacing.groups)
            .frame(height: 48)

            searchField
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

    private var searchField: some View {
        HStack(spacing: SettingsStyle.Spacing.inline) {
            Image(systemName: "magnifyingglass")
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            TextField("搜索方案或应用", text: $query)
                .textFieldStyle(.plain)
                .focused($searchFocused)
            if !query.isEmpty {
                Button {
                    query = ""
                    searchFocused = true
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(secondaryText)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("清除搜索")
                .help("清除搜索")
            }
        }
        .padding(.horizontal, SettingsStyle.Spacing.inline)
        .frame(height: 30)
        .background(SettingsStyle.buttonBackground, in: .rect(cornerRadius: SettingsStyle.controlRadius))
        .overlay {
            RoundedRectangle(cornerRadius: SettingsStyle.controlRadius)
                .strokeBorder(searchFocused ? model.colorMode.tint : .clear)
                .allowsHitTesting(false)
        }
        .onExitCommand {
            if !query.isEmpty { query = "" }
        }
    }

    private func libraryRow(_ profile: SavedKeyProfile, selected: Bool, bindings: [HarnessConfiguration]) -> some View {
        let name = model.profileDisplayName(profile)
        let bindingSummary = bindings.isEmpty ? "未绑定应用" : bindings.map(\.name).joined(separator: "、")
        let isDefault = profile.id == SavedKeyProfile.defaultID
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
                        .accessibilityLabel(model.operationMode == .mapping ? "当前生效" : "映射已暂停")
                }
                if isDefault {
                    Text("默认")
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

    private func preview(_ profiles: [SavedKeyProfile], at index: Int,
                         bindings: [UUID?: [HarnessConfiguration]]) -> some View {
        let neighbors = max(profiles.startIndex, index - 1)...min(profiles.index(before: profiles.endIndex), index + 1)
        return VStack(spacing: SettingsStyle.Spacing.controls) {
            ZStack {
                ForEach(profiles[neighbors]) { profile in
                    let position = profiles.firstIndex { $0.id == profile.id } ?? index
                    let distance = position - index
                    previewCard(profile, binding: bindings[profile.id]?.first, selected: distance == 0)
                        .onKeyPress(.leftArrow) { browsePreview(-1, at: index, in: profiles) }
                        .onKeyPress(.rightArrow) { browsePreview(1, at: index, in: profiles) }
                        .scaleEffect(distance == 0 ? 1 : 0.80)
                        .rotationEffect(.degrees(reduceMotion ? 0 : Double(distance) * 7))
                        .offset(x: CGFloat(distance) * 134)
                        .zIndex(distance == 0 ? 1 : 0)
                        .transition(.opacity)
                }
            }
            .frame(maxWidth: .infinity)
            .frame(height: 176)
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.24), value: profiles[index].id)

            HStack(spacing: SettingsStyle.Spacing.controls) {
                previewStep(-1, at: index, in: profiles)
                Text("\(index + 1) / \(profiles.count)")
                    .font(SettingsStyle.Typography.body.monospacedDigit())
                    .foregroundStyle(secondaryText)
                    .frame(minWidth: 56)
                    .accessibilityLabel("第 \(index + 1) 个方案，共 \(profiles.count) 个")
                previewStep(1, at: index, in: profiles)
            }
        }
        .padding(.vertical, SettingsStyle.Spacing.groups)
        .background(model.colorMode.selectionBackground.opacity(0.52),
                    in: .rect(cornerRadius: SettingsStyle.panelRadius))
        .overlay {
            RoundedRectangle(cornerRadius: SettingsStyle.panelRadius)
                .strokeBorder(SettingsStyle.workspaceDivider)
                .allowsHitTesting(false)
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("方案预览")
    }

    private func previewCard(_ profile: SavedKeyProfile, binding: HarnessConfiguration?, selected: Bool) -> some View {
        let name = model.profileDisplayName(profile)
        return Button {
            previewedID = profile.id
        } label: {
            VStack(spacing: SettingsStyle.Spacing.controls) {
                profileIcon(binding, size: 44)
                    .frame(width: 60, height: 60)
                    .background(model.colorMode.selectionBackground, in: .rect(cornerRadius: SettingsStyle.panelRadius))
                Text(name)
                    .font(SettingsStyle.Typography.panelTitle)
                    .lineLimit(2, reservesSpace: true)
                    .multilineTextAlignment(.center)
            }
            .padding(.horizontal, SettingsStyle.Spacing.controls)
            .frame(width: 156, height: 156)
        }
        .buttonStyle(ProfilePreviewButtonStyle(
            background: SettingsStyle.pageBackground,
            border: selected ? model.colorMode.tint.opacity(0.75) : SettingsStyle.workspaceDivider,
            radius: SettingsStyle.panelRadius
        ))
        .compositingGroup()
        .shadow(color: .black.opacity(selected ? 0.12 : 0.05), radius: 8, y: 4)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .help(name)
    }

    private func previewStep(_ offset: Int, at index: Int, in profiles: [SavedKeyProfile]) -> some View {
        let title = offset < 0 ? "上一个方案" : "下一个方案"
        return Button {
            _ = browsePreview(offset, at: index, in: profiles)
        } label: {
            Image(systemName: offset < 0 ? "chevron.left" : "chevron.right")
                .frame(minWidth: 18, minHeight: 18)
        }
        .buttonStyle(secondaryButton)
        .onKeyPress(.leftArrow) { browsePreview(-1, at: index, in: profiles) }
        .onKeyPress(.rightArrow) { browsePreview(1, at: index, in: profiles) }
        .disabled(!profiles.indices.contains(index + offset))
        .accessibilityLabel(title)
        .help(title)
    }

    private func browsePreview(_ offset: Int, at index: Int, in profiles: [SavedKeyProfile]) -> KeyPress.Result {
        guard profiles.indices.contains(index + offset) else { return .handled }
        previewedID = profiles[index + offset].id
        return .handled
    }

    private func details(_ profile: SavedKeyProfile, bindings: [HarnessConfiguration]) -> some View {
        let isDefault = profile.id == SavedKeyProfile.defaultID
        let isActive = profile.id == model.selectedProfileID
        let isMapping = model.operationMode == .mapping

        return SettingsPanel {
            HStack(alignment: .top, spacing: SettingsStyle.Spacing.controls) {
                Text(model.profileDisplayName(profile))
                    .font(SettingsStyle.Typography.dialogTitle)
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
                if isDefault { SettingsStatus(title: "默认", color: model.colorMode.tint) }
                if isActive {
                    SettingsStatus(title: isMapping ? "当前生效" : "映射已暂停", color: secondaryText)
                }
            }
            Divider()
            HStack(spacing: SettingsStyle.Spacing.controls) {
                Label("绑定应用", systemImage: "link")
                    .font(SettingsStyle.Typography.body.weight(.semibold))
                    .accessibilityAddTraits(.isHeader)
                    .fixedSize()
                if bindings.isEmpty {
                    Text("未绑定应用")
                        .foregroundStyle(secondaryText)
                } else if bindings.count == 1, let harness = bindings.first {
                    Text(harness.name)
                        .foregroundStyle(secondaryText)
                        .fixedSize(horizontal: false, vertical: true)
                    if !harness.isEnabled { SettingsStatus(title: "已停用", color: secondaryText) }
                }
                Spacer(minLength: 0)
                Button("管理绑定") { model.page = .harness }
                    .buttonStyle(secondaryButton)
                    .fixedSize()
            }
            if bindings.count > 1 {
                VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
                    ForEach(bindings) { harness in
                        HStack(spacing: SettingsStyle.Spacing.inline) {
                            profileIcon(harness, size: 22)
                                .frame(width: 24, height: 24)
                            Text(harness.name)
                            Spacer(minLength: 0)
                            if !harness.isEnabled { SettingsStatus(title: "已停用", color: secondaryText) }
                        }
                    }
                }
            }
            if isDefault {
                Text("前台应用未匹配 Harness 时使用此方案。")
                    .font(SettingsStyle.Typography.caption)
                    .foregroundStyle(secondaryText)
            }
            Divider()
            HStack(spacing: SettingsStyle.Spacing.controls) {
                Button("复制方案") { onDuplicate(profile.id) }
                if !isDefault { Button("重命名…") { onRename(profile.id) } }
                if model.canDeleteProfile(profile.id) {
                    Button("删除方案…", role: .destructive) {
                        model.requestDeletion(.profile(profile.id, remoteID: model.remoteProfile.id))
                    }
                }
                Spacer(minLength: SettingsStyle.Spacing.inline)
                Button("编辑按键", systemImage: "pencil") {
                    model.activateProfile(profile.id)
                    model.page = .mapping
                }
                .buttonStyle(SettingsActionButtonStyle(tint: model.colorMode.actionTint))
            }
            .buttonStyle(secondaryButton)
        }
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
