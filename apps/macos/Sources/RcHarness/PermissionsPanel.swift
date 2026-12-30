import AppKit
import ApplicationServices
import AVFoundation
import SwiftUI

@MainActor
struct PermissionsPanel: View {
    @Environment(\.settingsSuccessColor) private var successColor
    @ObservedObject var model: RemoteDashboardModel

    var body: some View {
        SettingsPanel(tr("权限", "Permissions"), symbol: "shield.lefthalf.filled", spacing: SettingsStyle.Spacing.controls) {
            permissionRow(tr("蓝牙", "Bluetooth"), detail: model.requiresBluetoothPermission ? tr("连接遥控器及其语音服务", "Connect to the remote and its voice service.") : tr("在系统蓝牙设置中配对遥控器", "Pair your remote in Bluetooth settings."),
                          symbol: "antenna.radiowaves.left.and.right", granted: model.bluetoothGranted,
                          required: model.requiresBluetoothPermission) {
                openSystemSettings("x-apple.systempreferences:com.apple.BluetoothSettings")
            }
            Divider()
            permissionRow(tr("输入监控", "Input Monitoring"), detail: tr("接收遥控器的普通按键", "Receive button presses from the remote."), symbol: "keyboard", granted: model.inputGranted) {
                if !CGRequestListenEventAccess() { openSystemSettings("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent") }
            }
            Divider()
            permissionRow(tr("辅助功能", "Accessibility"), detail: tr("向当前 App 发送键盘与鼠标操作", "Send keyboard and mouse input to the active app."), symbol: "hand.raised", granted: model.accessibilityGranted) {
                let key = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
                _ = AXIsProcessTrustedWithOptions([key: true] as CFDictionary)
                openSystemSettings("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            }
            if model.remoteProfile.supportsRemoteMicrophone {
                Divider()
                permissionRow(tr("麦克风", "Microphone"), detail: model.useRemoteMicrophone ? tr("将遥控器语音写入回环设备", "Route audio from the remote to the virtual microphone.") : tr("当前使用目标工具选择的麦克风", "Using the microphone selected in your dictation app."),
                              symbol: "mic", granted: model.microphoneGranted, required: model.useRemoteMicrophone) {
                    if AVCaptureDevice.authorizationStatus(for: .audio) == .notDetermined {
                        AVCaptureDevice.requestAccess(for: .audio) { _ in DispatchQueue.main.async { model.refreshPermissions() } }
                    } else { openSystemSettings("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone") }
                }
            }
        }
    }

    private func permissionRow(_ title: String, detail: String, symbol: String, granted: Bool,
                               required: Bool = true, action: @escaping () -> Void) -> some View {
        let buttonWidth: CGFloat = 84
        let titleForStatus = required ? (granted ? tr("已授权", "Granted") : tr("待授权", "Required")) : tr("无需授权", "Not needed")
        let color: Color = required ? (granted ? successColor : SettingsStyle.warningColor) : .secondary
        return SettingsPreference(symbol: symbol, title: title, detail: detail) {
            HStack(spacing: SettingsStyle.Spacing.controls) {
                SettingsStatus(title: titleForStatus, color: color)
                if required {
                    Button(granted ? tr("系统设置", "Settings") : tr("前往授权", "Allow"), action: action)
                        .buttonStyle(SettingsActionButtonStyle(tint: model.colorMode.actionTint, prominent: !granted))
                        .frame(width: buttonWidth)
                        .accessibilityLabel(granted ? tr("打开\(title)系统设置", "Open \(title) settings") : tr("授权\(title)", "Allow \(title)"))
                } else {
                    Color.clear.frame(width: buttonWidth, height: 1).accessibilityHidden(true)
                }
            }
        }
    }
}
