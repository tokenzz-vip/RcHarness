import Foundation
import SiriRemoteSupport
@preconcurrency import XPC

/// Only signed copies of the GUI and the unprivileged session owner speak
/// this protocol. Neither raw diagnostic packets nor grants have a wire case.
enum SiriSessionCommand: Codable, Equatable {
    case attach
    case activate(Int)
    case retainSession
    case press(UUID, Int, String?, String?)
    case release(UUID)
    case stop
}

enum SiriSessionEvent: Codable, Equatable {
    case authorizing, submitted, challenged, cancelled, ready, failed(String)
    case waiting(UUID), bound(UUID, UInt16), frame(UUID, Data), pressFailed(UUID, String), stopUnconfirmed
}

/// A disconnected GUI always loses its microphone. Only an acknowledged
/// diagnostic link can remain open without a controller.
@MainActor
final class SiriSessionOwner {
    private enum Phase { case idle, opening, confirming, active, stopped }
    private var phase = Phase.idle
    private let transport: SiriLiveTransport
    private var press: UUID?
    private var bound = false
    private var microphoneStopped = true
    private(set) var client: UUID?
    var send: ((UUID, SiriSessionEvent) -> Void)?
    var onStop: (() -> Void)?

    init(transport: SiriLiveTransport) { self.transport = transport }

    func accept(_ command: SiriSessionCommand, from id: UUID, isLauncher: Bool,
                stopReply: ((Bool) -> Void)? = nil) -> Bool {
        switch command {
        case .activate(let product):
            guard phase == .idle, isLauncher, let profile = Self.profile(product) else { return false }
            client = id
            phase = .opening
            transport.select(profile)
            transport.prepareLive { [weak self] in self?.sessionEvent($0) }
        case .attach:
            guard phase == .active, client == nil else { return false }
            // An app replacement can leave the old executable running but
            // unable to verify its service. Release its published endpoint
            // instead of sending every subsequent GUI back to a dead lease.
            guard transport.canResumeLive else {
                stop()
                return false
            }
            client = id
            send?(id, .ready)
            if !microphoneStopped { send?(id, .stopUnconfirmed) }
        case .retainSession:
            guard client == id, phase == .confirming else { return false }
            phase = .active
        case .stop:
            guard client == id else { return false }
            stop(reply: stopReply)
        case .press(let token, let product, let physicalID, let address):
            guard client == id, phase == .active, press == nil,
                  let profile = Self.profile(product) else { return false }
            guard transport.canResumeLive else {
                sessionEvent(.failure(tr("无法确认后台实时诊断状态，会话已结束。请检查语音服务并重新启用。",
                    "The session ended because live diagnostics could not be verified. Check the voice service, then enable the microphone again.")))
                return true
            }
            let button = SiriRemoteSource(productID: product, physicalID: physicalID, address: address)
            press = token
            transport.select(profile)
            transport.open(source: button) { [weak self] event in
                guard let self, self.client == id, self.press == token else { return }
                switch event {
                case .bound(let handle):
                    guard !self.bound, handle <= 0x0EFF else { return }
                    self.bound = true
                    self.send?(id, .bound(token, handle))
                case .frame(let frame):
                    guard self.bound, (2...100).contains(frame.count), frame.first == 0xB8 else { return }
                    self.send?(id, .frame(token, frame))
                case .failure(let message):
                    self.endPress()
                    self.send?(id, .pressFailed(token, message))
                default: break
                }
            }
            if press == token, transport.awaitingLiveControl { send?(id, .waiting(token)) }
        case .release(let token):
            guard client == id, phase == .active else { return false }
            if press == token { endPress() }
        }
        return true
    }

    private static func profile(_ product: Int) -> RemoteProfile? {
        RemoteProfiles.all.first { $0.productID == product && $0.siriManagementMatching != nil }
    }

    private func sessionEvent(_ event: SiriRemoteTransportEvent) {
        guard phase != .stopped else { return }
        if case .failure(let error) = event {
            let recipient = client
            stop { [weak self] stopped in
                guard let recipient else { return }
                let detail = stopped ? error : error + "\n" + SiriStopResult.unconfirmedDeviceMessage
                self?.send?(recipient, .failed(detail))
            }
            return
        }
        guard phase == .opening, let client else { return }
        switch event {
        case .authorizing: send?(client, .authorizing)
        case .authorizationSubmitted: send?(client, .submitted)
        case .authorizationRepeated: send?(client, .challenged)
        case .authorizationCancelled:
            send?(client, .cancelled)
            stop()
        case .ready:
            phase = .confirming
            send?(client, .ready)
        default: break
        }
    }

    private func endPress() {
        guard press != nil else { return }
        press = nil
        bound = false
        microphoneStopped = transport.close()
        if !microphoneStopped, let client { send?(client, .stopUnconfirmed) }
    }

    func disconnect(_ id: UUID) {
        guard client == id else { return }
        client = nil
        endPress()
        if phase != .active { stop() }
    }

    func stop(reply: ((Bool) -> Void)? = nil) {
        guard phase != .stopped else { return }
        phase = .stopped
        client = nil
        endPress()
        transport.revoke()
        // A release may already be in flight. Report its result even when
        // the GUI has detached the audio callbacks for this session.
        reply?(microphoneStopped)
        onStop?()
    }
}

/// The same signed executable runs as the logged-in user, without AppKit's
/// app lifecycle. The daemon only publishes this anonymous listener.
@MainActor
final class SiriSessionHost {
    private let launcher = getppid()
    private let owner = SiriSessionOwner(transport: SiriRemoteTransport())
    private let listener = xpc_connection_create(nil, .main)
    private var registration: xpc_connection_t?
    private var clients: [UUID: xpc_connection_t] = [:]
    private var startup: DispatchWorkItem?
    private var published = false

    static func run() {
        guard geteuid() != 0, getuid() == geteuid(), getppid() > 1 else { return }
        // A GUI launchd job may clean up its process group on normal quit.
        guard getpgrp() == getpid() || setpgid(0, 0) == 0 else { return }
        let host = SiriSessionHost()
        guard host.start() else { return }
        let keepAlive = Port()
        RunLoop.main.add(keepAlive, forMode: .default)
        withExtendedLifetime(host) { RunLoop.main.run() }
    }

    private func start() -> Bool {
        owner.send = { [weak self] id, event in
            guard let self, let client = self.clients[id] else { return }
            guard let message = SiriMicrophoneIPC.encode(event) else { self.drop(id); return }
            xpc_connection_send_message(client, message)
        }
        owner.onStop = { [weak self] in self?.finish() }
        xpc_connection_set_event_handler(listener) { [weak self] candidate in
            DispatchQueue.main.async { self?.connect(candidate) }
        }
        xpc_connection_activate(listener)
        let endpoint = xpc_endpoint_create(listener)
        let directory = xpc_connection_create_mach_service(SiriMicrophoneIPC.serviceID, .main,
                                                           UInt64(XPC_CONNECTION_MACH_SERVICE_PRIVILEGED))
        guard SiriMicrophoneIPC.secure(directory, peer: SiriMicrophoneIPC.serviceID) else { return false }
        registration = directory
        xpc_connection_set_event_handler(directory) { [weak self] message in
            DispatchQueue.main.async {
                guard let self else { return }
                guard !self.published, SiriSessionDirectory.published(message) else { self.owner.stop(); return }
                self.published = true
            }
        }
        xpc_connection_activate(directory)
        xpc_connection_send_message(directory, SiriSessionDirectory.publish(endpoint))
        startup = RemoteVoiceSessionController.mainQueue(after: 8) { [weak self] in
            guard let self, self.owner.client == nil else { return }
            self.owner.stop()
        }
        return true
    }

    private func connect(_ candidate: xpc_object_t) {
        guard xpc_get_type(candidate) == XPC_TYPE_CONNECTION else { owner.stop(); return }
        guard SiriMicrophoneIPC.secure(candidate, peer: SiriMicrophoneIPC.appID) else {
            xpc_connection_cancel(candidate)
            return
        }
        // The session owner runs without the dashboard and can outlive a GUI launch.
        AppLanguage(preference: UserDefaults.standard.string(forKey: SettingsKeys.appLanguage)).apply()
        let id = UUID()
        clients[id] = candidate
        xpc_connection_set_target_queue(candidate, .main)
        xpc_connection_set_event_handler(candidate) { [weak self] message in
            DispatchQueue.main.async {
                guard let self, let peer = self.clients[id] else { return }
                guard xpc_connection_get_euid(peer) == geteuid(),
                      let command = SiriMicrophoneIPC.decode(message, as: SiriSessionCommand.self),
                      self.owner.accept(command, from: id, isLauncher: xpc_connection_get_pid(peer) == self.launcher,
                                        stopReply: { stopped in
                          guard let reply = xpc_dictionary_create_reply(message) else { return }
                          SiriStopConfirmation.encode(stopped, in: reply)
                          xpc_connection_send_message(peer, reply)
                      })
                else { self.drop(id); return }
                self.startup?.cancel()
                self.startup = nil
            }
        }
        xpc_connection_activate(candidate)
    }

    private func drop(_ id: UUID) {
        guard let client = clients.removeValue(forKey: id) else { return }
        xpc_connection_cancel(client)
        owner.disconnect(id)
    }

    private func finish() {
        startup?.cancel()
        if let registration { xpc_connection_cancel(registration) }
        let pending = DispatchGroup()
        for peer in clients.values {
            pending.enter()
            xpc_connection_send_barrier(peer) { xpc_connection_cancel(peer); pending.leave() }
        }
        pending.notify(queue: .main) { exit(EXIT_SUCCESS) }
    }
}
