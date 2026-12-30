import SwiftUI

@MainActor
struct ActionNoticeBanner: View {
    @Environment(\.settingsSuccessColor) private var successColor
    let notice: ActionNotice
    let count: Int
    let onDismiss: () -> Void
    let onNext: () -> Void
    let onRecovery: (ActionNotice.RecoveryAction) -> Void
    let onCopy: () -> Void
    @State private var detailsExpanded = false
    @State private var copied = false

    init(notice: ActionNotice, count: Int, onDismiss: @escaping () -> Void,
         onNext: @escaping () -> Void, onRecovery: @escaping (ActionNotice.RecoveryAction) -> Void,
         onCopy: @escaping () -> Void, initiallyExpanded: Bool = false) {
        self.notice = notice
        self.count = count
        self.onDismiss = onDismiss
        self.onNext = onNext
        self.onRecovery = onRecovery
        self.onCopy = onCopy
        _detailsExpanded = State(initialValue: initiallyExpanded)
    }

    private var color: Color {
        switch notice.level {
        case .success: successColor
        case .information: .accentColor
        case .warning: SettingsStyle.warningColor
        case .error: SettingsStyle.errorColor
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsStyle.Spacing.inline) {
            HStack(spacing: SettingsStyle.Spacing.inline) {
                Label(notice.level.title, systemImage: notice.level.symbol)
                    .font(SettingsStyle.Typography.body.weight(.semibold)).foregroundStyle(color)
                Spacer(minLength: 8)
                if count > 1 {
                    Button(tr("另有 \(count - 1) 条提示", "\(count - 1) more"), action: onNext)
                        .font(SettingsStyle.Typography.caption).buttonStyle(.link)
                        .accessibilityHint(tr("切换提示，未关闭的失败仍会保留", "Next notice. Unresolved errors stay in the list."))
                }
                Button(action: onDismiss) { Image(systemName: "xmark") }
                    .buttonStyle(.plain).help(tr("关闭提示", "Dismiss")).accessibilityLabel(tr("关闭提示", "Dismiss"))
            }
            if detailsExpanded {
                ScrollView {
                    Text(notice.message)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .fixedSize(horizontal: false, vertical: true)
                        .textSelection(.enabled)
                }
                .frame(height: 180)
            } else {
                Text(notice.message).lineLimit(3).textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack(spacing: SettingsStyle.Spacing.controls) {
                Button(detailsExpanded ? tr("收起详情", "Hide details") : tr("展开详情", "Show details")) { detailsExpanded.toggle() }
                    .accessibilityValue(detailsExpanded ? tr("已展开", "Expanded") : tr("已收起", "Collapsed"))
                Button(copied ? tr("已复制", "Copied") : tr("复制详情", "Copy details")) { onCopy(); copied = true }
                Spacer(minLength: 0)
            }
            .buttonStyle(.link)
            if let action = notice.recoveryAction {
                Button(action.title) { onRecovery(action) }
                    .controlSize(.small)
            }
        }
        .font(SettingsStyle.Typography.body)
        .padding(SettingsStyle.controlPadding)
        .frame(maxWidth: 420, alignment: .leading)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: SettingsStyle.panelRadius))
        .overlay { RoundedRectangle(cornerRadius: SettingsStyle.panelRadius).strokeBorder(color.opacity(0.3)) }
        .shadow(color: .black.opacity(0.16), radius: 14, y: 5)
    }
}
