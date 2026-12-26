import SwiftUI

struct GlobalButtonsPanel: View {
    @ObservedObject var model: RemoteDashboardModel

    var body: some View {
        SettingsPanel("全局按键 · 当前遥控器", symbol: "globe") {
            let voiceHint = model.remoteProfile.supportsVoiceInput ? "语音键固定用于语音触发。" : ""
            Text("仅对当前遥控器的所有方案和应用生效。前三项固定保留，默认为\(defaultButtons)。第一项必选，后两项可留空。可继续增加全局按键，各项按键不能重复。动作在「按键」页配置。\(voiceHint)")
                .font(SettingsStyle.Typography.body).foregroundStyle(SettingsStyle.secondaryText)

            VStack(spacing: 8) {
                ForEach(Array(model.globalButtons.buttons.enumerated()), id: \.element.id) { index, button in
                    HStack(spacing: SettingsStyle.Spacing.inline) {
                        Label(button.input.map(model.remoteProfile.label(for:)) ?? "未设置按键",
                              systemImage: button.input?.symbol ?? "questionmark.circle")
                            .font(.system(size: 13, weight: .medium))
                            .foregroundStyle(button.input == nil ? .secondary : .primary)
                            .frame(width: 180, alignment: .leading)

                        Spacer(minLength: 18)

                        Picker("全局按键 \(index + 1)", selection: Binding<ControllerInput?>(
                            get: { model.globalButtons.buttons.indices.contains(index) ? model.globalButtons.buttons[index].input : nil },
                            set: { model.setGlobalInput($0, at: index) }
                        )) {
                            if index > 0 {
                                Text("未设置").tag(nil as ControllerInput?)
                            }
                            ForEach(model.globalInputChoices(at: index), id: \.self) { input in
                                Text(model.remoteProfile.label(for: input)).tag(Optional(input))
                            }
                        }
                        .labelsHidden()
                        .frame(width: 180)
                        .help("选择全局按键，在「按键」页配置动作")

                        if index >= GlobalButtonSettings.requiredButtonCount {
                            Button(role: .destructive) {
                                model.removeGlobalButton(at: index)
                            } label: {
                                Image(systemName: "trash")
                                    .font(.system(size: 15, weight: .medium))
                                    .foregroundStyle(SettingsStyle.errorColor)
                            }
                            .buttonStyle(.borderless)
                            .frame(width: 24, height: 24)
                            .help("删除此全局按键")
                        } else {
                            Color.clear.frame(width: 24, height: 20)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }

                Button {
                    model.addGlobalButton()
                } label: {
                    Label("增加全局按键", systemImage: "plus")
                        .font(.system(size: 13, weight: .medium))
                }
                .buttonStyle(.borderless)
                .foregroundStyle(Color.accentColor)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    private var defaultButtons: String {
        switch model.remoteProfile.adapter {
        case .xiaomi: "电源键、主页键、TV 键"
        case .chromecast: "电源键、主页键、输入源键"
        case .siriRemote: "电源键、TV 键、播放 / 暂停键"
        case .g10sProBT: "电源键、\(model.remoteProfile.label(for: .home))、播放 / 暂停键"
        }
    }
}
