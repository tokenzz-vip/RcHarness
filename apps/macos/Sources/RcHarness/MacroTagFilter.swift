import SwiftUI

@MainActor
struct MacroTagFilter: View {
    @Binding var selection: Set<String>
    var tags: [MacroTag] = MacroTag.all
    var isAssignment = false

    private var names: [String] {
        tags.filter { selection.contains($0.id) }.map(\.displayName)
    }

    private var emptyTitle: String { isAssignment ? tr("选择标签", "Choose tags") : tr("全部标签", "All tags") }

    var body: some View {
        SettingsSelectionPopover(title: emptyTitle, accessibilityLabel: isAssignment ? tr("选择动作标签", "Choose macro tags") : tr("按标签筛选组合动作", "Filter macros by tag"),
            identifier: isAssignment ? "macro-tag-assignment" : "macro-tag-filter",
            accessibilityValue: names.isEmpty ? (isAssignment ? tr("无标签", "Untagged") : emptyTitle) : names.joined(separator: "、"),
            accessibilityHelp: tr("可选择多个标签，再次点击可取消", "Select multiple tags. Click again to deselect."),
            label: { MacroTagSelectionLabel(names: names, emptyTitle: emptyTitle) }) { height, _ in
            MacroTagFilterMenu(selection: $selection, tags: tags, showsAll: !isAssignment, maximumHeight: height)
        }
    }
}

@MainActor
private struct MacroTagSelectionLabel: View {
    let names: [String]
    let emptyTitle: String

    var body: some View {
        if names.isEmpty {
            Text(emptyTitle)
        } else {
            ViewThatFits(in: .horizontal) {
                ForEach((1...min(names.count, 12)).reversed(), id: \.self) { count in
                    HStack(spacing: 4) {
                        ForEach(names.prefix(count), id: \.self) { name in
                            tag(name)
                        }
                        if count < names.count { tag("+\(names.count - count)") }
                    }
                    .fixedSize()
                }
                tag("+\(names.count)")
            }
        }
    }

    private func tag(_ title: String) -> some View {
        Text(title)
            .padding(.horizontal, 6)
            .frame(height: 20)
            .background(Color.primary.opacity(0.045), in: RoundedRectangle(cornerRadius: 4))
            .overlay {
                RoundedRectangle(cornerRadius: 4)
                    .strokeBorder(Color.primary.opacity(0.12))
            }
    }
}

@MainActor
struct MacroTagFilterMenu: View {
    @Binding var selection: Set<String>
    let tags: [MacroTag]
    let showsAll: Bool
    var maximumHeight: CGFloat = 320

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 0) {
                if showsAll {
                    row(tr("全部标签", "All tags"), selected: selection.isEmpty) { selection.removeAll() }
                    Divider().padding(.horizontal, SettingsStyle.Spacing.inline).padding(.vertical, 4)
                }
                ForEach(tags) { tag in
                    row(tag.displayName, selected: selection.contains(tag.id)) {
                        if selection.contains(tag.id) { selection.remove(tag.id) }
                        else { selection.insert(tag.id) }
                    }
                }
            }
            .padding(4)
        }
        .frame(height: min(maximumHeight, CGFloat(tags.count) * 28 + (showsAll ? 45 : 8)))
    }

    private func row(_ title: String, selected: Bool, action: @escaping () -> Void) -> some View {
        SettingsSelectionRow(title: title, selected: selected, action: action)
    }
}
