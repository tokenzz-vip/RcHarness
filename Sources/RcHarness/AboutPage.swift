import AppKit
import SwiftUI

/// "设置" page: about card, permissions, general preferences and diagnostics.
@MainActor
struct AboutPage: View {
    static let permissionsSectionID = "settings-permissions"
    static let configurationSectionID = "settings-configuration"
    @ObservedObject var model: RemoteDashboardModel
    @State private var feedbackVisible = false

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
                            Text("RcHarness").font(SettingsStyle.Typography.pageTitle)
                                .accessibilityAddTraits(.isHeader)
                            Text("用遥控器操作 ChatGPT、Claude、Cursor 等应用，支持按键映射、鼠标和语音输入。")
                                .font(SettingsStyle.Typography.body).foregroundStyle(SettingsStyle.secondaryText)
                                .fixedSize(horizontal: false, vertical: true)
                            HStack(spacing: SettingsStyle.Spacing.groups) {
                                Link("项目主页", destination: AppInfo.repository)
                                Link("项目官网", destination: AppInfo.website)
                            }
                            .font(SettingsStyle.Typography.body)
                            .foregroundStyle(model.colorMode.tint)
                        }
                    }.frame(maxWidth: .infinity, alignment: .leading)
                    Divider()
                    VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
                        HStack(alignment: .firstTextBaseline, spacing: SettingsStyle.Spacing.inline) {
                            Text("当前版本").foregroundStyle(SettingsStyle.secondaryText)
                            Text(AppInfo.version)
                                .font(.system(size: 14, weight: .semibold))
                                .monospacedDigit().help("构建 \(AppInfo.build)")
                        }.font(SettingsStyle.Typography.body)
                        Text("Intel 或 Apple Silicon · macOS 14 及以上")
                            .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.secondaryText)
                        AppUpdateSettingsView(model: model.updates)
                    }.frame(width: 300, alignment: .leading)
                }.fixedSize(horizontal: false, vertical: true)
            }
            PermissionsPanel(model: model)
                .id(Self.permissionsSectionID)
            SettingsPanel("通用", symbol: "gearshape", spacing: SettingsStyle.Spacing.controls) {
                SettingsPreference(symbol: "arrow.up.arrow.down", title: "配置导入与导出", detail: "备份全局按键、鼠标设置、键位方案、Harness 绑定、组合动作和常用语。") {
                    HStack(spacing: SettingsStyle.Spacing.inline) {
                        Button("导出配置") { if let url = FilePanels.chooseConfigurationDestination() { model.exportConfiguration(to: url) } }
                        Button("导入配置") { if let url = FilePanels.chooseConfigurationSource() { model.importConfiguration(from: url) } }
                        Button("恢复替换前配置") { model.previewConfigurationRecovery() }
                            .disabled(model.configurationRecoveryDate == nil)
                            .help(model.configurationRecoveryDate.map {
                                "恢复 \($0.formatted(date: .abbreviated, time: .shortened)) 保存的配置"
                            } ?? "首次替换配置后可恢复，重启应用后仍保留")
                    }
                }
                .id(Self.configurationSectionID)
                Divider()
                SettingsPreference(symbol: "power", title: "启动行为") {
                    HStack(spacing: SettingsStyle.Spacing.groups) {
                        Toggle("登录时启动", isOn: Binding(get: { model.loginEnabled }, set: model.setLoginEnabled))
                        Toggle("启动时打开主面板", isOn: $model.openAtLaunch)
                    }
                    .controlSize(.small)
                    .font(SettingsStyle.Typography.body)
                }
                Divider()
                SettingsPreference(symbol: "dock.rectangle", title: "在 Dock 中显示应用图标", detail: "隐藏后仍可从菜单栏打开设置。") {
                    Toggle("显示 Dock 图标", isOn: $model.showDockIcon).labelsHidden()
                }
                Divider()
                SettingsPreference(symbol: "textformat.abc", title: "显示键位方案前缀", detail: "显示方案所属遥控器的固定前缀；隐藏不影响已保存的方案。") {
                    Toggle("显示键位方案前缀", isOn: $model.showKeyProfilePrefix).labelsHidden()
                }
                Divider()
                SettingsPreference(symbol: "globe", title: "应用语言") {
                    Text("简体中文").font(SettingsStyle.Typography.body).foregroundStyle(SettingsStyle.secondaryText)
                }
                Divider()
                SettingsPreference(symbol: "circle.lefthalf.filled", title: "主题模式", detail: "更改窗口与弹窗的明暗外观。") {
                    Picker("主题模式", selection: $model.themeMode) {
                        ForEach(AppThemeMode.allCases) { mode in
                            Text(mode.title).tag(mode)
                        }
                    }
                    .labelsHidden().pickerStyle(.segmented).frame(width: 240)
                }
                Divider()
                SettingsPreference(symbol: "paintpalette", title: "颜色模式", detail: "用于选中项、主要操作和按键反馈。") {
                    ColorModePicker(selection: $model.colorMode)
                        .frame(width: 240)
                }
                Divider()
                SettingsPreference(symbol: "arrow.counterclockwise.circle", title: "首次使用", detail: "逐步检查权限、遥控器连接和语音输入，可随时继续未完成的设置。") {
                    Button(model.setup.completed ? "重新运行设置向导" : "继续设置向导") { model.setup.present() }
                }
            }
            .toggleStyle(SettingsSwitchStyle(tint: model.colorMode.actionTint))
            SettingsPanel("诊断与支持", symbol: "stethoscope") {
                HStack(spacing: SettingsStyle.Spacing.inline) {
                    Text("复制权限和连接状态，帮助排查问题。").font(SettingsStyle.Typography.body).foregroundStyle(SettingsStyle.secondaryText)
                    Spacer(minLength: SettingsStyle.Spacing.groups)
                    Button("复制诊断信息") { model.copyDiagnostics() }
                    Button("刷新状态") { model.refreshPermissions() }
                    Button("提交反馈") { feedbackVisible = true }
                }
            }
        }
        .sheet(isPresented: $feedbackVisible) { FeedbackSheet(model: model) }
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
        .accessibilityLabel("颜色模式")
        .accessibilityValue(selection.title)
        .accessibilityIdentifier("settings-color-mode")
    }
}

private struct AppUpdateSettingsView: View {
    @ObservedObject var model: AppUpdateModel

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
            HStack(spacing: SettingsStyle.Spacing.inline) {
                Button("检查更新", action: model.checkForUpdates)
                    .disabled(!model.canCheckForUpdates)
                Button("版本历史") { NSWorkspace.shared.open(AppInfo.history) }
                Spacer(minLength: 0)
                Toggle("包含预发布版", isOn: $model.includesPrereleases)
                    .toggleStyle(.checkbox)
                    .controlSize(.regular)
                    .fixedSize()
                    .help("检查更新时包含预发布版，可能存在尚未解决的问题")
            }.controlSize(.small)
            HStack(spacing: SettingsStyle.Spacing.inline) {
                Toggle("自动检查更新", isOn: Binding(
                    get: { model.automaticallyChecksForUpdates },
                    set: model.setAutomaticallyChecksForUpdates
                ))
                .toggleStyle(.checkbox)
                .disabled(!model.isConfigured)
                .fixedSize()
                Text(model.lastUpdateCheckDate.map {
                    "上次检查：\($0.formatted(date: .abbreviated, time: .shortened))"
                } ?? "尚未检查更新")
                .foregroundStyle(SettingsStyle.secondaryText)
                .fixedSize(horizontal: false, vertical: true)
            }
        }.font(SettingsStyle.Typography.caption)
    }
}
