import Foundation

/// One press owns one parser. Only the explicit live path may learn a BLE
/// connection when the OS has no baseband handle for the verified remote.
package struct SiriRemoteAudioParser {
    private let connection: UInt16?
    private var control: ControlPair?
    package var awaitingControl: Bool { control?.confirmed == false }
    private var fragmentConnection: UInt16?
    private var candidate: UInt16?
    package private(set) var lockedConnection: UInt16?
    private var fragment: [UInt8] = []
    private var length = 0
    private var attribute: UInt16?
    private var sequence: UInt16 = 0
    private var initialFrames: [Data] = []
    private var locked = false

    package init(liveConnection: UInt16?, requireControlPair: Bool = false) {
        connection = liveConnection
        if requireControlPair && liveConnection == nil { control = ControlPair() }
    }

    package mutating func receive(_ packet: Data) -> [Data] {
        // A notification is at most 102 bytes, plus ATT, L2CAP, ACL and the
        // system diagnostic envelope. Reject other traffic before copying.
        guard (5...126).contains(packet.count) else { return [] }
        let bytes = Array(packet)
        let start: Int
        if bytes.count >= 13, bytes[0...2].allSatisfy({ $0 == 0 }), Int(bytes[3]) == bytes.count - 4 {
            if control != nil, bytes[12] == 2 {
                control?.observe(bytes)
                return []
            }
            guard bytes[12] == 3 else { return [] } // received ACL only
            start = 13
        } else if bytes[0] == 3, word(bytes, 3) == bytes.count - 5 {
            start = 1
        } else if bytes.count >= 13, bytes[8] == 3, word(bytes, 11) == bytes.count - 13 {
            start = 9
        } else if bytes[0] == 2, word(bytes, 3) == bytes.count - 5 {
            start = 1
        } else {
            start = 0
        }
        guard bytes.count >= start + 4, word(bytes, start + 2) == bytes.count - start - 4 else { return [] }
        let header = word(bytes, start)
        let handle = UInt16(header & 0x0FFF)
        guard handle <= 0x0EFF, header & 0xC000 == 0,
              connection == nil || connection == handle,
              lockedConnection == nil || lockedConnection == handle else { return [] }
        if let control {
            guard start == 13, control.accepts(handle, record: bytes) else { return [] }
        }
        if (header >> 12) & 3 == 1 {
            guard fragmentConnection == handle, !fragment.isEmpty else { return [] }
            fragment += bytes.dropFirst(start + 4)
        } else {
            if fragmentConnection == handle { fragment.removeAll() }
            guard bytes.count >= start + 11, word(bytes, start + 6) == 4,
                  (10...105).contains(word(bytes, start + 4)),
                  bytes[start + 8] == 0x1B || bytes[start + 8] == 0x1D else { return [] }
            length = word(bytes, start + 4)
            fragmentConnection = handle
            fragment = Array(bytes.dropFirst(start + 8))
        }
        guard fragment.count >= length else { return [] }
        defer { fragment.removeAll() }
        guard fragment.count == length else { return [] }
        let source = UInt16(word(fragment, 1))
        guard source != 0, lockedConnection == nil || source == attribute else { return [] }
        // Some OS versions include the input report ID or HID prefix.
        for offset in [3, 4, 5] where (7...100).contains(fragment.count - offset) {
            // Discovery requires the full padded Siri Remote report. Short
            // unpadded values are accepted only on a known connection.
            if connection == nil && fragment.count - offset < 99 { continue }
            if offset == 4 && fragment[3] != 0xFA { continue }
            if offset == 5 && fragment[3...4] != [0xA1, 0xFA] { continue }
            let first = offset + 5
            let end = first + Int(fragment[offset + 4])
            guard end >= first + 2, end <= fragment.count, fragment[first] == 0xB8,
                  (end == fragment.count || fragment.count - offset >= 99),
                  fragment[end...].allSatisfy({ $0 == 0 }) else { continue }
            let next = UInt16(word(fragment, offset + 2))
            let opus = Data(fragment[first..<end])
            if locked {
                let distance = next &- sequence
                guard distance > 0, distance < 0x8000 else { return [] }
                sequence = next
                return [opus]
            }
            if handle != candidate || source != attribute || next != sequence &+ 1 { initialFrames.removeAll() }
            candidate = handle
            attribute = source
            sequence = next
            initialFrames.append(opus)
            guard initialFrames.count == 3 else { return [] }
            locked = true
            lockedConnection = handle
            defer { initialFrames.removeAll() }
            return initialFrames
        }
        return []
    }

    private func word(_ bytes: [UInt8], _ at: Int) -> Int {
        Int(bytes[at]) | Int(bytes[at + 1]) << 8
    }

    /// When several BLE remotes have no useful baseband handle, only accept
    /// audio after the off/on writes sent to this press's management device.
    /// HID over GATT normally strips the report ID from an ATT write.
    private struct ControlPair {
        private struct Target: Equatable {
            let handle: UInt16
            let attribute: UInt16
            let includesReportID: Bool
        }
        private var off: Target?
        private var enabled: Target?
        private var timestamp: UInt64 = 0
        private var ambiguous = false
        var confirmed: Bool { enabled != nil && !ambiguous }

        mutating func observe(_ bytes: [UInt8]) {
            guard bytes.count == 25 || bytes.count == 26 else { return }
            let size = bytes.count - 21
            let header = UInt16(bytes[13]) | UInt16(bytes[14]) << 8
            let handle = header & 0x0FFF
            let attribute = UInt16(bytes[22]) | UInt16(bytes[23]) << 8
            guard header & 0xD000 == 0, handle <= 0x0EFF, attribute != 0,
                  bytes[15] == size + 4, bytes[16] == 0, bytes[17] == size, bytes[18] == 0,
                  bytes[19] == 4, bytes[20] == 0, bytes[21] == 0x12 || bytes[21] == 0x52,
                  size == 4 || bytes[24] == 0x98, let value = bytes.last, value <= 1 else { return }
            let time = Self.time(bytes)
            guard time > timestamp else { return }
            let target = Target(handle: handle, attribute: attribute, includesReportID: size == 5)
            if value == 0 {
                if enabled == target { ambiguous = true }
                off = target
            } else if off == target {
                if enabled != nil { ambiguous = true }
                enabled = target
                off = nil
            } else { return }
            timestamp = time
        }

        func accepts(_ handle: UInt16, record: [UInt8]) -> Bool {
            !ambiguous && enabled?.handle == handle && Self.time(record) > timestamp
        }

        private static func time(_ record: [UInt8]) -> UInt64 {
            record.withUnsafeBytes { $0.loadUnaligned(fromByteOffset: 4, as: UInt64.self).bigEndian }
        }
    }
}
