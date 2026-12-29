import Foundation
import CoreGraphics
import XCTest
@testable import RcHarness

@MainActor
final class VoiceSessionTests: XCTestCase {
    private let fn = ButtonMapping(action: .fn)

    func testSiriRemoteOpensSiriOnceOrHoldsDictationShortcutThroughDrain() {
        let clock = TestClock()
        var apps: [URL] = []
        var keys: [CGEvent] = []
        let sender = SystemEventSender(postEvent: { keys.append($0) }, openApplication: { apps.append($0) })
        let output = VoiceOutput()
        let session = RemoteVoiceSessionController(output: output, schedule: clock.schedule, logger: { _ in },
                                                   sendKey: sender.sendVoiceTrigger)
        let profile = RemoteProfiles.siriRemote3
        var settings = GlobalButtonSettings.defaults(for: profile)
        settings.voiceMode = .tap
        for target in [VoiceKeyTarget.siri, .dictation] {
            settings.voiceTarget = target
            let mapping = settings.applying(to: .defaults, profile: profile)[.options]
            XCTAssertTrue(session.beginSiriStream(mapping: mapping))
            session.append([1, 2])
            clock.advance(0.15)
            session.release()
            session.handle(.ended)
            XCTAssertEqual(keys.count, target == .siri ? 0 : 1)
            XCTAssertFalse(session.finishToggle())
            output.completeDrain()
            clock.advance(0.15)
            XCTAssertEqual(keys.count, target == .siri ? 0 : 2)
            XCTAssertTrue(session.isIdle)
        }
        XCTAssertEqual(apps.map(\.path), ["/System/Applications/Siri.app"])
        XCTAssertEqual(output.packets, [[1, 2], [1, 2]])
    }

    func testSiriRemoteCapturesDuringDrainAndHoldsNextShortcutAfterOutput() {
        let h = VoiceHarness()
        XCTAssertTrue(h.controller.beginSiriStream(mapping: fn))
        h.controller.append([1])
        h.controller.release()
        h.controller.handle(.ended)
        let stale = h.output.releases.first
        let hold = ButtonMapping(action: .rightCommand)
        XCTAssertTrue(h.controller.beginSiriStream(mapping: hold))
        XCTAssertFalse(h.controller.beginSiriStream(mapping: hold))
        let speech = Array(repeating: Int16(2), count: PCMBacklog.voiceLimit)
        h.controller.append([9])
        h.controller.append(speech)
        XCTAssertEqual(h.output.packets, [[1]])
        XCTAssertEqual(h.output.begins, 1)
        h.output.completeDrain()
        XCTAssertEqual(h.edges, [true, false, true])
        XCTAssertEqual(h.output.begins, 2)
        XCTAssertEqual(h.output.packets, [[1], [9], speech])
        h.controller.append([3])
        h.controller.release()
        h.controller.handle(.ended)
        stale?()
        XCTAssertEqual(h.edges, [true, false, true])
        h.output.completeDrain()
        XCTAssertEqual(h.keys.map { $0.0 }, [.fn, .fn, .rightCommand, .rightCommand])
        XCTAssertEqual(h.edges.last, false)
        XCTAssertEqual(h.output.packets.last, [3])
        XCTAssertEqual(h.output.ends, 2)
        XCTAssertTrue(h.controller.isIdle)
    }

    func testSiriRemoteQueueBoundsAndReplaysReleasedPressesInOrder() {
        let h = VoiceHarness()
        for sample in [Int16(1), 2, 3] {
            XCTAssertFalse(h.controller.isQueueFull)
            XCTAssertTrue(h.controller.beginSiriStream(mapping: fn))
            h.controller.append([sample])
            h.controller.release()
            h.controller.handle(.ended)
        }
        XCTAssertTrue(h.controller.isQueueFull)
        XCTAssertFalse(h.controller.beginSiriStream(mapping: fn))
        h.controller.append([99])
        XCTAssertEqual(h.output.packets, [[1]])
        h.output.completeDrain()
        XCTAssertFalse(h.controller.isQueueFull)
        XCTAssertEqual(h.output.packets, [[1], [2]])
        h.output.completeDrain()
        h.output.completeDrain()
        XCTAssertEqual(h.output.packets, [[1], [2], [3]])
        XCTAssertEqual(h.output.begins, 3)
        XCTAssertEqual(h.output.ends, 3)
        XCTAssertEqual(h.edges, [true, false, true, false, true, false])
        XCTAssertTrue(h.controller.isIdle)
    }

    func testSiriRemoteQueueOverflowDiscardsWholeCommandAndKeepsPreviousTail() {
        let h = VoiceHarness()
        XCTAssertTrue(h.controller.beginSiriStream(mapping: fn))
        h.controller.append([1])
        h.controller.release()
        h.controller.handle(.ended)
        var overflows = 0
        XCTAssertTrue(h.controller.beginSiriStream(mapping: fn) {
            overflows += 1
            h.controller.cancelSiriStream()
        })
        h.controller.append(Array(repeating: 2, count: PCMBacklog.startupVoiceLimit))
        XCTAssertEqual(overflows, 0)
        h.controller.append([3])
        h.controller.append([4])
        XCTAssertEqual(overflows, 1)
        XCTAssertEqual(h.edges, [true])
        h.output.completeDrain()
        XCTAssertEqual(h.edges, [true, false])
        XCTAssertEqual(h.output.packets, [[1]])
        XCTAssertEqual(h.output.begins, 1)
        XCTAssertTrue(h.controller.isIdle)
    }

    func testSiriRemoteSwitchCancelsQueuedAudioAndFinishesOnlyTheActiveShortcut() {
        let h = VoiceHarness()
        XCTAssertTrue(h.controller.beginSiriStream(mapping: fn))
        h.controller.append([1])
        h.controller.release()
        h.controller.handle(.ended)
        let hold = ButtonMapping(action: .leftOption)
        XCTAssertTrue(h.controller.beginSiriStream(mapping: hold))
        h.controller.append([2])
        h.controller.cancelSiriStream()
        var switched = false
        h.controller.cancel { switched = true }
        XCTAssertTrue(switched)
        XCTAssertTrue(h.controller.isIdle)
        XCTAssertEqual(h.edges, [true, false])
        XCTAssertEqual(h.output.begins, 1)
        XCTAssertTrue(h.controller.beginSiriStream(mapping: hold))
        h.controller.append([3])
        h.controller.release()
        h.controller.handle(.ended)
        h.output.completeDrain()
        XCTAssertEqual(h.output.packets, [[1], [3]])
        XCTAssertEqual(h.edges.suffix(2), [true, false])
        XCTAssertTrue(h.controller.isIdle)
    }

    func testStoppingSiriDuringDrainDiscardsReleasedSpeechAndIgnoresLateCallbacks() {
        let h = VoiceHarness()
        for sample in [Int16(1), 2] {
            XCTAssertTrue(h.controller.beginSiriStream(mapping: fn))
            h.controller.append([sample])
            h.controller.release()
            h.controller.handle(.ended)
        }
        let staleDrain = h.output.releases.first
        XCTAssertNotNil(staleDrain)
        // The third press is still held when the live session is revoked.
        var held: ControllerInput? = .options
        XCTAssertTrue(h.controller.beginSiriStream(mapping: fn))
        h.controller.append([3])
        h.controller.cancelSiriStream()
        XCTAssertEqual(h.edges, [true])
        RcHarnessApp.discardSiriOutput(for: RemoteProfiles.siriRemote3, session: h.controller) { held = nil }
        XCTAssertNil(held)
        XCTAssertTrue(h.controller.isIdle)
        XCTAssertEqual(h.edges, [true, false])
        XCTAssertEqual(h.output.packets, [[1]])

        h.controller.release()
        h.controller.handle(.ended)
        XCTAssertTrue(h.controller.beginSiriStream(mapping: ButtonMapping(action: .leftOption)))
        h.controller.append([4])
        staleDrain?()
        XCTAssertEqual(h.edges, [true, false, true])
        h.controller.release()
        h.controller.handle(.ended)
        h.output.completeDrain()
        XCTAssertEqual(h.keys.map { $0.0 }, [.fn, .fn, .leftOption, .leftOption])
        XCTAssertEqual(h.edges, [true, false, true, false])
        XCTAssertEqual(h.output.packets, [[1], [4]])
        XCTAssertTrue(h.controller.isIdle)
    }

    func testSiriInputLossClearsHoldBeforeAnyAudioArrives() {
        let h = VoiceHarness()
        var held: ControllerInput? = .options
        RcHarnessApp.discardSiriOutput(for: RemoteProfiles.siriRemote3, session: h.controller) { held = nil }
        XCTAssertNil(held)
        XCTAssertTrue(h.keys.isEmpty)
        XCTAssertTrue(h.controller.isIdle)
    }

    func testPermissionRefreshCancelsSiriOncePerLossAndDoesNotAffectAnotherRemote() {
        let suite = "RcHarness.VoiceSessionTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let h = VoiceHarness()
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: RemoteProfiles.siriRemote3,
                                         noticeSchedule: h.clock.schedule, settingsSchedule: h.clock.schedule)
        var cancellations = 0
        model.onSiriVoicePermissionLoss = { cancellations += 1 }
        for (input, accessibility, microphone) in [(false, true, true), (true, false, true), (true, true, false)] {
            model.refreshVoicePermissions(input: true, accessibility: true, microphone: true)
            let before = cancellations
            model.refreshVoicePermissions(input: input, accessibility: accessibility, microphone: microphone)
            model.refreshVoicePermissions(input: false, accessibility: false, microphone: false)
            XCTAssertEqual(cancellations, before + 1)
        }
        model.selectRemoteProfile(RemoteProfiles.xiaomiRC001.id)
        model.refreshVoicePermissions(input: true, accessibility: true, microphone: true)
        model.refreshVoicePermissions(input: false, accessibility: false, microphone: false)
        XCTAssertEqual(cancellations, 3)
    }

    func testEndingPausedSiriDoesNotInterruptAnotherRemote() {
        let h = VoiceHarness()
        var held: ControllerInput? = .options
        h.controller.press(mapping: fn, fnTap: false)
        h.controller.handle(.started)
        h.controller.append([1])
        RcHarnessApp.discardSiriOutput(for: RemoteProfiles.xiaomiRC001, session: h.controller) { held = nil }
        XCTAssertEqual(held, .options)
        h.controller.append([2])
        h.controller.release()
        h.controller.handle(.ended)
        XCTAssertEqual(h.edges, [true])
        h.output.completeDrain()
        XCTAssertEqual(h.output.packets, [[1], [2]])
        XCTAssertEqual(h.edges, [true, false])
        XCTAssertTrue(h.controller.isIdle)
    }

    func testToggleIgnoresPhysicalReleaseAndBLEStopUntilNextRemotePress() {
        let h = VoiceHarness()
        let mapping = ButtonMapping(action: .recordedShortcut, shortcut: .voiceTapDefault)
        h.controller.press(mapping: mapping, fnTap: false, toggle: true)
        h.controller.release()
        h.controller.handle(.started)
        h.controller.append([1, 2, 3])
        h.clock.advance(0.28)
        XCTAssertEqual(h.edges, [true, false])
        h.controller.handle(.ended)
        h.output.completeDrain()
        XCTAssertEqual(h.edges, [true, false], "A remote release/STOP must not simulate the stop shortcut")
        XCTAssertTrue(h.controller.finishToggle())
        XCTAssertFalse(h.controller.finishToggle(), "The stop press must be consumed once")
        h.clock.advance(0.12)
        XCTAssertEqual(h.edges, [true, false, true, false])
        XCTAssertEqual(h.output.packets, [[1, 2, 3]])
    }

    func testToggleStopDuringStartupDrainsBufferedSpeechAndPairsShortcut() {
        let h = VoiceHarness()
        h.controller.press(mapping: ButtonMapping(action: .recordedShortcut, shortcut: .voiceTapDefault), fnTap: false, toggle: true)
        h.controller.release()
        h.controller.handle(.started)
        h.controller.append([4, 5])
        XCTAssertTrue(h.controller.finishToggle())
        h.clock.advance(0.28)
        XCTAssertEqual(h.output.packets, [[4, 5]])
        h.output.completeDrain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.edges, [true, false, true, false])
    }

    func testShortPressStartsWithoutWaitingForBLEAndClosesAfterPlayback() {
        let h = VoiceHarness()
        h.controller.press(mapping: fn, fnTap: true)
        XCTAssertEqual(h.edges, [true], "HID alone must start the target, even when BLE START is late")
        h.controller.release()
        h.clock.advance(0.119)
        XCTAssertEqual(h.edges, [true])
        h.clock.advance(0.001)
        XCTAssertEqual(h.edges, [true, false])
        h.controller.handle(.started)
        h.controller.append([1, 2, 3])
        XCTAssertEqual(h.output.packets, [[1, 2, 3]])
        h.controller.handle(.ended)
        XCTAssertEqual(h.output.packets, [[1, 2, 3]])
        XCTAssertEqual(h.output.ends, 1)
        h.output.completeDrain()
        XCTAssertEqual(h.edges, [true, false, true])
        h.clock.advance(0.12)
        XCTAssertEqual(h.edges, [true, false, true, false])
    }

    func testBLEBeforeHIDKeepsFirstAudioAndStillStartsTheTarget() {
        let h = VoiceHarness()
        h.controller.handle(.started)
        h.controller.append([1, 2])
        h.controller.press(mapping: fn, fnTap: true)
        h.controller.append([3])
        h.clock.advance(0.28)
        XCTAssertEqual(h.edges, [true, false])
        XCTAssertEqual(h.output.packets.flatMap { $0 }, [1, 2, 3])
        h.controller.release()
        h.controller.handle(.ended)
        h.output.completeDrain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.edges, [true, false, true, false])
    }

    func testDuplicateHIDEdgesAndBLEStartDoNotCreateExtraTaps() {
        let h = VoiceHarness()
        h.controller.press(mapping: fn, fnTap: true)
        h.controller.press(mapping: fn, fnTap: true)
        h.controller.handle(.started)
        h.controller.handle(.started)
        h.clock.advance(0.28)
        h.controller.release()
        h.controller.release()
        h.controller.handle(.ended)
        h.output.completeDrain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.edges, [true, false, true, false])
        XCTAssertEqual(h.output.begins, 1)
    }

    func testNextPressDuringDrainIsQueuedAndOldCompletionCannotReleaseIt() {
        let h = VoiceHarness()
        h.controller.press(mapping: fn, fnTap: true)
        h.controller.handle(.started)
        h.clock.advance(0.28)
        h.controller.release()
        h.controller.handle(.ended)
        let stale = h.output.releases.first
        let next = ButtonMapping(action: .rightCommand)
        h.controller.press(mapping: next, fnTap: false)
        h.controller.handle(.started)
        h.controller.append([8, 9])
        h.controller.release()
        h.controller.handle(.ended)
        h.output.completeDrain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.keys.map { $0.0 }, [.fn, .fn, .fn, .fn, .rightCommand])
        stale?()
        XCTAssertEqual(h.keys.count, 5)
        XCTAssertEqual(h.output.packets.last, [8, 9])
        h.output.completeDrain()
        XCTAssertEqual(h.keys.last?.0, .rightCommand)
        XCTAssertEqual(h.keys.last?.1, false)
    }

    func testCancelDuringStartTapClosesTheTargetExactlyOnce() {
        let h = VoiceHarness()
        h.controller.press(mapping: fn, fnTap: true)
        h.controller.handle(.started)
        h.clock.advance(0.05)
        h.controller.cancel()
        h.controller.cancel()
        h.controller.append([99])
        h.clock.advance(0.3)
        XCTAssertEqual(h.edges, [true, false, true, false])
        XCTAssertTrue(h.output.packets.isEmpty)
        let count = h.keys.count
        h.output.completeDrain()
        h.clock.advance(2)
        XCTAssertEqual(h.keys.count, count)
    }

    func testHoldMappingWaitsForTheAudioTailAndCapturesTheOriginalMapping() {
        let h = VoiceHarness()
        h.controller.press(mapping: ButtonMapping(action: .rightCommand), fnTap: false)
        h.controller.handle(.started)
        h.controller.append([1])
        h.controller.release()
        XCTAssertEqual(h.keys.count, 1)
        h.controller.handle(.ended)
        h.output.completeDrain()
        XCTAssertEqual(h.keys.map { $0.0 }, [.rightCommand, .rightCommand])
        XCTAssertEqual(h.edges, [true, false])
    }

    func testHoldForwardsAudioImmediatelyAfterShortcutPress() {
        let h = VoiceHarness()
        h.controller.press(mapping: fn, fnTap: false)
        h.controller.handle(.started)
        h.controller.append([1, 2, 3])

        XCTAssertEqual(h.edges, [true])
        XCTAssertEqual(h.output.packets, [[1, 2, 3]])
    }

    func testCancellationWithoutAStartedTargetDoesNotWakeIt() {
        let h = VoiceHarness()
        h.controller.handle(.started)
        h.controller.append([1])
        h.controller.cancel()
        h.clock.advance(2)
        XCTAssertTrue(h.keys.isEmpty)
        XCTAssertTrue(h.output.packets.isEmpty)
    }

    func testModifierKeysUseRealFlagsChangedEventsWithoutPostingIntoTheSystem() {
        var events: [CGEvent] = []
        let sender = SystemEventSender(postEvent: { events.append($0) })
        for action: RemoteAction in [.fn, .rightCommand, .leftCommand, .leftOption, .rightOption] {
            sender.send(ButtonMapping(action: action), pressed: true)
            sender.send(ButtonMapping(action: action), pressed: false)
        }
        XCTAssertEqual(events.count, 10)
        XCTAssertTrue(events.allSatisfy { $0.type == .flagsChanged })
        XCTAssertTrue(events.first?.flags.contains(.maskSecondaryFn) == true)
        XCTAssertEqual(events[1].flags, [])
        XCTAssertTrue(events[2].flags.contains(.maskCommand))
    }

    func testFnUsesHIDSourceStateWithoutChangingCommandEvents() {
        // The captured, working physical Fn uses source state 1. A nil source
        // uses session state 0, even when posted at the HID event tap.
        var events: [CGEvent] = []
        let sender = SystemEventSender(postEvent: { events.append($0) })
        for action: RemoteAction in [.fn, .rightCommand, .fn] {
            sender.send(ButtonMapping(action: action), pressed: true)
            sender.send(ButtonMapping(action: action), pressed: false)
        }
        XCTAssertEqual(events.count, 6)
        guard events.count == 6 else { return }
        for index in [0, 1, 4, 5] {
            XCTAssertEqual(events[index].type, .flagsChanged)
            XCTAssertEqual(events[index].getIntegerValueField(.keyboardEventKeycode), 63)
            XCTAssertEqual(events[index].getIntegerValueField(.eventSourceStateID),
                           Int64(CGEventSourceStateID.hidSystemState.rawValue))
            XCTAssertEqual(events[index].flags.contains(.maskSecondaryFn), index.isMultiple(of: 2))
        }
        for index in [2, 3] {
            XCTAssertEqual(events[index].getIntegerValueField(.eventSourceStateID),
                           Int64(CGEventSourceStateID.combinedSessionState.rawValue))
        }
    }

    func testVoiceModifiersIdentifyTheSelectedSideForShortcutListeners() {
        // Shortcut listeners can determine down/up from the NX_DEVICE* mask,
        // rather than the shared Command/Option flag, even with a key code.
        let cases: [(RemoteAction, CGKeyCode, CGEventFlags, UInt64)] = [
            (.leftCommand, 0x37, .maskCommand, 0x08),
            (.rightCommand, 0x36, .maskCommand, 0x10),
            (.leftOption, 0x3A, .maskAlternate, 0x20),
            (.rightOption, 0x3D, .maskAlternate, 0x40),
        ]
        for (action, keyCode, sharedFlag, sideFlag) in cases {
            var events: [CGEvent] = []
            let sender = SystemEventSender(postEvent: { events.append($0) })
            sender.send(ButtonMapping(action: action), pressed: true)
            sender.send(ButtonMapping(action: action), pressed: false)
            XCTAssertEqual(events.count, 2)
            guard events.count == 2 else { continue }
            XCTAssertEqual(events.map(\.type), [.flagsChanged, .flagsChanged])
            XCTAssertEqual(events[0].getIntegerValueField(.keyboardEventKeycode), Int64(keyCode))
            XCTAssertTrue(events[0].flags.contains(sharedFlag))
            XCTAssertEqual(events[0].flags.rawValue & 0x78, sideFlag, "\(action) must be recognized as down")
            XCTAssertEqual(events[1].flags.rawValue & 0x78, 0, "\(action) must be recognized as up")
        }
    }

    func testEveryLegalHIDAndBLEOrderingRetainsSpeechAndPairsBothTaps() {
        func interleave(_ a: [Int], _ b: [Int]) -> [[Int]] {
            if a.isEmpty { return [b] }
            if b.isEmpty { return [a] }
            return interleave(Array(a.dropFirst()), b).map { [a[0]] + $0 }
                + interleave(a, Array(b.dropFirst())).map { [b[0]] + $0 }
        }
        let orders = interleave([0, 1], [2, 3, 4])
        XCTAssertEqual(orders.count, 10)
        for order in orders {
            for interval in [0.0, 0.01, 0.13] {
                for fnTap in [false, true] {
                let h = VoiceHarness()
                for event in order {
                    switch event {
                    case 0: h.controller.press(mapping: fn, fnTap: fnTap)
                    case 1: h.controller.release()
                    case 2: h.controller.handle(.started)
                    case 3: h.controller.append([7, 8])
                    case 4: h.controller.handle(.ended)
                    default: break
                    }
                    h.clock.advance(interval)
                }
                h.clock.advance(0.4)
                h.output.completeDrain()
                h.clock.advance(0.4)
                let expectedEdges = fnTap ? [true, false, true, false] : [true, false]
                XCTAssertEqual(h.edges, expectedEdges, "order=\(order) interval=\(interval) tap=\(fnTap)")
                XCTAssertEqual(h.output.packets.flatMap { $0 }, [7, 8], "order=\(order)")
                XCTAssertEqual(h.output.begins, 1)
                XCTAssertEqual(h.output.ends, 1)
                }
            }
        }
    }

    func testSeededEventStressNeverLeavesAKeyDownOrReleasesAnotherMapping() {
        let h = VoiceHarness()
        var seed: UInt64 = 0x52434841524e4553
        for _ in 0..<2000 {
            seed = seed &* 6364136223846793005 &+ 1442695040888963407
            switch (seed >> 32) % 8 {
            case 0: h.controller.press(mapping: fn, fnTap: true)
            case 1: h.controller.press(mapping: ButtonMapping(action: .rightCommand), fnTap: false)
            case 2: h.controller.release()
            case 3: h.controller.handle(.started)
            case 4: h.controller.append([1, 2, 3])
            case 5: h.controller.handle(.ended)
            case 6: h.output.completeDrain()
            default: h.controller.cancel()
            }
            h.clock.advance(Double(seed % 20) / 100)
        }
        h.controller.cancel()
        h.clock.advance(2)
        var held: RemoteAction?
        for (action, down) in h.keys {
            if down {
                XCTAssertNil(held, "No overlapping or duplicate key down")
                held = action
            } else {
                XCTAssertEqual(held, action, "Release the captured original mapping")
                held = nil
            }
        }
        XCTAssertNil(held)
    }

    func testShutdownCompletionWaitsForTheFinalKeyUp() {
        let h = VoiceHarness()
        h.controller.press(mapping: fn, fnTap: true)
        var completed = 0
        h.controller.cancel { completed += 1 }
        h.clock.advance(0.119)
        XCTAssertEqual(completed, 0)
        XCTAssertEqual(h.edges, [true])
        h.clock.advance(0.001)
        XCTAssertEqual(completed, 0)
        XCTAssertEqual(h.edges, [true, false, true])
        h.clock.advance(0.12)
        XCTAssertEqual(completed, 1)
        XCTAssertEqual(h.edges, [true, false, true, false])
    }

    func testPreparationFailureDoesNotStartTheTarget() {
        let h = VoiceHarness()
        h.output.onBegin = { h.controller.cancel() }
        h.controller.press(mapping: fn, fnTap: true)
        h.clock.advance(2)
        XCTAssertTrue(h.keys.isEmpty)
    }

    func testImmediateSpeechPreservesPacketOrder() {
        let h = VoiceHarness()
        h.controller.press(mapping: fn, fnTap: true)
        h.controller.handle(.started)
        h.controller.append(Array(repeating: 1, count: 5000))
        h.controller.append(Array(repeating: 2, count: 7000))
        let samples = h.output.packets.flatMap { $0 }
        XCTAssertEqual(samples.count, 12_000)
        XCTAssertEqual(samples.prefix(5000), Array(repeating: Int16(1), count: 5000)[...])
        XCTAssertEqual(samples.suffix(7000), Array(repeating: Int16(2), count: 7000)[...])
        h.controller.cancel()
        h.clock.advance(1)
    }

    @MainActor
    func testRealOutputDrainsBeforeTheStopTapWhenHIDReleasePrecedesBLEStart() async throws {
        let playback = SessionPlayback()
        let clock = TestClock()
        let output = RemoteMicrophoneOutput(schedule: clock.schedule, makePlayback: { playback })
        var edges: [Bool] = []
        let controller = RemoteVoiceSessionController(output: output, schedule: clock.schedule, logger: { _ in }) {
            _, down in edges.append(down)
        }
        controller.press(mapping: fn, fnTap: true)
        controller.release()
        controller.handle(.started)
        controller.append([1, 2, 3])
        controller.handle(.ended)
        clock.advance(0.28)
        XCTAssertEqual(edges, [true, false])
        XCTAssertEqual(output.queuedSamples, 3)
        XCTAssertEqual(playback.packets, [[1, 2, 3]])
        playback.completions.forEach { $0() }
        await drainMainQueue()
        clock.advance(0.049)
        XCTAssertEqual(edges, [true, false])
        clock.advance(0.001)
        XCTAssertEqual(output.deliveredSamples, 3)
        XCTAssertEqual(edges, [true, false, true])
        clock.advance(0.12)
        XCTAssertEqual(edges, [true, false, true, false])
        controller.cancel()
    }

    @MainActor
    func testPlaybackFailureReleasesAHeldFnAndDoesNotStartAnotherTap() {
        let playback = SessionPlayback()
        playback.acceptsAudio = false
        let output = RemoteMicrophoneOutput(makePlayback: { playback })
        let clock = TestClock()
        var edges: [Bool] = []
        let controller = RemoteVoiceSessionController(output: output, schedule: clock.schedule, logger: { _ in }) {
            _, down in edges.append(down)
        }
        output.onStateChange = { [weak controller] state in
            if case .failed = state { controller?.cancel() }
        }
        controller.press(mapping: fn, fnTap: false)
        controller.handle(.started)
        controller.append([1])
        XCTAssertNotNil(output.failure)
        XCTAssertEqual(edges, [true, false])
        clock.advance(2)
        XCTAssertEqual(edges, [true, false])
        output.onStateChange = nil
    }

    func testColdOutputPreparationRetainsTheCapturedFirstUtterance() {
        let playback = SessionPlayback()
        var prepared: ((Result<Void, Error>) -> Void)?
        playback.prepareHandler = { prepared = $0 }
        let output = RemoteMicrophoneOutput(makePlayback: { playback })
        let clock = TestClock()
        var edges: [Bool] = []
        let controller = RemoteVoiceSessionController(output: output, schedule: clock.schedule, logger: { _ in }) {
            _, down in edges.append(down)
        }
        controller.handle(.started)
        controller.press(mapping: fn, fnTap: false)
        XCTAssertEqual(edges, [true])
        // Replay the production trace: 176 decoded packets, 240 samples each,
        // arrive while a cold graph is still preparing (2.64 seconds of PCM).
        for packet in 0..<176 {
            controller.append(Array(repeating: Int16(packet + 1), count: 240))
        }
        controller.release()
        controller.handle(.ended)
        XCTAssertEqual(output.droppedSamples, 0, "The first utterance must reach dictation instead of being trimmed to its final half second")
        XCTAssertEqual(output.queuedSamples, 42_240)
        prepared?(.success(()))
        XCTAssertEqual(playback.packets.first?.first, 1, "Retain the beginning of the sentence")
        XCTAssertEqual(edges, [true], "Keep Fn held while the captured sentence drains")
        controller.cancel()
    }

    func testG10UserSwitchDoesNotLeakAKeyOrKeepAnOwnedModifier() {
        for elapsed in [0.04, 0.18, 0.21] {
            let output = VoiceOutput(), clock = TestClock()
            var events = [CGEvent]()
            let sender = SystemEventSender(postEvent: { events.append($0) })
            let controller = RemoteVoiceSessionController(output: output, schedule: clock.schedule,
                now: { clock.time }, logger: { _ in }, sendKey: sender.sendVoiceTrigger)
            let mapping = ButtonMapping(action: .recordedShortcut, shortcut: .voiceTapDefault)
            controller.press(mapping: mapping, fnTap: false, toggle: true, endToggleWithStream: true)
            controller.release()
            controller.handle(.started)
            clock.advance(elapsed)
            if elapsed > 0.2 {
                controller.handle(.ended)
                output.completeDrain()
            }
            let count = events.count
            XCTAssertGreaterThan(count, 0)
            controller.discardOnUserSwitch(clearHeldKey: sender.forgetVoiceTrigger)
            controller.handle(.cancelled)
            controller.append([1, 2, 3])
            clock.advance(2)
            XCTAssertTrue(controller.isIdle)
            XCTAssertEqual(events.count, count)
            XCTAssertTrue(output.packets.isEmpty)
            sender.sendVoiceTrigger(mapping, pressed: true)
            sender.sendVoiceTrigger(mapping, pressed: false)
            XCTAssertEqual(events.count, count + 2)
        }
    }

    func testG10StopDoesNotAddAFullTapAndDeviceScanAfterTheTail() async {
        // Replay three native second presses. The player had 7, 11 and 9
        // packets outstanding. Leave their measured drain time unchanged.
        for (packetCount, tailMS, queryMS) in [(7, 168, 53), (11, 216, 55), (9, 169, 56)] {
            let clock = TestClock(), playback = SessionPlayback()
            let output = RemoteMicrophoneOutput(schedule: clock.schedule, makePlayback: { playback })
            output.schedulesBufferedSpeech = true
            var edges: [Bool] = []
            var logs = [String]()
            let controller = RemoteVoiceSessionController(output: output, schedule: clock.schedule,
                now: { clock.time }, logger: { logs.append($0) }) {
                _, down in edges.append(down)
            }
            let reader = AudioDeviceCatalog.InputProcess(id: 42, bundleID: VoiceInputTool.weChat.bundleIdentifier)
            var active = false
            var stopping = false
            let target = RemoteVoiceSessionController.DictationTarget { reply in
                if stopping {
                    _ = clock.schedule(after: Double(queryMS) / 1000) { reply(.recording(reader)) }
                } else {
                    reply(active ? .recording(reader) : .idle([]))
                }
            }
            controller.press(mapping: fn, fnTap: false, toggle: true, endToggleWithStream: true, target: target)
            controller.release()
            controller.handle(.started)
            active = true
            clock.advance(1)
            for i in 0..<packetCount { controller.append(Array(repeating: Int16(i), count: 256)) }
            stopping = true
            controller.handle(.ended)
            clock.advance(Double(tailMS - 50) / 1000)
            playback.completions.forEach { $0() }
            await drainMainQueue()
            clock.advance(0.049)
            XCTAssertEqual(edges, [true, false], "Stop must wait for the last sample and receiver grace")
            XCTAssertEqual(output.deliveredSamples, packetCount * 256)
            clock.advance(0.081)
            XCTAssertEqual(edges, [true, false, true, false], "Tail took \(tailMS) ms")
            // The 50 ms query overlap offsets the 50 ms key hold.
            XCTAssertTrue(logs.contains { $0.hasSuffix("stop_to_key_up_ms=\(tailMS + queryMS)") })
            XCTAssertTrue(controller.isIdle)
            clock.advance(0.5)
            XCTAssertEqual(edges.count, 4)
        }
    }

    func testG10DoesNotAccumulateAnAudioTailWhileTheStartKeyIsStillDown() {
        let h = VoiceHarness()
        var reading = false
        var queries = 0
        let reader = AudioDeviceCatalog.InputProcess(id: 7, bundleID: VoiceInputTool.weChat.bundleIdentifier)
        let target = RemoteVoiceSessionController.DictationTarget { reply in
            queries += 1
            if !reading { reply(.idle([])); return }
            _ = h.clock.schedule(after: 0.015) { reply(.recording(reader)) }
        }
        h.controller.press(mapping: fn, fnTap: false, toggle: true, endToggleWithStream: true, target: target)
        h.controller.release()
        h.controller.handle(.started)
        h.clock.advance(0.087)
        reading = true
        h.controller.append([1])
        h.controller.append([2])
        XCTAssertTrue(h.output.packets.isEmpty)
        h.clock.advance(0.016)
        XCTAssertEqual(h.output.packets, [[1], [2]])
        XCTAssertEqual(h.edges, [true], "The startup shortcut must still last 120 ms")
        h.clock.advance(0.04)
        XCTAssertEqual(h.edges, [true, false])
        XCTAssertEqual(queries, 2, "Never launch parallel queries for the same packet burst")
        h.controller.cancel()
        h.clock.advance(0.2)
        XCTAssertTrue(h.controller.isIdle)
    }

    func testG10WeChatCanStopDuringReceiverGraceOrAfterLateConfirmation() {
        for lateProbe in [false, true] {
            let h = VoiceHarness()
            let reader = AudioDeviceCatalog.InputProcess(id: 7, bundleID: VoiceInputTool.weChat.bundleIdentifier)
            var active = false
            var pending: ((AudioDeviceCatalog.InputActivity) -> Void)?
            var deferProbe = false
            let target = RemoteVoiceSessionController.DictationTarget { reply in
                if deferProbe { pending = reply }
                else { reply(active ? .recording(reader) : .idle([reader])) }
            }
            h.controller.press(mapping: fn, fnTap: false, toggle: true, endToggleWithStream: true, target: target)
            h.controller.release()
            h.controller.handle(.started)
            active = true
            deferProbe = lateProbe
            h.controller.append([1, 2])
            h.clock.advance(0.355)
            XCTAssertEqual(h.output.packets, [[1, 2]])
            deferProbe = false
            pending?(.recording(reader))
            if lateProbe { active = false }
            h.controller.handle(.ended)
            h.output.onTailPlayed?()
            h.clock.advance(0.03)
            active = false
            h.clock.advance(0.02)
            h.output.completeDrain()
            h.clock.advance(0.2)
            XCTAssertEqual(h.edges, [true, false], "Do not reopen WeChat after it stopped on its own")
            XCTAssertTrue(h.controller.isIdle)
        }
    }

    func testG10ARebuiltPlayerIgnoresTheEarlierTailCheck() {
        let h = VoiceHarness()
        let reader = AudioDeviceCatalog.InputProcess(id: 7, bundleID: VoiceInputTool.weChat.bundleIdentifier)
        var activity = AudioDeviceCatalog.InputActivity.idle([])
        var pending: [(AudioDeviceCatalog.InputActivity) -> Void] = []
        var stopping = false
        let target = RemoteVoiceSessionController.DictationTarget { reply in
            if stopping { pending.append(reply) }
            else { reply(activity) }
        }
        h.controller.press(mapping: fn, fnTap: false, toggle: true, endToggleWithStream: true, target: target)
        h.controller.release()
        h.controller.handle(.started)
        activity = .recording(reader)
        h.clock.advance(0.2)
        stopping = true
        h.controller.handle(.ended)
        h.output.onTailPlayed?()
        h.output.onTailPlayed?()
        XCTAssertEqual(pending.count, 2)
        pending.first?(.idle([reader]))
        XCTAssertEqual(h.edges, [true, false])
        h.output.completeDrain()
        pending.last?(.recording(reader))
        h.clock.advance(0.055)
        XCTAssertEqual(h.edges, [true, false, true, false])
        XCTAssertTrue(h.controller.isIdle)
    }

    func testG10RoutesBufferedSpeechAsSoonAsTheReceiverIsActive() {
        for tool in VoiceInputTool.allCases {
            let h = VoiceHarness()
            var reading = false
            let target = RemoteVoiceSessionController.DictationTarget { reply in
                reply(reading ? .recording(.init(id: 1, bundleID: tool.bundleIdentifier)) : .idle([]))
            }
            h.controller.press(mapping: fn, fnTap: false, toggle: true, endToggleWithStream: true, target: target)
            h.controller.release()
            h.controller.handle(.started)
            h.clock.advance(0.075)
            h.controller.append([1, 2])
            h.clock.advance(0.105)
            XCTAssertTrue(h.output.packets.isEmpty)
            reading = true
            h.clock.advance(0.05)
            XCTAssertEqual(h.output.packets, [[1, 2]])
            h.controller.append([3, 4])
            h.controller.handle(.ended)
            h.clock.advance(0.25)
            XCTAssertEqual(h.output.packets, [[1, 2], [3, 4]])
            XCTAssertEqual(h.edges, [true, false], "Never stop before the retained tail drains")
            h.output.completeDrain()
            h.clock.advance(0.25)
            XCTAssertEqual(h.edges, [true, false, true, false])
            XCTAssertTrue(h.controller.isIdle)
        }
    }

    func testG10StopBeforeStartKeyUpStillDrainsSpeechAfterALateIdleSnapshot() {
        let h = VoiceHarness()
        var replies: [(AudioDeviceCatalog.InputActivity) -> Void] = []
        let target = RemoteVoiceSessionController.DictationTarget { replies.append($0) }
        h.controller.press(mapping: fn, fnTap: false, toggle: true, endToggleWithStream: true, target: target)
        h.controller.release()
        h.controller.handle(.started)
        h.clock.advance(0.075)
        h.controller.append([1, 2])
        XCTAssertTrue(h.controller.finishToggle(waitForStreamEnd: true))
        h.controller.append([3])
        h.clock.advance(0.06)
        XCTAssertEqual(h.edges, [true, false])
        XCTAssertEqual(replies.count, 1)
        replies.first?(.idle([]))
        XCTAssertEqual(replies.count, 2)
        replies.last?(.recording(.init(id: 42, bundleID: VoiceInputTool.doubao.bundleIdentifier)))
        XCTAssertEqual(h.output.packets, [[1, 2], [3]])
        XCTAssertEqual(h.output.ends, 0)
        h.controller.append([4])
        h.controller.handle(.ended)
        h.clock.advance(0.4)
        XCTAssertEqual(h.output.ends, 1)
        XCTAssertEqual(h.edges, [true, false])
        XCTAssertEqual(h.output.packets, [[1, 2], [3], [4]])
        h.output.completeDrain()
        h.clock.advance(0.2)
        XCTAssertEqual(h.edges, [true, false, true, false])
        XCTAssertTrue(h.controller.isIdle)
    }

    func testG10HangingActivityProbeCannotBlockStartOrAffectTheNextSession() {
        let h = VoiceHarness()
        var pending: [(AudioDeviceCatalog.InputActivity) -> Void] = []
        let target = RemoteVoiceSessionController.DictationTarget { pending.append($0) }
        for value in [Int16(1), 2] {
            h.controller.press(mapping: fn, fnTap: false, toggle: true, endToggleWithStream: true, target: target)
            h.controller.release()
            h.controller.handle(.started)
            h.controller.append([value])
            h.clock.advance(0.2)
            if value == 2 {
                pending.first?(.recording(.init(id: 1, bundleID: VoiceInputTool.weChat.bundleIdentifier)))
                XCTAssertEqual(h.output.packets, [[1]])
            }
            h.clock.advance(0.15)
            XCTAssertEqual(h.output.packets.last, [value])
            h.controller.handle(.ended)
            h.output.completeDrain()
            h.clock.advance(0.25)
            XCTAssertTrue(h.controller.isIdle)
        }
        XCTAssertEqual(h.edges, [true, false, true, false, true, false, true, false])
    }

    func testG10DoesNotSkipStopForAConcurrentRecordingOrStalledQuery() {
        let weChat = AudioDeviceCatalog.InputProcess(id: 1, bundleID: VoiceInputTool.weChat.bundleIdentifier)
        for alreadyRunning in [true, false] {
            let h = VoiceHarness()
            var running = alreadyRunning
            var finished = false
            var late: ((AudioDeviceCatalog.InputActivity) -> Void)?
            let target = RemoteVoiceSessionController.DictationTarget { reply in
                if finished && !alreadyRunning { late = reply }
                else { reply(running ? .recording(weChat) : .idle([weChat])) }
            }
            h.controller.press(mapping: fn, fnTap: false, toggle: true, endToggleWithStream: true, target: target)
            h.controller.release()
            h.controller.handle(.started)
            running = true
            h.clock.advance(0.4)
            running = false
            finished = true
            h.controller.handle(.ended)
            h.output.completeDrain()
            h.clock.advance(0.25)
            late?(.idle([weChat]))
            XCTAssertEqual(h.edges, [true, false, true, false])
            XCTAssertTrue(h.controller.isIdle)
        }
    }

    func testG10RetainsFirstSyllableWhileInputStartsAndDrainsAShortUtterance() {
        let h = VoiceHarness()
        let target = RemoteVoiceSessionController.DictationTarget { $0(.unknown) }
        h.controller.press(mapping: fn, fnTap: false, toggle: true, endToggleWithStream: true, target: target)
        h.controller.release()
        XCTAssertEqual(h.edges, [true])
        h.controller.handle(.started)
        h.clock.advance(0.09)
        h.controller.append([10, 11])
        h.clock.advance(0.04)
        h.controller.append([20, 21])
        h.controller.handle(.ended)
        h.clock.advance(0.2)
        XCTAssertEqual(h.edges, [true, false])
        XCTAssertTrue(h.output.packets.isEmpty)
        XCTAssertEqual(h.output.ends, 0)
        h.clock.advance(0.03)
        XCTAssertEqual(h.output.packets, [[10, 11], [20, 21]])
        XCTAssertEqual(h.output.ends, 1)
        XCTAssertEqual(h.edges, [true, false])
        h.output.completeDrain()
        h.clock.advance(0.2)
        XCTAssertEqual(h.edges, [true, false, true, false])
        XCTAssertTrue(h.controller.isIdle)
    }

    func testDelayedHoldTargetBuffersFirstSyllableAndReleasesOnlyAfterTailDrains() {
        let h = VoiceHarness()
        let target = RemoteVoiceSessionController.DictationTarget { _ in
            XCTFail("Hold does not need to query the input method's recording state")
        }
        h.controller.press(mapping: fn, fnTap: false, target: target)
        h.controller.handle(.started)
        h.clock.advance(0.075)
        h.controller.append([10, 11])
        h.clock.advance(0.12)
        h.controller.release()
        h.controller.append([20, 21])
        h.controller.handle(.ended)
        XCTAssertTrue(h.output.packets.isEmpty)
        XCTAssertEqual(h.edges, [true])
        h.clock.advance(0.16)
        XCTAssertEqual(h.output.packets, [[10, 11], [20, 21]])
        XCTAssertEqual(h.output.ends, 1)
        XCTAssertEqual(h.edges, [true])
        h.output.completeDrain()
        XCTAssertEqual(h.edges, [true, false])
        XCTAssertTrue(h.controller.isIdle)
    }

    func testG10SkipsStopShortcutOnlyIfInputWasObservedRunningThenStopped() {
        let reader = AudioDeviceCatalog.InputProcess(id: 1, bundleID: VoiceInputTool.weChat.bundleIdentifier)
        let replacement = AudioDeviceCatalog.InputProcess(id: 2, bundleID: reader.bundleID)
        typealias Activity = AudioDeviceCatalog.InputActivity
        let cases: [(Activity, Activity, Int)] = [
            (.recording(reader), .idle([reader]), 1),
            (.recording(reader), .idle([replacement]), 2),
            (.idle([reader]), .idle([reader]), 2),
            (.recording(reader), .unknown, 2)
        ]
        for (initial, final, taps) in cases {
            let h = VoiceHarness()
            var activity = Activity.idle([reader])
            let target = RemoteVoiceSessionController.DictationTarget { $0(activity) }
            h.controller.press(mapping: fn, fnTap: false, toggle: true, endToggleWithStream: true, target: target)
            h.controller.release()
            h.controller.handle(.started)
            activity = initial
            h.clock.advance(0.4)
            activity = final
            h.controller.handle(.ended)
            h.output.completeDrain()
            h.clock.advance(0.2)
            XCTAssertEqual(h.edges, Array(repeating: [true, false], count: taps).flatMap { $0 })
            XCTAssertTrue(h.controller.isIdle)
        }
    }

    func testG10CancelDuringStartupDiscardsBufferedAudioWithoutLeakingKeys() {
        let h = VoiceHarness()
        let target = RemoteVoiceSessionController.DictationTarget { $0(.unknown) }
        h.controller.press(mapping: fn, fnTap: false, toggle: true, endToggleWithStream: true, target: target)
        h.controller.handle(.started)
        h.controller.append([10, 11])
        h.clock.advance(0.05)
        h.controller.cancel()
        h.clock.advance(1)
        XCTAssertTrue(h.output.packets.isEmpty)
        XCTAssertEqual(h.edges, [true, false, true, false])
        XCTAssertTrue(h.controller.isIdle)
    }

    func testG10VoicePulseStartsAndStopsHostShortcutWithoutOpeningAudio() {
        let profile = RemoteProfiles.g10sProBT
        let parser = XiaomiRemoteHIDParser(profile: profile)
        parser.voiceMode = .tap
        let settings = GlobalButtonSettings.defaults(for: profile)
        let mapping = settings.applying(to: .defaults, profile: profile)[.options]
        var state = RemoteInputState<Int>()
        let clock = TestClock()
        let output = VoiceOutput()
        var edges: [Bool] = []
        let controller = RemoteVoiceSessionController(output: output, schedule: clock.schedule,
            logger: { _ in }, shouldRouteRemoteAudio: { false }) { action, down in
                XCTAssertEqual(action.shortcut, .voiceTapDefault)
                edges.append(down)
            }
        func report(_ page: UInt32, _ usage: UInt32, _ value: Int) {
            for event in parser.parse(usagePage: page, usage: usage, value: value) {
                guard let edge = state.update(event, source: 1) else { continue }
                XCTAssertEqual(edge.input, .options)
                if !edge.isPressed { controller.release() }
                else if !controller.finishToggle(waitForStreamEnd: true) {
                    controller.press(mapping: mapping, fnTap: false, toggle: settings.voiceMode == .tap,
                                     endToggleWithStream: true)
                }
            }
        }
        report(12, 0x221, 1)
        report(12, 0x221, 1)
        report(12, 0x221, 0)
        // Before ATVV is ready the same press emits a second keyboard pulse.
        clock.advance(0.135)
        report(7, 0xAA, 1)
        report(7, 0xAA, 0)
        clock.advance(3)
        XCTAssertEqual(edges, [true, false])
        XCTAssertFalse(controller.isIdle)
        report(12, 0x221, 1)
        report(12, 0x221, 0)
        clock.advance(1)
        XCTAssertEqual(edges, [true, false, true, false])
        XCTAssertTrue(controller.isIdle)
        XCTAssertEqual(output.begins, 0)
    }

    func testTapWithMissingBLEStartStillHasAMatchedStop() {
        let h = VoiceHarness()
        h.controller.press(mapping: fn, fnTap: true)
        h.controller.release()
        h.clock.advance(0.28)
        h.output.completeDrain() // The output's missing-STOP timeout resolved.
        h.clock.advance(0.12)
        XCTAssertEqual(h.edges, [true, false, true, false])
        h.controller.handle(.started) // A stale stream must not emit another tap.
        h.clock.advance(2)
        XCTAssertEqual(h.edges, [true, false, true, false])
    }
}

@MainActor
private final class VoiceHarness {
    let output = VoiceOutput()
    let clock = TestClock()
    var keys: [(RemoteAction, Bool)] = []
    var edges: [Bool] { keys.map { $0.1 } }
    lazy var controller = RemoteVoiceSessionController(output: output, schedule: clock.schedule, logger: { _ in }) { [weak self] mapping, down in
        self?.keys.append((mapping.action, down))
    }
}

@MainActor
private final class VoiceOutput: RemoteVoiceAudioOutput {
    var onBegin: (() -> Void)?
    var packets: [[Int16]] = []
    var releases: [() -> Void] = []
    var begins = 0
    var ends = 0
    func prepareForPress() {}
    func begin() { begins += 1; onBegin?() }
    func append(_ pcm: [Int16]) { packets.append(pcm) }
    var onTailPlayed: (() -> Void)?
    func end(onTailPlayed: (() -> Void)?) {
        self.onTailPlayed = onTailPlayed
        ends += 1
    }
    func stop() {
        let completions = releases
        releases.removeAll()
        completions.forEach { $0() }
    }
    func releaseWhenFinished(completion: @escaping () -> Void) { releases.append(completion) }
    func completeDrain() {
        let completions = releases
        releases.removeAll()
        completions.forEach { $0() }
    }
}

private final class SessionPlayback: RemoteMicrophonePlayback {
    var prepareHandler: ((@escaping (Result<Void, Error>) -> Void) -> Void)?
    func prepare(completion: @escaping (Result<Void, Error>) -> Void) {
        if let prepareHandler { prepareHandler(completion) }
        else { completion(.success(())) }
    }
    var acceptsAudio = true
    var packets: [[Int16]] = []
    var completions: [() -> Void] = []
    func schedule(_ pcm: [Int16], completion: @escaping () -> Void) -> Bool {
        guard acceptsAudio else { return false }
        packets.append(pcm)
        completions.append(completion)
        return true
    }
    func stop() {}
}
