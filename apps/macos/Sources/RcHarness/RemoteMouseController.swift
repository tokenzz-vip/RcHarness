import CoreGraphics
import Foundation

@MainActor
final class RemoteMouseController {
    private struct Tap {
        let start: SiriTouchContact
        let region: SiriTapRegion
        let action: RemoteAction
    }

    private let sender: SystemEventSender
    private let speed: () -> Int
    private let nativeDragButton: () -> CGMouseButton?
    private let tapAction: (SiriTapRegion) -> RemoteAction?
    private let schedule: RemoteVoiceSessionController.Scheduler
    private var directions: Set<ControllerInput> = []
    private var clicks: [ControllerInput: RemoteAction] = [:]
    private var movement: DispatchWorkItem?
    private var touchAnchor: CGPoint?
    private var lastContact: SiriTouchContact?
    private var tap: Tap?
    private var pendingTap: DispatchWorkItem?

    init(sender: SystemEventSender, speed: @escaping () -> Int,
         nativeDragButton: @escaping () -> CGMouseButton? = { nil },
         tapAction: @escaping (SiriTapRegion) -> RemoteAction? = { _ in nil },
         schedule: @escaping RemoteVoiceSessionController.Scheduler = RemoteVoiceSessionController.mainQueue) {
        self.sender = sender
        self.speed = speed
        self.nativeDragButton = nativeDragButton
        self.tapAction = tapAction
        self.schedule = schedule
    }

    /// A release belongs to the action captured on press, even if the binding has since changed.
    func release(_ input: ControllerInput) -> Bool {
        if let click = clicks.removeValue(forKey: input) {
            sender.send(ButtonMapping(action: click), pressed: false)
            return true
        }
        guard directions.remove(input) != nil else { return false }
        if directions.isEmpty {
            movement?.cancel()
            movement = nil
        }
        return true
    }

    func press(_ input: ControllerInput, settings: RemoteMouseSettings, mapping: RemoteMapping) -> Bool {
        guard let action = settings.pointerAction(for: input, mapping: mapping) else { return false }
        if RemoteMouseSettings.directions[input] != nil {
            touchAnchor = nil
            if directions.insert(input).inserted, movement == nil { move() }
            return true
        }
        if clicks[input] == nil {
            clicks[input] = action
            sender.send(ButtonMapping(action: action), pressed: true)
        }
        return true
    }

    private func action(for region: SiriTapRegion) -> RemoteAction? {
        guard directions.isEmpty, clicks.isEmpty else { return nil }
        return tapAction(region)
    }

    // Lock the region at first contact so slight drift across an edge cannot switch buttons.
    private func beginTap(_ contact: SiriTouchContact) -> Tap? {
        guard contact.began else { return nil }
        let region = SiriTapRegion.at(contact.position)
        guard let action = action(for: region) else { return nil }
        return Tap(start: contact, region: region, action: action)
    }

    /// Keep slight finger movement stationary until the stroke becomes a swipe.
    /// Once a swipe starts, moving back to the origin cannot turn it into a tap.
    private func withinTap(_ tap: Tap, position: CGPoint?, time: TimeInterval) -> Bool {
        let start = tap.start
        guard action(for: tap.region) == tap.action, (0...0.25).contains(time - start.time) else { return false }
        guard let position else { return true }
        return hypot(position.x - start.position.x, position.y - start.position.y) <= 0.025
    }

    func handleTouch(_ frame: SiriTouchFrame) {
        switch frame {
        case .contact(let contact):
            defer { lastContact = contact }
            if contact.continues(lastContact) {
                if let tap, withinTap(tap, position: contact.position, time: contact.time) { return }
                tap = nil
            } else {
                touchAnchor = nil
                tap = beginTap(contact)
            }
            touch(contact.position)
        case let .lifted(time, path, position):
            guard let lastContact else { return }
            if let tap, path == nil || path == lastContact.path, time >= lastContact.time,
               withinTap(tap, position: position, time: time) {
                scheduleTap(tap)
            }
            self.lastContact = nil
            tap = nil
            touchAnchor = nil
        case .cancelled:
            cancelTap()
            lastContact = nil
            touchAnchor = nil
        }
    }

    // The button interface may report a physical click just after lift.
    private func scheduleTap(_ tap: Tap) {
        pendingTap?.cancel()
        pendingTap = schedule(0.04) { [weak self] in
            guard let self else { return }
            self.pendingTap = nil
            guard self.action(for: tap.region) == tap.action else { return }
            let click = ButtonMapping(action: tap.action)
            self.sender.send(click, pressed: true)
            self.sender.send(click, pressed: false)
        }
    }

    func cancelTap() {
        tap = nil
        pendingTap?.cancel()
        pendingTap = nil
    }

    /// The clickpad reports normalized positions with the origin at bottom left.
    func touch(_ position: CGPoint?) {
        guard directions.isEmpty, let position, (0...1).contains(position.x), (0...1).contains(position.y) else {
            touchAnchor = nil
            return
        }
        guard let anchor = touchAnchor else {
            touchAnchor = position
            return
        }
        let dx = position.x - anchor.x
        let dy = anchor.y - position.y
        // Keep the anchor through small fluctuations so slow swipes still accumulate.
        guard hypot(dx, dy) >= 0.005 else { return }
        // A new swipe during the button-report delay must not click at the new location.
        cancelTap()
        touchAnchor = position
        let pointsPerSwipe = 30 * CGFloat(speed())
        sender.moveCursor(dx: dx * pointsPerSwipe, dy: dy * pointsPerSwipe)
    }

    func reset() {
        movement?.cancel()
        movement = nil
        handleTouch(.cancelled)
        directions.removeAll()
        let heldClicks = Array(clicks.values)
        clicks.removeAll()
        for click in heldClicks { sender.send(ButtonMapping(action: click), pressed: false) }
    }

    private func move() {
        guard !directions.isEmpty else { return }
        let vector = directions.compactMap { RemoteMouseSettings.directions[$0] }.reduce((x: 0, y: 0)) {
            (x: $0.x + $1.x, y: $0.y + $1.y)
        }
        let length = hypot(CGFloat(vector.x), CGFloat(vector.y))
        if length > 0 {
            let step = CGFloat(speed()) / (2 * length)
            sender.moveCursor(dx: CGFloat(vector.x) * step, dy: CGFloat(vector.y) * step,
                              nativeDragButton: nativeDragButton())
        }
        movement = schedule(0.02) { [weak self] in self?.move() }
    }
}
