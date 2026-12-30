enum SiriMicrophoneAction {
    case cancel, disable, install, approve, recheck, live

    var title: String {
        switch self {
        case .cancel: tr("取消授权", "Cancel authorization")
        case .disable: tr("停用麦克风", "Disable microphone")
        case .install: tr("安装并启用", "Install and enable")
        case .approve: tr("打开登录项与扩展", "Open Login Items & Extensions")
        case .recheck: tr("重新检查配置", "Check again")
        case .live: tr("启用麦克风", "Enable microphone")
        }
    }

    @MainActor
    static func primary(status: SiriMicrophoneStatus, service: SiriServiceRegistration.State,
                        conflict: Bool) -> Self {
        if status.authorizing { return .cancel }
        if status == .liveReady { return .disable }
        switch service {
        case .absent: return .install
        case .pending: return .approve
        case .enabled: return conflict ? .recheck : .live
        }
    }
}

extension RemoteDashboardModel {
    func setSiriAttaching(_ attaching: Bool) {
        siriService.attaching = attaching
        guard !attaching, pausedSiriProfile == nil, !voiceReady else { return }
        siriService.waitForLiveRestore(ifPending: true)
        siriService.checkConfiguration()
    }

    private var anotherSiriRemoteIsConnected: Bool {
        !isConnected && availableRemoteProfiles.contains {
            $0.adapter == .siriRemote && isRemoteConnected($0)
        }
    }

    var siriCaptureRequirement: String? {
        if anotherSiriRemoteIsConnected { return tr("请切换到已连接的 Siri Remote。", "Switch to the connected Siri Remote.") }
        if !isConnected { return tr("请先连接 Siri Remote。", "Connect your Siri Remote first.") }
        if operationMode != .mapping { return tr("请先开启遥控器映射。", "Enable button mapping first.") }
        if !inputGranted || !accessibilityGranted || !microphoneGranted {
            return tr("请先允许输入监控、辅助功能和麦克风访问。", "Allow Input Monitoring, Accessibility, and Microphone access first.")
        }
        return nil
    }

    var siriLiveHint: String {
        let detail = pausedSiriProfile == nil ? SiriMicrophoneStatus.liveReady.detail
            : tr("实时诊断已启用。退出应用后仍会保留，可在此结束。", "Live diagnostics remain on after you quit. Turn them off here.")
        guard remoteProfile.adapter == .siriRemote, !anotherSiriRemoteIsConnected,
              let requirement = siriCaptureRequirement else { return detail }
        return detail + tr("\n暂时无法收音。", "\nAudio input is unavailable. ") + requirement
    }

    var canPrepareSiriMicrophone: Bool {
        remoteProfile.adapter == .siriRemote && operationMode == .mapping && isConnected
            && inputGranted && accessibilityGranted && microphoneGranted
            && !voiceReady && !siriMicrophoneAuthorizing && !audioBusy
            && !siriService.clearing && !siriService.restoring && !siriService.attaching
    }

    var canEnableSiriLive: Bool {
        pausedSiriProfile == nil && canPrepareSiriMicrophone && siriService.status == .enabled
            && siriService.conflict == nil
    }

    func confirmSiriActivation(install: Bool) {
        guard pausedSiriProfile == nil, canPrepareSiriMicrophone else { return }
        siriService.refresh()
        if install && siriService.status == .absent {
            siriService.installForActivation(for: remoteProfile)
            continueSiriInstallation()
        } else {
            enableConfirmedSiriMicrophone()
        }
    }

    func continueSiriInstallation() {
        guard pausedSiriProfile == nil, canPrepareSiriMicrophone else {
            siriService.cancelInstallation()
            return
        }
        guard siriService.takeInstalledActivation(for: remoteProfile) else { return }
        enableConfirmedSiriMicrophone()
    }

    private func enableConfirmedSiriMicrophone() {
        guard canEnableSiriLive else { return }
        siriService.checkConfiguration()
        guard siriService.conflict == nil else { return }
        siriService.reset()
        onSiriLiveEnable?()
    }

    /// Any connected Siri Remote can reuse a confirmed session. Never start a new one here.
    func resumePausedSiriMicrophone(using voice: SiriRemoteVoiceController) {
        guard pausedSiriProfile != nil else { return }
        siriService.refresh()
        guard siriService.status == .enabled, canPrepareSiriMicrophone,
              !setup.isPresented || setup.step == .remote else { return }
        voice.resumeLive(for: remoteProfile)
    }
}
