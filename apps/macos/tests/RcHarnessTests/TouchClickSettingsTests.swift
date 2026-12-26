import XCTest
@testable import RcHarness

@MainActor
final class TouchClickSettingsTests: XCTestCase {
    func testEachMenuHidesOnlyTheOppositeBindingAndRestoresReleasedOptions() {
        let profile = RemoteProfiles.siriRemote3
        let globals = GlobalButtonSettings.defaults(for: profile)
        var settings = RemoteMouseSettings()
        func choices(_ side: RemoteMouseSettings.Side) -> (taps: [SiriTapRegion], buttons: [ControllerInput]) {
            settings.clickChoices(for: side, profile: profile, globals: globals)
        }
        let buttons = RemoteMouseSettings.buttonChoices(for: profile, globals: globals)
        XCTAssertEqual(choices(.left).buttons, buttons.filter { $0 != .buttonB })
        XCTAssertEqual(choices(.right).buttons, buttons.filter { $0 != .buttonA })

        for region in SiriTapRegion.allCases {
            settings.leftTap = region
            settings.rightTap = region == .global ? .center : .global
            XCTAssertEqual(choices(.left).taps, SiriTapRegion.allCases.filter { $0 != settings.rightTap })
            XCTAssertEqual(choices(.right).taps, SiriTapRegion.allCases.filter { $0 != region })
            XCTAssertEqual(choices(.left).buttons, buttons)
            XCTAssertEqual(choices(.right).buttons, buttons)
        }

        settings.leftClick = nil
        settings.rightClick = nil
        XCTAssertEqual(choices(.left).taps, SiriTapRegion.allCases)
        XCTAssertEqual(choices(.right).taps, SiriTapRegion.allCases)
    }

    func testLegacyPhysicalUnassignedAndWholeSurfaceSettings() throws {
        let decoder = JSONDecoder()
        let physical = Data(#"{"leftClick":"buttonA","rightClick":"buttonB","speed":21}"#.utf8)
        XCTAssertEqual(try decoder.decode(RemoteMouseSettings.self, from: physical), RemoteMouseSettings())
        let unassigned = Data(#"{"rightClick":"buttonB","speed":7}"#.utf8)
        let restored = try decoder.decode(RemoteMouseSettings.self, from: unassigned)
        XCTAssertEqual(restored, RemoteMouseSettings(leftClick: nil, speed: 7))
        XCTAssertNil(restored.leftTap)
        XCTAssertNil(restored.rightTap)
        let oldTap = Data(#"{"touchGesture":"tap","rightClick":"buttonB","speed":21}"#.utf8)
        XCTAssertEqual(try decoder.decode(RemoteMouseSettings.self, from: oldTap), RemoteMouseSettings(leftTap: .global))
    }

    func testEachTapReplacesOnlyItsOwnButtonAndCanBeClearedOrRebound() {
        var settings = RemoteMouseSettings()
        settings.leftTap = .center
        XCTAssertEqual(settings.leftTap, .center)
        XCTAssertNil(settings.leftClick)
        XCTAssertNil(settings.pointerAction(for: .buttonA, mapping: .defaults))
        XCTAssertEqual(settings.pointerAction(for: .buttonB, mapping: .defaults), .mouseRight)

        settings.rightTap = .up
        XCTAssertNil(settings.rightClick)
        XCTAssertNil(settings.pointerAction(for: .buttonB, mapping: .defaults))
        XCTAssertEqual(settings.tapAction(for: .center), .mouseLeft)
        XCTAssertEqual(settings.tapAction(for: .up), .mouseRight)
        XCTAssertNil(settings.tapAction(for: .down))

        settings.leftClick = nil
        XCTAssertEqual(settings, RemoteMouseSettings(leftClick: nil, rightTap: .up))
        settings.rightClick = nil
        XCTAssertEqual(settings, RemoteMouseSettings(leftClick: nil, rightClick: nil))
        settings.leftTap = .global
        settings.leftClick = .buttonA
        settings.rightTap = .right
        settings.rightClick = .buttonB
        XCTAssertEqual(settings, RemoteMouseSettings())
        XCTAssertEqual(settings.pointerAction(for: .buttonA, mapping: .defaults), .mouseLeft)
    }

    func testEachRegionCanBeAssignedToEitherButtonButNotBoth() throws {
        let profile = RemoteProfiles.siriRemote3
        XCTAssertEqual(SiriTapRegion.allCases.map(\.label), ["左键轻触", "右键轻触", "上键轻触", "下键轻触", "OK键轻触", "全局轻触"])
        for region in SiriTapRegion.allCases {
            let left = RemoteMouseSettings(leftTap: region)
            let right = RemoteMouseSettings(rightTap: region)
            XCTAssertEqual(left.tapAction(for: region), .mouseLeft)
            XCTAssertEqual(right.tapAction(for: region), .mouseRight)
            for settings in [left, right] {
                let encoded = try JSONEncoder().encode(settings)
                XCTAssertEqual(try JSONDecoder().decode(RemoteMouseSettings.self, from: encoded), settings)
            }
            let duplicate = RemoteMouseSettings(leftTap: region, rightTap: region)
                .normalized(for: profile, globals: .defaults(for: profile))
            XCTAssertEqual(duplicate.leftTap, region)
            XCTAssertNil(duplicate.rightTap)
            XCTAssertNil(duplicate.rightClick)
        }
    }

    func testSpecificTapWinsOverGlobalTapOnEitherSide() {
        let profile = RemoteProfiles.siriRemote3
        let leftGlobal = RemoteMouseSettings(leftTap: .global, rightTap: .center)
            .normalized(for: profile, globals: .defaults(for: profile))
        let rightGlobal = RemoteMouseSettings(leftTap: .center, rightTap: .global)
            .normalized(for: profile, globals: .defaults(for: profile))
        for region in SiriTapRegion.allCases where region != .global {
            XCTAssertEqual(leftGlobal.tapAction(for: region), region == .center ? .mouseRight : .mouseLeft)
            XCTAssertEqual(rightGlobal.tapAction(for: region), region == .center ? .mouseLeft : .mouseRight)
        }
    }

    func testOnlySiriRemotesKeepTapAndOtherBindingsKeepTheirPriority() {
        let settings = RemoteMouseSettings(leftTap: .left, rightTap: .right)
        for profile in RemoteProfiles.all {
            let normalized = settings.normalized(for: profile, globals: .defaults(for: profile))
            XCTAssertEqual(normalized.leftTap, profile.adapter == .siriRemote ? .left : nil)
            XCTAssertEqual(normalized.rightTap, profile.adapter == .siriRemote ? .right : nil)
        }
        let custom = RemoteMouseSettings(rightClick: .buttonA, leftTap: .center)
        XCTAssertEqual(custom.pointerAction(for: .buttonA, mapping: .defaults), .mouseRight)
        let global = custom.normalized(for: RemoteProfiles.siriRemote3, globals: .init(input: .buttonA))
        XCTAssertEqual(global.leftTap, .center)
        XCTAssertNil(global.rightClick)
        XCTAssertNil(global.pointerAction(for: .buttonA, mapping: .defaults))
    }

    func testTapIsSavedPerGenerationAndRestoredFromBackup() throws {
        let suite = "RcHarness.TouchClickTests." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.selectRemoteProfile(RemoteProfiles.siriRemote3.id)
        let tap = RemoteMouseSettings(speed: 14, leftTap: .down, rightTap: .up)
        model.setMouseSettings(tap)
        model.selectRemoteProfile(RemoteProfiles.siriRemote2.id)
        XCTAssertEqual(model.mouseSettings, RemoteMouseSettings())
        model.selectRemoteProfile(RemoteProfiles.siriRemote3.id)
        let reloaded = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(reloaded.mouseSettings, tap)
        let data = try JSONEncoder().encode(reloaded.configurationBackup())
        reloaded.setMouseSettings(RemoteMouseSettings())
        try reloaded.applyConfiguration(JSONDecoder().decode(SettingsBackup.self, from: data))
        XCTAssertEqual(reloaded.mouseSettings, tap)
    }
}
