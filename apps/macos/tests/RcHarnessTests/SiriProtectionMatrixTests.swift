import Foundation
import SiriRemoteSupport
import XCTest

@MainActor
final class SiriProtectionMatrixTests: XCTestCase {
    private typealias Traces = [String: Any]
    private let protected = [
        "StackDebugEnabled": true, "HCILiveTraces": true, "RawAudioTrace": true,
        "HIDTrace": true, "HCIFileTraces": false, "HCISkipAuth": false
    ]
    private var conflict: [String: Bool] { protected.mapValues { _ in true } }

    private final class Store: SiriLiveConfiguration.Store {
        var journal: SiriLiveJournal?
        var rule: SiriLiveJournal?
        var cache: Traces?
        var disk: Traces?
        var cacheWrites = 0
        var fileWrites = 0
        var reloads = 0

        func read() -> SiriLiveJournal? { journal }
        func save(_ value: SiriLiveJournal?) { journal = value }
        func register(_ value: SiriLiveJournal) { rule = value }
        func ownsRule(_ value: SiriLiveJournal) -> Bool { rule?.owner == value.owner }
        func removeRule(_ value: SiriLiveJournal) { rule = nil }
        func traces() -> Traces? { cache }
        func persistedTraces() -> Traces? { disk }
        func reload() { reloads += 1 }

        func apply(_ values: Traces?, replacing expected: Traces?, persisted: Traces?) {
            XCTAssertEqual(cache as NSDictionary?, expected as NSDictionary?)
            XCTAssertEqual(disk as NSDictionary?, persisted as NSDictionary?)
            cacheWrites += 1
            cache = values
            // Simulate immediate flush during setup, independent sources afterwards.
            if rule != nil { disk = values }
            reload()
        }

        func protectFile(replacing expected: Traces, for reason: SiriLiveTraceFile.Reason,
                         recheck: () throws -> Void) throws {
            XCTAssertEqual(disk as NSDictionary?, expected as NSDictionary)
            try recheck()
            fileWrites += 1
            disk?["HCIFileTraces"] = false
            disk?["HCISkipAuth"] = false
        }
    }

    private func confirmed(_ store: Store) throws -> SiriLiveConfiguration {
        let clock = TestClock()
        let config = SiriLiveConfiguration(store: store)
        try config.prepare()
        try config.activate(schedule: clock.schedule) { XCTFail("Setup failed: \($0)") }
        try config.confirm()
        clock.advance(60)
        try config.confirm()
        XCTAssertNil(store.rule)
        store.cacheWrites = 0
        store.fileWrites = 0
        store.reloads = 0
        return config
    }

    func testOnlyFourOf4096BooleanPairsCanKeepTheSession() throws {
        let keys = protected.keys.sorted()
        let snapshots: [[String: Bool]] = (0..<(1 << keys.count)).map { mask in
            Dictionary(uniqueKeysWithValues: keys.enumerated().map { bit, key in
                (key, mask & (1 << bit) != 0)
            })
        }
        let valid = [protected, conflict]
        let store = Store()
        let config = try confirmed(store)
        var rejected = 0
        for cache in snapshots {
            for disk in snapshots where !valid.contains(cache) || !valid.contains(disk) {
                store.cache = cache
                store.disk = disk
                XCTAssertThrowsError(try config.confirm(), "cache=\(cache), disk=\(disk)")
                rejected += 1
            }
        }
        XCTAssertEqual(rejected, 4092)
        XCTAssertEqual(store.cacheWrites + store.fileWrites + store.reloads, 0)

        for cache in valid {
            for disk in valid {
                let fresh = Store()
                let session = try confirmed(fresh)
                let owner = try XCTUnwrap(fresh.journal?.owner)
                fresh.cache = cache
                fresh.disk = disk
                try session.confirm()
                try session.confirm()
                XCTAssertEqual(fresh.cache as NSDictionary?, protected as NSDictionary)
                XCTAssertEqual(fresh.disk as NSDictionary?, protected as NSDictionary)
                XCTAssertEqual(fresh.cacheWrites, cache == conflict ? 1 : 0)
                XCTAssertEqual(fresh.fileWrites, disk == conflict ? 1 : 0)
                XCTAssertEqual(fresh.journal?.owner, owner)
                XCTAssertNil(fresh.rule)
            }
        }
    }

    func testMissingAndNumericFlagsCannotAuthorizeRepairOnEitherSide() throws {
        let store = Store()
        let config = try confirmed(store)
        let malformed: [NSNumber?] = [nil, NSNumber(value: 0), NSNumber(value: 1)]
        for baseline in [protected, conflict] {
            for key in baseline.keys {
                for value in malformed {
                    var invalid: Traces = baseline
                    if let value { invalid[key] = value } else { invalid.removeValue(forKey: key) }
                    for other in [protected, conflict] {
                        store.cache = invalid
                        store.disk = other
                        XCTAssertThrowsError(try config.confirm(), "cache: \(key)")
                        store.cache = other
                        store.disk = invalid
                        XCTAssertThrowsError(try config.confirm(), "disk: \(key)")
                    }
                }
            }
        }
        XCTAssertEqual(store.cacheWrites + store.fileWrites + store.reloads, 0)
    }

    func testMissingOrReplacedOwnerCannotRepairAnySource() throws {
        let store = Store()
        let config = try confirmed(store)
        let other = Store()
        _ = try confirmed(other)
        for journal in [nil, other.journal] {
            store.journal = journal
            for cache in [protected, conflict] {
                for disk in [protected, conflict] {
                    store.cache = cache
                    store.disk = disk
                    XCTAssertThrowsError(try config.confirm())
                }
            }
        }
        XCTAssertEqual(store.cacheWrites + store.fileWrites + store.reloads, 0)
    }
}
