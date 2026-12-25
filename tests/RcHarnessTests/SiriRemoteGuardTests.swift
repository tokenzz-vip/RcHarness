import IOKit.hid
import XCTest
@testable import RcHarness

final class SiriRemoteGuardTests: XCTestCase {
    func testUnavailablePeerPreventsModelWideSuppressionWithoutClosingExclusiveOwners() {
        let opened: [Int: SiriButtonAccess] = [1: .exclusive, 2: .shared]
        XCTAssertTrue(SiriButtonAccess.sharedToRelease(opened: opened, matchingCount: 2).isEmpty)
        XCTAssertEqual(SiriButtonAccess.sharedToRelease(opened: opened, matchingCount: 3), [2])
        XCTAssertTrue(SiriButtonAccess.sharedToRelease(opened: [1: .exclusive], matchingCount: 2).isEmpty)
    }

    @MainActor
    func testOnlySelectedSiriButtonsCanBeSeized() throws {
        let profiles = [RemoteProfiles.siriRemote2, RemoteProfiles.siriRemote3, RemoteProfiles.siriRemote4]
        for selected in profiles {
            for profile in profiles {
                let buttons = try XCTUnwrap(profile.hidMatching.first as? [String: Int])
                for properties in [buttons, profile.siriTouchMatching, profile.siriAudioMatching,
                                   profile.siriManagementMatching].compactMap({ $0 }) {
                    var flags: [IOOptionBits] = []
                    let result = SiriButtonAccess.open(profile: selected, mapping: true,
                        property: { properties[$0] }, attempt: { flags.append($0); return kIOReturnSuccess })
                    if profile.id == selected.id && properties == buttons {
                        XCTAssertEqual(result, .exclusive)
                        XCTAssertEqual(flags, [IOOptionBits(kIOHIDOptionsTypeSeizeDevice)])
                    } else {
                        XCTAssertNil(result)
                        XCTAssertTrue(flags.isEmpty)
                    }
                }
            }
        }
    }

    @MainActor
    func testSiriButtonsUseSharedAccessInNativeModeOrWhenExclusiveAccessIsDenied() throws {
        let profile = RemoteProfiles.siriRemote3
        let buttons = try XCTUnwrap(profile.hidMatching.first as? [String: Int])
        for mapping in [true, false] {
            var flags: [IOOptionBits] = []
            let result = SiriButtonAccess.open(profile: profile, mapping: mapping, property: { buttons[$0] }) {
                flags.append($0)
                return $0 == 0 ? kIOReturnSuccess : kIOReturnNotPrivileged
            }
            XCTAssertEqual(result, .shared)
            XCTAssertEqual(flags, mapping ? [IOOptionBits(kIOHIDOptionsTypeSeizeDevice), 0] : [0])
        }
        XCTAssertNil(SiriButtonAccess.open(profile: profile, mapping: true, property: { buttons[$0] },
                                           attempt: { _ in kIOReturnNotPrivileged }))
    }

    /// The button service has no LocationID, even though its underlying device does.
    private final class Buttons {
        let profile = RemoteProfiles.siriRemote3
        let original = [RemoteKeyMapping(source: 0xC000000E9, destination: 0x700000004)]
        var current: [RemoteKeyMapping]
        var physicalID: String? = "test-remote"
        var matches = [7]
        var writes: [[RemoteKeyMapping]] = []
        var dumps = 0
        var loseIdentityAfterWrite = false

        init() { current = original }

        func execute(_ arguments: [String]) throws -> Data {
            switch arguments[0] {
            case "list":
                let query = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(arguments[3].utf8)) as? [String: Any])
                guard query["ProductID"] as? Int == profile.productID else { return Data() }
                let ids = query["PhysicalDeviceUniqueID"] == nil ? [7] : matches
                return try ids.reduce(into: Data()) { data, id in
                    var service = profile.hidMatching[0]
                    service["type"] = "service"
                    service["IORegistryEntryID"] = id
                    data.append(try JSONSerialization.data(withJSONObject: service))
                    data.append(0x0A)
                }
            case "dump":
                dumps += 1
                let entries = current.map { ["Src": $0.source, "Dst": $0.destination] }
                let record: [String: Any] = ["IORegistryEntryID": 7, "ServiceFilterDebug": [
                    ["name": "com.apple.iokit.hid.IOHIDKeyboardFilter", "plugin": ["UserKeyMapping": entries]]
                ]]
                return try PropertyListSerialization.data(fromPropertyList: ["ServiceRecords": [record]], format: .xml, options: 0)
            case "property":
                var expected = profile.hidMatching[0]
                expected["PhysicalDeviceUniqueID"] = "test-remote"
                let query = try JSONSerialization.jsonObject(with: Data(arguments[2].utf8)) as? NSDictionary
                XCTAssertEqual(query, expected as NSDictionary)
                let body = try JSONDecoder().decode([String: [[String: UInt64]]].self, from: Data(arguments[4].utf8))
                current = try XCTUnwrap(body["UserKeyMapping"]).map {
                    RemoteKeyMapping(source: $0["HIDKeyboardModifierMappingSrc"]!, destination: $0["HIDKeyboardModifierMappingDst"]!)
                }
                writes.append(current)
                if loseIdentityAfterWrite { physicalID = nil }
                return Data()
            default: throw NSError(domain: "unexpectedCommand", code: 1)
            }
        }

        func run(in directory: URL, mapping: Bool = true, commands: String = "mapping\n") throws -> Bool {
            let pipe = Pipe()
            if mapping { try pipe.fileHandleForWriting.write(contentsOf: Data(commands.utf8)) }
            try pipe.fileHandleForWriting.close()
            return RemoteVolumeGuardWorker(directory: directory, input: pipe.fileHandleForReading,
                profiles: [mapping ? profile : RemoteProfiles.googleG9N9N], retryTiming: .init(pause: { _ in }),
                identity: .init(modelNumber: { _ in nil }, physicalID: { $0 == 7 ? self.physicalID : nil }),
                hidutil: execute).run()
        }
    }

    private func temporaryDirectory() throws -> URL {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: directory) }
        return directory
    }

    func testButtonsWithoutLocationUsePhysicalIdentityForSuppressionAndRestore() throws {
        let buttons = Buttons()
        XCTAssertTrue(try buttons.run(in: temporaryDirectory()))
        let sources = RemoteVolumeSuppression.sources(for: buttons.profile)
        XCTAssertEqual(buttons.writes, [RemoteVolumeSuppression.suppress(buttons.original, sources: sources), buttons.original])
    }

    func testExclusiveSiriButtonsSkipSystemWideDumpsAndKeyWrites() throws {
        let buttons = Buttons()
        XCTAssertTrue(try buttons.run(in: temporaryDirectory(), commands: "mapping\nexclusiveSiri\n"))
        XCTAssertEqual(buttons.dumps, 0)
        XCTAssertTrue(buttons.writes.isEmpty)
    }

    func testSharedFallbackStillVerifiesAndRestoresTheOriginalMapping() throws {
        let buttons = Buttons()
        XCTAssertTrue(try buttons.run(in: temporaryDirectory(), commands: "exclusiveSiri\nmapping\n"))
        XCTAssertEqual(buttons.dumps, 4)
        XCTAssertEqual(buttons.writes.count, 2)
        XCTAssertEqual(buttons.current, buttons.original)
    }

    func testMissingAmbiguousOrReplacedServiceNeverReceivesMapping() throws {
        for (physicalID, matches) in [(nil, [7]), ("", [7]), ("test-remote", [7, 8]), ("test-remote", [8])] {
            let buttons = Buttons()
            buttons.physicalID = physicalID
            buttons.matches = matches
            XCTAssertTrue(try buttons.run(in: temporaryDirectory()))
            XCTAssertTrue(buttons.writes.isEmpty)
        }
    }

    func testLostIdentityRetainsJournalForRecoveryWithoutPersistingPhysicalID() throws {
        let buttons = Buttons()
        let directory = try temporaryDirectory()
        buttons.loseIdentityAfterWrite = true
        XCTAssertFalse(try buttons.run(in: directory))
        XCTAssertEqual(buttons.writes.count, 1)
        let journal = directory.appendingPathComponent("remote-volume-restore.json")
        XCTAssertFalse(try String(contentsOf: journal, encoding: .utf8).contains("test-remote"))
        buttons.physicalID = "test-remote"
        XCTAssertTrue(try buttons.run(in: directory, mapping: false))
        XCTAssertEqual(buttons.writes.count, 2)
        XCTAssertEqual(buttons.current, buttons.original)
    }
}
