import Foundation
import IOKit.hid

/// macOS caches Device Information on the physical HID provider. Event
/// services inherit it through their IOService parents; hidutil list omits it.
enum RemoteHIDIdentity {
    private static func property(registryID: UInt64, read: (io_registry_entry_t) -> String?) -> String? {
        let entry = IOServiceGetMatchingService(kIOMainPortDefault, IORegistryEntryIDMatching(registryID))
        guard entry != 0 else { return nil }
        defer { IOObjectRelease(entry) }
        return read(entry)
    }

    static func physicalID(registryID: UInt64) -> String? {
        // Match the event service itself, not an ID inherited from its provider.
        property(registryID: registryID) { entry in
            IORegistryEntryCreateCFProperty(entry, kIOHIDPhysicalDeviceUniqueIDKey as CFString,
                                           kCFAllocatorDefault, 0)?.takeRetainedValue() as? String
        }
    }

    static func modelNumber(registryID: UInt64) -> String? {
        property(registryID: registryID, read: modelNumber(entry:))
    }

    static func modelNumber(entry: io_registry_entry_t) -> String? {
        inheritedString("ModelNumber", entry: entry)
    }

    static func productName(registryID: UInt64) -> String? {
        property(registryID: registryID) { inheritedString(kIOHIDProductKey, entry: $0) }
    }

    static func transport(registryID: UInt64) -> String? {
        property(registryID: registryID) { inheritedString(kIOHIDTransportKey, entry: $0) }
    }

    private static func inheritedString(_ key: String, entry: io_registry_entry_t) -> String? {
        guard entry != 0 else { return nil }
        return IORegistryEntrySearchCFProperty(
            entry, kIOServicePlane, key as CFString, kCFAllocatorDefault,
            IOOptionBits(kIORegistryIterateRecursively | kIORegistryIterateParents)
        ) as? String
    }
}
