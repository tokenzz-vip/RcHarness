import Foundation

@MainActor
protocol RemoteVoiceAudioOutput: AnyObject {
    func prepareForPress()
    func begin()
    func append(_ pcm: [Int16])
    func end(onTailPlayed: (() -> Void)?)
    func stop()
    func releaseWhenFinished(completion: @escaping () -> Void)
}

extension RemoteMicrophoneOutput: RemoteVoiceAudioOutput {}

/// All entry points and scheduled operations run on the main queue. A session
/// captures one mapping and owns its key edges, buffered audio and drain reply.
@MainActor
final class RemoteVoiceSessionController {
    typealias Scheduler = (TimeInterval, @escaping () -> Void) -> DispatchWorkItem
    struct DictationTarget {
        static let maximumWait: TimeInterval = 0.35
        static let probeInterval: TimeInterval = 0.04
        static let stopTimeout: TimeInterval = 0.06
        static let stopTapDuration: TimeInterval = 0.05
        typealias Reply = (AudioDeviceCatalog.InputActivity) -> Void
        let readActivity: (@escaping Reply) -> Void
        let confirmStop: (AudioDeviceCatalog.InputProcess, @escaping Reply) -> Void

        init(uid: String) {
            readActivity = { AudioDeviceCatalog.shared.readInputActivity(uid: uid, completion: $0) }
            confirmStop = { reader, reply in
                AudioDeviceCatalog.shared.readInputActivity(uid: uid, checkingStopOf: reader, completion: reply)
            }
        }

        init(readActivity: @escaping (@escaping Reply) -> Void) {
            self.readActivity = readActivity
            confirmStop = { _, reply in readActivity(reply) }
        }
    }
    nonisolated static func mainQueue(after delay: TimeInterval, operation: @escaping () -> Void) -> DispatchWorkItem {
        let work = DispatchWorkItem(block: operation)
        DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: work)
        return work
    }

    private final class StopCheck {
        var result: AudioDeviceCatalog.InputActivity?
    }

    private final class Session {
        let id: Int
        var mapping: ButtonMapping?
        var tap = false
        var toggle = false
        var endToggleWithStream = false
        var physicalDown = false
        var released = false
        var streamStarted = false
        var streamEnded = false
        var outputActive = false
        var releaseRegistered = false
        var endSent = false
        var keyDown = false
        var startTapStarted = false
        var startTapFinished = false
        var target: DictationTarget?
        var probeOnFirstAudio = false
        var weChatReader: AudioDeviceCatalog.InputProcess?
        var stopRequestedAt: TimeInterval?
        var stopCheck: StopCheck?
        var stopTapStarted = false
        var gateOpen = false
        var finishRequested = false
        var cancelled = false
        var closed = false
        var pcm = PCMBacklog()
        var onWaitingOverflow: (() -> Void)?
        var droppedSamples = 0
        var tasks: [DispatchWorkItem] = []
        init(id: Int) { self.id = id }
    }

    private let output: RemoteVoiceAudioOutput
    private let shouldRouteRemoteAudio: () -> Bool
    private let sendKey: (ButtonMapping, Bool) -> Void
    private let schedule: Scheduler
    private let now: () -> TimeInterval
    private let logger: (String) -> Void
    private let tapDuration: TimeInterval = 0.12
    private var nextID = 0
    // One active session and up to two waiting presses; rapid presses cannot
    // retain unlimited audio or overwrite a key which still needs releasing.
    private static let maximumSessions = 3
    private var sessions: [Session] = []
    private var idleCompletions: [() -> Void] = []
    private var physicalSession: Session?
    private var bluetoothSession: Session?
    private var current: Session? { sessions.first }
    var isIdle: Bool { sessions.isEmpty }
    var isQueueFull: Bool { sessions.count >= Self.maximumSessions }

    init(output: RemoteVoiceAudioOutput, schedule: @escaping Scheduler = mainQueue,
         now: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime },
         logger: @escaping (String) -> Void = AudioDiagnostics.log,
         shouldRouteRemoteAudio: @escaping () -> Bool = { true },
         sendKey: @escaping (ButtonMapping, Bool) -> Void) {
        self.output = output
        self.schedule = schedule
        self.now = now
        self.logger = logger
        self.shouldRouteRemoteAudio = shouldRouteRemoteAudio
        self.sendKey = sendKey
    }

    func press(mapping: ButtonMapping, fnTap: Bool, toggle: Bool = false, endToggleWithStream: Bool = false,
               target: DictationTarget? = nil) {
        if let physicalSession, physicalSession.physicalDown, !physicalSession.closed { return }
        guard let session = sessions.first(where: { $0.mapping == nil && !$0.closed }) ?? makeSession() else { return }
        session.toggle = toggle
        session.target = target
        session.endToggleWithStream = endToggleWithStream
        bindPress(session, mapping: mapping, tap: toggle || (fnTap && mapping.action == .fn))
    }

    /// Siri Remote starts only after audio is verified. Bind the key and the
    /// stream together, even when an older session still owns the output.
    func beginSiriStream(mapping: ButtonMapping,
                         onWaitingOverflow: @escaping () -> Void = {}) -> Bool {
        guard physicalSession == nil, bluetoothSession == nil, idleCompletions.isEmpty,
              let session = makeSession() else { return false }
        session.streamStarted = true
        session.onWaitingOverflow = onWaitingOverflow
        bluetoothSession = session
        bindPress(session, mapping: mapping, tap: false)
        return true
    }

    /// A failed capture must not interrupt another press's last samples.
    /// Mode changes and shutdown also call cancel() to discard the full queue.
    func cancelSiriStream() {
        guard let session = bluetoothSession else { return }
        if current === session {
            cancel()
        } else {
            bluetoothSession = nil
            complete(session)
        }
    }

    private func bindPress(_ session: Session, mapping: ButtonMapping, tap: Bool) {
        session.mapping = mapping
        session.tap = tap
        session.physicalDown = true
        physicalSession = session
        log(session, "press action=\(mapping.action.rawValue) tap=\(session.tap)")
        if current === session { activateIfPossible() }
    }

    func release() {
        guard let session = physicalSession, !session.released else { return }
        session.physicalDown = false
        physicalSession = nil
        if session.toggle { return }
        session.released = true
        log(session, "release")
        if current === session, session.outputActive {
            registerDrain(session)
        } else if current === session, !shouldRouteRemoteAudio() {
            session.finishRequested = true
            closeTarget(session)
        }
    }

    /// A stop press is consumed by the input router, including its release.
    /// The original key release never ends latch-to-talk. Host-controlled
    /// capture can wait for its STOP and drain instead of cutting off the tail.
    @discardableResult
    func finishToggle(waitForStreamEnd: Bool = false) -> Bool {
        guard let session = current, session.toggle, !session.released, !session.closed,
              !session.cancelled else { return false }
        session.released = true
        session.finishRequested = true
        session.stopRequestedAt = now()
        log(session, "stop_requested")
        if session.outputActive {
            if !waitForStreamEnd { session.streamEnded = true }
            pump(session)
        } else {
            closeTarget(session)
        }
        return true
    }

    func handle(_ event: RemoteVoiceStreamEvent) {
        switch event {
        case .started:
            if let bluetoothSession, !bluetoothSession.streamEnded, !bluetoothSession.closed { return }
            guard let session = sessions.first(where: { !$0.streamStarted && !$0.closed }) ?? makeSession() else { return }
            session.streamStarted = true
            bluetoothSession = session
            log(session, "ble_start")
            if session.mapping == nil {
                // BLE can beat HID, but BLE alone must never open the target or
                // leak audio if Input Monitoring is unavailable.
                session.tasks.append(schedule(1) { [weak self, weak session] in
                    guard let self, let session, session.mapping == nil, !session.closed else { return }
                    self.log(session, "unmatched_ble_start discarded")
                    self.complete(session)
                })
            }
            activateIfPossible()
        case .ended:
            guard let session = bluetoothSession ?? current.flatMap({ $0.endToggleWithStream ? $0 : nil }) else { return }
            bluetoothSession = nil
            session.streamEnded = true
            let wait = session.stopRequestedAt.map { Int(((now() - $0) * 1000).rounded()) }
            if session.toggle, session.endToggleWithStream {
                if session.stopRequestedAt == nil { session.stopRequestedAt = now() }
                session.released = true
                session.finishRequested = true
            }
            log(session, wait.map { "ble_stop request_to_stream_end_ms=\($0)" } ?? "ble_stop")
            pump(session)
        case .cancelled:
            cancel()
        }
    }

    func append(_ samples: [Int16]) {
        guard let session = bluetoothSession, !session.closed, !session.cancelled, !samples.isEmpty else { return }
        // Never trigger Siri with only the tail of a queued command.
        let waiting = current !== session && session.onWaitingOverflow != nil
        let bufferingStart = !session.gateOpen && session.target != nil
        let limit = waiting || bufferingStart ? PCMBacklog.startupVoiceLimit : PCMBacklog.voiceLimit
        if waiting, samples.count > limit - session.pcm.count {
            log(session, "queued_audio_overflow")
            cancelSiriStream()
            session.onWaitingOverflow?()
            return
        }
        session.droppedSamples += session.pcm.append(samples, limit: limit)
        // A receiver can already be reading while the start key is held.
        // Every packet unnecessarily queued here also delays the final tap.
        if session.probeOnFirstAudio { probeInput(session) }
        pump(session)
    }

    func cancel(completion: (() -> Void)? = nil) {
        if let completion { idleCompletions.append(completion) }
        cancelSessions(discardHeldKey: nil)
    }

    func discardOnUserSwitch(clearHeldKey: @escaping (ButtonMapping) -> Void) {
        cancelSessions(discardHeldKey: clearHeldKey)
    }

    private func cancelSessions(discardHeldKey: ((ButtonMapping) -> Void)?) {
        physicalSession = nil
        bluetoothSession = nil
        guard let session = current else { output.stop(); notifyIdle(); return }
        for waiting in sessions.dropFirst() {
            waiting.closed = true
            waiting.tasks.forEach { $0.cancel() }
        }
        sessions = [session]
        session.cancelled = true
        session.finishRequested = true
        session.pcm.removeAll()
        // Invalidate the drain reply before stop can synchronously complete it.
        if session.outputActive { session.stopCheck = nil }
        session.outputActive = false
        output.stop()
        log(session, "cancel")
        if let discardHeldKey {
            if session.keyDown, let mapping = session.mapping { discardHeldKey(mapping) }
            complete(session)
            return
        }
        closeTarget(session)
    }

    private func makeSession() -> Session? {
        guard !isQueueFull else {
            logger("[RcHarness] voice trigger backlog full; press discarded")
            return nil
        }
        nextID += 1
        let session = Session(id: nextID)
        sessions.append(session)
        return session
    }

    private func activateIfPossible() {
        guard let session = current, let mapping = session.mapping,
              !session.outputActive, !session.finishRequested, !session.cancelled, !session.closed else { return }
        session.outputActive = shouldRouteRemoteAudio()
        if session.outputActive {
            output.prepareForPress()
            output.begin()
        }
        // A synchronous preparation failure may cancel this session.
        guard current === session, !session.closed, !session.cancelled else { return }
        session.startTapStarted = session.tap
        if session.tap, session.outputActive, let target = session.target {
            // A client that was already listening cannot identify this shortcut.
            target.readActivity { [weak self, weak session] activity in
                guard let self, let session, self.current === session, !session.cancelled,
                      !session.gateOpen, case .idle = activity else { return }
                if session.startTapFinished || !session.pcm.isEmpty { self.probeInput(session) }
                else { session.probeOnFirstAudio = true }
            }
        }
        emit(session, mapping: mapping, down: true, reason: session.tap ? "start_tap" : "hold")
        if session.outputActive, session.target != nil {
            // This deadline is independent of HAL. Even a hung query must not
            // strand a short utterance or leave its toggle open indefinitely.
            session.tasks.append(schedule(DictationTarget.maximumWait) { [weak self, weak session] in
                guard let self, let session else { return }
                self.openInput(session)
            })
        } else {
            session.gateOpen = true
            pump(session)
        }
        if session.tap {
            session.tasks.append(schedule(tapDuration) { [weak self, weak session] in
                guard let self, let session, self.current === session, !session.closed else { return }
                self.emit(session, mapping: mapping, down: false, reason: "start_tap")
                session.startTapFinished = true
                if session.finishRequested && !session.outputActive { self.closeTarget(session) }
                else if session.probeOnFirstAudio { self.probeInput(session) }
            })
        }
        if session.released { registerDrain(session) }
    }

    private func probeInput(_ session: Session) {
        session.probeOnFirstAudio = false
        guard current === session, !session.gateOpen, !session.cancelled, let target = session.target else { return }
        let started = now()
        target.readActivity { [weak self, weak session] activity in
            guard let self, let session, self.current === session, !session.cancelled else { return }
            // The 350 ms deadline releases speech, not ownership. A query
            // already in flight can still identify the reader of this press.
            if session.gateOpen {
                if !session.finishRequested, self.now() - started <= DictationTarget.maximumWait,
                   case let .recording(reader) = activity, reader.bundleID == VoiceInputTool.weChat.bundleIdentifier {
                    session.weChatReader = reader
                }
                return
            }
            if case let .recording(process) = activity,
               VoiceInputTool.allCases.contains(where: { $0.bundleIdentifier == process.bundleID }) {
                self.openInput(session, reader: process)
                return
            }
            session.tasks.append(self.schedule(DictationTarget.probeInterval) { [weak self, weak session] in
                guard let self, let session else { return }
                self.probeInput(session)
            })
        }
    }

    private func openInput(_ session: Session, reader: AudioDeviceCatalog.InputProcess? = nil) {
        guard current === session, !session.gateOpen, !session.cancelled else { return }
        session.gateOpen = true
        if reader?.bundleID == VoiceInputTool.weChat.bundleIdentifier { session.weChatReader = reader }
        log(session, "input_ready buffered_samples=\(session.pcm.count) recording=\(reader != nil)")
        pump(session)
    }

    private func pump(_ session: Session) {
        guard current === session, session.outputActive, session.gateOpen,
              !session.closed, !session.cancelled else { return }
        for packet in session.pcm.drain() {
            guard !session.cancelled, !session.closed else { return }
            output.append(packet)
        }
        if session.streamEnded, !session.endSent {
            session.endSent = true
            // Register before end: an empty stream may finish immediately.
            registerDrain(session)
            output.end { [weak self, weak session] in
                guard let self, let session, self.current === session, session.outputActive,
                      !session.cancelled, session.weChatReader != nil else { return }
                self.checkStop(session)
            }
        }
    }

    private func registerDrain(_ session: Session) {
        guard session.outputActive, !session.releaseRegistered, !session.closed else { return }
        session.releaseRegistered = true
        output.releaseWhenFinished { [weak self, weak session] in
            guard let self, let session, self.current === session,
                  session.outputActive, !session.closed else { return }
            session.outputActive = false
            if session.toggle, !session.released, !session.cancelled {
                self.log(session, "audio_drained waiting_for_remote_key")
                return
            }
            session.finishRequested = true
            self.log(session, "drain_finished remote_stop=\(session.streamEnded)")
            self.closeTarget(session)
        }
    }

    // Start the query when the last sample plays. The loopback still gets
    // its full grace period before we allow either edge of the stop tap.
    private func checkStop(_ session: Session) {
        guard let target = session.target, let reader = session.weChatReader else { return }
        let check = StopCheck()
        session.stopCheck = check
        // A rebuilt output can report a new tail. Only its reply is current.
        let finish: (AudioDeviceCatalog.InputActivity) -> Void = { [weak self, weak session, weak check] activity in
            guard let self, let session, let check, self.current === session, session.stopCheck === check,
                  check.result == nil else { return }
            // WeChat may stop by itself during the receiver grace period.
            // Recheck a still-active reader just before sending the toggle.
            if session.outputActive || !session.startTapFinished, activity == .recording(reader) {
                session.stopCheck = nil
                return
            }
            check.result = activity
            if !session.outputActive, session.finishRequested { self.closeTarget(session) }
        }
        session.tasks.append(schedule(DictationTarget.stopTimeout) { finish(.unknown) })
        if session.outputActive { target.readActivity(finish) }
        else { target.confirmStop(reader, finish) }
    }

    private func closeTarget(_ session: Session) {
        guard current === session, !session.closed else { return }
        guard let mapping = session.mapping else { complete(session); return }
        if session.tap, session.startTapStarted {
            guard session.startTapFinished, session.gateOpen || session.cancelled, !session.stopTapStarted else { return }
            if session.weChatReader != nil {
                // Cancellation or an output failure may have no played tail.
                guard let check = session.stopCheck else { checkStop(session); return }
                guard let activity = check.result else { return }
                stopTap(session, mapping: mapping, activity: activity)
            } else {
                stopTap(session, mapping: mapping, activity: .unknown)
            }
        } else {
            if session.keyDown { emit(session, mapping: mapping, down: false, reason: "release") }
            complete(session)
        }
    }

    private func stopTap(_ session: Session, mapping: ButtonMapping, activity: AudioDeviceCatalog.InputActivity) {
        guard current === session, !session.closed, !session.stopTapStarted else { return }
        // Never use a missing process, another microphone or a timed-out read
        // as evidence that the input method stopped on its own.
        if let reader = session.weChatReader, case let .idle(clients) = activity, clients.contains(reader) {
            log(session, "target_already_stopped")
            complete(session)
            return
        }
        session.stopTapStarted = true
        emit(session, mapping: mapping, down: true, reason: "stop_tap")
        let duration = session.target == nil ? tapDuration : DictationTarget.stopTapDuration
        session.tasks.append(schedule(duration) { [weak self, weak session] in
            guard let self, let session, self.current === session, !session.closed else { return }
            self.emit(session, mapping: mapping, down: false, reason: "stop_tap")
            self.complete(session)
        })
    }

    private func complete(_ session: Session) {
        guard !session.closed else { return }
        let wasCurrent = current === session
        session.closed = true
        session.tasks.forEach { $0.cancel() }
        session.tasks.removeAll()
        session.pcm.removeAll()
        log(session, "closed dropped_samples=\(session.droppedSamples)")
        sessions.removeAll { $0 === session }
        if physicalSession === session { physicalSession = nil }
        if wasCurrent { activateIfPossible() }
        notifyIdle()
    }

    private func emit(_ session: Session, mapping: ButtonMapping, down: Bool, reason: String) {
        session.keyDown = down
        var message = "key action=\(mapping.action.rawValue) down=\(down) reason=\(reason)"
        if !down, session.stopTapStarted, let start = session.stopRequestedAt {
            message += " stop_to_key_up_ms=\(Int(((now() - start) * 1000).rounded()))"
        }
        log(session, message)
        sendKey(mapping, down)
    }

    private func log(_ session: Session, _ message: String) {
        logger("[RcHarness] voice trigger session=\(session.id) \(message)")
    }

    private func notifyIdle() {
        guard sessions.isEmpty else { return }
        let completions = idleCompletions
        idleCompletions.removeAll()
        completions.forEach { $0() }
    }
}
