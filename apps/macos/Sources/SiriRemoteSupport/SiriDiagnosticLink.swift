import Foundation
@preconcurrency import XPC

package enum SiriRemoteTransportEvent {
    case authorizing, authorizationSubmitted, authorizationRepeated, authorizationCancelled
    case ready, bound(UInt16), packet(Data), frame(Data), stopUnconfirmed, failure(String)
}

/// The administrator prompt and the daemon's reply are independent.
@MainActor
package enum SiriRemoteHandshake {
    case connecting, submitted, challenged, ready

    package enum Action: Equatable {
        case repeatedRequest, confirmed, revoked, profileRequired, packet(Data), ignore
    }

    /// Submit the verified grant with the first request. Never probe the
    /// endpoint or restart authorization if it challenges this request.
    package mutating func firstRequest(authorization: () -> xpc_object_t?) -> xpc_object_t? {
        guard self == .connecting, let request = authorization() else { return nil }
        self = .submitted
        return request
    }

    package mutating func receive(_ message: xpc_object_t, acceptPackets: Bool = true) -> Action {
        guard xpc_get_type(message) == XPC_TYPE_DICTIONARY,
              xpc_dictionary_get_count(message) == 1 else { return .ignore }
        if let required = xpc_dictionary_get_value(message, "RequiresAuth") {
            guard xpc_get_type(required) == XPC_TYPE_BOOL else { return .ignore }
            switch (self, xpc_bool_get_value(required)) {
            case (.submitted, true):
                self = .challenged
                return .repeatedRequest
            case (.ready, true):
                return .revoked
            case (.submitted, false), (.challenged, false):
                self = .ready
                return .confirmed
            default:
                return .ignore
            }
        }
        var count = 0
        guard let bytes = xpc_dictionary_get_data(message, "packet", &count),
              (5...126).contains(count) else { return .ignore }
        let record = UnsafeRawBufferPointer(start: bytes, count: count)
        if Self.requiresProfile(record) { return .profileRequired }
        guard self == .ready, acceptPackets else { return .ignore }
        return .packet(Data(record))
    }

    // PacketLogger can send a bare status or a length-prefixed 0xFC record.
    // Never search arbitrary Bluetooth traffic for a substring.
    private static let profileNotice = Array("Bluetooth Profile Required".utf8)

    private static func requiresProfile(_ record: UnsafeRawBufferPointer) -> Bool {
        let offset: Int
        switch record.count - profileNotice.count {
        case 0, 1:
            offset = 0
        case 13, 14:
            guard record.loadUnaligned(as: UInt32.self).bigEndian == record.count - 4,
                  record[12] == 0xFC else { return false }
            offset = 13
        default:
            return false
        }
        return (record.count == offset + profileNotice.count || record.last == 0)
            && record.dropFirst(offset).starts(with: profileNotice)
    }
}

/// Keep the user process's authorized connection during a live lease, but copy
/// diagnostic bytes for decoding only for the duration of a physical press.
@MainActor
package final class SiriDiagnosticLink {
    package static let profileRequiredMessage = "系统要求蓝牙诊断描述文件，请查看 Apple 的配置说明。"
    package init() {}
    package let grant = SiriDiagnosticGrant()
    private var connection: xpc_connection_t?
    private var revision = 0
    private var handshake = SiriRemoteHandshake.connecting
    private var confirmation: SiriServiceConfirmation?

    package var acceptingLivePackets = false

    package func open(receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        close()
        guard let request = handshake.firstRequest(authorization: {
            grant.message(key: "Authentication")
        }) else {
            receive(.failure("蓝牙诊断授权已失效，请重新启用。"))
            return
        }
        confirmation = SiriServiceConfirmation()
        let current = revision
        let endpoint = xpc_connection_create_mach_service("com.apple.bluetooth.BTPacketLogger",
            .main, UInt64(XPC_CONNECTION_MACH_SERVICE_PRIVILEGED))
        connection = endpoint
        let handle: @Sendable (xpc_object_t) -> Void = { [weak self] message in
            DispatchQueue.main.async { [weak self] in
                self?.handle(message, revision: current, receive: receive)
            }
        }
        // A one-shot reply can expire while the event stream is still valid.
        // Connection errors are reported by the persistent event handler.
        let handleReply: @Sendable (xpc_object_t) -> Void = { message in
            if xpc_get_type(message) != XPC_TYPE_ERROR { handle(message) }
        }
        xpc_connection_set_event_handler(endpoint, handle)
        xpc_connection_activate(endpoint)
        xpc_connection_send_message_with_reply(endpoint, request, .main, handleReply)
        receive(.authorizationSubmitted)
    }

    private func handle(_ message: xpc_object_t, revision current: Int,
                        receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        guard self.revision == current else { return }
        guard xpc_get_type(message) == XPC_TYPE_DICTIONARY else {
            receive(.failure("无法连接系统蓝牙诊断服务。请检查 macOS 是否允许蓝牙诊断。"))
            return
        }
        switch handshake.receive(message, acceptPackets: acceptingLivePackets) {
        case .ignore:
            if confirmation?.observe(message, phase: handshake) == true {
                confirmation = nil
                handshake = .ready
                receive(.ready)
            }
        case .repeatedRequest:
            confirmation = nil
            receive(.authorizationRepeated)
        case .revoked:
            receive(.failure("蓝牙诊断授权已失效，请重新启用。"))
        case .profileRequired:
            receive(.failure(Self.profileRequiredMessage))
        case .confirmed:
            confirmation = nil
            receive(.ready)
        case .packet(let data):
            receive(.packet(data))
        }
    }

    private func close() {
        revision &+= 1
        grant.cancelPending()
        if let connection { xpc_connection_cancel(connection) }
        connection = nil
        handshake = .connecting
        acceptingLivePackets = false
        confirmation = nil
    }

    package func revoke() {
        close()
        grant.revoke()
    }
}
