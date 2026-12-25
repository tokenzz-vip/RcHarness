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
        guard entry != 0 else { return nil }
        return IORegistryEntrySearchCFProperty(
            entry, kIOServicePlane, "ModelNumber" as CFString, kCFAllocatorDefault,
            IOOptionBits(kIORegistryIterateRecursively | kIORegistryIterateParents)
        ) as? String
    }
}
