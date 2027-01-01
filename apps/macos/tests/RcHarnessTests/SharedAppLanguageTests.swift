import SwiftUI
import XCTest
@testable import RcHarness

@MainActor
final class SharedAppLanguageTests: XCTestCase {
    func testSystemLanguageAndOverrides() throws {
        struct Fixture: Decodable {
            struct Example: Decodable {
                let preference: String?
                let system: String
                let resolved: String
            }
            let version: Int
            let cases: [Example]
        }
        let url = TestPaths.repository.appendingPathComponent("shared/fixtures/app-language.json")
        let fixture = try JSONDecoder().decode(Fixture.self, from: Data(contentsOf: url))
        XCTAssertEqual(fixture.version, 1)
        for example in fixture.cases {
            let language = AppLanguage(preference: example.preference)
            XCTAssertEqual(language.resolved(system: example.system).rawValue, example.resolved, example.system)
        }
    }

    func testLanguagePersistsWithoutModifyingConfiguration() throws {
        let suite = "RcHarness.LanguageTests." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer {
            defaults.removePersistentDomain(forName: suite)
            AppLanguage.simplifiedChinese.apply()
        }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(model.appLanguage, .system)
        XCTAssertNil(defaults.object(forKey: SettingsKeys.appLanguage))
        defaults.set("invalid", forKey: SettingsKeys.appLanguage)
        XCTAssertEqual(RemoteDashboardModel(mapping: .defaults, defaults: defaults).appLanguage, .system)

        XCTAssertTrue(model.saveProfile(name: "工作"))
        let backup = model.configurationBackup()
        var changedMapping = false
        model.onMappingChange = { _ in changedMapping = true }
        for language in [AppLanguage.english, .simplifiedChinese, .system] {
            model.appLanguage = language
            XCTAssertEqual(RemoteDashboardModel(mapping: .defaults, defaults: defaults).appLanguage, language)
            XCTAssertEqual(defaults.string(forKey: SettingsKeys.appLanguage), language.rawValue)
            XCTAssertEqual(SettingsPage.about.title, language.resolved() == .english ? "Settings" : "设置")
            XCTAssertEqual(model.editingMappingName, "工作")
            XCTAssertEqual(model.configurationBackup().remoteKeyConfigurations, backup.remoteKeyConfigurations)
            XCTAssertEqual(model.macros, backup.macros)
            XCTAssertEqual(model.phrases, backup.phrases)
            XCTAssertFalse(changedMapping)
        }
    }

    func testOnlyUntouchedPresetsUseEnglishTitles() {
        AppLanguage.english.apply()
        defer { AppLanguage.simplifiedChinese.apply() }
        XCTAssertEqual(AppLanguage.allCases.map(\.title), ["System", "简体中文", "English"])
        XCTAssertEqual(RemoteProfiles.xiaomiRC003.localizedShortName, "Xiaomi Remote 2 Pro")
        XCTAssertEqual(RemoteAction.showDesktop.label, "Show desktop")
        for preset in DefaultMacros.addingMissing(to: [], since: 0) {
            XCTAssertNil(preset.displayName.range(of: #"\p{Unified_Ideograph}"#, options: .regularExpression), preset.name)
            var renamed = preset
            renamed.name = "自定义动作"
            XCTAssertEqual(renamed.displayName, renamed.name)
            XCTAssertEqual(DefaultMacros.cardTitle(for: renamed), renamed.name)
        }
        for var phrase in DefaultPhrases.all {
            XCTAssertEqual(phrase.displayTitle, phrase.englishTitle)
            phrase.title = "我的常用语"
            XCTAssertEqual(phrase.displayTitle, phrase.title)
        }
    }

    func testEditingTranslatedNamesKeepsStoredNamesAndPreventsDuplicates() throws {
        let suite = "RcHarness.LanguageNames." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        defer {
            defaults.removePersistentDomain(forName: suite)
            AppLanguage.simplifiedChinese.apply()
        }
        model.appLanguage = .english
        let profile = try XCTUnwrap(model.profiles.first { $0.name == "ChatGPT 按键方案" })
        let preset = try XCTUnwrap(model.macros.first)
        XCTAssertTrue(model.renameProfile(profile.id, name: profile.displayName))
        XCTAssertTrue(model.renameMacro(preset.id, name: preset.displayName))
        XCTAssertEqual(model.profiles.first { $0.id == profile.id }, profile)
        XCTAssertEqual(model.macros.first, preset)
        XCTAssertFalse(model.saveProfile(name: profile.displayName))
        XCTAssertNotNil(model.macroNameError(preset.displayName, excluding: UUID()))
        XCTAssertThrowsError(try model.saveCustomMacroTag(name: "General"))
        let copy = try XCTUnwrap(model.duplicateProfile(profile.id))
        XCTAssertEqual(model.profiles.first { $0.id == copy }?.name, "ChatGPT profile copy")
    }

    func testVoiceStatusRendersInTheNewLanguageWithoutReconnecting() throws {
        let suite = "RcHarness.LanguageVoice." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer {
            defaults.removePersistentDomain(forName: suite)
            AppLanguage.simplifiedChinese.apply()
        }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.setVoice(status: "遥控器麦克风已连接", ready: true, battery: nil)
        model.appLanguage = .english
        XCTAssertEqual(model.voiceStatus, "Remote microphone connected")
        model.selectRemoteProfile(RemoteProfiles.siriRemote3.id)
        model.setSiriMicrophoneStatus(.liveReady)
        let english = model.voiceStatus
        model.appLanguage = .simplifiedChinese
        XCTAssertNotEqual(model.voiceStatus, english)
        XCTAssertEqual(model.voiceStatus, SiriMicrophoneStatus.liveReady.detail)
        XCTAssertTrue(model.voiceReady)
    }

    func testPairingHintFitsRemotePanelInBothLanguages() {
        _ = NSApplication.shared
        let original = AppLanguage.current
        defer { original.apply() }
        let available = ConnectionPage.remotePanelWidth - 2 * SettingsStyle.panelPadding
        for language in [AppLanguage.simplifiedChinese, .english] {
            language.apply()
            for profile in RemoteProfiles.all {
                let hint = RemotePairingHint(buttons: profile.pairingButtons).fixedSize()
                let width = NSHostingView(rootView: hint).fittingSize.width
                XCTAssertGreaterThan(width, 0, profile.id)
                XCTAssertLessThanOrEqual(width, available, "\(profile.id) \(language)")
            }
        }
    }

    func testLiveSwitchAtMinimumWidth() async throws {
        _ = NSApplication.shared
        let suite = "RcHarness.LanguageLayout." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let width = SettingsStyle.minimumWindowSize.width - SettingsStyle.sidebarWidth - 1
        let host = NSHostingView(rootView: AboutPage(model: model)
            .settingsColors(model.colorMode)
            .padding(SettingsStyle.pagePadding)
            .frame(width: width)
            .fixedSize(horizontal: false, vertical: true))
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: 1400),
                              styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = host
        window.makeKeyAndOrderFront(nil)
        defer {
            window.close()
            defaults.removePersistentDomain(forName: suite)
            AppLanguage.simplifiedChinese.apply()
        }
        await flushUI()
        let pickers = testViewHierarchy(host).compactMap { $0 as? NSSegmentedControl }
        let picker = try XCTUnwrap(pickers.first { $0.segmentCount == 3 && $0.label(forSegment: 2) == "English" })
        let theme = try XCTUnwrap(pickers.first { $0 !== picker && $0.segmentCount == 3 })
        XCTAssertEqual(picker.selectedSegment, 0)
        for (segment, language) in [(1, AppLanguage.simplifiedChinese), (2, .english), (0, .system)] {
            picker.selectedSegment = segment
            XCTAssertTrue(picker.sendAction(picker.action, to: picker.target))
            XCTAssertEqual(model.appLanguage, language)
            XCTAssertEqual(defaults.string(forKey: SettingsKeys.appLanguage), language.rawValue)
            await flushUI()
            host.layoutSubtreeIfNeeded()
            XCTAssertEqual(picker.label(forSegment: 0), language.resolved() == .english ? "System" : "跟随系统")
            XCTAssertEqual(picker.selectedSegment, segment)
            XCTAssertEqual(theme.label(forSegment: 1), language.resolved() == .english ? "Light" : "浅色")
            let frame = picker.convert(picker.bounds, to: host)
            let themeFrame = theme.convert(theme.bounds, to: host)
            XCTAssertEqual(frame.minX, themeFrame.minX, accuracy: 1, "\(language) \(frame) \(themeFrame)")
            XCTAssertEqual(frame.maxX, themeFrame.maxX, accuracy: 1)
            XCTAssertLessThanOrEqual(frame.maxX, width)
            XCTAssertGreaterThanOrEqual(frame.width + 1, picker.fittingSize.width)
        }
    }
}
