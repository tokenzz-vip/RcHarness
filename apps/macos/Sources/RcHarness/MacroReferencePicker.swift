import SwiftUI

/// Filtering is local UI state; a reference changes only when an action is chosen.
@MainActor
struct MacroReferencePicker: View {
    @Binding var referenceID: String?
    @Binding var tagIDs: Set<String>
    @ObservedObject var model: RemoteDashboardModel
    var parentMacroID: UUID? = nil

    var matchingMacros: [SavedMacro] {
        let tags = tagIDs
        return tags.isEmpty ? model.macros : model.macros.filter { !$0.tagIDs.isDisjoint(with: tags) }
    }

    var selectedMacro: SavedMacro? {
        model.macro(for: referenceID)
    }

    var selectedOutsideFilter: SavedMacro? {
        selectedMacro.flatMap { tagIDs.isEmpty || !$0.tagIDs.isDisjoint(with: tagIDs) ? nil : $0 }
    }

    private var selectionTitle: String {
        selectedMacro?.displayName ?? ((referenceID ?? "").isEmpty ? tr("选择组合动作", "Choose macro") : tr("已删除的组合动作", "Deleted macro"))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.controls) {
            MappingEditorField(tr("筛选标签", "Filter by tag")) {
                MacroTagFilter(selection: $tagIDs, tags: model.macroTags)
            }
            MappingEditorField(tr("组合动作", "Macros")) {
                SettingsSelectionPopover(title: selectionTitle, accessibilityLabel: tr("组合动作", "Macros"),
                    identifier: "macro-reference-picker") { height, dismiss in
                    MacroReferenceMenu(referenceID: $referenceID, tagIDs: tagIDs, model: model,
                        parentMacroID: parentMacroID, maximumHeight: height, dismiss: dismiss)
                }
            }
            if matchingMacros.isEmpty {
                Text(tr("这些标签下没有组合动作，请切换标签。", "No macros match these tags. Try another tag."))
                    .font(.caption).foregroundStyle(.secondary)
            }
            if selectedOutsideFilter != nil {
                Text(tr("当前已选动作不在这些标签下，现有绑定保持不变。", "The selected macro is outside this filter. Its binding is unchanged."))
                    .font(.caption).foregroundStyle(.secondary)
            }
            if let referenceID, !referenceID.isEmpty, selectedMacro == nil {
                Text(tr("引用的组合动作已删除，请重新选择。", "The linked macro was deleted. Choose another."))
                    .font(.caption).foregroundStyle(SettingsStyle.errorColor)
            }
        }
        .font(SettingsStyle.Typography.body)
        .onChange(of: model.customMacroTags.map(\.id)) { _, _ in
            tagIDs.formIntersection(model.macroTags.map(\.id))
        }
    }
}

@MainActor
private struct MacroReferenceMenu: View {
    @Binding var referenceID: String?
    let tagIDs: Set<String>
    @ObservedObject var model: RemoteDashboardModel
    let parentMacroID: UUID?
    let maximumHeight: CGFloat
    let dismiss: () -> Void

    private var selectedOutsideFilter: SavedMacro? {
        guard !tagIDs.isEmpty, let referenceID else { return nil }
        return model.macros.first { $0.id.uuidString == referenceID && $0.tagIDs.isDisjoint(with: tagIDs) }
    }

    private var hasDeletedReference: Bool {
        guard let referenceID, !referenceID.isEmpty else { return false }
        return model.macro(for: referenceID) == nil
    }

    var body: some View {
        let matches = tagIDs.isEmpty ? model.macros : model.macros.filter { !$0.tagIDs.isDisjoint(with: tagIDs) }
        let outside = selectedOutsideFilter
        let deleted = hasDeletedReference
        let count = matches.count + (outside == nil ? 0 : 1) + (deleted ? 1 : 0)
        let listHeight = min(maximumHeight - 45, CGFloat(max(1, count)) * 28)
        VStack(spacing: 0) {
            SettingsSelectionRow(title: tr("选择组合动作", "Choose macro"), selected: (referenceID ?? "").isEmpty) {
                referenceID = ""
                dismiss()
            }
            Divider().padding(.horizontal, SettingsStyle.Spacing.inline).padding(.vertical, 4)
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 0) {
                        if let macro = outside { option(macro, suffix: tr("（当前已选）", " (selected)")) }
                        if deleted {
                            SettingsSelectionRow(title: tr("已删除的组合动作", "Deleted macro"), selected: true, action: {})
                                .disabled(true)
                        }
                        ForEach(matches) { macro in option(macro) }
                        if count == 0 {
                            Text(tr("没有匹配的组合动作", "No matching macros"))
                                .font(.system(size: 12)).foregroundStyle(.secondary)
                                .frame(maxWidth: .infinity, minHeight: 28, alignment: .leading)
                                .padding(.horizontal, SettingsStyle.Spacing.inline)
                        }
                    }
                }
                .frame(height: max(28, listHeight))
                .onAppear { if let referenceID { proxy.scrollTo(referenceID, anchor: .center) } }
            }
        }
        .padding(4)
    }

    private func option(_ macro: SavedMacro, suffix: String = "") -> some View {
        let createsCycle = parentMacroID.map { !model.canNestMacro(macro.id, in: $0) } ?? false
        return SettingsSelectionRow(title: macro.displayName + suffix + (createsCycle ? tr("（循环引用）", " (cycle)") : ""),
                                    selected: referenceID == macro.id.uuidString) {
            guard model.macro(for: macro.id.uuidString) != nil,
                  parentMacroID.map({ model.canNestMacro(macro.id, in: $0) }) ?? true else { return }
            referenceID = macro.id.uuidString
            dismiss()
        }
        .disabled(createsCycle)
        .id(macro.id.uuidString)
    }
}
