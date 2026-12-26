import XCTest
import SiriRemoteSupport
@testable import RcHarness

final class SiriRemoteSelectionTests: XCTestCase {
    private let second = SiriRemoteSource(productID: SiriRemoteProfile.second.rawValue, physicalID: "a", address: "11:22:33:44:55:66")
    private let third = SiriRemoteSource(productID: SiriRemoteProfile.third.rawValue, physicalID: "b", address: "11:22:33:44:55:77")
    private let sibling = SiriRemoteSource(productID: SiriRemoteProfile.third.rawValue, physicalID: "c", address: "11:22:33:44:55:88")
    private let fourth = SiriRemoteSource(productID: SiriRemoteProfile.fourth.rawValue, physicalID: "d", address: "11:22:33:44:55:99")

    func testActivationSnapshotIncludesEveryConnectedGenerationAndSibling() {
        let devices = [second, third, sibling, fourth]
        for selected in devices {
            XCTAssertEqual(SiriRemoteSource.liveSources(product: selected.productID, in: [selected]), [selected])
            XCTAssertEqual(SiriRemoteSource.liveSources(product: selected.productID, in: devices), Set(devices))
        }
    }

    func testActivationDetectsChangesToThePhysicalSet() throws {
        let session = try XCTUnwrap(SiriRemoteSource.liveSources(product: second.productID, in: [second, third, sibling]))
        XCTAssertEqual(SiriRemoteSource.liveSources(product: third.productID, in: [sibling, second, third]), session)
        for changed in [[second, third], [third, sibling], [second, third, sibling, fourth], [fourth, third, sibling]] {
            XCTAssertNotEqual(SiriRemoteSource.liveSources(product: third.productID, in: changed), session)
        }
        XCTAssertNil(SiriRemoteSource.liveSources(product: fourth.productID, in: [second, third]))
        XCTAssertNil(SiriRemoteSource.liveSources(product: second.productID, in: []))
    }

    func testLiveControlFollowsCurrentConnectionsAcrossGenerationsAndSameModelReplacements() {
        func selected(_ button: SiriRemoteSource, _ devices: [SiriRemoteSource]) -> SiriRemoteSource? {
            button.liveControl(for: button.productID, in: devices, source: { $0 })
        }
        XCTAssertEqual(selected(fourth, [fourth]), fourth)
        XCTAssertEqual(selected(third, [fourth, third]), third)
        XCTAssertEqual(selected(third, [third]), third)
        XCTAssertEqual(selected(sibling, [third, sibling, second, fourth]), sibling)
        XCTAssertEqual(selected(sibling, [sibling]), sibling)
        XCTAssertNil(selected(third, [sibling]))
        let reconnected = SiriRemoteSource(productID: third.productID, physicalID: "new-interface",
                                           address: third.address)
        XCTAssertEqual(selected(reconnected, [reconnected]), reconnected)
        XCTAssertNil(selected(third, [reconnected]))
        XCTAssertEqual(selected(second, [second, fourth]), second)
    }

    func testLiveControlRejectsWrongModelInvalidOrAmbiguousSources() {
        func selected(_ button: SiriRemoteSource, _ devices: [SiriRemoteSource]) -> SiriRemoteSource? {
            button.liveControl(for: third.productID, in: devices, source: { $0 })
        }
        XCTAssertNil(selected(third, []))
        XCTAssertNil(selected(fourth, [third, fourth]))
        XCTAssertNil(selected(third, [third, third]))
        let collision = SiriRemoteSource(productID: fourth.productID, physicalID: "collision", address: third.address)
        XCTAssertNil(selected(third, [third, collision]))
        let noAddress = SiriRemoteSource(productID: third.productID, physicalID: third.physicalID, address: nil)
        XCTAssertNil(selected(third, [noAddress]))
        let unknown = SiriRemoteSource(productID: -1, physicalID: "other", address: third.address)
        XCTAssertNil(unknown.liveControl(for: -1, in: [unknown], source: { $0 }))
    }

    func testLiveSelectionRejectsAmbiguousAddressesAcrossGenerations() {
        XCTAssertNil(SiriRemoteSource.liveSources(product: third.productID, in: [third, third]))
        for product in [second.productID, third.productID] {
            for address in [nil, "bad", "00:00:00:00:00:00", third.address] {
                let ambiguous = SiriRemoteSource(productID: product, physicalID: "other", address: address)
                XCTAssertNil(SiriRemoteSource.liveSources(product: third.productID, in: [third, ambiguous]))
            }
        }
    }

    func testLiveIPCIdentifiesTheModelAtEachAddress() throws {
        let replacement = SiriRemoteSource(productID: fourth.productID, physicalID: "other", address: second.address)
        let session = Set([second, third].compactMap(SiriLiveRemote.init))
        XCTAssertEqual(session.count, 2)
        XCTAssertNotEqual(session, Set([replacement, third].compactMap(SiriLiveRemote.init)))
        XCTAssertNil(SiriLiveRemote(SiriRemoteSource(productID: -1, physicalID: nil, address: second.address)))
        XCTAssertNil(SiriLiveRemote(SiriRemoteSource(productID: second.productID, physicalID: "a", address: nil)))
        enum PreviousRequest: Codable { case prepareLiveWithConsent(product: Int, addresses: Set<String>) }
        let previous = PreviousRequest.prepareLiveWithConsent(product: third.productID, addresses: [try XCTUnwrap(third.address)])
        let encoded = try XCTUnwrap(SiriMicrophoneIPC.encode(previous))
        XCTAssertNil(SiriMicrophoneIPC.decode(encoded, as: SiriServiceRequest.self))
    }

    func testEachPressMatchesOnePhysicalRemoteEvenWithTwoOfTheSameModel() {
        let controls = [third, sibling, second]
        for owner in controls {
            XCTAssertEqual(owner.uniqueMatch(in: controls, source: { $0 }), owner)
        }
        XCTAssertNil(third.uniqueMatch(in: [third, third], source: { $0 }))
        XCTAssertNil(third.uniqueMatch(in: [sibling, second], source: { $0 }))
    }
}
