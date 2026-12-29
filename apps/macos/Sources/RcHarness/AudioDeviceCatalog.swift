import CoreAudio
import Foundation

extension Notification.Name {
    /// Posted on the main queue after the CoreAudio device list changes.
    static let rcHarnessAudioDevicesChanged = Notification.Name("vip.tokenzz.rcharness.audioDevicesChanged")
}

struct RemoteAudioDevice: Identifiable, Equatable {
    let id: String
    let name: String

    static func isLoopbackCandidate(uid: String, transport: UInt32, hasInput: Bool, hasOutput: Bool) -> Bool {
        let knownLoopback = [RemoteMicrophoneOutput.deviceUID, "MiRemoteV2ch_UID"].contains(uid)
        return hasInput && hasOutput && (knownLoopback || transport == kAudioDeviceTransportTypeVirtual)
    }
}

/// Cached snapshot of CoreAudio devices. Enumerating devices costs several
/// HAL calls per device, while the list changes rarely; the cache is dropped
/// whenever the HAL reports a device-list change. Thread-safe: playback reads
/// it from its engine queue, the UI from the main queue.
final class AudioDeviceCatalog: @unchecked Sendable {
    struct Device: Equatable {
        let id: AudioDeviceID
        let uid: String
        let name: String
        let isLoopback: Bool
    }

    static let shared = AudioDeviceCatalog()

    private let lock = NSLock()
    private var cached: [Device]?
    private var loading = false
    private let listenerQueue = DispatchQueue(label: "vip.tokenzz.rcharness.audio-devices")

    private init() {
        // HAL listener registration can synchronously contact coreaudiod. Do
        // it off the launch thread so a stalled audio service cannot prevent
        // the application from opening.
        listenerQueue.async { [weak self] in
            guard let self else { return }
            var address = Self.devicesAddress
            let status = AudioObjectAddPropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &address, self.listenerQueue) { [weak self] _, _ in
                self?.invalidate()
                DispatchQueue.main.async { NotificationCenter.default.post(name: .rcHarnessAudioDevicesChanged, object: nil) }
            }
            if status != noErr { Log.audio.error("Audio device listener unavailable: \(status)") }
        }
    }

    func devices() -> [Device] {
        AudioPerformance.measure("Catalog.devices") {
            lock.lock()
            if let cached {
                lock.unlock()
                return cached
            }
            let shouldLoadAsync = Thread.isMainThread && !loading
            if shouldLoadAsync { loading = true }
            lock.unlock()

            if Thread.isMainThread {
                if shouldLoadAsync {
                    listenerQueue.async { [weak self] in self?.loadSnapshot() }
                }
                return []
            }

            let devices = AudioPerformance.measure("Catalog.enumerate") { Self.enumerate() }
            lock.lock()
            cached = devices
            loading = false
            lock.unlock()
            return devices
        }
    }

    private func loadSnapshot() {
        let devices = AudioPerformance.measure("Catalog.enumerate") { Self.enumerate() }
        lock.lock()
        cached = devices
        loading = false
        lock.unlock()
        DispatchQueue.main.async { NotificationCenter.default.post(name: .rcHarnessAudioDevicesChanged, object: nil) }
    }

    func device(uid: String) -> Device? { devices().first { $0.uid == uid } }

    /// User initiated refreshes must bypass the cached snapshot even when the
    /// HAL listener was unavailable or a third-party device missed a change
    /// notification.
    func reload() -> [Device] {
        invalidate()
        return devices()
    }

    func invalidate() {
        AudioPerformance.measure("Catalog.invalidate") {
            lock.lock()
            cached = nil
            lock.unlock()
        }
    }

    private static var devicesAddress: AudioObjectPropertyAddress {
        AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDevices,
            mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    }

    static func defaultInputUID() -> String? {
        var property = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDefaultInputDevice,
            mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        var id = AudioDeviceID(kAudioObjectUnknown)
        var size = UInt32(MemoryLayout.size(ofValue: id))
        guard AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &property,
                                         0, nil, &size, &id) == noErr else { return nil }
        return string(id, selector: kAudioDevicePropertyDeviceUID)
    }

    struct InputProcess: Hashable {
        let id: AudioObjectID
        let bundleID: String
    }

    struct InputClient {
        let process: InputProcess
        let running: Bool
        let devices: [AudioDeviceID]
    }

    enum InputActivity: Equatable {
        case recording(InputProcess)
        // Only clients still present and known to be inactive can confirm a stop.
        case idle(Set<InputProcess>)
        case unknown
    }

    static func inputActivity(device: AudioDeviceID, clients: [InputClient]) -> InputActivity {
        var reader: InputProcess?
        var running = Set<String>()
        for client in clients where client.running {
            running.insert(client.process.bundleID)
            guard !client.devices.isEmpty else { return .unknown }
            guard client.devices.contains(device) else { continue }
            // HAL's running bit applies to the process, not each of its inputs.
            guard client.devices.count == 1, !client.process.bundleID.isEmpty, reader == nil else { return .unknown }
            reader = client.process
        }
        if let reader { return .recording(reader) }
        return .idle(Set(clients.map(\.process).filter { !running.contains($0.bundleID) }))
    }

    /// Never open the receiver, and never wait on the main thread for a HAL query.
    func readInputActivity(uid: String, checkingStopOf reader: InputProcess? = nil,
                           completion: @escaping (InputActivity) -> Void) {
        listenerQueue.async { [self] in
            // Only a known idle reader can suppress a stop. The common
            // still-recording case needs just one HAL property on recheck.
            let result: InputActivity
            if let reader, Self.isRunningInput(reader.id) != false { result = .unknown }
            else { result = inputActivity(uid: uid) }
            DispatchQueue.main.async { completion(result) }
        }
    }

    private static func isRunningInput(_ id: AudioObjectID) -> Bool? {
        var input = AudioObjectPropertyAddress(mSelector: kAudioProcessPropertyIsRunningInput,
            mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        var running: UInt32 = 0
        var bytes = UInt32(MemoryLayout.size(ofValue: running))
        guard AudioObjectGetPropertyData(id, &input, 0, nil, &bytes, &running) == noErr,
              bytes == MemoryLayout<UInt32>.size else { return nil }
        return running != 0
    }

    private func inputActivity(uid: String) -> InputActivity {
        guard let device = device(uid: uid), device.isLoopback,
              Self.string(device.id, selector: kAudioDevicePropertyDeviceUID) == uid,
              let ids = Self.objectIDs(AudioObjectID(kAudioObjectSystemObject),
                                       selector: kAudioHardwarePropertyProcessObjectList) else { return .unknown }
        var clients = [InputClient]()
        for id in ids {
            guard let running = Self.isRunningInput(id) else { return .unknown }
            var devices: [AudioDeviceID] = []
            if running {
                guard let inputs = Self.objectIDs(id, selector: kAudioProcessPropertyDevices,
                                                 scope: kAudioObjectPropertyScopeInput) else { return .unknown }
                devices = inputs
            }
            let process = InputProcess(id: id, bundleID: Self.string(id, selector: kAudioProcessPropertyBundleID) ?? "")
            clients.append(.init(process: process, running: running, devices: devices))
        }
        return Self.inputActivity(device: device.id, clients: clients)
    }

    private static func objectIDs(_ object: AudioObjectID, selector: AudioObjectPropertySelector,
                                  scope: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal) -> [AudioObjectID]? {
        var property = AudioObjectPropertyAddress(mSelector: selector, mScope: scope,
                                                 mElement: kAudioObjectPropertyElementMain)
        let stride = UInt32(MemoryLayout<AudioObjectID>.stride)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(object, &property, 0, nil, &size) == noErr,
              size > 0, size.isMultiple(of: stride) else { return nil }
        var ids = [AudioObjectID](repeating: 0, count: Int(size / stride))
        guard AudioObjectGetPropertyData(object, &property, 0, nil, &size, &ids) == noErr,
              size.isMultiple(of: stride), Int(size / stride) == ids.count else { return nil }
        return ids
    }

    private static func enumerate() -> [Device] {
        var address = devicesAddress
        var size: UInt32 = 0
        let system = AudioObjectID(kAudioObjectSystemObject)
        guard AudioObjectGetPropertyDataSize(system, &address, 0, nil, &size) == noErr else { return [] }
        var ids = [AudioDeviceID](repeating: 0, count: Int(size) / MemoryLayout<AudioDeviceID>.size)
        guard AudioObjectGetPropertyData(system, &address, 0, nil, &size, &ids) == noErr else { return [] }
        return ids.compactMap { id in
            guard let uid = string(id, selector: kAudioDevicePropertyDeviceUID) else { return nil }
            let name = string(id, selector: kAudioObjectPropertyName) ?? uid
            return Device(id: id, uid: uid, name: name, isLoopback: isLoopback(id, uid: uid))
        }
    }

    private static func string(_ object: AudioObjectID, selector: AudioObjectPropertySelector) -> String? {
        var value: Unmanaged<CFString>?
        var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        var property = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        guard AudioObjectGetPropertyData(object, &property, 0, nil, &size, &value) == noErr else { return nil }
        return value?.takeRetainedValue() as String?
    }

    private static func isLoopback(_ device: AudioDeviceID, uid: String) -> Bool {
        var transport: UInt32 = 0
        var size = UInt32(MemoryLayout<UInt32>.size)
        var property = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyTransportType,
            mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        guard AudioObjectGetPropertyData(device, &property, 0, nil, &size, &transport) == noErr else { return false }
        func hasStream(_ scope: AudioObjectPropertyScope) -> Bool {
            var count: UInt32 = 0
            var address = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyStreams,
                mScope: scope, mElement: kAudioObjectPropertyElementMain)
            return AudioObjectGetPropertyDataSize(device, &address, 0, nil, &count) == noErr && count > 0
        }
        return RemoteAudioDevice.isLoopbackCandidate(uid: uid, transport: transport,
            hasInput: hasStream(kAudioDevicePropertyScopeInput), hasOutput: hasStream(kAudioDevicePropertyScopeOutput))
    }
}
