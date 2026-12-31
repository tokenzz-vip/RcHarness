import XCTest
@testable import RcHarness

@MainActor
final class ForegroundInputRouterTests: XCTestCase {
    @MainActor
    private final class Fixture {
        let clock = TestClock()
        let gestures: RemoteGestureController
        var app: HarnessRunningApplication? = Fixture.app(1)
        var output = [String]()
        var actions = [RemoteAction]()
        var mapping = RemoteMapping(buttons: [:])
        lazy var router = ForegroundInputRouter(gestures: gestures, schedule: clock.schedule) { [weak self] in
            self?.app
        } onChange: { _ in }

        static func app(_ process: Int32) -> HarnessRunningApplication {
            HarnessRunningApplication(processID: process, bundleIdentifier: "test.app", applicationPath: "/Tests/A.app")
        }

        init() {
            gestures = RemoteGestureController(schedule: clock.schedule)
            gestures.onOutput = { [weak self] mapping, pressed, _ in
                self?.output.append(mapping.action.rawValue + (pressed ? "+" : "-"))
            }
            router.refresh()
        }

        func edge(_ pressed: Bool, input: ControllerInput = .buttonA, global: Bool = false) {
            router.refresh()
            gestures.handle(input, pressed: pressed, mapping: mapping, isGlobal: global)
        }

        func play(_ first: ButtonMapping, delay: TimeInterval = 0.2, global: Bool = false) throws {
            let macro = SavedMacro(name: "Example", steps: [
                MacroStep(mapping: first, delay: delay),
                MacroStep(mapping: ButtonMapping(action: .paste), delay: 0.1),
                MacroStep(mapping: ButtonMapping(action: .enter))
            ])
            router.play(try MacroExecutionPlan(macro, macros: []), isGlobal: global) { [weak self] in
                self?.actions.append($0.mapping.action)
            }
            clock.advance(0)
            XCTAssertEqual(actions, [first.action])
        }
    }

    func testDelayedGesturesRecheckForegroundEvenWithoutNotification() {
        for trigger in [ButtonTrigger.double, .long] {
            let f = Fixture()
            f.mapping[.buttonA] = ButtonMapping(action: .paste)
            f.mapping[.buttonA, trigger] = ButtonMapping(action: .copy)
            f.edge(true)
            if trigger == .double { f.edge(false) }
            f.app = Fixture.app(2)
            f.clock.advance(1)
            if trigger == .long { f.edge(false) }
            XCTAssertEqual(f.output, [])
            f.edge(true)
            f.edge(false)
            f.clock.advance(1)
            XCTAssertEqual(f.output, ["paste+", "paste-"])
        }
    }

    func testSecondTapAndReleaseCannotFinishAnOldGestureInANewApp() {
        let f = Fixture()
        f.mapping[.buttonA] = ButtonMapping(action: .copy)
        f.mapping[.buttonA, .double] = ButtonMapping(action: .paste)
        f.edge(true)
        f.edge(false)
        f.clock.advance(0.1)
        f.app = Fixture.app(2)
        f.mapping[.buttonA] = ButtonMapping(action: .enter)
        f.edge(true)
        f.edge(false)
        f.clock.advance(1)
        XCTAssertEqual(f.output, ["enter+", "enter-"])

        f.mapping[.buttonA, .double] = ButtonMapping(action: .disabled)
        f.mapping[.buttonA, .long] = ButtonMapping(action: .paste)
        f.edge(true)
        f.app = nil
        f.edge(false)
        XCTAssertEqual(f.output, ["enter+", "enter-"])
    }

    func testRapidDeleteStopsBeforeFirstOrSubsequentRepeat() {
        for delay in [0.02, 0.4] {
            let f = Fixture()
            f.mapping[.buttonA] = ButtonMapping(action: .rapidDelete)
            f.edge(true)
            f.clock.advance(delay)
            let beforeSwitch = f.output
            XCTAssertEqual(beforeSwitch.count, delay < 0.35 ? 2 : 4)
            f.app = Fixture.app(2)
            f.clock.advance(1)
            f.edge(true) // Repeated down while still held
            f.edge(false)
            XCTAssertEqual(f.output, beforeSwitch)
        }
    }

    func testOrdinaryReleaseOnceAndGlobalGestureSurvivesSwitch() {
        let f = Fixture()
        f.mapping[.buttonA] = ButtonMapping(action: .leftCommand)
        f.mapping[.power] = ButtonMapping(action: .enter)
        f.mapping[.power, .double] = ButtonMapping(action: .copy)
        f.edge(true)
        f.edge(true, input: .power, global: true)
        f.edge(false, input: .power, global: true)
        f.app = nil
        f.router.refresh()
        XCTAssertEqual(f.output, ["leftCommand+", "leftCommand-"])
        f.app = Fixture.app(2)
        f.edge(true)
        f.edge(false)
        f.clock.advance(0.4)
        XCTAssertEqual(f.output, ["leftCommand+", "leftCommand-", "enter+", "enter-"])
    }

    func testUnexpectedSwitchCancelsRestOfOrdinaryMacro() throws {
        let f = Fixture()
        try f.play(ButtonMapping(action: .copy))
        f.app = Fixture.app(2)
        f.clock.advance(1)
        XCTAssertEqual(f.actions, [.copy])
    }

    func testExplicitLaunchWaitsForActualTargetAndRespectsLaterSwitches() throws {
        let f = Fixture()
        try f.play(ButtonMapping(action: .openApplication, applicationPath: "/Tests/B.app"), delay: 0)
        f.clock.advance(0.2)
        XCTAssertEqual(f.actions, [.openApplication])
        f.app = HarnessRunningApplication(processID: 2, applicationPath: "/Tests/B.app")
        f.clock.advance(0.06)
        XCTAssertEqual(f.actions, [.openApplication, .paste])
        f.app = Fixture.app(3)
        f.router.refresh()
        f.clock.advance(1)
        XCTAssertEqual(f.actions, [.openApplication, .paste])
    }

    func testRequestedFocusUsesBundleIDAndAbortsOnFailureOrUnrelatedFocus() throws {
        for outcome in ["success", "other", "timeout"] {
            let f = Fixture()
            try f.play(ButtonMapping(action: .focusCursor))
            if outcome == "other" {
                f.app = Fixture.app(3)
                f.router.refresh()
            }
            f.clock.advance(outcome == "timeout" ? 2.1 : 0.1)
            f.app = HarnessRunningApplication(processID: 2,
                bundleIdentifier: HarnessConfiguration.defaults.first { $0.id == "cursor" }?.bundleIdentifier)
            f.clock.advance(2)
            XCTAssertEqual(f.actions, outcome == "success" ? [.focusCursor, .paste, .enter] : [.focusCursor], outcome)
        }
    }
}
