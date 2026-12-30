import Foundation
import SiriRemoteSupport
@preconcurrency import XPC

/// A final reply belongs to the old connection only. Closing audio callbacks
/// must not lose the HID stop result or let a late reply affect a new press.
@MainActor
final class SiriStopConfirmation {
    private nonisolated static let key = "session.v1.microphoneStopped"
    private var completion: ((SiriStopResult) -> Void)?
    private var timer: DispatchWorkItem?

    init(schedule: RemoteVoiceSessionController.Scheduler, completion: @escaping (SiriStopResult) -> Void) {
        self.completion = completion
        timer = schedule(2) { [weak self] in self?.finish(.sessionUnconfirmed) }
    }

    nonisolated static func encode(_ stopped: Bool, in reply: xpc_object_t) {
        xpc_dictionary_set_bool(reply, key, stopped)
    }

    static func request(_ message: xpc_object_t, from peer: xpc_connection_t,
                        schedule: RemoteVoiceSessionController.Scheduler,
                        completion: @escaping (SiriStopResult) -> Void) {
        let confirmation = SiriStopConfirmation(schedule: schedule) { result in
            xpc_connection_cancel(peer)
            completion(result)
        }
        xpc_connection_send_message_with_reply(peer, message, .main) { reply in
            DispatchQueue.main.async { confirmation.receive(reply) }
        }
    }

    func receive(_ reply: xpc_object_t) {
        guard xpc_get_type(reply) == XPC_TYPE_DICTIONARY, xpc_dictionary_get_count(reply) == 1,
              let value = xpc_dictionary_get_value(reply, Self.key), xpc_get_type(value) == XPC_TYPE_BOOL
        else { finish(.sessionUnconfirmed); return }
        finish(xpc_bool_get_value(value) ? .confirmed : .deviceUnconfirmed)
    }

    private func finish(_ result: SiriStopResult) {
        let callback = completion
        completion = nil
        timer?.cancel()
        timer = nil
        callback?(result)
    }
}

/// The GUI can discover an existing owner but can create one only in response
/// to an explicit activation. A failed lookup never becomes an activation.
@MainActor
final class SiriSessionClient: SiriRemoteAudioTransport {
    private var product: Int?
    private var lookup: xpc_connection_t?
    private var peer: xpc_connection_t?
    private var launch: Process?
    private var retry: DispatchWorkItem?
    private var revision = 0
    private var session: ((SiriRemoteTransportEvent) -> Void)?
    private var press: (token: UUID, receive: (SiriRemoteTransportEvent) -> Void)?
    private(set) var canResumeLive = false
    private(set) var awaitingLiveControl = false
    private let schedule: RemoteVoiceSessionController.Scheduler
    private static var unavailable: String {
        tr("无法连接后台实时诊断。请检查后台运行许可，刚更新应用时请稍后重试。",
           "Couldn’t connect to live diagnostics. Check that background activity is allowed. If you just updated, try again shortly.")
    }

    init(schedule: @escaping RemoteVoiceSessionController.Scheduler = RemoteVoiceSessionController.mainQueue) {
        self.schedule = schedule
    }

    func select(_ profile: RemoteProfile) {
        product = profile.siriManagementMatching == nil ? nil : profile.productID
    }

    func attachExisting(receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        session = receive
        discover(activation: nil)
    }

    func prepareLive(receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        guard let product else { receive(.failure(tr("请先选择 Siri Remote。", "Select a Siri Remote first."))); return }
        session = receive
        discover(activation: product)
    }

    private func discover(activation: Int?) {
        let directory = xpc_connection_create_mach_service(SiriMicrophoneIPC.serviceID, .main,
                                                           UInt64(XPC_CONNECTION_MACH_SERVICE_PRIVILEGED))
        guard SiriMicrophoneIPC.secure(directory, peer: SiriMicrophoneIPC.serviceID) else {
            xpc_connection_cancel(directory)
            fail()
            return
        }
        let current = revision
        lookup = directory
        xpc_connection_set_event_handler(directory) { [weak self] message in
            DispatchQueue.main.async {
                guard let self, self.revision == current, let connection = self.lookup else { return }
                self.lookup = nil
                self.revision &+= 1
                xpc_connection_cancel(connection)
                if let endpoint = SiriSessionDirectory.resolve(message) {
                    // Starting a new owner was explicitly requested. If one
                    // already existed, only attach to it, never renew a grant.
                    let command: SiriSessionCommand
                    if let activation, self.launch != nil { command = .activate(activation) }
                    else { command = .attach }
                    self.connect(endpoint, command: command)
                } else if SiriSessionDirectory.isAbsent(message) {
                    guard let activation else { self.session?(.authorizationCancelled); return }
                    self.startOwner(for: activation)
                } else {
                    self.fail()
                }
            }
        }
        xpc_connection_activate(directory)
        xpc_connection_send_message(directory, SiriSessionDirectory.lookup())
    }

    private func startOwner(for product: Int) {
        if launch == nil {
            let process = Process()
            process.executableURL = Bundle.main.executableURL
            process.arguments = ["--siri-live-session"]
            process.standardInput = FileHandle.nullDevice
            process.standardOutput = FileHandle.nullDevice
            process.standardError = FileHandle.nullDevice
            do { try process.run() } catch { fail(); return }
            launch = process
        }
        guard launch?.isRunning == true else { fail(); return }
        let current = revision
        // The controller bounds the entire lookup and launch to five seconds.
        retry = schedule(0.12) { [weak self] in
            guard let self, self.revision == current else { return }
            self.discover(activation: product)
        }
    }

    private func connect(_ endpoint: xpc_endpoint_t, command: SiriSessionCommand) {
        let connection = xpc_connection_create_from_endpoint(endpoint)
        guard SiriMicrophoneIPC.secure(connection, peer: SiriMicrophoneIPC.appID) else {
            xpc_connection_cancel(connection)
            fail()
            return
        }
        peer = connection
        let current = revision
        xpc_connection_set_target_queue(connection, .main)
        xpc_connection_set_event_handler(connection) { [weak self] message in
            DispatchQueue.main.async {
                guard let self, self.revision == current, let peer = self.peer else { return }
                guard xpc_connection_get_euid(peer) == geteuid(),
                      let event = SiriMicrophoneIPC.decode(message, as: SiriSessionEvent.self) else {
                    self.fail()
                    return
                }
                self.handle(event, request: command)
            }
        }
        xpc_connection_activate(connection)
        if !send(command) { fail() }
    }

    private func handle(_ event: SiriSessionEvent, request: SiriSessionCommand) {
        switch event {
        case .authorizing: session?(.authorizing)
        case .submitted: session?(.authorizationSubmitted)
        case .challenged: session?(.authorizationRepeated)
        case .cancelled: session?(.authorizationCancelled)
        case .stopUnconfirmed: session?(.stopUnconfirmed)
        case .failed(let message): session?(.failure(message))
        case .ready:
            guard !canResumeLive else { return }
            if case .activate = request, !send(.retainSession) { fail(); return }
            launch = nil
            canResumeLive = true
            session?(.ready)
        case .waiting(let id):
            if press?.token == id { awaitingLiveControl = true }
        case .bound(let id, let handle):
            guard let press, press.token == id else { return }
            awaitingLiveControl = false
            press.receive(.bound(handle))
        case .frame(let id, let data):
            guard let press, press.token == id else { return }
            press.receive(.frame(data))
        case .pressFailed(let id, let reason):
            guard let press, press.token == id else { return }
            press.receive(.failure(reason))
        }
    }

    private func fail() {
        let receive = session
        detach()
        receive?(.failure(Self.unavailable))
    }

    @discardableResult
    private func send(_ command: SiriSessionCommand) -> Bool {
        guard let peer, let message = SiriMicrophoneIPC.encode(command) else { return false }
        xpc_connection_send_message(peer, message)
        return true
    }

    func open(source: SiriRemoteSource, receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        guard canResumeLive, source.productID == product, press == nil else {
            receive(.failure(tr("请检查当前 Siri Remote 和实时诊断状态。", "Check the selected Siri Remote and live diagnostics.")))
            return
        }
        let token = UUID()
        press = (token, receive)
        if !send(.press(token, source.productID, source.physicalID, source.address)) {
            press = nil
            receive(.failure(Self.unavailable))
        }
    }

    @discardableResult
    func close() -> Bool {
        awaitingLiveControl = false
        guard let press else { return true }
        self.press = nil
        return send(.release(press.token))
    }

    func revoke() { disconnect(stop: true) }
    func detach() { disconnect(stop: false) }

    func stopLive(completion: @escaping (SiriStopResult) -> Void) {
        guard canResumeLive, let peer, xpc_connection_get_euid(peer) == geteuid(),
              let message = SiriMicrophoneIPC.encode(SiriSessionCommand.stop) else {
            revoke()
            completion(.sessionUnconfirmed)
            return
        }
        // Transfer this connection to the one-shot reply. The owner ends the
        // press and the session together, so do not send a separate release.
        self.peer = nil
        press = nil
        disconnect(stop: false)
        SiriStopConfirmation.request(message, from: peer, schedule: schedule, completion: completion)
    }

    private func disconnect(stop: Bool) {
        revision &+= 1
        retry?.cancel()
        retry = nil
        if let lookup { xpc_connection_cancel(lookup) }
        lookup = nil
        launch = nil
        close()
        if let peer {
            if stop { send(.stop) }
            xpc_connection_send_barrier(peer) { xpc_connection_cancel(peer) }
        }
        peer = nil
        session = nil
        product = nil
        canResumeLive = false
    }
}
