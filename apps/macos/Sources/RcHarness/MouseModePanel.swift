import SwiftUI

private extension SiriTapRegion {
    var location: String {
        switch self {
        case .left: "外圈左侧"
        case .right: "外圈右侧"
        case .up: "外圈上方"
        case .down: "外圈下方"
        case .center: "中央圆盘"
        case .global: "触控面任意位置"
        }
    }
}

@MainActor
struct MouseModePanel: View {
    @ObservedObject var model: RemoteDashboardModel

    private enum ClickChoice: Hashable {
        case button(ControllerInput?)
        case tap(SiriTapRegion)
    }

    private var instructions: String {
        if model.remoteProfile.adapter == .g10sProBT {
            return "按住方向键移动指针。开启遥控器自带的飞鼠时，OK 键由系统处理。关闭飞鼠后可恢复 OK 键映射。"
        }
        guard model.remoteProfile.adapter == .siriRemote else {
            return "按住方向键移动指针。左右键可选未设为全局按键的实体键，方向键和语音键除外。"
        }
        let settings = model.mouseSettings
        if let left = settings.leftTap, let right = settings.rightTap {
            if left == .global {
                return "滑动可移动指针。轻触\(right.location)可右击，轻触其他位置可左击。"
            }
            let rightLocation = right == .global ? "其他位置" : right.location
            return "滑动可移动指针。轻触\(left.location)可左击，轻触\(rightLocation)可右击。"
        }
        if let region = settings.leftTap ?? settings.rightTap {
            let click = settings.leftTap != nil ? "左击" : "右击"
            let confirm = settings.pointerAction(for: .buttonA, mapping: model.effectiveMapping)
            let hint = confirm == nil ? "按下确认键仍执行原有映射。" : ""
            return "滑动可移动指针。轻触\(region.location)可\(click)，无需按下。\(hint)"
        }
        return "滑动或按住方向键移动指针。鼠标左右键都可选轻触或实体键。按住实体左键并滑动可拖动。"
    }

    var body: some View {
        SettingsPanel("鼠标模式设置", symbol: "computermouse") {
            HStack(spacing: SettingsStyle.Spacing.groups) {
                clickPicker(.left)
                clickPicker(.right)
            }
            Text(instructions)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: SettingsStyle.Spacing.controls) {
                Text("指针速度")
                Slider(value: Binding(
                    get: { Double(model.mouseSettings.speed) },
                    set: { value in
                        var settings = model.mouseSettings
                        settings.speed = Int(value.rounded())
                        model.setMouseSettings(settings)
                    }
                ), in: Double(RemoteMouseSettings.speedRange.lowerBound)...Double(RemoteMouseSettings.speedRange.upperBound)) {
                    Text("指针速度")
                }
                    .labelsHidden()
                    .accessibilityValue(Text("\(model.mouseSettings.speed)"))
                Text("\(model.mouseSettings.speed)")
                    .monospacedDigit()
                    .frame(minWidth: 26, alignment: .trailing)
                    .accessibilityHidden(true)
            }
            Button(model.mouseModeEnabled ? "退出鼠标模式" : "进入鼠标模式") {
                model.onSetMouseMode?(!model.mouseModeEnabled)
            }
            .disabled(model.operationMode != .mapping)
            .help("启用遥控器映射后可进入鼠标模式")
            .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .font(SettingsStyle.Typography.body)
    }

    private func clickPicker(_ side: RemoteMouseSettings.Side) -> some View {
        let title = side == .left ? "鼠标左键" : "鼠标右键"
        let button: WritableKeyPath<RemoteMouseSettings, ControllerInput?> = side == .left ? \.leftClick : \.rightClick
        let tap: WritableKeyPath<RemoteMouseSettings, SiriTapRegion?> = side == .left ? \.leftTap : \.rightTap
        let choices = model.mouseSettings.clickChoices(for: side, profile: model.remoteProfile, globals: model.globalButtons)
        return HStack(spacing: SettingsStyle.Spacing.controls) {
            Text(title)
            Picker(title, selection: Binding<ClickChoice>(
                get: {
                    if let region = model.mouseSettings[keyPath: tap] { return .tap(region) }
                    return .button(model.mouseSettings[keyPath: button])
                },
                set: { choice in
                    var settings = model.mouseSettings
                    // Recheck the current bindings in case the menu was already open.
                    let available = settings.clickChoices(for: side, profile: model.remoteProfile, globals: model.globalButtons)
                    switch choice {
                    case .tap(let region):
                        guard available.taps.contains(region) else { return }
                        settings[keyPath: tap] = region
                    case .button(let input):
                        if let input, !available.buttons.contains(input) { return }
                        settings[keyPath: button] = input
                    }
                    model.setMouseSettings(settings)
                }
            )) {
                Text("未设置").tag(ClickChoice.button(nil))
                if !choices.taps.isEmpty {
                    Divider()
                    ForEach(choices.taps, id: \.self) { region in
                        Text(region.label).tag(ClickChoice.tap(region))
                    }
                    Divider()
                }
                ForEach(choices.buttons, id: \.self) { input in
                    Text(model.remoteProfile.label(for: input)).tag(ClickChoice.button(input))
                }
            }
            .labelsHidden()
            .frame(maxWidth: .infinity)
        }
    }
}
