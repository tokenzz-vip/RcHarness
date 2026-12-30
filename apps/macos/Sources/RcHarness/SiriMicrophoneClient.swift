import AppKit
import Combine
import Foundation
import ServiceManagement
import SiriRemoteSupport
@preconcurrency import XPC

@MainActor
protocol SiriServiceChecking: AnyObject {
    func clearConflict(product: Int, conflict: SiriDiagnosticConflict, receive: @escaping (SiriRemoteTransportEvent) -> Void)
    func revoke()
}

@MainActor
final class SiriMicrophoneClient: SiriServiceChecking {
    private var connection: xpc_connection_t?
    private let liveLink = SiriDiagnosticLink()
    private var clearGrant: SiriDiagnosticGrant?
    private var grant: SiriDiagnosticGrant { clearGrant ?? liveLink.grant }
    private var submitted = false
    private var configured = false
    private var sealing = false
    private(set) var hasConfirmedLiveSession = false
    var livePacket: ((Data) -> Void)? {
        didSet { liveLink.acceptingLivePackets = livePacket != nil }
    }
    private var revision = 0

    func prepareLive(product: Int, remotes: Set<SiriLiveRemote>,
                     receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        revoke()
        connect(.prepareLiveUntilStoppedWithConsent(product: product, remotes: remotes), receive: receive)
    }

    func clearConflict(product: Int, conflict: SiriDiagnosticConflict, receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        revoke()
        clearGrant = SiriDiagnosticGrant(right: .clearConflict)
        connect(.clearConflictWithConsent(product: product, conflict: conflict), receive: receive)
    }

    private func connect(_ request: SiriServiceRequest, receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        let live: Bool
        switch request {
        case .prepareLiveUntilStoppedWithConsent: live = true
        case .clearConflictWithConsent: live = false
        }
        guard let command = SiriMicrophoneIPC.encode(request) else {
            receive(.failure(tr("无法核对 Siri Remote 的语音请求。", "Couldn’t verify the Siri Remote voice request.")))
            return
        }
        let current = revision
        let connection = xpc_connection_create_mach_service(SiriMicrophoneIPC.serviceID, .main,
                                                             UInt64(XPC_CONNECTION_MACH_SERVICE_PRIVILEGED))
        guard SiriMicrophoneIPC.secure(connection, peer: SiriMicrophoneIPC.serviceID) else {
            xpc_connection_cancel(connection)
            receive(.failure(tr("无法验证 Siri Remote 语音服务的签名。", "Couldn’t verify the signature of the Siri Remote voice service.")))
            return
        }
        self.connection = connection
        xpc_connection_set_event_handler(connection) { [weak self] object in
            DispatchQueue.main.async { [weak self] in
                guard let self, self.revision == current else { return }
                guard let response = SiriMicrophoneIPC.decode(object, as: SiriServiceReply.self) else {
                    let clearing = self.clearGrant != nil
                    self.revoke()
                    let message = clearing
                        ? tr("语音服务连接中断，请稍后重新检查配置。若刚更新应用，请等待 15 秒后重试。",
                             "The voice service disconnected. Check the settings again shortly. If you just updated, wait 15 seconds and try again.")
                        : tr("Siri Remote 语音服务连接中断。若刚更新应用，请等待 15 秒后重试。否则请检查后台运行许可和应用签名。",
                             "The Siri Remote voice service disconnected. If you just updated, wait 15 seconds and try again. Otherwise, check background permissions and the app signature.")
                    receive(.failure(message))
                    return
                }
                switch response {
                case .requestGrant:
                    guard !self.submitted else { return }
                    self.submitted = true
                    self.grant.acquire(receive: receive) { [weak self] in
                        guard let self, self.revision == current else { return }
                        if self.clearGrant != nil && SiriServiceRegistration.sayAllRunning() {
                            self.revoke()
                            receive(.failure(tr("请先从菜单栏退出 SayAll（RemoteMic），再重新检查。", "Quit SayAll (RemoteMic) from the menu bar and check again.")))
                            return
                        }
                        guard let peer = self.connection, let message = self.grant.message(key: "grant") else {
                            self.revoke()
                            receive(.failure(tr("无法向 Siri Remote 语音服务提交本次授权。", "Couldn’t send authorization to the Siri Remote voice service.")))
                            return
                        }
                        xpc_connection_send_message(peer, message)
                        receive(.authorizationSubmitted)
                    }
                case .liveConfigured:
                    guard live, self.submitted, !self.configured else { return }
                    self.configured = true
                    AudioDiagnostics.log("[RcHarness] Siri Remote live configuration confirmed")
                    let status = self.grant.verifyCurrent()
                    guard status == 0 else {
                        AudioDiagnostics.log("[RcHarness] Siri Remote live grant invalid after handoff status=\(status)")
                        self.revoke()
                        receive(.failure(tr("管理员授权在提交到蓝牙服务前已失效（\(status)）。",
                            "Administrator authorization expired before reaching the Bluetooth service (\(status)).")))
                        return
                    }
                    self.liveLink.open { [weak self] event in
                        guard let self, self.revision == current else { return }
                        switch event {
                        case .packet(let packet): self.livePacket?(packet)
                        case .authorizationSubmitted:
                            // The original deadline starts when we submit to our service.
                            AudioDiagnostics.log("[RcHarness] Siri Remote verified live grant submitted to Bluetooth")
                        case .ready:
                            AudioDiagnostics.log("[RcHarness] Siri Remote Bluetooth live authorization confirmed")
                            guard let peer = self.connection, let seal = SiriMicrophoneIPC.encode(SiriLiveCommand.seal)
                            else { receive(.failure(tr("无法结束临时管理员授权。", "Couldn’t end temporary administrator authorization."))); return }
                            self.sealing = true
                            xpc_connection_send_message(peer, seal)
                        default: receive(event)
                        }
                    }
                case .ready:
                    guard self.submitted, !live || self.sealing else { return }
                    self.hasConfirmedLiveSession = live
                    self.sealing = false
                    if !live { self.revoke() }
                    receive(.ready)
                case .failure(let message):
                    self.revoke()
                    receive(.failure(message))
                }
            }
        }
        xpc_connection_activate(connection)
        xpc_connection_send_message(connection, command)
    }

    func revoke() {
        revision &+= 1
        clearGrant?.revoke()
        clearGrant = nil
        submitted = false
        configured = false
        sealing = false
        hasConfirmedLiveSession = false
        livePacket = nil
        liveLink.revoke()
        if let connection { xpc_connection_cancel(connection) }
        connection = nil
    }
}

@MainActor
final class SiriServiceRegistration: ObservableObject {
    struct Conflict {
        let message: String
        var clearable: SiriDiagnosticConflict?
        var sourcesDiffer = false

        static func description(for flags: SiriDiagnosticConflict.Flags) -> String {
            guard AppLanguage.isEnglish else { return SiriLiveConfiguration.Issue.diagnosticsInUse(flags).message }
            switch flags {
            case .fileTracing: return "Bluetooth diagnostic file tracing is on. Settings were left unchanged."
            case .authenticationDisabled: return "Extra authentication for Bluetooth diagnostics is off. Settings were left unchanged."
            case .both: return "Bluetooth diagnostic file tracing is on and extra authentication is off. Settings were left unchanged."
            }
        }

        static func offeringClear(_ conflict: SiriDiagnosticConflict) -> Self {
            let message = description(for: conflict.flags)
            let action = conflict.cacheOnly
                ? tr("配置文件已清空，系统仍保留旧值。可清除冲突配置后再启用麦克风。",
                    "The file is empty, but macOS still has the previous settings. Clear the conflict and enable the microphone again.")
                : tr("请先退出其他遥控器语音应用。若设置未恢复，可清除冲突配置。", "Quit other remote voice apps first. If the settings don’t revert, clear the conflict.")
            return Self(message: message + "\n" + action, clearable: conflict)
        }
    }

    static func sayAllRunning() -> Bool {
        NSRunningApplication.runningApplications(withBundleIdentifier: "com.hd838a.RemoteMic")
            .contains { !$0.isTerminated }
    }

    /// This is a read-only hint. Never infer a conflict from a process name alone.
    static func liveConflict(
        read: @MainActor () throws -> [String: Any]? = { try SiriLiveConfiguration.readTraces() },
        readPersisted: @MainActor () throws -> [String: Any]? = { try SiriDiagnosticSettings.persistedTraces() },
        sayAllRunning: @MainActor () -> Bool = { SiriServiceRegistration.sayAllRunning() }
    ) -> Conflict? {
        do {
            let current = try read() ?? [:]
            let persisted = try readPersisted() ?? [:]
            let cachedFlags = try SiriLiveConfiguration.conflict(in: current)
            let fileFlags = try SiriLiveConfiguration.conflict(in: persisted)
            guard let flags = fileFlags ?? cachedFlags else {
                guard !SiriLiveConfiguration.compatibleBaseline(current, persisted) else { return nil }
                return Conflict(message: tr("配置文件与系统偏好不一致，请稍后重新检查。",
                    "The file and system settings differ. Check again shortly."), sourcesDiffer: true)
            }
            let message = Conflict.description(for: flags)
            if sayAllRunning() {
                return Conflict(message: message + tr("\n请从菜单栏退出 SayAll（RemoteMic），再重新检查。",
                    "\nQuit SayAll (RemoteMic) from the menu bar and check again."))
            }
            // The service accepts a cache-only cleanup only for an empty file.
            // Otherwise it requires matching snapshots, including unrelated keys.
            let cacheOnly = persisted.isEmpty
            guard cacheOnly || current as NSDictionary == persisted as NSDictionary else {
                return Conflict(message: message + tr("\n配置文件与系统偏好不一致，请稍后重新检查。",
                    "\nThe file and system settings differ. Check again shortly."), sourcesDiffer: true)
            }
            return .offeringClear(.init(flags, cacheOnly: cacheOnly))
        } catch let issue as SiriLiveConfiguration.Issue {
            return Conflict(message: issue.message)
        } catch {
            return Conflict(message: tr("暂时无法读取蓝牙诊断配置，请稍后重新检查。", "Couldn’t read Bluetooth diagnostics settings. Check again shortly."))
        }
    }

    enum State { case absent, pending, enabled }
    private static var service: SMAppService {
        SMAppService.daemon(plistName: SiriMicrophoneIPC.serviceID + ".plist")
    }

    static var state: State {
        switch service.status {
        case .enabled: return .enabled
        case .requiresApproval: return .pending
        default: return .absent
        }
    }

    @Published private(set) var status: State = .absent
    @Published var attaching = false
    var onCheckSession: (() -> Void)?
    @Published private(set) var restoring = false
    @Published private(set) var result = ""
    @Published private(set) var conflict: Conflict?
    private struct Installation {
        let profileID: String
        let remotes: Set<SiriRemoteSource>
    }
    @Published private var installation: Installation?
    var awaitingApproval: Bool { installation != nil && status == .pending }
    private let sources: @MainActor () -> [SiriRemoteSource]
    private enum Operation { case authorizeClear, commitClear, verifyClear }
    @Published private var operation: Operation?
    var clearing: Bool { operation != nil }
    var canCancelClear: Bool { operation == .authorizeClear }
    private let inspect: () -> Conflict?
    private let client: SiriServiceChecking
    private let readState: () -> State
    private let register: (Bool) throws -> Void
    private let recoveryPending: () -> Bool
    private var revision = 0
    private var timeout: DispatchWorkItem?
    private let schedule: RemoteVoiceSessionController.Scheduler

    init(client: SiriServiceChecking? = nil, readState: (() -> State)? = nil,
         register: ((Bool) throws -> Void)? = nil,
         inspect: (() -> Conflict?)? = nil,
         sources: @escaping @MainActor () -> [SiriRemoteSource] = { SiriRemoteSource.managementDevices().map(\.source) },
         recoveryPending: @escaping () -> Bool = {
             FileManager.default.fileExists(atPath: SiriMicrophoneIPC.recoveryJournal.path)
         },
         schedule: @escaping RemoteVoiceSessionController.Scheduler = RemoteVoiceSessionController.mainQueue) {
        self.client = client ?? SiriMicrophoneClient()
        self.readState = readState ?? { SiriServiceRegistration.state }
        self.inspect = inspect ?? { SiriServiceRegistration.liveConflict() }
        self.sources = sources
        self.recoveryPending = recoveryPending
        self.register = register ?? { install in
            if install { try SiriServiceRegistration.service.register() }
            else { try SiriServiceRegistration.service.unregister() }
        }
        self.schedule = schedule
    }

    func refresh() {
        let updated = readState()
        guard status != updated else { return }
        // The view can observe approval before the app delegate refreshes permissions.
        if status != .pending || updated != .enabled { cancel() }
        conflict = nil
        result = ""
        status = updated
    }

    /// The daemon removes its journal after reloading the restored settings.
    /// Limit polling, then leave a manual recheck while the journal still exists.
    func waitForLiveRestore(ifPending: Bool = false) {
        guard !restoring, !ifPending || recoveryPending() else { return }
        restoring = true
        func check(remaining: Int) {
            _ = schedule(0.25) { [weak self] in
                guard let self else { return }
                if remaining > 1, self.recoveryPending() {
                    check(remaining: remaining - 1)
                    return
                }
                self.restoring = false
                self.checkConfiguration()
            }
        }
        check(remaining: 12)
    }

    func checkConfiguration() {
        guard status == .enabled, !clearing, !restoring, !attaching else { return }
        // Restored preferences can be visible before the daemon finishes
        // reloading them. Only a new request needs this check, never an attach.
        if recoveryPending() {
            conflict = Conflict(message: tr("上次蓝牙诊断尚未结束，请稍后重新检查。",
                "The previous Bluetooth diagnostics session is still running. Check again shortly."))
            return
        }
        conflict = inspect()
    }

    /// A deferred restore also needs a signed client to wake the service.
    /// Look up the existing session without starting one or requesting a grant.
    func recheckConfiguration() {
        guard !clearing, !attaching, !restoring else { return }
        reset()
        refresh()
        guard status == .enabled else { return }
        if recoveryPending(), let onCheckSession { onCheckSession() }
        else { checkConfiguration() }
    }

    @discardableResult
    func changeRegistration(for profile: RemoteProfile, install: Bool) -> Bool {
        guard profile.adapter == .siriRemote, !clearing else { return false }
        cancelInstallation()
        guard install || !recoveryPending() else {
            result = tr("蓝牙诊断尚未恢复完成，请稍后再移除语音服务。",
                "Bluetooth diagnostics settings are still being restored. Wait before removing the voice service.")
            return false
        }
        result = ""
        do {
            try register(install)
            refresh()
            if install && status == .absent {
                result = tr("语音服务未能注册，请重试。", "Couldn’t register the voice service. Try again.")
                return false
            }
            return true
        } catch {
            refresh()
            // SMAppService can return EPERM while successfully adding a
            // pending daemon to Login Items. Its current status is authoritative.
            if install && status == .pending { return true }
            result = tr("语音服务操作失败。\(error.localizedDescription)", "The voice service failed. \(error.localizedDescription)")
            return false
        }
    }

    /// Keep the activation request only while this installation is in progress.
    /// A later service registration by itself must never start a new session.
    func installForActivation(for profile: RemoteProfile) {
        guard status == .absent, profile.adapter == .siriRemote, let product = profile.productID,
              !clearing, !restoring else { return }
        guard let remotes = SiriRemoteSource.liveSources(product: product, in: sources()) else {
            result = tr("无法确认已连接的 Siri Remote，请检查连接后重试。", "Couldn’t identify the Siri Remote. Check the connection and try again.")
            return
        }
        guard changeRegistration(for: profile, install: true) else { return }
        installation = Installation(profileID: profile.id, remotes: remotes)
    }

    func takeInstalledActivation(for profile: RemoteProfile) -> Bool {
        guard let installation else { return false }
        refresh()
        guard status != .pending else { return false }
        cancelInstallation()
        guard status == .enabled, profile.id == installation.profileID, let product = profile.productID else { return false }
        guard SiriRemoteSource.liveSources(product: product, in: sources()) == installation.remotes else {
            result = tr("已连接的 Siri Remote 有变化，请重新启用遥控器麦克风。", "The connected Siri Remote changed. Enable the microphone again.")
            return false
        }
        return true
    }

    func cancelInstallation() {
        if installation != nil { installation = nil }
    }

    func clearConflict(for profile: RemoteProfile, confirmed: SiriDiagnosticConflict) {
        guard profile.adapter == .siriRemote, let product = profile.productID,
              !clearing, !restoring, !attaching else { return }
        refresh()
        guard status == .enabled else { return }
        checkConfiguration()
        guard conflict?.clearable == confirmed else {
            result = tr("蓝牙诊断状态已变化，未清除配置。", "Bluetooth diagnostics changed. No settings were cleared.")
            return
        }
        let current = revision
        operation = .authorizeClear
        result = tr("正在核对蓝牙诊断设置", "Checking Bluetooth diagnostics settings")
        timeout = schedule(180) { [weak self] in
            self?.finish(tr("管理员验证超时，操作已结束。", "Administrator approval timed out. The operation stopped."))
        }
        client.clearConflict(product: product, conflict: confirmed) { [weak self] event in
            guard let self, self.clearing, self.operation != .verifyClear, self.revision == current else { return }
            switch event {
            case .authorizing:
                self.result = tr("请在 macOS 弹窗中完成管理员验证", "Confirm administrator access in the macOS dialog")
            case .authorizationSubmitted:
                self.operation = .commitClear
                self.result = tr("正在清除冲突配置", "Clearing conflicting settings")
                self.timeout?.cancel()
                self.timeout = self.schedule(9) { [weak self] in
                    self?.finish(tr("未收到清除结果，请重新检查配置。", "No result received. Check the settings again."))
                }
            case .authorizationCancelled: self.finish(tr("已取消清除。", "Reset canceled."))
            case .ready:
                self.operation = .verifyClear
                self.verifyClear(remaining: 12)
            case .failure(let message): self.finish(message)
            default: break
            }
        }
    }

    // The reply may precede both journal removal and the cfprefsd flush.
    // Recheck only, never submit another cleanup request.
    private func verifyClear(remaining: Int) {
        timeout?.cancel()
        if remaining > 0, recoveryPending() || inspect()?.sourcesDiffer == true {
            result = tr("正在等待系统同步蓝牙诊断设置", "Waiting for macOS to sync Bluetooth diagnostics settings")
            let current = revision
            timeout = schedule(1) { [weak self] in
                guard let self, self.revision == current, self.operation == .verifyClear else { return }
                self.verifyClear(remaining: remaining - 1)
            }
            return
        }
        finish("")
        result = conflict == nil
            ? tr("已清除冲突配置，麦克风保持关闭。", "Conflicting settings cleared. The microphone is still off.")
            : tr("未能确认配置已清除，请重新检查。", "Couldn’t confirm that the settings were cleared. Check again.")
    }

    func cancel() {
        cancelInstallation()
        if clearing { finish("") }
    }

    func reset() {
        cancel()
        result = ""
    }

    private func finish(_ message: String) {
        revision &+= 1
        timeout?.cancel()
        timeout = nil
        client.revoke()
        operation = nil
        checkConfiguration()
        result = message
    }
}
