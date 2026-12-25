import Foundation

/// The journal contains only the owner tag and the difference from the previous
/// trace settings. It never contains a credential, device identifier or packet.
package struct SiriLiveJournal: Codable, Equatable {
    package let owner: UUID
    package var changes: [String: Previous] = [:]
    package var hadDictionary = false
    // Optional fields allow recovery of leases created by earlier builds.
    var opening: Bool?
    var removing: Set<String>?
    var offReloaded: Bool?
    var clearing: Bool?
    package var right: SiriDiagnosticGrant.Right { clearing == true ? .clearConflict : .diagnostic }
    package enum Previous: String, Codable { case missing, off }
    package init(owner: UUID) { self.owner = owner }
}

/// One authenticated client owns this transaction. Persist intent before each
/// system change so a replacement service can undo an interrupted operation.
@MainActor
package final class SiriLiveConfiguration {
    // A zero-timeout user rule cannot be preauthorized. The user process needs a
    // short, non-shared handoff to the verifier and the diagnostic service.
    // The lease itself never depends on renewing this credential.
    private static let grantLifetime = 10

    package static func policy(owner: UUID, requirement: String) -> [String: Any] {
        ["class": "user", "group": "admin", "authenticate-user": true, "shared": false,
         "timeout": grantLifetime, "allow-root": false, "comment": tag(owner),
         "identifier": SiriMicrophoneIPC.appID, "requirement": requirement]
    }

    private static func tag(_ owner: UUID) -> String { SiriMicrophoneIPC.serviceID + "." + owner.uuidString }

    package static func matches(_ rule: [String: Any], owner: UUID, restoring: Bool = false) -> Bool {
        let timeout = rule["timeout"] as? Int
        return rule["comment"] as? String == tag(owner) && rule["class"] as? String == "user"
            && rule["group"] as? String == "admin" && rule["authenticate-user"] as? Bool == true
            && rule["shared"] as? Bool == false && rule["allow-root"] as? Bool != true
            && (timeout == grantLifetime || (restoring && timeout == 0))
            && rule["rule"] == nil && rule["session-owner"] as? Bool != true
    }

    package enum Issue: Error {
        case conflictingPolicy, invalidPreferences, storage, reload, authorization(Int32), invalidSession
        case ownerChanged
        case diagnosticsInUse(SiriDiagnosticConflict.Flags)
        case preferencesChanged, interruptedRepair, recoveryPending
        package var message: String {
            switch self {
            case .conflictingPolicy: "已有其他蓝牙诊断授权规则，未覆盖。请先检查其他蓝牙诊断工具的设置。"
            case .invalidPreferences: "系统蓝牙诊断配置格式不兼容。请检查原有诊断配置，RcHarness 不会覆盖它。"
            case .diagnosticsInUse(let conflict):
                "蓝牙诊断" + [conflict != .authenticationDisabled ? "文件跟踪已开启" : nil,
                          conflict != .fileTracing ? "额外鉴权已关闭" : nil].compactMap { $0 }.joined(separator: "，")
                    + "。RcHarness 未接管这组设置。"
            case .preferencesChanged: "操作期间蓝牙诊断设置有变化，已停止写入。请检查其他语音应用。"
            case .interruptedRepair: "其他程序反复更改蓝牙诊断设置，已停止实时诊断。请退出冲突的程序后重新启用。"
            case .recoveryPending: "蓝牙诊断设置仍有冲突，暂时无法确认已恢复。请退出其他诊断程序后重新检查。"
            case .storage: "无法读写蓝牙诊断恢复记录或系统设置。"
            case .reload: "无法通知系统重新加载蓝牙诊断设置。"
            case .authorization(let code): "无法准备临时管理员授权（\(code)）。"
            case .invalidSession: "本次蓝牙诊断授权已失效，请重新启用。"
            case .ownerChanged: "登录用户或遥控器已变化，实时诊断已停止。"
            }
        }
    }

    @MainActor package protocol Store: AnyObject {
        func read() throws -> SiriLiveJournal?
        func save(_ journal: SiriLiveJournal?) throws
        func register(_ journal: SiriLiveJournal) throws
        func ownsRule(_ journal: SiriLiveJournal) throws -> Bool
        func removeRule(_ journal: SiriLiveJournal) throws
        func traces() throws -> [String: Any]?
        func persistedTraces() throws -> [String: Any]?
        func apply(_ values: [String: Any]?, replacing expected: [String: Any]?, persisted: [String: Any]?) throws
        func protectFile(replacing expected: [String: Any], for reason: SiriLiveTraceFile.Reason,
                         recheck: () throws -> Void) throws
        func reload() throws
    }

    private let store: Store
    private var pending: UUID?
    private var clearing: ClearSnapshot?
    // The one-second timeout can seal setup, but only the authenticated
    // client's confirmation establishes an active lease. Never infer it from
    // the recovery journal after a service restart.
    private enum LiveState: Equatable { case opening(UUID), sealed(UUID), active(UUID) }
    private var live: LiveState?
    private var transaction: SiriLiveJournal?
    // The two CFPreferences writes can be coalesced or flushed separately.
    // This evidence is never recovered from disk or reused by a new session.
    private struct Setup {
        let owner: UUID
        let originalFile: [String: Any]?
        let opening: [String: Any]
        let protected: [String: Any]
    }
    private var setup: Setup?
    // Memory only. Detect which source changed unrelated settings without
    // persisting any of those settings in the recovery journal.
    private var originalOtherSettings: [String: Any]?
    private var flushDeadline: DispatchWorkItem?
    private var expiry: DispatchWorkItem?
    package init(store: Store) { self.store = store }

    package func prepare(clearing conflict: SiriDiagnosticConflict? = nil) throws {
        guard try store.read() == nil else { throw Issue.invalidSession }
        var journal = SiriLiveJournal(owner: UUID())
        if let conflict {
            clearing = try clearSnapshot(for: conflict)
            journal.clearing = true
        } else {
            let cache = try store.traces()
            let disk = try store.persistedTraces()
            try Self.validate(cache ?? [:])
            try Self.validate(disk ?? [:])
            guard Self.compatibleBaseline(cache, disk) else { throw Issue.preferencesChanged }
        }
        try store.save(journal)
        transaction = journal
        try store.register(journal)
        pending = journal.owner
    }

    // Keep the pre-authorization snapshot in memory only. Recovery must remove
    // the temporary right without ever re-enabling another client's tracing.
    private struct ClearSnapshot {
        let conflict: SiriDiagnosticConflict
        let current: [String: Any]?
        let persisted: [String: Any]?
    }

    private func clearSnapshot(for conflict: SiriDiagnosticConflict) throws -> ClearSnapshot {
        let current = try store.traces()
        let persisted = try store.persistedTraces()
        guard conflict.cacheOnly == (persisted?.isEmpty ?? true) else { throw Issue.preferencesChanged }
        // A fresh service process can see an empty domain while the GUI still
        // sees cached flags. Only an explicitly confirmed cache cleanup may
        // publish off values when both sources are empty in the service.
        if !conflict.cacheOnly || current?.isEmpty == false {
            guard try Self.conflict(in: current ?? [:]) == conflict.flags else { throw Issue.preferencesChanged }
        }
        if !conflict.cacheOnly, let persisted {
            guard try Self.conflict(in: persisted) == conflict.flags,
                  persisted as NSDictionary == current as NSDictionary? else { throw Issue.preferencesChanged }
        }
        return ClearSnapshot(conflict: conflict, current: current, persisted: persisted)
    }

    /// Only the dedicated administrator right may commit this one-way change.
    /// Explicit false values also turn off flags retained by bluetoothd.
    package func clearConflict() throws {
        guard let pending, let clearing, let journal = try store.read(), journal.owner == pending,
              journal.right == .clearConflict, try store.ownsRule(journal) else { throw Issue.invalidSession }
        self.pending = nil
        self.clearing = nil
        let latest = try clearSnapshot(for: clearing.conflict)
        guard latest.current as NSDictionary? == clearing.current as NSDictionary?,
              latest.persisted as NSDictionary? == clearing.persisted as NSDictionary? else {
            throw Issue.preferencesChanged
        }
        var values = latest.persisted ?? [:]
        values[SiriDiagnosticSettings.fileTracing] = false
        values[SiriDiagnosticSettings.diagnosticAuthentication] = false
        try store.apply(values, replacing: latest.current, persisted: latest.persisted)
    }

    /// The UI can report a conflict before asking for consent. The daemon
    /// independently checks again before registration and before the first write.
    package static func readTraces() throws -> [String: Any]? {
        let domain = SiriDiagnosticSettings.domain as CFString
        guard CFPreferencesSynchronize(domain, kCFPreferencesAnyUser, kCFPreferencesAnyHost) else {
            throw Issue.storage
        }
        guard let raw = CFPreferencesCopyValue(SiriDiagnosticSettings.traces as CFString,
                                               domain, kCFPreferencesAnyUser, kCFPreferencesAnyHost)
        else { return nil }
        guard let dictionary = raw as? [String: Any] else { throw Issue.invalidPreferences }
        return dictionary
    }

    package static func validate(_ values: [String: Any]) throws {
        if let conflict = try conflict(in: values) { throw Issue.diagnosticsInUse(conflict) }
    }

    package static func conflict(in values: [String: Any]) throws -> SiriDiagnosticConflict.Flags? {
        for key in SiriDiagnosticSettings.requested.keys {
            guard let value = values[key] else { continue }
            guard CFGetTypeID(value as CFTypeRef) == CFBooleanGetTypeID() else { throw Issue.invalidPreferences }
        }
        let file = values[SiriDiagnosticSettings.fileTracing] as? Bool == true
        let disabled = values[SiriDiagnosticSettings.diagnosticAuthentication] as? Bool == true
        if file { return disabled ? .both : .fileTracing }
        return disabled ? .authenticationDisabled : nil
    }

    /// Only the signed client's explicit consent request reaches this path.
    /// The daemon verifies a real, non-shared administrator grant first.
    package func activate(schedule: SiriServiceSchedule, onFailure: @escaping (Error) -> Void) throws {
        guard let pending, var journal = try store.read(), journal.owner == pending,
              clearing == nil, journal.right == .diagnostic, try store.ownsRule(journal) else { throw Issue.invalidSession }
        self.pending = nil
        let original = try store.traces()
        var values = original ?? [:]
        let persisted = try store.persistedTraces()
        try Self.validate(values)
        try Self.validate(persisted ?? [:])
        guard Self.compatibleBaseline(original, persisted) else { throw Issue.preferencesChanged }
        originalOtherSettings = Self.otherSettings(original)
        journal.hadDictionary = original != nil || persisted != nil
        // An explicit off value on either side must survive cleanup even
        // when the other side hasn't seen the corresponding key yet.
        func previous(_ key: String) -> SiriLiveJournal.Previous {
            original?[key] == nil && persisted?[key] == nil ? .missing : .off
        }
        for (key, enabled) in SiriDiagnosticSettings.requested {
            if values[key] as? Bool == enabled { continue }
            journal.changes[key] = previous(key)
            values[key] = enabled
        }
        // Only the extra PacketLogger check changes during setup. The service
        // always requires admin authorization and never enables file logging.
        let key = SiriDiagnosticSettings.diagnosticAuthentication
        journal.changes[key] = previous(key)
        journal.opening = true
        try store.save(journal)
        live = .opening(pending)
        expiry = schedule(1) { [weak self] in
            guard let self, self.live == .opening(pending) else { return }
            do { try self.seal() } catch { onFailure(error) }
        }
        let protected = values
        values[key] = true
        do {
            try store.apply(values, replacing: original, persisted: persisted)
            setup = Setup(owner: pending, originalFile: persisted, opening: values, protected: protected)
            // A single bounded allowance for delayed disk persistence. The
            // independent one-second deadline for restoring auth is unchanged.
            flushDeadline = schedule(12) { [weak self] in
                guard self?.setup?.owner == pending else { return }
                self?.finishSetup()
            }
        } catch Issue.preferencesChanged {
            // The store refused the write. There are no preferences to undo,
            // even if another client just wrote exactly the values we expected.
            expiry?.cancel()
            expiry = nil
            live = nil
            try store.save(SiriLiveJournal(owner: pending))
            throw Issue.preferencesChanged
        }
    }

    /// Close the setup window even if the client is silent or unresponsive.
    /// Readiness still requires an independently confirmed Bluetooth channel.
    package func seal() throws {
        guard case .opening(let owner) = live, var journal = try store.read(), journal.owner == owner,
              var values = try store.traces(), matchesLive(values, opening: true)
        else { throw Issue.invalidSession }
        let key = SiriDiagnosticSettings.diagnosticAuthentication
        let before = values
        let disk = try store.persistedTraces()
        // A different partial image may have disabled a pre-existing live
        // flag. Do not re-enable it by sealing a stale copy of the cache.
        guard let setup, setup.owner == owner,
              disk as NSDictionary? == setup.originalFile as NSDictionary?
              || matchesLive(disk ?? [:], opening: true)
              || matchesLive(disk ?? [:], opening: false) else { throw Issue.preferencesChanged }
        // Close our temporary permission even if an unrelated disk setting
        // changed. Preserve the newer keys and reject the handshake below.
        let otherSettingsChanged = !Self.sameOtherSettings(before, disk)
        if otherSettingsChanged {
            guard let disk, matchesLive(disk, opening: true),
                  setup.opening as NSDictionary == before as NSDictionary else { throw Issue.preferencesChanged }
            values = disk
        }
        if let conflict = try Self.conflict(in: disk ?? [:]), conflict != .authenticationDisabled {
            throw Issue.preferencesChanged
        }
        values[key] = false
        do {
            try store.apply(values, replacing: before, persisted: disk)
        } catch Issue.preferencesChanged {
            // The first flush can also land *between* the two reads made
            // while closing. Retry only that exact transition, once.
            guard try store.read() == journal,
                  disk as NSDictionary? == setup.originalFile as NSDictionary?,
                  before as NSDictionary == setup.opening as NSDictionary,
                  let flushed = try store.persistedTraces(), matchesLive(flushed, opening: true),
                  flushed as NSDictionary == setup.opening as NSDictionary else { throw Issue.preferencesChanged }
            try store.apply(values, replacing: before, persisted: flushed)
        }
        guard try store.ownsRule(journal) else { throw Issue.invalidSession }
        try store.removeRule(journal)
        expiry?.cancel()
        expiry = nil
        guard !otherSettingsChanged else { throw Issue.preferencesChanged }
        try checkSetupFile(try store.persistedTraces(), values: values, journal: journal)
        journal.opening = false
        try store.save(journal)
        live = .sealed(owner)
    }

    private func finishSetup() {
        setup = nil
        flushDeadline?.cancel()
        flushDeadline = nil
    }

    // Only the original, non-conflicting disk snapshot can lag a verified
    // cache. A missing file is acceptable only if it was missing to begin with.
    // After convergence never accept a rollback to either earlier snapshot.
    private func checkSetupFile(_ disk: [String: Any]?, values: [String: Any], journal: SiriLiveJournal) throws {
        if let disk, matchesLive(disk, opening: false) {
            finishSetup()
            return
        }
        guard let setup, setup.owner == journal.owner, matchesLive(values, opening: false),
              values as NSDictionary == setup.protected as NSDictionary else { throw Issue.preferencesChanged }
        if try Self.conflict(in: disk ?? [:]) == nil,
           disk as NSDictionary? == setup.originalFile as NSDictionary? { return }
        guard let disk, matchesLive(disk, opening: true),
              disk as NSDictionary == setup.opening as NSDictionary else { throw Issue.preferencesChanged }
        try protectFile(disk, target: values, journal: journal, reason: .closeSetup)
        try verifyProtected(values, journal: journal)
        finishSetup()
    }

    package func confirm() throws {
        if case .opening = live { try seal() }
        guard let journal = try store.read(), journal.opening == false, journal.removing == nil,
              journal.right == .diagnostic, live == .sealed(journal.owner) || live == .active(journal.owner)
        else { throw Issue.invalidSession }
        guard let values = try store.traces() else { throw Issue.preferencesChanged }
        if live == .sealed(journal.owner) {
            // No priority until both the authenticated client and the service
            // have confirmed the session. Never repair an earlier conflict.
            guard matchesLive(values, opening: false) else { throw Issue.preferencesChanged }
            try checkSetupFile(try store.persistedTraces(), values: values, journal: journal)
            live = .active(journal.owner)
        } else {
            try verifyLiveProtections(values, journal: journal)
        }
    }

    private func verifyProtected(_ target: [String: Any], journal: SiriLiveJournal) throws {
        guard try store.read() == journal, let cache = try store.traces(),
              matchesLive(cache, opening: false), cache as NSDictionary == target as NSDictionary,
              let disk = try store.persistedTraces(), matchesLive(disk, opening: false),
              disk as NSDictionary == target as NSDictionary else { throw Issue.preferencesChanged }
    }

    private func protectFile(_ disk: [String: Any], target: [String: Any], journal: SiriLiveJournal,
                             reason: SiriLiveTraceFile.Reason) throws {
        do {
            try store.protectFile(replacing: disk, for: reason) {
                guard try store.read() == journal, let cache = try store.traces(),
                      reason == .externalConflict || matchesLive(cache, opening: false),
                      try compatibleCache(cache, protected: target) else { throw Issue.preferencesChanged }
            }
        } catch Issue.preferencesChanged {
            // A concurrent flush can install exactly the requested image first.
            // Never replay a stale write, or suppress a metadata/storage error.
            try verifyProtected(target, journal: journal)
        }
    }

    // Disk and CFPreferences can observe the same change in either order.
    // Require all four live flags and both protections in each snapshot.
    private func verifyLiveProtections(_ values: [String: Any], journal: SiriLiveJournal) throws {
        let file = try store.persistedTraces()
        if setup != nil, !matchesLive(file ?? [:], opening: false), try Self.conflict(in: file ?? [:]) != .both {
            try checkSetupFile(file, values: values, journal: journal)
            return
        }
        finishSetup()
        guard let saved = file else { throw Issue.preferencesChanged }
        let needsFile = !matchesLive(saved, opening: false)
        if !needsFile && matchesLive(values, opening: false) { return }
        if needsFile, try Self.conflict(in: saved) != .both { throw Issue.preferencesChanged }
        var protected = saved
        protected[SiriDiagnosticSettings.fileTracing] = false
        protected[SiriDiagnosticSettings.diagnosticAuthentication] = false
        guard matchesLive(protected, opening: false), try compatibleCache(values, protected: protected)
        else { throw Issue.preferencesChanged }
        do {
            if needsFile { try protectFile(saved, target: protected, journal: journal, reason: .externalConflict) }
            try reconcileCache(with: protected, journal: journal)
        } catch Issue.preferencesChanged {
            // Only a repeat of the exact same dual conflict can be retried.
            // Altered keys, malformed data and a lost owner stay terminal.
            guard try store.read() == journal, let cache = try store.traces(), let disk = try store.persistedTraces(),
                  try compatibleCache(cache, protected: protected), try compatibleCache(disk, protected: protected),
                  !matchesLive(cache, opening: false) || !matchesLive(disk, opening: false)
            else { throw Issue.preferencesChanged }
            throw Issue.interruptedRepair
        }
    }

    private func compatibleCache(_ values: [String: Any], protected: [String: Any]) throws -> Bool {
        var normalized = values
        if try Self.conflict(in: values) == .both {
            normalized[SiriDiagnosticSettings.fileTracing] = false
            normalized[SiriDiagnosticSettings.diagnosticAuthentication] = false
        }
        return matchesLive(normalized, opening: false) && normalized as NSDictionary == protected as NSDictionary
    }

    private func reconcileCache(with protected: [String: Any], journal: SiriLiveJournal) throws {
        guard try store.read() == journal,
              let cache = try store.traces(), try compatibleCache(cache, protected: protected),
              let disk = try store.persistedTraces(), matchesLive(disk, opening: false),
              disk as NSDictionary == protected as NSDictionary
        else { throw Issue.preferencesChanged }
        if matchesLive(cache, opening: false) {
            try store.reload()
        } else {
            do {
                try store.apply(protected, replacing: cache, persisted: disk)
            } catch Issue.preferencesChanged {
                try verifyProtected(protected, journal: journal)
                try store.reload()
            }
        }
        try verifyProtected(protected, journal: journal)
    }

    private static func otherSettings(_ values: [String: Any]?) -> [String: Any] {
        (values ?? [:]).filter { SiriDiagnosticSettings.requested[$0.key] == nil }
    }

    package static func sameOtherSettings(_ lhs: [String: Any]?, _ rhs: [String: Any]?) -> Bool {
        otherSettings(lhs) as NSDictionary == otherSettings(rhs) as NSDictionary
    }

    // Both sources have already passed type and conflict validation. Do
    // not claim ownership of a pre-existing diagnostic or republish a stale one.
    package static func compatibleBaseline(_ lhs: [String: Any]?, _ rhs: [String: Any]?) -> Bool {
        sameOtherSettings(lhs, rhs) && SiriDiagnosticSettings.requested.allSatisfy { key, enabled in
            !enabled || (lhs?[key] as? Bool == true) == (rhs?[key] as? Bool == true)
        }
    }

    private func matchesLive(_ values: [String: Any], opening: Bool) -> Bool {
        SiriDiagnosticSettings.requested.allSatisfy { key, expected in
            guard let value = values[key], CFGetTypeID(value as CFTypeRef) == CFBooleanGetTypeID() else { return false }
            return value as? Bool == (key == SiriDiagnosticSettings.diagnosticAuthentication ? opening : expected)
        }
    }

    /// bluetoothd may retain its last values when the dictionary disappears.
    /// Reload explicit off values before removing keys that used to be absent.
    /// Retain the journal until both reloads succeed, including after a crash.
    package func restore(schedule: SiriServiceSchedule, recovering: Bool = false, completion: @escaping (Error?) -> Void) {
        let owner = transaction
        let original = originalOtherSettings
        originalOtherSettings = nil
        transaction = nil
        pending = nil
        clearing = nil
        live = nil
        finishSetup()
        expiry?.cancel()
        expiry = nil
        do {
            // Only daemon startup may recover a lease with no in-memory owner.
            // A failed preflight or stale client cannot clean a newer journal.
            let saved: SiriLiveJournal?
            do { saved = try store.read() }
            catch {
                if let owner { try store.removeRule(owner) }
                throw error
            }
            guard var journal = saved, recovering || journal.owner == owner?.owner else {
                if let owner { try store.removeRule(owner) }
                completion(nil)
                return
            }
            guard !journal.changes.isEmpty else {
                try store.removeRule(journal)
                try store.save(nil)
                completion(nil)
                return
            }
            do {
                if journal.offReloaded != true { try turnOff(&journal, original: original) }
            } catch {
                // A conflicting file or a failed reload must not extend the
                // lifetime of the temporary rule. Keep the journal for recovery.
                try store.removeRule(journal)
                // A deferred retry may only finish this same transaction.
                transaction = journal
                originalOtherSettings = original
                if case Issue.preferencesChanged = error { throw Issue.recoveryPending }
                if case Issue.invalidPreferences = error { throw Issue.recoveryPending }
                throw error
            }
            try store.removeRule(journal)
            let restored = journal
            _ = schedule(1) { [self] in
                do {
                    guard let saved = try store.read(), saved == restored,
                          let keys = saved.removing else { throw Issue.invalidSession }
                    let before = try store.traces()
                    var latest = before
                    for key in keys where saved.changes[key] != nil && SiriDiagnosticSettings.requested[key] != nil {
                        guard let current = latest?[key], CFGetTypeID(current as CFTypeRef) == CFBooleanGetTypeID(),
                              current as? Bool == false else { continue }
                        latest?.removeValue(forKey: key)
                    }
                    let disk = try store.persistedTraces()
                    if !keys.isEmpty, Self.compatibleBaseline(before, disk),
                       canRestore(cache: before, disk: disk, opening: false) {
                        try store.apply(!saved.hadDictionary && latest?.isEmpty == true ? nil : latest,
                                        replacing: before, persisted: disk)
                    }
                    try store.save(nil)
                    completion(nil)
                } catch { completion(error) }
            }
        } catch { completion(error) }
    }

    private func turnOff(_ journal: inout SiriLiveJournal, original: [String: Any]?) throws {
        let before = try store.traces()
        let disk = try store.persistedTraces()
        if !canRestore(cache: before, disk: disk, opening: journal.opening == true) {
            if journal.opening == true {
                // One source may still contain our initial grant. Keep the
                // journal until it converges. A matching external conflict
                // is not our opening image (canRestore accepts that image).
                // Yield it to the explicit, separately authorized clear path.
                guard let before, let disk, before as NSDictionary == disk as NSDictionary,
                      let flags = try? Self.conflict(in: before),
                      (try? Self.conflict(in: disk)) == flags else { throw Issue.recoveryPending }
            }
            // The active settings no longer belong to this lease. In
            // particular, never rewrite/reload another client's file traces.
            journal.removing = []
            journal.offReloaded = true
            try store.save(journal)
            return
        }
        var values = before ?? [:]
        if !Self.sameOtherSettings(before, disk) {
            // Only one side may have moved away from the common baseline.
            // Preserve its additions, edits and deletions. Never guess after
            // a restart, or when both sides contain different edits.
            guard let original else { throw Issue.recoveryPending }
            if Self.sameOtherSettings(before, original) {
                values = values.filter { SiriDiagnosticSettings.requested[$0.key] != nil }
                values.merge(Self.otherSettings(disk)) { _, current in current }
            } else if !Self.sameOtherSettings(disk, original) {
                throw Issue.recoveryPending
            }
        }
        // These live flags were already on in both sources at activation.
        // If either side has since switched one off, never turn it back on
        // by copying a stale cache while closing our own changes.
        for (key, enabled) in SiriDiagnosticSettings.requested where enabled && journal.changes[key] == nil {
            if values[key] as? Bool == true && disk?[key] as? Bool != true {
                values[key] = disk?[key]
            }
        }
        var removing = journal.removing ?? []
        for (key, previous) in journal.changes {
            guard let ours = SiriDiagnosticSettings.requested[key] else { continue }
            if let current = values[key] {
                let closing = key == SiriDiagnosticSettings.diagnosticAuthentication && journal.opening == true
                guard CFGetTypeID(current as CFTypeRef) == CFBooleanGetTypeID(),
                      closing || current as? Bool == ours else { continue }
            }
            // A deleted preference doesn't imply that bluetoothd forgot it.
            if previous == .missing || values[key] == nil { removing.insert(key) }
            values[key] = false
        }
        journal.removing = removing
        if before == nil { journal.hadDictionary = false }
        // If recording cleanup intent fails, still attempt to close the
        // diagnostic window before handing recovery back to launchd.
        do { try store.save(journal) } catch {
            try store.apply(values, replacing: before, persisted: disk)
            throw error
        }
        try store.apply(values, replacing: before, persisted: disk)
        if journal.opening == true {
            let cache = try store.traces()
            guard let flag = cache?[SiriDiagnosticSettings.diagnosticAuthentication],
                  CFGetTypeID(flag as CFTypeRef) == CFBooleanGetTypeID(), flag as? Bool == false,
                  try Self.conflict(in: store.persistedTraces() ?? [:]) == nil else {
                throw Issue.recoveryPending
            }
        }
        journal.offReloaded = true
        journal.opening = false
        try store.save(journal)
    }

    private func canRestore(cache: [String: Any]?, disk: [String: Any]?, opening: Bool) -> Bool {
        for snapshot in [cache, disk].compactMap({ $0 }) {
            if opening && matchesLive(snapshot, opening: true) { continue }
            do { try Self.validate(snapshot) } catch { return false }
        }
        return true
    }
}
