import SwiftUI

@MainActor
struct MacroTagManagementSheet: View {
    private enum Page {
        case catalog
        case edit(MacroTag?)
        case delete(MacroTag)
    }

    @ObservedObject var model: RemoteDashboardModel
    @Environment(\.dismiss) private var dismiss
    @FocusState private var nameFocused: Bool
    @State private var page: Page = .catalog
    @State private var draft = ""
    @State private var message: String?

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.groups) {
            switch page {
            case .catalog:
                catalog
            case .edit(let tag):
                edit(tag)
            case .delete(let tag):
                confirmDeletion(tag)
            }
        }
        .font(SettingsStyle.Typography.body)
        .padding(SettingsStyle.pagePadding)
        .frame(width: 440)
    }

    private var catalog: some View {
        Group {
            Text(tr("管理标签", "Manage tags")).font(SettingsStyle.Typography.dialogTitle)
            VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
                HStack(spacing: SettingsStyle.Spacing.inline) {
                    Text(tr("内置标签", "Built-in tags")).font(SettingsStyle.Typography.panelTitle)
                    Label(tr("只读", "Read-only"), systemImage: "lock")
                        .font(SettingsStyle.Typography.caption)
                        .foregroundStyle(.secondary)
                }
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 94), alignment: .leading)],
                          alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
                    ForEach(MacroTag.all) { tag in
                        Text(tag.displayName)
                            .padding(.horizontal, 8).padding(.vertical, 4)
                            .background(SettingsStyle.subtle, in: RoundedRectangle(cornerRadius: 4))
                    }
                }
            }
            Divider()
            HStack {
                Text(tr("自定义标签", "Custom tags")).font(SettingsStyle.Typography.panelTitle)
                Spacer()
                Button { startEditing(nil) } label: { Label(tr("新建标签", "New tag"), systemImage: "plus") }
            }
            if model.customMacroTags.isEmpty {
                Text(tr("暂无自定义标签", "No custom tags")).foregroundStyle(.secondary)
                    .padding(.vertical, SettingsStyle.Spacing.inline)
            } else {
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(model.customMacroTags) { tag in
                            customTagRow(tag)
                            if tag.id != model.customMacroTags.last?.id { Divider() }
                        }
                    }
                    .padding(.trailing, SettingsStyle.Spacing.inline)
                }
                .frame(height: min(240, CGFloat(model.customMacroTags.count) * 34))
            }
            HStack {
                Spacer()
                Button(tr("完成", "Done")) { dismiss() }.keyboardShortcut(.defaultAction)
            }
        }
    }

    private func customTagRow(_ tag: MacroTag) -> some View {
        HStack(spacing: SettingsStyle.Spacing.inline) {
            Text(tag.displayName).lineLimit(1).help(tag.name)
            Spacer(minLength: 4)
            Button(tr("改名", "Rename")) { startEditing(tag) }.accessibilityLabel(tr("修改「\(tag.name)」名称", "Rename “\(tag.name)”"))
            Button(tr("删除", "Delete"), role: .destructive) {
                page = .delete(tag)
                message = nil
            }
            .accessibilityLabel(tr("删除「\(tag.name)」", "Delete “\(tag.name)”"))
        }
        .controlSize(.small)
        .frame(height: 33)
    }

    private func startEditing(_ tag: MacroTag?) {
        draft = tag?.name ?? ""
        message = nil
        page = .edit(tag)
    }

    private func edit(_ tag: MacroTag?) -> some View {
        Group {
            Text(tag == nil ? tr("新建标签", "New tag") : tr("修改标签名称", "Rename tag")).font(SettingsStyle.Typography.dialogTitle)
            VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
                Text(tr("标签名称", "Tag name"))
                TextField(tr("标签名称", "Tag name"), text: $draft)
                    .labelsHidden()
                    .textFieldStyle(.roundedBorder)
                    .focused($nameFocused)
                    .onAppear { nameFocused = true }
                    .onChange(of: draft) { _, _ in message = nil }
                errorMessage
            }
            HStack {
                Spacer()
                Button(tr("取消", "Cancel")) { page = .catalog }.keyboardShortcut(.cancelAction)
                Button(tr("保存", "Save")) {
                    do {
                        try model.saveCustomMacroTag(name: draft, id: tag?.id)
                        page = .catalog
                    } catch {
                        message = error.localizedDescription
                        nameFocused = true
                    }
                }
                .keyboardShortcut(.defaultAction)
            }
        }
    }

    private func confirmDeletion(_ tag: MacroTag) -> some View {
        let count = model.macros.count { $0.tagIDs.contains(tag.id) }
        return Group {
            Text(tr("删除「\(tag.name)」？", "Delete “\(tag.name)”?"))
                .font(SettingsStyle.Typography.dialogTitle)
                .lineLimit(2)
                .help(tag.name)
            Text(count > 0 ? tr("将从 \(count) 个组合动作中移除此标签，动作及按键绑定会保留。", "This removes the tag from \(count) \(count == 1 ? "macro" : "macros"). All macros and button bindings will remain.") : tr("目前没有组合动作使用此标签。", "No macros use this tag."))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            errorMessage
            HStack {
                Spacer()
                Button(tr("取消", "Cancel")) { page = .catalog }.keyboardShortcut(.cancelAction)
                Button(tr("删除标签", "Delete tag"), role: .destructive) {
                    do {
                        try model.deleteCustomMacroTag(tag.id)
                        page = .catalog
                    } catch {
                        message = error.localizedDescription
                    }
                }
            }
        }
    }

    @ViewBuilder private var errorMessage: some View {
        if let message {
            Text(message).foregroundStyle(SettingsStyle.errorColor).fixedSize(horizontal: false, vertical: true)
        }
    }
}
