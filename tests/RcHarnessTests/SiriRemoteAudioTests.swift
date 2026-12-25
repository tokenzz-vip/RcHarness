import XCTest
import SiriRemoteSupport
import XPC
@testable import RcHarness

@MainActor
final class SiriRemoteAudioTests: XCTestCase {
    // One generated 523 Hz tone packet. No recording or connected device.
    private let tone = Data(base64Encoded: "uLQt56FxA0Zi60semHA/zYfrm8bTbzHQzjZlbr6Id69+YnLQqF0cygZH42ORsO+nAWwALKHtzw2GXoLsLEoiyX9YZI8boQ==")!

    private func source(_ profile: RemoteProfile = RemoteProfiles.siriRemote4,
                        id: String? = "buttons", address: String? = "01:23:45:67:89:ab") -> SiriRemoteSource {
        SiriRemoteSource(productID: profile.productID!, physicalID: id, address: address)
    }

    private func packet(_ sequence: UInt16, handle: UInt8 = 1, prefix: [UInt8] = []) -> Data {
        let bytes = prefix + [0, 0, UInt8(truncatingIfNeeded: sequence), UInt8(sequence >> 8), UInt8(tone.count)]
        let value = bytes + tone + [UInt8](repeating: 0, count: 94 - tone.count)
        let size = UInt8(value.count + 3)
        return Data([handle, 0x20, size + 4, 0, size, 0, 4, 0, 0x1B, 50, 0] + value)
    }

    private func record(_ acl: Data, direction: UInt8, time: UInt8) -> Data {
        Data([0, 0, 0, UInt8(acl.count + 9), 0, 0, 0, 0, 0, 0, 0, time, direction]) + acl
    }

    private func control(_ value: UInt8, handle: UInt8, attribute: UInt8 = 7, time: UInt8,
                         opcode: UInt8 = 0x12, reportID: Bool = false) -> Data {
        let payload: [UInt8] = reportID ? [0x98, value] : [value]
        let size = UInt8(payload.count + 3)
        let acl = Data([handle, 0, size + 4, 0, size, 0, 4, 0, opcode, attribute, 0] + payload)
        return record(acl, direction: 2, time: time)
    }

    func testMultiRemoteDiscoveryFollowsControlPairEvenWhenOtherAudioArrivesFirst() {
        for handle: UInt8 in [0, 7] {
            var parser = SiriRemoteAudioParser(liveConnection: nil, requireControlPair: true)
            for i in UInt8(1)...3 {
                XCTAssertTrue(parser.receive(record(packet(UInt16(i), handle: 2), direction: 3, time: i)).isEmpty)
            }
            for value: UInt8 in [0, 1] {
                let write = control(value, handle: handle, time: value + 4,
                                    opcode: handle == 0 ? 0x52 : 0x12, reportID: handle != 0)
                XCTAssertTrue(parser.receive(write).isEmpty)
            }
            for i in UInt8(6)...9 {
                XCTAssertTrue(parser.receive(record(packet(UInt16(i), handle: 2), direction: 3, time: i)).isEmpty)
                let samples = parser.receive(record(packet(UInt16(i), handle: handle), direction: 3, time: i))
                XCTAssertEqual(samples.count, i == 8 ? 3 : i == 9 ? 1 : 0)
            }
            XCTAssertEqual(parser.lockedConnection, UInt16(handle))
        }
    }

    func testMultiRemoteDiscoveryRejectsMissingMismatchedOrAmbiguousControls() {
        let off = control(0, handle: 1, time: 1)
        let on = control(1, handle: 1, time: 2)
        var incoming = off
        incoming[12] = 3
        var malformed = off
        malformed[15] = 0
        let cases = [[on], [on, off], [incoming, on], [malformed, on], [off, on, control(0, handle: 1, time: 3)],
                     [control(0, handle: 1, time: 3), on], [control(0, handle: 2, time: 1), on],
                     [off, control(1, handle: 1, attribute: 8, time: 2)],
                     [off, control(1, handle: 1, time: 2, opcode: 0x1B)],
                     [off, on, control(0, handle: 2, time: 3), control(1, handle: 2, time: 4)]]
        for writes in cases {
            var parser = SiriRemoteAudioParser(liveConnection: nil, requireControlPair: true)
            for write in writes { XCTAssertTrue(parser.receive(write).isEmpty) }
            for handle: UInt8 in [1, 2] {
                for i in UInt8(5)...8 {
                    XCTAssertTrue(parser.receive(record(packet(UInt16(i), handle: handle), direction: 3, time: i)).isEmpty)
                }
            }
            XCTAssertNil(parser.lockedConnection)
        }
    }

    func testMultiRemoteDiscoveryNeverSplicesFramesAcrossControlPairs() {
        var parser = SiriRemoteAudioParser(liveConnection: nil, requireControlPair: true)
        XCTAssertTrue(parser.awaitingControl)
        for time: UInt8 in [1, 5] {
            _ = parser.receive(control(0, handle: 1, time: time))
            _ = parser.receive(control(1, handle: 1, time: time + 1))
            XCTAssertEqual(parser.awaitingControl, time == 5)
            for i in 0...1 {
                let seq = (time - 1) / 2 + UInt8(i)
                XCTAssertTrue(parser.receive(record(packet(UInt16(seq)), direction: 3, time: time + 2 + UInt8(i))).isEmpty)
            }
        }
        XCTAssertNil(parser.lockedConnection)
    }

    private func streamPastOneMinute(_ clock: TestClock, send: () -> Void) {
        // Cross both former deadlines (60 and 62 s) without tripping the 1 s idle timeout.
        for _ in 1...128 {
            clock.advance(0.5)
            send()
        }
    }

    func testOnlyExplicitLiveAndConflictRequestsAreAccepted() throws {
        struct LegacyBinding: Codable {
            let product: Int
            let address: String
            let handle: UInt16
        }
        enum LegacyRequest: Codable {
            case prepareLive(product: Int)
            case prepareLiveRemotesWithConsent(product: Int, remotes: Set<SiriLiveRemote>)
            case check(product: Int)
            case listen(LegacyBinding)
        }
        enum LegacyReply: Codable { case frame(Data) }
        let frame = try XCTUnwrap(SiriMicrophoneIPC.encode(LegacyReply.frame(tone)))
        XCTAssertNil(SiriMicrophoneIPC.decode(frame, as: SiriServiceReply.self))
        for profile in [RemoteProfiles.siriRemote2, RemoteProfiles.siriRemote3, RemoteProfiles.siriRemote4] {
            let remotes = try [source(profile), source(RemoteProfiles.siriRemote2, address: "01:23:45:67:89:cd")]
                .map { try XCTUnwrap(SiriLiveRemote($0)) }
            let request = SiriServiceRequest.prepareLiveUntilStoppedWithConsent(
                product: try XCTUnwrap(profile.productID), remotes: Set(remotes))
            let binding = LegacyBinding(product: request.product, address: "01-23-45-67-89-AB", handle: 1)
            let timed = LegacyRequest.prepareLiveRemotesWithConsent(product: request.product, remotes: Set(remotes))
            for legacy in [timed, .prepareLive(product: request.product), .check(product: request.product), .listen(binding)] {
                let encoded = try XCTUnwrap(SiriMicrophoneIPC.encode(legacy))
                XCTAssertNil(SiriMicrophoneIPC.decode(encoded, as: SiriServiceRequest.self))
            }
            let encoded = try XCTUnwrap(SiriMicrophoneIPC.encode(request))
            XCTAssertEqual(SiriMicrophoneIPC.decode(encoded, as: SiriServiceRequest.self), request)
            XCTAssertNil(SiriMicrophoneIPC.decode(encoded, as: LegacyRequest.self))
            xpc_dictionary_set_bool(encoded, "extra", true)
            XCTAssertNil(SiriMicrophoneIPC.decode(encoded, as: SiriServiceRequest.self))
            let clear = SiriServiceRequest.clearConflictWithConsent(product: request.product, conflict: .init(.both, cacheOnly: true))
            let message = try XCTUnwrap(SiriMicrophoneIPC.encode(clear))
            XCTAssertEqual(SiriMicrophoneIPC.decode(message, as: SiriServiceRequest.self), clear)
        }
    }

    func testLiveDiscoveryRequiresFullReportsOnOneConnectionAndAttribute() {
        var parser = SiriRemoteAudioParser(liveConnection: nil)
        for i in UInt16(1)...3 {
            var short = packet(i)
            short.removeLast(24)
            short[2] -= 24
            short[4] -= 24
            XCTAssertTrue(parser.receive(short).isEmpty)
        }
        XCTAssertTrue(parser.receive(packet(4)).isEmpty)
        XCTAssertTrue(parser.receive(packet(5, handle: 2)).isEmpty)
        var different = packet(6, handle: 2)
        different[9] = 51
        XCTAssertTrue(parser.receive(different).isEmpty)
        XCTAssertTrue(parser.receive(packet(7, handle: 2)).isEmpty)
        XCTAssertTrue(parser.receive(packet(8, handle: 2)).isEmpty)
        XCTAssertNil(parser.lockedConnection)
        XCTAssertEqual(parser.receive(packet(9, handle: 2)), [tone, tone, tone])
        XCTAssertEqual(parser.lockedConnection, 2)
        XCTAssertTrue(parser.receive(packet(10)).isEmpty)
        XCTAssertEqual(parser.receive(packet(10, handle: 2)), [tone])
        var known = SiriRemoteAudioParser(liveConnection: 3)
        for i in UInt16(1)...4 { XCTAssertTrue(known.receive(packet(i)).isEmpty) }
        XCTAssertNil(known.lockedConnection)
    }

    func testRepeatedBLEPressAfterClassicLookupWarmsUp() {
        let remote = source(RemoteProfiles.siriRemote3)
        for lookup in [nil, UInt16(0), 0, 0] {
            let handle = remote.liveConnection(to: remote, transport: "Bluetooth Low Energy") { _ in lookup }
            var parser = SiriRemoteAudioParser(liveConnection: handle)
            XCTAssertTrue(parser.receive(packet(0, handle: 7)).isEmpty)
            XCTAssertTrue(parser.receive(packet(1, handle: 7)).isEmpty)
            XCTAssertEqual(parser.receive(packet(2, handle: 7)), [tone, tone, tone])
            XCTAssertTrue(parser.receive(packet(3, handle: 8)).isEmpty)
        }
    }

    func testOnlyLiveBLEZeroRequiresFullReportsAndStillAcceptsARealZeroLink() {
        let remote = source()
        XCTAssertEqual(remote.connection(to: remote) { _ in 0 }, 0)
        for transport in [nil, "Bluetooth", "USB"] {
            XCTAssertEqual(remote.liveConnection(to: remote, transport: transport) { _ in 0 }, 0)
            XCTAssertNil(remote.liveConnection(to: remote, transport: transport, multiple: true) { _ in 0 })
        }
        for transport in ["BluetoothLowEnergy", "Bluetooth Low Energy"] {
            XCTAssertEqual(remote.liveConnection(to: remote, transport: transport) { _ in 9 }, 9)
            let lookup = remote.liveConnection(to: remote, transport: transport) { _ in 0 }
            XCTAssertNil(lookup)
            var parser = SiriRemoteAudioParser(liveConnection: lookup)
            for i in UInt16(1)...3 {
                var short = packet(i, handle: 0)
                short.removeLast(24)
                short[2] -= 24
                short[4] -= 24
                XCTAssertTrue(parser.receive(short).isEmpty)
            }
            XCTAssertTrue(parser.receive(packet(4, handle: 0)).isEmpty)
            XCTAssertTrue(parser.receive(packet(5, handle: 0)).isEmpty)
            XCTAssertEqual(parser.receive(packet(6, handle: 0)), [tone, tone, tone])
            XCTAssertEqual(parser.lockedConnection, 0)
        }
    }

    func testUnconfirmedMultiRemoteControlStopsOnlyThePressAndExplainsHowToRetry() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let profile = RemoteProfiles.siriRemote2
        var message = ""
        voice.onFailure = { message = $0 }
        voice.onStream = { _ in XCTFail("No confirmed source") }
        voice.enableLive(for: profile)
        transport.live?(.ready)
        voice.press(profile: profile, source: source(profile), gainDB: 0)
        transport.awaitingLiveControl = true
        clock.advance(2.1)
        XCTAssertTrue(message.contains("请松开后重试"))
        XCTAssertTrue(voice.enabled)
        XCTAssertNil(transport.receive)
    }

    func testLiveFirstFrameTimeoutStopsOnlyThatPress() throws {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let profile = RemoteProfiles.siriRemote3
        var failures = 0
        var samples = 0
        voice.onFailure = { _ in failures += 1 }
        voice.onSamples = { samples += $0.count }
        voice.enableLive(for: profile)
        transport.live?(.ready)
        voice.press(profile: profile, source: source(profile), gainDB: 0)
        let expired = try XCTUnwrap(transport.receive)
        clock.advance(2.1)
        XCTAssertEqual(failures, 1)
        XCTAssertTrue(voice.enabled)
        XCTAssertNil(transport.receive)
        XCTAssertEqual(transport.revocations, 0)
        voice.release()
        voice.press(profile: profile, source: source(profile), gainDB: 0)
        expired(.bound(2))
        expired(.frame(tone))
        XCTAssertEqual(samples, 0)
        transport.receive?(.bound(1))
        transport.receive?(.frame(tone))
        voice.release()
        XCTAssertGreaterThan(samples, 0)
        XCTAssertEqual(failures, 1)
        transport.live?(.failure("disconnected"))
        XCTAssertFalse(voice.enabled)
    }

    func testReleaseStopsEachSiriRemoteEvenBeforeFirstFrame() throws {
        for profile in RemoteProfiles.all where profile.adapter == .siriRemote {
            let clock = TestClock()
            let transport = FakeSiriTransport()
            let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
            var events: [RemoteVoiceStreamEvent] = []
            var samples = 0
            voice.onStream = { events.append($0) }
            voice.onSamples = { samples += $0.count }
            voice.enableLive(for: profile)
            transport.live?(.ready)

            voice.press(profile: profile, source: source(profile), gainDB: 0)
            let late = try XCTUnwrap(transport.receive)
            voice.release()
            XCTAssertNil(transport.receive)
            clock.advance(1)
            late(.bound(1))
            late(.frame(tone))
            XCTAssertTrue(events.isEmpty)
            XCTAssertEqual(samples, 0)

            voice.press(profile: profile, source: source(profile), gainDB: 0)
            let current = try XCTUnwrap(transport.receive)
            current(.bound(1))
            streamPastOneMinute(clock) { current(.frame(tone)) }
            XCTAssertEqual(events, [.started])
            let before = samples
            current(.frame(tone))
            XCTAssertGreaterThan(samples, before)
            let received = samples
            voice.release()
            XCTAssertNil(transport.receive)
            XCTAssertEqual(events, [.started, .ended])
            current(.frame(tone))
            clock.advance(3)
            XCTAssertEqual(samples, received)
            XCTAssertEqual(transport.opens, 2)
            XCTAssertTrue(voice.enabled)
        }
    }

    func testLiveAuthorizationPersistsAcrossPressesAndStopsOnInterruption() throws {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        var statuses: [SiriMicrophoneStatus] = []
        var events: [RemoteVoiceStreamEvent] = []
        var samples = 0
        voice.onStatus = { statuses.append($0) }
        voice.onStream = { events.append($0) }
        voice.onSamples = { samples += $0.count }
        let profile = RemoteProfiles.siriRemote3
        voice.enableLive(for: profile)
        let live = try XCTUnwrap(transport.live)
        live(.authorizing)
        live(.authorizationSubmitted)
        clock.advance(12)
        XCTAssertFalse(voice.enabled)
        live(.ready)
        XCTAssertEqual(statuses, [.checking, .waitingForAdmin, .waitingForService, .liveReady])
        XCTAssertEqual(transport.opens, 0)
        XCTAssertTrue(events.isEmpty)
        for index in 1...2 {
            let previousSamples = samples
            voice.press(profile: profile, source: source(profile), gainDB: 0)
            let deliver = try XCTUnwrap(transport.receive)
            deliver(.bound(1))
            for _ in 0..<3 { deliver(.frame(tone)) }
            XCTAssertGreaterThan(samples, previousSamples)
            if index == 1 { voice.release() }
            else { live(.failure("interrupted")) }
            let count = samples
            deliver(.frame(tone))
            XCTAssertEqual(samples, count)
        }
        XCTAssertEqual(events, [.started, .ended, .started, .cancelled])
        XCTAssertEqual(transport.revocations, 1)
        XCTAssertFalse(voice.enabled)
        voice.enableLive(for: profile)
        live(.ready)
        XCTAssertFalse(voice.enabled)
        transport.live?(.authorizationCancelled)
        XCTAssertEqual(statuses.last, .cancelled)
        XCTAssertEqual(transport.revocations, 2)
    }

    func testFourthGenerationSessionFollowsNewThirdGenerationAndReconnectedFourth() throws {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let original = RemoteProfiles.siriRemote4
        let other = RemoteProfiles.siriRemote3
        let fourth = source(original)
        let third = source(other, id: "third", address: "01:23:45:67:89:cd")
        transport.devices = [fourth]
        var status = SiriMicrophoneStatus.disabled
        var events: [RemoteVoiceStreamEvent] = []
        var samples = 0
        voice.onStatus = { status = $0 }
        voice.onStream = { events.append($0) }
        voice.onSamples = { samples += $0.count }
        voice.enableLive(for: original)
        transport.live?(.ready)
        voice.press(profile: original, source: fourth, gainDB: 0)
        let oldPress = try XCTUnwrap(transport.receive)
        oldPress(.bound(1))
        oldPress(.frame(tone))
        let beforeSwitch = samples
        XCTAssertGreaterThan(beforeSwitch, 0)

        voice.leaveProfile()
        XCTAssertEqual(voice.pausedProfile, original)
        XCTAssertFalse(voice.enabled)
        XCTAssertNil(transport.receive)
        XCTAssertEqual(events, [.started, .cancelled])
        voice.enableLive(for: other)
        XCTAssertFalse(voice.enabled)
        XCTAssertEqual(transport.opens, 1)
        clock.advance(3 * 60 * 60)

        // HID buttons can be ready before the new management interface.
        // A failed press should not terminate the diagnostic session.
        transport.devices = []
        voice.resumeLive(for: other)
        XCTAssertEqual(transport.selected, other)
        XCTAssertEqual(status, .liveReady)
        XCTAssertTrue(voice.enabled)
        XCTAssertNil(voice.pausedProfile)
        voice.press(profile: other, source: third, gainDB: 0)
        XCTAssertNil(transport.receive)
        XCTAssertTrue(voice.enabled)
        transport.devices = [third]
        voice.press(profile: original, source: fourth, gainDB: 0)
        voice.press(profile: other, source: fourth, gainDB: 0)
        voice.press(profile: other, source: nil, gainDB: 0)
        XCTAssertNil(transport.receive)
        XCTAssertEqual(transport.opens, 1)
        voice.press(profile: other, source: third, gainDB: 0)
        XCTAssertEqual(transport.source, third)
        oldPress(.frame(tone))
        oldPress(.failure("stale press"))
        XCTAssertEqual(samples, beforeSwitch)
        transport.receive?(.bound(2))
        transport.receive?(.frame(tone))
        voice.release()
        XCTAssertGreaterThan(samples, beforeSwitch)
        XCTAssertEqual(events, [.started, .cancelled, .started, .ended])

        let reconnected = source(original, id: "fourth-reconnected")
        transport.devices = [third, reconnected]
        voice.leaveProfile()
        voice.resumeLive(for: original)
        XCTAssertEqual(transport.selected, original)
        XCTAssertEqual(transport.opens, 2)
        voice.press(profile: original, source: reconnected, gainDB: 0)
        XCTAssertEqual(transport.source, reconnected)
        XCTAssertEqual(transport.opens, 3)
        voice.cancel()
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.revocations, 0)

        voice.disable()
        voice.resumeLive(for: other)
        XCTAssertFalse(voice.enabled)
        XCTAssertEqual(transport.revocations, 1)
        XCTAssertEqual(transport.livePreparations, 1)
    }

    func testAnotherRemoteOfTheSameModelCanTakeTheNextPressWithoutReselecting() {
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: TestClock().schedule)
        let profile = RemoteProfiles.siriRemote4
        let first = source(profile)
        let added = source(profile, id: "added", address: "01:23:45:67:89:cd")
        transport.devices = [first]
        voice.enableLive(for: profile)
        transport.live?(.ready)

        transport.devices = [first, added]
        voice.press(profile: profile, source: first, gainDB: 0)
        voice.press(profile: profile, source: added, gainDB: 0)
        XCTAssertEqual(transport.source, first)
        XCTAssertEqual(transport.opens, 1)
        voice.cancel()
        voice.press(profile: profile, source: added, gainDB: 0)
        XCTAssertEqual(transport.source, added)
        voice.cancel()

        transport.devices = [added]
        voice.press(profile: profile, source: first, gainDB: 0)
        XCTAssertNil(transport.receive)
        voice.press(profile: profile, source: added, gainDB: 0)
        XCTAssertNotNil(transport.receive)
        XCTAssertEqual(transport.opens, 3)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.revocations, 0)
        voice.disable()
    }

    func testIdleSessionStillRequiresAPressAndCanStreamAfterThreeHours() throws {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let profile = RemoteProfiles.siriRemote4
        var events: [RemoteVoiceStreamEvent] = []
        var samples = 0
        voice.onFailure = { XCTFail($0) }
        voice.onStream = { events.append($0) }
        voice.onSamples = { samples += $0.count }
        voice.enableLive(for: profile)
        transport.live?(.ready)
        clock.advance(3 * 60 * 60)
        XCTAssertTrue(voice.enabled)
        XCTAssertEqual(transport.opens, 0)
        XCTAssertTrue(events.isEmpty)
        XCTAssertEqual(samples, 0)

        voice.press(profile: profile, source: source(profile), gainDB: 0)
        let receive = try XCTUnwrap(transport.receive)
        receive(.bound(1))
        receive(.frame(tone))
        voice.release()
        XCTAssertGreaterThan(samples, 0)
        XCTAssertEqual(events, [.started, .ended])
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertTrue(voice.enabled)
        voice.disable()
        XCTAssertEqual(transport.revocations, 1)
        XCTAssertFalse(voice.enabled)
    }

    func testUnconfirmedHIDStopReportsFailureWithoutRevokingTheLiveSession() throws {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let first = RemoteProfiles.siriRemote2
        let next = RemoteProfiles.siriRemote4
        var status = SiriMicrophoneStatus.disabled
        var events: [RemoteVoiceStreamEvent] = []
        var failures: [String] = []
        voice.onStatus = { status = $0 }
        voice.onStream = { events.append($0) }
        voice.onFailure = { failures.append($0) }
        voice.enableLive(for: first)
        transport.live?(.ready)
        voice.press(profile: first, source: source(first), gainDB: 0)
        let previousPress = try XCTUnwrap(transport.receive)
        previousPress(.bound(1))
        previousPress(.frame(tone))
        transport.stopAccepted = false
        voice.leaveProfile()
        XCTAssertEqual(events, [.started, .cancelled])
        XCTAssertNil(transport.receive)
        XCTAssertEqual(failures.count, 1)
        XCTAssertTrue(failures.first?.contains("未能确认停止收音") == true)
        XCTAssertEqual(voice.pausedProfile, first)
        transport.stopAccepted = true
        status = .disabled
        voice.resumeLive(for: next)
        XCTAssertEqual(status, .liveReady)
        XCTAssertEqual(transport.selected, next)
        XCTAssertNil(voice.pausedProfile)
        XCTAssertEqual(transport.revocations, 0)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.opens, 1)
        previousPress(.failure("stale"))
        voice.press(profile: next, source: source(first), gainDB: 0)
        XCTAssertNil(transport.receive)
        voice.press(profile: next, source: source(next), gainDB: 0)
        XCTAssertEqual(transport.source, source(next))
        voice.disable()
        XCTAssertEqual(transport.revocations, 1)
        XCTAssertFalse(voice.enabled)
    }

    func testRepeatedProfileChangesKeepDiagnosticsUntilManualStop() throws {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let profile = RemoteProfiles.siriRemote2
        var status = SiriMicrophoneStatus.disabled
        voice.onStatus = { status = $0 }
        voice.onFailure = { XCTFail($0) }
        voice.enableLive(for: profile)
        let session = try XCTUnwrap(transport.live)
        session(.ready)
        voice.leaveProfile()
        clock.advance(40)
        voice.leaveProfile()
        clock.advance(24 * 60 * 60)
        XCTAssertEqual(voice.pausedProfile, profile)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.revocations, 0)
        XCTAssertEqual(transport.opens, 0)

        voice.endPausedLive()
        XCTAssertNil(voice.pausedProfile)
        XCTAssertEqual(status, .disabled)
        session(.ready)
        session(.failure("stale"))
        voice.resumeLive(for: profile)
        voice.endPausedLive()
        clock.advance(120)
        XCTAssertEqual(status, .disabled)
        XCTAssertFalse(voice.enabled)
        XCTAssertFalse(voice.authorizing)
        XCTAssertEqual(transport.revocations, 1)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.opens, 0)
    }

    func testRelaunchAttachesWithoutAnotherGrantAndWaitsForResumeAndANewPress() throws {
        let clock = TestClock()
        let first = FakeSiriTransport()
        let original = SiriRemoteVoiceController(transport: first, schedule: clock.schedule)
        let fourth = RemoteProfiles.siriRemote4
        let third = RemoteProfiles.siriRemote3
        var streams: [RemoteVoiceStreamEvent] = []
        original.onStream = { streams.append($0) }
        original.enableLive(for: fourth)
        let oldSession = try XCTUnwrap(first.live)
        oldSession(.ready)
        original.press(profile: fourth, source: source(fourth), gainDB: 0)
        let oldPress = try XCTUnwrap(first.receive)
        oldPress(.bound(1))
        oldPress(.frame(tone))
        original.detachForTermination()
        XCTAssertNil(first.receive)
        XCTAssertEqual(first.detachments, 1)
        XCTAssertEqual(first.livePreparations, 1)
        XCTAssertEqual(first.revocations, 0)
        XCTAssertFalse(original.enabled)
        XCTAssertNil(original.pausedProfile)

        let next = FakeSiriTransport()
        let relaunched = SiriRemoteVoiceController(transport: next, schedule: clock.schedule)
        var readyCount = 0
        relaunched.onStream = { streams.append($0) }
        relaunched.restoreLive(for: fourth) { [weak relaunched] in
            XCTAssertNotNil(relaunched?.pausedProfile)
            readyCount += 1
        }
        XCTAssertEqual(next.liveAttachments, 1)
        XCTAssertEqual(readyCount, 0)
        let restored = try XCTUnwrap(next.live)
        restored(.ready)
        restored(.ready)
        XCTAssertEqual(readyCount, 1)
        XCTAssertFalse(relaunched.enabled)
        next.liveValid = false
        relaunched.resumeLive(for: third)
        XCTAssertFalse(relaunched.enabled)
        next.liveValid = true
        relaunched.resumeLive(for: third)
        XCTAssertTrue(relaunched.enabled)
        XCTAssertEqual(next.selected, third)
        XCTAssertEqual(next.opens, 0)
        oldPress(.frame(tone))
        oldSession(.failure("old process"))
        XCTAssertEqual(streams, [.started, .cancelled])
        XCTAssertEqual(first.revocations, 0)
        relaunched.press(profile: third, source: source(third), gainDB: 0)
        let press = try XCTUnwrap(next.receive)
        press(.bound(2))
        press(.frame(tone))
        relaunched.release()
        XCTAssertEqual(streams, [.started, .cancelled, .started, .ended])
        relaunched.disable()
        restored(.ready)
        restored(.failure("late disconnect"))
        XCTAssertEqual(readyCount, 1)
        XCTAssertFalse(relaunched.enabled)
        XCTAssertNil(relaunched.pausedProfile)
        XCTAssertEqual(next.revocations, 1)
        XCTAssertEqual(next.livePreparations, 0)
    }

    func testPausedSessionDetachesOnQuitButManualStopRevokesIt() throws {
        let transport = FakeSiriTransport()
        let clock = TestClock()
        let profile = RemoteProfiles.siriRemote3
        let first = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        first.enableLive(for: profile)
        transport.live?(.ready)
        first.leaveProfile()
        XCTAssertEqual(first.pausedProfile, profile)
        first.detachForTermination()
        XCTAssertEqual(transport.detachments, 1)
        XCTAssertEqual(transport.revocations, 0)
        XCTAssertNil(first.pausedProfile)

        let next = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        next.restoreLive(for: profile) {}
        let attached = try XCTUnwrap(transport.live)
        attached(.ready)
        XCTAssertNotNil(next.pausedProfile)
        next.endPausedLive()
        attached(.ready)
        next.resumeLive(for: profile)
        XCTAssertNil(next.pausedProfile)
        XCTAssertFalse(next.enabled)
        XCTAssertEqual(transport.revocations, 1)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.opens, 0)
    }

    func testRapidRestartRetriesLookupWithoutAuthorizingOrAcceptingOldCallbacks() throws {
        let transport = FakeSiriTransport()
        let clock = TestClock()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let profile = RemoteProfiles.siriRemote3
        var ready = 0
        var warnings: [String] = []
        voice.onFailure = { warnings.append($0) }
        voice.restoreLive(for: profile) { ready += 1 }
        let old = try XCTUnwrap(transport.live)
        old(.failure("previous client still disconnecting"))
        old(.ready)
        XCTAssertEqual(ready, 0)
        clock.advance(0.15)
        XCTAssertEqual(transport.liveAttachments, 2)
        transport.live?(.ready)
        voice.resumeLive(for: profile)
        old(.failure("stale"))
        transport.live?(.stopUnconfirmed)
        clock.advance(10)
        XCTAssertEqual(ready, 1)
        XCTAssertTrue(voice.enabled)
        XCTAssertEqual(warnings.count, 1)
        XCTAssertTrue(warnings.first?.contains("未能确认停止收音") == true)
        XCTAssertEqual(transport.livePreparations, 0)
        XCTAssertEqual(transport.revocations, 0)
        XCTAssertEqual(transport.opens, 0)
    }

    func testRelaunchRetriesStopOnQuitAbsenceOrDeadline() {
        for mode in ["quit", "absent", "deadline", "exhausted"] {
            let transport = FakeSiriTransport()
            let clock = TestClock()
            let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
            let profile = RemoteProfiles.siriRemote3
            voice.restoreLive(for: profile) { XCTFail("No existing session") }
            if mode == "deadline" { clock.advance(4.95) }
            transport.live?(mode == "absent" ? .authorizationCancelled : .failure("busy"))
            if mode == "quit" { voice.detachForTermination() }
            if mode == "exhausted" {
                for _ in 0..<3 {
                    clock.advance(0.65)
                    transport.live?(.failure("busy"))
                }
            }
            clock.advance(10)
            XCTAssertEqual(transport.liveAttachments, mode == "exhausted" ? 4 : 1, mode)
            XCTAssertNil(voice.pausedProfile)
            XCTAssertEqual(transport.livePreparations, 0)
            XCTAssertEqual(transport.revocations, 0)
            voice.enableLive(for: profile)
            XCTAssertEqual(transport.livePreparations, 1)
        }
    }

    func testMissingSessionNeedsExplicitEnableAndLateAttachCannotCompleteIt() throws {
        for event in [SiriRemoteTransportEvent.authorizationCancelled, .failure("no session")] {
            let transport = FakeSiriTransport()
            let clock = TestClock()
            let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
            let profile = RemoteProfiles.siriRemote4
            voice.restoreLive(for: profile) { XCTFail("No session to resume") }
            let stale = try XCTUnwrap(transport.live)
            stale(event)
            clock.advance(180)
            voice.resumeLive(for: profile)
            XCTAssertFalse(voice.enabled)
            XCTAssertFalse(voice.authorizing)
            XCTAssertNil(voice.pausedProfile)
            XCTAssertEqual(transport.livePreparations, 0)
            XCTAssertEqual(transport.opens, 0)
            voice.enableLive(for: profile)
            stale(.ready)
            stale(.failure("stale"))
            XCTAssertTrue(voice.authorizing)
            XCTAssertFalse(voice.enabled)
            transport.live?(.ready)
            XCTAssertTrue(voice.enabled)
            XCTAssertEqual(transport.livePreparations, 1)
        }
    }

    func testLostRestoredSessionCannotResumeOrAutomaticallyAuthorize() throws {
        let profile = RemoteProfiles.siriRemote3
        for resume in [false, true] {
            let transport = FakeSiriTransport()
            let clock = TestClock()
            let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
            var readyCount = 0
            voice.restoreLive(for: profile) { readyCount += 1 }
            let attached = try XCTUnwrap(transport.live)
            attached(.ready)
            if resume { voice.resumeLive(for: profile) }
            XCTAssertEqual(voice.enabled, resume)
            attached(.failure("service stopped"))
            attached(.ready)
            clock.advance(180)
            voice.resumeLive(for: profile)
            XCTAssertEqual(readyCount, 1)
            XCTAssertFalse(voice.enabled)
            XCTAssertFalse(voice.authorizing)
            XCTAssertNil(voice.pausedProfile)
            XCTAssertEqual(transport.livePreparations, 0)
            XCTAssertEqual(transport.opens, 0)
        }
    }

    func testQuitCancelsPendingFirstGrantAndIgnoresLateApproval() throws {
        let transport = FakeSiriTransport()
        let clock = TestClock()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let profile = RemoteProfiles.siriRemote4
        voice.enableLive(for: profile)
        let pending = try XCTUnwrap(transport.live)
        pending(.authorizationSubmitted)
        voice.detachForTermination()
        pending(.ready)
        clock.advance(180)
        voice.resumeLive(for: profile)
        XCTAssertFalse(voice.authorizing)
        XCTAssertFalse(voice.enabled)
        XCTAssertNil(voice.pausedProfile)
        XCTAssertEqual(transport.revocations, 1)
        XCTAssertEqual(transport.detachments, 0)
        XCTAssertEqual(transport.livePreparations, 1)
    }

    func testLeavingDuringAuthorizationCannotPauseOrResumeAnUnconfirmedSession() throws {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let profile = RemoteProfiles.siriRemote4
        var status = SiriMicrophoneStatus.disabled
        voice.onStatus = { status = $0 }
        voice.enableLive(for: profile)
        let oldSession = try XCTUnwrap(transport.live)
        oldSession(.authorizationSubmitted)
        voice.leaveProfile()
        oldSession(.ready)
        XCTAssertNil(voice.pausedProfile)
        XCTAssertEqual(transport.revocations, 1)
        XCTAssertFalse(voice.enabled)
        XCTAssertFalse(voice.authorizing)
        voice.resumeLive(for: profile)
        XCTAssertEqual(status, .disabled)
        XCTAssertFalse(voice.enabled)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.opens, 0)
    }

    func testUnavailableLiveTransportBlocksCaptureUntilReady() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let profile = RemoteProfiles.siriRemote3
        voice.enableLive(for: profile)
        transport.live?(.ready)
        voice.leaveProfile()
        transport.liveValid = false
        voice.resumeLive(for: profile)
        voice.press(profile: profile, source: source(profile), gainDB: 0)
        clock.advance(3 * 60 * 60)
        XCTAssertFalse(voice.enabled)
        XCTAssertFalse(voice.authorizing)
        XCTAssertEqual(voice.pausedProfile, profile)
        XCTAssertEqual(transport.opens, 0)
        transport.liveValid = true
        voice.resumeLive(for: profile)
        XCTAssertTrue(voice.enabled)
        XCTAssertNil(voice.pausedProfile)
        XCTAssertEqual(transport.revocations, 0)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.opens, 0)
    }

    func testInterruptedPausedServiceIsSilentAndOldCallbacksCannotAffectNextSession() throws {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let profile = RemoteProfiles.siriRemote3
        var status = SiriMicrophoneStatus.disabled
        voice.onStatus = { status = $0 }
        voice.onFailure = { XCTFail($0) }
        voice.enableLive(for: profile)
        let oldSession = try XCTUnwrap(transport.live)
        oldSession(.ready)
        voice.leaveProfile()
        oldSession(.failure("interrupted"))
        XCTAssertNil(voice.pausedProfile)
        XCTAssertEqual(transport.revocations, 1)
        voice.resumeLive(for: profile)
        guard case .needsConfirmation = status else { return XCTFail("The live service stopped") }
        XCTAssertEqual(transport.opens, 0)
        voice.enableLive(for: profile)
        oldSession(.ready)
        XCTAssertFalse(voice.enabled)
        transport.live?(.ready)
        oldSession(.failure("obsolete"))
        clock.advance(61)
        XCTAssertTrue(voice.enabled)
        XCTAssertEqual(status, .liveReady)
    }

    func testMalformedCredentialCannotAuthorizeLiveCapture() {
        let credential = SiriDiagnosticGrant()
        XCTAssertNil(credential.message(key: "grant"))
        let malformed = xpc_dictionary_create_empty()
        xpc_dictionary_set_bool(malformed, "grant", true)
        XCTAssertNotEqual(credential.accept(malformed), 0)
        XCTAssertNil(credential.message(key: "grant"))
    }

    func testLiveTransportRejectsPressWithoutAConfirmedSession() {
        let transport = SiriRemoteTransport()
        transport.select(RemoteProfiles.siriRemote4)
        var failures = 0
        transport.open(source: source()) { event in
            guard case .failure = event else { return XCTFail("A press cannot request authorization") }
            failures += 1
        }
        XCTAssertEqual(failures, 1)
    }

    func testLivePreflightReportsRunningAppOnlyForConflictingSettings() throws {
        var settings: [String: Any]? = ["HCIFileTraces": true, "HCISkipAuth": true]
        var running = true
        var cleared = false
        func check() -> SiriServiceRegistration.Conflict? {
            SiriServiceRegistration.liveConflict(read: { settings }, readPersisted: { cleared ? nil : settings },
                                                 sayAllRunning: { running })
        }
        XCTAssertNil(check()?.clearable)
        let warning = try XCTUnwrap(check()).message
        XCTAssertTrue(warning.contains("SayAll"))
        XCTAssertTrue(warning.contains("文件跟踪已开启"))
        XCTAssertTrue(warning.contains("额外鉴权已关闭"))
        running = false
        XCTAssertFalse(try XCTUnwrap(check()).message.contains("SayAll"))
        XCTAssertEqual(check()?.clearable, .init(.both))
        cleared = true
        let stale = try XCTUnwrap(check()).message
        XCTAssertTrue(stale.contains("系统仍保留旧值"))
        XCTAssertFalse(stale.contains("退出"))
        XCTAssertEqual(check()?.clearable, .init(.both, cacheOnly: true))
        settings = nil
        XCTAssertNil(check())
        running = true
        settings = [:]
        XCTAssertNil(check())
        settings = ["HCIFileTraces": false, "HCISkipAuth": false]
        XCTAssertNil(check())
        settings = ["HCIFileTraces": "1"]
        let malformed = try XCTUnwrap(check()).message
        XCTAssertNil(check()?.clearable)
        XCTAssertTrue(malformed.contains("格式"))
        XCTAssertFalse(malformed.contains("SayAll"))
    }

    func testLivePreflightRequiresMatchingSnapshotsBeforeOfferingCleanup() throws {
        let safe = ["HCIFileTraces": false, "HCISkipAuth": false]
        let both = ["HCIFileTraces": true, "HCISkipAuth": true]
        func check(_ cache: [String: Any]?, _ disk: [String: Any]?, running: Bool = false) -> SiriServiceRegistration.Conflict? {
            SiriServiceRegistration.liveConflict(read: { cache }, readPersisted: { disk }, sayAllRunning: { running })
        }

        XCTAssertNil(check(nil, nil))
        XCTAssertNil(check(safe, nil))
        XCTAssertNil(check(nil, safe, running: true))
        XCTAssertTrue(check(safe, ["other": true])?.sourcesDiffer == true)
        XCTAssertEqual(check(both, [:])?.clearable, .init(.both, cacheOnly: true))
        let fileOnly = ["HCIFileTraces": true]
        XCTAssertEqual(check(fileOnly, fileOnly)?.clearable, .init(.fileTracing))
        let authOnly = ["HCISkipAuth": true]
        XCTAssertEqual(check(authOnly, authOnly)?.clearable, .init(.authenticationDisabled))
        let warning = try XCTUnwrap(check(safe, both, running: true))
        XCTAssertTrue(warning.message.contains("SayAll"))
        XCTAssertTrue(warning.message.contains("额外鉴权已关闭"))
        XCTAssertTrue(warning.message.contains("文件跟踪已开启"))
        XCTAssertNil(warning.clearable)
        for result in [check(nil, both), check(safe, both), check(both, safe), check(fileOnly, authOnly),
                       check(fileOnly, ["HCIFileTraces": true, "other": "changed"])] {
            let conflict = try XCTUnwrap(result)
            XCTAssertTrue(conflict.message.contains("不一致"))
            XCTAssertNil(conflict.clearable)
        }
    }

    func testLivePreflightDoesNotTreatMalformedOrUnreadableDiskAsMissing() throws {
        for cache in [["HCIFileTraces": false], ["HCIFileTraces": true]] {
            let malformed = try XCTUnwrap(SiriServiceRegistration.liveConflict(
                read: { cache }, readPersisted: { ["HCISkipAuth": 1] }, sayAllRunning: { true }))
            XCTAssertNil(malformed.clearable)
            XCTAssertTrue(malformed.message.contains("格式"))
            XCTAssertFalse(malformed.message.contains("SayAll"))
            let unreadable = try XCTUnwrap(SiriServiceRegistration.liveConflict(
                read: { cache }, readPersisted: { throw SiriLiveConfiguration.Issue.storage }, sayAllRunning: { false }))
            XCTAssertNil(unreadable.clearable)
            XCTAssertEqual(unreadable.message, SiriLiveConfiguration.Issue.storage.message)
        }
    }

    func testLivePreflightRequiresAgreementOnAlreadyEnabledDiagnostics() throws {
        func check(_ cache: [String: Any]?, _ disk: [String: Any]?) -> SiriServiceRegistration.Conflict? {
            SiriServiceRegistration.liveConflict(read: { cache }, readPersisted: { disk }, sayAllRunning: { true })
        }
        for key in ["StackDebugEnabled", "HCILiveTraces", "RawAudioTrace", "HIDTrace"] {
            let on = [key: true]
            let off = [key: false]
            XCTAssertNil(check(on, on))
            XCTAssertNil(check(off, nil))
            XCTAssertNil(check(nil, off))
            for result in [check(on, nil), check(nil, on), check(on, off), check(off, on)] {
                let conflict = try XCTUnwrap(result, key)
                XCTAssertTrue(conflict.sourcesDiffer, key)
                XCTAssertNil(conflict.clearable, key)
                XCTAssertFalse(conflict.message.contains("SayAll"), key)
            }
        }
    }

    func testClearWaitsForJournalRemovalEvenWhenPreferencesAlreadyMatch() throws {
        let probe = FakeSiriProbe()
        let clock = TestClock()
        var pending = false
        var conflict: SiriServiceRegistration.Conflict? = .init(message: "conflict", clearable: .init(.both))
        let registration = SiriServiceRegistration(client: probe, readState: { .enabled }, inspect: { conflict },
                                                   recoveryPending: { pending }, schedule: clock.schedule)
        registration.clearConflict(for: RemoteProfiles.siriRemote3, confirmed: .init(.both))
        let receive = try XCTUnwrap(probe.callbacks.first)
        receive(.authorizationSubmitted)
        pending = true
        conflict = nil
        receive(.ready)
        clock.advance(2)
        XCTAssertTrue(registration.clearing)
        pending = false
        clock.advance(1)
        XCTAssertFalse(registration.clearing)
        XCTAssertNil(registration.conflict)
        XCTAssertTrue(registration.result.contains("已清除"))
        XCTAssertEqual(probe.clears.count, 1)
    }

    func testClearWaitsForDiskWithoutRepeatingTheRequestOrOverwritingCancellation() throws {
        enum Outcome { case flushed, timedOut, cancelled }
        for outcome in [Outcome.flushed, .timedOut, .cancelled] {
            let probe = FakeSiriProbe()
            let clock = TestClock()
            var conflict: SiriServiceRegistration.Conflict? = .init(message: "conflict", clearable: .init(.both))
            let registration = SiriServiceRegistration(client: probe, readState: { .enabled }, inspect: { conflict },
                                                       recoveryPending: { false }, schedule: clock.schedule)
            registration.clearConflict(for: RemoteProfiles.siriRemote3, confirmed: .init(.both))
            let receive = try XCTUnwrap(probe.callbacks.first)
            receive(.authorizationSubmitted)
            conflict = .init(message: "stale file", sourcesDiffer: true)
            receive(.ready)
            clock.advance(9.5)
            XCTAssertTrue(registration.clearing)
            XCTAssertFalse(registration.canCancelClear)
            switch outcome {
            case .flushed: conflict = nil
            case .cancelled: registration.reset()
            case .timedOut: break
            }
            clock.advance(10)
            XCTAssertFalse(registration.clearing)
            XCTAssertEqual(probe.clears.count, 1)
            switch outcome {
            case .flushed: XCTAssertTrue(registration.result.contains("已清除"))
            case .cancelled: XCTAssertTrue(registration.result.isEmpty)
            case .timedOut: XCTAssertTrue(registration.result.contains("未能确认"))
            }
        }
    }

    func testClearRequiresSameConflictAndEnabledIdleServiceThenRechecks() throws {
        let probe = FakeSiriProbe()
        let clock = TestClock()
        var status = SiriServiceRegistration.State.pending
        var conflict: SiriServiceRegistration.Conflict? = .init(message: "文件跟踪已开启", clearable: .init(.fileTracing))
        var restoring = false
        let registration = SiriServiceRegistration(client: probe, readState: { status }, inspect: { conflict },
                                                   recoveryPending: { restoring }, schedule: clock.schedule)
        let siri = RemoteProfiles.siriRemote3
        func clear() { registration.clearConflict(for: siri, confirmed: .init(.fileTracing)) }
        clear()
        status = .enabled
        registration.clearConflict(for: RemoteProfiles.xiaomiRC001, confirmed: .init(.fileTracing))
        registration.clearConflict(for: siri, confirmed: .init(.both))
        restoring = true
        clear()
        XCTAssertNil(registration.conflict?.clearable)
        XCTAssertTrue(probe.callbacks.isEmpty)
        restoring = false
        clear()
        clear()
        XCTAssertTrue(registration.clearing)
        XCTAssertTrue(registration.canCancelClear)
        XCTAssertEqual(probe.clears, [.init(.fileTracing)])
        XCTAssertEqual(probe.callbacks.count, 1)
        probe.callbacks[0](.authorizationCancelled)
        XCTAssertFalse(registration.clearing)
        XCTAssertEqual(registration.conflict?.clearable, .init(.fileTracing))
        clear()
        probe.callbacks[1](.authorizationSubmitted)
        XCTAssertFalse(registration.canCancelClear)
        clock.advance(10)
        XCTAssertFalse(registration.clearing)
        XCTAssertTrue(registration.result.contains("未收到"))
        clear()
        probe.callbacks[1](.ready)
        XCTAssertTrue(registration.clearing)
        probe.callbacks[2](.ready)
        XCTAssertTrue(registration.result.contains("未能确认"))
        clear()
        conflict = nil
        probe.callbacks[3](.ready)
        XCTAssertNil(registration.conflict)
        XCTAssertTrue(registration.result.contains("已清除"))
        XCTAssertFalse(registration.clearing)
        clear()
        XCTAssertEqual(probe.clears.count, 4)
    }

    func testPendingServiceApprovalIsDistinctFromRegistrationFailure() {
        var status = SiriServiceRegistration.State.absent
        var installs = 0
        var restoring = true
        let control = SiriServiceRegistration(readState: { status }, register: { install in
            if install {
                installs += 1
                if installs == 2 { status = .pending }
                throw NSError(domain: NSPOSIXErrorDomain, code: Int(EPERM))
            }
            status = .absent
        }, recoveryPending: { restoring })
        control.changeRegistration(for: RemoteProfiles.googleG9N9N, install: true)
        control.changeRegistration(for: RemoteProfiles.xiaomiRC001, install: true)
        XCTAssertEqual(installs, 0)
        control.changeRegistration(for: RemoteProfiles.siriRemote3, install: true)
        XCTAssertTrue(control.result.contains("失败"))
        control.changeRegistration(for: RemoteProfiles.siriRemote3, install: true)
        XCTAssertEqual(control.status, .pending)
        XCTAssertEqual(control.result, "")
        status = .enabled
        control.refresh()
        XCTAssertEqual(control.status, .enabled)
        control.changeRegistration(for: RemoteProfiles.siriRemote3, install: false)
        XCTAssertEqual(control.status, .enabled)
        XCTAssertTrue(control.result.contains("尚未恢复"))
        restoring = false
        control.changeRegistration(for: RemoteProfiles.siriRemote3, install: false)
        XCTAssertEqual(control.status, .absent)
    }

    func testServiceRemovalDiscardsPendingConflictCallback() {
        let probe = FakeSiriProbe()
        var status = SiriServiceRegistration.State.enabled
        let clock = TestClock()
        let registration = SiriServiceRegistration(client: probe, readState: { status },
            inspect: { .init(message: "文件跟踪已开启", clearable: .init(.fileTracing)) },
            recoveryPending: { false }, schedule: clock.schedule)
        registration.clearConflict(for: RemoteProfiles.siriRemote3, confirmed: .init(.fileTracing))
        XCTAssertEqual(probe.callbacks.count, 1)
        probe.callbacks.first?(.authorizing)
        clock.advance(112)
        XCTAssertTrue(registration.clearing)
        status = .absent
        registration.refresh()
        probe.callbacks.first?(.ready)
        XCTAssertFalse(registration.clearing)
        XCTAssertEqual(registration.result, "")
        XCTAssertEqual(probe.closes, 1)
    }

    func testLiveFramesRequireBindingAndContinuePastOneMinuteUntilRelease() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        var received = 0
        voice.onSamples = { received += $0.count }
        voice.enableLive(for: RemoteProfiles.siriRemote4)
        transport.live?(.ready)
        voice.press(profile: RemoteProfiles.siriRemote4, source: source(), gainDB: 0)
        let old = transport.receive
        old?(.frame(tone))
        XCTAssertEqual(received, 0)
        old?(.bound(1))
        streamPastOneMinute(clock) { old?(.frame(tone)) }
        let afterMinute = received
        old?(.frame(tone))
        XCTAssertGreaterThan(received, afterMinute)
        let before = received
        voice.release()
        old?(.frame(tone))
        XCTAssertEqual(received, before)
    }

    func testRequiresMatchingPhysicalInterfacesAndAnActiveConnection() {
        let key = source()
        XCTAssertEqual(key.connection(to: source(address: "01-23-45-67-89-AB")) { address in
            XCTAssertEqual(address, "01-23-45-67-89-AB")
            return 0x0123
        }, 0x0123)
        XCTAssertEqual(key.connection(to: source(address: nil)) { _ in 1 }, 1)
        for other in [source(RemoteProfiles.siriRemote2), source(id: "other"), source(address: "01-23-45-67-89-CD"),
                      source(id: nil, address: nil)] {
            XCTAssertNil(key.connection(to: other) { _ in XCTFail("Mismatched remote"); return 1 })
        }
        for bad in [nil, "not an address", "00:00:00:00:00:00", "FF-FF-FF-FF-FF-FF"] {
            let unknown = source(address: bad)
            XCTAssertNil(unknown.connection(to: unknown) { _ in XCTFail("Unidentified device"); return 1 })
        }
        XCTAssertNil(key.connection(to: key) { _ in nil })
        XCTAssertNil(key.connection(to: key) { _ in 0xFFFF })
        XCTAssertNil(key.connection(to: key) { _ in 0x0F00 })
    }

    func testSecondRemoteCannotExtendTheOriginalMicrophonePress() {
        var state = RemoteInputState<Int>()
        let down = XiaomiRemoteParsedEvent(input: .options, isPressed: true)
        let up = XiaomiRemoteParsedEvent(input: .options, isPressed: false)
        XCTAssertEqual(state.update(down, source: 1, exclusive: true), down)
        XCTAssertNil(state.update(down, source: 2, exclusive: true))
        XCTAssertEqual(state.update(up, source: 1, exclusive: true), up)
        XCTAssertNil(state.update(up, source: 2, exclusive: true))
        XCTAssertEqual(state.update(down, source: 2, exclusive: true), down)
        XCTAssertNil(state.update(down, source: 1, exclusive: true))
        XCTAssertEqual(state.remove(2), [.options])
    }

    func testEarlierValidStreamCannotClaimTheConnectionOrInterruptFragments() {
        var parser = SiriRemoteAudioParser(liveConnection: 1)
        for i in UInt16(0)...4 { XCTAssertTrue(parser.receive(packet(i, handle: 2)).isEmpty) }
        for i in UInt16(0)...2 {
            var first = Data(packet(i).prefix(28))
            first[2] = 24
            let tail = packet(i).dropFirst(28)
            XCTAssertTrue(parser.receive(first).isEmpty)
            XCTAssertTrue(parser.receive(packet(i + 5, handle: 2)).isEmpty)
            XCTAssertTrue(parser.receive(Data([2, 0x10, UInt8(tail.count), 0]) + tail).isEmpty)
            let result = parser.receive(Data([1, 0x10, UInt8(tail.count), 0]) + tail)
            XCTAssertEqual(result, i == 2 ? [tone, tone, tone] : [])
        }
    }

    func testRecognizesVoiceOnlyAfterThreeFramesAndIgnoresOtherChannelsAndReplay() {
        for prefix: [UInt8] in [[], [0xFA], [0xA1, 0xFA]] {
            var parser = SiriRemoteAudioParser(liveConnection: 1)
            XCTAssertTrue(parser.receive(packet(0, prefix: prefix)).isEmpty)
            XCTAssertTrue(parser.receive(packet(3, prefix: prefix)).isEmpty)
            XCTAssertTrue(parser.receive(packet(4, prefix: prefix)).isEmpty)
            XCTAssertEqual(parser.receive(packet(5, prefix: prefix)), [tone, tone, tone])
            XCTAssertTrue(parser.receive(packet(6, handle: 2)).isEmpty)
            XCTAssertTrue(parser.receive(packet(5)).isEmpty)
            XCTAssertTrue(parser.receive(packet(4)).isEmpty)
            XCTAssertEqual(parser.receive(packet(6)), [tone])
            var damaged = packet(7)
            damaged[16] = 0xFF
            XCTAssertTrue(parser.receive(damaged).isEmpty)
            for count in 0...130 { XCTAssertTrue(parser.receive(Data(repeating: 0, count: count)).isEmpty) }
        }
    }

    func testDynamicAttributeAndUnpaddedReportsAcrossSequenceWrap() {
        for attribute: UInt8 in [0x35, 0x36, 0x37] {
            var parser = SiriRemoteAudioParser(liveConnection: 1)
            var decoded: [Data] = []
            for number: UInt16 in [65534, 65535, 0, 1] {
                var data = Data(packet(number).prefix(16 + tone.count))
                data[2] = UInt8(data.count - 4)
                data[4] = UInt8(data.count - 8)
                data[9] = attribute
                decoded += parser.receive(data)
            }
            XCTAssertEqual(decoded, [tone, tone, tone, tone])
            XCTAssertTrue(parser.receive(packet(2)).isEmpty, "Ignore a different attribute on the same connection")
        }
    }

    func testReassemblesFragmentedInputAndValidatesPacketDirection() {
        var parser = SiriRemoteAudioParser(liveConnection: 1)
        for i in UInt16(0)...2 {
            var first = Data(packet(i).prefix(28))
            first[2] = 24
            let tail = packet(i).dropFirst(28)
            XCTAssertTrue(parser.receive(Data([3]) + first).isEmpty)
            let part = Data([1, 0x10, UInt8(tail.count), 0]) + tail
            XCTAssertEqual(parser.receive(Data([3]) + part).count, i == 2 ? 3 : 0)
        }
        let data = packet(3)
        let header = Data([0, 0, 0, UInt8(data.count + 9)]) + Data(repeating: 0, count: 8)
        XCTAssertTrue(parser.receive(header + [2] + data).isEmpty)
        XCTAssertEqual(parser.receive(header + [3] + data), [tone])
    }

    func testOnlySiriProfilesCanRequestAuthorizationAndPressMustMatchSelection() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        var statuses: [String] = []
        var failures = 0
        voice.onStatus = { statuses.append($0.detail) }
        voice.onFailure = { _ in failures += 1 }
        for other in [RemoteProfiles.xiaomiRC001, RemoteProfiles.xiaomiRC003, RemoteProfiles.googleG9N9N] {
            voice.enableLive(for: other)
            voice.press(profile: other, source: nil, gainDB: 0)
        }
        clock.advance(120)
        XCTAssertEqual(transport.opens, 0)
        XCTAssertEqual(failures, 0)
        XCTAssertTrue(statuses.isEmpty)
        let remotes = [RemoteProfiles.siriRemote2, RemoteProfiles.siriRemote3, RemoteProfiles.siriRemote4]
        for remote in remotes {
            voice.enableLive(for: remote)
            XCTAssertNil(transport.source)
            transport.live?(.ready)
            XCTAssertTrue(voice.enabled)
            for other in remotes where remote != other {
                voice.press(profile: other, source: source(other), gainDB: 0)
                XCTAssertNil(transport.receive)
            }
            voice.disable()
        }
        XCTAssertEqual(transport.opens, 0)
        XCTAssertEqual(transport.livePreparations, remotes.count)
        XCTAssertEqual(transport.revocations, remotes.count)
    }

    func testConnectionCardDistinguishesBlockedAuthorizationFromDisabled() {
        let suite = "RcHarness.SiriStatus." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.selectRemoteProfile(RemoteProfiles.siriRemote3.id)
        model.setConnected(true)
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        voice.onStatus = model.setSiriMicrophoneStatus
        XCTAssertEqual(model.siriMicrophoneStatus.title, "未启用")
        XCTAssertEqual(model.siriMicrophoneIssue(defaultInputUID: nil), "请在「连接与语音」的「Siri 键」下启用遥控器麦克风。")
        voice.enableLive(for: model.remoteProfile)
        XCTAssertEqual(model.siriMicrophoneStatus.title, "检查中")
        transport.live?(.authorizing)
        XCTAssertEqual(model.siriMicrophoneStatus.title, "等待管理员验证")
        transport.live?(.authorizationSubmitted)
        XCTAssertEqual(model.siriMicrophoneStatus.title, "等待蓝牙服务确认")
        transport.live?(.authorizationRepeated)
        clock.advance(5)
        XCTAssertEqual(model.siriMicrophoneStatus.title, "蓝牙授权未通过")
        XCTAssertTrue(model.voiceStatus.contains("拒绝了本次实时诊断授权"))
        XCTAssertEqual(model.siriMicrophoneIssue(defaultInputUID: nil), model.voiceStatus)
        model.performNoticeRecovery(.siriMicrophone)
        XCTAssertEqual(model.page, .connection)
        XCTAssertEqual(model.noticeNavigationRequest?.action, .connection)
        XCTAssertFalse(model.voiceReady)
        XCTAssertFalse(model.siriMicrophoneAuthorizing)
        XCTAssertFalse(model.setupReadiness.remote)
        voice.enableLive(for: model.remoteProfile)
        transport.live?(.ready)
        XCTAssertTrue(model.voiceReady)
        XCTAssertEqual(model.siriMicrophoneStatus.title, "实时诊断已启用")
        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        model.setVoice(status: "Chromecast", ready: true, battery: nil)
        voice.disable()
        XCTAssertTrue(model.voiceReady)
        XCTAssertEqual(model.voiceStatus, "Chromecast")
        XCTAssertEqual(model.siriMicrophoneStatus.title, "未启用")
    }

    func testLiveRejectionRevokesPromptlyAndLateAcknowledgementCannotReopen() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        var failures: [String] = []
        voice.onFailure = { failures.append($0) }
        voice.enableLive(for: RemoteProfiles.siriRemote3)
        let first = transport.live
        first?(.authorizationSubmitted)
        first?(.authorizationRepeated)
        clock.advance(1)
        first?(.authorizationRepeated)
        clock.advance(0.3)
        XCTAssertEqual(transport.revocations, 1)
        XCTAssertEqual(failures.count, 1)
        first?(.ready)
        XCTAssertFalse(voice.enabled)
        voice.enableLive(for: RemoteProfiles.siriRemote3)
        transport.live?(.authorizationSubmitted)
        transport.live?(.authorizationRepeated)
        clock.advance(0.5)
        transport.live?(.ready)
        clock.advance(16)
        XCTAssertTrue(voice.enabled)
        XCTAssertEqual(failures.count, 1)
    }

    func testRepeatedChallengeUsesFifteenSecondsFromSubmissionWithoutExtendingDeadline() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        var failures: [String] = []
        voice.onFailure = { failures.append($0) }
        voice.onStream = { _ in XCTFail("Authorization must not start audio") }
        voice.enableLive(for: RemoteProfiles.siriRemote3)
        let deliver = transport.live
        deliver?(.authorizing)
        clock.advance(179)
        XCTAssertTrue(voice.authorizing)
        deliver?(.authorizationSubmitted)
        clock.advance(14)
        deliver?(.authorizationRepeated)
        voice.enableLive(for: RemoteProfiles.siriRemote3)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertFalse(voice.enabled)
        XCTAssertTrue(failures.isEmpty)
        clock.advance(1)
        XCTAssertFalse(voice.authorizing)
        XCTAssertEqual(transport.revocations, 1)
        XCTAssertNil(transport.receive)
        XCTAssertEqual(failures, ["管理员验证已通过，蓝牙诊断服务仍要求授权。"])
        deliver?(.ready)
        clock.advance(120)
        XCTAssertFalse(voice.enabled)
        XCTAssertEqual(failures.count, 1)
    }

    func testLateConfirmationWithinDeadlineSucceedsWithoutOpeningMicrophone() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        voice.onFailure = { XCTFail($0) }
        voice.onStream = { _ in XCTFail("Unexpected audio") }
        voice.enableLive(for: RemoteProfiles.siriRemote3)
        transport.live?(.authorizing)
        transport.live?(.authorizationSubmitted)
        transport.live?(.authorizationRepeated)
        clock.advance(1.1)
        XCTAssertFalse(voice.enabled)
        transport.live?(.ready)
        clock.advance(120)
        XCTAssertTrue(voice.enabled)
        XCTAssertFalse(voice.authorizing)
        XCTAssertNil(transport.receive)
        XCTAssertNil(transport.source)
        XCTAssertEqual(transport.revocations, 0)
    }

    func testCancelReleasesSubmittedRightsAndOldCallbacksCannotCompleteNewRequest() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        voice.onFailure = { XCTFail($0) }
        voice.enableLive(for: RemoteProfiles.siriRemote2)
        let stale = transport.live
        stale?(.authorizing)
        stale?(.authorizationSubmitted)
        voice.cancel()
        XCTAssertEqual(transport.revocations, 1)
        voice.enableLive(for: RemoteProfiles.siriRemote4)
        transport.live?(.authorizing)
        stale?(.ready)
        stale?(.failure("stale"))
        clock.advance(6)
        XCTAssertTrue(voice.authorizing)
        transport.live?(.authorizationCancelled)
        clock.advance(120)
        XCTAssertEqual(transport.revocations, 2)
        XCTAssertFalse(voice.enabled)
        XCTAssertFalse(voice.authorizing)
    }

    func testPromptTimeoutAndUnconfirmedSubmissionHaveDifferentMessages() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        var failures: [String] = []
        voice.onFailure = { failures.append($0) }
        voice.enableLive(for: RemoteProfiles.siriRemote3)
        transport.live?(.authorizing)
        clock.advance(180)
        XCTAssertEqual(failures.last, "等待管理员验证超时，请重新启用。")
        voice.enableLive(for: RemoteProfiles.siriRemote3)
        transport.live?(.authorizing)
        transport.live?(.authorizationSubmitted)
        clock.advance(15)
        XCTAssertEqual(failures.last, "管理员验证已通过，蓝牙诊断服务未确认授权。")
        XCTAssertEqual(failures.count, 2)
        XCTAssertEqual(transport.revocations, 2)
    }

    func testAdministratorResponseAfter102SecondsStillNeedsDaemonConfirmation() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        var failures: [String] = []
        voice.onFailure = { failures.append($0) }
        voice.enableLive(for: RemoteProfiles.siriRemote3)
        transport.live?(.authorizing)
        clock.advance(102.2)
        XCTAssertTrue(voice.authorizing)
        XCTAssertFalse(voice.enabled)
        transport.live?(.authorizationSubmitted)
        clock.advance(14.9)
        XCTAssertFalse(voice.enabled)
        transport.live?(.ready)
        clock.advance(180)
        XCTAssertTrue(voice.enabled)
        XCTAssertTrue(failures.isEmpty)
    }

    func testPressDoesNotReopenPromptOrExtendFirstAudioDeadline() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let remote = RemoteProfiles.siriRemote3
        var failures: [String] = []
        voice.onFailure = { failures.append($0) }
        voice.onStream = { _ in XCTFail("Unconfirmed press") }
        voice.enableLive(for: remote)
        transport.live?(.ready)
        voice.press(profile: remote, source: source(remote), gainDB: 0)
        transport.receive?(.authorizationSubmitted)
        clock.advance(1.9)
        transport.receive?(.authorizationRepeated)
        XCTAssertFalse(voice.authorizing)
        clock.advance(0.1)
        XCTAssertTrue(voice.enabled)
        XCTAssertEqual(transport.revocations, 0)
        XCTAssertEqual(failures.count, 1)
        XCTAssertTrue(failures.first?.contains("没有收到遥控器音频") == true)
        XCTAssertEqual(transport.opens, 1)
        XCTAssertEqual(transport.livePreparations, 1)
    }

    func testAuthorizationDoesNotStartAudioAndReleaseDiscardsLatePackets() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        let remote = RemoteProfiles.siriRemote4
        var samples: [Int16] = []
        var events: [RemoteVoiceStreamEvent] = []
        voice.onStream = { events.append($0) }
        voice.onSamples = { samples += $0 }
        voice.press(profile: remote, source: source(remote), gainDB: 0)
        XCTAssertNil(transport.receive)
        voice.enableLive(for: remote)
        XCTAssertNil(transport.source)
        transport.live?(.ready)
        XCTAssertTrue(voice.enabled)
        XCTAssertNil(transport.receive)
        voice.press(profile: remote, source: source(remote), gainDB: 0)
        let deliver = transport.receive
        XCTAssertEqual(transport.source, source(remote))
        deliver?(.ready)
        for i in UInt16(0)...4 { deliver?(.packet(packet(i))) }
        deliver?(.bound(1))
        for i in UInt16(0)...4 { deliver?(.packet(packet(i, handle: 2))) }
        XCTAssertTrue(events.isEmpty)
        XCTAssertTrue(samples.isEmpty)
        for _ in 0...4 { deliver?(.frame(tone)) }
        XCTAssertEqual(events.count, 1)
        XCTAssertTrue((1440...1600).contains(samples.count))
        XCTAssertTrue(samples.contains { $0 != 0 })
        voice.release()
        XCTAssertEqual(events.count, 2)
        let count = samples.count
        deliver?(.frame(tone))
        clock.advance(75)
        XCTAssertEqual(samples.count, count)
        XCTAssertNil(transport.receive)
        XCTAssertTrue(voice.enabled)
    }

    func testMissingSourceWrongGenerationAndChangedConnectionCannotStartAudio() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        var failures = 0
        voice.onFailure = { _ in failures += 1 }
        voice.onStream = { _ in XCTFail("Unverified source") }
        voice.enableLive(for: RemoteProfiles.siriRemote4)
        transport.live?(.ready)
        voice.press(profile: RemoteProfiles.siriRemote4, source: nil, gainDB: 0)
        voice.press(profile: RemoteProfiles.siriRemote4, source: source(RemoteProfiles.siriRemote3), gainDB: 0)
        XCTAssertNil(transport.receive)
        voice.press(profile: RemoteProfiles.siriRemote4, source: source(), gainDB: 0)
        let deliver = transport.receive
        deliver?(.bound(1))
        deliver?(.bound(2))
        deliver?(.frame(tone))
        XCTAssertNil(transport.receive)
        XCTAssertEqual(failures, 3)
        XCTAssertTrue(voice.enabled)
        XCTAssertEqual(transport.revocations, 0)
    }

    func testTransportAndDecodeFailuresCancelOnlyTheCurrentPress() throws {
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: TestClock().schedule)
        let profile = RemoteProfiles.siriRemote3
        var events: [RemoteVoiceStreamEvent] = []
        var failures = 0
        voice.onStream = { events.append($0) }
        voice.onFailure = { _ in failures += 1 }
        voice.enableLive(for: profile)
        transport.live?(.ready)
        for error in [SiriRemoteTransportEvent.failure("disconnected"), .frame(Data())] {
            voice.press(profile: profile, source: source(profile), gainDB: 0)
            let receive = try XCTUnwrap(transport.receive)
            receive(.bound(1))
            receive(.frame(tone))
            receive(error)
            receive(.frame(tone))
            XCTAssertNil(transport.receive)
            XCTAssertTrue(voice.enabled)
        }
        XCTAssertEqual(failures, 2)
        XCTAssertEqual(events, [.started, .cancelled, .started, .cancelled])
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.revocations, 0)
    }

    func testCancelledOutputRejectsAllRemainingFramesFromThePress() throws {
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: TestClock().schedule)
        let remote = RemoteProfiles.siriRemote4
        var events: [RemoteVoiceStreamEvent] = []
        voice.onStream = { [weak voice] event in
            events.append(event)
            if case .started = event { voice?.cancel() }
        }
        voice.onSamples = { _ in XCTFail("Output rejected this press") }
        voice.enableLive(for: remote)
        transport.live?(.ready)
        voice.press(profile: remote, source: source(remote), gainDB: 0)
        let current = try XCTUnwrap(transport.receive)
        current(.bound(1))
        for _ in 1...3 { current(.frame(tone)) }
        XCTAssertEqual(events, [.started, .cancelled])
        XCTAssertNil(transport.receive)
        XCTAssertTrue(voice.enabled)
    }

    func testLostStreamCancelsTheTargetAndReleasesTheTransport() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        var cancelled = 0
        voice.onStream = { event in if case .cancelled = event { cancelled += 1 } }
        voice.enableLive(for: RemoteProfiles.siriRemote3)
        transport.live?(.ready)
        voice.press(profile: RemoteProfiles.siriRemote3, source: source(RemoteProfiles.siriRemote3), gainDB: 0)
        transport.receive?(.bound(1))
        streamPastOneMinute(clock) { transport.receive?(.frame(tone)) }
        clock.advance(0.99)
        XCTAssertNotNil(transport.receive)
        XCTAssertEqual(cancelled, 0)
        clock.advance(0.01)
        XCTAssertNil(transport.receive)
        XCTAssertEqual(cancelled, 1)
        voice.release()
        XCTAssertEqual(cancelled, 1)
        XCTAssertTrue(voice.enabled)
        XCTAssertEqual(transport.revocations, 0)
    }

    func testTimeoutCancellationAndDeniedAuthorizationNeverFallBackToHostAudio() {
        let clock = TestClock()
        let transport = FakeSiriTransport()
        let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
        var failures = 0
        voice.onFailure = { _ in failures += 1 }
        voice.onStream = { _ in XCTFail("No audio should reach the voice session") }
        voice.enableLive(for: RemoteProfiles.siriRemote2)
        transport.live?(.failure("denied"))
        XCTAssertFalse(voice.enabled)
        voice.enableLive(for: RemoteProfiles.siriRemote2)
        transport.live?(.ready)
        voice.press(profile: RemoteProfiles.siriRemote2, source: source(RemoteProfiles.siriRemote2), gainDB: 0)
        transport.receive?(.bound(1))
        clock.advance(2.1)
        XCTAssertTrue(voice.enabled)
        XCTAssertNil(transport.receive)
        XCTAssertEqual(failures, 2)
        voice.disable()
        voice.enableLive(for: RemoteProfiles.siriRemote3)
        transport.live?(.ready)
        voice.press(profile: RemoteProfiles.siriRemote3, source: source(RemoteProfiles.siriRemote3), gainDB: 0)
        let delayed = transport.receive
        voice.disable()
        delayed?(.bound(1))
        delayed?(.frame(tone))
        clock.advance(120)
        XCTAssertFalse(voice.enabled)
        XCTAssertEqual(failures, 2)
    }
}

@MainActor
final class FakeSiriTransport: SiriRemoteAudioTransport {
    var confirmStop: ((@escaping (SiriStopResult) -> Void) -> Void)?
    func stopLive(completion: @escaping (SiriStopResult) -> Void) {
        revoke()
        if let confirmStop { confirmStop(completion) }
        else { completion(stopAccepted ? .confirmed : .deviceUnconfirmed) }
    }
    var awaitingLiveControl = false
    var liveValid = true
    var devices: [SiriRemoteSource]?
    var stopAccepted = true
    private(set) var livePreparations = 0
    private(set) var liveAttachments = 0
    private(set) var detachments = 0
    private(set) var opens = 0
    private(set) var revocations = 0
    var source: SiriRemoteSource?
    var receive: ((SiriRemoteTransportEvent) -> Void)?
    var live: ((SiriRemoteTransportEvent) -> Void)?
    var canResumeLive: Bool { liveValid }
    func prepareLive(receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        livePreparations += 1
        live = receive
    }
    func attachExisting(receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        liveAttachments += 1
        live = receive
    }
    func detach() {
        detachments += 1
        live = nil
        close()
    }
    private(set) var selected: RemoteProfile?
    func select(_ profile: RemoteProfile) { selected = profile }
    func open(source: SiriRemoteSource, receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        if let devices {
            guard let product = selected?.productID,
                  source.liveControl(for: product, in: devices, source: { $0 }) != nil else {
                receive(.failure("No matching microphone interface"))
                return
            }
        }
        opens += 1
        self.source = source
        self.receive = receive
    }
    @discardableResult func close() -> Bool { receive = nil; return stopAccepted }
    func revoke() { revocations += 1; close() }
}

@MainActor
private final class FakeSiriProbe: SiriServiceChecking {
    var callbacks: [(SiriRemoteTransportEvent) -> Void] = []
    var clears: [SiriDiagnosticConflict] = []
    var closes = 0
    func clearConflict(product: Int, conflict: SiriDiagnosticConflict, receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        clears.append(conflict)
        callbacks.append(receive)
    }
    func revoke() { closes += 1 }
}
