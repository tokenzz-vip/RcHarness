import SwiftUI

private extension SiriTapRegion {
    var location: String {
        switch self {
        case .left: tr("外圈左侧", "the left edge")
        case .right: tr("外圈右侧", "the right edge")
        case .up: tr("外圈上方", "the top edge")
        case .down: tr("外圈下方", "the bottom edge")
        case .center: tr("中央圆盘", "the center")
        case .global: tr("触控面任意位置", "anywhere")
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
            return tr("按住方向键移动指针。开启遥控器自带的飞鼠时，OK 键由系统处理。关闭飞鼠后可恢复 OK 键映射。",
                "Hold a direction button to move the pointer. When the air mouse is on, macOS handles OK. Turn it off to restore your OK mapping.")
        }
        guard model.remoteProfile.adapter == .siriRemote else {
            return tr("按住方向键移动指针。左右键可选未设为全局按键的实体键，方向键和语音键除外。",
                "Hold a direction button to move the pointer. Assign clicks to any physical button except direction, voice, and global buttons.")
        }
        let settings = model.mouseSettings
        if let left = settings.leftTap, let right = settings.rightTap {
            if left == .global {
                return tr("滑动可移动指针。轻触\(right.location)可右击，轻触其他位置可左击。",
                    "Swipe to move the pointer. Tap \(right.location) to right-click, or anywhere else to left-click.")
            }
            let rightLocation = right == .global ? tr("其他位置", "anywhere else") : right.location
            return tr("滑动可移动指针。轻触\(left.location)可左击，轻触\(rightLocation)可右击。",
                "Swipe to move the pointer. Tap \(left.location) to left-click or \(rightLocation) to right-click.")
        }
        if let region = settings.leftTap ?? settings.rightTap {
            let click = settings.leftTap != nil ? tr("左击", "left-click") : tr("右击", "right-click")
            let confirm = settings.pointerAction(for: .buttonA, mapping: model.effectiveMapping)
            let hint = confirm == nil ? tr("按下确认键仍执行原有映射。", " Pressing OK still runs its assigned action.") : ""
            return tr("滑动可移动指针。轻触\(region.location)可\(click)，无需按下。\(hint)",
                "Swipe to move the pointer. Tap \(region.location) to \(click) without pressing down.\(hint)")
        }
        return tr("滑动或按住方向键移动指针。鼠标左右键都可选轻触或实体键。按住实体左键并滑动可拖动。",
            "Swipe or hold a direction button to move the pointer. Assign taps or buttons to either click. To drag, hold the left-click button and swipe.")
    }

    var body: some View {
        SettingsPanel(tr("鼠标模式设置", "Mouse settings"), symbol: "computermouse") {
            HStack(spacing: SettingsStyle.Spacing.groups) {
                clickPicker(.left)
                clickPicker(.right)
            }
            Text(instructions)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: SettingsStyle.Spacing.controls) {
                Text(tr("指针速度", "Pointer speed"))
                Slider(value: Binding(
                    get: { Double(model.mouseSettings.speed) },
                    set: { value in
                        var settings = model.mouseSettings
                        settings.speed = Int(value.rounded())
                        model.setMouseSettings(settings)
                    }
                ), in: Double(RemoteMouseSettings.speedRange.lowerBound)...Double(RemoteMouseSettings.speedRange.upperBound)) {
                    Text(tr("指针速度", "Pointer speed"))
                }
                    .labelsHidden()
                    .accessibilityValue(Text("\(model.mouseSettings.speed)"))
                Text("\(model.mouseSettings.speed)")
                    .monospacedDigit()
                    .frame(minWidth: 26, alignment: .trailing)
                    .accessibilityHidden(true)
            }
            Button(model.mouseModeEnabled ? tr("退出鼠标模式", "Exit mouse mode") : tr("进入鼠标模式", "Enter mouse mode"), action: model.toggleMouseMode)
                .disabled(model.operationMode != .mapping)
                .help(tr("启用遥控器映射后可进入鼠标模式", "Enable mapping to use mouse mode"))
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .font(SettingsStyle.Typography.body)
    }

    private func clickPicker(_ side: RemoteMouseSettings.Side) -> some View {
        let title = side == .left ? tr("鼠标左键", "Left click") : tr("鼠标右键", "Right click")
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
                Text(tr("未设置", "Not set")).tag(ClickChoice.button(nil))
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
