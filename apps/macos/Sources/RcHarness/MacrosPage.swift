import SwiftUI

struct MacrosPage: View {
    private enum ScrollTarget: Hashable {
        case step(UUID)
        case addStep
    }

    @ObservedObject var model: RemoteDashboardModel
    @Binding var actionFilter: ActionFilter
    @State private var selectedMacroID: UUID?
    @State private var macroNameDraft: String
    @State private var query = ""
    @State private var selectedTagIDs: Set<String> = []
    @State private var showsTagManager = false
    @State private var stepScrollTarget: ScrollTarget?
    @State private var followsStepFooter = false
    @State private var keyboardShortcut: Binding<RecordedShortcut?>?

    private var hasPendingEdit: Bool {
        guard let macro = model.macros.first(where: { $0.id == selectedMacroID }) else { return false }
        return keyboardShortcut != nil || macroNameDraft.trimmingCharacters(in: .whitespacesAndNewlines) != macro.name
    }

    private var visibleMacros: [SavedMacro] {
        let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
        return model.macros.filter { macro in
            (selectedTagIDs.isEmpty || !macro.tagIDs.isDisjoint(with: selectedTagIDs)) &&
                (term.isEmpty || macro.name.localizedStandardContains(term))
        }
    }

    init(model: RemoteDashboardModel, actionFilter: Binding<ActionFilter>) {
        self.model = model
        _actionFilter = actionFilter
        _selectedMacroID = State(initialValue: model.macros.first?.id)
        _macroNameDraft = State(initialValue: model.macros.first?.name ?? "")
    }

    var body: some View {
        SettingsWorkspace {
            macroList
        } detail: {
            Group {
                if let index = model.macros.firstIndex(where: { $0.id == selectedMacroID }) {
                    editor(index).id(model.macros[index].id)
                } else {
                    SettingsEmpty(symbol: SettingsPage.macros.symbol, title: "选择一个组合动作", detail: "选择后可编辑执行步骤和遥控器绑定。")
                }
            }
            .padding(SettingsStyle.pagePadding)
        }
        .onChange(of: selectedMacroID) { _, id in
            keyboardShortcut = nil
            stepScrollTarget = nil
            followsStepFooter = false
            macroNameDraft = model.macros.first(where: { $0.id == id })?.name ?? ""
        }
        .onChange(of: model.macros.map(\.id)) { _, ids in
            if !ids.contains(where: { $0 == selectedMacroID }) {
                selectedMacroID = visibleMacros.first?.id
            }
        }
        .onChange(of: query) { _, _ in
            if !visibleMacros.contains(where: { $0.id == selectedMacroID }) {
                selectedMacroID = visibleMacros.first?.id
            }
        }
        .onChange(of: selectedTagIDs) { _, _ in
            if !visibleMacros.contains(where: { $0.id == selectedMacroID }) {
                selectedMacroID = visibleMacros.first?.id
            }
        }
        .onChange(of: model.customMacroTags.map(\.id)) { _, _ in
            selectedTagIDs.formIntersection(model.macroTags.map(\.id))
        }
        .sheet(isPresented: $showsTagManager) {
            MacroTagManagementSheet(model: model)
        }
        .modifier(ShortcutKeyboardOverlay(shortcut: $keyboardShortcut, colorMode: model.colorMode))
        // Menu commands can replace this page without going through the sidebar.
        .onChange(of: hasPendingEdit, initial: true) { _, pending in model.hasPendingMacroEdit = pending }
        .onDisappear { model.hasPendingMacroEdit = false }
    }

    private var macroList: some View {
        let macros = visibleMacros
        let tags = model.macroTags
        return VStack(spacing: 0) {
            SettingsLibraryHeader(title: "组合动作") {
                Button("管理标签", systemImage: "tag") { showsTagManager = true }
                    .labelStyle(.iconOnly)
                    .buttonStyle(SettingsActionButtonStyle(tint: model.colorMode.actionTint, prominent: false))
                    .help("管理标签")
                Button("新建组合动作", systemImage: "plus") { addMacro() }
                    .labelStyle(.iconOnly)
                    .buttonStyle(SettingsActionButtonStyle(tint: model.colorMode.actionTint, prominent: false))
                    .help("新建组合动作")
            }
            VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
                SettingsSearchField(colorMode: model.colorMode, prompt: "搜索组合动作", query: $query)
                tagFilterPicker
            }
            .padding(.horizontal, SettingsStyle.Spacing.groups)
            .padding(.bottom, SettingsStyle.Spacing.controls)
            Divider()
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 4) {
                        if model.macros.isEmpty {
                            SettingsEmpty(symbol: SettingsPage.macros.symbol, title: "还没有组合动作", detail: "把多个本机操作连成一次顺手的按键。")
                            Button { addMacro() } label: {
                                Text("创建第一个组合动作").frame(maxWidth: .infinity)
                            }
                            .buttonStyle(SettingsActionButtonStyle(tint: model.colorMode.actionTint))
                        } else if macros.isEmpty {
                            SettingsEmpty(symbol: "magnifyingglass", title: "没有匹配的组合动作", detail: "试试其他名称或标签。")
                            Button("显示全部动作") {
                                query = ""
                                selectedTagIDs.removeAll()
                            }
                            .buttonStyle(.link)
                        }
                        ForEach(macros) { macro in
                            let summary = tags.filter { macro.tagIDs.contains($0.id) }.map(\.name).joined(separator: " · ")
                            Button { selectedMacroID = macro.id } label: {
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(macro.name)
                                        .font(SettingsStyle.Typography.listTitle)
                                        .lineLimit(1)
                                        .help(macro.name)
                                    Text(summary.isEmpty ? "\(macro.steps.count) 个步骤" : "\(macro.steps.count) 个步骤 · \(summary)")
                                        .font(SettingsStyle.Typography.caption)
                                        .foregroundStyle(SettingsStyle.secondaryText)
                                        .lineLimit(1)
                                        .help(summary)
                                }
                                .padding(.horizontal, SettingsStyle.controlPadding)
                                .frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
                                .contentShape(RoundedRectangle(cornerRadius: SettingsStyle.controlRadius))
                            }
                            .buttonStyle(SettingsSidebarRowStyle(selected: selectedMacroID == macro.id, colorMode: model.colorMode))
                            .accessibilityAddTraits(selectedMacroID == macro.id ? .isSelected : [])
                            .id(macro.id)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(SettingsStyle.Spacing.inline)
                }
                .onChange(of: selectedMacroID) { _, id in
                    if let id { proxy.scrollTo(id) }
                }
            }
        }
        .frame(maxHeight: .infinity, alignment: .top)
    }

    private func addMacro() {
        query = ""
        selectedMacroID = model.addMacro(tagIDs: selectedTagIDs.isEmpty ? [MacroTag.general.id] : selectedTagIDs)
    }

    private var tagFilterPicker: some View {
        MacroTagFilter(selection: $selectedTagIDs, tags: model.macroTags)
    }

    private func tagEditor(_ macro: SavedMacro) -> some View {
        HStack(spacing: SettingsStyle.Spacing.inline) {
            Text("标签").font(SettingsStyle.Typography.body.weight(.semibold))
            MacroTagFilter(selection: Binding(
                get: { model.macros.first(where: { $0.id == macro.id })?.tagIDs ?? [] },
                set: { model.updateMacroTags($0, for: macro.id) }
            ), tags: model.macroTags, isAssignment: true)
        }
    }

    private func editor(_ index: Int) -> some View {
        let macro = model.macros[index]
        let nameError = model.macroNameError(macroNameDraft, excluding: macro.id)
        let steps = Binding(
            get: { model.macros.first(where: { $0.id == macro.id })?.steps ?? [] },
            set: { model.updateMacroSteps($0, for: macro.id) }
        )
        return SettingsPanel("编辑组合动作", symbol: "slider.horizontal.3") {
            HStack {
                TextField("组合动作名称", text: $macroNameDraft)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { saveName(macro.id) }
                // Only show save when name actually changed and is valid
                if nameError == nil && macroNameDraft.trimmingCharacters(in: .whitespacesAndNewlines) != macro.name {
                    Button("保存名称") { saveName(macro.id) }
                        .buttonStyle(SettingsActionButtonStyle(tint: model.colorMode.actionTint, prominent: false))
                        .transition(.opacity)
                }
            }
            .animation(.easeInOut(duration: 0.15), value: macroNameDraft == macro.name)
            if let nameError {
                Text(nameError).font(.caption).foregroundStyle(SettingsStyle.errorColor)
            }
            tagEditor(macro)
            Divider()
            ScrollViewReader { proxy in
                ScrollView {
                    // Step editors contain native controls; defer offscreen rows for long actions.
                    LazyVStack(alignment: .leading, spacing: SettingsStyle.Spacing.controls) {
                        if steps.wrappedValue.isEmpty {
                            Text("还没有步骤，点击下方“添加步骤”开始配置。")
                                .font(.callout).foregroundStyle(.secondary)
                                .frame(maxWidth: .infinity, alignment: .leading).padding(.vertical, 12)
                        }
                        ForEach(steps.wrappedValue) { step in
                            let editedStep = Binding(
                                get: { steps.wrappedValue.first { $0.id == step.id } ?? step },
                                set: { edited in
                                    var currentSteps = steps.wrappedValue
                                    guard let currentIndex = currentSteps.firstIndex(where: { $0.id == step.id }) else { return }
                                    currentSteps[currentIndex] = edited
                                    steps.wrappedValue = currentSteps
                                }
                            )
                            VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
                                HStack {
                                    Text("步骤 \((macro.steps.firstIndex(where: { $0.id == step.id }) ?? 0) + 1)")
                                        .font(SettingsStyle.Typography.body.weight(.semibold))
                                    Spacer()
                                    Button { steps.wrappedValue.removeAll { $0.id == step.id } } label: { Image(systemName: "minus.circle") }.buttonStyle(.plain).help("移除步骤").accessibilityLabel("移除步骤")
                                }
                                ActionMappingEditor(value: editedStep.mapping, model: model, filter: .all, parentMacroID: macro.id,
                                                    onChooseKeyboard: { keyboardShortcut = $0 })
                                HStack {
                                    Text("执行后等待").font(.caption).foregroundStyle(.secondary)
                                    Slider(value: editedStep.delay, in: 0...3, step: 0.1)
                                    Text(String(format: "%.1f 秒", step.delay)).font(.caption.monospacedDigit()).frame(width: 45)
                                }
                            }
                            .padding(SettingsStyle.controlPadding).background(SettingsStyle.subtle, in: RoundedRectangle(cornerRadius: SettingsStyle.controlRadius))
                            .id(ScrollTarget.step(step.id))
                        }
                        Button { steps.wrappedValue.append(MacroStep()) } label: {
                            Label("添加步骤", systemImage: "plus")
                        }
                        .background(MacroStepScrollObserver {
                            followsStepFooter = false
                            stepScrollTarget = nil
                        }.allowsHitTesting(false))
                        .id(ScrollTarget.addStep)
                    }
                    .scrollTargetLayout()
                    .frame(maxWidth: .infinity, alignment: .leading)
                    // Reapply the footer anchor after lazy rows refine their estimated heights.
                    .onGeometryChange(for: CGSize.self) { $0.size } action: { _ in
                        if followsStepFooter { proxy.scrollTo(ScrollTarget.addStep, anchor: .bottom) }
                    }
                }
                .scrollPosition(id: $stepScrollTarget, anchor: .bottom)
                .onGeometryChange(for: CGSize.self) { $0.size } action: { _ in
                    if followsStepFooter { proxy.scrollTo(ScrollTarget.addStep, anchor: .bottom) }
                }
                .onChange(of: macro.steps.map(\.id)) { old, new in
                    if new.count > old.count {
                        followsStepFooter = true
                        stepScrollTarget = .addStep
                        proxy.scrollTo(ScrollTarget.addStep, anchor: .bottom)
                    }
                }
            }
            Divider()
            HStack {
                Button("删除组合动作", role: .destructive) {
                    model.requestDeletion(.macro(macro.id))
                }
                .buttonStyle(.borderless)
                .foregroundStyle(SettingsStyle.errorColor)
                .font(SettingsStyle.Typography.caption)
                Spacer()
                Button {
                    actionFilter = .custom
                    model.requestMacroBinding(macro.id)
                } label: {
                    Label("绑定到遥控器", systemImage: "appletvremote.gen4")
                }
                .buttonStyle(SettingsActionButtonStyle(tint: model.colorMode.actionTint))
                .disabled(macro.steps.isEmpty)
                .help(macro.steps.isEmpty ? "请先添加至少一个步骤" : "把此动作绑定到遥控器按键")
            }
        }
        .frame(maxHeight: .infinity, alignment: .top)
    }

    private func saveName(_ id: UUID) {
        if model.renameMacro(id, name: macroNameDraft) {
            macroNameDraft = model.macros.first(where: { $0.id == id })?.name ?? ""
        }
    }
}
