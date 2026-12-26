import Foundation
import os
import SiriRemoteSupport
import SystemConfiguration
@preconcurrency import XPC

enum Log {
    static let service = Logger(subsystem: SiriMicrophoneIPC.serviceID, category: "configuration")
}

/// The user process owns live capture. A live lease can only configure and restore
/// diagnostics. The service never opens the microphone or receives audio.
@main
@MainActor
private enum SiriRemoteMicService {
    static var directory = SiriSessionDirectory.Registry()
    static let diagnosticLease = SiriServiceLease()
    static let live = SiriLiveConfiguration(store: SiriSystemStore())
    static var sessions = 0
    static var idleExit: DispatchWorkItem?
    static var deferredRecovery: UUID?

    static let schedule: SiriServiceSchedule = { interval, operation in
        let work = DispatchWorkItem(block: operation)
        DispatchQueue.main.asyncAfter(deadline: .now() + interval, execute: work)
        return work
    }

    static func exitWhenIdle() {
        idleExit?.cancel()
        guard sessions == 0, deferredRecovery == nil else { return }
        idleExit = schedule(15) {
            if sessions == 0 && deferredRecovery == nil { exit(EXIT_SUCCESS) }
        }
    }

    static func resumeRecovery() {
        guard let owner = deferredRecovery else { return }
        deferredRecovery = nil
        restore(owner: owner, allowDelay: false)
    }

    static func restore(owner: UUID, recovering: Bool = false, allowDelay: Bool = true) {
        live.restore(schedule: schedule, recovering: recovering) { error in
            if let error {
                if case SiriLiveConfiguration.Issue.recoveryPending = error {
                    // PathState would immediately relaunch us with the same
                    // conflict. Give the file one chance to converge, then
                    // wait for a signed client. Never renew the grant here.
                    idleExit?.cancel()
                    deferredRecovery = owner
                    Log.service.error("Siri Remote diagnostic recovery pending a consistent preference snapshot")
                    if allowDelay {
                        _ = schedule(12) {
                            if deferredRecovery == owner { resumeRecovery() }
                        }
                    }
                    return
                }
                Log.service.error("Cannot restore Siri Remote diagnostic session. Retrying via launchd")
                // Launchd watches the durable journal even if the GUI has exited.
                exit(EXIT_FAILURE)
            }
            diagnosticLease.release(owner)
            exitWhenIdle()
        }
    }

    static func main() {
        guard geteuid() == 0 else { exit(EXIT_FAILURE) }
        umask(0o077)
        let recovery = UUID()
        guard diagnosticLease.acquire(recovery) else { exit(EXIT_FAILURE) }
        restore(owner: recovery, recovering: true)
        let listener = xpc_connection_create_mach_service(SiriMicrophoneIPC.serviceID, .main,
                                                          UInt64(XPC_CONNECTION_MACH_SERVICE_LISTENER))
        xpc_connection_set_event_handler(listener) { object in
            guard xpc_get_type(object) == XPC_TYPE_CONNECTION else { exit(EXIT_FAILURE) }
            // XPC may deliver the initial event on an internal dispatch lane.
            DispatchQueue.main.async {
                let peer = object
                guard SiriMicrophoneIPC.secure(peer, peer: SiriMicrophoneIPC.appID) else {
                    xpc_connection_cancel(peer)
                    return
                }
                idleExit?.cancel()
                sessions += 1
                let session = Session(peer, schedule: schedule)
                xpc_connection_set_target_queue(peer, .main)
                xpc_connection_set_event_handler(peer) { [session] message in
                    DispatchQueue.main.async { session.handle(message) }
                }
                xpc_connection_activate(peer)
            }
        }
        xpc_connection_activate(listener)
        // dispatchMain() can retire the initial thread in a launch daemon.
        // Keep its CF run loop alive for Swift MainActor, IOKit and XPC.
        let keepAlive = Port()
        RunLoop.main.add(keepAlive, forMode: .default)
        withExtendedLifetime(listener) { RunLoop.main.run() }
    }
}

@MainActor
private final class Session {
    private let id = UUID()
    private var peer: xpc_connection_t?
    private var deadline: DispatchWorkItem?
    private var directoryOnly = false
    private var request: SiriServiceRequest?
    private var user: uid_t = 0
    private var pendingGrant: SiriDiagnosticGrant?
    private var liveLease: SiriLiveLease?

    private let schedule: SiriServiceSchedule

    init(_ peer: xpc_connection_t, schedule: @escaping SiriServiceSchedule) {
        self.schedule = schedule
        deadline = schedule(5) { [weak self] in self?.stop() }
        self.peer = peer
    }

    func handle(_ message: xpc_object_t) {
        guard let peer, !directoryOnly, xpc_get_type(message) == XPC_TYPE_DICTIONARY else { stop(); return }
        // Only a fresh, signature-checked peer may choose the directory protocol.
        // Publication consumes the connection; no further commands are accepted.
        if request == nil, let command = SiriSessionDirectory.Request(message) {
            directoryOnly = true
            user = xpc_connection_get_euid(peer)
            // The peer requirement is enforced on message delivery. Merely
            // opening a connection must never trigger a recovery write.
            if case .lookup = command, isConsoleUser { SiriRemoteMicService.resumeRecovery() }
            let reply = SiriRemoteMicService.directory.reply(to: command, owner: id, user: user,
                                                             consoleUser: Self.consoleUser)
            xpc_connection_send_message(peer, reply)
            if SiriSessionDirectory.published(reply) {
                deadline?.cancel()
                monitorPublisher()
            } else {
                stop() // flush the one-shot response before closing
            }
            return
        }
        if let liveLease {
            guard SiriMicrophoneIPC.decode(message, as: SiriLiveCommand.self) == .seal else { stop(); return }
            do { try liveLease.seal() }
            catch { configurationFailed(error); return }
            deadline?.cancel()
            deadline = nil
            send(.ready)
            return
        }
        if let pendingGrant {
            guard let request, isConsoleUser, xpc_connection_get_euid(peer) == user else { stop(); return }
            let status = pendingGrant.accept(message)
            guard status == 0 else {
                send(.failure("语音服务未能核验本次蓝牙诊断授权（\(status)）。"))
                stop()
                return
            }
            pendingGrant.revoke()
            self.pendingGrant = nil
            switch request {
            case .prepareLiveUntilStoppedWithConsent:
                guard remotesUnchanged() else { stop(); return }
                do {
                    liveLease = SiriLiveLease(schedule: schedule, ownerIsValid: { [weak self] in
                        guard let self, let peer = self.peer else { return false }
                        return xpc_connection_get_euid(peer) == self.user && self.isConsoleUser
                    }, remotesUnchanged: { [weak self] in
                        self?.remotesUnchanged() == true
                    }, confirm: {
                        try SiriRemoteMicService.live.confirm()
                    }, observeChange: SiriSystemStore.observeTraceChange, onFailure: { [weak self] error in
                        self?.configurationFailed(error)
                    })
                    try SiriRemoteMicService.live.activate(schedule: schedule) { [weak self] error in
                        self?.configurationFailed(error)
                    }
                    deadline?.cancel()
                    deadline = schedule(17) { [weak self] in self?.stop() }
                    // Give bluetoothd one turn to apply the requested mode. This
                    // never extends the independent setup deadline above.
                    _ = schedule(0.12) { [weak self] in
                        guard let self, self.peer != nil, self.liveLease?.phase == .opening else { return }
                        self.send(.liveConfigured)
                    }
                } catch { configurationFailed(error) }
            case .clearConflictWithConsent:
                do {
                    try SiriRemoteMicService.live.clearConflict()
                    send(.ready)
                    stop()
                } catch { configurationFailed(error) }
            }
            return
        }
        guard request == nil, let request = SiriMicrophoneIPC.decode(message, as: SiriServiceRequest.self),
              SiriRemoteProfile(rawValue: request.product) != nil else { stop(); return }
        user = xpc_connection_get_euid(peer)
        guard isConsoleUser else { stop(); return }
        guard SiriRemoteMicService.diagnosticLease.acquire(id) else {
            send(.failure("正在恢复蓝牙配置或已有语音会话，请稍后再试。"))
            stop()
            return
        }
        self.request = request
        switch request {
        case .clearConflictWithConsent(_, let conflict):
            prepareConfiguration(clearing: conflict)
        case .prepareLiveUntilStoppedWithConsent:
            guard remotesUnchanged() else {
                self.request = nil
                SiriRemoteMicService.diagnosticLease.release(id)
                send(.failure("已连接的 Siri Remote 有变化，请检查连接后重新启用。"))
                stop()
                return
            }
            prepareConfiguration(clearing: nil)
        }
    }

    private func prepareConfiguration(clearing conflict: SiriDiagnosticConflict?) {
        do { try SiriRemoteMicService.live.prepare(clearing: conflict) }
        catch { configurationFailed(error); return }
        deadline?.cancel()
        deadline = schedule(185) { [weak self] in self?.stop() }
        pendingGrant = SiriDiagnosticGrant(right: conflict == nil ? .diagnostic : .clearConflict)
        send(.requestGrant)
    }

    private func configurationFailed(_ error: Error) {
        let message = (error as? SiriLiveConfiguration.Issue)?.message ?? "无法准备系统蓝牙诊断。"
        Log.service.error("Siri Remote diagnostic check failed: \(message, privacy: .public)")
        send(.failure(message))
        stop()
    }

    private static var consoleUser: uid_t? {
        var current: uid_t = 0
        return SCDynamicStoreCopyConsoleUser(nil, &current, nil) == nil ? nil : current
    }

    private var isConsoleUser: Bool { user != 0 && user == Self.consoleUser }

    private func monitorPublisher() {
        deadline = schedule(5) { [weak self] in
            guard let self, let peer = self.peer else { return }
            guard self.isConsoleUser, xpc_connection_get_euid(peer) == self.user else { self.stop(); return }
            self.monitorPublisher()
        }
    }

    // Do not open, seize, or write the HID device from the privileged process.
    private func remotesUnchanged() -> Bool {
        guard case .prepareLiveUntilStoppedWithConsent(let product, let expected) = request,
              let sources = SiriRemoteSource.liveSources(
                product: product, in: SiriRemoteSource.managementDevices().map(\.source)
              ) else { return false }
        return Set(sources.compactMap(SiriLiveRemote.init)) == expected
    }

    private func send(_ reply: SiriServiceReply) {
        guard let peer, let message = SiriMicrophoneIPC.encode(reply) else { stop(); return }
        xpc_connection_send_message(peer, message)
    }

    private func stop() {
        guard let peer else { return }
        if directoryOnly {
            SiriRemoteMicService.directory.remove(owner: id)
        } else {
            liveLease?.stop()
            liveLease = nil
            pendingGrant?.revoke()
            pendingGrant = nil
            if request != nil { SiriRemoteMicService.restore(owner: id) }
        }
        self.peer = nil
        request = nil
        deadline?.cancel()
        deadline = nil
        xpc_connection_send_barrier(peer) { xpc_connection_cancel(peer) }
        SiriRemoteMicService.sessions -= 1
        SiriRemoteMicService.exitWhenIdle()
    }
}
