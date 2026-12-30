import Combine
import Foundation
import Sparkle

/// Sparkle owns the automatic check schedule. RcHarness supplies the
/// user's channel preference before the first scheduled check can run.
@MainActor
protocol AppUpdateDriving: AnyObject {
    var canCheckForUpdates: Bool { get }
    var automaticallyChecksForUpdates: Bool { get set }
    var includesPrereleases: Bool { get set }
    var lastUpdateCheckDate: Date? { get }
    var onChange: (() -> Void)? { get set }
    var onError: ((String) -> Void)? { get set }
    func start() throws
    func checkForUpdates()
}

@MainActor
final class AppUpdateModel: ObservableObject {
    private let defaults: UserDefaults
    @Published var includesPrereleases: Bool {
        didSet {
            defaults.set(includesPrereleases, forKey: SettingsKeys.includesPrereleases)
            driver?.includesPrereleases = includesPrereleases
        }
    }
    @Published private(set) var canCheckForUpdates = false
    @Published private(set) var automaticallyChecksForUpdates = false
    @Published private(set) var lastUpdateCheckDate: Date?
    @Published private(set) var errorMessage: String? {
        didSet {
            if let errorMessage {
                Log.settings.error("Updater: \(errorMessage, privacy: .public)")
            }
        }
    }
    @Published private(set) var isConfigured = false
    private var driver: AppUpdateDriving?

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        includesPrereleases = defaults.bool(forKey: SettingsKeys.includesPrereleases)
    }

    func start(bundle: Bundle = .main) {
        guard driver == nil else { return }
        guard let feed = Self.configuredFeed(bundle.infoDictionary ?? [:]),
              bundle.bundleURL.pathExtension == "app" else {
            errorMessage = tr("此构建尚未配置更新，请从版本历史下载正式版。", "Updates are unavailable in this build. Download a release from version history.")
            return
        }
        start(driver: SparkleUpdateDriver(stableFeed: feed))
    }

    static func hasValidConfiguration(_ info: [String: Any]) -> Bool {
        configuredFeed(info) != nil
    }

    private static func configuredFeed(_ info: [String: Any]) -> URL? {
        guard let feed = info["SUFeedURL"] as? String,
              let url = URL(string: feed),
              url.scheme == "https",
              let host = url.host,
              !host.isEmpty,
              let key = info["SUPublicEDKey"] as? String,
              Data(base64Encoded: key)?.count == 32 else { return nil }
        return url
    }

    func start(driver: AppUpdateDriving) {
        guard self.driver == nil else { return }
        self.driver = driver
        driver.includesPrereleases = includesPrereleases
        driver.onChange = { [weak self] in self?.refresh() }
        driver.onError = { [weak self] message in self?.errorMessage = message }
        do {
            try driver.start()
            isConfigured = true
            errorMessage = nil
            refresh()
        } catch {
            driver.onChange = nil
            driver.onError = nil
            self.driver = nil
            errorMessage = tr("更新服务无法启动：\(error.localizedDescription)", "Couldn’t start the updater: \(error.localizedDescription)")
        }
    }

    func checkForUpdates() {
        guard canCheckForUpdates else { return }
        errorMessage = nil
        driver?.checkForUpdates()
        refresh()
    }

    func setAutomaticallyChecksForUpdates(_ enabled: Bool) {
        guard isConfigured else { return }
        driver?.automaticallyChecksForUpdates = enabled
        refresh()
    }

    private func refresh() {
        guard let driver else { return }
        canCheckForUpdates = driver.canCheckForUpdates
        automaticallyChecksForUpdates = driver.automaticallyChecksForUpdates
        lastUpdateCheckDate = driver.lastUpdateCheckDate
    }
}

enum AppUpdateReleasePolicy {
    static func isSupported(_ version: String) -> Bool {
        let pattern = #/(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}(?:-(?:alpha|beta|rc)\.[1-9][0-9]*)?/#
        return version.wholeMatch(of: pattern) != nil
    }

    static func compare(_ lhs: String, _ rhs: String) -> ComparisonResult {
        // Sparkle stops parsing at a hyphen. Its native "1.0beta.2" form
        // orders numeric suffixes correctly and ranks the final release last.
        SUStandardVersionComparator().compareVersion(
            lhs.replacingOccurrences(of: "-", with: ""),
            toVersion: rhs.replacingOccurrences(of: "-", with: "")
        )
    }

    static func bestUpdate(in items: [SUAppcastItem], currentVersion: String,
                           includesPrereleases: Bool = false) -> SUAppcastItem {
        let comparator = SUStandardVersionComparator()
        let latest = items.filter { item in
            guard isSupported(item.displayVersionString) else { return false }
            if item.displayVersionString.contains("-") {
                return includesPrereleases && item.channel == AppUpdateFeed.channel
            }
            return item.channel == nil
        }.max {
            let releaseOrder = compare($0.displayVersionString, $1.displayVersionString)
            if releaseOrder == .orderedSame {
                return comparator.compareVersion($0.versionString, toVersion: $1.versionString)
                    == .orderedAscending
            }
            return releaseOrder == .orderedAscending
        }
        // Local builds can use a release version for CFBundleVersion while CI
        // uses a run number. Only a newer display version is a new release.
        guard let latest,
              compare(latest.displayVersionString, currentVersion) == .orderedDescending else {
            return SUAppcastItem.empty()
        }
        return latest
    }
}

@MainActor
private final class SparkleUpdateDriver: NSObject, AppUpdateDriving, SPUUpdaterDelegate {
    private let stableFeed: URL
    private var selectedFeed: URL?
    private var isResolvingFeed = false
    private var backgroundFeedReady = false
    private var controller: SPUStandardUpdaterController!
    private var observations: [NSKeyValueObservation] = []
    var onChange: (() -> Void)?
    var onError: ((String) -> Void)?

    init(stableFeed: URL) {
        self.stableFeed = stableFeed
    }

    var includesPrereleases = false
    var canCheckForUpdates: Bool { !isResolvingFeed && controller.updater.canCheckForUpdates }
    var automaticallyChecksForUpdates: Bool {
        get { controller.updater.automaticallyChecksForUpdates }
        set { controller.updater.automaticallyChecksForUpdates = newValue }
    }
    var lastUpdateCheckDate: Date? { controller.updater.lastUpdateCheckDate }

    func start() throws {
        controller = SPUStandardUpdaterController(
            startingUpdater: false,
            updaterDelegate: self,
            userDriverDelegate: self
        )
        try controller.updater.start()
        // Keep the UI in sync with preferences changed in Sparkle's own window.
        observations = [
            controller.updater.observe(\.canCheckForUpdates) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.onChange?() }
            },
            controller.updater.observe(\.automaticallyChecksForUpdates) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.onChange?() }
            },
            controller.updater.observe(\.lastUpdateCheckDate) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.onChange?() }
            },
        ]
    }

    func checkForUpdates() {
        if includesPrereleases && !controller.updater.sessionInProgress {
            resolveFeed(background: false)
        } else {
            controller.checkForUpdates(nil)
        }
    }

    // Sparkle asks for the feed URL synchronously. Defer only scheduled
    // prerelease checks until the same async lookup used by manual checks finishes.
    private enum FeedLookup: Error { case pending }

    func updater(_ updater: SPUUpdater, mayPerform updateCheck: SPUUpdateCheck) throws {
        guard updateCheck == .updatesInBackground else { return }
        defer { backgroundFeedReady = false }
        if includesPrereleases && !backgroundFeedReady { throw FeedLookup.pending }
    }

    private func resolveFeed(background: Bool) {
        guard !isResolvingFeed else { return }
        isResolvingFeed = true
        onChange?()
        Task {
            do {
                selectedFeed = try await AppUpdateFeed.prereleaseURL(for: stableFeed)
            } catch {
                selectedFeed = nil
                Log.settings.error("预发布版查询失败，继续检查正式版：\(error.localizedDescription, privacy: .public)")
            }
            isResolvingFeed = false
            defer { onChange?() }
            if background {
                guard automaticallyChecksForUpdates, !controller.updater.sessionInProgress else { return }
                backgroundFeedReady = true
                controller.updater.checkForUpdatesInBackground()
            } else {
                controller.checkForUpdates(nil)
            }
        }
    }

    func feedURLString(for updater: SPUUpdater) -> String? {
        includesPrereleases ? selectedFeed?.absoluteString : nil
    }

    func allowedChannels(for updater: SPUUpdater) -> Set<String> {
        includesPrereleases ? [AppUpdateFeed.channel] : []
    }

    func bestValidUpdate(in appcast: SUAppcast, for updater: SPUUpdater) -> SUAppcastItem? {
        AppUpdateReleasePolicy.bestUpdate(in: appcast.items, currentVersion: AppInfo.version,
                                          includesPrereleases: includesPrereleases)
    }

    func updater(_ updater: SPUUpdater, didAbortWithError error: Error) {
        if case FeedLookup.pending = error {
            if automaticallyChecksForUpdates { resolveFeed(background: true) }
            return
        }
        // Sparkle presents a successful "up to date" result itself.
        let error = error as NSError
        if error.domain == SUSparkleErrorDomain,
           [Int(SUError.noUpdateError.rawValue),
            Int(SUError.installationCanceledError.rawValue)].contains(error.code) {
            return
        }
        onError?(tr("检查更新失败：\(error.localizedDescription)", "Update check failed: \(error.localizedDescription)"))
    }
}

// Sparkle only sees the numeric bundle version. Include the installed suffix
// so the prompt can distinguish, for example, 1.9.0-rc.1 from 1.9.0.
extension SparkleUpdateDriver: SPUStandardUserDriverDelegate, SUVersionDisplay {
    nonisolated func standardUserDriverRequestsVersionDisplayer() -> SUVersionDisplay? {
        AppInfo.version.contains("-") ? self : nil
    }

    nonisolated func formatUpdateVersion(fromUpdate update: SUAppcastItem,
                                         andBundleDisplayVersion installed: AutoreleasingUnsafeMutablePointer<NSString>,
                                         withBundleVersion build: String) -> String {
        installed.pointee = AppInfo.version as NSString
        return update.displayVersionString
    }

    nonisolated func formatBundleDisplayVersion(_ version: String, withBundleVersion build: String,
                                               matchingUpdate update: SUAppcastItem?) -> String {
        AppInfo.version
    }
}
