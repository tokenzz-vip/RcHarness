import Foundation
import XCTest
@testable import RcHarness

@MainActor
final class SharedCatalogTests: XCTestCase {
    // Device identity and button layout only. Platform support is tracked separately.
    private struct Remote: Encodable {
        let id, model, shortName: String
        let vendorID, productID: Int?
        let bluetoothNames, bluetoothNameFragments, voiceModelNumbers: [String]
        let inputs: [String]
        let artwork: String
    }

    func testRemoteCatalog() throws {
        struct Catalog: Encodable {
            let version = 1
            let remotes: [Remote]
        }
        let remotes = RemoteProfiles.all.map { profile in
            Remote(id: profile.id, model: profile.model, shortName: profile.shortName,
                   vendorID: profile.vendorID, productID: profile.productID,
                   bluetoothNames: profile.bluetoothNames.sorted(),
                   bluetoothNameFragments: profile.bluetoothNameFragments,
                   voiceModelNumbers: profile.voiceModelNumbers.sorted(),
                   inputs: profile.inputs.map(\.rawValue), artwork: profile.artwork.assetName)
        }
        try check(Catalog(remotes: remotes), at: "shared/devices/remotes.json")
    }

    func testPhrasePresets() throws {
        struct Presets: Encodable {
            let version = 1
            let phrases: [SavedPhrase]
        }
        try check(Presets(phrases: DefaultPhrases.all), at: "shared/presets/phrases.json")
    }

    private func check(_ catalog: some Encodable, at path: String) throws {
        let url = TestPaths.repository.appendingPathComponent(path)
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        let expected = try encoder.encode(catalog)
        if ProcessInfo.processInfo.environment["RC_HARNESS_EXPORT_SHARED"] == "1" {
            try (expected + Data([0x0A])).write(to: url, options: .atomic)
        }

        let hint = "从仓库根目录运行 RC_HARNESS_EXPORT_SHARED=1 swift test --package-path apps/macos --filter SharedCatalogTests"
        do {
            // Ignore formatting and key order, but preserve the order of buttons and presets.
            let actual = try JSONSerialization.jsonObject(with: Data(contentsOf: url))
            let reference = try JSONSerialization.jsonObject(with: expected)
            let normalized = try JSONSerialization.data(withJSONObject: actual, options: .sortedKeys)
            let baseline = try JSONSerialization.data(withJSONObject: reference, options: .sortedKeys)
            XCTAssertEqual(normalized, baseline, "\(path) 与内置数据不一致。\(hint)")
        } catch {
            XCTFail("无法读取 \(path)（\(error)）。\(hint)")
        }
    }
}
