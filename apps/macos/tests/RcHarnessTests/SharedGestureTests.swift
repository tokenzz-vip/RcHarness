import Foundation
import XCTest
@testable import RcHarness

@MainActor
final class SharedGestureTests: XCTestCase {
    private struct Fixture: Decodable {
        let version: Int
        let cases: [Scenario]
    }

    private struct Scenario: Decodable {
        struct Mapping: Decodable {
            let single, double, long: RemoteAction
        }

        struct Event: Decodable {
            let atMs: Int
            let key: ControllerInput
            let pressed: Bool? // null cancels the gesture.
        }

        let name: String
        let mapping: Mapping
        let events: [Event]
        let expected: [Output]
    }

    private struct Output: Decodable, Equatable {
        enum Phase: String, Decodable { case pressed, released }
        let atMs: Int
        let action: RemoteAction
        let phase: Phase
    }

    func testSharedGestures() throws {
        let url = TestPaths.repository.appendingPathComponent("shared/fixtures/gestures.json")
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let fixture = try decoder.decode(Fixture.self, from: Data(contentsOf: url))
        XCTAssertEqual(fixture.version, 1)
        XCTAssertFalse(fixture.cases.isEmpty)
        XCTAssertEqual(Set(fixture.cases.map(\.name)).count, fixture.cases.count)
        for scenario in fixture.cases {
            try replay(scenario)
        }
    }

    private func replay(_ scenario: Scenario) throws {
        let key = try XCTUnwrap(scenario.events.first?.key, scenario.name)
        var mapping = RemoteMapping(buttons: [:])
        mapping[key, .single] = ButtonMapping(action: scenario.mapping.single)
        mapping[key, .double] = ButtonMapping(action: scenario.mapping.double)
        mapping[key, .long] = ButtonMapping(action: scenario.mapping.long)

        let clock = TestClock()
        let gestures = RemoteGestureController(schedule: clock.schedule)
        var actual: [Output] = []
        gestures.onOutput = { value, pressed, input in
            XCTAssertEqual(input, key, scenario.name)
            actual.append(Output(atMs: Int((clock.time * 1000).rounded()), action: value.action,
                                 phase: pressed ? .pressed : .released))
        }
        var previousMs = 0
        for event in scenario.events {
            XCTAssertEqual(event.key, key, scenario.name)
            XCTAssertGreaterThanOrEqual(event.atMs, previousMs, scenario.name)
            clock.advance(TimeInterval(event.atMs - previousMs) / 1000)
            previousMs = event.atMs
            if let pressed = event.pressed {
                gestures.handle(event.key, pressed: pressed, mapping: mapping)
            } else {
                gestures.cancel(event.key)
            }
        }
        // Drain pending single and long timers to catch any extra actions.
        clock.advance(1)
        XCTAssertEqual(actual, scenario.expected, scenario.name)
    }
}
