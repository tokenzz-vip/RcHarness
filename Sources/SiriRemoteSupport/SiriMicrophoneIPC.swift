import Foundation
import Security
import XPC

package typealias SiriServiceSchedule = (TimeInterval, @escaping () -> Void) -> DispatchWorkItem

/// Only the model and Bluetooth address cross the process boundary for a live session.
package struct SiriLiveRemote: Codable, Hashable {
    package let product: Int
    package let address: String

    package static func validAddress(_ address: String) -> Bool {
        address.utf8.count == 17 &&
            address.range(of: #"^[0-9A-F]{2}(-[0-9A-F]{2}){5}$"#, options: .regularExpression) != nil &&
            address != "00-00-00-00-00-00" && address != "FF-FF-FF-FF-FF-FF"
    }

    package init?(_ source: SiriRemoteSource) {
        guard SiriRemoteProfile(rawValue: source.productID) != nil,
              let address = source.address, Self.validAddress(address) else { return nil }
        self.product = source.productID
        self.address = address
    }
}

package struct SiriDiagnosticConflict: Codable, Equatable {
    package enum Flags: String, Codable { case fileTracing, authenticationDisabled, both }
    package let flags: Flags
    package let cacheOnly: Bool

    package init(_ flags: Flags, cacheOnly: Bool = false) {
        self.flags = flags
        self.cacheOnly = cacheOnly
    }
}

package enum SiriServiceRequest: Codable, Equatable {
    // A distinct request prevents an older client's timed consent from starting an untimed session.
    case prepareLiveUntilStoppedWithConsent(product: Int, remotes: Set<SiriLiveRemote>)
    case clearConflictWithConsent(product: Int, conflict: SiriDiagnosticConflict)

    package var product: Int {
        switch self {
        case .prepareLiveUntilStoppedWithConsent(let product, _),
             .clearConflictWithConsent(let product, _): return product
        }
    }
}

/// Confirm the authenticated connection once. Audio activity is local to the app.
package enum SiriLiveCommand: Codable { case seal }

/// The service cannot forward diagnostic records or credentials to the app.
package enum SiriServiceReply: Codable, Equatable {
    case requestGrant, ready, liveConfigured, failure(String)
}

package enum SiriMicrophoneIPC {
    package static let appID = "vip.tokenzz.rcharness"
    package static let serviceID = "vip.tokenzz.rcharness.siri-mic"
    package static let recoveryJournal = URL(fileURLWithPath: "/private/var/db/vip.tokenzz.rcharness.siri-mic.restore.plist")

    package static func secure(_ connection: xpc_connection_t, peer: String) -> Bool {
        guard peer == appID || peer == serviceID else { return false }
        if #available(macOS 14.4, *) {
            return xpc_connection_set_peer_team_identity_requirement(connection, peer) == 0
        }
        guard let rule = requirement(for: peer) else { return false }
        return xpc_connection_set_peer_code_signing_requirement(connection, rule) == 0
    }

    package static func requirement(for peer: String) -> String? {
        guard peer == appID || peer == serviceID else { return nil }
        var code: SecCode?
        var staticCode: SecStaticCode?
        var info: CFDictionary?
        guard SecCodeCopySelf([], &code) == errSecSuccess, let code,
              SecCodeCopyStaticCode(code, [], &staticCode) == errSecSuccess, let staticCode,
              SecCodeCopySigningInformation(staticCode, SecCSFlags(rawValue: kSecCSSigningInformation), &info) == errSecSuccess,
              let team = (info as? [String: Any])?[kSecCodeInfoTeamIdentifier as String] as? String,
              team.range(of: "^[A-Z0-9]{10}$", options: .regularExpression) != nil else { return nil }
        return "anchor apple generic and identifier \"\(peer)\" and certificate leaf[subject.OU] = \"\(team)\""
    }

    package static func encode<T: Encodable>(_ value: T) -> xpc_object_t? {
        guard let data = try? JSONEncoder().encode(value), (1...1024).contains(data.count) else { return nil }
        let message = xpc_dictionary_create_empty()
        data.withUnsafeBytes { xpc_dictionary_set_data(message, "v2", $0.baseAddress!, $0.count) }
        return message
    }

    package static func decode<T: Decodable>(_ object: xpc_object_t, as: T.Type) -> T? {
        guard xpc_get_type(object) == XPC_TYPE_DICTIONARY, xpc_dictionary_get_count(object) == 1 else { return nil }
        var count = 0
        guard let bytes = xpc_dictionary_get_data(object, "v2", &count), (1...1024).contains(count) else { return nil }
        return try? JSONDecoder().decode(T.self, from: Data(bytes: bytes, count: count))
    }
}
