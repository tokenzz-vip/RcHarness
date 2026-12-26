import CoreGraphics
import XCTest
@testable import RcHarness

@MainActor
final class SiriRemoteTouchTests: XCTestCase {
    private let remote = RemoteProfiles.siriRemote3
    private var source: SiriRemoteSource {
        SiriRemoteSource(productID: remote.productID!, physicalID: "remote", address: nil)
    }

    private func contact(x: Float, y: Float = 0.5, time: Double, path: Int32 = 1,
                         state: Int32 = 4, count: Int32 = 1) -> SiriTouchFrame {
        var data = [UInt8](repeating: 0, count: 40)
        return data.withUnsafeMutableBytes { bytes in
            bytes.storeBytes(of: path, toByteOffset: 16, as: Int32.self)
            bytes.storeBytes(of: state, toByteOffset: 20, as: Int32.self)
            bytes.storeBytes(of: x, toByteOffset: 32, as: Float.self)
            bytes.storeBytes(of: y, toByteOffset: 36, as: Float.self)
            return SiriTouchFrame(bytes.baseAddress, count: count, time: time)
        }
    }

    func testOnlySiriRemotesMatchTheirOwnDigitizerSeparatelyFromButtonsAndAudio() {
        for profile in RemoteProfiles.all {
            guard profile.adapter == .siriRemote else {
                XCTAssertNil(profile.siriTouchMatching)
                continue
            }
            XCTAssertEqual(profile.siriTouchMatching, [
                "VendorID": profile.vendorID!, "ProductID": profile.productID!,
                "PrimaryUsagePage": 13, "PrimaryUsage": 1
            ])
            XCTAssertNotEqual(profile.siriTouchMatching, profile.siriAudioMatching)
            XCTAssertNotEqual(profile.siriTouchMatching, profile.hidMatching.first as? [String: Int])
        }
        let touch = SiriRemoteTouch(open: { _, _, _ in XCTFail("Wrong device"); return nil })
        for profile in [RemoteProfiles.siriRemote2, RemoteProfiles.googleG9N9N] {
            touch.start(profile: profile, source: source) { _ in XCTFail("Unexpected contact") }
        }
    }

    func testOnlyContinuousSingleFingerMotionCanMoveTheCursor() throws {
        var events: [CGEvent] = []
        let sender = SystemEventSender(cursorLocation: { .zero }, postEvent: { events.append($0) })
        let mouse = RemoteMouseController(sender: sender, speed: { 20 })
        var callback: SiriRemoteTouch.Receive?
        let touch = SiriRemoteTouch(open: { _, _, receive in
            callback = receive
            return .init(close: {})
        })
        touch.start(profile: remote, source: source, receive: mouse.handleTouch)
        let send = try XCTUnwrap(callback)
        send(contact(x: 0.25, time: 0, state: 3))
        send(contact(x: 0.5, time: 0.01))
        send(contact(x: 0.8, time: 0.02, state: 5))
        send(contact(x: 0.9, time: 0.03))
        send(contact(x: 0.3, time: 0.04, state: 3))
        send(contact(x: 0.2, time: 0.05, path: 2))
        send(contact(x: 0.8, time: 1, path: 2))
        send(contact(x: 0.5, time: 1.01, path: 2, count: 2))
        send(contact(x: 0.25, time: 1.02, path: 2))
        send(SiriTouchFrame(nil, count: 0, time: 1.03))
        send(contact(x: 1, time: 1.04, path: 2))
        touch.stop()
        send(contact(x: 0.5, time: 1.05, path: 2))
        XCTAssertEqual(events.map(\.type), [.mouseMoved])
        XCTAssertEqual(events.first?.location, CGPoint(x: 150, y: 0))
    }

    func testLightTapPostsOneClickOnLiftWithOrWithoutAnExplicitBreakFrame() throws {
        let clock = TestClock()
        var events: [CGEventType] = []
        let sender = SystemEventSender(cursorLocation: { .zero }, postEvent: { events.append($0.type) })
        var enabled = false
        let mouse = RemoteMouseController(sender: sender, speed: { 20 },
                                          tapAction: { _ in enabled ? .mouseLeft : nil }, schedule: clock.schedule)
        var callback: SiriRemoteTouch.Receive?
        let touch = SiriRemoteTouch(open: { _, _, receive in
            callback = receive
            return .init(close: {})
        })
        touch.start(profile: remote, source: source, receive: mouse.handleTouch)
        defer { touch.stop() }
        let send = try XCTUnwrap(callback)
        func tap(_ time: Double, explicitBreak: Bool) {
            send(contact(x: 0.5, time: time, state: 3))
            send(contact(x: 0.51, time: time + 0.04))
            if explicitBreak {
                send(contact(x: 0.51, time: time + 0.1, state: 5))
                send(contact(x: 0.51, time: time + 0.105, state: 6))
            }
            send(SiriTouchFrame(nil, count: 0, time: time + 0.11))
            clock.advance(0.1)
        }
        tap(0, explicitBreak: true)
        XCTAssertEqual(events, [.mouseMoved])
        events.removeAll()
        enabled = true
        tap(1, explicitBreak: true)
        tap(2, explicitBreak: false)
        XCTAssertEqual(events, [.leftMouseDown, .leftMouseUp, .leftMouseDown, .leftMouseUp])
    }

    func testTapUsesTheCenterDiscAndFourOuterSectorsWithGlobalFallback() {
        let clock = TestClock()
        var events: [CGEventType] = []
        let sender = SystemEventSender(cursorLocation: { .zero }, postEvent: { events.append($0.type) })
        var settings = RemoteMouseSettings(leftTap: .global, rightTap: .right)
        let mouse = RemoteMouseController(sender: sender, speed: { 20 },
                                          tapAction: { settings.tapAction(for: $0) }, schedule: clock.schedule)
        func tap(_ x: Float, _ y: Float) {
            mouse.handleTouch(contact(x: x, y: y, time: 0, state: 3))
            mouse.handleTouch(contact(x: x, y: y, time: 0.1, state: 5))
            clock.advance(0.1)
        }
        let spots: [(Float, Float, SiriTapRegion)] = [
            (0.5, 0.5, .center), (0.68, 0.68, .center),
            (0.1, 0.4, .left), (0.9, 0.6, .right), (0.6, 0.9, .up), (0.4, 0.1, .down),
            (0.74, 0.72, .right), (0.72, 0.74, .up)
        ]
        for (x, y, region) in spots {
            settings.rightTap = region
            tap(x, y)
            XCTAssertEqual(events, [.rightMouseDown, .rightMouseUp], "\(x), \(y)")
            events.removeAll()
        }
        settings.rightTap = .right
        tap(0.9, 0.5)
        tap(0.1, 0.5)
        XCTAssertEqual(events, [.rightMouseDown, .rightMouseUp, .leftMouseDown, .leftMouseUp])
        events.removeAll()
        settings = RemoteMouseSettings(leftTap: .up, rightTap: .down)
        tap(0.5, 0.1)
        tap(0.5, 0.5)
        tap(0.5, 0.9)
        XCTAssertEqual(events, [.rightMouseDown, .rightMouseUp, .leftMouseDown, .leftMouseUp])
    }

    func testTapKeepsItsInitialRegionAndCancelsIfReboundBeforeDispatch() {
        let clock = TestClock()
        var events: [CGEventType] = []
        let sender = SystemEventSender(cursorLocation: { .zero }, postEvent: { events.append($0.type) })
        var settings = RemoteMouseSettings(leftTap: .center, rightTap: .global)
        let mouse = RemoteMouseController(sender: sender, speed: { 20 },
                                          tapAction: { settings.tapAction(for: $0) }, schedule: clock.schedule)
        func crossBoundary() {
            mouse.handleTouch(contact(x: 0.77, time: 0, state: 3))
            mouse.handleTouch(contact(x: 0.79, time: 0.05))
            mouse.handleTouch(SiriTouchFrame(nil, count: 0, time: 0.1))
        }
        crossBoundary()
        clock.advance(0.1)
        XCTAssertEqual(events, [.leftMouseDown, .leftMouseUp])
        events.removeAll()
        crossBoundary()
        settings.leftTap = .up
        clock.advance(0.1)
        XCTAssertTrue(events.isEmpty)
        crossBoundary()
        clock.advance(0.1)
        XCTAssertEqual(events, [.rightMouseDown, .rightMouseUp])
    }

    func testImmediateSwipeCannotSendPendingClickAtNewCursorPosition() {
        let clock = TestClock()
        var events: [CGEventType] = []
        let sender = SystemEventSender(cursorLocation: { .zero }, postEvent: { events.append($0.type) })
        let settings = RemoteMouseSettings(leftTap: .global, rightTap: .right)
        let mouse = RemoteMouseController(sender: sender, speed: { 20 },
                                          tapAction: settings.tapAction, schedule: clock.schedule)
        mouse.handleTouch(contact(x: 0.9, time: 0, state: 3))
        mouse.handleTouch(contact(x: 0.9, time: 0.1, state: 5))
        clock.advance(0.01)
        mouse.handleTouch(contact(x: 0.5, time: 0.11, path: 2, state: 3))
        mouse.handleTouch(contact(x: 0.8, time: 0.12, path: 2))
        mouse.handleTouch(contact(x: 0.8, time: 0.13, path: 2, state: 5))
        clock.advance(0.1)
        XCTAssertEqual(events, [.mouseMoved])
    }

    func testSwipeHoldMultiTouchAndInterruptedContactsNeverClick() {
        let clock = TestClock()
        var events: [CGEventType] = []
        let sender = SystemEventSender(cursorLocation: { .zero }, postEvent: { events.append($0.type) })
        let mouse = RemoteMouseController(sender: sender, speed: { 20 },
                                          tapAction: { _ in .mouseRight }, schedule: clock.schedule)
        func begin() { mouse.handleTouch(contact(x: 0.5, time: 0, state: 3)) }
        func lift(_ time: Double = 0.2) {
            mouse.handleTouch(SiriTouchFrame(nil, count: 0, time: time))
            clock.advance(0.1)
        }
        begin()
        mouse.handleTouch(contact(x: 0.8, time: 0.1))
        mouse.handleTouch(contact(x: 0.5, time: 0.15))
        lift()
        XCTAssertEqual(events, [.mouseMoved, .mouseMoved])
        events.removeAll()
        begin()
        lift(0.5)
        begin()
        mouse.handleTouch(contact(x: 0.5, time: 0.1, count: 2))
        mouse.handleTouch(contact(x: 0.5, time: 0.15))
        lift()
        begin()
        mouse.handleTouch(contact(x: 0.5, time: 0.1, path: 2))
        lift()
        begin()
        mouse.handleTouch(contact(x: 0.8, time: 0.15, state: 5))
        lift()
        begin()
        mouse.handleTouch(contact(x: .nan, time: 0.1))
        lift()
        begin()
        mouse.handleTouch(.cancelled)
        lift()
        XCTAssertTrue(events.isEmpty)
    }

    func testPhysicalPressAndLateButtonReportsCancelATapWithoutConsumingConfirm() {
        let clock = TestClock()
        var events: [CGEventType] = []
        let sender = SystemEventSender(cursorLocation: { .zero }, postEvent: { events.append($0.type) })
        var enabled = true
        let settings = RemoteMouseSettings(leftTap: .global)
        let mouse = RemoteMouseController(sender: sender, speed: { 20 },
                                          tapAction: { enabled ? settings.tapAction(for: $0) : nil }, schedule: clock.schedule)
        func start() { mouse.handleTouch(contact(x: 0.5, time: 0, state: 3)) }
        func end() { mouse.handleTouch(SiriTouchFrame(nil, count: 0, time: 0.1)) }
        start()
        mouse.cancelTap()
        XCTAssertFalse(mouse.press(.buttonA, settings: settings, mapping: .defaults))
        XCTAssertFalse(mouse.release(.buttonA))
        end()
        clock.advance(0.1)
        start()
        end()
        clock.advance(0.01)
        mouse.cancelTap()
        clock.advance(0.1)
        start()
        end()
        mouse.reset()
        clock.advance(0.1)
        start()
        end()
        mouse.handleTouch(.cancelled)
        clock.advance(0.1)
        start()
        end()
        enabled = false
        clock.advance(0.1)
        XCTAssertTrue(events.isEmpty)
    }

    func testTouchMayAppearAfterButtonsAndStopCancelsRetries() {
        let clock = TestClock()
        var attempts = 0
        var stops = 0
        let touch = SiriRemoteTouch(schedule: clock.schedule, open: { _, _, _ in
            attempts += 1
            guard attempts == 2 else { return nil }
            return .init(close: { stops += 1 })
        })
        touch.start(profile: remote, source: source) { _ in }
        XCTAssertEqual(attempts, 1)
        XCTAssertFalse(touch.needsReconnect)
        clock.advance(1)
        XCTAssertEqual(attempts, 2)
        XCTAssertFalse(touch.needsReconnect)
        touch.stop()
        touch.start(profile: remote, source: source) { _ in }
        touch.stop()
        clock.advance(10)
        XCTAssertEqual(attempts, 3)
        XCTAssertEqual(stops, 1)
    }

    func testNextButtonCanRecoverALateOrStoppedSurface() {
        let clock = TestClock()
        var ready = false
        let touch = SiriRemoteTouch(schedule: clock.schedule, open: { _, _, _ in
            guard ready else { return nil }
            return .init(isRunning: { ready }, close: {})
        })
        touch.start(profile: remote, source: source) { _ in }
        clock.advance(10)
        XCTAssertTrue(touch.needsReconnect)
        ready = true
        touch.start(profile: remote, source: source) { _ in }
        XCTAssertFalse(touch.needsReconnect)
        ready = false
        XCTAssertTrue(touch.needsReconnect)
        touch.stop()
    }
}
