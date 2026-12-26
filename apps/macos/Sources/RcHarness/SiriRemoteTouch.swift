import Darwin
import Foundation
import IOKit.hid

extension SiriTapRegion {
    /// Coordinates start at the bottom left. Match the 60-point center and
    /// 216-point clickpad diameter in the Siri Remote artwork.
    static func at(_ position: CGPoint) -> Self {
        let dx = position.x - 0.5
        let dy = position.y - 0.5
        if hypot(dx, dy) <= 60.0 / 216.0 { return .center }
        if abs(dx) >= abs(dy) { return dx < 0 ? .left : .right }
        return dy < 0 ? .down : .up
    }
}

/// Copy the first contact while the framework still owns the frame buffer.
/// Never traverse a private, potentially version-dependent array stride.
struct SiriTouchContact {
    let path: Int32
    let began: Bool
    let position: CGPoint
    let time: TimeInterval

    func continues(_ previous: SiriTouchContact?) -> Bool {
        guard let previous, !began, previous.path == path else { return false }
        return (0...0.25).contains(time - previous.time)
    }
}

/// Discarded frames and interrupted contacts must never count as a lift.
enum SiriTouchFrame {
    case contact(SiriTouchContact)
    case lifted(time: TimeInterval, path: Int32?, position: CGPoint?)
    case cancelled

    init(_ data: UnsafeRawPointer?, count: Int32, time: TimeInterval) {
        guard time.isFinite else { self = .cancelled; return }
        if count == 0 {
            self = .lifted(time: time, path: nil, position: nil)
            return
        }
        guard count == 1, let data else { self = .cancelled; return }
        // MTContact starts with frame, padded timestamp, path, state, finger,
        // hand, and then the normalized (x, y) vector.
        let path = data.loadUnaligned(fromByteOffset: 16, as: Int32.self)
        let state = data.loadUnaligned(fromByteOffset: 20, as: Int32.self)
        let position = CGPoint(x: CGFloat(data.loadUnaligned(fromByteOffset: 32, as: Float.self)),
                               y: CGFloat(data.loadUnaligned(fromByteOffset: 36, as: Float.self)))
        guard (0...1).contains(position.x), (0...1).contains(position.y) else { self = .cancelled; return }
        switch state {
        case 3, 4: self = .contact(.init(path: path, began: state == 3, position: position, time: time))
        case 5: self = .lifted(time: time, path: path, position: position)
        default: self = .cancelled
        }
    }
}

@MainActor
final class SiriRemoteTouch {
    struct Connection {
        var isRunning: () -> Bool = { true }
        let close: () -> Void
    }

    typealias Receive = (SiriTouchFrame) -> Void
    typealias Open = @MainActor (RemoteProfile, SiriRemoteSource, @escaping Receive) -> Connection?

    private let schedule: RemoteVoiceSessionController.Scheduler
    private let open: Open
    private var retry: DispatchWorkItem?
    private var connection: Connection?
    private var hasContact = false

    // A clickpad can wake after the initial retries. Check on button activity
    // instead of polling while the user is idle.
    var needsReconnect: Bool {
        retry == nil && connection?.isRunning() != true
    }

    init(schedule: @escaping RemoteVoiceSessionController.Scheduler = RemoteVoiceSessionController.mainQueue,
         open: @escaping Open = { SiriTouchSurface.open($0, source: $1, receive: $2) }) {
        self.schedule = schedule
        self.open = open
    }

    func start(profile: RemoteProfile, source: SiriRemoteSource, receive: @escaping Receive) {
        stop()
        guard profile.siriTouchMatching != nil, source.productID == profile.productID else { return }
        connect(profile, source, receive, attempt: 0)
    }

    private func connect(_ profile: RemoteProfile, _ source: SiriRemoteSource,
                         _ receive: @escaping Receive, attempt: Int) {
        retry = nil
        connection = open(profile, source) { [weak self] frame in
            guard let self, self.connection != nil else { return }
            // A lift can be followed by proximity and zero-contact reports.
            // End the stroke once and ignore trailing frames from that lift.
            switch frame {
            case .contact: self.hasContact = true
            case .lifted, .cancelled:
                guard self.hasContact else { return }
                self.hasContact = false
            }
            receive(frame)
        }
        guard connection == nil else { return }
        // The touch service can appear later than the buttons on wake or reconnect.
        guard attempt < 4 else {
            Log.hid.info("Siri Remote touch unavailable, keeping directional controls")
            return
        }
        retry = schedule(0.25 * Double(1 << attempt)) { [weak self] in
            self?.connect(profile, source, receive, attempt: attempt + 1)
        }
    }

    func stop() {
        retry?.cancel()
        retry = nil
        connection?.close()
        connection = nil
        hasContact = false
    }
}

/// AppleEmbeddedBluetoothTouch consumes the raw HID report. Its child
/// AppleMultitouchDevice delivers normalized contacts through MultitouchSupport.
/// Resolve the private entry points only when a Siri Remote enters mouse mode.
@MainActor
private enum SiriTouchSurface {
    typealias Device = UnsafeRawPointer
    typealias Callback = @convention(c) (Device?, UnsafeRawPointer?, Int32, Double, Int32, UnsafeRawPointer?) -> Int32

    private struct API {
        let list: @convention(c) () -> Unmanaged<CFArray>?
        let service: @convention(c) (Device) -> io_service_t
        let register: @convention(c) (Device, Callback, UnsafeRawPointer?) -> Int32
        let unregister: @convention(c) (Device, Callback) -> Int32
        let start: @convention(c) (Device, Int32) -> IOReturn
        let stop: @convention(c) (Device) -> IOReturn
        let isRunning: @convention(c) (Device) -> Bool

        init?() {
            let path = "/System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport"
            guard let handle = dlopen(path, RTLD_LAZY | RTLD_LOCAL) else { return nil }
            enum LoadError: Error { case missingSymbol }
            func symbol<T>(_ name: String) throws -> T {
                guard let address = dlsym(handle, name) else { throw LoadError.missingSymbol }
                return unsafeBitCast(address, to: T.self)
            }
            do {
                list = try symbol("MTDeviceCreateList")
                service = try symbol("MTDeviceGetService")
                register = try symbol("MTRegisterContactFrameCallbackWithRefcon")
                unregister = try symbol("MTUnregisterContactFrameCallback")
                start = try symbol("MTDeviceStart")
                stop = try symbol("MTDeviceStop")
                isRunning = try symbol("MTDeviceIsRunning")
            } catch {
                dlclose(handle)
                return nil
            }
        }
    }

    private static let api = API()
    // An opaque number, never a pointer to an object that could already be gone.
    private static var nextToken: UInt = 0
    private static var receivers: [UInt: SiriRemoteTouch.Receive] = [:]
    nonisolated private static let callback: Callback = { _, data, count, time, _, context in
        let token = UInt(bitPattern: context)
        let frame = SiriTouchFrame(data, count: count, time: time)
        DispatchQueue.main.async { receivers[token]?(frame) }
        return 0
    }

    static func open(_ profile: RemoteProfile, source: SiriRemoteSource,
                     receive: @escaping SiriRemoteTouch.Receive) -> SiriRemoteTouch.Connection? {
        guard let matching = profile.siriTouchMatching, let api,
              let list = api.list()?.takeRetainedValue() else { return nil }
        for index in 0..<CFArrayGetCount(list) {
            guard let device = CFArrayGetValueAtIndex(list, index),
                  matches(api.service(device), matching, source) else { continue }
            nextToken += 1
            let token = nextToken
            guard api.register(device, callback, UnsafeRawPointer(bitPattern: token)) != 0 else { return nil }
            guard api.start(device, 0) == kIOReturnSuccess else {
                _ = api.unregister(device, callback)
                return nil
            }
            receivers[token] = receive
            return SiriRemoteTouch.Connection(isRunning: { api.isRunning(device) }, close: { [list] in
                receivers[token] = nil
                withExtendedLifetime(list) {
                    _ = api.stop(device)
                    _ = api.unregister(device, callback)
                }
            })
        }
        return nil
    }

    private static func matches(_ service: io_service_t, _ matching: [String: Int], _ source: SiriRemoteSource) -> Bool {
        var parent: io_registry_entry_t = 0
        guard IORegistryEntryGetParentEntry(service, kIOServicePlane, &parent) == KERN_SUCCESS else { return false }
        defer { IOObjectRelease(parent) }
        guard IOObjectConformsTo(parent, "AppleEmbeddedBluetoothTouch") != 0 else { return false }
        func property(_ key: String) -> Any? {
            IORegistryEntrySearchCFProperty(parent, kIOServicePlane, key as CFString, kCFAllocatorDefault,
                IOOptionBits(kIORegistryIterateRecursively | kIORegistryIterateParents))
        }
        guard matching.allSatisfy({ (property($0.key) as? NSNumber)?.intValue == $0.value }),
              let product = matching[kIOHIDProductIDKey] else { return false }
        return source.matches(SiriRemoteSource(productID: product,
            physicalID: property(kIOHIDPhysicalDeviceUniqueIDKey) as? String,
            address: property("DeviceAddress") as? String))
    }
}
