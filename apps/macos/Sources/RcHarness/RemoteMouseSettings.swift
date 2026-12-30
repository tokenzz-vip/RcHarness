import Foundation

enum SiriTapRegion: String, Codable, CaseIterable {
    case left, right, up, down, center, global = "tap"

    var label: String {
        switch self {
        case .left: tr("左键轻触", "Tap left")
        case .right: tr("右键轻触", "Tap right")
        case .up: tr("上键轻触", "Tap up")
        case .down: tr("下键轻触", "Tap down")
        case .center: tr("OK键轻触", "Tap OK")
        case .global: tr("全局轻触", "Tap anywhere")
        }
    }
}

struct RemoteMouseSettings: Codable, Equatable {
    enum Side { case left, right }

    static let speedRange = 1...40
    static let directions: [ControllerInput: (x: Int, y: Int)] = [
        .dpadUp: (0, -1), .dpadDown: (0, 1), .dpadLeft: (-1, 0), .dpadRight: (1, 0)
    ]

    // Selecting a physical key or “未设置” replaces the tap on the same side.
    var leftClick: ControllerInput? { didSet { touchGesture = nil } }
    var rightClick: ControllerInput? { didSet { rightTouchGesture = nil } }
    var speed: Int

    // Existing backups use touchGesture = "tap" for a full-surface left click.
    private var touchGesture: SiriTapRegion?
    private var rightTouchGesture: SiriTapRegion?
    var leftTap: SiriTapRegion? {
        get { leftClick == nil ? touchGesture : nil }
        set {
            if newValue != nil { leftClick = nil }
            touchGesture = newValue
        }
    }
    var rightTap: SiriTapRegion? {
        get { rightClick == nil ? rightTouchGesture : nil }
        set {
            if newValue != nil { rightClick = nil }
            rightTouchGesture = newValue
        }
    }

    init(leftClick: ControllerInput? = .buttonA, rightClick: ControllerInput? = .buttonB,
         speed: Int = 21, leftTap: SiriTapRegion? = nil, rightTap: SiriTapRegion? = nil) {
        self.leftClick = leftClick
        self.rightClick = rightClick
        self.speed = speed
        self.leftTap = leftTap
        self.rightTap = rightTap
    }

    func tapAction(for region: SiriTapRegion) -> RemoteAction? {
        if leftTap == region { return .mouseLeft }
        if rightTap == region { return .mouseRight }
        if leftTap == .global { return .mouseLeft }
        if rightTap == .global { return .mouseRight }
        return nil
    }

    func pointerAction(for input: ControllerInput, mapping: RemoteMapping) -> RemoteAction? {
        // A key that controls mouse mode keeps all of its mapped gestures.
        guard !ButtonTrigger.allCases.contains(where: { mapping[input, $0].action == .toggleMouseMode }) else { return nil }
        switch input {
        case .dpadUp: return .pointerUp
        case .dpadDown: return .pointerDown
        case .dpadLeft: return .pointerLeft
        case .dpadRight: return .pointerRight
        default:
            if input == leftClick { return .mouseLeft }
            if input == rightClick { return .mouseRight }
            return nil
        }
    }

    static func buttonChoices(for profile: RemoteProfile, globals: GlobalButtonSettings) -> [ControllerInput] {
        let globalInputs = Set(globals.buttons.compactMap(\.input))
        return profile.inputs.filter {
            $0 != .options && directions[$0] == nil && !globalInputs.contains(profile.physicalInput(for: $0))
        }
    }

    func clickChoices(for side: Side, profile: RemoteProfile, globals: GlobalButtonSettings)
        -> (taps: [SiriTapRegion], buttons: [ControllerInput]) {
        let otherTap = side == .left ? rightTap : leftTap
        let otherButton = side == .left ? rightClick : leftClick
        let taps = profile.adapter == .siriRemote ? SiriTapRegion.allCases.filter { $0 != otherTap } : []
        let buttons = Self.buttonChoices(for: profile, globals: globals).filter { $0 != otherButton }
        return (taps, buttons)
    }

    func normalized(for profile: RemoteProfile, globals: GlobalButtonSettings) -> Self {
        let choices = Self.buttonChoices(for: profile, globals: globals)
        var result = self
        if profile.adapter != .siriRemote || leftClick != nil { result.leftTap = nil }
        if profile.adapter != .siriRemote || rightClick != nil || rightTap == result.leftTap { result.rightTap = nil }
        if let leftClick, !choices.contains(leftClick) { result.leftClick = nil }
        if let rightClick, !choices.contains(rightClick) || rightClick == result.leftClick { result.rightClick = nil }
        result.speed = min(max(speed, Self.speedRange.lowerBound), Self.speedRange.upperBound)
        return result
    }
}
