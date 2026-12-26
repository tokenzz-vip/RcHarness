import Foundation

/// Verify the remote inventory until the handshake completes. After that the
/// client checks the source of each press, and the service keeps checking the
/// session owner and the system configuration.
@MainActor
package final class SiriLiveLease {
    package enum Phase { case opening, active, stopped }
    package private(set) var phase: Phase = .opening
    private let schedule: SiriServiceSchedule
    private let ownerIsValid: () -> Bool
    private let remotesUnchanged: () -> Bool
    private let confirm: () throws -> Void
    private let observeChange: (@escaping @MainActor () -> Void) -> (() -> Void)?
    private var cancelObservation: (() -> Void)?
    private let onFailure: (Error) -> Void
    private var watch: DispatchWorkItem?

    package init(schedule: @escaping SiriServiceSchedule,
                 ownerIsValid: @escaping () -> Bool,
                 remotesUnchanged: @escaping () -> Bool,
                 confirm: @escaping () throws -> Void,
                 observeChange: @escaping (@escaping @MainActor () -> Void) -> (() -> Void)? = { _ in nil },
                 onFailure: @escaping (Error) -> Void) {
        self.schedule = schedule
        self.ownerIsValid = ownerIsValid
        self.remotesUnchanged = remotesUnchanged
        self.confirm = confirm
        self.observeChange = observeChange
        self.onFailure = onFailure
        monitor()
    }

    private var validForCurrentPhase: Bool {
        ownerIsValid() && (phase == .active || remotesUnchanged())
    }

    package func seal() throws {
        guard phase == .opening, validForCurrentPhase else { throw SiriLiveConfiguration.Issue.invalidSession }
        try confirm()
        phase = .active
        observeIfActive()
    }

    // React to the first change immediately. Coalesce further changes (including
    // our own writes) into one follow-up before watching the new file again.
    private func observeIfActive() {
        guard phase == .active, cancelObservation == nil else { return }
        cancelObservation = observeChange { [weak self] in
            guard let self, self.phase == .active, let cancel = self.cancelObservation else { return }
            self.cancelObservation = nil
            cancel()
            self.watch?.cancel()
            self.recheck()
            if self.phase == .active { self.monitor(after: 1) }
        }
    }

    private func recheck() {
        do {
            guard validForCurrentPhase else { throw SiriLiveConfiguration.Issue.ownerChanged }
            // Only the client can confirm an opening connection.
            if phase == .active {
                do { try confirm() }
                catch SiriLiveConfiguration.Issue.interruptedRepair {
                    // One fresh pass for a concurrent replacement. No retry
                    // loop and no reuse of a previous write or authorization.
                    guard ownerIsValid() else { throw SiriLiveConfiguration.Issue.ownerChanged }
                    try confirm()
                }
            }
        } catch {
            stop()
            onFailure(error)
        }
    }

    private func monitor(after interval: TimeInterval = 5) {
        watch = schedule(interval) { [weak self] in
            guard let self, self.phase != .stopped else { return }
            self.recheck()
            guard self.phase != .stopped else { return }
            self.observeIfActive()
            self.monitor()
        }
    }

    package func stop() {
        phase = .stopped
        cancelObservation?()
        cancelObservation = nil
        watch?.cancel()
        watch = nil
    }

    deinit {
        cancelObservation?()
        watch?.cancel()
    }
}
