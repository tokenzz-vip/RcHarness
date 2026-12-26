import Foundation

/// An external tool can atomically replace the plist without invalidating the
/// service's CFPreferences cache. Re-setting a cached value can then be a no-op.
/// Only the two protection flags may be turned off by this file transaction.
@MainActor
package enum SiriLiveTraceFile {
    private typealias Issue = SiriLiveConfiguration.Issue
    package enum Reason { case closeSetup, externalConflict }

    private struct Snapshot: Equatable {
        let device: dev_t
        let inode: ino_t
        let mode: mode_t
        let group: gid_t
        let data: Data

        init(_ url: URL) throws {
            let fd = open(url.path, O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK)
            guard fd >= 0 else { throw Issue.storage }
            let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
            defer { try? file.close() }
            var info = stat()
            guard fstat(fd, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG,
                  info.st_uid == geteuid(), info.st_nlink == 1, info.st_mode & 0o022 == 0,
                  let bytes = try file.readToEnd(), bytes.count == info.st_size
            else { throw Issue.storage }
            device = info.st_dev
            inode = info.st_ino
            mode = info.st_mode
            group = info.st_gid
            data = bytes
        }
    }

    package static func protect(at url: URL, replacing expected: [String: Any],
                                for reason: Reason = .externalConflict,
                                recheck: () throws -> Void) throws {
        let original = try Snapshot(url)
        var format = PropertyListSerialization.PropertyListFormat.binary
        guard var domain = try PropertyListSerialization.propertyList(from: original.data, format: &format)
                as? [String: Any],
              var traces = domain[SiriDiagnosticSettings.traces] as? [String: Any],
              traces as NSDictionary == expected as NSDictionary,
              SiriDiagnosticSettings.requested.keys.allSatisfy({ key in
                  guard let flag = traces[key] else { return false }
                  let enabled = key != SiriDiagnosticSettings.fileTracing || reason == .externalConflict
                  return CFGetTypeID(flag as CFTypeRef) == CFBooleanGetTypeID() && flag as? Bool == enabled
              }) else { throw Issue.preferencesChanged }
        traces[SiriDiagnosticSettings.fileTracing] = false
        traces[SiriDiagnosticSettings.diagnosticAuthentication] = false
        domain[SiriDiagnosticSettings.traces] = traces
        let data = try PropertyListSerialization.data(fromPropertyList: domain, format: format, options: 0)
        let temporary = url.deletingLastPathComponent().appendingPathComponent(".rcharness-\(UUID().uuidString)")
        try data.write(to: temporary, options: .withoutOverwriting)
        let manager = FileManager.default
        defer { try? manager.removeItem(at: temporary) }
        try recheck()
        guard try Snapshot(url) == original else { throw Issue.preferencesChanged }
        // Keep the original file's metadata, including its access permissions.
        _ = try manager.replaceItemAt(url, withItemAt: temporary)
        let installed = try Snapshot(url)
        guard installed.mode == original.mode, installed.group == original.group else { throw Issue.storage }
        guard installed.data == data else { throw Issue.preferencesChanged }
    }
}
