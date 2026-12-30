extension RemoteDashboardModel {
    var microphoneInstallTitle: String {
        if microphoneUpdateAvailable { return tr("更新麦克风组件", "Update microphone") }
        return microphoneComponentPresent ? tr("重新安装麦克风组件", "Reinstall microphone") : tr("安装麦克风组件", "Install microphone")
    }
}

/// Shared guidance for the receiver path, independent of the system default input.
enum VoiceSetupGuidance {
    static var siriRemote: String {
        tr("Siri Remote 仅支持长按模式。按住侧面的 Siri 键说话，松开结束。", "Siri Remote supports only hold mode. Hold the side button to speak and release to stop.")
    }
    static var siriHold: String {
        tr("按住侧面的 Siri 键，对着遥控器说话，松开结束。", "Hold the Siri button on the side and speak into the remote. Release to stop.")
    }
    static var selectReceiver: String {
        tr("在目标语音应用的麦克风设置中，选择上方接收设备。", "Choose this receiver as the microphone in your voice app.")
    }
    static var checkInputLevel: String {
        tr("发送测试音时，在目标语音应用的麦克风设置中查看输入电平；无需从扬声器听到声音。",
            "Watch the microphone level in your voice app while the test tone plays. You don’t need to hear it through the speakers.")
    }
    static var systemDefault: String {
        tr("仅当目标应用使用系统默认输入时，才需要在系统声音设置中选择同一设备。", "Select the same receiver in Sound settings only if your voice app uses the system default input.")
    }
    static var permissions: String {
        tr("按键映射需要输入监控和辅助功能权限，请在「设置 → 权限」中开启。", "Button mapping requires Input Monitoring and Accessibility. Allow both in Settings → Permissions.")
    }

    static func installationComplete(receiverName: String?) -> String {
        let receiver = receiverName.map { tr("当前接收设备：\($0)。\n\n", "Current receiver: \($0)\n\n") } ?? ""
        return receiver + tr("在「连接与语音」确认接收设备，再到目标语音应用的麦克风设置中选择同一设备。\n\n",
            "Check the receiver in Connection and choose it as the microphone in your voice app.\n\n") + checkInputLevel
    }
}
