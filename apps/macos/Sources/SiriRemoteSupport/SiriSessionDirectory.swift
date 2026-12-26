import Foundation
@preconcurrency import XPC

/// A rendezvous for the signed user's session process. This protocol is
/// intentionally separate from the daemon's authorization/configuration IPC.
package enum SiriSessionDirectory {
    private static let publishKey = "session.v1.publish"
    private static let lookupKey = "session.v1.lookup"
    private static let publishedKey = "session.v1.published"
    private static let endpointKey = "session.v1.endpoint"
    private static let absentKey = "session.v1.absent"
    private static let deniedKey = "session.v1.denied"

    private static func message(_ key: String, _ value: xpc_object_t = xpc_bool_create(true)) -> xpc_object_t {
        let result = xpc_dictionary_create_empty()
        xpc_dictionary_set_value(result, key, value)
        return result
    }

    private static func value(_ message: xpc_object_t, _ key: String) -> xpc_object_t? {
        guard xpc_get_type(message) == XPC_TYPE_DICTIONARY, xpc_dictionary_get_count(message) == 1 else { return nil }
        return xpc_dictionary_get_value(message, key)
    }

    private static func flag(_ message: xpc_object_t, _ key: String) -> Bool {
        guard let item = value(message, key), xpc_get_type(item) == XPC_TYPE_BOOL else { return false }
        return xpc_bool_get_value(item)
    }

    private static func endpoint(_ message: xpc_object_t, _ key: String) -> xpc_endpoint_t? {
        guard let item = value(message, key), xpc_get_type(item) == XPC_TYPE_ENDPOINT else { return nil }
        return item
    }

    package static func publish(_ endpoint: xpc_endpoint_t) -> xpc_object_t { message(publishKey, endpoint) }
    package static func lookup() -> xpc_object_t { message(lookupKey) }
    package static func published(_ message: xpc_object_t) -> Bool { flag(message, publishedKey) }
    package static func resolve(_ message: xpc_object_t) -> xpc_endpoint_t? { endpoint(message, endpointKey) }
    package static func isAbsent(_ message: xpc_object_t) -> Bool { flag(message, absentKey) }

    package enum Request {
        case publish(xpc_endpoint_t)
        case lookup

        package init?(_ message: xpc_object_t) {
            if let target = endpoint(message, publishKey) { self = .publish(target) }
            else if flag(message, lookupKey) { self = .lookup }
            else { return nil }
        }
    }

    /// Only the daemon supplies the connection ID and the peer / console UIDs.
    /// Retain the endpoint exactly as long as its publishing connection.
    package struct Registry {
        private var entry: (owner: UUID, user: uid_t, endpoint: xpc_endpoint_t)?

        package init() {}

        package mutating func reply(to request: Request, owner: UUID, user: uid_t,
                                    consoleUser: uid_t?) -> xpc_object_t {
            guard user != 0, user != uid_t.max, user == consoleUser else { return message(deniedKey) }
            switch request {
            case .publish(let target):
                guard entry == nil, xpc_get_type(target) == XPC_TYPE_ENDPOINT else { return message(deniedKey) }
                entry = (owner, user, target)
                return message(publishedKey)
            case .lookup:
                guard let entry else { return message(absentKey) }
                guard entry.user == user else { return message(deniedKey) }
                return message(endpointKey, entry.endpoint)
            }
        }

        package mutating func remove(owner: UUID) {
            if entry?.owner == owner { entry = nil }
        }
    }
}
