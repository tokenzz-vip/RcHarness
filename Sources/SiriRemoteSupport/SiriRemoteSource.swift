import Foundation
import IOKit.hid

/// Buttons, management and audio are separate interfaces. Their shared
/// identifiers are for in-memory matching only. Never persist or log them.
package struct SiriRemoteSource: Hashable {
    package let productID: Int
    package let physicalID: String?
    package let address: String?

    @MainActor
    package init?(device: IOHIDDevice) {
        guard let product = IOHIDDeviceGetProperty(device, kIOHIDProductIDKey as CFString) as? NSNumber else { return nil }
        self.init(productID: product.intValue,
                  physicalID: IOHIDDeviceGetProperty(device, kIOHIDPhysicalDeviceUniqueIDKey as CFString) as? String,
                  address: IOHIDDeviceGetProperty(device, "DeviceAddress" as CFString) as? String)
    }

    package init(productID: Int, physicalID: String?, address: String?) {
        self.productID = productID
        self.physicalID = physicalID?.isEmpty == false ? physicalID : nil
        self.address = address?.replacingOccurrences(of: ":", with: "-").uppercased()
    }

    package func matches(_ other: SiriRemoteSource) -> Bool {
        guard productID == other.productID else { return false }
        if let physicalID, let peer = other.physicalID, physicalID != peer { return false }
        if let address, let peer = other.address {
            return address == peer && SiriLiveRemote.validAddress(address)
        }
        return physicalID != nil && physicalID == other.physicalID
    }

    package func uniqueMatch<T>(in candidates: [T], source: (T) -> SiriRemoteSource) -> T? {
        let matches = candidates.filter { self.matches(source($0)) }
        return matches.count == 1 ? matches[0] : nil
    }

    /// Inventory only. The user process opens one matched control after a press.
    @MainActor
    package static func managementDevices() -> [(device: IOHIDDevice, source: SiriRemoteSource)] {
        let manager = IOHIDManagerCreate(nil, IOHIDManagerOptions.independentDevices.rawValue)
        IOHIDManagerSetDeviceMatchingMultiple(manager, SiriRemoteProfile.allCases.map(\.managementMatching) as CFArray)
        let devices = IOHIDManagerCopyDevices(manager) as? Set<IOHIDDevice> ?? []
        return devices.compactMap { device in
            guard let source = SiriRemoteSource(device: device) else { return nil }
            return (device, source)
        }
    }

    /// At activation the app and service must agree on the entire inventory.
    /// Each subsequent press also requires unambiguous device addresses.
    package static func liveSources(product: Int, in devices: [SiriRemoteSource]) -> Set<SiriRemoteSource>? {
        let remotes = devices.filter { SiriRemoteProfile(rawValue: $0.productID) != nil }
        guard remotes.contains(where: { $0.productID == product }) else { return nil }
        var addresses = Set<String>()
        for remote in remotes {
            guard let address = remote.address, SiriLiveRemote.validAddress(address),
                  addresses.insert(address).inserted else { return nil }
        }
        return Set(remotes)
    }
}
