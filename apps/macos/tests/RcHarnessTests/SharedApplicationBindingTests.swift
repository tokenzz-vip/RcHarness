import XCTest
@testable import RcHarness

@MainActor
final class SharedApplicationBindingTests: XCTestCase {
    private var defaults: UserDefaults!
    private var suite: String!

    override func setUp() async throws {
        suite = "RcHarness.ApplicationBinding." + UUID().uuidString
        defaults = UserDefaults(suiteName: suite)!
    }

    override func tearDown() async throws {
        defaults.removePersistentDomain(forName: suite)
    }

    func testForegroundAndEditorSelectionsFollowSharedFixture() throws {
        struct Fixture: Decodable {
            struct Step: Decodable {
                let front: String
                let edit: String?
                let enabled: Bool?
                let bound: Bool?
                let expected: String
            }
            let version: Int
            let steps: [Step]
        }

        let url = TestPaths.repository.appendingPathComponent("shared/fixtures/application-binding.json")
        let fixture = try JSONDecoder().decode(Fixture.self, from: Data(contentsOf: url))
        XCTAssertEqual(fixture.version, 1)
        XCTAssertFalse(fixture.steps.isEmpty)
        for remote in RemoteProfiles.all {
            defaults.removePersistentDomain(forName: suite)
            try replay(on: remote)
        }

        func replay(on remote: RemoteProfile) throws {
            let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
            model.selectRemoteProfile(remote.id)
            XCTAssertEqual(model.remoteProfile.id, remote.id)
            let apps = Dictionary(uniqueKeysWithValues: model.harnesses.map { ($0.id, $0) })
            var editing = model.selectedProfileID
            var applied: RemoteMapping?
            model.onMappingChange = { applied = $0 }
            for (index, step) in fixture.steps.enumerated() {
                let identifier = step.front == "other" ? "other.app" : try XCTUnwrap(apps[step.front]?.bundleIdentifier)
                model.matchApplication(nil, bundleIdentifier: identifier)
                if let edit = step.edit {
                    editing = try XCTUnwrap(apps[edit]?.profileID)
                    model.editHarnessProfile(edit)
                }
                if let enabled = step.enabled { model.setHarnessEnabled(step.front, enabled: enabled) }
                if let bound = step.bound {
                    let original = try XCTUnwrap(apps[step.front]?.profileID)
                    XCTAssertTrue(model.bindProfile(bound ? original : nil, to: step.front))
                }
                let expected = step.expected == "default" ? model.defaultProfileID : try XCTUnwrap(apps[step.expected]?.profileID)
                let profile = try XCTUnwrap(model.profiles.first { $0.id == expected })
                XCTAssertEqual(model.runtimeProfileID, expected, "\(remote.id) step \(index)")
                XCTAssertEqual(model.runtimeHarnessID, step.expected == "default" ? nil : step.front, "Step \(index)")
                XCTAssertEqual(model.runtimeMappingName, model.profileDisplayName(profile))
                XCTAssertEqual(applied, model.globalButtons.applying(to: profile.mapping, profile: remote,
                                                                     voiceTapAvailable: model.voiceTapAvailable))
                XCTAssertEqual(model.selectedProfileID, editing, "Step \(index)")
            }
        }
    }

    func testFirstKeyUsesNewForegroundEvenWhileEditingWithoutActivationNotification() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let clock = TestClock()
        let gestures = RemoteGestureController(schedule: clock.schedule)
        var front = HarnessRunningApplication(processID: 1, bundleIdentifier: "vip.tokenzz.rcharness")
        let router = ForegroundInputRouter(gestures: gestures, schedule: clock.schedule) { front } onChange: { app in
            model.matchApplication(app?.applicationPath, bundleIdentifier: app?.bundleIdentifier)
        }
        var live = model.runtimeMapping
        model.onMappingChange = { live = $0 }
        router.refresh()
        XCTAssertEqual(model.runtimeProfileID, model.defaultProfileID)
        model.editHarnessProfile("cursor")
        model.update(ButtonMapping(action: .paste), for: .buttonA, trigger: .single)
        model.editHarnessProfile("chatgpt")
        let editing = model.selectedProfileID
        model.editorVisible = true
        let cursor = try XCTUnwrap(model.harnesses.first { $0.id == "cursor" })
        front = HarnessRunningApplication(processID: 2, bundleIdentifier: cursor.bundleIdentifier)
        var presses = [RemoteAction]()
        gestures.onOutput = { button, pressed, _ in if pressed { presses.append(button.action) } }
        for pressed in [true, false] {
            router.refresh()
            gestures.handle(.buttonA, pressed: pressed, mapping: live)
        }
        clock.advance(1)
        XCTAssertEqual(presses, [.paste])
        XCTAssertEqual(model.selectedProfileID, editing)
        XCTAssertEqual(model.runtimeProfileID, cursor.profileID)
    }

    func testEditingAndRestoringDoNotReplaceLiveApplication() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.matchApplication(nil, bundleIdentifier: "com.openai.codex")
        let active = try XCTUnwrap(model.runtimeProfileID)
        let original = model.runtimeMapping
        var notifications: [RemoteMapping] = []
        model.onMappingChange = { notifications.append($0) }
        model.activateHarness("cursor")
        model.activateProfile(nil)
        XCTAssertTrue(model.saveProfile(name: "工作"))
        let copy = try XCTUnwrap(model.duplicateProfile(active))
        model.update(ButtonMapping(action: .paste), for: .buttonA, trigger: .single)
        XCTAssertTrue(notifications.isEmpty)
        XCTAssertEqual(model.runtimeProfileID, active)
        XCTAssertEqual(model.runtimeMapping, original)
        XCTAssertTrue(model.bindProfile(copy, to: "chatgpt"))
        XCTAssertEqual(model.runtimeProfileID, copy)
        XCTAssertEqual(notifications.last?[.buttonA].action, .paste)
        let backup = model.configurationBackup()
        model.update(ButtonMapping(action: .copy), for: .buttonA, trigger: .single)
        XCTAssertEqual(notifications.last?[.buttonA].action, .copy)
        try model.applyConfiguration(backup)
        XCTAssertEqual(model.runtimeProfileID, copy)
        XCTAssertEqual(notifications.last?[.buttonA].action, .paste)
        XCTAssertNotEqual(model.selectedProfileID, copy)
        model.resetMapping()
        XCTAssertEqual(model.runtimeMapping[.buttonA].action, .paste)
        model.activateProfile(copy)
        model.resetMapping()
        XCTAssertEqual(model.runtimeMapping, original)
    }

    func testDisabledAppOnAnotherRemoteCannotRegainItsOldSelection() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let first = model.remoteProfile
        model.activateHarness("cursor")
        model.matchApplication(nil, bundleIdentifier: "com.todesktop.230313mzl4w4u92")
        let old = try XCTUnwrap(model.runtimeProfileID)
        model.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        model.setHarnessEnabled("cursor", enabled: false)
        model.selectRemoteProfile(first.id)
        XCTAssertNil(model.runtimeHarnessID)
        XCTAssertEqual(model.runtimeProfileID, model.defaultProfileID)
        model.setHarnessEnabled("cursor", enabled: true)
        XCTAssertEqual(model.runtimeProfileID, old)
    }

    func testUnknownForegroundKeepsOnlyGlobalButtonsAndVoice() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.activateHarness("cursor")
        let restarted = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertNil(restarted.runtimeProfileID)
        restarted.matchApplication(nil, bundleIdentifier: "com.openai.codex")
        XCTAssertEqual(restarted.runtimeHarnessID, "chatgpt")
        let active = restarted.runtimeMapping
        XCTAssertNotEqual(active[.buttonA].action, .disabled)
        restarted.matchApplication(nil)
        XCTAssertNil(restarted.runtimeHarnessID)
        XCTAssertNil(restarted.runtimeProfileID)
        XCTAssertEqual(restarted.runtimeMapping[.buttonA].action, .disabled)
        XCTAssertEqual(restarted.runtimeMapping[.power], active[.power])
        XCTAssertEqual(restarted.runtimeMapping[.options], active[.options])
        restarted.matchApplication(nil, bundleIdentifier: "other.app")
        XCTAssertEqual(restarted.runtimeProfileID, restarted.defaultProfileID)
    }

    func testAddingDisablingAndRemovingForegroundPathRecomputesImmediately() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let path = "/tmp/RcHarness-Example.app"
        model.matchApplication(path)
        let app = model.addHarness(applicationURL: URL(fileURLWithPath: path))
        let profile = try XCTUnwrap(model.harnesses.first { $0.id == "cursor" }?.profileID)
        XCTAssertTrue(model.bindProfile(profile, to: app))
        XCTAssertEqual(model.runtimeProfileID, profile)
        model.setHarnessEnabled(app, enabled: false)
        XCTAssertEqual(model.runtimeProfileID, model.defaultProfileID)
        XCTAssertEqual(model.addHarness(applicationURL: URL(fileURLWithPath: path)), app)
        XCTAssertEqual(model.runtimeProfileID, profile)
        model.removeHarness(app)
        XCTAssertEqual(model.runtimeProfileID, model.defaultProfileID)
        XCTAssertNil(model.runtimeHarnessID)
    }
}
