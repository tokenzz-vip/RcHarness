import AppKit
import SwiftUI
import Sparkle
import XCTest
@testable import RcHarness

@MainActor
final class AppUpdateTests: XCTestCase {
    func testLocalVersionNewerThanFeedDoesNotOfferAnUpdate() throws {
        let olderRelease = try release(version: "0.4.0", build: "999")
        XCTAssertTrue(AppUpdateReleasePolicy.bestUpdate(in: [olderRelease], currentVersion: "0.4.1")
                      === SUAppcastItem.empty())
    }

    func testSameVersionDoesNotOfferAnUpdateEvenWithHigherBuildNumber() throws {
        let sameRelease = try release(version: "0.4.1", build: "999")
        XCTAssertTrue(AppUpdateReleasePolicy.bestUpdate(in: [sameRelease], currentVersion: "0.4.1")
                      === SUAppcastItem.empty())
    }

    func testNewerVersionsUseNumericComponentsAndFeedOrderDoesNotMatter() throws {
        let sameRelease = try release(version: "0.4.9", build: "99999")
        let nextRelease = try release(version: "0.4.10", build: "1000")
        let latestRelease = try release(version: "0.5.0", build: "1001")
        XCTAssertTrue(AppUpdateReleasePolicy.bestUpdate(in: [nextRelease], currentVersion: "0.4.9")
                      === nextRelease)
        for items in [[latestRelease, sameRelease, nextRelease], [nextRelease, sameRelease, latestRelease]] {
            XCTAssertTrue(AppUpdateReleasePolicy.bestUpdate(in: items, currentVersion: "0.4.9")
                          === latestRelease)
        }
    }

    func testEmptyFeedDoesNotOfferAnUpdate() {
        XCTAssertTrue(AppUpdateReleasePolicy.bestUpdate(in: [], currentVersion: "0.4.1")
                      === SUAppcastItem.empty())
    }

    func testNewestBuildIsChosenWithinANewerRelease() throws {
        let firstBuild = try release(version: "0.4.2", build: "20")
        let secondBuild = try release(version: "0.4.2", build: "21")
        XCTAssertTrue(AppUpdateReleasePolicy.bestUpdate(in: [secondBuild, firstBuild], currentVersion: "0.4.1")
                      === secondBuild)
    }

    func testDisplayVersionIncludesBundledSuffixOnlyForPrereleases() {
        var info = ["CFBundleShortVersionString": "1.9.0"]
        XCTAssertEqual(AppInfo.displayVersion(info), "1.9.0")
        info["RcHarnessPrerelease"] = "beta.10"
        XCTAssertEqual(AppInfo.displayVersion(info), "1.9.0-beta.10")
    }

    func testPrereleasePreferencePersistsIndependentlyOfScheduledChecks() throws {
        let suite = "RcHarness.UpdateChannelTests." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults).updates
        let driver = UpdateDriverStub()
        model.start(driver: driver)
        XCTAssertFalse(model.includesPrereleases)
        model.includesPrereleases = true
        XCTAssertTrue(driver.includesPrereleases)
        XCTAssertFalse(driver.automaticallyChecksForUpdates)
        XCTAssertEqual(driver.checks, 0)

        let next = AppUpdateModel(defaults: defaults)
        let restarted = UpdateDriverStub()
        next.start(driver: restarted)
        XCTAssertTrue(restarted.includesPrereleasesAtStart)
        next.setAutomaticallyChecksForUpdates(true)
        next.includesPrereleases = false
        XCTAssertTrue(restarted.automaticallyChecksForUpdates)
        XCTAssertFalse(restarted.includesPrereleases)
        XCTAssertFalse(AppUpdateModel(defaults: defaults).includesPrereleases)
    }

    func testPrereleaseOrderingAndPromotionToStable() throws {
        let versions = ["1.8.9", "1.9.0-alpha.1", "1.9.0-beta.2", "1.9.0-beta.10", "1.9.0-rc.1", "1.9.0"]
        for (old, new) in zip(versions, versions.dropFirst()) {
            XCTAssertEqual(AppUpdateReleasePolicy.compare(old, new), .orderedAscending)
        }
        let stable = try release(version: "1.8.9", build: "10")
        let beta = try release(version: "1.9.0-beta.10", build: "11", channel: "prerelease")
        let final = try release(version: "1.9.0", build: "12")
        let items = [beta, stable]
        XCTAssertTrue(AppUpdateReleasePolicy.bestUpdate(in: items, currentVersion: "1.8.0") === stable)
        XCTAssertTrue(AppUpdateReleasePolicy.bestUpdate(in: items, currentVersion: "1.8.0",
                                                        includesPrereleases: true) === beta)
        XCTAssertTrue(AppUpdateReleasePolicy.bestUpdate(in: [final], currentVersion: "1.9.0-rc.1") === final)
        for current in ["1.9.0-beta.10", "1.9.0"] {
            for optedIn in [false, true] {
                XCTAssertTrue(AppUpdateReleasePolicy.bestUpdate(in: items, currentVersion: current,
                                                                includesPrereleases: optedIn) === SUAppcastItem.empty())
            }
        }
    }

    func testUnexpectedAndMissingChannelsAreIgnored() throws {
        let items = try [release(version: "1.9.0-beta.1", build: "10"),
                         release(version: "1.9.0-beta.2", build: "11", channel: "nightly"),
                         release(version: "1.9.0-beta.01", build: "11", channel: "prerelease"),
                         release(version: "1.9.0", build: "12", channel: "prerelease")]
        XCTAssertTrue(AppUpdateReleasePolicy.bestUpdate(in: items, currentVersion: "1.8.0",
                                                        includesPrereleases: true) === SUAppcastItem.empty())
    }

    func testDiscoverySelectsNewestPublishedReleaseForInstalledArchitecture() throws {
        let root = AppInfo.history
        let arm = root.appending(path: "latest/download/appcast-arm64.xml")
        let intel = root.appending(path: "latest/download/appcast-x86_64.xml")
        let releases = Data("""
        [
          {"tag_name":"v1.9.0-beta.10","draft":false,"prerelease":true,"assets":[{"name":"appcast-arm64.xml"}]},
          {"tag_name":"v1.9.0","draft":false,"prerelease":false,"assets":[{"name":"appcast-x86_64.xml"}]},
          {"tag_name":"v2.0.0-rc.1","draft":true,"prerelease":true,"assets":[{"name":"appcast-arm64.xml"}]},
          {"tag_name":"v1.9.0-rc.1","draft":false,"prerelease":true,"assets":[{"name":"appcast-x86_64.xml"}]},
          {"tag_name":"v2.0.0","draft":false,"prerelease":true,"assets":[{"name":"appcast-arm64.xml"}]},
          {"tag_name":"v2.0.0-rc.0","draft":false,"prerelease":true,"assets":[{"name":"appcast-arm64.xml"}]},
          {"tag_name":"v1.9.0-beta.2","draft":false,"prerelease":true,"assets":[{"name":"appcast-arm64.xml"}]},
          {"tag_name":"v1.8.9","draft":false,"prerelease":false,"assets":[{"name":"appcast-arm64.xml"}]}
        ]
        """.utf8)
        XCTAssertEqual(try AppUpdateFeed.prereleaseURL(for: arm, releases: releases),
                       root.appending(path: "download/v1.9.0-beta.10/appcast-arm64.xml"))
        XCTAssertNil(try AppUpdateFeed.prereleaseURL(for: intel, releases: releases))
        XCTAssertNil(try AppUpdateFeed.prereleaseURL(for: arm, releases: Data("[]".utf8)))
        XCTAssertNil(try AppUpdateFeed.prereleaseURL(for: root.appending(path: "appcast-arm64.xml"), releases: releases))
    }

    private func release(version: String, build: String, channel: String? = nil) throws -> SUAppcastItem {
        // Fixtures use only version and channel metadata, never system-dependent properties.
        var fields: [String: Any] = [
            "sparkle:version": build,
            "sparkle:shortVersionString": version,
            "enclosure": ["url": "https://example.com/RcHarness-\(version).dmg"],
        ]
        fields["sparkle:channel"] = channel
        return try XCTUnwrap(SUAppcastItem(dictionary: fields))
    }

    func testConfigurationRequiresHTTPSAndAnEd25519PublicKey() {
        let key = Data(repeating: 7, count: 32).base64EncodedString()
        let valid: [String: Any] = ["SUFeedURL": "https://example.com/appcast.xml", "SUPublicEDKey": key]
        XCTAssertTrue(AppUpdateModel.hasValidConfiguration(valid))
        XCTAssertFalse(AppUpdateModel.hasValidConfiguration([:]))
        XCTAssertFalse(AppUpdateModel.hasValidConfiguration(["SUFeedURL": "http://example.com/feed", "SUPublicEDKey": key]))
        XCTAssertFalse(AppUpdateModel.hasValidConfiguration(["SUFeedURL": "https://example.com/feed", "SUPublicEDKey": "placeholder"]))
    }

    func testChecksAreGatedByDriverStateAndPreferencesStayInSync() {
        let driver = UpdateDriverStub()
        let model = AppUpdateModel()
        model.checkForUpdates()
        model.start(driver: driver)
        XCTAssertTrue(model.isConfigured)
        XCTAssertTrue(model.canCheckForUpdates)
        model.checkForUpdates()
        XCTAssertEqual(driver.checks, 1)
        XCTAssertFalse(model.canCheckForUpdates)
        model.checkForUpdates()
        XCTAssertEqual(driver.checks, 1)
        let checkedAt = Date(timeIntervalSince1970: 123)
        driver.lastUpdateCheckDate = checkedAt
        driver.canCheckForUpdates = true
        driver.onChange?()
        XCTAssertEqual(model.lastUpdateCheckDate, checkedAt)
        model.setAutomaticallyChecksForUpdates(true)
        XCTAssertTrue(driver.automaticallyChecksForUpdates)
        XCTAssertTrue(model.automaticallyChecksForUpdates)
        driver.automaticallyChecksForUpdates = false
        driver.onChange?()
        XCTAssertFalse(model.automaticallyChecksForUpdates)
    }

    func testErrorsAreRetainedUntilRetryAndStartIsIdempotent() {
        let driver = UpdateDriverStub()
        let model = AppUpdateModel()
        model.start(driver: driver)
        model.start(driver: UpdateDriverStub())
        driver.onError?("网络连接失败")
        driver.onChange?()
        XCTAssertEqual(model.errorMessage, "网络连接失败")
        model.checkForUpdates()
        XCTAssertNil(model.errorMessage)
        XCTAssertEqual(driver.checks, 1)
    }

    func testStartFailureDoesNotEnableUIAndCanBeRetried() {
        let driver = UpdateDriverStub()
        driver.startError = NSError(domain: "test", code: 1)
        let model = AppUpdateModel()
        model.start(driver: driver)
        XCTAssertFalse(model.canCheckForUpdates)
        XCTAssertFalse(model.isConfigured)
        XCTAssertNotNil(model.errorMessage)
        XCTAssertNil(driver.onChange)
        model.start(driver: UpdateDriverStub())
        XCTAssertTrue(model.canCheckForUpdates)
        XCTAssertNil(model.errorMessage)
    }

    func testUpdateFailureDoesNotPostDashboardNoticeOrClearOtherErrors() throws {
        let suite = "RcHarness.AppUpdateNoticeTests." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let driver = UpdateDriverStub()
        model.updates.start(driver: driver)
        let audio = model.postNotice("接收设备不可用", level: .error, source: .audioOutput)
        driver.onError?("检查更新失败：网络连接失败")
        XCTAssertEqual(model.updates.errorMessage, "检查更新失败：网络连接失败")
        XCTAssertEqual(model.actionNotices.map(\.id), [audio])
        model.page = .connection
        driver.onError?("检查更新失败：获取升级信息失败")
        XCTAssertEqual(model.actionNotices.map(\.id), [audio])
        model.updates.checkForUpdates()
        XCTAssertNil(model.updates.errorMessage)
        XCTAssertEqual(model.actionNotices.map(\.id), [audio])
    }

    func testLongUpdateFailureDoesNotExpandVersionCard() async throws {
        _ = NSApplication.shared
        let suite = "RcHarness.AppUpdateLayoutTests." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let driver = UpdateDriverStub()
        model.updates.start(driver: driver)
        let host = NSHostingView(rootView: AboutPage(model: model)
            .padding(SettingsStyle.pagePadding)
            .frame(width: 900)
            .fixedSize(horizontal: false, vertical: true))
        let window = NSWindow(contentRect: NSRect(x: 100, y: 100, width: 900, height: 800),
                              styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = host
        window.makeKeyAndOrderFront(nil)
        defer { window.close() }
        await settle(host)
        let baseline = host.fittingSize.height
        driver.onError?(String(repeating: "检查更新失败：获取升级信息时出现错误，请稍后重试。", count: 8))
        await settle(host)
        XCTAssertEqual(host.fittingSize.height, baseline, accuracy: 0.1,
                       "Update failures must not change the version card layout")
    }

    private func settle(_ host: NSView) async {
        for _ in 0..<3 {
            await Task.yield()
            host.layoutSubtreeIfNeeded()
        }
    }
}

@MainActor
private final class UpdateDriverStub: AppUpdateDriving {
    var canCheckForUpdates = true
    var automaticallyChecksForUpdates = false
    var includesPrereleases = false
    var includesPrereleasesAtStart = false
    var lastUpdateCheckDate: Date?
    var onChange: (() -> Void)?
    var onError: ((String) -> Void)?
    var checks = 0
    var startError: Error?
    func start() throws {
        if let startError { throw startError }
        includesPrereleasesAtStart = includesPrereleases
    }
    func checkForUpdates() {
        checks += 1
        canCheckForUpdates = false
        onChange?()
    }
}
