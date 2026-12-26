import XCTest
@preconcurrency import XPC
import SiriRemoteSupport
@testable import RcHarness

@MainActor
final class SiriSessionOwnerTests: XCTestCase {
    private let fourth = SiriRemoteSource(productID: RemoteProfiles.siriRemote4.productID!,
                                          physicalID: "fourth", address: "01:23:45:67:89:AB")
    private let third = SiriRemoteSource(productID: RemoteProfiles.siriRemote3.productID!,
                                         physicalID: "third", address: "01:23:45:67:89:CD")
    private let audio = Data([0xB8, 0x01])

    private func press(_ token: UUID, _ source: SiriRemoteSource) -> SiriSessionCommand {
        .press(token, source.productID, source.physicalID, source.address)
    }

    private func activate(_ transport: FakeSiriTransport, launcher: UUID) -> SiriSessionOwner {
        let owner = SiriSessionOwner(transport: transport)
        transport.devices = [fourth]
        XCTAssertTrue(owner.accept(.activate(fourth.productID), from: launcher, isLauncher: true))
        transport.live?(.ready)
        XCTAssertTrue(owner.accept(.retainSession, from: launcher, isLauncher: true))
        return owner
    }

    func testRelaunchReusesOnlyTheLinkAndNeedsANewPressFromTheNewClient() throws {
        let launcher = UUID(), next = UUID(), token = UUID()
        let transport = FakeSiriTransport()
        let owner = activate(transport, launcher: launcher)
        var events: [SiriSessionEvent] = []
        owner.send = { id, event in
            XCTAssertEqual(id, next)
            events.append(event)
        }
        XCTAssertTrue(owner.accept(press(token, fourth), from: launcher, isLauncher: true))
        let oldPress = try XCTUnwrap(transport.receive)
        owner.disconnect(launcher)
        XCTAssertNil(owner.client)
        XCTAssertNil(transport.receive)
        oldPress(.frame(audio))
        transport.live?(.packet(audio))
        transport.live?(.frame(audio))
        XCTAssertTrue(events.isEmpty)
        XCTAssertEqual(transport.revocations, 0)

        transport.devices = [third]
        XCTAssertTrue(owner.accept(.attach, from: next, isLauncher: false))
        XCTAssertEqual(events, [.ready])
        XCTAssertNil(transport.receive)
        XCTAssertEqual(transport.opens, 1)
        // Reusing the token here verifies the client check independently.
        XCTAssertTrue(owner.accept(press(token, third), from: next, isLauncher: false))
        XCTAssertEqual(transport.selected, RemoteProfiles.siriRemote3)
        XCTAssertEqual(transport.source, third)
        owner.disconnect(launcher)
        XCTAssertEqual(owner.client, next)
        XCTAssertFalse(owner.accept(.release(token), from: launcher, isLauncher: true))
        XCTAssertFalse(owner.accept(.stop, from: launcher, isLauncher: true))
        oldPress(.bound(1))
        oldPress(.frame(audio))
        oldPress(.failure("stale"))
        let newPress = try XCTUnwrap(transport.receive)
        newPress(.bound(2))
        newPress(.frame(audio))
        XCTAssertEqual(events, [.ready, .bound(token, 2), .frame(token, audio)])
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.opens, 2)
        XCTAssertTrue(owner.accept(.stop, from: next, isLauncher: false))
        newPress(.frame(audio))
        owner.disconnect(next)
        owner.stop()
        XCTAssertNil(transport.receive)
        XCTAssertEqual(events.count, 3)
        XCTAssertEqual(transport.revocations, 1)
        XCTAssertFalse(owner.accept(.attach, from: UUID(), isLauncher: false))
    }

    func testUnconfirmedHIDReleaseWarnsClientWithoutEndingDiagnostics() {
        let launcher = UUID(), token = UUID()
        let transport = FakeSiriTransport()
        let owner = activate(transport, launcher: launcher)
        var events: [SiriSessionEvent] = []
        owner.send = { _, event in events.append(event) }
        XCTAssertTrue(owner.accept(press(token, fourth), from: launcher, isLauncher: true))
        transport.stopAccepted = false
        XCTAssertTrue(owner.accept(.release(token), from: launcher, isLauncher: true))
        XCTAssertEqual(events, [.stopUnconfirmed])
        owner.disconnect(launcher)
        XCTAssertTrue(owner.accept(.attach, from: UUID(), isLauncher: false))
        XCTAssertEqual(events, [.stopUnconfirmed, .ready, .stopUnconfirmed])
        XCTAssertEqual(transport.revocations, 0)
    }

    func testFailedHIDStopSurvivesAnUnexpectedDisconnectOrServiceInterruption() {
        for disconnect in [false, true] {
            let launcher = UUID()
            let transport = FakeSiriTransport()
            let owner = activate(transport, launcher: launcher)
            var events: [SiriSessionEvent] = []
            owner.send = { _, event in events.append(event) }
            XCTAssertTrue(owner.accept(press(UUID(), fourth), from: launcher, isLauncher: true))
            transport.stopAccepted = false
            if disconnect {
                owner.disconnect(launcher)
                XCTAssertTrue(events.isEmpty)
                XCTAssertTrue(owner.accept(.attach, from: UUID(), isLauncher: false))
                XCTAssertEqual(events, [.ready, .stopUnconfirmed])
            } else {
                transport.live?(.failure("interrupted"))
                XCTAssertEqual(events, [.failed("interrupted\n" + SiriStopResult.unconfirmedDeviceMessage)])
                XCTAssertEqual(transport.revocations, 1)
            }
            XCTAssertNil(transport.receive)
        }
    }

    func testExplicitStopConfirmsTheDeviceBeforeClosingTheReplyChannel() {
        for releaseFirst in [false, true] {
            for stopped in [false, true] {
                let launcher = UUID(), token = UUID()
                let transport = FakeSiriTransport()
                let owner = activate(transport, launcher: launcher)
                transport.stopAccepted = stopped
                XCTAssertTrue(owner.accept(press(token, fourth), from: launcher, isLauncher: true))
                if releaseFirst { XCTAssertTrue(owner.accept(.release(token), from: launcher, isLauncher: true)) }
                var received: [Bool] = []
                var ended = false
                owner.onStop = {
                    XCTAssertEqual(received, [stopped])
                    ended = true
                }
                XCTAssertFalse(owner.accept(.stop, from: UUID(), isLauncher: false, stopReply: { _ in XCTFail() }))
                XCTAssertTrue(owner.accept(.stop, from: launcher, isLauncher: true, stopReply: {
                    XCTAssertNil(transport.receive)
                    XCTAssertEqual(transport.revocations, 1)
                    received.append($0)
                }))
                XCTAssertTrue(ended)
                XCTAssertEqual(received, [stopped])
            }
        }
    }

    func testStopReplySurvivesXPCPeerShutdown() async throws {
        // Only an anonymous in-process endpoint. Never connect to the system service.
        let listener = xpc_connection_create(nil, .main)
        xpc_connection_set_event_handler(listener) { peer in
            guard xpc_get_type(peer) == XPC_TYPE_CONNECTION else { return }
            xpc_connection_set_target_queue(peer, .main)
            xpc_connection_set_event_handler(peer) { message in
                guard SiriMicrophoneIPC.decode(message, as: SiriSessionCommand.self) == .stop,
                      let reply = xpc_dictionary_create_reply(message) else { return }
                SiriStopConfirmation.encode(false, in: reply)
                xpc_connection_send_message(peer, reply)
                xpc_connection_send_barrier(peer) { xpc_connection_cancel(peer) }
            }
            xpc_connection_activate(peer)
        }
        xpc_connection_activate(listener)
        let peer = xpc_connection_create_from_endpoint(xpc_endpoint_create(listener))
        let invalidated = expectation(description: "Client received connection invalidation")
        // Match SiriSessionClient. Older SDKs infer MainActor isolation for this handler.
        xpc_connection_set_target_queue(peer, .main)
        xpc_connection_set_event_handler(peer) { event in
            guard event === XPC_ERROR_CONNECTION_INVALID else { return }
            XCTAssertTrue(Thread.isMainThread)
            invalidated.fulfill()
        }
        xpc_connection_activate(peer)
        defer {
            xpc_connection_cancel(peer)
            xpc_connection_cancel(listener)
        }
        let clock = TestClock()
        let completed = expectation(description: "Stop reply received before invalidation")
        let message = try XCTUnwrap(SiriMicrophoneIPC.encode(SiriSessionCommand.stop))
        SiriStopConfirmation.request(message, from: peer, schedule: clock.schedule) { result in
            XCTAssertEqual(result, .deviceUnconfirmed)
            completed.fulfill()
        }
        await fulfillment(of: [completed, invalidated], timeout: 2)
        clock.advance(3)
    }

    func testStopConfirmationIsOneShotAndRejectsMissingOrMalformedReplies() {
        for result in [SiriStopResult.confirmed, .deviceUnconfirmed, .sessionUnconfirmed] {
            let clock = TestClock()
            var outcomes: [SiriStopResult] = []
            let confirmation = SiriStopConfirmation(schedule: clock.schedule) { outcomes.append($0) }
            let message = xpc_dictionary_create_empty()
            if result != .sessionUnconfirmed { SiriStopConfirmation.encode(result == .confirmed, in: message) }
            confirmation.receive(message)
            XCTAssertEqual(outcomes, [result])
            confirmation.receive(message)
            clock.advance(3)
            XCTAssertEqual(outcomes, [result])
        }
        let clock = TestClock()
        var outcomes: [SiriStopResult] = []
        let confirmation = SiriStopConfirmation(schedule: clock.schedule) { outcomes.append($0) }
        clock.advance(2)
        let late = xpc_dictionary_create_empty()
        SiriStopConfirmation.encode(true, in: late)
        confirmation.receive(late)
        XCTAssertEqual(outcomes, [.sessionUnconfirmed])
    }

    func testManualDisableReportsFailedStopButIgnoresAReplyFromAnOlderSession() throws {
        for restarted in [true, false] {
            let clock = TestClock()
            let transport = FakeSiriTransport()
            var reply: ((SiriStopResult) -> Void)?
            transport.confirmStop = { reply = $0 }
            let voice = SiriRemoteVoiceController(transport: transport, schedule: clock.schedule)
            var messages: [String] = []
            voice.onFailure = { messages.append($0) }
            voice.enableLive(for: RemoteProfiles.siriRemote4)
            transport.live?(.ready)
            voice.press(profile: RemoteProfiles.siriRemote4, source: fourth, gainDB: 0)
            voice.disable()
            XCTAssertFalse(voice.enabled)
            XCTAssertNil(transport.receive)
            if restarted {
                voice.enableLive(for: RemoteProfiles.siriRemote4)
                transport.live?(.ready)
            }
            try XCTUnwrap(reply)(.deviceUnconfirmed)
            XCTAssertEqual(voice.enabled, restarted)
            XCTAssertEqual(messages.count, restarted ? 0 : 1)
            if !restarted { XCTAssertTrue(messages[0].contains("未能确认停止收音")) }
        }
    }

    func testOpeningOrUnacknowledgedLinkDoesNotSurviveDisconnect() throws {
        for ready in [false, true] {
            let launcher = UUID(), other = UUID()
            let transport = FakeSiriTransport()
            let owner = SiriSessionOwner(transport: transport)
            var events: [SiriSessionEvent] = []
            owner.send = { id, event in
                XCTAssertEqual(id, launcher)
                events.append(event)
            }
            let activate = SiriSessionCommand.activate(fourth.productID)
            XCTAssertFalse(owner.accept(activate, from: other, isLauncher: false))
            XCTAssertFalse(owner.accept(.activate(-1), from: launcher, isLauncher: true))
            XCTAssertTrue(owner.accept(activate, from: launcher, isLauncher: true))
            let live = try XCTUnwrap(transport.live)
            XCTAssertFalse(owner.accept(.retainSession, from: launcher, isLauncher: true))
            live(.authorizing)
            live(.authorizationSubmitted)
            if ready { live(.ready) }
            live(.packet(audio))
            live(.frame(audio))
            XCTAssertFalse(owner.accept(.retainSession, from: other, isLauncher: false))
            XCTAssertFalse(owner.accept(.attach, from: other, isLauncher: false))
            XCTAssertFalse(owner.accept(press(UUID(), fourth), from: launcher, isLauncher: true))
            owner.disconnect(launcher)
            live(.ready)
            XCTAssertFalse(owner.accept(.retainSession, from: launcher, isLauncher: true))
            XCTAssertFalse(owner.accept(.attach, from: other, isLauncher: false))
            XCTAssertEqual(events, ready ? [.authorizing, .submitted, .ready] : [.authorizing, .submitted])
            XCTAssertEqual(transport.opens, 0)
            XCTAssertEqual(transport.livePreparations, 1)
            XCTAssertEqual(transport.revocations, 1)
        }
    }

    func testUnusableOwnerCannotBlockReactivationAfterAppReplacement() {
        let launcher = UUID(), next = UUID()
        let transport = FakeSiriTransport()
        let owner = activate(transport, launcher: launcher)
        var stops = 0
        owner.onStop = { stops += 1 }
        transport.liveValid = false
        // A second GUI cannot tear down a session still held by the first.
        XCTAssertFalse(owner.accept(.attach, from: next, isLauncher: false))
        XCTAssertEqual(stops, 0)
        owner.disconnect(launcher)
        for _ in 0..<4 {
            XCTAssertFalse(owner.accept(.attach, from: next, isLauncher: false))
        }
        XCTAssertEqual(stops, 1)
        XCTAssertEqual(transport.revocations, 1)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.opens, 0)
    }

    func testOnlyCurrentClientCanEndAnInvalidSessionAtPressTime() {
        let launcher = UUID()
        let transport = FakeSiriTransport()
        let owner = activate(transport, launcher: launcher)
        transport.liveValid = false
        XCTAssertFalse(owner.accept(press(UUID(), fourth), from: UUID(), isLauncher: false))
        XCTAssertEqual(transport.revocations, 0)
        var events: [SiriSessionEvent] = []
        owner.send = { _, event in events.append(event) }
        XCTAssertTrue(owner.accept(press(UUID(), fourth), from: launcher, isLauncher: true))
        guard case .failed = events.first else { return XCTFail("Missing end-of-session event") }
        XCTAssertEqual(transport.revocations, 1)
        XCTAssertEqual(transport.opens, 0)
        XCTAssertNil(owner.client)
    }

    func testInterruptionStopsExactlyOnceWithOrWithoutAClient() throws {
        for attached in [true, false] {
            let launcher = UUID()
            let transport = FakeSiriTransport()
            let owner = activate(transport, launcher: launcher)
            var stops = 0
            var events: [SiriSessionEvent] = []
            owner.onStop = { stops += 1 }
            owner.send = { _, event in events.append(event) }
            if attached {
                XCTAssertTrue(owner.accept(press(UUID(), fourth), from: launcher, isLauncher: true))
            } else {
                owner.disconnect(launcher)
                transport.liveValid = false
                XCTAssertFalse(owner.accept(.attach, from: UUID(), isLauncher: false))
            }
            let live = try XCTUnwrap(transport.live)
            live(.failure("interrupted"))
            XCTAssertNil(owner.client)
            XCTAssertNil(transport.receive)
            XCTAssertEqual(stops, 1)
            live(.failure("stale"))
            live(.ready)
            owner.stop()
            transport.liveValid = true
            XCTAssertFalse(owner.accept(.attach, from: UUID(), isLauncher: false))
            XCTAssertEqual(events, attached ? [.failed("interrupted")] : [])
            XCTAssertEqual(stops, 1)
            XCTAssertEqual(transport.revocations, 1)
        }
    }

    func testSameGenerationReplacementUsesOnlyTheCurrentPressAndMatchingSource() throws {
        let launcher = UUID(), other = UUID(), first = UUID(), second = UUID()
        let transport = FakeSiriTransport()
        let owner = activate(transport, launcher: launcher)
        let added = SiriRemoteSource(productID: fourth.productID, physicalID: "added", address: "01:23:45:67:89:EF")
        transport.devices = [fourth, added]
        transport.awaitingLiveControl = true
        var events: [SiriSessionEvent] = []
        owner.send = { _, event in events.append(event) }
        XCTAssertFalse(owner.accept(.attach, from: other, isLauncher: false))
        XCTAssertFalse(owner.accept(press(first, fourth), from: other, isLauncher: false))
        XCTAssertTrue(owner.accept(press(first, fourth), from: launcher, isLauncher: true))
        XCTAssertFalse(owner.accept(press(second, added), from: launcher, isLauncher: true))
        let old = try XCTUnwrap(transport.receive)
        old(.packet(audio))
        XCTAssertEqual(events, [.waiting(first)])
        XCTAssertEqual(transport.source, fourth)
        XCTAssertTrue(owner.accept(.release(first), from: launcher, isLauncher: true))
        XCTAssertNil(transport.receive)
        transport.devices = [added]
        let missing = UUID()
        XCTAssertTrue(owner.accept(press(missing, fourth), from: launcher, isLauncher: true))
        guard case .pressFailed(let id, _) = events.last else { return XCTFail("Missing source accepted") }
        XCTAssertEqual(id, missing)
        XCTAssertNil(transport.receive)
        events.removeAll()

        XCTAssertTrue(owner.accept(press(second, added), from: launcher, isLauncher: true))
        XCTAssertTrue(owner.accept(.release(first), from: launcher, isLauncher: true))
        old(.frame(audio))
        old(.failure("stale press"))
        XCTAssertEqual(transport.source, added)
        let current = try XCTUnwrap(transport.receive)
        current(.bound(7))
        current(.frame(audio))
        XCTAssertTrue(owner.accept(.release(second), from: launcher, isLauncher: true))
        current(.frame(audio))
        XCTAssertEqual(events, [.waiting(second), .bound(second, 7), .frame(second, audio)])
        XCTAssertEqual(transport.opens, 2)
        XCTAssertEqual(transport.livePreparations, 1)
        XCTAssertEqual(transport.revocations, 0)
        owner.stop()
    }

    func testEachPressRequiresItsOwnValidBindingBeforeForwardingOnlyOpusFrames() throws {
        let launcher = UUID()
        let transport = FakeSiriTransport()
        let owner = activate(transport, launcher: launcher)
        transport.awaitingLiveControl = true
        let longest = Data(repeating: 0xB8, count: 100)
        var events: [SiriSessionEvent] = []
        owner.send = { _, event in events.append(event) }
        for handle: UInt16 in [0, 0x0EFF] {
            let token = UUID()
            events.removeAll()
            XCTAssertTrue(owner.accept(press(token, fourth), from: launcher, isLauncher: true))
            let send = try XCTUnwrap(transport.receive)
            send(.frame(audio))
            send(.bound(0x0F00))
            send(.frame(audio))
            XCTAssertEqual(events, [.waiting(token)])
            send(.bound(handle))
            send(.bound(1))
            send(.packet(audio))
            for invalid in [Data(), Data([0xB8]), Data([0xB7, 0]), Data(repeating: 0xB8, count: 101)] {
                send(.frame(invalid))
            }
            send(.frame(audio))
            send(.frame(longest))
            XCTAssertEqual(events, [.waiting(token), .bound(token, handle), .frame(token, audio), .frame(token, longest)])
            XCTAssertTrue(owner.accept(.release(token), from: launcher, isLauncher: true))
        }
        owner.stop()
    }

    func testSessionMessagesRoundTripWithoutMixingCommandsAndEvents() throws {
        let id = UUID()
        let commands: [SiriSessionCommand] = [.activate(fourth.productID), .retainSession, .attach,
                                              press(id, third), .release(id), .stop]
        for command in commands {
            let message = try XCTUnwrap(SiriMicrophoneIPC.encode(command))
            XCTAssertEqual(SiriMicrophoneIPC.decode(message, as: SiriSessionCommand.self), command)
            XCTAssertNil(SiriMicrophoneIPC.decode(message, as: SiriSessionEvent.self))
        }
        let events: [SiriSessionEvent] = [.authorizing, .submitted, .challenged, .cancelled, .ready,
                                          .waiting(id), .bound(id, 7), .frame(id, audio),
                                          .pressFailed(id, "missing"), .failed("interrupted")]
        for event in events {
            let message = try XCTUnwrap(SiriMicrophoneIPC.encode(event))
            XCTAssertEqual(SiriMicrophoneIPC.decode(message, as: SiriSessionEvent.self), event)
            XCTAssertNil(SiriMicrophoneIPC.decode(message, as: SiriSessionCommand.self))
        }
    }
}
