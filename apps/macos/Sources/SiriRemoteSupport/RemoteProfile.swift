import Foundation

/// One identity table for the app and the isolated Siri Remote service.
package enum SiriRemoteProfile: Int, CaseIterable {
    case second = 0x0314, third = 0x0315, fourth = 0x0316
    package static let vendorID = 0x004C

    package var managementMatching: [String: Int] {
        ["VendorID": Self.vendorID, "ProductID": rawValue, "PrimaryUsagePage": 0xFF00, "PrimaryUsage": 0x0B]
    }
}
