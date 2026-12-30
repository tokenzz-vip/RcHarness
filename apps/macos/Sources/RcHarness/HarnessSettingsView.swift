import AppKit
import SwiftUI

struct HarnessSettingsView: View {
    @Environment(\.settingsSuccessColor) private var successColor
    @ObservedObject var model: RemoteDashboardModel
    @State private var runningApplications: [NSRunningApplication] = []
    @State private var removalCandidate: HarnessConfiguration?

    var body: some View {
        VStack(spacing: SettingsStyle.Spacing.groups) {
            SettingsPanel {
                HStack(spacing: SettingsStyle.Spacing.inline) {
                    HarnessIcon(size: 15).foregroundStyle(.secondary).accessibilityHidden(true)
                    Text(tr("应用列表", "Apps")).font(SettingsStyle.Typography.panelTitle)
                        .accessibilityAddTraits(.isHeader)
                    Spacer(minLength: 12)
                    Button {
                        addApplication()
                    } label: {
                        Label(tr("添加应用", "Add app"), systemImage: "plus")
                    }
                    .buttonStyle(SettingsActionButtonStyle(tint: model.colorMode.actionTint))
                }
                Text(tr("当前遥控器：\(model.remoteProfile.localizedShortName)。切换到下列应用时，自动启用对应方案。多个应用可共用同一方案。", "With \(model.remoteProfile.localizedShortName), switching to an app activates its profile. Multiple apps can share a profile."))
                    .font(SettingsStyle.Typography.body).foregroundStyle(SettingsStyle.secondaryText)
                if model.harnesses.isEmpty {
                    SettingsEmpty(symbol: "app.connected.to.app.below.fill", title: tr("尚未添加应用", "No apps yet"),
                                  detail: tr("选择应用，为当前遥控器绑定专用按键方案。", "Choose an app and assign a profile for this remote."))
                    Button(tr("选择一个应用", "Choose an app"), action: addApplication)
                        .frame(maxWidth: .infinity)
                }
                ForEach(model.harnesses) { harness in
                    Divider()
                    applicationRow(harness)
                }
            }
            Label(tr("停用应用会保留绑定。移除应用绑定后，按键方案仍会保留。", "Disabling an app keeps its binding. Removing a binding keeps the profile."), systemImage: "info.circle")
                .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .onAppear(perform: refreshApplications)
        .onReceive(NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didLaunchApplicationNotification)) { _ in refreshApplications() }
        .onReceive(NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didTerminateApplicationNotification)) { _ in refreshApplications() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in refreshApplications() }
        .confirmationDialog(tr("移除应用绑定？", "Remove app binding?"), isPresented: Binding(
            get: { removalCandidate != nil },
            set: { if !$0 { removalCandidate = nil } }
        ), titleVisibility: .visible, presenting: removalCandidate) { harness in
            Button(tr("移除应用绑定", "Remove binding"), role: .destructive) {
                model.removeHarness(harness.id)
                removalCandidate = nil
            }
            Button(tr("取消", "Cancel"), role: .cancel) { removalCandidate = nil }
        } message: { harness in
            Text(tr("将移除「\(harness.name)」并解除方案绑定。按键方案和应用本身会保留。", "This removes “\(harness.name)” from the list and unlinks its profile. The profile and app will remain."))
        }
    }

    private func applicationRow(_ harness: HarnessConfiguration) -> some View {
        let url = harness.installedApplicationURL
        let running = runningApplications.contains {
            harness.matches(applicationPath: $0.bundleURL?.path, bundleIdentifier: $0.bundleIdentifier)
        }
        let status = !harness.isEnabled ? tr("已停用", "Disabled") : running ? tr("运行中", "Running") : url == nil ? tr("未安装", "Not installed") : tr("未运行", "Not running")
        return HStack(spacing: SettingsStyle.Spacing.controls) {
            Button {
                model.activateHarness(harness.id)
            } label: {
                HStack(spacing: SettingsStyle.Spacing.controls) {
                    applicationIcon(url)
                        .opacity(harness.isEnabled ? 1 : 0.45)
                    VStack(alignment: .leading, spacing: 7) {
                        HStack(spacing: SettingsStyle.Spacing.inline) {
                            Text(harness.name).font(.system(size: 14, weight: .semibold)).lineLimit(1)
                            // Reserve the badge's space so foreground changes never resize a row.
                            Text(tr("当前", "Active"))
                                .font(SettingsStyle.Typography.caption.weight(.medium))
                                .foregroundStyle(model.colorMode.tint)
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(model.colorMode.selectionBackground, in: Capsule())
                                .opacity(model.selectedHarnessID == harness.id ? 1 : 0)
                                .accessibilityHidden(model.selectedHarnessID != harness.id)
                        }
                        HStack(spacing: 5) {
                            Circle().fill(harness.isEnabled && running ? successColor : Color.secondary).frame(width: 7, height: 7)
                                .accessibilityHidden(true)
                            Text(status)
                            if harness.isBuiltIn { Text(tr("· 内置", "· Built-in")) }
                        }.font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                    }
                }
            }
            .buttonStyle(.plain)
            .disabled(!harness.isEnabled || harness.profileID == nil)
            .help(tr("切换到\(harness.name)绑定的按键方案", "Switch to the profile assigned to \(harness.name)"))
            .accessibilityAddTraits(model.selectedHarnessID == harness.id ? .isSelected : [])
            Spacer(minLength: 12)
            Picker(tr("按键方案", "Profile"), selection: Binding(
                get: { model.harnesses.first(where: { $0.id == harness.id })?.profileID },
                set: { model.bindProfile($0, to: harness.id) }
            )) {
                Text(tr("未绑定方案", "No profile")).tag(nil as UUID?)
                ForEach(model.profiles) { profile in
                    Text(model.profileDisplayName(profile))
                        .tag(Optional(profile.id))
                }
            }
            .labelsHidden().frame(width: 190)
            .tint(.secondary)   // neutral arrow, theme colour only on selection highlight
            .help(tr("仅显示「\(model.remoteProfile.localizedShortName)」的按键方案", "Profiles for \(model.remoteProfile.localizedShortName) only"))
            Button(tr("编辑方案", "Edit profile")) {
                model.editHarnessProfile(harness.id)
            }
            .controlSize(.small).disabled(harness.profileID == nil)
            Toggle(tr("启用「\(harness.name)」的应用绑定", "Enable binding for \(harness.name)"), isOn: Binding(
                get: { model.harnesses.first(where: { $0.id == harness.id })?.isEnabled ?? false },
                set: { model.setHarnessEnabled(harness.id, enabled: $0) }
            ))
            .labelsHidden().toggleStyle(SettingsSwitchStyle(tint: model.colorMode.actionTint)).controlSize(.small)
            .help(tr("启用「\(harness.name)」的应用绑定", "Enable binding for \(harness.name)"))
            Menu {
                Button(tr("打开应用", "Open app")) { if let url { NSWorkspace.shared.open(url) } }.disabled(url == nil)
                if !harness.isBuiltIn {
                    Divider()
                    Button(tr("移除应用绑定", "Remove binding"), role: .destructive) { removalCandidate = harness }
                }
            } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 13))
                    .frame(width: 22, height: 22)
                    .background(SettingsStyle.buttonBackground, in: RoundedRectangle(cornerRadius: SettingsStyle.controlRadius))
            }
            .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
            .accessibilityLabel(tr("\(harness.name) 的更多操作", "More options for \(harness.name)"))
        }
        .padding(.vertical, 5)
    }

    @ViewBuilder private func applicationIcon(_ url: URL?) -> some View {
        if let url {
            Image(nsImage: NSWorkspace.shared.icon(forFile: url.path))
                .resizable().scaledToFit().frame(width: 40, height: 40)
                .accessibilityHidden(true)
        } else {
            Image(systemName: "app.dashed")
                .font(.system(size: 24)).foregroundStyle(.secondary)
                .frame(width: 40, height: 40)
                .accessibilityHidden(true)
        }
    }

    private func refreshApplications() {
        runningApplications = NSWorkspace.shared.runningApplications
            .filter { $0.activationPolicy == .regular && $0.bundleURL != nil && $0.bundleIdentifier != Bundle.main.bundleIdentifier }
            .sorted { ($0.localizedName ?? "").localizedStandardCompare($1.localizedName ?? "") == .orderedAscending }
    }

    private func addApplication() {
        guard let url = FilePanels.chooseApplication() else { return }
        model.addHarness(applicationURL: url)
    }
}
