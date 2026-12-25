import SiriRemoteSupport
import XCTest

@MainActor
final class SiriLiveLeaseTests: XCTestCase {
    private let clock = TestClock()

    func testOnlySealCanConfirmAndNoCommandCanOpenASession() throws {
        let message = try XCTUnwrap(SiriMicrophoneIPC.encode(SiriLiveCommand.seal))
        XCTAssertEqual(SiriMicrophoneIPC.decode(message, as: SiriLiveCommand.self), .seal)
        XCTAssertNil(SiriMicrophoneIPC.decode(message, as: SiriServiceRequest.self))
        enum TimedCommand: Codable { case sealWithVoiceRenewal, voiceActivity }
        for legacy in [TimedCommand.sealWithVoiceRenewal, .voiceActivity] {
            let encoded = try XCTUnwrap(SiriMicrophoneIPC.encode(legacy))
            XCTAssertNil(SiriMicrophoneIPC.decode(encoded, as: SiriLiveCommand.self))
            XCTAssertNil(SiriMicrophoneIPC.decode(encoded, as: SiriServiceRequest.self))
        }
    }

    func testValidIdleSessionStaysActivePastBothFormerLimitsAndKeepsChecking() throws {
        var checks = 0
        let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { true },
                                  remotesUnchanged: { true },
                                  confirm: { checks += 1 }, onFailure: { XCTFail(String(describing: $0)) })
        try lease.seal()
        clock.advance(30 * 60)
        XCTAssertEqual(lease.phase, .active)
        clock.advance(90 * 60 + 5)
        XCTAssertEqual(lease.phase, .active)
        XCTAssertEqual(checks, 1 + 7205 / 5)
        XCTAssertThrowsError(try lease.seal())
        lease.stop()
        let atStop = checks
        clock.advance(60)
        XCTAssertEqual(checks, atStop)
        XCTAssertEqual(lease.phase, .stopped)
        XCTAssertThrowsError(try lease.seal())
    }

    func testRemoteChangeWhileOpeningPreventsSealAndStopsAtNextCheck() {
        var unchanged = true
        var failures = 0
        let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { true },
                                  remotesUnchanged: { unchanged }, confirm: { XCTFail() },
                                  onFailure: { _ in failures += 1 })
        clock.advance(5)
        XCTAssertEqual(lease.phase, .opening)
        unchanged = false
        XCTAssertThrowsError(try lease.seal())
        clock.advance(5)
        XCTAssertEqual(lease.phase, .stopped)
        XCTAssertEqual(failures, 1)
    }

    func testRemoteChangesAfterSealDoNotEndLiveSession() throws {
        var unchanged = true
        var confirmations = 0
        let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { true },
                                  remotesUnchanged: { unchanged }, confirm: { confirmations += 1 },
                                  onFailure: { XCTFail(String(describing: $0)) })
        try lease.seal()
        unchanged = false
        clock.advance(125)
        XCTAssertEqual(lease.phase, .active)
        XCTAssertEqual(confirmations, 1 + 125 / 5)
        unchanged = true
        clock.advance(5)
        XCTAssertEqual(lease.phase, .active)
        lease.stop()
        XCTAssertEqual(lease.phase, .stopped)
    }

    func testPeriodicCheckCannotConfirmAnOpeningSession() {
        var confirms = 0
        let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { true }, remotesUnchanged: { true }, confirm: {
            confirms += 1
            throw SiriLiveConfiguration.Issue.invalidSession
        }, onFailure: { _ in XCTFail() })
        clock.advance(10)
        XCTAssertEqual(confirms, 0)
        XCTAssertThrowsError(try lease.seal())
        XCTAssertEqual(confirms, 1)
        XCTAssertEqual(lease.phase, .opening)
        lease.stop()
    }

    func testOwnerLossStopsOpeningAndActiveSessionsOnce() throws {
        for active in [false, true] {
            var valid = true
            var failures = 0
            let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { valid },
                                      remotesUnchanged: { true },
                                      confirm: {}, onFailure: { _ in failures += 1 })
            if active { try lease.seal() }
            valid = false
            XCTAssertThrowsError(try lease.seal())
            clock.advance(5)
            XCTAssertEqual(lease.phase, .stopped)
            valid = true
            clock.advance(60)
            XCTAssertThrowsError(try lease.seal())
            XCTAssertEqual(failures, 1)
        }
    }

    func testConfigurationChangeStopsLongRunningSession() throws {
        var healthy = true
        var failures = 0
        let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { true }, remotesUnchanged: { true }, confirm: {
            if !healthy { throw SiriLiveConfiguration.Issue.invalidSession }
        }, onFailure: { _ in failures += 1 })
        try lease.seal()
        clock.advance(3 * 60 * 60)
        healthy = false
        clock.advance(5)
        XCTAssertEqual(lease.phase, .stopped)
        XCTAssertEqual(failures, 1)
    }
}
