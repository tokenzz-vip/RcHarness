import Foundation
import XPC

/// Check only diagnostic headers, never the payload. Readiness does not
/// select a microphone or a connection for decoding.
package struct SiriServiceConfirmation {
    private var previousHandle: UInt16?
    private var previousTimestamp: UInt64?

    package init() {}

    /// Some systems send PacketLogger records before a separate ready reply.
    /// Two inbound ATT notifications on the same connection or two complete
    /// controller event headers suffice after the verified grant was submitted.
    @MainActor
    package mutating func observe(_ message: xpc_object_t, phase: SiriRemoteHandshake) -> Bool {
        guard phase == .submitted else {
            previousTimestamp = nil
            return false
        }
        guard xpc_get_type(message) == XPC_TYPE_DICTIONARY, xpc_dictionary_get_count(message) == 1 else { return false }
        var length = 0
        guard let address = xpc_dictionary_get_data(message, "packet", &length),
              (15...270).contains(length) else { return false }
        let record = UnsafeRawBufferPointer(start: address, count: length)
        func little(_ i: Int) -> Int { Int(record[i]) | (Int(record[i + 1]) << 8) }
        guard record.loadUnaligned(as: UInt32.self).bigEndian == length - 4 else { return false }
        let stamp = record.loadUnaligned(fromByteOffset: 4, as: UInt64.self).bigEndian
        guard stamp != 0 else { return false }
        if record[12] == 1, record[13] != 0, Int(record[14]) == length - 15 {
            defer { previousHandle = nil; previousTimestamp = stamp }
            guard previousHandle == nil, let last = previousTimestamp else { return false }
            return stamp > last
        }
        guard (25...126).contains(length) else { return false }
        let connection = UInt16(little(13) & 0x0FFF)
        guard record[12] == 3, little(13) >> 12 == 2, connection <= 0x0EFF,
              little(15) == length - 17, little(17) == length - 21, little(19) == 4,
              [0x1B, 0x1D].contains(record[21]), little(22) != 0 else { return false }
        defer { previousTimestamp = stamp; previousHandle = connection }
        guard previousHandle == connection, let last = previousTimestamp else { return false }
        return stamp > last
    }
}

/// One short grace period for the service's delayed explicit acknowledgement.
/// A repeat request cannot restart the timer or trigger a second prompt.
@MainActor
package final class SiriServiceChallenge {
    private var pending: DispatchWorkItem?
    private let schedule: SiriServiceSchedule

    package init(schedule: @escaping SiriServiceSchedule) { self.schedule = schedule }

    package func wait(onTimeout: @escaping () -> Void) {
        guard pending == nil else { return }
        pending = schedule(1.2, onTimeout)
    }

    package func cancel() {
        pending?.cancel()
        pending = nil
    }
}


/// The system-wide diagnostic endpoint has at most one consumer, even if
/// multiple signed RcHarness windows or processes request it concurrently.
@MainActor
package final class SiriServiceLease {
    private var owner: UUID?

    package init() {}
    package func acquire(_ id: UUID) -> Bool {
        guard owner == nil else { return false }
        owner = id
        return true
    }
    package func release(_ id: UUID) {
        if owner == id { owner = nil }
    }
}
