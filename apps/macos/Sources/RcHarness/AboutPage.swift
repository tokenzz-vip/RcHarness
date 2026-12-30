import AppKit
import SwiftUI

/// "设置" page: about card, permissions, general preferences and diagnostics.
@MainActor
struct AboutPage: View {
    static let permissionsSectionID = "settings-permissions"
    static let configurationSectionID = "settings-configuration"
    private let preferenceWidth: CGFloat = 240
    @ObservedObject var model: RemoteDashboardModel

    var body: some View {
        VStack(spacing: SettingsStyle.Spacing.groups) {
            SettingsPanel {
                HStack(alignment: .top, spacing: SettingsStyle.Spacing.sections) {
                    HStack(alignment: .top, spacing: SettingsStyle.Spacing.groups) {
                        Image(nsImage: NSApplication.shared.applicationIconImage)
                            .resizable()
                            .scaledToFit()
                            .frame(width: 72, height: 72)
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
                            Text(AppInfo.fullName).font(SettingsStyle.Typography.pageTitle)
                                .accessibilityAddTraits(.isHeader)
                            Text(tr("用遥控器操作 ChatGPT、Claude、Cursor 等应用，支持按键映射、鼠标和语音输入。", "Control ChatGPT, Claude, Cursor and other apps with your remote. Map buttons, move the pointer and dictate text."))
                                .font(SettingsStyle.Typography.body).foregroundStyle(SettingsStyle.secondaryText)
                                .fixedSize(horizontal: false, vertical: true)
                            HStack(spacing: SettingsStyle.Spacing.groups) {
                                Link(tr("项目主页", "GitHub"), destination: AppInfo.repository)
                                Link(tr("项目官网", "Website"), destination: AppInfo.website)
                            }
                            .font(SettingsStyle.Typography.body)
                            .foregroundStyle(model.colorMode.tint)
                        }
                    }.frame(maxWidth: .infinity, alignment: .leading)
                    Divider()
                    VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
                        HStack(alignment: .firstTextBaseline, spacing: SettingsStyle.Spacing.inline) {
                            Text(tr("当前版本", "Version")).foregroundStyle(SettingsStyle.secondaryText)
                            Text(AppInfo.version)
                                .font(.system(size: 14, weight: .semibold))
                                .monospacedDigit().help(tr("构建 \(AppInfo.build)", "Build \(AppInfo.build)"))
                        }.font(SettingsStyle.Typography.body)
                        Text(tr("Intel 或 Apple Silicon · macOS 14 及以上", "Intel or Apple Silicon · macOS 14 or later"))
                            .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                        AppUpdateSettingsView(model: model.updates)
                    }.frame(width: 300, alignment: .leading)
                }.fixedSize(horizontal: false, vertical: true)
            }
            PermissionsPanel(model: model)
                .id(Self.permissionsSectionID)
            SettingsPanel(tr("通用", "General"), symbol: "gearshape", spacing: SettingsStyle.Spacing.controls) {
                SettingsPreference(symbol: "arrow.up.arrow.down", title: tr("配置导入与导出", "Configuration"),
                                   detail: tr("备份全局按键、鼠标设置、键位方案、应用绑定、组合动作和常用语。", "Back up global buttons, mouse settings, profiles, app bindings, macros and phrases.")) {
                    HStack(spacing: SettingsStyle.Spacing.inline) {
                        Button(tr("导出配置", "Export")) { if let url = FilePanels.chooseConfigurationDestination() { model.exportConfiguration(to: url) } }
                        Button(tr("导入配置", "Import")) { if let url = FilePanels.chooseConfigurationSource() { model.importConfiguration(from: url) } }
                        Button(tr("恢复替换前配置", "Restore previous")) { model.previewConfigurationRecovery() }
                            .disabled(model.configurationRecoveryDate == nil)
                            .help(model.configurationRecoveryDate.map {
                                tr("恢复 \($0.formatted(AppLanguage.dateTime)) 保存的配置", "Restore settings saved \($0.formatted(AppLanguage.dateTime))")
                            } ?? tr("首次替换配置后可恢复，重启应用后仍保留", "Available after the first import, even after restarting."))
                    }
                }
                .id(Self.configurationSectionID)
                Divider()
                SettingsPreference(symbol: "power", title: tr("启动行为", "Startup")) {
                    HStack(spacing: SettingsStyle.Spacing.groups) {
                        Toggle(tr("登录时启动", "Launch at login"), isOn: Binding(get: { model.loginEnabled }, set: model.setLoginEnabled))
                        Toggle(tr("启动时打开主面板", "Show dashboard on launch"), isOn: $model.openAtLaunch)
                    }
                    .controlSize(.small)
                    .font(SettingsStyle.Typography.body)
                }
                Divider()
                SettingsPreference(symbol: "dock.rectangle", title: tr("在 Dock 中显示应用图标", "Show app in Dock"),
                                   detail: tr("隐藏后仍可从菜单栏打开设置。", "You can still open settings from the menu bar.")) {
                    Toggle(tr("显示 Dock 图标", "Show Dock icon"), isOn: $model.showDockIcon).labelsHidden()
                }
                Divider()
                SettingsPreference(symbol: "tag", title: tr("显示键位方案前缀", "Show profile prefixes"),
                                   detail: tr("显示方案所属遥控器的固定前缀；隐藏不影响已保存的方案。", "Identify each remote by its prefix. Hiding it leaves saved profiles intact.")) {
                    Toggle(tr("显示键位方案前缀", "Show profile prefixes"), isOn: $model.showKeyProfilePrefix).labelsHidden()
                }
                Divider()
                SettingsPreference(symbol: "globe", title: tr("应用语言", "App language")) {
                    PreferenceSegments(label: tr("应用语言", "App language"), choices: AppLanguage.allCases,
                                       selection: $model.appLanguage, title: \.title)
                        .frame(width: preferenceWidth)
                }
                Divider()
                SettingsPreference(symbol: "circle.lefthalf.filled", title: tr("主题模式", "Appearance"),
                                   detail: tr("更改窗口与弹窗的明暗外观。", "Choose the appearance of windows and dialogs.")) {
                    PreferenceSegments(label: tr("主题模式", "Appearance"), choices: AppThemeMode.allCases,
                                       selection: $model.themeMode, title: \.title)
                        .frame(width: preferenceWidth)
                }
                Divider()
                SettingsPreference(symbol: "paintpalette", title: tr("颜色模式", "Accent color"),
                                   detail: tr("用于选中项、主要操作和按键反馈。", "Applies to selections, primary actions and button feedback.")) {
                    ColorModePicker(selection: $model.colorMode)
                        .frame(width: preferenceWidth)
                }
                Divider()
                SettingsPreference(symbol: "arrow.counterclockwise.circle", title: tr("首次使用", "Setup"),
                                   detail: tr("按所选型号逐步检查权限和遥控器功能，可随时继续未完成的设置。", "Check permissions and remote features step by step. Resume at any time.")) {
                    Button(model.setup.completed ? tr("重新运行设置向导", "Run setup again") : tr("继续设置向导", "Resume setup")) { model.setup.present() }
                }
            }
            .toggleStyle(SettingsSwitchStyle(tint: model.colorMode.actionTint))
            SettingsPanel(tr("诊断与支持", "Diagnostics & support"), symbol: "stethoscope") {
                HStack(spacing: SettingsStyle.Spacing.inline) {
                    Text(tr("复制权限和连接状态，帮助排查问题。", "Copy permission and connection details for troubleshooting.")).font(SettingsStyle.Typography.body).foregroundStyle(SettingsStyle.secondaryText)
                    Spacer(minLength: SettingsStyle.Spacing.groups)
                    Button(tr("复制诊断信息", "Copy diagnostics")) { model.copyDiagnostics() }
                    Button(tr("刷新状态", "Refresh")) { model.refreshPermissions() }
                    Button(tr("提交反馈", "Send feedback")) { model.feedbackVisible = true }
                }
            }
        }
    }
}

/// SwiftUI's segmented picker may shrink to the longest label even inside
/// a fixed frame. Use equal-width native segments for both preference rows.
private struct PreferenceSegments<Value: Equatable>: NSViewRepresentable {
    let label: String
    let choices: [Value]
    @Binding var selection: Value
    let title: KeyPath<Value, String>

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSSegmentedControl {
        let control = NSSegmentedControl(labels: choices.map { $0[keyPath: title] }, trackingMode: .selectOne,
                                         target: context.coordinator, action: #selector(Coordinator.select(_:)))
        control.segmentDistribution = .fillEqually
        control.setContentHuggingPriority(.defaultLow, for: .horizontal)
        return control
    }

    func updateNSView(_ control: NSSegmentedControl, context: Context) {
        context.coordinator.picker = self
        control.setAccessibilityLabel(label)
        for (index, choice) in choices.enumerated() {
            control.setLabel(choice[keyPath: title], forSegment: index)
        }
        control.selectedSegment = choices.firstIndex(of: selection) ?? -1
    }

    @MainActor
    final class Coordinator: NSObject {
        var picker: PreferenceSegments
        init(_ picker: PreferenceSegments) { self.picker = picker }

        @objc func select(_ control: NSSegmentedControl) {
            let index = control.selectedSegment
            guard picker.choices.indices.contains(index) else { return }
            picker.selection = picker.choices[index]
        }
    }
}

@MainActor
struct ColorModePicker: View {
    @Binding var selection: AppColorMode

    var body: some View {
        HStack(spacing: SettingsStyle.Spacing.inline) {
            Text(selection.title)
                .font(SettingsStyle.Typography.listTitle)
                .foregroundStyle(selection.tint)
                .accessibilityHidden(true)
            Spacer(minLength: 0)
            ForEach(AppColorMode.allCases) { mode in
                let selected = mode == selection
                Button {
                    if selection != mode { selection = mode }
                } label: {
                    Circle().fill(mode.actionTint)
                        .frame(width: 22, height: 22)
                        .overlay {
                            if selected {
                                Image(systemName: "checkmark")
                                    .font(.system(size: 11, weight: .bold))
                                    .foregroundStyle(.white)
                            }
                        }
                        .frame(width: 30, height: 30)
                        .overlay {
                            Circle().strokeBorder(selected ? mode.tint : .clear, lineWidth: 1.5)
                        }
                        .contentShape(Circle())
                }
                .buttonStyle(.plain)
                .help(mode.title)
                .accessibilityLabel(mode.title)
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(tr("颜色模式", "Accent color"))
        .accessibilityValue(selection.title)
        .accessibilityIdentifier("settings-color-mode")
    }
}

private struct AppUpdateSettingsView: View {
    @ObservedObject var model: AppUpdateModel

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
            HStack(spacing: SettingsStyle.Spacing.inline) {
                Button(tr("检查更新", "Check for updates"), action: model.checkForUpdates)
                    .disabled(!model.canCheckForUpdates)
                Button(tr("版本历史", "History")) { NSWorkspace.shared.open(AppInfo.history) }
                Spacer(minLength: 0)
                Toggle(tr("包含预发布版", "Previews"), isOn: $model.includesPrereleases)
                    .toggleStyle(.checkbox)
                    .controlSize(.regular)
                    .fixedSize()
                    .help(tr("检查更新时包含预发布版，可能存在尚未解决的问题", "Include prerelease versions, which may have unresolved issues."))
            }.controlSize(.small)
            HStack(spacing: SettingsStyle.Spacing.inline) {
                Toggle(tr("自动检查更新", "Check automatically"), isOn: Binding(
                    get: { model.automaticallyChecksForUpdates },
                    set: model.setAutomaticallyChecksForUpdates
                ))
                .toggleStyle(.checkbox)
                .disabled(!model.isConfigured)
                .fixedSize()
                Text(model.lastUpdateCheckDate.map {
                    let timestamp = $0.formatted(AppLanguage.dateTime)
                    return tr("上次检查：\(timestamp)", timestamp)
                } ?? tr("尚未检查更新", "Never checked"))
                .foregroundStyle(SettingsStyle.secondaryText)
                .fixedSize(horizontal: false, vertical: true)
            }
        }.font(SettingsStyle.Typography.caption)
    }
}
