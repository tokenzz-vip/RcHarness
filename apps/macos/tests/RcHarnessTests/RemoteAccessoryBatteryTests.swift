import IOKit.ps
import XCTest
@testable import RcHarness

@MainActor
final class RemoteAccessoryBatteryTests: XCTestCase {
    private func accessory(_ profile: RemoteProfile, id: String = "remote-A", charge: Int = 97) -> [String: Any] {
        ["Accessory Identifier": id, kIOPSVendorIDKey: profile.vendorID!, kIOPSProductIDKey: profile.productID!,
         kIOPSCurrentCapacityKey: charge, kIOPSMaxCapacityKey: 100, kIOPSIsPresentKey: true]
    }

    func testG10GroupsOnlyInterfacesWithTheSameKnownPhysicalID() {
        let profile = RemoteProfiles.g10sProBT
        var entry = accessory(profile)
        entry[kIOPSNameKey] = "G10_REMOTE"
        let monitor = RemoteAccessoryBattery(read: { [entry] in [entry] })
        var readings = [Float?]()
        monitor.onChange = { _, level in readings.append(level) }
        let a = RemoteAccessoryBattery.Source(profile: profile, physicalID: "remote-A")
        let keyboard = RemoteAccessoryBattery.Source(profile: profile, physicalID: "remote-a")
        let b = RemoteAccessoryBattery.Source(profile: profile, physicalID: "remote-B")
        let missing = RemoteAccessoryBattery.Source(profile: profile, physicalID: nil)
        monitor.update(buttons: [a, keyboard])
        monitor.update(buttons: [a, keyboard, b])
        monitor.update(buttons: [a])
        monitor.update(buttons: [missing, a])
        XCTAssertEqual(readings, [0.97, nil, 0.97, nil])
        XCTAssertEqual(RemoteHIDSources(physicalIDs: []), .disconnected)
        XCTAssertEqual(RemoteHIDSources(physicalIDs: [nil]), .single(nil))
        XCTAssertEqual(RemoteHIDSources(physicalIDs: [nil, nil]), .ambiguous)
    }

    func testG10BatteryMatchesSystemPercentageForHighReadings() {
        let profile = RemoteProfiles.g10sProBT
        let source = RemoteAccessoryBattery.Source(profile: profile, physicalID: "remote-A")
        for charge in [0, 47, 100, 114, 115] {
            var entry = accessory(profile, charge: charge)
            entry[kIOPSNameKey] = "G10_REMOTE"
            entry[kIOPSIsPresentKey] = nil
            XCTAssertEqual(RemoteAccessoryBattery.level(for: source, in: [entry]), Float(min(charge, 100)) / 100)
        }
    }

    func testG10RejectsOtherRemotesAndInvalidPowerRecords() {
        let profile = RemoteProfiles.g10sProBT
        let source = RemoteAccessoryBattery.Source(profile: profile, physicalID: "remote-A")
        var target = accessory(profile, charge: 115)
        target[kIOPSNameKey] = "G10_REMOTE"
        XCTAssertNil(RemoteAccessoryBattery.level(for: source, in: [target, target]))
        for (key, invalid) in [
            ("Accessory Identifier", "remote-B"), (kIOPSNameKey, "T1-Remote"),
            (kIOPSVendorIDKey, 0), (kIOPSProductIDKey, 0), (kIOPSIsPresentKey, false),
            (kIOPSCurrentCapacityKey, -1), (kIOPSCurrentCapacityKey, 255),
            (kIOPSMaxCapacityKey, 0), (kIOPSMaxCapacityKey, 80)
        ] as [(String, Any)] {
            var entry = target
            entry[key] = invalid
            XCTAssertNil(RemoteAccessoryBattery.level(for: source, in: [entry]), key)
        }
    }

    func testG10BatteryAppearsAfterHIDAndClearsOnDisconnectOrSwitch() throws {
        let suite = "RcHarness.RemoteAccessoryBatteryTests." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let profile = RemoteProfiles.g10sProBT
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults, remoteProfile: profile)
        let button = RemoteAccessoryBattery.Source(profile: profile, physicalID: "remote-A")
        var entries = [[String: Any]]()
        let monitor = RemoteAccessoryBattery(read: { entries })
        monitor.onChange = { model.setAccessoryBatteryLevel($1, for: $0) }
        model.setConnected(true)
        monitor.update(buttons: [button])
        XCTAssertNil(model.batteryLevel)
        var entry = accessory(profile, charge: 114)
        entry[kIOPSNameKey] = "G10_REMOTE"
        entries = [entry]
        monitor.refresh()
        XCTAssertEqual(model.batteryLevel, 1)
        entries[0][kIOPSCurrentCapacityKey] = 62
        monitor.refresh()
        XCTAssertEqual(model.batteryLevel, 0.62)
        model.setConnected(false)
        monitor.refresh()
        model.setConnected(true)
        XCTAssertNil(model.batteryLevel)
        monitor.refresh()
        XCTAssertEqual(model.batteryLevel, 0.62)
        model.selectRemoteProfile(RemoteProfiles.siriRemote3.id)
        model.setConnected(true)
        monitor.refresh()
        XCTAssertNil(model.batteryLevel)
    }

    func testMatchesThePhysicalButtonDeviceAndGenerationOnly() {
        for remote in [RemoteProfiles.siriRemote2, RemoteProfiles.siriRemote3, RemoteProfiles.siriRemote4] {
            let source = RemoteAccessoryBattery.Source(profile: remote, physicalID: "remote-a")
            let target = accessory(remote)
            let other = accessory(remote, id: "remote-B", charge: 12)
            let anotherGeneration = accessory(remote == RemoteProfiles.siriRemote2 ? RemoteProfiles.siriRemote3 : RemoteProfiles.siriRemote2)
            var absent = target
            absent[kIOPSIsPresentKey] = false
            let others = [other, anotherGeneration, absent, accessory(RemoteProfiles.googleG9N9N)]
            XCTAssertNil(RemoteAccessoryBattery.level(for: source, in: others))
            XCTAssertEqual(RemoteAccessoryBattery.level(for: source, in: others + [target]), 0.97)
            XCTAssertNil(RemoteAccessoryBattery.level(for: source, in: [target, target]))
            let noID = RemoteAccessoryBattery.Source(profile: remote, physicalID: nil)
            XCTAssertNil(RemoteAccessoryBattery.level(for: noID, in: [target]))
        }
    }

    func testAcceptsEmptyAndFullBatteriesButRejectsInvalidCapacities() {
        let profile = RemoteProfiles.siriRemote3
        let source = RemoteAccessoryBattery.Source(profile: profile, physicalID: "remote-A")
        func read(_ current: Any?, _ max: Any?) -> Float? {
            var entry = accessory(profile)
            entry[kIOPSCurrentCapacityKey] = current
            entry[kIOPSMaxCapacityKey] = max
            return RemoteAccessoryBattery.level(for: source, in: [entry])
        }
        XCTAssertEqual(read(0, 100), 0)
        XCTAssertEqual(read(100, 100), 1)
        XCTAssertEqual(read(60, 80), 0.75)
        for value in [nil, -1, 101, "85", true] as [Any?] { XCTAssertNil(read(value, 100)) }
        for value in [nil, 0, -1, false] as [Any?] { XCTAssertNil(read(0, value)) }
    }

    func testDelayedPowerSourceAndAmbiguousOrRemovedButtons() {
        let profile = RemoteProfiles.siriRemote3
        let a = RemoteAccessoryBattery.Source(profile: profile, physicalID: "remote-A")
        let b = RemoteAccessoryBattery.Source(profile: profile, physicalID: "remote-B")
        var entries = [[String: Any]]()
        let monitor = RemoteAccessoryBattery(read: { entries })
        var readings = [Float?]()
        monitor.onChange = { _, level in readings.append(level) }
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
