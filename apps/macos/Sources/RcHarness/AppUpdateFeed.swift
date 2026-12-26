import Foundation

/// GitHub's "latest" URL only serves stable releases. Use the public release
/// list solely to locate a signed appcast for the installed architecture.
enum AppUpdateFeed {
    private struct Release: Decodable {
        struct Asset: Decodable { let name: String }
        let tagName: String
        let draft: Bool
        let prerelease: Bool
        let assets: [Asset]

        var version: String { String(tagName.dropFirst()) }
    }

    static let channel = "prerelease"

    static func prereleaseURL(for stableFeed: URL) async throws -> URL? {
        let url = URL(string: "https://api.github.com/repos/tokenzz-vip/RcHarness/releases?per_page=100")!
        let (data, response) = try await URLSession.shared.data(for: URLRequest(url: url, timeoutInterval: 8))
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
        return try prereleaseURL(for: stableFeed, releases: data)
    }

    static func prereleaseURL(for stableFeed: URL, releases: Data) throws -> URL? {
        let filename = stableFeed.lastPathComponent
        let root = AppInfo.history
        guard stableFeed == root.appending(path: "latest/download/\(filename)"),
              ["appcast-arm64.xml", "appcast-x86_64.xml"].contains(filename) else { return nil }

        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let candidates = try decoder.decode([Release].self, from: releases).filter { release in
            !release.draft &&
            release.tagName.hasPrefix("v") &&
            AppUpdateReleasePolicy.isSupported(release.version) &&
            release.prerelease == release.tagName.contains("-") &&
            release.assets.contains { $0.name == filename }
        }
        let newest = candidates.max {
            AppUpdateReleasePolicy.compare($0.version, $1.version) == .orderedAscending
        }
        guard let newest, newest.prerelease else { return nil }
        return root.appending(path: "download/\(newest.tagName)/\(filename)")
    }
}
