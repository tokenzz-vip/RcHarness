import AppKit
import SwiftUI

/// Window root: sidebar, page header, message banner and page routing. Each
/// page lives in its own file; sheets shared by several pages are owned here.
struct RemoteDashboardView: View {
    @Environment(\.settingsSuccessColor) private var successColor
    @ObservedObject var model: RemoteDashboardModel
    @State private var actionFilter = ActionFilter.all
    @State private var statisticsRange = StatisticsRange.lastSevenDays
    @State private var clearStatisticsVisible = false
    @State private var newProfileVisible = false
    @State private var newProfileName = ""
    @State private var profileToRename: SavedKeyProfile?
    @State private var renameProfileDraft = ""
    @State private var revealGlobalButtons = false

    var body: some View {
        HStack(spacing: 0) {
            sidebar.frame(width: SettingsStyle.sidebarWidth)
            SettingsStyle.workspaceDivider
                .frame(width: 1)
                .ignoresSafeArea(.container, edges: .top)
            VStack(spacing: 0) {
                pageHeader
                Divider()
                if model.page == .connection {
                    ConnectionPage(model: model, revealGlobalButtons: $revealGlobalButtons)
                } else if model.page == .macros {
                    pageContent
                } else if [.mapping, .phrases, .profiles].contains(model.page) {
                    // These pages own their bounded scrolling regions.
                    pageContent
                        .padding(SettingsStyle.pagePadding)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    ScrollViewReader { proxy in
                        ScrollView {
                            pageContent
                                .padding(SettingsStyle.pagePadding)
                                .frame(maxWidth: .infinity, alignment: .topLeading)
                        }
                        .scrollIndicators(model.page == .statistics ? .never : .automatic)
                        .onAppear {
                            scrollToPermissions(using: proxy)
                            scrollToNoticeRecovery(using: proxy)
                        }
                        .onChange(of: model.permissionsNavigationRequest) { _, _ in
                            scrollToPermissions(using: proxy)
                        }
                        .onChange(of: model.noticeNavigationRequest?.id) { _, _ in
                            scrollToNoticeRecovery(using: proxy)
                        }
                    }
                    .id(model.page)
                }
                if model.page == .mapping {
                    MappingFooter(model: model) {
                        revealGlobalButtons = true
                        model.page = .connection
                    }
                }
                if let deleted = model.deletionUndoStack.last {
                    DeletionUndoBar(model: model, deleted: deleted)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(SettingsStyle.pageBackground)
            .ignoresSafeArea(.container, edges: .top)
        }
        // NSWindow enforces the content minimum. A minimum here would apply
        // inside the title bar's safe area and push the footer past the window.
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(SettingsStyle.pageBackground)
        .overlay(alignment: .topTrailing) {
            if let notice = model.actionNotices.first {
                ActionNoticeBanner(notice: notice, count: model.actionNotices.count,
                                   onDismiss: { model.dismissNotice(notice.id) },
                                   onNext: model.showNextNotice,
                                   onRecovery: model.performNoticeRecovery,
                                   onCopy: { model.copy(notice.message) })
                    .id(notice.id)
                    .padding(.top, SettingsStyle.pageHeaderHeight)
                    .padding(.trailing, SettingsStyle.pagePadding)
                    .transition(.move(edge: .trailing).combined(with: .opacity))
                    .zIndex(10)
            }
        }
        .animation(.easeInOut(duration: 0.2), value: model.actionNotices.first?.id)
        .disabled(model.editorVisible)
        .accessibilityHidden(model.editorVisible)
        .overlay {
            if model.editorVisible {
                ZStack {
                    Color.black.opacity(0.24)
                        .accessibilityHidden(true)
                    MappingEditorSheet(model: model, actionFilter: $actionFilter)
                        .shadow(color: .black.opacity(0.2), radius: 16, y: 6)
                }
            }
        }
        .sheet(isPresented: $model.feedbackVisible) { FeedbackSheet(model: model) }
        .sheet(item: $model.pendingConfigurationImport) { preview in
            ConfigurationImportSheet(model: model, preview: preview)
        }
        .sheet(item: $model.pendingDeletion) { pending in
            DeletionConfirmationSheet(model: model, pending: pending)
        }
        .sheet(isPresented: $newProfileVisible) {
            ProfileNameSheet(title: tr("新建按键方案", "New profile"), symbol: "plus", confirmTitle: tr("创建", "Create"), name: $newProfileName,
                             prefix: model.profileDisplayPrefix,
                             validateName: { $0.isEmpty ? nil : model.profileNameError($0) }) {
                newProfileVisible = false
            } onConfirm: {
                if model.saveProfile(name: newProfileName) {
                    newProfileVisible = false
                    model.page = .mapping
                }
            }
        }
        .sheet(item: $profileToRename) { profile in
            ProfileNameSheet(title: tr("重命名按键方案", "Rename profile"), symbol: "pencil", confirmTitle: tr("保存", "Save"), name: $renameProfileDraft,
                             prefix: model.profileDisplayPrefix,
                             validateName: { model.profileNameError($0, excluding: profile.id) }) {
                profileToRename = nil
            } onConfirm: {
                if model.renameProfile(profile.id, name: renameProfileDraft) { profileToRename = nil }
            }
            .onChange(of: profile.displayName) { old, new in
                if renameProfileDraft == old { renameProfileDraft = new }
            }
        }
        .confirmationDialog(tr("清除使用统计？", "Clear usage statistics?"), isPresented: $clearStatisticsVisible, titleVisibility: .visible) {
            Button(tr("清除统计", "Clear data"), role: .destructive) { model.usageStore.clear() }
            Button(tr("取消", "Cancel"), role: .cancel) {}
        } message: {
            Text(tr("将删除所有按键次数和语音时长记录，且无法恢复。", "This permanently deletes all button counts and voice duration records."))
        }
        .onChange(of: model.page) { _, page in
            model.editorVisible = false
            if page == .mapping, model.macroBindingRequest != nil {
                model.openMacroBindingEditor()
            } else {
                model.macroBindingRequest = nil
            }
            if page != .connection { revealGlobalButtons = false }
        }
        .onChange(of: model.editorVisible) { _, visible in
            if !visible { model.macroBindingRequest = nil }
        }
        .environment(\.locale, AppLanguage.locale)
        .settingsColors(model.colorMode)
    }

    private func openRenameSheet(for id: UUID?) {
        guard let profile = model.profiles.first(where: { $0.id == id }) else { return }
        renameProfileDraft = profile.displayName
        profileToRename = profile
    }

    private func scrollToPermissions(using proxy: ScrollViewProxy) {
        guard model.page == .about, let request = model.permissionsNavigationRequest else { return }
        // Wait until the newly selected page has laid out its anchors.
        DispatchQueue.main.async {
            guard model.page == .about, model.permissionsNavigationRequest == request else { return }
            proxy.scrollTo(AboutPage.permissionsSectionID, anchor: .top)
            model.finishPermissionsNavigation(request)
        }
    }

    private func scrollToNoticeRecovery(using proxy: ScrollViewProxy) {
        guard model.page == .about, let request = model.noticeNavigationRequest,
              request.action == .configuration else { return }
        DispatchQueue.main.async {
            guard model.page == .about, model.noticeNavigationRequest?.id == request.id else { return }
            proxy.scrollTo(AboutPage.configurationSectionID, anchor: .top)
            model.finishNoticeNavigation(request.id)
        }
    }

    private var sidebar: some View {
        VStack(spacing: 0) {
            VStack(spacing: 6) {
                Image(nsImage: NSApplication.shared.applicationIconImage)
                    .resizable()
                    .scaledToFit()
                    .frame(width: 64, height: 64)
                    .accessibilityHidden(true)
                Text(AppInfo.displayName)
                    .font(.system(size: 15, weight: .semibold))
            }
            .frame(maxWidth: .infinity)
            .padding(.top, 12).padding(.bottom, 20)
            ScrollView(showsIndicators: false) {
                VStack(spacing: 2) {
                    ForEach(SettingsPage.navigation) { page in navigationButton(page) }
                }
            }
            navigationButton(.statistics).padding(.bottom, 10)
        }
        .frame(maxHeight: .infinity)
        .background(model.colorMode.sidebarBackground.ignoresSafeArea(.container, edges: .top))
    }

    private func title(for page: SettingsPage) -> String {
        page == .connection && !model.remoteProfile.supportsRemoteMicrophone ? tr("连接与按键", "Connection & buttons") : page.title
    }

    private func navigationButton(_ page: SettingsPage) -> some View {
        let selected = model.page == page
        return Button {
            model.page = page
        } label: {
            VStack(spacing: 8) {
                Group {
                    if page == .harness {
                        HarnessIcon()
                    } else {
                        Image(systemName: page.symbol)
                            .symbolRenderingMode(.monochrome)
                            .font(.system(size: 22))
                    }
                }.frame(width: 28, height: 28)
                    .accessibilityHidden(true)
                Text(page.shortTitle)
                    .font(SettingsStyle.Typography.caption.weight(selected ? .semibold : .regular))
                    .frame(height: 16)
            }
            .frame(maxWidth: .infinity).frame(height: 64)
            .contentShape(Rectangle())
        }
        .buttonStyle(NavigationItemStyle(selected: selected, colorMode: model.colorMode))
        .accessibilityLabel(title(for: page))
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private var pageHeader: some View {
        HStack(alignment: .center, spacing: SettingsStyle.Spacing.groups) {
            Text(title(for: model.page))
                .font(SettingsStyle.Typography.pageTitle)
                .accessibilityAddTraits(.isHeader)
                .fixedSize()
            Spacer(minLength: 8)
            if model.page == .statistics {
                Picker(tr("时间范围", "Date range"), selection: $statisticsRange) {
                    ForEach(StatisticsRange.allCases) { Text($0.title).tag($0) }
                }
                .labelsHidden().pickerStyle(.segmented).frame(width: 240)
                Button(tr("清除统计", "Clear data")) { clearStatisticsVisible = true }
                    .buttonStyle(.bordered).controlSize(.small)
                Label(tr("数据仅存本机", "Stored locally"), systemImage: "lock")
                    .font(SettingsStyle.Typography.caption).foregroundStyle(.secondary)
            } else {
                if model.operationMode == .mapping {
                    DashboardModeButton(model: model)
                }
                mappingToggle
                deviceCard
            }
        }
        .padding(.horizontal, SettingsStyle.pagePadding)
        .frame(height: SettingsStyle.pageHeaderHeight)
        .background(SettingsStyle.panelBackground)
    }

    /// Fixed on the trailing side of the header so it never moves with the page title.
    private var mappingToggle: some View {
        let on = model.operationMode == .mapping
        return Toggle(on ? tr("映射中", "Mapping") : tr("已暂停", "Paused"), isOn: Binding(
            get: { on },
            set: { _ in model.toggleMode() }
        ))
        .toggleStyle(SettingsSwitchStyle(tint: model.colorMode.actionTint, showsFocusRing: false))
        .controlSize(.small)
        .font(SettingsStyle.Typography.body)
        .foregroundStyle(on ? Color.primary : SettingsStyle.warningColor)
        .fixedSize()
        .help(tr("关闭后，遥控器按原生方式工作；重新开启此开关可恢复映射。", "Turn off mapping to use the remote’s native controls. Turn it back on to resume mapping."))
        .accessibilityHint(tr("关闭后，遥控器按原生方式工作；重新开启此开关可恢复映射。", "Turn off mapping to use the remote’s native controls. Turn it back on to resume mapping."))
    }

    private var deviceCard: some View {
        RemoteProfileMenu(model: model) {
            deviceCardLabel
        }
        .fixedSize()
        .help(tr("更换遥控器", "Change remote"))
        .accessibilityLabel(tr("更换遥控器，当前：\(model.remoteProfile.localizedShortName)", "Change remote, currently \(model.remoteProfile.localizedShortName)"))
        .accessibilityHint(tr("选择要使用的遥控器型号", "Choose your remote model"))
    }

    private var deviceCardLabel: some View {
        HStack(spacing: SettingsStyle.Spacing.inline) {
            Image(systemName: "appletvremote.gen4").font(.system(size: 20)).foregroundStyle(.secondary)
            VStack(alignment: .leading, spacing: 3) {
                Text(model.remoteProfile.localizedShortName).font(SettingsStyle.Typography.body.weight(.semibold))
                HStack(spacing: 6) {
                    Circle().fill(model.isConnected ? successColor : SettingsStyle.warningColor).frame(width: 8, height: 8)
                        .accessibilityHidden(true)
                    Text(model.isConnected ? tr("已连接", "Connected") : tr("未连接", "Disconnected"))
                        .foregroundStyle(model.isConnected ? successColor : SettingsStyle.warningColor)
                    if let battery = model.batteryLevel {
                        Image(systemName: batterySymbol(for: battery))
                        Text(batteryPercentageText(for: battery))
                    }
                }.font(SettingsStyle.Typography.caption.weight(.medium)).foregroundStyle(.secondary)
            }
            Image(systemName: "chevron.down")
                .font(SettingsStyle.Typography.caption.weight(.semibold))
                .foregroundStyle(.secondary)
                .padding(.leading, SettingsStyle.controlPadding)
        }
        .foregroundStyle(.primary)
        .padding(.horizontal, SettingsStyle.controlPadding)
        .padding(.vertical, 6)
        .background(SettingsStyle.subtle, in: RoundedRectangle(cornerRadius: SettingsStyle.controlRadius))
        .overlay {
            RoundedRectangle(cornerRadius: SettingsStyle.controlRadius)
                .strokeBorder(SettingsStyle.workspaceDivider)
                .allowsHitTesting(false)
        }
        .contentShape(RoundedRectangle(cornerRadius: SettingsStyle.controlRadius))
    }

    @ViewBuilder private var pageContent: some View {
        switch model.page {
        case .mapping: MappingPage(model: model, onRenameProfile: { openRenameSheet(for: model.selectedProfileID) })
        case .harness: HarnessSettingsView(model: model)
        case .connection: EmptyView()
        case .macros: MacrosPage(model: model, actionFilter: $actionFilter)
        case .profiles:
            ProfilesPage(model: model, onRename: { openRenameSheet(for: $0) }) {
                newProfileName = ""
                newProfileVisible = true
            } onDuplicate: { id in
                guard let copyID = model.duplicateProfile(id) else { return }
                model.page = .mapping
                // Present after the page switch so the sheet attaches to the new page.
                DispatchQueue.main.async { openRenameSheet(for: copyID) }
            }
        case .phrases: PhrasesPage(model: model)
        case .about: AboutPage(model: model)
        case .statistics: StatisticsPage(store: model.usageStore, range: statisticsRange)
        }
    }
}

struct DashboardModeButton: View {
    @ObservedObject var model: RemoteDashboardModel
    @State private var hovered = false

    var body: some View {
        let mouseMode = model.mouseModeEnabled
        let hint = mouseMode ? tr("切换到按键模式", "Switch to button mode") : tr("切换到鼠标模式", "Switch to mouse mode")
        let shape = RoundedRectangle(cornerRadius: SettingsStyle.controlRadius)
        let border = mouseMode ? Color.accentColor.opacity(0.35) : SettingsStyle.workspaceDivider
        Button(action: model.toggleMouseMode) {
            Label {
                Text(mouseMode ? tr("鼠标模式", "Mouse mode") : tr("按键模式", "Button mode"))
            } icon: {
                Image(systemName: mouseMode ? "cursorarrow" : "keyboard")
                    .frame(width: 16, height: 16)
            }
            .font(SettingsStyle.Typography.caption.weight(.medium))
            .foregroundStyle(mouseMode ? Color.accentColor : .primary.opacity(0.78))
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(mouseMode ? model.colorMode.selectionBackground : SettingsStyle.subtle, in: shape)
            .overlay { shape.strokeBorder(hovered ? Color.accentColor : border) }
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .fixedSize()
        .onHover { hovered = $0 }
        .help(hint)
        .accessibilityLabel(mouseMode ? tr("当前模式：鼠标模式", "Current mode is mouse mode") : tr("当前模式：按键模式", "Current mode is button mode"))
        .accessibilityHint(hint)
    }
}

private struct NavigationItemStyle: ButtonStyle {
    let selected: Bool
    let colorMode: AppColorMode
    @State private var hovered = false

    func makeBody(configuration: Configuration) -> some View {
        let feedback = Color.primary.opacity(configuration.isPressed ? 0.075 : hovered ? 0.035 : 0)
        configuration.label
            .foregroundStyle(selected ? colorMode.tint : Color.primary.opacity(hovered ? 0.95 : 0.76))
            .background {
                RoundedRectangle(cornerRadius: SettingsStyle.panelRadius, style: .continuous)
                    .fill(selected ? colorMode.selectionBackground : feedback)
                    .padding(.horizontal, SettingsStyle.Spacing.inline)
                    .padding(.vertical, 2)
            }
            .onHover { hovered = $0 }
    }
}

/// Name entry for creating or renaming a key profile, with inline validation.
@MainActor
struct ProfileNameSheet: View {
    let title: String
    let symbol: String
    let confirmTitle: String
    @Binding var name: String
    var prefix: String = ""
    let validateName: (String) -> String?
    let onCancel: () -> Void
    let onConfirm: () -> Void

    // Sheet content can outlive the parent's render. Read the binding here so
    // the field, validation message and submit state always use the same draft.
    var error: String? { validateName(name) }
    var canConfirm: Bool {
        error == nil && !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.groups) {
            Label(title, systemImage: symbol)
                .font(.system(size: 17, weight: .semibold))
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 0) {
                    if !prefix.isEmpty {
                        Text(prefix)
                            .font(.system(.body, design: .monospaced).weight(.medium))
                            .foregroundStyle(.secondary)
                            .padding(.leading, 8)
                            .help(tr("遥控器固定前缀，不可修改或删除", "The remote prefix cannot be changed or removed."))
                            .accessibilityLabel(tr("固定前缀 \(prefix)，不可修改或删除", "The fixed prefix \(prefix) cannot be changed or removed."))
                    }
                    TextField(tr("方案名称", "Profile name"), text: $name)
                        .textFieldStyle(.plain)
                        .padding(SettingsStyle.compactControlPadding)
                        .onSubmit { if canConfirm { onConfirm() } }
                }
                .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 6))
                .overlay { RoundedRectangle(cornerRadius: 6).strokeBorder(Color.primary.opacity(0.15)) }
                if let error { Text(error).font(.caption).foregroundStyle(SettingsStyle.errorColor) }
            }
            HStack {
                Spacer()
                Button(tr("取消", "Cancel"), role: .cancel, action: onCancel)
                    .keyboardShortcut(.cancelAction)
                Button(confirmTitle, action: onConfirm)
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!canConfirm)
            }
        }
        .padding(SettingsStyle.pagePadding)
        .frame(width: 420)
    }
}
