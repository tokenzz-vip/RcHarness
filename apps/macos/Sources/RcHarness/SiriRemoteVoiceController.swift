import Foundation
import SiriRemoteSupport

enum SiriMicrophoneStatus: Equatable {
    case disabled, checking, waitingForAdmin, waitingForService, cancelled, liveReady
    case needsConfirmation(String), authorizationFailed(String), audioFailed(String)

    var title: String {
        switch self {
        case .disabled: tr("未启用", "Disabled")
        case .checking: tr("检查中", "Checking…")
        case .waitingForAdmin: tr("等待管理员验证", "Awaiting admin approval")
        case .waitingForService: tr("等待蓝牙服务确认", "Waiting for Bluetooth")
        case .cancelled: tr("已取消", "Canceled")
        case .liveReady: tr("实时诊断已启用", "Live diagnostics on")
        case .needsConfirmation: tr("待手动启用", "Enable manually")
        case .authorizationFailed: tr("蓝牙授权未通过", "Bluetooth access denied")
        case .audioFailed: tr("收音失败", "Audio input failed")
        }
    }

    var detail: String {
        switch self {
        case .disabled: tr("遥控器麦克风未启用", "Remote microphone disabled")
        case .checking: tr("正在检查蓝牙诊断授权", "Checking authorization for Bluetooth diagnostics")
        case .waitingForAdmin: tr("请在系统弹窗中确认管理员身份", "Confirm administrator access in the system dialog")
        case .waitingForService: tr("已提交蓝牙诊断授权，正在等待系统确认", "Waiting for macOS to confirm authorization for Bluetooth diagnostics")
        case .cancelled: tr("已取消蓝牙诊断授权。", "Authorization for Bluetooth diagnostics was canceled.")
        case .liveReady: tr("实时诊断已启用。退出应用后仍会保留，停用麦克风即可结束。",
            "Live diagnostics remain on after you quit. Disable the microphone to stop diagnostics.")
        case .needsConfirmation(let message), .authorizationFailed(let message), .audioFailed(let message): message
        }
    }

    var authorizing: Bool {
        self == .checking || self == .waitingForAdmin || self == .waitingForService
    }
}

typealias SiriRemoteTransportEvent = SiriRemoteSupport.SiriRemoteTransportEvent

@MainActor
protocol SiriLiveTransport: AnyObject {
    var awaitingLiveControl: Bool { get }
    func select(_ profile: RemoteProfile)
    func prepareLive(receive: @escaping (SiriRemoteTransportEvent) -> Void)
    var canResumeLive: Bool { get }
    func open(source: SiriRemoteSource, receive: @escaping (SiriRemoteTransportEvent) -> Void)
    @discardableResult func close() -> Bool
    func revoke()
}

enum SiriStopResult {
    case confirmed, deviceUnconfirmed, sessionUnconfirmed
    static var unconfirmedDeviceMessage: String {
        tr("未能确认停止收音，请断开原遥控器后重试。", "Couldn’t confirm that recording stopped. Disconnect the original remote and try again.")
    }
}

@MainActor
protocol SiriRemoteAudioTransport: SiriLiveTransport {
    func attachExisting(receive: @escaping (SiriRemoteTransportEvent) -> Void)
    func detach()
    func stopLive(completion: @escaping (SiriStopResult) -> Void)
}

@MainActor
final class SiriRemoteVoiceController {
    private let transport: SiriRemoteAudioTransport
    private let schedule: RemoteVoiceSessionController.Scheduler
    private let challenge: SiriServiceChallenge
    private var timeout: DispatchWorkItem?
    private var lookupRetry: DispatchWorkItem?
    private var timeoutMessage = ""
    private var revision = 0
    private var bound = false
    private var decoder: SiriRemoteOpusDecoder?
    private var streaming = false
    private var decodedSamples = 0
    private var enabledProfile: RemoteProfile?
    private var liveSession: UUID?
    private(set) var pausedProfile: RemoteProfile? {
        didSet { onPausedProfileChange?(pausedProfile) }
    }
    var enabled: Bool { enabledProfile != nil }
    private(set) var authorizing = false

    private var attaching = false {
        didSet { onAttaching?(attaching) }
    }
    var onAttaching: ((Bool) -> Void)?
    var onStatus: ((SiriMicrophoneStatus) -> Void)?
    var onPausedProfileChange: ((RemoteProfile?) -> Void)?
    var onFailure: ((String) -> Void)?
    var onStream: ((RemoteVoiceStreamEvent) -> Void)?
    var onSamples: (([Int16]) -> Void)?

    init(transport: SiriRemoteAudioTransport,
         schedule: @escaping RemoteVoiceSessionController.Scheduler = RemoteVoiceSessionController.mainQueue) {
        self.transport = transport
        self.schedule = schedule
        self.challenge = SiriServiceChallenge(schedule: schedule)
    }

    /// A lookup can only attach to an already confirmed session. The normal
    /// profile, permission and HID checks still gate the next physical press.
    func restoreLive(for profile: RemoteProfile, onReady: @escaping () -> Void) {
        guard liveSession == nil, !attaching, !authorizing else { return }
        attaching = true
        timeout = schedule(5) { [weak self] in
            guard let self, self.attaching else { return }
            self.finishLookup()
        }
        attach(for: profile, attempt: 0, onReady: onReady)
    }

    private func attach(for profile: RemoteProfile, attempt: Int, onReady: @escaping () -> Void) {
        let session = UUID()
        liveSession = session
        transport.attachExisting { [weak self] event in
            guard let self, self.liveSession == session else { return }
            guard self.attaching else {
                self.handleInterruption(event)
                return
            }
            // The old GUI's invalidation can reach the owner after the new
            // GUI's first lookup. Retry only passive lookups, within the same
            // deadline. An explicit "no session" is final.
            if case .failure = event, attempt < 3 {
                self.liveSession = nil
                self.transport.detach()
                self.lookupRetry = self.schedule(0.15 * Double(1 << attempt)) { [weak self] in
                    guard let self, self.attaching else { return }
                    self.lookupRetry = nil
                    self.attach(for: profile, attempt: attempt + 1, onReady: onReady)
                }
                return
            }
            self.timeout?.cancel()
            guard case .ready = event, self.transport.canResumeLive else {
                self.finishLookup()
                return
            }
            self.pausedProfile = profile
            self.attaching = false
            onReady()
        }
    }

    private func finishLookup() {
        liveSession = nil
        lookupRetry?.cancel()
        lookupRetry = nil
        timeout?.cancel()
        transport.detach()
        attaching = false
    }

    private func handleInterruption(_ event: SiriRemoteTransportEvent) {
        if case .stopUnconfirmed = event {
            onFailure?(SiriStopResult.unconfirmedDeviceMessage)
            return
        }
        guard case .failure(let message) = event else { return }
        if pausedProfile != nil { disable(status: .needsConfirmation(message)) }
        else if enabled { failSession(message) }
    }

    /// A normal quit releases the microphone, never an established lease.
    /// Unfinished first-time approval cannot outlive its requesting UI.
    func detachForTermination() {
        if authorizing { disable(); return }
        if attaching { finishLookup(); return }
        guard liveSession != nil else { return }
        liveSession = nil
        enabledProfile = nil
        let wasStreaming = streaming
        close()
        transport.detach()
        if pausedProfile != nil { pausedProfile = nil }
        if wasStreaming { onStream?(.cancelled) }
        onStatus?(.disabled)
    }

    func enableLive(for profile: RemoteProfile) {
        guard profile.adapter == .siriRemote, !attaching, !enabled, !authorizing, pausedProfile == nil else { return }
        AudioDiagnostics.log("[RcHarness] Siri Remote live authorization requested")
        transport.select(profile)
        authorizing = true
        let current = revision
        onStatus?(.checking)
        guard revision == current, authorizing else { return }
        let session = UUID()
        liveSession = session
        watch(5, message: tr("系统蓝牙诊断服务未响应。请检查蓝牙诊断配置。", "The Bluetooth diagnostics service isn’t responding. Check the diagnostics settings."))
        transport.prepareLive { [weak self] event in
            guard let self, self.liveSession == session else { return }
            if self.pausedProfile != nil || self.enabled {
                self.handleInterruption(event)
                return
            }
            guard self.revision == current, self.authorizing else { return }
            switch event {
            case .authorizing:
                self.watch(180, message: tr("等待管理员验证超时，请重新启用。", "Administrator approval timed out. Enable the microphone again."))
                self.onStatus?(.waitingForAdmin)
            case .authorizationSubmitted:
                self.watch(15, message: tr("管理员验证已通过，蓝牙诊断服务未确认授权。",
                    "Administrator approval succeeded. The Bluetooth diagnostics service hasn’t confirmed authorization."))
                self.onStatus?(.waitingForService)
            case .authorizationRepeated:
                self.timeoutMessage = tr("管理员验证已通过，蓝牙诊断服务仍要求授权。",
                    "Administrator approval succeeded. The Bluetooth diagnostics service still requires authorization.")
                AudioDiagnostics.log("[RcHarness] Siri Remote live authorization challenged again")
                self.challenge.wait { [weak self] in
                    guard let self, self.liveSession == session, self.authorizing else { return }
                    self.failSession(tr("管理员验证已通过，但 macOS 蓝牙服务拒绝了本次实时诊断授权。",
                        "The macOS Bluetooth service denied live diagnostics despite administrator approval."))
                }
            case .authorizationCancelled:
                self.disable(status: .cancelled)
            case .ready:
                self.close()
                self.enabledProfile = profile
                self.onStatus?(.liveReady)
            case .failure(let message): self.failSession(message)
            case .bound, .packet, .frame, .stopUnconfirmed: break
            }
        }
    }

    /// Detach the old HID source. A confirmed diagnostic connection belongs
    /// to the session, so leaving a profile only cancels the current press.
    func leaveProfile() {
        if authorizing { disable(); return }
        guard let profile = enabledProfile else { return }
        enabledProfile = nil
        let wasStreaming = streaming
        let stopped = close()
        pausedProfile = profile
        if wasStreaming { onStream?(.cancelled) }
        if !stopped { onFailure?(SiriStopResult.unconfirmedDeviceMessage) }
    }

    func endPausedLive() {
        guard pausedProfile != nil else { return }
        disable()
    }

    func resumeLive(for profile: RemoteProfile) {
        // The selected button interface is connected. Its management interface
        // may arrive later, so resolve it at press time, not when resuming.
        guard profile.siriManagementMatching != nil, !enabled, !authorizing,
              pausedProfile != nil, liveSession != nil, transport.canResumeLive else { return }
        transport.select(profile)
        enabledProfile = profile
        pausedProfile = nil
        AudioDiagnostics.log("[RcHarness] Siri Remote live session resumed after profile switch")
        onStatus?(.liveReady)
    }

    func press(profile: RemoteProfile, source: SiriRemoteSource?, gainDB: Float) {
        guard profile.adapter == .siriRemote, decoder == nil else { return }
        guard enabledProfile?.id == profile.id else {
            onFailure?(tr("请先在「连接与语音」中启用 Siri Remote 麦克风。", "Enable the Siri Remote microphone in Connection first."))
            return
        }
        guard let source, source.productID == profile.productID else {
            onFailure?(tr("无法确认 Siri 键来源，请检查遥控器型号并重新连接。", "Couldn’t identify the Siri button source. Check the remote model and reconnect."))
            return
        }
        guard let decoder = SiriRemoteOpusDecoder(gainDB: gainDB) else {
            onFailure?(tr("系统无法解码遥控器的 Opus 音频。", "macOS can’t decode Opus audio from the remote."))
            return
        }
        self.decoder = decoder
        let current = revision
        watch(2, message: tr("本次没有收到遥控器音频。请按住 Siri 键说话，松开结束。", "No audio received. Hold the Siri button to speak and release to stop."))
        transport.open(source: source) { [weak self] event in
            guard let self, self.revision == current else { return }
            switch event {
            case .bound(let handle):
                guard !self.bound, handle <= 0x0EFF else {
                    self.failPress(tr("遥控器的蓝牙音频连接发生变化，请重新连接。", "The Bluetooth audio connection changed. Reconnect the remote."))
                    return
                }
                self.bound = true
            case .frame(let frame):
                guard self.bound else { return }
                self.deliver(frame, revision: current)
            case .failure(let message): self.failPress(message)
            case .authorizationCancelled: self.cancel()
            case .authorizing, .authorizationSubmitted, .authorizationRepeated, .ready, .packet, .stopUnconfirmed: break
            }
        }
    }

    private func deliver(_ frame: Data, revision current: Int) {
        guard let samples = decoder?.decode(frame) else {
            failPress(tr("遥控器音频解码失败，请松开后重试。", "Couldn’t decode the remote’s audio. Release the button and try again."))
            return
        }
        if !streaming {
            streaming = true
            onStream?(.started)
        }
        // Starting the output can synchronously cancel this press.
        guard revision == current else { return }
        decodedSamples += samples.count
        watch(1, message: tr("遥控器音频已中断，请重试。", "Remote audio was interrupted. Try again."))
        onSamples?(samples)
    }

    func release() {
        guard decoder != nil else { return }
        let received = streaming
        let unverified = transport.awaitingLiveControl
        close()
        if received { onStream?(.ended) }
        else if unverified {
            AudioDiagnostics.log("[RcHarness] Siri Remote live microphone control not confirmed")
            onFailure?(tr("多只遥控器在线，未能核对本次麦克风控制指令。请松开后重试。",
                "Multiple remotes are connected. Couldn’t verify the microphone command. Release the button and try again."))
        } else {
            onFailure?(timeoutMessage)
        }
    }

    func cancel() {
        if authorizing { disable(); return }
        guard decoder != nil else { return }
        let wasStreaming = streaming
        close()
        if wasStreaming { onStream?(.cancelled) }
    }

    func disable(status: SiriMicrophoneStatus = .disabled) {
        if attaching { finishLookup(); return }
        let explicitStop = status == .disabled && (enabled || pausedProfile != nil)
        let wasStreaming = streaming
        enabledProfile = nil
        liveSession = nil
        resetPress()
        let current = revision
        if !explicitStop { transport.revoke() }
        if pausedProfile != nil { pausedProfile = nil }
        if wasStreaming { onStream?(.cancelled) }
        onStatus?(status)
        if explicitStop {
            transport.stopLive { [weak self] result in
                guard let self, self.revision == current, self.liveSession == nil else { return }
                switch result {
                case .confirmed: break
                case .deviceUnconfirmed: self.onFailure?(SiriStopResult.unconfirmedDeviceMessage)
                case .sessionUnconfirmed: self.onFailure?(tr("未能确认后台实时诊断已结束，请重新检查配置。",
                    "Couldn’t confirm that live diagnostics stopped. Check the settings again."))
                }
            }
        }
    }

    @discardableResult
    private func close() -> Bool {
        resetPress()
        return transport.close()
    }

    private func resetPress() {
        if decoder != nil {
            AudioDiagnostics.log("[RcHarness] Siri Remote press finished samples=\(decodedSamples)")
            decodedSamples = 0
        }
        revision &+= 1
        challenge.cancel()
        timeout?.cancel()
        authorizing = false
        streaming = false
        decoder = nil
        bound = false
    }

    private func watch(_ delay: TimeInterval, message: String) {
        timeout?.cancel()
        timeoutMessage = message
        let current = revision
        timeout = schedule(delay) { [weak self] in
            guard let self, self.revision == current else { return }
            if self.authorizing {
                self.failSession(self.timeoutMessage)
            } else if self.streaming {
                self.failPress(self.timeoutMessage)
            } else {
                self.release()
            }
        }
    }

    private func failPress(_ message: String) {
        cancel()
        onFailure?(message)
    }

    private func failSession(_ message: String) {
        disable(status: authorizing ? .authorizationFailed(message) : .audioFailed(message))
        onFailure?(message)
    }
}
