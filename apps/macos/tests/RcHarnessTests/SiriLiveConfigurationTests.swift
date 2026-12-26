import Foundation
import SiriRemoteSupport
import XCTest

@MainActor
final class SiriLiveConfigurationTests: XCTestCase {
    private final class Store: SiriLiveConfiguration.Store {
        var journal: SiriLiveJournal?
        var rule: SiriLiveJournal?
        var values: [String: Any]?
        var diskOverride: [String: Any]?
        var cacheOnly = false
        var delayPersistence = false
        var failReload = false
        var writes = 0
        var fileRepairs = 0
        var failBeforeWrite = false
        var concurrentChange: [String: Any]?
        var beforeFileCommit: (() -> Void)?
        var beforeCacheCommit: (() -> Void)?
        var changeDuringReload: [String: Any]?
        var reloads = [[String: Any]?]()

        func read() throws -> SiriLiveJournal? { journal }
        func save(_ journal: SiriLiveJournal?) throws {
            self.journal = try journal.map { try PropertyListDecoder().decode(SiriLiveJournal.self,
                from: PropertyListEncoder().encode($0)) }
        }
        func register(_ journal: SiriLiveJournal) throws {
            guard rule == nil else { throw SiriLiveConfiguration.Issue.conflictingPolicy }
            XCTAssertEqual(self.journal, journal)
            rule = journal
        }
        func ownsRule(_ journal: SiriLiveJournal) throws -> Bool {
            rule?.owner == journal.owner && rule?.right == journal.right
        }
        func removeRule(_ journal: SiriLiveJournal) throws {
            if try ownsRule(journal) { rule = nil }
        }
        func traces() throws -> [String: Any]? { values }
        func persistedTraces() throws -> [String: Any]? { cacheOnly ? nil : diskOverride ?? values }
        func protectFile(replacing expected: [String: Any], for reason: SiriLiveTraceFile.Reason,
                         recheck: () throws -> Void) throws {
            beforeFileCommit?()
            guard try persistedTraces() as NSDictionary? == expected as NSDictionary else {
                throw SiriLiveConfiguration.Issue.preferencesChanged
            }
            let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
            defer { try? FileManager.default.removeItem(at: directory) }
            let url = directory.appendingPathComponent("test.plist")
            let key = SiriDiagnosticSettings.traces
            let original: [String: Any] = [key: try XCTUnwrap(persistedTraces()), "untouched": "yes"]
            try PropertyListSerialization.data(fromPropertyList: original, format: .binary, options: 0)
                .write(to: url, options: .atomic)
            try SiriLiveTraceFile.protect(at: url, replacing: expected, for: reason) {
                if let concurrentChange {
                    self.values = concurrentChange
                    self.concurrentChange = nil
                }
                try recheck()
            }
            let result = try XCTUnwrap(PropertyListSerialization.propertyList(
                from: Data(contentsOf: url), format: nil) as? [String: Any])
            XCTAssertEqual(result["untouched"] as? String, "yes")
            let repaired = try XCTUnwrap(result[key] as? [String: Any])
            fileRepairs += 1
            if diskOverride != nil {
                diskOverride = repaired
            } else {
                values = repaired
                writes += 1
            }
        }
        func reload() throws {
            reloads.append(values)
            values = changeDuringReload ?? values
            if failReload { throw SiriLiveConfiguration.Issue.reload }
        }
        func apply(_ values: [String: Any]?, replacing expected: [String: Any]?, persisted: [String: Any]?) throws {
            XCTAssertNotNil(journal)
            beforeCacheCommit?()
            if let concurrentChange {
                self.values = concurrentChange
                self.concurrentChange = nil
            }
            guard self.values as NSDictionary? == expected as NSDictionary?,
                  try persistedTraces() as NSDictionary? == persisted as NSDictionary? else {
                throw SiriLiveConfiguration.Issue.preferencesChanged
            }
            if failBeforeWrite { throw SiriLiveConfiguration.Issue.storage }
            writes += 1
            self.values = values
            if !delayPersistence { cacheOnly = false }
            try reload()
        }
    }

    private let clock = TestClock()

    private func activate(_ config: SiriLiveConfiguration) throws {
        try config.activate(schedule: clock.schedule) { XCTFail("Unexpected setup timeout failure: \($0)") }
    }

    private func restore(_ config: SiriLiveConfiguration, recovering: Bool = false) throws {
        var result: Result<Void, Error>?
        config.restore(schedule: clock.schedule, recovering: recovering) { result = $0.map(Result.failure) ?? .success(()) }
        clock.advance(1.1)
        try XCTUnwrap(result).get()
    }

    private func expectPendingRecovery(_ config: SiriLiveConfiguration, store: Store) {
        XCTAssertThrowsError(try restore(config)) { error in
            guard case SiriLiveConfiguration.Issue.recoveryPending = error else {
                return XCTFail("Unexpected error: \(error)")
            }
        }
        XCTAssertNil(store.rule)
        XCTAssertNotNil(store.journal)
    }

    func testAdminHandoffRequiresShortNonzeroLifetimeAndPrivateCredentials() throws {
        let owner = UUID()
        var policy = SiriLiveConfiguration.policy(owner: owner, requirement: "test")
        XCTAssertTrue((1...10).contains(try XCTUnwrap(policy["timeout"] as? Int)))
        XCTAssertTrue(SiriLiveConfiguration.matches(policy, owner: owner))
        XCTAssertFalse(SiriLiveConfiguration.matches(policy, owner: UUID()))
        policy["timeout"] = 0
        XCTAssertFalse(SiriLiveConfiguration.matches(policy, owner: owner))
        XCTAssertTrue(SiriLiveConfiguration.matches(policy, owner: owner, restoring: true))
        policy["timeout"] = 10
        policy["shared"] = true
        XCTAssertFalse(SiriLiveConfiguration.matches(policy, owner: owner))
    }

    func testAdminCancellationAndExistingPolicyNeverChangeTraces() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        XCTAssertThrowsError(try activate(config))
        try config.prepare()
        XCTAssertNotNil(store.rule)
        XCTAssertEqual(store.writes, 0)
        try restore(config)
        XCTAssertNil(store.rule)
        XCTAssertNil(store.journal)
        XCTAssertThrowsError(try activate(config))
        let other = SiriLiveJournal(owner: UUID())
        store.rule = other
        XCTAssertThrowsError(try config.prepare())
        try restore(config)
        XCTAssertEqual(store.rule, other)
        XCTAssertEqual(store.writes, 0)
    }

    func testLostRuleNeverActivatesAndRecoveryDoesNotRemoveReplacement() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        let replacement = SiriLiveJournal(owner: UUID())
        store.rule = replacement
        XCTAssertThrowsError(try activate(config))
        try restore(SiriLiveConfiguration(store: store), recovering: true)
        XCTAssertEqual(store.rule, replacement)
        XCTAssertNil(store.journal)
        XCTAssertEqual(store.writes, 0)
    }

    func testClearRequiresItsOwnGrantAndCancellationDoesNotWrite() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        XCTAssertThrowsError(try config.clearConflict())
        try config.prepare()
        XCTAssertEqual(store.rule?.right, .diagnostic)
        store.values = ["HCIFileTraces": true]
        XCTAssertThrowsError(try SiriLiveConfiguration(store: store).prepare(clearing: .init(.fileTracing)))
        XCTAssertThrowsError(try config.clearConflict())
        try restore(config)

        try config.prepare(clearing: .init(.fileTracing))
        XCTAssertEqual(store.rule?.right, .clearConflict)
        try restore(config)
        XCTAssertNil(store.rule)
        XCTAssertNil(store.journal)
        XCTAssertThrowsError(try config.clearConflict())

        try config.prepare(clearing: .init(.fileTracing))
        store.rule = nil
        XCTAssertThrowsError(try config.clearConflict())
        try restore(config)

        try config.prepare(clearing: .init(.fileTracing))
        store.values = nil
        XCTAssertThrowsError(try activate(config))
        try restore(config)
        XCTAssertEqual(store.writes, 0)
    }

    func testClearTurnsOffOnlyConflictingOptionsAndSurvivesRecovery() throws {
        let cases: [(SiriDiagnosticConflict.Flags, [String: Any])] = [
            (.fileTracing, ["HCIFileTraces": true]),
            (.authenticationDisabled, ["HCISkipAuth": true]),
            (.both, ["HCIFileTraces": true, "HCISkipAuth": true])
        ]
        for (conflict, flags) in cases {
            let store = Store()
            store.values = flags
            store.values?["HIDTrace"] = true
            store.values?["other"] = "unchanged"
            let config = SiriLiveConfiguration(store: store)
            try config.prepare(clearing: .init(conflict))
            XCTAssertEqual(store.writes, 0)
            try config.clearConflict()
            XCTAssertThrowsError(try config.clearConflict())
            try restore(SiriLiveConfiguration(store: store), recovering: true)
            XCTAssertEqual(store.values as NSDictionary?, ["HCIFileTraces": false, "HCISkipAuth": false,
                                                           "HIDTrace": true, "other": "unchanged"])
            XCTAssertEqual(store.writes, 1)
            XCTAssertNil(store.rule)
            XCTAssertNil(store.journal)
        }
    }

    func testClearDoesNotRepublishCachedTracesAfterFileWasEmptied() throws {
        let store = Store()
        store.values = ["HCIFileTraces": true, "HCISkipAuth": true, "HCILiveTraces": true, "other": "old"]
        store.cacheOnly = true
        let config = SiriLiveConfiguration(store: store)
        try config.prepare(clearing: .init(.both, cacheOnly: true))
        try config.clearConflict()
        try restore(config)
        XCTAssertEqual(store.values as NSDictionary?, ["HCIFileTraces": false, "HCISkipAuth": false])
        XCTAssertEqual(store.writes, 1)
    }

    func testOnlyExplicitCacheCleanupCanResetAnEmptyDaemonAndMustAbortIfFileReappears() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        let stale = SiriDiagnosticConflict(.both, cacheOnly: true)
        XCTAssertThrowsError(try config.prepare(clearing: .init(.both)))
        try config.prepare(clearing: stale)
        store.values = ["HCIFileTraces": true, "HCISkipAuth": true]
        XCTAssertThrowsError(try config.clearConflict())
        try restore(config)
        XCTAssertEqual(store.writes, 0)
        store.values = nil
        try config.prepare(clearing: stale)
        try config.clearConflict()
        try restore(config)
        XCTAssertEqual(store.values as NSDictionary?, ["HCIFileTraces": false, "HCISkipAuth": false])
        XCTAssertEqual(store.writes, 1)
    }

    func testClearRefusesMalformedOrChangedPreferencesAndConcurrentWrites() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        for changed in [[:], ["HCISkipAuth": true], ["HCIFileTraces": 1]] as [[String: Any]] {
            store.values = changed
            XCTAssertThrowsError(try config.prepare(clearing: .init(.fileTracing)))
            XCTAssertNil(store.rule)
            store.values = ["HCIFileTraces": true]
            try config.prepare(clearing: .init(.fileTracing))
            store.values = changed
            XCTAssertThrowsError(try config.clearConflict())
            try restore(config)
        }
        store.values = ["HCIFileTraces": true]
        try config.prepare(clearing: .init(.fileTracing))
        store.concurrentChange = ["HCIFileTraces": true, "other": "new"]
        XCTAssertThrowsError(try config.clearConflict())
        try restore(config)
        XCTAssertEqual(store.values as NSDictionary?, ["HCIFileTraces": true, "other": "new"])
        XCTAssertEqual(store.writes, 0)
    }

    func testRestoresOnlyOwnedFlagsAndRetainsConcurrentChanges() throws {
        let store = Store()
        store.values = ["HIDTrace": true, "RawAudioTrace": false, "other": "original"]
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        XCTAssertEqual(store.values?["RawAudioTrace"] as? Bool, false)
        try activate(config)
        XCTAssertEqual(store.values?["HCILiveTraces"] as? Bool, true)
        XCTAssertEqual(store.values?["RawAudioTrace"] as? Bool, true)
        XCTAssertEqual(store.values?["HCISkipAuth"] as? Bool, true)
        XCTAssertEqual(store.values?["HCIFileTraces"] as? Bool, false)
        XCTAssertNotNil(store.rule)
        try config.confirm()
        XCTAssertEqual(store.values?["HCISkipAuth"] as? Bool, false)
        XCTAssertEqual(store.values?["HCILiveTraces"] as? Bool, true)
        XCTAssertTrue(store.reloads.allSatisfy { $0?["HCIFileTraces"] as? Bool != true })
        XCTAssertThrowsError(try config.seal())
        XCTAssertNil(store.rule)
        store.values?["StackDebugEnabled"] = false
        store.values?["other"] = "changed"
        try restore(SiriLiveConfiguration(store: store), recovering: true)
        XCTAssertEqual(store.values as NSDictionary?,
                       ["HIDTrace": true, "RawAudioTrace": false, "StackDebugEnabled": false, "other": "changed"])
        XCTAssertNil(store.journal)
        try restore(config)
        XCTAssertEqual(store.writes, 4)
    }

    func testRecoveryAfterFailedReloadRetainsJournalUntilSuccessfulRetry() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        store.failReload = true
        XCTAssertThrowsError(try activate(config))
        XCTAssertNotNil(store.values)
        XCTAssertThrowsError(try restore(config))
        XCTAssertNotNil(store.journal)
        XCTAssertNil(store.rule)
        store.failReload = false
        try restore(SiriLiveConfiguration(store: store), recovering: true)
        XCTAssertNil(store.journal)
        XCTAssertNil(store.values)
        XCTAssertEqual(store.writes, 4)
    }

    func testPreexistingLiveFlagsMustAgreeBeforeConsentAndAgainBeforeActivation() throws {
        for key in ["StackDebugEnabled", "HCILiveTraces", "RawAudioTrace", "HIDTrace"] {
            for cached in [true, false] {
                let store = Store()
                let config = SiriLiveConfiguration(store: store)
                store.values = [key: cached]
                store.diskOverride = [key: !cached]
                XCTAssertThrowsError(try config.prepare())
                XCTAssertNil(store.rule)
                XCTAssertNil(store.journal)
                store.diskOverride = nil
                try config.prepare()
                store.diskOverride = [key: !cached]
                XCTAssertThrowsError(try activate(config))
                try restore(config)
                XCTAssertEqual(store.writes, 0)
                XCTAssertNil(store.rule)
            }
        }
    }

    func testExplicitOffValuesOnDiskSurviveActivationWithAnEmptyCache() throws {
        let store = Store()
        let original = ["HCIFileTraces": false, "HCISkipAuth": false, "HIDTrace": false]
        store.diskOverride = original
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        store.diskOverride = nil
        try config.confirm()
        try restore(config)
        XCTAssertEqual(store.values as NSDictionary?, original as NSDictionary)
    }

    func testRejectsFileTracingSkipAuthAndUnexpectedTypes() throws {
        for invalid in [["HCIFileTraces": true], ["HCISkipAuth": true], ["HIDTrace": "unknown"]] as [[String: Any]] {
            let store = Store()
            store.values = invalid
            let config = SiriLiveConfiguration(store: store)
            XCTAssertThrowsError(try config.prepare())
            XCTAssertNil(store.rule)
            store.values = nil
            try config.prepare()
            store.values = invalid
            XCTAssertThrowsError(try activate(config))
            try restore(config)
            XCTAssertNil(store.journal)
            XCTAssertNil(store.rule)
            XCTAssertEqual(store.writes, 0)
        }
    }

    func testReportsActualConflictBeforeRegisteringOrWriting() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        let cases: [([String: Any], [String])] = [
            (["HCIFileTraces": true, "HCISkipAuth": true], ["文件跟踪已开启", "额外鉴权已关闭"]),
            (["HCIFileTraces": true], ["文件跟踪已开启"]),
            (["HCISkipAuth": true], ["额外鉴权已关闭"]),
            (["HCISkipAuth": 0], ["格式"]),
            (["HIDTrace": "false"], ["格式"])
        ]
        for (values, reasons) in cases {
            store.values = values
            XCTAssertThrowsError(try config.prepare()) { error in
                let message = (error as? SiriLiveConfiguration.Issue)?.message ?? ""
                for reason in reasons { XCTAssertTrue(message.contains(reason), message) }
            }
            XCTAssertNil(store.rule)
            XCTAssertNil(store.journal)
            XCTAssertEqual(store.writes, 0)
        }
        store.values = [:]
        try config.prepare()
        try restore(config)
        XCTAssertEqual(store.writes, 0)
    }

    func testChangeBeforeFirstWriteNeverRestoresOverAnotherSession() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        let other = ["HCIFileTraces": true, "HCISkipAuth": true, "HIDTrace": true]
        store.concurrentChange = other
        XCTAssertThrowsError(try activate(config))
        try restore(config)
        XCTAssertEqual(store.values as NSDictionary?, other as NSDictionary)
        XCTAssertEqual(store.writes, 0)
        XCTAssertNil(store.rule)
        XCTAssertNil(store.journal)
    }

    func testSilentClientCannotExtendSetupOrReopenIt() throws {
        let store = Store()
        store.values = ["HCISkipAuth": false, "HCIFileTraces": false]
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        XCTAssertEqual(store.writes, 0)
        try activate(config)
        clock.advance(0.3)
        XCTAssertThrowsError(try activate(config))
        XCTAssertThrowsError(try config.prepare())
        clock.advance(0.7)
        XCTAssertNil(store.rule)
        XCTAssertEqual(store.values?["HCISkipAuth"] as? Bool, false)
        XCTAssertEqual(store.values?["HCIFileTraces"] as? Bool, false)
        try config.confirm()
        clock.advance(10)
        XCTAssertEqual(store.writes, 2)
        try restore(config)
        XCTAssertEqual(store.values as NSDictionary?, ["HCISkipAuth": false, "HCIFileTraces": false])
    }

    func testInterruptedOpeningExplicitlyStopsBeforeRestoringAnEmptyDomain() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        var done = false
        config.restore(schedule: clock.schedule) { error in
            XCTAssertNil(error)
            done = true
        }
        XCTAssertEqual(store.values?.count, 6)
        XCTAssertTrue(try XCTUnwrap(store.values).values.allSatisfy { $0 as? Bool == false })
        XCTAssertNil(store.rule)
        XCTAssertNotNil(store.journal)
        XCTAssertFalse(done)
        clock.advance(1)
        XCTAssertTrue(done)
        XCTAssertNil(store.values)
        XCTAssertNil(store.journal)
        XCTAssertThrowsError(try config.confirm())
    }

    func testRestartDuringHandshakeAndConcurrentEditsDuringCleanup() throws {
        let store = Store()
        do {
            let config = SiriLiveConfiguration(store: store)
            try config.prepare()
            try activate(config)
        }
        let recovered = SiriLiveConfiguration(store: store)
        recovered.restore(schedule: clock.schedule, recovering: true) { XCTAssertNil($0) }
        XCTAssertEqual(store.values?["HCISkipAuth"] as? Bool, false)
        store.values?["HIDTrace"] = true
        store.values?["other"] = "new"
        clock.advance(1)
        XCTAssertEqual(store.values as NSDictionary?, ["HIDTrace": true, "other": "new"])
        XCTAssertNil(store.journal)
    }

    func testFailedHandshakeResetCannotReportReadyAndRetryRestores() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        store.failBeforeWrite = true
        XCTAssertThrowsError(try config.confirm())
        XCTAssertThrowsError(try restore(config))
        XCTAssertNotNil(store.journal)
        store.failBeforeWrite = false
        try restore(SiriLiveConfiguration(store: store), recovering: true)
        XCTAssertNil(store.values)
        XCTAssertNil(store.rule)
    }

    func testMissingPreferencesStillSendAnExplicitOffReload() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        store.values = nil
        try restore(config)
        let off = try XCTUnwrap(store.reloads[1])
        XCTAssertEqual(off.count, 6)
        XCTAssertTrue(off.values.allSatisfy { $0 as? Bool == false })
        XCTAssertNil(store.values)
    }

    func testRelaunchAfterOffReloadDoesNotClearLaterChanges() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        let stoppedClock = TestClock()
        config.restore(schedule: stoppedClock.schedule) { _ in XCTFail("Simulated process already exited") }
        store.values?["HIDTrace"] = true
        try restore(SiriLiveConfiguration(store: store), recovering: true)
        XCTAssertEqual(store.values as NSDictionary?, ["HIDTrace": true])
        XCTAssertNil(store.journal)
    }

    func testCombinedFlushAfterTwoPeriodicChecksKeepsTheSameConnection() throws {
        let initial: [[String: Any]?] = [nil, [:], ["HCILiveTraces": false, "other": "keep"]]
        for original in initial {
            let store = Store()
            store.values = original
            store.diskOverride = original
            let config = SiriLiveConfiguration(store: store)
            try config.prepare()
            try activate(config)
            store.delayPersistence = true
            store.cacheOnly = original == nil
            let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { true },
                                      remotesUnchanged: { true }, confirm: { try config.confirm() },
                                      onFailure: { XCTFail("Unexpected failure: \($0)") })
            try lease.seal()
            store.cacheOnly = original == nil
            clock.advance(10.1)
            XCTAssertEqual(lease.phase, .active)
            XCTAssertEqual(store.fileRepairs, 0)
            XCTAssertEqual(store.writes, 2)
            store.diskOverride = nil
            store.cacheOnly = false
            clock.advance(60)
            XCTAssertEqual(lease.phase, .active)
            XCTAssertEqual(store.writes, 2)
            lease.stop()
        }
    }

    func testPendingFlushIsBoundedAndCannotHideRollbackOrChangedCache() throws {
        enum Change { case timeout, rollback, cache, unrelated, lostOwner }
        for change in [Change.timeout, .rollback, .cache, .unrelated, .lostOwner] {
            let store = Store()
            store.diskOverride = ["HIDTrace": false]
            let config = SiriLiveConfiguration(store: store)
            try config.prepare()
            try activate(config)
            try config.confirm()
            clock.advance(5)
            try config.confirm()
            switch change {
            case .timeout: clock.advance(8)
            case .rollback:
                store.diskOverride = store.values
                try config.confirm()
                store.diskOverride = ["HIDTrace": false]
            case .cache: store.values?["HCILiveTraces"] = false
            case .unrelated: store.diskOverride?["other"] = true
            case .lostOwner: store.journal = nil
            }
            XCTAssertThrowsError(try config.confirm())
            XCTAssertEqual(store.fileRepairs, 0)
            XCTAssertEqual(store.writes, 2)
        }
    }

    func testInitialFlushCanLandBetweenSealReadAndWrite() throws {
        let store = Store()
        store.diskOverride = [:]
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        let opening = store.values
        store.beforeCacheCommit = { [weak store] in
            store?.beforeCacheCommit = nil
            store?.diskOverride = opening
        }
        try config.confirm()
        clock.advance(15)
        try config.confirm()
        XCTAssertEqual(store.diskOverride as NSDictionary?, store.values as NSDictionary?)
        XCTAssertEqual(store.values?["HCISkipAuth"] as? Bool, false)
        XCTAssertEqual(store.writes, 2)
        XCTAssertEqual(store.fileRepairs, 1)
    }

    func testPendingFlushAcceptsOnlyOneExactOpeningImage() throws {
        let store = Store()
        store.diskOverride = [:]
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        let opening = store.values
        try config.confirm()
        store.diskOverride = opening
        try config.confirm()
        XCTAssertEqual(store.diskOverride as NSDictionary?, store.values as NSDictionary?)
        store.diskOverride = opening
        XCTAssertThrowsError(try config.confirm())
        XCTAssertEqual(store.fileRepairs, 1)
    }

    func testHandshakeCannotClaimAConflictingFileEvenIfCacheIsProtected() throws {
        for afterTimeout in [false, true] {
            let store = Store()
            let config = SiriLiveConfiguration(store: store)
            try config.prepare()
            try activate(config)
            if afterTimeout { clock.advance(1) }
            store.diskOverride = store.values
            store.diskOverride?["HCIFileTraces"] = true
            store.diskOverride?["HCISkipAuth"] = true
            let count = store.writes
            XCTAssertThrowsError(try config.confirm())
            if afterTimeout {
                try restore(config)
                XCTAssertNil(store.journal)
            } else {
                expectPendingRecovery(config, store: store)
            }
            XCTAssertEqual(store.writes, count)
            XCTAssertEqual(store.fileRepairs, 0)
            XCTAssertNil(store.rule)
            XCTAssertEqual(store.diskOverride?["HCIFileTraces"] as? Bool, true)
            XCTAssertEqual(store.diskOverride?["HCISkipAuth"] as? Bool, true)
        }
    }

    func testConvergedExternalConflictDuringHandshakeCanBeClearedOnlyWithSeparateConsent() throws {
        for afterRestart in [true, false] {
            let store = Store()
            let config = SiriLiveConfiguration(store: store)
            try config.prepare()
            try activate(config)
            store.diskOverride = store.values
            store.diskOverride?["HCIFileTraces"] = true
            XCTAssertThrowsError(try config.confirm())
            expectPendingRecovery(config, store: store)
            let next = afterRestart ? SiriLiveConfiguration(store: store) : config
            store.values = store.diskOverride
            let external = store.values
            try restore(next, recovering: afterRestart)
            XCTAssertNil(store.rule)
            XCTAssertNil(store.journal)
            XCTAssertEqual(store.writes, 1)
            XCTAssertEqual(store.reloads.count, 1)
            XCTAssertEqual(store.values as NSDictionary?, external as NSDictionary?)
            XCTAssertThrowsError(try next.prepare())
            XCTAssertNil(store.journal)
            XCTAssertNil(store.rule)
            try next.prepare(clearing: .init(.both, cacheOnly: false))
            XCTAssertEqual(store.writes, 1)
            try next.clearConflict()
            XCTAssertNil(try SiriLiveConfiguration.conflict(in: XCTUnwrap(store.values)))
            try restore(next)
            XCTAssertNil(store.journal)
        }
    }

    func testOldSessionCannotCleanAnotherOwnersJournalOrRepairItsFile() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        try config.confirm()
        let replacement = SiriLiveJournal(owner: UUID())
        store.values?["HCIFileTraces"] = true
        store.values?["HCISkipAuth"] = true
        store.beforeFileCommit = { [weak store] in store?.journal = replacement }
        XCTAssertThrowsError(try config.confirm())
        try restore(config)
        XCTAssertEqual(store.journal, replacement)
        XCTAssertEqual(store.writes, 2)
        XCTAssertEqual(store.fileRepairs, 0)
    }

    func testDiskChangesBeforeActivationAndDuringBothCleanupStepsArePreserved() throws {
        enum Change { case activation, initialCleanup, finalCleanup }
        for moment in [Change.activation, .initialCleanup, .finalCleanup] {
            let store = Store()
            let config = SiriLiveConfiguration(store: store)
            let edit = { [weak store] in
                var disk = store?.values ?? [:]
                disk["other"] = "new"
                store?.diskOverride = disk
            }
            try config.prepare()
            if moment == .activation {
                store.beforeCacheCommit = edit
                XCTAssertThrowsError(try activate(config))
                try restore(config)
                XCTAssertEqual(store.writes, 0)
            } else {
                try activate(config)
                try config.confirm()
                if moment == .initialCleanup { edit() }
                var done = false
                config.restore(schedule: clock.schedule) { XCTAssertNil($0); done = true }
                if moment == .finalCleanup { edit() }
                clock.advance(1.1)
                XCTAssertTrue(done)
                XCTAssertEqual(store.writes, 3)
                if moment == .initialCleanup {
                    XCTAssertEqual(store.values?["other"] as? String, "new")
                }
                XCTAssertEqual(store.values?["HCILiveTraces"] as? Bool, false)
                XCTAssertEqual(store.values?["HCISkipAuth"] as? Bool, false)
            }
            XCTAssertEqual(store.diskOverride?["other"] as? String, "new")
            XCTAssertNil(store.journal)
        }
    }

    func testOpeningCleanupClosesAuthorizationWithoutReplayingOlderPreferences() throws {
        let store = Store()
        store.values = ["other": "remove", "HIDTrace": true]
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        store.diskOverride = ["new": "external", "HIDTrace": false]
        XCTAssertThrowsError(try config.confirm())
        try restore(config)
        let firstReload = try XCTUnwrap(store.reloads[1])
        XCTAssertEqual(firstReload["HCISkipAuth"] as? Bool, false)
        XCTAssertEqual(firstReload["HIDTrace"] as? Bool, false)
        XCTAssertEqual(firstReload["HCILiveTraces"] as? Bool, false)
        XCTAssertEqual(store.values as NSDictionary?, ["new": "external", "HIDTrace": false])
        XCTAssertNil(store.journal)
        XCTAssertNil(store.rule)
    }

    func testSealCannotRepublishAPreexistingLiveFlagThatWasSwitchedOffOnDisk() throws {
        let store = Store()
        store.values = ["HIDTrace": true]
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        store.diskOverride = ["HIDTrace": false]
        XCTAssertThrowsError(try config.confirm())
        XCTAssertEqual(store.writes, 1)
        try restore(config)
        XCTAssertEqual(store.values as NSDictionary?, ["HIDTrace": false])
        XCTAssertNil(store.rule)
    }

    func testAmbiguousEditsDuringOpeningWaitForConvergenceWithoutReauthorizing() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        store.values?["other"] = "cache"
        store.diskOverride = ["other": "disk"]
        expectPendingRecovery(config, store: store)
        XCTAssertEqual(store.writes, 1)
        XCTAssertEqual(store.values?["other"] as? String, "cache")
        XCTAssertEqual(store.diskOverride?["other"] as? String, "disk")
        XCTAssertThrowsError(try config.prepare())
        store.diskOverride = nil
        try restore(config)
        XCTAssertEqual(store.values as NSDictionary?, ["other": "cache"])
        XCTAssertNil(store.journal)
    }

    func testAStillOpenAuthorizationAfterReloadCannotDiscardTheRecoveryJournal() throws {
        for disk in [false, true] {
            let store = Store()
            let config = SiriLiveConfiguration(store: store)
            try config.prepare()
            try activate(config)
            if disk { store.diskOverride = store.values }
            else { store.changeDuringReload = store.values }
            expectPendingRecovery(config, store: store)
            store.diskOverride = nil
            store.changeDuringReload = nil
            try restore(SiriLiveConfiguration(store: store), recovering: true)
            XCTAssertNil(store.journal)
            XCTAssertNil(store.values)
        }
    }

    func testIndependentSystemFlushToExactTargetDoesNotDropLease() throws {
        for converged in [true, false] {
            let store = Store()
            let config = SiriLiveConfiguration(store: store)
            try config.prepare()
            try activate(config)
            try config.confirm()
            store.diskOverride = store.values
            store.diskOverride?["HCIFileTraces"] = true
            store.diskOverride?["HCISkipAuth"] = true
            store.beforeFileCommit = { [weak store] in
                let protected = store?.values
                store?.diskOverride = protected
                if !converged { store?.diskOverride?["other"] = "external" }
            }
            if converged { try config.confirm() }
            else { XCTAssertThrowsError(try config.confirm()) }
            XCTAssertEqual(store.fileRepairs, 0)
            XCTAssertEqual(store.writes, 2)
        }
    }

    func testFirstCheckSurvivesDelayedWriteOfSealedPreferences() throws {
        let store = Store()
        store.values = ["other": "keep"]
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { true },
                                  remotesUnchanged: { true }, confirm: { try config.confirm() },
                                  onFailure: { XCTFail("Lost the confirmed connection: \($0)") })
        try activate(config)
        // The opening write reached disk just before the Bluetooth reply.
        // The system took another 10 seconds to flush the protected values.
        clock.advance(0.55)
        store.diskOverride = store.values
        XCTAssertEqual(store.diskOverride?["HCISkipAuth"] as? Bool, true)
        clock.advance(0.08)
        try lease.seal()
        let sealed = try XCTUnwrap(store.values)
        XCTAssertEqual(sealed["HCISkipAuth"] as? Bool, false)
        XCTAssertEqual(sealed["other"] as? String, "keep")
        XCTAssertEqual(store.diskOverride as NSDictionary?, sealed as NSDictionary)
        XCTAssertEqual(store.fileRepairs, 1)
        clock.advance(5)
        XCTAssertEqual(lease.phase, .active)
        clock.advance(4.9)
        store.diskOverride = sealed
        clock.advance(60)
        XCTAssertEqual(lease.phase, .active)
        XCTAssertEqual(store.fileRepairs, 1)
        XCTAssertEqual(store.writes, 2)
        XCTAssertNil(store.rule)
        lease.stop()
    }

    func testClosingSetupRequiresTheOriginalSnapshotAndCannotRepeatAfterSeal() throws {
        enum Change { case disk, both, afterSeal }
        for change in [Change.disk, .both, .afterSeal] {
            let store = Store()
            store.values = ["unrelated": "original"]
            let config = SiriLiveConfiguration(store: store)
            try config.prepare()
            try activate(config)
            let opening = store.values
            if change == .afterSeal {
                try config.confirm()
                store.diskOverride = opening
            } else {
                store.diskOverride = opening
                store.diskOverride?["unrelated"] = "changed"
                if change == .both { store.values = store.diskOverride }
            }
            let expected = store.diskOverride
            XCTAssertThrowsError(try config.confirm()) { error in
                guard case SiriLiveConfiguration.Issue.preferencesChanged = error else {
                    return XCTFail("Unexpected error: \(error)")
                }
            }
            XCTAssertEqual(store.diskOverride as NSDictionary?, expected as NSDictionary?)
            XCTAssertEqual(store.fileRepairs, 0)
            XCTAssertEqual(store.values?["HCISkipAuth"] as? Bool, false)
            XCTAssertNil(store.rule)
        }
    }

    func testSetupTimeoutAlsoClosesPendingFileWithoutConfirmingTheClient() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        store.diskOverride = store.values
        clock.advance(1)
        XCTAssertEqual(store.fileRepairs, 1)
        XCTAssertEqual(store.diskOverride?["HCISkipAuth"] as? Bool, false)
        store.values?["HCIFileTraces"] = true
        store.values?["HCISkipAuth"] = true
        store.diskOverride = store.values
        XCTAssertThrowsError(try config.confirm())
        XCTAssertEqual(store.fileRepairs, 1)
    }

    func testLaterSayAllConfigurationDoesNotEndConfirmedLiveLease() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { true },
                                  remotesUnchanged: { true }, confirm: { try config.confirm() },
                                  onFailure: { XCTFail("Already confirmed session lost: \($0)") })
        try lease.seal()
        let count = store.writes
        store.values?["other"] = "keep"
        let protected = store.values
        store.values?["HCIFileTraces"] = true
        store.values?["HCISkipAuth"] = true
        clock.advance(5)
        XCTAssertEqual(lease.phase, .active)
        XCTAssertEqual(store.values as NSDictionary?, protected as NSDictionary?)
        XCTAssertNil(store.rule)
        clock.advance(60)
        XCTAssertEqual(store.writes, count + 1)
        lease.stop()
        try restore(config)
        XCTAssertEqual(store.values as NSDictionary?, ["other": "keep"])
        XCTAssertNil(store.journal)
    }

    func testEarlierSayAllConfigurationOnDiskBlocksPreparationAndActivation() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        let conflict = ["HCIFileTraces": true, "HCISkipAuth": true]
        store.diskOverride = conflict
        XCTAssertThrowsError(try config.prepare())
        XCTAssertNil(store.rule)
        store.diskOverride = nil
        try config.prepare()
        store.diskOverride = conflict
        XCTAssertThrowsError(try activate(config))
        try restore(config)
        XCTAssertEqual(store.writes, 0)
    }

    func testImmediateProtectionChecksOwnerAndStopsObservingOnFailure() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        var owner = true
        var failures = 0
        var cancellations = 0
        var change: (() -> Void)?
        let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { owner },
                                  remotesUnchanged: { true }, confirm: { try config.confirm() },
                                  observeChange: { notify in
            change = { notify() }
            return { cancellations += 1 }
        }, onFailure: { _ in failures += 1 })
        XCTAssertNil(change)
        try lease.seal()
        let protected = store.values
        store.values?["HCIFileTraces"] = true
        store.values?["HCISkipAuth"] = true
        try XCTUnwrap(change)()
        XCTAssertEqual(store.values as NSDictionary?, protected as NSDictionary?)
        XCTAssertEqual(cancellations, 1)
        XCTAssertEqual(lease.phase, .active)
        let count = store.writes
        change = nil
        clock.advance(5)
        owner = false
        store.values?["HCIFileTraces"] = true
        store.values?["HCISkipAuth"] = true
        try XCTUnwrap(change)()
        XCTAssertEqual(lease.phase, .stopped)
        change?()
        clock.advance(10)
        XCTAssertEqual(cancellations, 2)
        XCTAssertEqual(failures, 1)
        XCTAssertEqual(store.writes, count)
    }

    func testTimeoutSealAndRecoveryDoNotGrantPriority() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        clock.advance(1)
        let count = store.writes
        store.values?["HCIFileTraces"] = true
        store.values?["HCISkipAuth"] = true
        XCTAssertThrowsError(try config.confirm())
        let recovered = SiriLiveConfiguration(store: store)
        XCTAssertThrowsError(try recovered.confirm())
        try restore(recovered, recovering: true)
        XCTAssertEqual(store.writes, count)
    }

    func testLateCacheNotificationAfterFileRepairOnlyUpdatesCache() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        try config.confirm()
        let protected = store.values
        let count = store.writes
        store.diskOverride = protected
        store.diskOverride?["HCIFileTraces"] = true
        store.diskOverride?["HCISkipAuth"] = true
        let delayed = store.diskOverride
        try config.confirm()
        XCTAssertEqual(store.diskOverride as NSDictionary?, protected as NSDictionary?)
        XCTAssertEqual(store.writes, count)
        store.values = delayed
        try config.confirm()
        XCTAssertEqual(store.values as NSDictionary?, protected as NSDictionary?)
        try config.confirm()
        XCTAssertEqual(store.writes, count + 1)
        XCTAssertEqual(store.fileRepairs, 1)
    }

    func testExternalFileReplacementWhileCacheStaysProtectedKeepsConfirmedLease() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        var notify: (() -> Void)?
        let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { true },
                                  remotesUnchanged: { true }, confirm: { try config.confirm() },
                                  observeChange: { change in
            notify = { change() }
            return {}
        }, onFailure: { XCTFail("Lost confirmed connection: \($0)") })
        try lease.seal()
        clock.advance(17)
        let count = store.writes
        let reloads = store.reloads.count
        store.diskOverride = store.values
        store.diskOverride?["HCIFileTraces"] = true
        store.diskOverride?["HCISkipAuth"] = true
        try XCTUnwrap(notify)()
        clock.advance(5)
        XCTAssertEqual(lease.phase, .active)
        XCTAssertEqual(store.diskOverride?["HCIFileTraces"] as? Bool, false)
        XCTAssertEqual(store.diskOverride?["HCISkipAuth"] as? Bool, false)
        clock.advance(60)
        XCTAssertEqual(lease.phase, .active)
        XCTAssertEqual(store.fileRepairs, 1)
        XCTAssertEqual(store.writes, count)
        XCTAssertEqual(store.reloads.count, reloads + 1)
        lease.stop()
    }

    func testConflictingCacheAndDiskAreRepairedIndependently() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        try config.confirm()
        let count = store.writes
        let protected = store.values
        store.values?["HCIFileTraces"] = true
        store.values?["HCISkipAuth"] = true
        store.diskOverride = store.values
        try config.confirm()
        try config.confirm()
        XCTAssertEqual(store.diskOverride as NSDictionary?, protected as NSDictionary?)
        XCTAssertEqual(store.values as NSDictionary?, protected as NSDictionary?)
        XCTAssertEqual(store.fileRepairs, 1)
        XCTAssertEqual(store.writes, count + 1)
        XCTAssertNil(store.rule)
    }

    func testIncompatibleFileAndCacheAreNeverMerged() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        try config.confirm()
        let count = store.writes
        store.diskOverride = store.values
        store.diskOverride?["HCIFileTraces"] = true
        store.diskOverride?["HCISkipAuth"] = true
        store.diskOverride?["other"] = "new setting"
        XCTAssertThrowsError(try config.confirm())
        XCTAssertEqual(store.fileRepairs, 0)
        XCTAssertEqual(store.writes, count)
    }

    func testPriorityCannotOverrideUnverifiedOrConcurrentChanges() throws {
        let changes: [(Store) -> Void] = [
            { $0.values?["HCILiveTraces"] = false },
            { $0.values?["HIDTrace"] = nil },
            { $0.values?["HCISkipAuth"] = 1 },
            { $0.cacheOnly = true },
            { $0.journal = nil },
            { $0.concurrentChange = ["other": "new"] }
        ]
        for change in changes {
            let store = Store()
            let config = SiriLiveConfiguration(store: store)
            try config.prepare()
            try activate(config)
            try config.confirm()
            let count = store.writes
            store.values?["HCIFileTraces"] = true
            store.values?["HCISkipAuth"] = true
            change(store)
            XCTAssertThrowsError(try config.confirm())
            XCTAssertEqual(store.writes, count)
        }
    }

    func testLeaseRetriesOneMatchingCollisionButDoesNotLoopOrIgnoreOwnerLoss() throws {
        enum Collision { case once, persistent, ownerLost }
        for collision in [Collision.once, .persistent, .ownerLost] {
            let store = Store()
            let config = SiriLiveConfiguration(store: store)
            try config.prepare()
            try activate(config)
            var failures = 0
            let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: {
                collision != .ownerLost || store.fileRepairs == 0
            }, remotesUnchanged: { true }, confirm: {
                try config.confirm()
            }, onFailure: { _ in failures += 1 })
            try lease.seal()
            store.values?["HCIFileTraces"] = true
            store.values?["HCISkipAuth"] = true
            store.changeDuringReload = store.values
            store.beforeFileCommit = { [weak store] in
                if collision == .once && store?.fileRepairs == 1 { store?.changeDuringReload = nil }
            }
            clock.advance(60)
            XCTAssertEqual(store.fileRepairs, collision == .ownerLost ? 1 : 2)
            XCTAssertEqual(lease.phase, collision == .once ? .active : .stopped)
            XCTAssertEqual(failures, collision == .once ? 0 : 1)
            lease.stop()
        }
    }

    func testProtectionFailsClosedIfAnotherWriterWinsDuringReload() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        try config.confirm()
        store.values?["HCIFileTraces"] = true
        store.values?["HCISkipAuth"] = true
        store.changeDuringReload = store.values
        let count = store.writes
        XCTAssertThrowsError(try config.confirm())
        try restore(config)
        XCTAssertEqual(store.writes, count + 1)
    }

    func testSayAllRestartWithThreeReplacementsKeepsTheSameConfirmedSession() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        var notify: (() -> Void)?
        let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { true },
                                  remotesUnchanged: { true }, confirm: { try config.confirm() },
                                  observeChange: { change in
            notify = { change() }
            return { notify = nil }
        }, onFailure: { XCTFail("Confirmed session stopped: \($0)") })
        try lease.seal()
        let owner = try XCTUnwrap(store.journal?.owner)
        let protected = try XCTUnwrap(store.values)
        var conflict = protected
        conflict["HCIFileTraces"] = true
        conflict["HCISkipAuth"] = true
        func replace() {
            store.diskOverride = conflict
            notify?()
        }
        // Earlier launch, then the 18:48:13, :19 and :20 burst in the same session.
        replace()
        clock.advance(83 * 60)
        replace()
        clock.advance(6.15)
        replace()
        clock.advance(0.76)
        replace()
        clock.advance(6)
        XCTAssertEqual(lease.phase, .active)
        XCTAssertEqual(store.journal?.owner, owner)
        XCTAssertEqual(store.fileRepairs, 4)
        XCTAssertEqual(store.diskOverride as NSDictionary?, protected as NSDictionary)
        XCTAssertNil(store.rule)
        lease.stop()
    }

    func testBurstIsCoalescedAndOnlyTheLatestMatchingSnapshotIsRepaired() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        var notify: (() -> Void)?
        let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { true },
                                  remotesUnchanged: { true }, confirm: { try config.confirm() },
                                  observeChange: { change in
            notify = { change() }
            return { notify = nil }
        }, onFailure: { XCTFail("Lost session: \($0)") })
        try lease.seal()
        let protected = try XCTUnwrap(store.values)
        var conflict = protected
        conflict["HCIFileTraces"] = true
        conflict["HCISkipAuth"] = true
        for _ in 0..<10 {
            let count = store.fileRepairs
            store.values = conflict
            store.diskOverride = conflict
            try XCTUnwrap(notify)()
            XCTAssertEqual(store.fileRepairs, count + 1)
            for _ in 0..<20 {
                store.diskOverride = conflict
                notify?()
                clock.advance(0.04)
            }
            XCTAssertEqual(store.fileRepairs, count + 1)
            clock.advance(0.2)
            XCTAssertEqual(store.fileRepairs, count + 2)
            XCTAssertEqual(store.diskOverride as NSDictionary?, protected as NSDictionary)
            XCTAssertEqual(store.values as NSDictionary?, protected as NSDictionary)
            XCTAssertEqual(lease.phase, .active)
        }
        let completed = store.fileRepairs
        clock.advance(60)
        XCTAssertEqual(store.fileRepairs, completed)
        lease.stop()
    }

    func testFollowUpNeverRepairsAfterStopOrIfTheReplacementIsIncompatible() throws {
        for stop in [true, false] {
            let store = Store()
            let config = SiriLiveConfiguration(store: store)
            try config.prepare()
            try activate(config)
            var notify: (() -> Void)?
            var failures = 0
            let lease = SiriLiveLease(schedule: clock.schedule, ownerIsValid: { true },
                                      remotesUnchanged: { true }, confirm: { try config.confirm() },
                                      observeChange: { change in
                notify = { change() }
                return { notify = nil }
            }, onFailure: { _ in failures += 1 })
            try lease.seal()
            store.values?["HCIFileTraces"] = true
            store.values?["HCISkipAuth"] = true
            let conflict = store.values
            try XCTUnwrap(notify)()
            store.values = conflict
            if stop { lease.stop() }
            else { store.values?["RawAudioTrace"] = false }
            clock.advance(6)
            XCTAssertEqual(lease.phase, .stopped)
            XCTAssertEqual(failures, stop ? 0 : 1)
            XCTAssertEqual(store.fileRepairs, 1)
        }
    }

    func testAnotherClientsSessionIsNeverReappliedOrPartiallyDisabled() throws {
        let store = Store()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try activate(config)
        try config.confirm()
        let count = store.writes
        store.values?["HCIFileTraces"] = true
        let changed = store.values as NSDictionary?
        XCTAssertThrowsError(try config.confirm())
        try restore(config)
        XCTAssertEqual(store.writes, count)
        XCTAssertEqual(store.values as NSDictionary?, changed)
        XCTAssertNil(store.journal)
    }
}
