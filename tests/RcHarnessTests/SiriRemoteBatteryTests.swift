import IOKit.ps
import XCTest
@testable import RcHarness

@MainActor
final class SiriRemoteBatteryTests: XCTestCase {
    private func accessory(_ profile: RemoteProfile, id: String = "remote-A", charge: Int = 97) -> [String: Any] {
        ["Accessory Identifier": id, kIOPSVendorIDKey: profile.vendorID!, kIOPSProductIDKey: profile.productID!,
         kIOPSCurrentCapacityKey: charge, kIOPSMaxCapacityKey: 100, kIOPSIsPresentKey: true]
    }

    func testMatchesThePhysicalButtonDeviceAndGenerationOnly() {
        for remote in [RemoteProfiles.siriRemote2, RemoteProfiles.siriRemote3, RemoteProfiles.siriRemote4] {
            let source = SiriRemoteSource(productID: remote.productID!, physicalID: "remote-a", address: nil)
            let target = accessory(remote)
            let other = accessory(remote, id: "remote-B", charge: 12)
            let anotherGeneration = accessory(remote == RemoteProfiles.siriRemote2 ? RemoteProfiles.siriRemote3 : RemoteProfiles.siriRemote2)
            var absent = target
            absent[kIOPSIsPresentKey] = false
            let others = [other, anotherGeneration, absent, accessory(RemoteProfiles.googleG9N9N)]
            XCTAssertNil(SiriRemoteBattery.level(for: source, in: others))
            XCTAssertEqual(SiriRemoteBattery.level(for: source, in: others + [target]), 0.97)
            XCTAssertNil(SiriRemoteBattery.level(for: source, in: [target, target]))
            let noID = SiriRemoteSource(productID: source.productID, physicalID: nil, address: nil)
            XCTAssertNil(SiriRemoteBattery.level(for: noID, in: [target]))
        }
    }

    func testAcceptsEmptyAndFullBatteriesButRejectsInvalidCapacities() {
        let profile = RemoteProfiles.siriRemote3
        let source = SiriRemoteSource(productID: profile.productID!, physicalID: "remote-A", address: nil)
        func read(_ current: Any?, _ max: Any?) -> Float? {
            var entry = accessory(profile)
            entry[kIOPSCurrentCapacityKey] = current
            entry[kIOPSMaxCapacityKey] = max
            return SiriRemoteBattery.level(for: source, in: [entry])
        }
        XCTAssertEqual(read(0, 100), 0)
        XCTAssertEqual(read(100, 100), 1)
        XCTAssertEqual(read(60, 80), 0.75)
        for value in [nil, -1, 101, "85", true] as [Any?] { XCTAssertNil(read(value, 100)) }
        for value in [nil, 0, -1, false] as [Any?] { XCTAssertNil(read(0, value)) }
    }

    func testDelayedPowerSourceAndAmbiguousOrRemovedButtons() {
        let profile = RemoteProfiles.siriRemote3
        let a = SiriRemoteSource(productID: profile.productID!, physicalID: "remote-A", address: nil)
        let b = SiriRemoteSource(productID: profile.productID!, physicalID: "remote-B", address: nil)
        var entries = [[String: Any]]()
        let monitor = SiriRemoteBattery(read: { entries })
        var readings = [Float?]()
        monitor.onChange = { readings.append($0) }
        monitor.update(buttons: [a])
        entries = [accessory(profile), accessory(profile, id: "remote-B", charge: 23)]
        monitor.refresh()
        entries[0][kIOPSCurrentCapacityKey] = 94
        monitor.refresh()
        monitor.update(buttons: [a, b])
        monitor.refresh()
        monitor.update(buttons: [b])
        monitor.update(buttons: [])
        monitor.refresh()
        XCTAssertEqual(readings, [nil, 0.97, 0.94, nil, 0.23, nil])
    }
}
