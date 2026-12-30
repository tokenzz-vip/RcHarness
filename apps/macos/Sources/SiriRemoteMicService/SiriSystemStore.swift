import Foundation
import Security
import SiriRemoteSupport

/// Fixed destinations only. Neither the preference names, authorization policy
/// nor the reload command can be supplied by an IPC client.
@MainActor
final class SiriSystemStore: SiriLiveConfiguration.Store {
    private typealias Issue = SiriLiveConfiguration.Issue
    private let journal = SiriMicrophoneIPC.recoveryJournal
    private let domain = SiriDiagnosticSettings.domain as CFString
    private let key = SiriDiagnosticSettings.traces as CFString

    func read() throws -> SiriLiveJournal? {
        do {
            let data = try Data(contentsOf: journal)
            return try PropertyListDecoder().decode(SiriLiveJournal.self, from: data)
        } catch CocoaError.fileReadNoSuchFile { return nil }
        catch { throw Issue.storage }
    }

    func save(_ value: SiriLiveJournal?) throws {
        do {
            if let value {
                try PropertyListEncoder().encode(value).write(to: journal, options: .atomic)
            } else {
                try FileManager.default.removeItem(at: journal)
            }
        } catch { throw Issue.storage }
    }

    private func definition(_ right: SiriDiagnosticGrant.Right) throws -> [String: Any]? {
        var dictionary: CFDictionary?
        let status = AuthorizationRightGet(right.rawValue, &dictionary)
        if status == errAuthorizationDenied { return nil }
        guard status == errAuthorizationSuccess, let result = dictionary as? [String: Any] else {
            throw Issue.authorization(status)
        }
        return result
    }

    private func modifyRule(_ operation: (AuthorizationRef) -> OSStatus) throws {
        var reference: AuthorizationRef?
        let status = AuthorizationCreate(nil, nil, [], &reference)
        guard status == errAuthorizationSuccess, let reference else { throw Issue.authorization(status) }
        defer { AuthorizationFree(reference, [.destroyRights]) }
        let result = operation(reference)
        guard result == errAuthorizationSuccess else { throw Issue.authorization(result) }
    }

    func register(_ journal: SiriLiveJournal) throws {
        guard let requirement = SiriMicrophoneIPC.requirement(for: SiriMicrophoneIPC.appID) else {
            throw Issue.invalidSession
        }
        let prompt: String
        switch journal.right {
        case .diagnostic:
            prompt = "遥控器麦克风需开启蓝牙实时诊断。连接时会短暂关闭本机蓝牙诊断的额外验证。退出后停止收音，诊断仍在后台运行。可在「连接与语音」停用。"
        case .clearConflict:
            prompt = "允许逍遥控（RcHarness）按检测到的冲突关闭全机蓝牙诊断文件跟踪或恢复额外鉴权。不会启用麦克风。"
        }
        let policy = SiriLiveConfiguration.policy(owner: journal.owner, requirement: requirement)
        guard try definition(journal.right) == nil else { throw Issue.conflictingPolicy }
        try modifyRule {
            AuthorizationRightSet($0, journal.right.rawValue, policy as CFDictionary, prompt as CFString, nil, nil)
        }
        guard try ownsRule(journal) else { throw Issue.invalidSession }
    }

    func ownsRule(_ journal: SiriLiveJournal) throws -> Bool {
        guard let rule = try definition(journal.right) else { return false }
        return SiriLiveConfiguration.matches(rule, owner: journal.owner)
    }

    func removeRule(_ journal: SiriLiveJournal) throws {
        guard let rule = try definition(journal.right),
              SiriLiveConfiguration.matches(rule, owner: journal.owner, restoring: true) else { return }
        try modifyRule { AuthorizationRightRemove($0, journal.right.rawValue) }
        guard try definition(journal.right) == nil else { throw Issue.conflictingPolicy }
    }

    func traces() throws -> [String: Any]? {
        try SiriLiveConfiguration.readTraces()
    }

    func persistedTraces() throws -> [String: Any]? {
        try SiriDiagnosticSettings.persistedTraces()
    }

    func protectFile(replacing expected: [String: Any], for reason: SiriLiveTraceFile.Reason,
                     recheck: () throws -> Void) throws {
        try SiriLiveTraceFile.protect(at: SiriDiagnosticSettings.preferencesURL, replacing: expected,
                                      for: reason, recheck: recheck)
        switch reason {
        case .closeSetup:
            Log.service.notice("Closed the pending setup write in the Bluetooth diagnostic preferences file")
        case .externalConflict:
            Log.service.notice("Restored both protections in the live Bluetooth diagnostic preferences file")
        }
    }

    static func observeTraceChange(_ changed: @escaping @MainActor () -> Void) -> (() -> Void)? {
        let fd = open(SiriDiagnosticSettings.preferencesURL.path, O_EVTONLY | O_CLOEXEC | O_NOFOLLOW)
        guard fd >= 0 else { return nil }
        let source = DispatchSource.makeFileSystemObjectSource(
            fileDescriptor: fd, eventMask: [.write, .rename, .delete, .revoke], queue: .main)
        source.setEventHandler { changed() }
        source.setCancelHandler { close(fd) }
        source.activate()
        return { source.cancel() }
    }

    func apply(_ values: [String: Any]?, replacing expected: [String: Any]?, persisted: [String: Any]?) throws {
        let current = try traces()
        let file = try persistedTraces()
        // NSNumber(1) compares equal to true in NSDictionary. Validate types
        // again at the write boundary, even when the snapshots compare equal.
        _ = try SiriLiveConfiguration.conflict(in: current ?? [:])
        _ = try SiriLiveConfiguration.conflict(in: file ?? [:])
        guard current as NSDictionary? == expected as NSDictionary?,
              file as NSDictionary? == persisted as NSDictionary? else { throw Issue.preferencesChanged }
        CFPreferencesSetValue(key, values as CFDictionary?, domain, kCFPreferencesAnyUser, kCFPreferencesAnyHost)
        guard try traces() as NSDictionary? == values as NSDictionary? else { throw Issue.storage }
        try reload()
    }

    func reload() throws {
        let reload = Process()
        reload.executableURL = URL(fileURLWithPath: "/usr/bin/killall")
        reload.arguments = ["-USR1", "-u", "root", "bluetoothd"]
        reload.standardOutput = FileHandle.nullDevice
        reload.standardError = FileHandle.nullDevice
        do { try reload.run() } catch { throw Issue.reload }
        reload.waitUntilExit()
        guard reload.terminationStatus == 0 else { throw Issue.reload }
    }
}
