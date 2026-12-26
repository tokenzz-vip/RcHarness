import Foundation
import Security
import XPC

/// Interactive rights belong to the user process. The daemon may only borrow an
/// existing right for the authenticated peer's current request.
@MainActor
package final class SiriDiagnosticGrant {
    package enum Right: String, Codable, Sendable {
        case diagnostic = "com.apple.PacketLogger.HCI"
        case clearConflict = "vip.tokenzz.rcharness.siri-mic.clear-conflict"
    }

    package nonisolated static let authorizationFlags: AuthorizationFlags = [.interactionAllowed, .extendRights, .preAuthorize]
    private let right: Right
    private var authorization: AuthorizationRef?
    private var borrowed = false
    private var revision = 0

    package init(right: Right = .diagnostic) {
        self.right = right
    }

    package nonisolated static func canSubmit(_ rights: UnsafePointer<AuthorizationRights>?,
                                              right: Right = .diagnostic) -> Bool {
        guard let rights = rights?.pointee, rights.count == 1, let item = rights.items?.pointee else { return false }
        // The requested item has no flags. For a zero-timeout user rule authd
        // can return success with the preAuthorize bit instead of canNotPreAuthorize.
        return String(cString: item.name) == right.rawValue && item.flags == 0
    }

    private func withRight(_ action: (UnsafeMutablePointer<AuthorizationRights>) -> Void) {
        right.rawValue.withCString { name in
            var item = AuthorizationItem(name: name, valueLength: 0, value: nil, flags: 0)
            withUnsafeMutablePointer(to: &item) { pointer in
                var rights = AuthorizationRights(count: 1, items: pointer)
                action(&rights)
            }
        }
    }

    package func acquire(receive: @escaping (SiriRemoteTransportEvent) -> Void,
                         ready: @escaping () -> Void) {
        var reference: AuthorizationRef?
        guard authorization == nil,
              AuthorizationCreate(nil, nil, [], &reference) == errAuthorizationSuccess, let reference else {
            receive(.failure(right == .clearConflict ? "无法请求清除蓝牙诊断设置的管理员授权。"
                                                      : "请在「连接与语音」中重新授权 Siri Remote 麦克风。"))
            return
        }
        let current = revision
        receive(.authorizing)
        withRight { rights in
            AuthorizationCopyRightsAsync(reference, rights, nil, Self.authorizationFlags) { [weak self, right] status, granted in
                let valid = status == errAuthorizationSuccess && Self.canSubmit(granted, right: right)
                if let granted { AuthorizationFreeItemSet(granted) }
                DispatchQueue.main.async { [weak self] in
                    guard let self, self.revision == current else {
                        AuthorizationFree(reference, [.destroyRights])
                        return
                    }
                    guard valid else {
                        AuthorizationFree(reference, [.destroyRights])
                        let operation = right == .clearConflict ? "清除蓝牙诊断冲突" : "蓝牙诊断"
                        switch status {
                        case errAuthorizationCanceled: receive(.authorizationCancelled)
                        case errAuthorizationDenied: receive(.failure("管理员未批准\(operation)。"))
                        case errAuthorizationSuccess: receive(.failure("系统未授予\(operation)所需的预授权。"))
                        default: receive(.failure("未获得\(operation)所需的授权（\(status)）。"))
                        }
                        return
                    }
                    self.authorization = reference
                    ready()
                }
            }
        }
    }

    /// Send only after the peer has passed the signature requirement. The
    /// external form is ephemeral and never part of a Codable message.
    package func message(key: String) -> xpc_object_t? {
        guard right == .diagnostic || key == "grant" else { return nil }
        var form = AuthorizationExternalForm()
        defer { _ = withUnsafeMutableBytes(of: &form) { $0.initializeMemory(as: UInt8.self, repeating: 0) } }
        guard let authorization, AuthorizationMakeExternalForm(authorization, &form) == errAuthorizationSuccess else {
            return nil
        }
        let message = xpc_dictionary_create_empty()
        withUnsafeBytes(of: form) { xpc_dictionary_set_data(message, key, $0.baseAddress!, $0.count) }
        return message
    }

    package func accept(_ message: xpc_object_t) -> OSStatus {
        guard authorization == nil, xpc_get_type(message) == XPC_TYPE_DICTIONARY,
              xpc_dictionary_get_count(message) == 1 else { return errAuthorizationInvalidRef }
        var count = 0
        guard let bytes = xpc_dictionary_get_data(message, "grant", &count),
              count == MemoryLayout<AuthorizationExternalForm>.size else { return errAuthorizationInvalidRef }
        var form = bytes.loadUnaligned(as: AuthorizationExternalForm.self)
        defer { _ = withUnsafeMutableBytes(of: &form) { $0.initializeMemory(as: UInt8.self, repeating: 0) } }
        var reference: AuthorizationRef?
        let imported = AuthorizationCreateFromExternalForm(&form, &reference)
        guard imported == errAuthorizationSuccess else { return imported }
        guard let reference else { return errAuthorizationInvalidRef }
        let status = verify(reference)
        guard status == errAuthorizationSuccess else {
            AuthorizationFree(reference, [])
            return status
        }
        borrowed = true
        authorization = reference
        return errAuthorizationSuccess
    }

    /// Check again after the daemon releases its borrowed reference. Never
    /// renew a grant, prompt, or send an expired right to the system service.
    package func verifyCurrent() -> OSStatus {
        guard let authorization else { return errAuthorizationInvalidRef }
        return verify(authorization)
    }

    private func verify(_ reference: AuthorizationRef) -> OSStatus {
        var status = errAuthorizationDenied
        withRight { rights in
            var granted: UnsafeMutablePointer<AuthorizationRights>?
            status = AuthorizationCopyRights(reference, rights, nil, [], &granted)
            if status == errAuthorizationSuccess && !Self.canSubmit(granted, right: right) { status = errAuthorizationDenied }
            if let granted { AuthorizationFreeItemSet(granted) }
        }
        return status
    }

    package func cancelPending() { revision &+= 1 }

    package func revoke() {
        cancelPending()
        if let authorization { AuthorizationFree(authorization, borrowed ? [] : [.destroyRights]) }
        authorization = nil
        borrowed = false
    }
}
