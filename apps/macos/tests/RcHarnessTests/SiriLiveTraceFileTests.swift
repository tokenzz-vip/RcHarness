import Foundation
import SiriRemoteSupport
import XCTest

@MainActor
final class SiriLiveTraceFileTests: XCTestCase {
    private let manager = FileManager.default
    private let conflict: [String: Any] = [
        "StackDebugEnabled": true, "HCILiveTraces": true, "HIDTrace": true,
        "RawAudioTrace": true, "HCISkipAuth": true, "HCIFileTraces": true, "custom": "preserved"
    ]

    private func fixture() throws -> URL {
        let directory = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try manager.createDirectory(at: directory, withIntermediateDirectories: false)
        addTeardownBlock { try FileManager.default.removeItem(at: directory) }
        let url = directory.appendingPathComponent("test.plist")
        try encode(conflict).write(to: url, options: .atomic)
        return url
    }

    private func encode(_ flags: [String: Any]) throws -> Data {
        try PropertyListSerialization.data(fromPropertyList: [
            SiriDiagnosticSettings.traces: flags, "other": ["a", "b"]
        ], format: .xml, options: 0)
    }

    func testChangesOnlyTwoFlagsAndPreservesFilePermissionsAndFormat() throws {
        let url = try fixture()
        try manager.setAttributes([.posixPermissions: 0o640], ofItemAtPath: url.path)
        try SiriLiveTraceFile.protect(at: url, replacing: conflict) {}
        var expected = conflict
        expected["HCIFileTraces"] = false
        expected["HCISkipAuth"] = false
        XCTAssertEqual(try Data(contentsOf: url), try encode(expected))
        let attrs = try manager.attributesOfItem(atPath: url.path)
        XCTAssertEqual(attrs[.posixPermissions] as? Int, 0o640)
    }

    func testClosingSetupAndCorrectingExternalChangesRequireDifferentFileTracingFlags() throws {
        let url = try fixture()
        XCTAssertThrowsError(try SiriLiveTraceFile.protect(at: url, replacing: conflict, for: .closeSetup) {})
        var setup = conflict
        setup["HCIFileTraces"] = false
        try encode(setup).write(to: url, options: .atomic)
        XCTAssertThrowsError(try SiriLiveTraceFile.protect(at: url, replacing: setup) {})
        try SiriLiveTraceFile.protect(at: url, replacing: setup, for: .closeSetup) {}
        setup["HCISkipAuth"] = false
        XCTAssertEqual(try Data(contentsOf: url), try encode(setup))
        XCTAssertThrowsError(try SiriLiveTraceFile.protect(at: url, replacing: setup, for: .closeSetup) {})
    }

    func testReplacementWithIdenticalBytesOrNewSettingsDuringRecheckIsNotOverwritten() throws {
        let url = try fixture()
        let original = try Data(contentsOf: url)
        for replacement in [original, try encode(["other": true])] {
            XCTAssertThrowsError(try SiriLiveTraceFile.protect(at: url, replacing: conflict) {
                try replacement.write(to: url, options: .atomic)
            })
            XCTAssertEqual(try Data(contentsOf: url), replacement)
        }
        XCTAssertEqual(try manager.contentsOfDirectory(atPath: url.deletingLastPathComponent().path), ["test.plist"])
    }

    func testRejectsNumericFlagsEvenWhenFoundationComparesThemEqualToBooleans() throws {
        let url = try fixture()
        var malformed = conflict
        malformed["HCISkipAuth"] = 1
        let bytes = try encode(malformed)
        try bytes.write(to: url, options: .atomic)
        XCTAssertThrowsError(try SiriLiveTraceFile.protect(at: url, replacing: conflict) {})
        XCTAssertEqual(try Data(contentsOf: url), bytes)
    }

    func testRejectsLinksAndUntrustedPermissions() throws {
        let url = try fixture()
        let link = url.appendingPathExtension("link")
        let original = try Data(contentsOf: url)
        try manager.createSymbolicLink(at: link, withDestinationURL: url)
        XCTAssertThrowsError(try SiriLiveTraceFile.protect(at: link, replacing: conflict) {})
        try manager.removeItem(at: link)
        try manager.linkItem(at: url, to: link)
        XCTAssertThrowsError(try SiriLiveTraceFile.protect(at: url, replacing: conflict) {})
        try manager.removeItem(at: link)
        try manager.setAttributes([.posixPermissions: 0o666], ofItemAtPath: url.path)
        XCTAssertThrowsError(try SiriLiveTraceFile.protect(at: url, replacing: conflict) {})
        XCTAssertEqual(try Data(contentsOf: url), original)
    }
}
