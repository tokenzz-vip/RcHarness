import Foundation

/// Read the actual front process both on notification and before deferred input.
/// The same profile can be shared by two applications with different input targets.
@MainActor
final class ForegroundInputRouter {
    private let read: () -> HarnessRunningApplication?
    private let gestures: RemoteGestureController
    private let schedule: RemoteVoiceSessionController.Scheduler
    private var current: HarnessRunningApplication?
    private var macroWork: DispatchWorkItem?
    private var requestedTarget: ButtonMapping?
    private var globalMacro = false
    private let onChange: (HarnessRunningApplication?) -> Void

    init(gestures: RemoteGestureController,
         schedule: @escaping RemoteVoiceSessionController.Scheduler = RemoteVoiceSessionController.mainQueue,
         read: @escaping () -> HarnessRunningApplication?,
         onChange: @escaping (HarnessRunningApplication?) -> Void) {
        self.gestures = gestures
        self.schedule = schedule
        self.read = read
        self.onChange = onChange
        gestures.beforeTimer = { [weak self] in self?.refresh() }
    }

    func refresh() {
        let app = read()
        guard current != app else { return }
        current = app
        gestures.foregroundDidChange()
        if let target = requestedTarget {
            // A launch request is not proof that the target received focus.
            if matches(target) { requestedTarget = nil }
            else if app != nil { cancelMacros() }
        } else if !globalMacro {
            cancelMacros()
        }
        onChange(app)
    }

    func cancelMacros() {
        macroWork?.cancel()
        macroWork = nil
        requestedTarget = nil
        globalMacro = false
    }

    func play(_ plan: MacroExecutionPlan, isGlobal: Bool, send: @escaping (MacroExecutionPlan.Event) -> Void) {
        cancelMacros()
        guard !plan.events.isEmpty else { return }
        globalMacro = isGlobal
        scheduleStep(plan.events[...], delay: 0, send: send)
    }

    // Schedule only the next step. When launching an application, a short or zero
    // user delay must not send the rest of the macro to the previous application.
    private func scheduleStep(_ events: ArraySlice<MacroExecutionPlan.Event>, delay: TimeInterval,
                              wait: TimeInterval = 2, send: @escaping (MacroExecutionPlan.Event) -> Void) {
        guard let event = events.first else { return }
        macroWork = schedule(delay) { [weak self] in
            guard let self else { return }
            self.refresh()
            guard self.macroWork != nil else { return }
            if let requested = self.requestedTarget, !self.matches(requested) {
                let remaining = wait - delay
                guard remaining > 0.0001 else {
                    self.cancelMacros()
                    return
                }
                self.scheduleStep(events, delay: min(0.05, remaining), wait: remaining, send: send)
                return
            }
            let rest = events.dropFirst()
            if let next = rest.first {
                let opensApp = event.mapping.action == .openApplication || event.mapping.action.harnessFocusTarget != nil
                self.requestedTarget = opensApp ? event.mapping : nil
                self.scheduleStep(rest, delay: next.offset - event.offset, send: send)
            } else {
                self.macroWork = nil
                self.requestedTarget = nil
                self.globalMacro = false
            }
            send(event)
        }
    }

    private func matches(_ target: ButtonMapping) -> Bool {
        guard let current else { return false }
        if let id = target.action.harnessFocusTarget?.rawValue,
           let harness = HarnessConfiguration.defaults.first(where: { $0.id == id }) {
            return harness.matches(applicationPath: current.applicationPath, bundleIdentifier: current.bundleIdentifier)
        }
        guard let path = target.applicationPath, let front = current.applicationPath else { return false }
        return URL(fileURLWithPath: path).standardizedFileURL == URL(fileURLWithPath: front).standardizedFileURL
    }
}
