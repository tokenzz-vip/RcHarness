import AppKit
import ApplicationServices
import AVFoundation
import SwiftUI

@MainActor
struct PermissionsPanel: View {
    @Environment(\.settingsSuccessColor) private var successColor
    @ObservedObject var model: RemoteDashboardModel

    var body: some View {
        SettingsPanel("权限", symbol: "shield.lefthalf.filled", spacing: SettingsStyle.Spacing.controls) {
            permissionRow("蓝牙", detail: model.remoteProfile.supportsBLEVoice ? "连接遥控器及其语音服务" : "在系统蓝牙设置中配对遥控器",
                          symbol: "antenna.radiowaves.left.and.right", granted: model.bluetoothGranted,
                          required: model.remoteProfile.supportsBLEVoice) {
                openSystemSettings("x-apple.systempreferences:com.apple.BluetoothSettings")
            }
            Divider()
            permissionRow("输入监控", detail: "接收遥控器的普通按键", symbol: "keyboard", granted: model.inputGranted) {
                if !CGRequestListenEventAccess() { openSystemSettings("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent") }
            }
            Divider()
            permissionRow("辅助功能", detail: "向当前 App 发送键盘与鼠标操作", symbol: "hand.raised", granted: model.accessibilityGranted) {
                let key = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
                _ = AXIsProcessTrustedWithOptions([key: true] as CFDictionary)
                openSystemSettings("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            }
            if model.remoteProfile.supportsVoiceInput {
                Divider()
                permissionRow("麦克风", detail: model.useRemoteMicrophone ? "将遥控器语音写入回环设备" : "当前使用目标工具选择的麦克风",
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
        let titleForStatus = required ? (granted ? "已授权" : "待授权") : "无需授权"
        let color: Color = required ? (granted ? successColor : SettingsStyle.warningColor) : .secondary
        return SettingsPreference(symbol: symbol, title: title, detail: detail) {
            HStack(spacing: SettingsStyle.Spacing.controls) {
                SettingsStatus(title: titleForStatus, color: color)
                if required {
                    Button(granted ? "系统设置" : "前往授权", action: action)
                        .buttonStyle(SettingsActionButtonStyle(tint: model.colorMode.actionTint, prominent: !granted))
                        .frame(width: buttonWidth)
                        .accessibilityLabel(granted ? "打开\(title)系统设置" : "授权\(title)")
                } else {
                    Color.clear.frame(width: buttonWidth, height: 1).accessibilityHidden(true)
                }
            }
        }
    }
}
