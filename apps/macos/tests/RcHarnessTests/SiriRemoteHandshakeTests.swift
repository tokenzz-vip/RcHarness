import XCTest
import Security
import XPC
import SiriRemoteSupport
@testable import RcHarness

@MainActor
final class SiriRemoteHandshakeTests: XCTestCase {
    private func accepted(_ name: String, flags: UInt32 = 0, for right: SiriDiagnosticGrant.Right = .diagnostic) -> Bool {
        name.withCString { name in
            var item = AuthorizationItem(name: name, valueLength: 0, value: nil, flags: flags)
            return withUnsafeMutablePointer(to: &item) { items in
                var rights = AuthorizationRights(count: 1, items: items)
                return SiriDiagnosticGrant.canSubmit(&rights, right: right)
            }
        }
    }

    func testPreauthorizationRequiresTheExactUsablePacketLoggerRight() {
        let flags = SiriDiagnosticGrant.authorizationFlags
        XCTAssertTrue(flags.contains([.preAuthorize, .extendRights, .interactionAllowed]))
        XCTAssertFalse(flags.contains(.partialRights))
        XCTAssertFalse(SiriDiagnosticGrant.canSubmit(nil))
        XCTAssertTrue(accepted("com.apple.PacketLogger.HCI"))
        XCTAssertFalse(accepted("com.apple.PacketLogger.HCI", flags: UInt32(kAuthorizationFlagCanNotPreAuthorize)))
        XCTAssertFalse(accepted("com.apple.PacketLogger.HCI", flags: AuthorizationFlags.preAuthorize.rawValue))
        XCTAssertFalse(accepted("other.right"))
    }

    func testClearingConflictsAndOpeningDiagnosticsRequireSeparateGrants() {
        let clear = "vip.tokenzz.rcharness.siri-mic.clear-conflict"
        XCTAssertTrue(accepted(clear, for: .clearConflict))
        XCTAssertFalse(accepted(clear))
        XCTAssertFalse(accepted("com.apple.PacketLogger.HCI", for: .clearConflict))
        XCTAssertFalse(accepted(clear, flags: AuthorizationFlags.preAuthorize.rawValue, for: .clearConflict))
        XCTAssertFalse(SiriDiagnosticGrant.canSubmit(nil, right: .clearConflict))
    }

    private func challenge(_ required: Bool) -> xpc_object_t {
        let message = xpc_dictionary_create_empty()
        xpc_dictionary_set_bool(message, "RequiresAuth", required)
        return message
    }

    private func packet(_ bytes: [UInt8]) -> xpc_object_t {
        let message = xpc_dictionary_create_empty()
        bytes.withUnsafeBytes {
            xpc_dictionary_set_data(message, "packet", $0.baseAddress!, $0.count)
        }
        return message
    }

    func testVerifiedGrantIsTheFirstAndOnlyRequestEvenWhenChallenged() throws {
        var state = SiriRemoteHandshake.connecting
        var exports = 0
        let request = try XCTUnwrap(state.firstRequest {
            exports += 1
            let message = xpc_dictionary_create_empty()
            let dummy = [UInt8](repeating: 9, count: MemoryLayout<AuthorizationExternalForm>.size)
            dummy.withUnsafeBytes { xpc_dictionary_set_data(message, "Authentication", $0.baseAddress!, $0.count) }
            return message
        })
        XCTAssertEqual(xpc_dictionary_get_count(request), 1)
        var length = 0
        XCTAssertNotNil(xpc_dictionary_get_data(request, "Authentication", &length))
        XCTAssertEqual(length, MemoryLayout<AuthorizationExternalForm>.size)
        XCTAssertEqual(state, .submitted)
        XCTAssertEqual(state.receive(challenge(true)), .repeatedRequest)
        XCTAssertNil(state.firstRequest { exports += 1; return request })
        XCTAssertEqual(exports, 1)
        XCTAssertEqual(state.receive(challenge(false)), .confirmed)
    }

    func testMissingGrantCannotProbeOrConfirmDiagnostics() {
        var state = SiriRemoteHandshake.connecting
        let link = SiriDiagnosticLink()
        XCTAssertNil(state.firstRequest { link.grant.message(key: "Authentication") })
        XCTAssertEqual(state, .connecting)
        XCTAssertEqual(state.receive(challenge(true)), .ignore)
        XCTAssertEqual(state.receive(challenge(false)), .ignore)
        var denied = false
        link.open { event in
            guard case .failure = event else { return XCTFail("Unexpected authorization or connection") }
            denied = true
        }
        XCTAssertTrue(denied)
        link.revoke()
    }

    func testDuplicateChallengeNeverStartsAnotherPromptOrSignalsSuccess() {
        var state = SiriRemoteHandshake.connecting
        let request = challenge(true)
        let confirmed = challenge(false)
        let unrelated = packet([3, 1, 2, 0, 0])
        XCTAssertEqual(state.receive(request), .ignore)
        XCTAssertEqual(state.receive(confirmed), .ignore)
        state = .submitted
        XCTAssertEqual(state.receive(unrelated), .ignore)
        XCTAssertEqual(state.receive(request), .repeatedRequest)
        XCTAssertEqual(state.receive(request), .ignore)
        XCTAssertEqual(state.receive(unrelated), .ignore)
        XCTAssertEqual(state.receive(confirmed), .confirmed)
        XCTAssertEqual(state.receive(confirmed), .ignore)
        XCTAssertEqual(state.receive(unrelated), .packet(Data([3, 1, 2, 0, 0])))
        XCTAssertEqual(state.receive(request), .revoked)
    }

    func testLiveGUIUsesVerifiedGrantImmediatelyAndDiscardsIdlePackets() throws {
        var state = SiriRemoteHandshake.connecting
        XCTAssertNil(state.firstRequest { nil })
        let request = try XCTUnwrap(state.firstRequest {
            let message = xpc_dictionary_create_empty()
            xpc_dictionary_set_bool(message, "testGrant", true)
            return message
        })
        XCTAssertTrue(xpc_dictionary_get_bool(request, "testGrant"))
        XCTAssertEqual(state, .submitted)
        XCTAssertNil(state.firstRequest { XCTFail("Repeated grant"); return nil })
        let traffic = packet([3, 1, 2, 0, 0])
        XCTAssertEqual(state.receive(traffic), .ignore)
        XCTAssertEqual(state.receive(challenge(false)), .confirmed)
        XCTAssertEqual(state.receive(traffic, acceptPackets: false), .ignore)
        XCTAssertEqual(state.receive(traffic, acceptPackets: true), .packet(Data([3, 1, 2, 0, 0])))
        XCTAssertEqual(state.receive(challenge(true), acceptPackets: false), .revoked)
    }

    func testOnlyBooleanRequiresAuthCanConfirmASubmittedGrant() {
        var state = SiriRemoteHandshake.submitted
        let invalid = xpc_dictionary_create_empty()
        XCTAssertEqual(state.receive(invalid), .ignore)
        xpc_dictionary_set_int64(invalid, "RequiresAuth", 0)
        XCTAssertEqual(state.receive(invalid), .ignore)
        let mixed = packet([3, 1, 2, 0, 0])
        xpc_dictionary_set_bool(mixed, "RequiresAuth", false)
        XCTAssertEqual(state.receive(mixed), .ignore)
        XCTAssertEqual(state.receive(challenge(false)), .confirmed)
    }

    func testRecognizesExactProfileNoticeBeforeAndAfterConfirmation() {
        let text = Array("Bluetooth Profile Required".utf8)
        for suffix: [UInt8] in [[], [0]] {
            let body = text + suffix
            let header: [UInt8] = [0, 0, 0, UInt8(body.count + 9), 0, 0, 0, 0, 0, 0, 0, 0, 0xFC]
            for phase in [SiriRemoteHandshake.connecting, .submitted, .challenged, .ready] {
                var state = phase
                XCTAssertEqual(state.receive(packet(body)), .profileRequired)
                XCTAssertEqual(state.receive(packet(header + body)), .profileRequired)
            }
            var state = SiriRemoteHandshake.submitted
            var invalidHeader = header
            invalidHeader[3] &+= 1
            XCTAssertEqual(state.receive(packet(invalidHeader + body)), .ignore)
            invalidHeader = header
            invalidHeader[12] = 3
            XCTAssertEqual(state.receive(packet(invalidHeader + body)), .ignore)
            XCTAssertEqual(state.receive(packet(body + [1])), .ignore)
            XCTAssertEqual(state.receive(packet([0] + body)), .ignore)
        }
    }

    func testLiveConfirmationRequiresMatchingRecordsAndNeverOverridesAChallenge() {
        func record(_ time: UInt8, handle: UInt8 = 9, kind: UInt8 = 3) -> xpc_object_t {
            let header: [UInt8] = [0,0,0,21, 0,0,0,1, 0,0,0,time, kind]
            return packet(header + [handle,0x20,8,0, 4,0,4,0, 0x1b,0x4e,0,1])
        }
        var confirm = SiriServiceConfirmation()
        XCTAssertFalse(confirm.observe(record(1), phase: .connecting))
        XCTAssertFalse(confirm.observe(record(2), phase: .connecting))
        XCTAssertFalse(confirm.observe(record(3), phase: .submitted))
        XCTAssertFalse(confirm.observe(record(3, handle: 2), phase: .submitted))
        XCTAssertFalse(confirm.observe(record(4, kind: 2), phase: .submitted))
        XCTAssertFalse(confirm.observe(record(5), phase: .submitted))
        XCTAssertFalse(confirm.observe(record(5), phase: .submitted))
        XCTAssertFalse(confirm.observe(record(6), phase: .challenged))
        XCTAssertFalse(confirm.observe(record(7), phase: .submitted))
        XCTAssertTrue(confirm.observe(record(8), phase: .submitted))
        for length in 0...150 {
            XCTAssertFalse(confirm.observe(packet(Array(repeating: 1, count: length)), phase: .submitted))
        }
    }

    func testDelayedServiceConfirmationDoesNotExtendTimeoutOrLeaveOldCallbacks() {
        let clock = TestClock()
        let wait = SiriServiceChallenge(schedule: clock.schedule)
        var fired = 0
        wait.wait { fired += 1 }
        clock.advance(0.8)
        wait.wait { fired += 100 }
        clock.advance(0.5)
        XCTAssertEqual(fired, 1)
        wait.cancel()
        wait.wait { fired += 1 }
        clock.advance(0.9)
        wait.cancel()
        clock.advance(5)
        XCTAssertEqual(fired, 1)
    }

    func testIdleLiveChannelRequiresCompleteControllerHeadersAndNeverOverridesChallenge() {
        func event(_ time: UInt8, length: UInt8 = 1) -> xpc_object_t {
            packet([0,0,0,12, 0,0,0,1, 0,0,0,time, 1,0x3e,length,0x02])
        }
        var live = SiriServiceConfirmation()
        XCTAssertFalse(live.observe(event(1), phase: .connecting))
        XCTAssertFalse(live.observe(event(2), phase: .submitted))
        XCTAssertFalse(live.observe(event(2), phase: .submitted))
        XCTAssertFalse(live.observe(event(3, length: 2), phase: .submitted))
        XCTAssertFalse(live.observe(event(4), phase: .challenged))
        XCTAssertFalse(live.observe(event(5), phase: .submitted))
        XCTAssertTrue(live.observe(event(6), phase: .submitted))
    }

    func testSiriServiceLeaseRejectsConcurrentAndStaleOwners() {
        let lease = SiriServiceLease()
        let first = UUID()
        let second = UUID()
        XCTAssertTrue(lease.acquire(first))
        XCTAssertFalse(lease.acquire(second))
        lease.release(second)
        XCTAssertFalse(lease.acquire(second))
        lease.release(first)
        XCTAssertTrue(lease.acquire(second))
        lease.release(first)
        XCTAssertFalse(lease.acquire(first))
        lease.release(second)
        XCTAssertTrue(lease.acquire(first))
    }
}
