import Foundation

package enum SiriDiagnosticSettings {
    package static let domain = "com.apple.MobileBluetooth.debug"
    package static let traces = "HCITraces"
    static let diagnosticAuthentication = "HCISkipAuth"
    static let fileTracing = "HCIFileTraces"
    // bluetoothd may default file logging to ON if this key is absent.
    static let requested = ["StackDebugEnabled": true, "HCILiveTraces": true,
                            "RawAudioTrace": true, "HIDTrace": true,
                            fileTracing: false, diagnosticAuthentication: false]

    package static let preferencesURL = URL(fileURLWithPath: "/Library/Preferences")
        .appendingPathComponent(domain).appendingPathExtension("plist")

    /// A preference client can still see the previous traces after another
    /// application emptied the plist. Never treat unreadable data as empty.
    package static func persistedTraces() throws -> [String: Any]? {
        let data: Data
        do { data = try Data(contentsOf: preferencesURL) }
        catch CocoaError.fileReadNoSuchFile { return nil }
        catch { throw SiriLiveConfiguration.Issue.storage }
        guard let plist = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any]
        else { throw SiriLiveConfiguration.Issue.invalidPreferences }
        guard let raw = plist[traces] else { return nil }
        guard let values = raw as? [String: Any] else { throw SiriLiveConfiguration.Issue.invalidPreferences }
        return values
    }
}
