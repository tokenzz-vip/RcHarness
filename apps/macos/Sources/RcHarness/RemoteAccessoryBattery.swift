import Foundation
import IOKit.ps
import notify

/// The button HID service identifies the remote, but macOS publishes its
/// charge separately as an accessory power source, even with voice disabled.
@MainActor
final class RemoteAccessoryBattery {
    struct Source {
        let profile: RemoteProfile
        let physicalID: String?
    }

    var onChange: ((RemoteProfile, Float?) -> Void)?
    private var source: Source?
    private var tokens: [Int32] = []
    private let read: () -> [[String: Any]]

    init(read: (() -> [[String: Any]])? = nil) {
        self.read = read ?? Self.accessories
    }

    deinit {
        for token in tokens { notify_cancel(token) }
    }

    func update(buttons: [Source]) {
        guard let next = buttons.first, buttons.allSatisfy({ $0.profile == next.profile }),
              case .single(.some) = RemoteHIDSources(physicalIDs: buttons.map(\.physicalID)) else {
            guard let previous = source else { return }
            source = nil
            for token in tokens { notify_cancel(token) }
            tokens.removeAll()
            onChange?(previous.profile, nil)
            return
        }
        if source == nil {
            // Registration can follow HID discovery. Observe attachment as
            // well as percentage changes, then read the current snapshot.
            for name in ["com.apple.system.accpowersources.attach", "com.apple.system.accpowersources.timeremaining"] {
                var token: Int32 = 0
                if notify_register_dispatch(name, &token, .main, { [weak self] _ in self?.refresh() }) == NOTIFY_STATUS_OK {
                    tokens.append(token)
                }
            }
        }
        source = next
        refresh()
    }

    func refresh() {
        guard let source else { return }
        onChange?(source.profile, Self.level(for: source, in: read()))
    }

    static func level(for source: Source, in accessories: [[String: Any]]) -> Float? {
        let profile = source.profile
        guard profile.usesAccessoryBattery, let id = source.physicalID, !id.isEmpty,
              let vendor = profile.vendorID, let product = profile.productID else { return nil }
        let matches = accessories.filter {
            ($0["Accessory Identifier"] as? String)?.caseInsensitiveCompare(id) == .orderedSame
                && $0[kIOPSVendorIDKey] as? Int == vendor
                && $0[kIOPSProductIDKey] as? Int == product
                && $0[kIOPSIsPresentKey] as? Bool != false
        }
        guard matches.count == 1, let info = matches.first,
              !profile.requiresBLEIdentity || profile.matchesBluetoothName(info[kIOPSNameKey] as? String),
              let current = capacity(info[kIOPSCurrentCapacityKey]),
              let maximum = capacity(info[kIOPSMaxCapacityKey]),
              maximum > 0, current >= 0 else { return nil }
        // G10 firmware 0.0.1 reports 114–115 on a 100-point scale. Match
        // macOS's displayed percentage without accepting invalid byte values.
        if current > maximum {
            guard profile.adapter == .g10sProBT, maximum == 100, current < 255 else { return nil }
            return 1
        }
        return Float(current) / Float(maximum)
    }

    private static func capacity(_ value: Any?) -> Int? {
        guard let value, CFGetTypeID(value as CFTypeRef) == CFNumberGetTypeID() else { return nil }
        return value as? Int
    }

    // IOPSCopyPowerSourcesInfo omits accessories. The typed accessor is
    // private, so leave the level unknown if the system doesn't provide it.
    private typealias CopySources = @convention(c) (Int32) -> Unmanaged<CFTypeRef>?
    private static let copySources: CopySources? = {
        guard let bundle = CFBundleGetBundleWithIdentifier("com.apple.framework.IOKit" as CFString),
              let symbol = CFBundleGetFunctionPointerForName(bundle, "IOPSCopyPowerSourcesByType" as CFString)
        else { return nil }
        return unsafeBitCast(symbol, to: CopySources.self)
    }()

    private static func accessories() -> [[String: Any]] {
        let accessorySources: Int32 = 4 // kIOPSSourceForAccessories
        guard let info = copySources?(accessorySources)?.takeRetainedValue(),
              let list = IOPSCopyPowerSourcesList(info)?.takeRetainedValue() as? [CFTypeRef] else { return [] }
        return list.compactMap { IOPSGetPowerSourceDescription(info, $0)?.takeUnretainedValue() as? [String: Any] }
    }
}
