import XCTest
@testable import RcHarness

@MainActor
final class GoogleVoiceTapTests: XCTestCase {
    // G10 firmware 0.0.1: AC Search, a reason-3 response to MIC_OPEN, then
    // a headerless frame 75 ms after key down. Release does not end capture.
    func testG10OpensOnKeyDownAndKeepsTheFirstFrameUntilNextTap() {
        let h = Harness(model: 3, profile: RemoteProfiles.g10sProBT)
        XCTAssertEqual(h.commands, [[0x0A, 1, 0, 0, 3, 3]])
        h.voice.receiveTapButton(pressed: true)
        XCTAssertEqual(h.commands.last, [0x0C, 0])
        XCTAssertEqual(h.keys, [true])
        h.clock.advance(0.044)
        h.start(session: 1, reason: 3)
        h.clock.advance(0.031)
        h.voice.receiveAudio(Data(repeating: 0x17, count: 128))
        XCTAssertEqual(h.output.samples, 256)
        h.clock.advance(0.075)
        h.voice.receiveTapButton(pressed: false)
        h.clock.advance(1.1)
        XCTAssertEqual(h.keys, [true, false])
        XCTAssertEqual(h.buttons, [true, false])
        h.voice.receiveTapButton(pressed: true)
        h.voice.receiveTapButton(pressed: false)
        XCTAssertEqual(h.commands.last, [0x0D, 1])
        h.voice.receiveAudio(Data(repeating: 0x17, count: 128))
        h.clock.advance(0.435)
        h.stop(reason: 2)
        h.output.drain()
        h.clock.advance(0.25)
        XCTAssertEqual(h.keys, [true, false, true, false])
        XCTAssertEqual(h.output.samples, 512)
        XCTAssertTrue(h.failures.isEmpty)
        XCTAssertTrue(h.session.isIdle)
    }

    func testG10NativeStartMergesSearchAndSecondNativeStartClosesLatestSession() {
        let h = Harness(model: 3, profile: RemoteProfiles.g10sProBT)
        h.start(session: 3, reason: 3)
        h.voice.receiveTapButton(pressed: true)
        h.voice.receiveTapButton(pressed: false)
        h.start(session: 3, reason: 3)
        h.voice.receiveAudio(Data(repeating: 0x17, count: 128))
        h.clock.advance(0.6)
        XCTAssertEqual(h.buttons, [true, false])
        XCTAssertEqual(h.commands.count, 1)
        h.start(session: 4, reason: 3)
        XCTAssertEqual(h.commands.last, [0x0D, 4])
        h.clock.advance(0.55)
        h.output.drain()
        h.clock.advance(0.3)
        XCTAssertEqual(h.keys, [true, false, true, false])
        XCTAssertTrue(h.session.isIdle)
    }

    func testG10LateStopAfterSecondNativePressDoesNotBlockNextDictation() {
        let h = Harness(model: 3, profile: RemoteProfiles.g10sProBT)
        h.start(session: 1, reason: 3)
        h.audio()
        h.clock.advance(0.6)
        h.start(session: 2, reason: 3)
        h.output.drain()
        h.clock.advance(0.434)
        XCTAssertTrue(h.session.isIdle)
        h.stop(reason: 2)
        h.clock.advance(0.796)
        h.start(session: 3, reason: 3)
        h.audio()
        XCTAssertEqual(h.commands.dropFirst(), [[0x0D, 2]])
        XCTAssertEqual(h.keys, [true, false, true, false, true])
        XCTAssertEqual(h.output.samples, 512)
    }

    func testG10HostStopDrainsBeforeALateFirmwareReply() {
        let h = Harness(model: 3, profile: RemoteProfiles.g10sProBT)
        h.start(session: 8, reason: 3)
        for _ in 0..<161 {
            h.audio()
            h.clock.advance(0.016)
        }
        XCTAssertTrue(h.session.finishToggle(waitForStreamEnd: true))
        h.voice.releaseRemappedPress()
        XCTAssertEqual(h.commands.last, [0x0D, 8])
        h.clock.advance(0.13)
        XCTAssertEqual(h.output.ends, 1)
        XCTAssertEqual(h.output.samples, 41_216)
        h.output.drain()
        h.clock.advance(0.3)
        XCTAssertTrue(h.session.isIdle)
        h.stop(reason: 2)
        h.clock.advance(1)
        XCTAssertEqual(h.output.ends, 1)
        XCTAssertEqual(h.keys, [true, false, true, false])
    }

    func testG10StopKeepsSplitFramesAndBoundsContinuousTraffic() {
        for continuous in [false, true] {
            let h = Harness(model: 3, profile: RemoteProfiles.g10sProBT)
            h.start(session: 1, reason: 3)
            h.audio()
            h.clock.advance(0.6)
            h.voice.receiveTapButton(pressed: true)
            h.voice.receiveTapButton(pressed: false)
            if continuous {
                for _ in 0..<31 { h.clock.advance(0.016); h.audio() }
                XCTAssertEqual(h.output.samples, 32 * 256)
                XCTAssertEqual(h.output.ends, 0)
                h.clock.advance(0.005)
            } else {
                let half = Data(repeating: 0x17, count: 64)
                h.clock.advance(0.1)
                h.voice.receiveAudio(half)
                h.clock.advance(0.16)
                XCTAssertEqual(h.output.ends, 0, "Never discard a partial frame on the quiet timer")
                h.voice.receiveAudio(half)
                h.clock.advance(0.1)
                XCTAssertEqual(h.output.ends, 0)
                XCTAssertEqual(h.output.samples, 512)
                h.clock.advance(0.03)
            }
            XCTAssertEqual(h.output.ends, 1)
            let samples = h.output.samples
            h.audio()
            h.output.drain()
            h.clock.advance(1)
            XCTAssertEqual(h.output.samples, samples)
            XCTAssertEqual(h.keys, [true, false, true, false])
        }
    }

    func testG10HIDStopBeforeNativeReplacementNeverMixesTwoStreams() {
        let h = Harness(model: 3, profile: RemoteProfiles.g10sProBT)
        h.start(session: 8, reason: 3)
        h.audio()
        h.clock.advance(0.6)
        h.voice.receiveTapButton(pressed: true)
        h.voice.receiveTapButton(pressed: false)
        h.audio()
        h.clock.advance(0.04)
        h.start(session: 9, reason: 3)
        h.audio()
        XCTAssertEqual(h.commands.suffix(2), [[0x0D, 8], [0x0D, 9]])
        XCTAssertEqual(h.output.samples, 512)
        XCTAssertEqual(h.output.ends, 1)
        h.output.drain()
        h.clock.advance(0.435)
        h.stop(reason: 2)
        XCTAssertEqual(h.output.ends, 1)
        XCTAssertEqual(h.keys, [true, false, true, false])
    }

    func testG10EarlierCloseReplyCannotStopTheNextHIDPress() {
        for reply in [true, false] {
            let h = Harness(model: 3, profile: RemoteProfiles.g10sProBT)
            h.start(session: 1, reason: 3)
            h.audio()
            h.clock.advance(0.6)
            h.start(session: 2, reason: 3)
            h.output.drain()
            h.clock.advance(0.3)
            h.voice.receiveTapButton(pressed: true)
            h.voice.receiveTapButton(pressed: false)
            XCTAssertEqual(h.commands.last, [0x0D, 2])
            h.clock.advance(0.134)
            if reply { h.stop(reason: 2) }
            else { h.clock.advance(0.07) }
            XCTAssertEqual(h.commands.last, [0x0C, 0])
            h.start(session: 3, reason: 3)
            h.audio()
            h.clock.advance(0.3)
            XCTAssertEqual(h.output.samples, 512)
            XCTAssertEqual(h.output.ends, 1)
            XCTAssertEqual(h.keys, [true, false, true, false, true, false])
            h.voice.stop()
        }
    }

    func testG10DeferredOpenIsCancelledOnLossOfTheButtonInterface() {
        let h = Harness(model: 3, profile: RemoteProfiles.g10sProBT)
        h.start(session: 1, reason: 3)
        h.audio()
        h.clock.advance(0.6)
        h.start(session: 2, reason: 3)
        h.output.drain()
        h.clock.advance(0.3)
        h.voice.receiveTapButton(pressed: true)
        h.voice.receiveTapButton(pressed: false)
        h.voice.setG10Sources(.disconnected)
        h.voice.setG10Sources(.single("remote-a"))
        h.stop(reason: 2)
        h.clock.advance(1)
        XCTAssertEqual(h.commands.last, [0x0D, 2])
        XCTAssertEqual(h.keys, [true, false, true, false])
        XCTAssertTrue(h.session.isIdle)
    }

    func testG10MissingAudioClosesMicrophoneAndRejectsLateStart() {
        let h = Harness(model: 3, profile: RemoteProfiles.g10sProBT)
        h.voice.receiveTapButton(pressed: true)
        h.voice.receiveTapButton(pressed: false)
        h.start(session: 9, reason: 3)
        h.clock.advance(1.6)
        XCTAssertEqual(h.commands.last, [0x0D, 9])
        XCTAssertEqual(h.failures.count, 1)
        XCTAssertFalse(h.failures.contains { $0.contains("长按") })
        h.start(session: 10, reason: 3)
        XCTAssertEqual(h.commands.last, [0x0D, 10])
        h.clock.advance(0.3)
        XCTAssertTrue(h.session.isIdle)
        XCTAssertEqual(h.keys, [true, false, true, false])
    }

    func testG10RejectsHoldAndKeepsTapActiveUntilTheSecondNativePress() {
        let h = Harness(model: 3, profile: RemoteProfiles.g10sProBT)
        h.voice.setVoiceMode(.hold)
        XCTAssertEqual(h.voice.voiceMode, .tap)
        h.start(session: 43, reason: 3)
        for _ in 0..<800 {
            h.voice.receiveAudio(Data(repeating: 0, count: 128))
            h.clock.advance(0.016)
        }
        h.voice.setVoiceMode(.hold, allowTap: true)
        XCTAssertEqual(h.keys, [true, false])
        XCTAssertFalse(h.session.isIdle)
        XCTAssertEqual(h.commands, [[0x0A, 1, 0, 0, 3, 3]])
        h.start(session: 44, reason: 3)
        XCTAssertEqual(h.commands.last, [0x0D, 44])
        h.output.drain()
        h.clock.advance(0.3)
        XCTAssertEqual(h.keys, [true, false, true, false])
        XCTAssertTrue(h.session.isIdle)
    }

    func testG10KeepsBLEAcrossHIDLossButRejectsLateSearchStartAndAudio() {
        let h = Harness(model: 3, profile: RemoteProfiles.g10sProBT)
        h.start(session: 1, reason: 3)
        h.audio()
        h.voice.setG10Sources(.disconnected)
        XCTAssertEqual(h.commands.last, [0x0D, 1])
        h.clock.advance(2)
        let buttons = h.buttons, keys = h.keys
        h.search()
        h.voice.receiveTapButton(pressed: true)
        h.start(session: 2, reason: 3)
        h.audio()
        XCTAssertEqual(h.commands.dropFirst(), [[0x0D, 1], [0x0D, 2]])
        XCTAssertEqual(h.buttons, buttons)
        XCTAssertEqual(h.keys, keys)
        XCTAssertEqual(h.output.samples, 256)
        XCTAssertTrue(h.session.isIdle)
        XCTAssertTrue(h.voice.isReady)
        h.voice.setG10Sources(.single("remote-a"))
        h.voice.receiveTapButton(pressed: true)
        XCTAssertEqual(h.commands.last, [0x0C, 0])
    }

    func testG10RejectsUnsolicitedAudioWhenTapIsUnavailable() {
        for rejection in 0..<4 {
            let h = Harness(model: 3, profile: RemoteProfiles.g10sProBT)
            switch rejection {
            case 0: h.voice.canStartCapture = { false }
            case 1: h.acceptPress = false
            case 2: h.voice.enabled = false
            default: h.voice.setRemoteAudioEnabled(false)
            }
            h.start(session: 8, reason: 3)
            h.audio()
            h.clock.advance(2)
            XCTAssertEqual(h.commands.dropFirst(), [[0x0D, 8]])
            XCTAssertTrue(h.session.isIdle)
            XCTAssertTrue(h.keys.isEmpty)
            XCTAssertEqual(h.output.samples, 0)
        }
    }

    func testG10TapErrorsNeverRecommendDisabledHoldMode() {
        let incompatible = Harness(model: 0xFF, profile: RemoteProfiles.g10sProBT)
        let refused = Harness(model: 3, profile: RemoteProfiles.g10sProBT)
        refused.search()
        refused.voice.receiveControl(Data([0x0C, 0x0F, 0x01]))
        for h in [incompatible, refused] {
            XCTAssertEqual(h.failures.count, 1)
            XCTAssertFalse(h.failures.contains { $0.contains("长按") })
        }
    }

    func testTapWithHostMicrophoneUsesHIDOnlyAndDoesNotWaitForRemoteAudio() {
        let h = Harness(profile: RemoteProfiles.xiaomiRC003)
        h.routeRemoteAudio = false
        h.voice.setRemoteAudioEnabled(false)

        h.voice.receiveTapButton(pressed: true)
        h.voice.receiveTapButton(pressed: false)
        h.clock.advance(0.05)
        XCTAssertEqual(h.keys, [true])
        XCTAssertTrue(h.failures.isEmpty)

        h.voice.receiveTapButton(pressed: true)
        h.voice.receiveTapButton(pressed: false)
        h.clock.advance(0.05)
        h.clock.advance(0.24)
        XCTAssertEqual(h.keys, [true, false, true, false])
        XCTAssertFalse(h.commands.contains { $0.first == 0x0C })
        XCTAssertTrue(h.failures.isEmpty)
    }

    func testTapWithHostMicrophoneUsesGoogleNativeVoiceEdgesWithoutAudio() {
        let h = Harness()
        h.routeRemoteAudio = false
        h.voice.setRemoteAudioEnabled(false)

        h.start(session: 1, reason: 3)
        XCTAssertEqual(h.keys, [true])
        h.clock.advance(0.3)
        h.start(session: 2, reason: 3)
        XCTAssertEqual(h.buttons, [true, false, true, false])
        h.clock.advance(0.24)
        XCTAssertEqual(h.keys, [true, false, true, false])
        XCTAssertFalse(h.commands.contains { $0.first == 0x0C })
        XCTAssertTrue(h.failures.isEmpty)
    }

    func testNativeOnlySecondClickClosesPersistentTapCapture() {
        let h = Harness()
        h.start(session: 49, reason: 3)
        h.audio()
        h.stop(reason: 2)
        h.start(session: 50, reason: 3)
        h.audio()
        h.stop(reason: 2)
        h.output.drain()
        h.clock.advance(0.24)
        XCTAssertEqual(h.keys, [true, false, true, false])
    }

    func testNativeTapOpensOnlyAfterReleaseAndSecondTapEndsWithoutReopening() {
        let h = Harness()
        h.start(session: 26, reason: 3)
        h.search()
        h.audio()
        XCTAssertEqual(h.commands.count, 1, "Keep the native stream until the user releases the key")
        XCTAssertEqual(h.buttons, [true, false], "START and SEARCH describe one physical press")
        h.clock.advance(0.15)
        h.stop(reason: 2)
        XCTAssertEqual(h.commands.last, [0x0C, 0])
        h.start()
        h.audio()
        h.clock.advance(0.4)
        XCTAssertEqual(h.keys, [true, false], "The release must not toggle the input method off")
        XCTAssertEqual(h.output.samples, 640, "Preserve native audio and the requested stream")
        h.start(session: 27, reason: 3)
        h.search()
        h.audio()
        h.clock.advance(0.15)
        h.stop(reason: 2)
        h.output.drain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.keys, [true, false, true, false])
        XCTAssertEqual(h.commands.filter { $0.first == 0x0C }.count, 1)
        XCTAssertTrue(h.failures.isEmpty)
    }

    func testDuplicateReleaseCannotEndHostOpenedStreamOrItsStartup() {
        let h = Harness()
        h.start(session: 26, reason: 3)
        h.search()
        h.clock.advance(0.15)
        h.stop(reason: 2)
        h.stop(reason: 2)
        h.start()
        h.stop(reason: 2)
        h.audio()
        h.clock.advance(0.4)
        h.output.drain()
        XCTAssertEqual(h.keys, [true, false])
        XCTAssertEqual(h.output.samples, 320)
        h.voice.cancelActiveStream()
        h.clock.advance(0.12)
    }

    func testNativeTapStartupRequiresAudioWithinOneSecondEvenAfterStart() {
        for receivesStart in [false, true] {
            let h = Harness()
            h.start(session: 26, reason: 3)
            h.search()
            h.clock.advance(0.15)
            h.stop(reason: 2)
            if receivesStart { h.start() }
            h.clock.advance(0.99)
            XCTAssertTrue(h.failures.isEmpty)
            h.clock.advance(0.01)
            h.output.drain()
            h.clock.advance(0.12)
            XCTAssertEqual(h.failures.count, 1)
            XCTAssertEqual(h.keys, [true, false, true, false])
            XCTAssertEqual(h.commands.last, [0x0D, 0])
            h.start()
            h.audio()
            h.clock.advance(5)
            XCTAssertEqual(h.commands.filter { $0.first == 0x0C }.count, 1)
            XCTAssertEqual(h.output.samples, 0)
        }
    }

    func testRepeatedNativeStartDoesNotResetTapDurationAndLongPressDoesNotLatch() {
        for held in [0.15, 0.55, 0.9] {
            let h = Harness()
            h.start(session: 26, reason: 3)
            h.search()
            h.clock.advance(held / 2)
            h.start(session: 26, reason: 3)
            h.clock.advance(held / 2)
            h.stop(reason: 2)
            let opens = h.commands.filter { $0.first == 0x0C }.count
            XCTAssertEqual(opens, held < 0.55 ? 1 : 0)
            h.voice.cancelActiveStream()
            h.clock.advance(0.4)
        }
    }

    func testPartialAudioAndDuplicateReleaseDoNotDefeatFirstFrameDeadline() {
        let h = Harness()
        h.start(session: 26, reason: 3)
        h.clock.advance(0.15)
        h.stop(reason: 2)
        h.start()
        h.voice.receiveAudio(Data([0x17]))
        h.clock.advance(0.8)
        h.stop(reason: 2)
        h.start() // Duplicate acknowledgement must not renew the deadline.
        h.clock.advance(0.2)
        h.output.drain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.failures.count, 1)
        XCTAssertEqual(h.keys, [true, false, true, false])
    }

    func testNativeAndHIDReportsForBothClicksOnlyToggleOnce() {
        let h = Harness()
        for session: UInt8 in [26, 27] {
            h.voice.receiveTapButton(pressed: true)
            h.start(session: session, reason: 3)
            h.search()
            h.audio()
            h.clock.advance(0.15)
            h.voice.receiveTapButton(pressed: false)
            h.stop(reason: 2)
            h.search() // Late duplicate START_SEARCH from this same press.
            h.clock.advance(0.05)
            if session == 26 {
                h.start()
                h.audio()
                h.clock.advance(0.4)
                XCTAssertEqual(h.keys, [true, false])
            }
        }
        h.output.drain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.keys, [true, false, true, false])
        XCTAssertEqual(h.commands.filter { $0.first == 0x0C }.count, 1)
    }

    func testRejectedNativePressAndCancellationNeverOpenAfterRelease() {
        for reject in [true, false] {
            let h = Harness()
            h.acceptPress = !reject
            h.start(session: 26, reason: 3)
            h.search()
            if !reject { h.voice.cancelActiveStream() }
            h.clock.advance(0.15)
            h.stop(reason: 2)
            h.clock.advance(3)
            XCTAssertFalse(h.commands.contains { $0.first == 0x0C })
            XCTAssertEqual(h.keys, reject ? [] : [true, false, true, false])
        }
    }

    func testNativeTapAfterNoAudioTimeoutCanStartFresh() {
        let h = Harness()
        h.start(session: 26, reason: 3)
        h.clock.advance(0.15)
        h.stop(reason: 2)
        h.start()
        h.clock.advance(1)
        h.output.drain()
        h.clock.advance(0.12)
        h.start(session: 27, reason: 3)
        h.search()
        h.audio()
        h.clock.advance(0.15)
        h.stop(reason: 2)
        h.start()
        h.audio()
        h.clock.advance(0.4)
        XCTAssertEqual(h.commands.filter { $0.first == 0x0C }.count, 2)
        XCTAssertEqual(h.keys, [true, false, true, false, true, false])
        XCTAssertEqual(h.output.samples, 640)
        h.voice.cancelActiveStream()
        h.clock.advance(0.12)
    }

    func testSecondSearchClosesCaptureAfterReceivingTheTailAndPairsTheShortcut() {
        let h = Harness()
        XCTAssertEqual(h.commands, [[0x0A, 1, 0, 0, 2, 3]])
        h.search()
        XCTAssertEqual(h.buttons, [true, false])
        XCTAssertEqual(h.commands.last, [0x0C, 0])
        h.start()
        h.audio()
        h.clock.advance(0.4)
        XCTAssertEqual(h.keys, [true, false])
        XCTAssertEqual(h.output.samples, 320)
        h.search()
        XCTAssertEqual(h.buttons, [true, false, true, false])
        XCTAssertEqual(h.commands.last, [0x0D, 0])
        XCTAssertEqual(h.output.ends, 0, "Wait for the remote's actual tail and STOP")
        h.audio()
        XCTAssertEqual(h.output.samples, 640)
        h.stop()
        XCTAssertEqual(h.output.ends, 1)
        XCTAssertEqual(h.keys, [true, false])
        h.output.drain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.keys, [true, false, true, false])
        let count = h.output.samples
        h.audio()
        h.clock.advance(10)
        XCTAssertEqual(h.output.samples, count, "Late audio must not restart tap capture")
        XCTAssertEqual(h.commands.filter { $0.first == 0x0E }.count, 0)
    }

    func testHIDAndSearchForOneClickAreMergedAndHIDCanCarrySecondClick() {
        let h = Harness()
        let parser = XiaomiRemoteHIDParser(profile: RemoteProfiles.googleG9N9N)
        parser.voiceMode = .tap
        func hid(_ pressed: Bool) {
            for event in parser.parse(usagePage: 0x0C, usage: 0xCF, value: pressed ? 1 : 0) {
                h.voice.receiveTapButton(pressed: event.isPressed)
            }
        }
        hid(true)
        h.search()
        hid(false)
        h.clock.advance(0.1)
        XCTAssertEqual(h.buttons, [true, false])
        h.start()
        h.audio()
        h.clock.advance(0.3)
        hid(true)
        hid(false)
        h.clock.advance(0.05)
        XCTAssertEqual(h.commands.last, [0x0D, 0])
        h.search() // Duplicate BLE notification for the same second click.
        XCTAssertEqual(h.buttons, [true, false, true, false])
        h.stop()
        h.output.drain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.keys, [true, false, true, false])
    }

    func testHIDOnlyClickCanOpenThenStopWithoutWaitingForAnAudioKeyRelease() {
        let h = Harness()
        h.voice.receiveTapButton(pressed: true)
        h.voice.receiveTapButton(pressed: false)
        h.clock.advance(0.05)
        h.start()
        h.audio()
        h.clock.advance(0.4)
        h.voice.receiveTapButton(pressed: true)
        h.voice.receiveTapButton(pressed: false)
        h.clock.advance(0.05)
        XCTAssertEqual(h.commands.last, [0x0D, 0])
        h.stop()
        h.output.drain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.keys, [true, false, true, false])
    }

    func testNoPhysicalReleaseIsNeededAndCaptureIsExtendedWithinTotalLimit() {
        let h = Harness()
        h.search()
        h.start()
        for _ in 0..<11 {
            h.audio()
            h.clock.advance(1)
        }
        XCTAssertEqual(h.commands.filter { $0.first == 0x0E }, [[0x0E, 0], [0x0E, 0]])
        XCTAssertEqual(h.keys, [true, false], "The target stays recording after the start click")
        h.search()
        h.stop()
        h.output.drain()
        h.clock.advance(20)
        XCTAssertEqual(h.commands.filter { $0.first == 0x0E }.count, 2)
        XCTAssertEqual(h.keys, [true, false, true, false])
    }

    func testStopBeforeStartClosesTheLateActualSessionAndBoundsMissingStop() {
        let h = Harness()
        h.search()
        h.clock.advance(0.3)
        h.search()
        XCTAssertEqual(h.commands.last, [0x0D, 0])
        h.start(session: 9)
        XCTAssertEqual(h.commands.last, [0x0D, 9])
        h.audio()
        h.clock.advance(0.49)
        XCTAssertEqual(h.output.ends, 0)
        h.clock.advance(0.01)
        XCTAssertEqual(h.output.ends, 1)
        h.output.drain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.keys, [true, false, true, false])
        h.start(session: 9)
        h.audio()
        h.clock.advance(10)
        XCTAssertEqual(h.output.begins, 1)
    }

    func testStopWithoutAnyStartStillEndsTheTargetAndCanStartAnotherSession() {
        let h = Harness()
        h.search()
        h.clock.advance(0.3)
        h.search()
        h.clock.advance(0.5)
        h.output.drain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.keys, [true, false, true, false])
        h.search()
        h.start()
        h.audio()
        h.clock.advance(0.28)
        XCTAssertEqual(h.output.begins, 2)
        XCTAssertEqual(h.keys, [true, false, true, false, true, false])
        h.voice.cancelActiveStream()
        h.clock.advance(0.12)
    }

    func testQuickSecondClickDuringStartupStopsAndDuplicateSearchDoesNot() {
        let h = Harness()
        h.search()
        h.search()
        XCTAssertEqual(h.buttons, [true, false])
        h.clock.advance(0.1)
        h.search()
        XCTAssertEqual(h.buttons, [true, false, true, false])
        XCTAssertEqual(h.commands.last, [0x0D, 0])
        h.clock.advance(0.5)
        h.output.drain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.keys, [true, false, true, false])
    }

    func testNewClickDuringTailDrainCannotOpenAnUnmatchedCapture() {
        let h = Harness()
        h.search()
        h.start()
        h.audio()
        h.clock.advance(0.4)
        h.search()
        h.stop()
        h.clock.advance(0.3)
        h.search()
        XCTAssertEqual(h.commands.filter { $0.first == 0x0C }.count, 1)
        h.output.drain()
        h.clock.advance(0.4)
        h.search()
        XCTAssertEqual(h.commands.filter { $0.first == 0x0C }.count, 2)
        h.voice.cancelActiveStream()
        h.clock.advance(0.4)
    }

    func testUnsolicitedAudioCannotOpenTapCaptureOrWakeTheTarget() {
        let h = Harness()
        h.audio()
        h.start()
        h.clock.advance(3)
        XCTAssertTrue(h.buttons.isEmpty)
        XCTAssertTrue(h.keys.isEmpty)
        XCTAssertEqual(h.output.samples, 0)
        XCTAssertEqual(h.commands.last, [0x0D, 0])
    }

    func testPermissionRejectionCannotSendMicOpenOrStartATarget() {
        let h = Harness()
        h.acceptPress = false
        h.search()
        h.clock.advance(3)
        XCTAssertTrue(h.keys.isEmpty)
        XCTAssertFalse(h.commands.contains { $0.first == 0x0C })
        h.start()
        h.audio()
        XCTAssertEqual(h.output.samples, 0)
    }

    func testOpenTimeoutAndOpenErrorPairTheTargetAndDoNotReopen() {
        for timeout in [true, false] {
            let h = Harness()
            h.search()
            h.clock.advance(0.28)
            if timeout { h.clock.advance(1.72) }
            else { h.voice.receiveControl(Data([0x0C, 0x0F, 0x01])) }
            h.clock.advance(0.12)
            XCTAssertEqual(h.failures.count, 1)
            XCTAssertEqual(h.keys, [true, false, true, false])
            h.start()
            h.audio()
            h.clock.advance(20)
            XCTAssertEqual(h.commands.filter { $0.first == 0x0C }.count, 1)
            XCTAssertEqual(h.output.samples, 0)
        }
    }

    func testUnexpectedRemoteStopAndWatchdogStopAlsoCloseTheInputMethod() {
        for explicitStop in [true, false] {
            let h = Harness()
            h.search()
            h.start()
            h.audio()
            h.clock.advance(0.28)
            if explicitStop { h.stop(reason: 8) }
            else { h.clock.advance(1.72) }
            h.output.drain()
            h.clock.advance(0.12)
            XCTAssertEqual(h.keys, [true, false, true, false])
            h.audio()
            h.clock.advance(10)
            XCTAssertEqual(h.output.begins, 1)
        }
    }

    func testMaximumDurationCannotBeExtendedForever() {
        let h = Harness()
        h.search()
        h.start()
        for _ in 0..<120 {
            h.audio()
            h.clock.advance(1)
        }
        XCTAssertEqual(h.output.ends, 1)
        XCTAssertEqual(h.commands.last, [0x0D, 0])
        h.output.drain()
        h.clock.advance(0.12)
        XCTAssertEqual(h.keys, [true, false, true, false])
    }

    func testCancellationModeSwitchAndDisableCancelAllTapTimersAndKeys() {
        for operation in 0..<4 {
            let h = Harness()
            h.search()
            h.start()
            h.audio()
            h.clock.advance(0.28)
            switch operation {
            case 0: h.voice.cancelActiveStream()
            case 1: h.voice.setVoiceMode(.hold)
            case 2: h.voice.enabled = false
            default: h.voice.stop()
            }
            h.clock.advance(0.12)
            XCTAssertEqual(h.keys, [true, false, true, false])
            let commands = h.commands
            h.clock.advance(130)
            XCTAssertEqual(h.commands, commands)
        }
    }

    func testCapabilitiesAndActualStartReasonAreValidatedWithoutChangingHold() {
        for model: UInt8 in [0, 1, 2, 3] {
            let h = Harness(model: model)
            XCTAssertTrue(h.voice.isReady, "The response may describe a superset of on-request")
            h.search()
            h.start(reason: 1)
            h.clock.advance(0.4)
            XCTAssertEqual(h.failures.count, 1)
            XCTAssertEqual(h.keys, [true, false, true, false])
            XCTAssertEqual(h.output.samples, 0)
        }
        let unsupported = Harness(model: 0xFF)
        XCTAssertFalse(unsupported.voice.isReady)
        XCTAssertEqual(unsupported.failures.count, 1)
        unsupported.search()
        XCTAssertTrue(unsupported.keys.isEmpty)
    }

    func testXiaomiCannotEnableTapAndGoogleHoldKeepsItsOriginalWireAndKeyEdges() {
        for profile in RemoteProfiles.all where profile.supportsVoiceHold {
            let clock = TestClock()
            var commands: [[UInt8]] = [], buttons: [Bool] = []
            let voice = XiaomiRemoteVoice(profile: profile, schedule: clock.schedule, now: { clock.time },
                                          commandWriter: { commands.append($0) })
            if profile.adapter == .xiaomi { voice.setVoiceMode(.tap) }
            XCTAssertEqual(voice.voiceMode, .hold)
            voice.onVoiceButtonInput = { buttons.append($0) }
            voice.requestCapabilities()
            XCTAssertEqual(commands, [profile.voiceCapabilitiesRequest])
            voice.receiveControl(Data([0x0B, 1, 0, 2, 3, 0, 160]))
            voice.receiveControl(Data([0x08]))
            XCTAssertEqual(commands.last, [0x0C, 0])
            voice.receiveControl(Data([0x04, 3, 2, 7]))
            voice.receiveControl(Data([0x00, 2]))
            XCTAssertEqual(buttons, profile.adapter == .chromecast ? [true, false] : [])
            clock.advance(130)
            XCTAssertEqual(commands.count, 2, "Legacy hold must not get tap keepalive commands")
        }
        let parser = XiaomiRemoteHIDParser(profile: RemoteProfiles.googleG9N9N)
        XCTAssertTrue(parser.parse(usagePage: 0x0C, usage: 0xCF, value: 1).isEmpty)
        parser.voiceMode = .tap
        XCTAssertEqual(parser.parse(usagePage: 0x0C, usage: 0xCF, value: 1).first?.input, .options)
        parser.voiceMode = .hold
        XCTAssertEqual(parser.parse(usagePage: 0x0C, usage: 0xCF, value: 0).first?.isPressed, false)
    }

    @MainActor
    private final class Harness {
        let clock = TestClock()
        let output = Output()
        var commands: [[UInt8]] = []
        var keys: [Bool] = []
        var buttons: [Bool] = []
        var failures: [String] = []
        var acceptPress = true
        var routeRemoteAudio = true
        lazy var session = RemoteVoiceSessionController(output: output, schedule: clock.schedule,
            logger: { _ in }, shouldRouteRemoteAudio: { [weak self] in self?.routeRemoteAudio ?? true }) {
            [weak self] _, down in self?.keys.append(down)
        }
        lazy var voice = XiaomiRemoteVoice(profile: RemoteProfiles.googleG9N9N, schedule: clock.schedule,
            now: { [unowned self] in self.clock.time }, commandWriter: { [weak self] in self?.commands.append($0) })

        private let frameBytes: Int
        init(model: UInt8 = 0, profile: RemoteProfile = RemoteProfiles.googleG9N9N) {
            frameBytes = profile.adapter == .g10sProBT ? 128 : 160
            let id = UUID()
            let connection = profile.requiresBLEIdentity ? RemoteVoiceConnectionController(
                profile: profile, defaults: .standard,
                transport: .init(retrieve: { _ in false }, connected: { [.init(id: id, name: "G10_REMOTE")] },
                    scan: {}, stopScan: {}, connect: { _ in }, disconnect: { _ in }),
                schedule: clock.schedule, now: { [unowned self] in self.clock.time }) : nil
            voice = XiaomiRemoteVoice(profile: profile, schedule: clock.schedule,
                now: { [unowned self] in self.clock.time }, connection: connection,
                commandWriter: { [weak self] in self?.commands.append($0) })
            if let connection {
                voice.setG10Sources(.single("remote-a"))
                voice.start()
                connection.setPoweredOn(true)
            }
            voice.setVoiceMode(.tap, allowTap: profile.adapter == .xiaomi)
            voice.onCaptureFailure = { [weak self] in self?.failures.append($0) }
            voice.canStartCapture = { [unowned self] in self.session.isIdle }
            voice.onVoiceButtonInput = { [unowned self] down in
                self.buttons.append(down)
                if !down { self.session.release(); return }
                guard self.acceptPress else { self.voice.cancelActiveStream(); return }
                let finished = self.session.finishToggle(waitForStreamEnd: true)
                if finished {
                    self.voice.releaseRemappedPress()
                } else {
                    self.voice.prepareForPress()
                    self.session.press(mapping: ButtonMapping(action: .recordedShortcut, shortcut: .voiceTapDefault),
                                       fnTap: false, toggle: true, endToggleWithStream: true)
                }
            }
            voice.onStreamEvent = { [unowned self] in self.session.handle($0) }
            voice.onSamples = { [unowned self] in self.session.append($0) }
            voice.requestCapabilities()
            voice.receiveControl(Data([0x0B, 1, 0, 2, model, 0, UInt8(frameBytes)]))
        }
        func search() { voice.receiveControl(Data([0x08])) }
        func start(session: UInt8 = 0, reason: UInt8 = 0) { voice.receiveControl(Data([0x04, reason, 2, session])) }
        func stop(reason: UInt8 = 0) { voice.receiveControl(Data([0x00, reason])) }
        func audio() { voice.receiveAudio(Data(repeating: 0x17, count: frameBytes)) }
    }

    @MainActor
    private final class Output: RemoteVoiceAudioOutput {
        var begins = 0, ends = 0, samples = 0
        var completion: (() -> Void)?
        func prepareForPress() {}
        func begin() { begins += 1 }
        func append(_ pcm: [Int16]) { samples += pcm.count }
        func end(onTailPlayed: (() -> Void)?) { ends += 1 }
        func stop() { drain() }
        func releaseWhenFinished(completion: @escaping () -> Void) { self.completion = completion }
        func drain() {
            let callback = completion
            completion = nil
            callback?()
        }
    }
}
