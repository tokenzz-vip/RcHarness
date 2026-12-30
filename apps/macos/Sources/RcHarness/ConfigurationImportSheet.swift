import SwiftUI

@MainActor
struct ConfigurationImportSheet: View {
    @ObservedObject var model: RemoteDashboardModel
    let preview: ConfigurationImportPreview
    @State private var commitError: String?

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.sections) {
            VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
                Text(preview.isRecovery ? tr("恢复替换前配置", "Restore previous settings") : tr("导入配置", "Import settings"))
                    .font(SettingsStyle.Typography.dialogTitle)
                Text(preview.source).font(SettingsStyle.Typography.body).foregroundStyle(.secondary)
                    .lineLimit(1).truncationMode(.middle).help(preview.source)
                Text(tr("将替换各遥控器的全局按键、鼠标设置、键位方案及应用绑定，以及共用的组合动作、常用语和五向分配。", "This replaces global buttons, mouse settings, profiles and app bindings for each remote, along with shared macros, phrases and directional pad assignments."))
                    .font(SettingsStyle.Typography.body).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Grid(alignment: .leading, horizontalSpacing: SettingsStyle.Spacing.sections, verticalSpacing: 10) {
                GridRow {
                    Text(tr("替换范围", "Items to replace")).gridColumnAlignment(.leading)
                    Text(tr("当前", "Current")).gridColumnAlignment(.trailing)
                    Text(preview.isRecovery ? tr("恢复后", "Restored") : tr("导入后", "Imported")).gridColumnAlignment(.trailing)
                }.font(SettingsStyle.Typography.caption.weight(.medium)).foregroundStyle(.secondary)
                Divider().gridCellUnsizedAxes(.horizontal)
                countRow(tr("遥控器配置（含全局按键）", "Remotes (including global buttons)"), preview.current.remotes, preview.prepared.counts.remotes)
                countRow(tr("按键方案", "Profiles"), preview.current.profiles, preview.prepared.counts.profiles)
                countRow(tr("应用", "Apps"), preview.current.harnesses, preview.prepared.counts.harnesses)
                countRow(tr("应用绑定", "App bindings"), preview.current.bindings, preview.prepared.counts.bindings)
                countRow(tr("组合动作", "Macros"), preview.current.macros, preview.prepared.counts.macros)
                countRow(tr("常用语", "Phrases"), preview.current.phrases, preview.prepared.counts.phrases)
                countRow(tr("五向分配", "Pad assignments"), preview.current.assignments, preview.prepared.counts.assignments)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(SettingsStyle.panelPadding)
            .background(SettingsStyle.subtle, in: RoundedRectangle(cornerRadius: SettingsStyle.panelRadius))
            if preview.prepared.isLegacy || !preview.prepared.notices.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    if preview.prepared.isLegacy {
                        Text(tr("此备份未包含分型号配置，仅导入当前遥控器；其他型号将使用默认配置。", "This backup has no per-model settings. It applies only to the selected remote. Other models will use defaults."))
                    }
                    ForEach(preview.prepared.notices, id: \.self) { Text($0) }
                }
                .font(SettingsStyle.Typography.caption).foregroundStyle(SettingsStyle.warningColor)
                .fixedSize(horizontal: false, vertical: true)
            }
            Text(tr("替换前会自动保存当前配置，可从设置中的“恢复替换前配置”找回，重启后仍可恢复。每次替换保留最近一份备份。", "Your current settings are backed up automatically. Restore them from Settings, even after a restart. Only the latest backup is kept."))
                .font(SettingsStyle.Typography.caption).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            if let commitError {
                Text(commitError).font(SettingsStyle.Typography.body).foregroundStyle(SettingsStyle.errorColor)
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
            }
            HStack {
                Spacer()
                Button(tr("取消", "Cancel")) { model.cancelConfigurationImport() }
                    .keyboardShortcut(.cancelAction)
                Button(preview.isRecovery ? tr("恢复配置", "Restore") : tr("替换配置", "Replace")) {
                    do {
                        try model.confirmConfigurationImport(preview.id)
                    } catch {
                        commitError = (error as? SettingsBackupError)?.localizedDescription
                            ?? tr("无法保存配置及恢复备份，当前配置未更改。请重试。\n", "Couldn’t save the settings and recovery backup. Your settings are unchanged. Try again.\n") + error.localizedDescription
                        model.postNotice(commitError ?? error.localizedDescription, level: .error,
                            recoveryAction: .configuration,
                            source: preview.isRecovery ? .configurationRecovery : .configurationImport)
                        Log.settings.error("Configuration replacement failed: \(error.localizedDescription, privacy: .public)")
                    }
                }
                .buttonStyle(.borderedProminent)
            }
        }
        .padding(SettingsStyle.pagePadding)
        .frame(width: 528)
        .fixedSize(horizontal: false, vertical: true)
    }

    private func countRow(_ title: String, _ current: Int, _ incoming: Int) -> some View {
        GridRow {
            Text(title).frame(maxWidth: .infinity, alignment: .leading)
            Text("\(current)").foregroundStyle(.secondary)
            Text("\(incoming)").fontWeight(.medium)
        }
        .font(SettingsStyle.Typography.body).monospacedDigit()
    }
}
