import XCTest
@testable import RcHarness

final class GuardTests: XCTestCase {
    func testScopedMappingReadRequiresExactlyOneMatchingService() throws {
        let id = 0x10009e91a
        let header = "RegistryID  Key                   Value\n"
        let row = "10009e91a   UserKeyMapping   "
        let mapping = RemoteKeyMapping(source: 0x70000003E, destination: 0xC000000E9)
        let data = hidMappingProperty(registryID: id, mappings: [mapping])
        XCTAssertEqual(try RemoteVolumeGuardWorker.decodeMappings(data, registryID: UInt64(id)), [mapping])
        for empty in ["(null)", "(\n)"] {
            XCTAssertEqual(try RemoteVolumeGuardWorker.decodeMappings(
                Data((header + row + empty + "\n").utf8), registryID: UInt64(id)), [])
        }
        for invalid in ["", "10009e91b   UserKeyMapping   (null)", row + "(null)\n" + row + "()",
                        row + "({ HIDKeyboardModifierMappingSrc = 42; })", row + "(invalid)"] {
            XCTAssertThrowsError(try RemoteVolumeGuardWorker.decodeMappings(
                Data((header + invalid).utf8), registryID: UInt64(id)))
        }
    }

    func testVoiceOnlyRestorePreservesAnotherToolsChangesToOrdinaryKeys() {
        let voiceSources = RemoteVolumeSuppression.inactiveVoiceSources(for: RemoteProfiles.xiaomiRC001)
        let original = [RemoteKeyMapping(source: 0x70000003E, destination: 0x700000004),
                        RemoteKeyMapping(source: 0x700000052, destination: 0x700000005)]
        var current = RemoteVolumeSuppression.suppress(original, sources: voiceSources)
        current.removeAll { $0.source == 0x700000052 }
        current.append(.init(source: 0x700000052, destination: 0))
        let restored = RemoteVolumeSuppression.restore(current, original: original, sources: voiceSources)
        XCTAssertTrue(restored.contains(original[0]))
        XCTAssertTrue(restored.contains(.init(source: 0x700000052, destination: 0)), "We never owned the ordinary key")
    }

    func testInactiveVoiceProtectionEndsWhenNativeModeIsSelected() throws {
        for resolvesModel in [false, true] {
            let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: directory) }
            let pipe = Pipe()
            try pipe.fileHandleForWriting.write(contentsOf: Data("mapping\n".utf8))
            let xiaomi = RemoteProfiles.xiaomiRC001
            let original = [RemoteKeyMapping(source: 0x70000003E, destination: 0x700000004),
                            RemoteKeyMapping(source: 0x700000052, destination: 0x700000005)]
            var current = original
            var writes = 0
            var detectedModel: String?
            let worker = RemoteVolumeGuardWorker(directory: directory, input: pipe.fileHandleForReading,
                profiles: [resolvesModel ? xiaomi : RemoteProfiles.googleG9N9N],
                identity: .init(modelNumber: { _ in resolvesModel ? detectedModel : "RC001" })) { arguments in
                switch arguments.first {
                case "list":
                    let match = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(arguments[3].utf8)) as? [String: Int])
                    guard match["VendorID"] == xiaomi.vendorID else { return Data() }
                    let service: [String: Any] = ["type": "service", "IORegistryEntryID": 7,
                        "VendorID": xiaomi.vendorID!, "ProductID": xiaomi.productID!, "LocationID": 42,
                        "PrimaryUsagePage": 1, "PrimaryUsage": 6]
                    return try JSONSerialization.data(withJSONObject: service)
                case "property":
                    if arguments[3] == "--get" {
                        XCTAssertEqual(arguments[4], "UserKeyMapping")
                        return hidMappingProperty(registryID: 7, mappings: current)
                    }
                    writes += 1
                    let body = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(arguments[4].utf8)) as? [String: [[String: UInt64]]])
                    current = try XCTUnwrap(body["UserKeyMapping"]).map {
                        .init(source: $0["HIDKeyboardModifierMappingSrc"]!, destination: $0["HIDKeyboardModifierMappingDst"]!)
                    }
                    if resolvesModel && writes == 1 {
                        XCTAssertTrue(current.contains(.init(source: 0x700000052, destination: 0)))
                        detectedModel = "RC003"
                        try pipe.fileHandleForWriting.write(contentsOf: Data("mapping\n".utf8))
                    } else if writes == (resolvesModel ? 2 : 1) {
                        XCTAssertTrue(current.contains(.init(source: 0x70000003E, destination: 0)))
                        XCTAssertTrue(current.contains(original[1]), "Model resolution must return ordinary keys to native")
                        try pipe.fileHandleForWriting.write(contentsOf: Data("native\n".utf8))
                    } else {
                        XCTAssertEqual(Set(current), Set(original))
                        try pipe.fileHandleForWriting.close()
                    }
                    return Data()
                default: throw NSError(domain: "unexpectedCommand", code: 1)
                }
            }
            XCTAssertTrue(worker.run())
            XCTAssertEqual(writes, resolvesModel ? 3 : 2)
            XCTAssertEqual(Set(current), Set(original))
        }
    }

    func testInactiveXiaomiVoiceKeysAreSuppressedWithoutChangingOtherNativeKeys() throws {
        for profile in [RemoteProfiles.xiaomiRC001, RemoteProfiles.xiaomiRC003, RemoteProfiles.googleG9N9N] {
            let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: directory) }
            let pipe = Pipe()
            try pipe.fileHandleForWriting.write(contentsOf: Data("mapping\n".utf8))
            try pipe.fileHandleForWriting.close()
            let original = [RemoteKeyMapping(source: 0x700000052, destination: 0x700000004)]
            var current = [1: original, 2: original]
            var writes: [Int] = []
            let worker = RemoteVolumeGuardWorker(directory: directory, input: pipe.fileHandleForReading,
                profiles: [profile], identity: .init(modelNumber: { $0 == 1 ? "RC001" : "RC003" })) { arguments in
                switch arguments.first {
                case "list":
                    return try [1, 2].reduce(into: Data()) { data, id in
                        let record: [String: Any] = ["type": "service", "IORegistryEntryID": id,
                            "VendorID": RemoteProfiles.xiaomiRC001.vendorID!, "ProductID": RemoteProfiles.xiaomiRC001.productID!, "LocationID": id,
                            "PrimaryUsagePage": 1, "PrimaryUsage": 6]
                        data.append(try JSONSerialization.data(withJSONObject: record))
                        data.append(0x0A)
                    }
                case "property":
                    let match = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(arguments[2].utf8)) as? [String: Int])
                    let id = try XCTUnwrap(match["LocationID"])
                    if arguments[3] == "--get" {
                        XCTAssertEqual(arguments[4], "UserKeyMapping")
                        return hidMappingProperty(registryID: id, mappings: try XCTUnwrap(current[id]))
                    }
                    writes.append(id)
                    let body = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(arguments[4].utf8)) as? [String: [[String: UInt64]]])
                    current[id] = try XCTUnwrap(body["UserKeyMapping"]).map {
                        .init(source: $0["HIDKeyboardModifierMappingSrc"]!, destination: $0["HIDKeyboardModifierMappingDst"]!)
                    }
                    if writes.filter({ $0 == id }).count == 1 {
                        XCTAssertTrue(current[id]!.contains(.init(source: 0x70000003E, destination: 0)),
                                      "An inactive Xiaomi's F5 voice key must not reach macOS")
                        let selected = (id == 1 && profile == RemoteProfiles.xiaomiRC001)
                            || (id == 2 && profile == RemoteProfiles.xiaomiRC003)
                        if !selected {
                            XCTAssertTrue(current[id]!.contains(original[0]), "Keep inactive direction keys native")
                            XCTAssertFalse(current[id]!.contains(.init(source: 0x700000052, destination: 0)))
                        }
                    }
                    return Data()
                default: throw NSError(domain: "unexpectedCommand", code: 1)
                }
            }
            XCTAssertTrue(worker.run())
            XCTAssertEqual(writes.filter { $0 == 1 }.count, 2, "Protect and restore RC001's voice key")
            XCTAssertEqual(writes.filter { $0 == 2 }.count, 2, "Protect and restore RC003's voice key")
            XCTAssertEqual(current, [1: original, 2: original])
        }
    }

    func testMappingNeverTouchesMouseServiceWithSameRemoteIdentity() throws {
        try checkCompositeDevice(RemoteProfiles.xiaomiRC003)
        try checkCompositeDevice(RemoteProfiles.g10sProBT)
    }

    private func checkCompositeDevice(_ profile: RemoteProfile) throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }

        let pipe = Pipe()
        try pipe.fileHandleForWriting.write(contentsOf: Data("mapping\n".utf8))
        try pipe.fileHandleForWriting.close()
        let original = [RemoteKeyMapping(source: 0x700000052, destination: 0x700000004)]
        var current: [Int: [RemoteKeyMapping]] = [1: original, 2: original]
        var writes: [Int] = []
        var reads: [Int] = []
        let identity = RemoteVolumeGuardWorker.DeviceIdentity(modelNumber: { _ in profile.model },
            productName: { $0 == 1 || $0 == 2 ? profile.model : nil }, transport: { _ in "Bluetooth Low Energy" })
        let worker = RemoteVolumeGuardWorker(directory: directory, input: pipe.fileHandleForReading,
                                             profiles: [profile], identity: identity) { arguments in
            switch arguments.first {
            case "list":
                var records: [[String: Any]] = [
                    ["type": "service", "IORegistryEntryID": 1, "VendorID": profile.vendorID!,
                     "ProductID": profile.productID!, "LocationID": 11, "PrimaryUsagePage": 1, "PrimaryUsage": 6],
                    ["type": "service", "IORegistryEntryID": 2, "VendorID": profile.vendorID!,
                     "ProductID": profile.productID!, "LocationID": 12, "PrimaryUsagePage": 1, "PrimaryUsage": 2],
                ]
                if profile.adapter == .g10sProBT {
                    // The G10 service inherits its name from the provider.
                    // Neither another named keyboard nor an anonymous one
                    // with the same VID/PID may receive its suppression map.
                    for id in [3, 4, 5] {
                        var keyboard = records[0]
                        keyboard["IORegistryEntryID"] = id
                        keyboard["LocationID"] = id + 10
                        if id == 3 { keyboard["Product"] = "T1-Remote" }
                        if id == 5 {
                            keyboard["Product"] = profile.model
                            keyboard["Transport"] = "USB"
                        }
                        records.append(keyboard)
                        current[id] = original
                    }
                }
                return try records.reduce(into: Data()) { data, record in
                    data.append(try JSONSerialization.data(withJSONObject: record))
                    data.append(0x0A)
                }
            case "property":
                let match = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(arguments[2].utf8)) as? [String: Int])
                let id = try XCTUnwrap(match["LocationID"]) - 10
                if arguments[3] == "--get" {
                    reads.append(id)
                    XCTAssertEqual(arguments[4], "UserKeyMapping")
                    return hidMappingProperty(registryID: id, mappings: try XCTUnwrap(current[id]))
                }
                writes.append(id)
                let body = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(arguments[4].utf8)) as? [String: [[String: UInt64]]])
                current[id] = try XCTUnwrap(body["UserKeyMapping"]).map {
                    RemoteKeyMapping(source: $0["HIDKeyboardModifierMappingSrc"]!, destination: $0["HIDKeyboardModifierMappingDst"]!)
                }
                return Data()
            default:
                throw NSError(domain: "unexpectedCommand", code: 1)
            }
        }

        XCTAssertTrue(worker.run())
        XCTAssertEqual(reads, [1, 1, 1, 1], "Read only the matched keyboard, before and after each write")
        XCTAssertEqual(writes, [1, 1], "Only the keyboard service may receive temporary mappings")
        XCTAssertEqual(current[1], original)
        XCTAssertEqual(current[2], original)
    }

    func testUnmatchedServiceRetriesBackOffInsteadOfPollingForever() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let pipe = Pipe()
        let lock = NSLock()
        var listCalls = 0
        // LocationID is missing, so the guard can never write a safe mapping.
        let service = Data(#"{"type":"service","IORegistryEntryID":7,"VendorID":10007,"ProductID":12984}"#.utf8)
        let worker = RemoteVolumeGuardWorker(
            directory: directory, input: pipe.fileHandleForReading,
            retryMilliseconds: 5, maximumRetryMilliseconds: 40,
            profiles: [RemoteProfiles.xiaomiRC003]
        ) { arguments in
            if arguments.first == "list" {
                lock.lock(); listCalls += 1; lock.unlock()
                return service
            }
            XCTFail("An unidentified service must not trigger a mapping read or write")
            throw NSError(domain: "unexpectedCommand", code: 1)
        }
        let finished = expectation(description: "guard exits on EOF")
        // The worker is confined to this background thread until it returns.
        nonisolated(unsafe) let backgroundWorker = worker
        Thread.detachNewThread {
            backgroundWorker.run()
            finished.fulfill()
        }
        try pipe.fileHandleForWriting.write(contentsOf: Data("mapping\n".utf8))
        Thread.sleep(forTimeInterval: 0.4)
        try pipe.fileHandleForWriting.close()
        wait(for: [finished], timeout: 5)
        lock.lock(); defer { lock.unlock() }
        // Without backoff a 5 ms retry would list services about 80 times.
        XCTAssertGreaterThan(listCalls, 2)
        XCTAssertLessThan(listCalls, 20)
    }

    func testUninstallCommandOnlyTouchesTheFixedDriverPath() {
        let command = RemoteMicrophoneInstallation.uninstallationCommand()
        XCTAssertTrue(command.contains("'/Library/Audio/Plug-Ins/HAL/RcHarnessMicrophone.driver'"))
        XCTAssertEqual(command.components(separatedBy: "/bin/rm -rf").count, 2)
        XCTAssertTrue(command.contains("killall -TERM coreaudiod"))
    }

    func testEOFRestoreRetriesATransientHidutilFailure() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let pipe = Pipe()
        try pipe.fileHandleForWriting.write(contentsOf: Data("mapping\n".utf8))
        try pipe.fileHandleForWriting.close()
        let service: [String: Any] = ["type": "service", "IORegistryEntryID": 7,
            "VendorID": 10007, "ProductID": 12984, "LocationID": 42,
            "PrimaryUsagePage": 1, "PrimaryUsage": 6]
        let original = [RemoteKeyMapping(source: 0x700000052, destination: 0x700000004)]
        var current = original
        var writes = 0
        let worker = RemoteVolumeGuardWorker(directory: directory, input: pipe.fileHandleForReading,
            retryMilliseconds: 1, maximumRetryMilliseconds: 2,
            profiles: [RemoteProfiles.xiaomiRC003], retryTiming: .init(pause: { _ in })) { arguments in
            switch arguments.first {
            case "list":
                return try JSONSerialization.data(withJSONObject: service)
            case "property":
                if arguments[3] == "--get" {
                    XCTAssertEqual(arguments[4], "UserKeyMapping")
                    return hidMappingProperty(registryID: 7, mappings: current)
                }
                writes += 1
                if writes == 2 { throw NSError(domain: "transient", code: 1) }
                let body = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(arguments[4].utf8)) as? [String: [[String: UInt64]]])
                current = try XCTUnwrap(body["UserKeyMapping"]).map {
                    RemoteKeyMapping(source: $0["HIDKeyboardModifierMappingSrc"]!, destination: $0["HIDKeyboardModifierMappingDst"]!)
                }
                return Data()
            default: throw NSError(domain: "unexpected", code: 1)
            }
        }
        worker.run()
        XCTAssertGreaterThanOrEqual(writes, 3)
        XCTAssertEqual(current, original)
    }
}
