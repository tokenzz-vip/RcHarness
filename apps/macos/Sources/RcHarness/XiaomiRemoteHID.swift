import CoreGraphics
import Foundation
import IOKit.hid

struct XiaomiRemoteParsedEvent: Equatable {
    let input: ControllerInput
    let isPressed: Bool
}

/// Scalar usages are shared by parsing and native-key suppression. Hat reports
/// carry several directions and have their own stateful decoding below.
enum RemoteHIDUsages {
    struct Binding {
        let page: UInt32
        let usage: UInt32
        let input: ControllerInput
        var source: UInt64 { UInt64(page) << 32 | UInt64(usage) }
    }

    static let xiaomi: [Binding] = bindings(page: 0x01, [
        (0x81, .power), (0x84, .menu), (0x86, .menu), (0x88, .buttonB), (0x89, .buttonA),
        (0x90, .dpadUp), (0x91, .dpadDown), (0x92, .dpadRight), (0x93, .dpadLeft), (0x85, .home)
    ]) + bindings(page: 0x0C, [
        (0x30, .power), (0x40, .menu), (0x41, .buttonA), (0xCD, .buttonA), (0x42, .buttonB),
        (0x224, .buttonB), (0x223, .home), (0xCF, .options), (0xE9, .rightShoulder), (0xEA, .leftShoulder),
        (0x194, .buttonY), (0x80, .buttonY), (0x6F, .buttonY)
    ]) + bindings(page: 0x07, [
        (0x66, .power), (0x52, .dpadUp), (0x51, .dpadDown), (0x50, .dpadLeft), (0x4F, .dpadRight),
        (0x28, .buttonA), (0x29, .buttonB), (0x2A, .buttonB), (0xF1, .buttonB), (0x65, .menu),
        (0x81, .leftShoulder), (0x80, .rightShoulder), (0x35, .buttonY), (0x4A, .home), (0x3E, .options)
    ]) + bindings(page: 0x09, [(1, .buttonA), (2, .buttonB), (3, .options), (4, .buttonY)])

    static let google: [Binding] = bindings(page: 0x0C, [
        (0x41, .buttonA), (0x42, .dpadUp), (0x43, .dpadDown), (0x44, .dpadLeft), (0x45, .dpadRight),
        (0x224, .buttonB), (0x223, .home), (0xE9, .rightShoulder), (0xEA, .leftShoulder), (0xE2, .mute),
        (0x19E, .power), (0x89, .inputSource), (0x189, .inputSource),
        (0x77, .youtube), (0x78, .netflix)
    ])

    // G10 sends keyboard, consumer and system-control reports. Its mouse
    // buttons (including OK in air-mouse mode) stay native.
    static let g10sProBT: [Binding] = bindings(page: 0x07, [
        (0x52, .dpadUp), (0x51, .dpadDown), (0x50, .dpadLeft), (0x4F, .dpadRight),
        (0x28, .buttonA), (0x65, .menu), (0x4B, .pageUp), (0x4E, .pageDown), (0x2A, .delete)
    ]) + bindings(page: 0x0C, [
        (0x224, .buttonB), (0x223, .home), (0xE9, .rightShoulder), (0xEA, .leftShoulder),
        (0xCD, .playPause), (0xE2, .mute), (0x221, .options)
    ]) + bindings(page: 0x01, [(0x81, .power)])

    // On macOS the clickpad's center reports Selection, the TV key reports
    // Data On Screen and the side button reports Microphone. Back is on GD.
    static let siriRemote: [Binding] = bindings(page: 0x01, [(0x86, .buttonB)])
        + bindings(page: 0x0C, [
            (0x30, .power), (0x80, .buttonA), (0x41, .buttonA),
            (0x42, .dpadUp), (0x43, .dpadDown), (0x44, .dpadLeft), (0x45, .dpadRight),
            (0x224, .buttonB), (0x60, .home), (0x223, .home), (0x04, .options),
            (0xCD, .playPause), (0xE2, .mute), (0xE9, .rightShoulder), (0xEA, .leftShoulder)
        ])

    static func bindings(for profile: RemoteProfile) -> [Binding] {
        let candidates: [Binding]
        switch profile.adapter {
        case .xiaomi: candidates = xiaomi
        case .chromecast: candidates = google
        case .g10sProBT: candidates = g10sProBT
        case .siriRemote: candidates = siriRemote
        }
        return candidates.filter { profile.macOSInputs.contains($0.input) }
    }

    static func suppressedSources(for profile: RemoteProfile) -> [UInt64] {
        var sources = bindings(for: profile).map(\.source)
        // G10 can send a keyboard pulse after AC Search for the same tap.
        // Suppress its native action without registering another voice input.
        if profile.adapter == .g10sProBT { sources.append(UInt64(0x07) << 32 | 0xAA) }
        return sources.sorted()
    }

    private static func bindings(page: UInt32, _ entries: [(UInt32, ControllerInput)]) -> [Binding] {
        entries.map { Binding(page: page, usage: $0.0, input: $0.1) }
    }
}

final class XiaomiRemoteHIDParser {
    fileprivate let profile: RemoteProfile
    var voiceTapAvailable = false
    var voiceMode: VoiceTriggerMode = .hold
    private let bindings: [UInt64: ControllerInput]
    private var active: [UInt64: Set<ControllerInput>] = [:]
    private var nativeMouseButtons: Set<CGMouseButton> = []

    init(profile: RemoteProfile = RemoteProfiles.xiaomiRC003) {
        self.profile = profile
        bindings = Dictionary(uniqueKeysWithValues: RemoteHIDUsages.bindings(for: profile).map { ($0.source, $0.input) })
    }

    static func nativeDragButton(in sources: some Collection<XiaomiRemoteHIDParser>) -> CGMouseButton? {
        [CGMouseButton.left, .right].first { button in
            sources.contains { $0.nativeMouseButtons.contains(button) }
        }
    }

    func parse(usagePage: UInt32, usage: UInt32, value: Int) -> [XiaomiRemoteParsedEvent] {
        // macOS delivers the click. Track it per interface only to classify D-pad movement.
        if profile.adapter == .g10sProBT, usagePage == 0x09, usage == 1 || usage == 2 {
            let button: CGMouseButton = usage == 1 ? .left : .right
            if value == 1 { nativeMouseButtons.insert(button) }
            if value == 0 { nativeMouseButtons.remove(button) }
            return []
        }
        let source = UInt64(usagePage) << 32 | UInt64(usage)
        if profile.adapter == .xiaomi, usagePage == 0x01, usage == 0x39 {
            let directions: [[ControllerInput]] = [
                [.dpadUp], [.dpadUp, .dpadRight], [.dpadRight], [.dpadDown, .dpadRight],
                [.dpadDown], [.dpadDown, .dpadLeft], [.dpadLeft], [.dpadUp, .dpadLeft]
            ]
            let previous = Set(active.values.flatMap { $0 })
            active[source] = directions.indices.contains(value) ? Set(directions[value]) : []
            let next = Set(active.values.flatMap { $0 })
            return ordered(previous.subtracting(next)).map { .init(input: $0, isPressed: false) }
                + ordered(next.subtracting(previous)).map { .init(input: $0, isPressed: true) }
        }
        // On-request firmware may expose Voice Command independently of the
        // audio stream. Keep the verified hold parser unchanged.
        let tapVoice: ControllerInput? = profile.supportsBLEVoice && profile.adapter != .g10sProBT
            && (profile.supportsVoiceTap || voiceTapAvailable) && voiceMode == .tap
            && usagePage == 0x0C && usage == 0xCF ? .options : nil
        guard let input = bindings[source] ?? tapVoice ?? active[source]?.first else { return [] }
        if profile.adapter == .g10sProBT, input == .options {
            // Accept only the first down and its matching up for each Search pulse.
            guard value == (active[source] == nil ? 1 : 0) else { return [] }
        }
        if value != 0 {
            active[source] = [input]
            return [.init(input: input, isPressed: true)]
        }
        active.removeValue(forKey: source)
        // Firmware can report the same physical key through multiple aliases.
        // A release on one usage must not release another active usage.
        guard !active.values.contains(where: { $0.contains(input) }) else { return [] }
        return [.init(input: input, isPressed: false)]
    }

    func reset() -> [XiaomiRemoteParsedEvent] {
        let events = ordered(Set(active.values.flatMap { $0 })).map { XiaomiRemoteParsedEvent(input: $0, isPressed: false) }
        active.removeAll()
        nativeMouseButtons.removeAll()
        return events
    }

    private func ordered(_ inputs: Set<ControllerInput>) -> [ControllerInput] {
        inputs.sorted { $0.rawValue < $1.rawValue }
    }
}

/// Aggregate ownership at the device boundary. A duplicated down, stale up or
/// removal of one device cannot release the same input held by another device.
struct RemoteInputState<Source: Hashable> {
    private var inputs: [Source: Set<ControllerInput>] = [:]

    mutating func update(_ event: XiaomiRemoteParsedEvent, source: Source,
                         exclusive: Bool = false) -> XiaomiRemoteParsedEvent? {
        let wasPressed = inputs.values.contains { $0.contains(event.input) }
        // A second remote must not extend a microphone press past its owner's release.
        if exclusive && wasPressed && event.isPressed { return nil }
        if event.isPressed { inputs[source, default: []].insert(event.input) }
        else { inputs[source]?.remove(event.input) }
        let isPressed = inputs.values.contains { $0.contains(event.input) }
        return wasPressed == isPressed ? nil : .init(input: event.input, isPressed: isPressed)
    }

    mutating func remove(_ source: Source) -> [ControllerInput] {
        let removed = inputs.removeValue(forKey: source) ?? []
        return removed.filter { input in !inputs.values.contains { $0.contains(input) } }
            .sorted { $0.rawValue < $1.rawValue }
    }

    mutating func reset() { inputs.removeAll() }
}

/// The discovery manager sees every remote. Only the selected Siri Remote's
/// consumer button interface can be opened exclusively.
enum SiriButtonAccess {
    case exclusive, shared

    var options: IOOptionBits {
        self == .exclusive ? IOOptionBits(kIOHIDOptionsTypeSeizeDevice) : 0
    }

    @MainActor
    static func open(profile: RemoteProfile, mapping: Bool, property: (String) -> Int?,
                     attempt: (IOOptionBits) -> IOReturn) -> Self? {
        guard profile.adapter == .siriRemote,
              let buttons = profile.hidMatching.first as? [String: Int],
              buttons.allSatisfy({ property($0.key) == $0.value }) else { return nil }
        if mapping, attempt(Self.exclusive.options) == kIOReturnSuccess { return .exclusive }
        return attempt(Self.shared.options) == kIOReturnSuccess ? .shared : nil
    }

    // The fallback guard works by model. If any matching interface could
    // not be opened, leave shared devices native and keep exclusive owners.
    static func sharedToRelease<ID: Hashable>(opened: [ID: Self], matchingCount: Int) -> [ID] {
        guard opened.count != matchingCount else { return [] }
        return opened.compactMap { $0.value == .shared ? $0.key : nil }
    }
}

/// Several input interfaces can belong to one physical remote. Never merge
/// interfaces whose identity is unknown, even when their product names match.
enum RemoteHIDSources: Equatable {
    case disconnected
    case single(String?)
    case ambiguous

    init(physicalIDs: [String?]) {
        guard let first = physicalIDs.first else { self = .disconnected; return }
        guard let key = first?.lowercased(), !key.isEmpty else {
            self = physicalIDs.count == 1 ? .single(nil) : .ambiguous
            return
        }
        self = physicalIDs.allSatisfy { $0?.lowercased() == key } ? .single(key) : .ambiguous
    }
}

@MainActor
final class XiaomiRemoteHIDManager {
    // AppKit tracks a mouse press in a nested run loop. Keep receiving
    // remote HID input there so the release can finish the synthetic click.
    static let inputRunLoopMode: CFRunLoopMode = .commonModes
    private let traceInputs = ProcessInfo.processInfo.environment["RC_HARNESS_REMOTE_TRACE"] == "1"
    private let profiles: [RemoteProfile]
    private var manager: IOHIDManager?
    private var parsers: [ObjectIdentifier: XiaomiRemoteHIDParser] = [:]
    var nativeDragButton: CGMouseButton? { XiaomiRemoteHIDParser.nativeDragButton(in: parsers.values) }
    private(set) var isConnected = false
    private(set) var connectedProfileIDs: Set<String> = []
    private var connectedDevices: Set<ObjectIdentifier> = []
    private var managesSiriButtons: Bool { profiles.count == 1 && profiles[0].adapter == .siriRemote }
    private var siriButtons: [ObjectIdentifier: (device: IOHIDDevice, access: SiriButtonAccess)] = [:]
    let accessoryBattery = RemoteAccessoryBattery()
    private var touchInputs: [ObjectIdentifier: SiriRemoteTouch] = [:]
    private var activeTouch: ObjectIdentifier?
    private var inputState = RemoteInputState<ObjectIdentifier>()
    private var modelNumber: String?
    private let volumeGuard: any RemoteVolumeGuarding
    private var operationMode: ControllerOperationMode = .mapping
    private var voiceMode: VoiceTriggerMode = .hold
    private var voiceTapAvailable = false

    func setVoiceMode(_ mode: VoiceTriggerMode) {
        voiceMode = mode
        parsers.values.forEach { $0.voiceMode = mode }
    }

    func setVoiceTapAllowed(_ allowed: Bool) {
        voiceTapAvailable = allowed
        parsers.values.forEach { $0.voiceTapAvailable = allowed }
    }

    init(profiles: [RemoteProfile] = RemoteProfiles.all,
         volumeGuard: (any RemoteVolumeGuarding)? = nil,
         makeVolumeGuard: @MainActor ([RemoteProfile]) -> any RemoteVolumeGuarding = { RemoteVolumeGuard(profiles: $0) }) {
        self.profiles = profiles
        // Native HID keys must stay suppressed while mapping mode is active,
        // even before the selected profile has confirmed the remote model.
        // Use each physical device's model for full suppression; inactive
        // Xiaomi devices receive only system voice-key protection.
        self.volumeGuard = volumeGuard ?? makeVolumeGuard(profiles)
    }

    func setOperationMode(_ mode: ControllerOperationMode) {
        let reopen = mode != operationMode && managesSiriButtons && manager != nil
        operationMode = mode
        guard reopen else { updateProtection(); return }
        // Release a shared fallback even if reopening discovery fails.
        if mode == .native { volumeGuard.update(.native) }
        rescan()
    }

    private func updateProtection() {
        guard operationMode == .mapping else { volumeGuard.update(.native); return }
        // Before discovery there is nothing to remap. One shared interface
        // requires the existing verified mapping fallback for this model.
        let exclusive = managesSiriButtons && !siriButtons.values.contains { $0.access == .shared }
        volumeGuard.update(exclusive ? .exclusiveSiri : .mapping)
    }

    var onConnectionChange: ((Bool) -> Void)?
    var onG10SourcesChange: ((RemoteHIDSources) -> Void)?
    var onProfileConnectionsChange: ((Set<String>) -> Void)?
    var onButtonInput: ((ControllerInput, Bool, SiriRemoteSource?) -> Void)?
    var onButtonCancelled: ((ControllerInput) -> Void)?
    var onTouch: SiriRemoteTouch.Receive? {
        didSet {
            stopTouchInputs()
            guard onTouch != nil, let manager,
                  let devices = IOHIDManagerCopyDevices(manager) as? Set<IOHIDDevice> else { return }
            for device in devices { startTouchInput(device) }
        }
    }
    var onSuppressionFailure: ((String) -> Void)? {
        didSet { volumeGuard.onFailure = onSuppressionFailure }
    }

    func updateModelNumber(_ modelNumber: String?) {
        guard self.modelNumber != modelNumber else { return }
        self.modelNumber = modelNumber
        refreshDevices()
    }

    func start() {
        guard manager == nil else { return }
        let options = managesSiriButtons ? IOHIDManagerOptions.independentDevices.rawValue : 0
        let manager = IOHIDManagerCreate(kCFAllocatorDefault, options)
        // Observe every supported model for menu presence. Only the selected
        // profiles may own input; the guard also protects inactive voice keys.
        let observedProfiles = presenceProfiles
        let matching = observedProfiles.flatMap(\.hidMatching)
        guard !matching.isEmpty else { return }
        IOHIDManagerSetDeviceMatchingMultiple(manager, matching as CFArray)
        let context = Unmanaged.passUnretained(self).toOpaque()

        IOHIDManagerRegisterDeviceMatchingCallback(manager, xiaomiRemoteDeviceMatched, context)
        IOHIDManagerRegisterDeviceRemovalCallback(manager, xiaomiRemoteDeviceRemoved, context)
        IOHIDManagerRegisterInputValueCallback(manager, xiaomiRemoteInputValueChanged, context)
        if traceInputs {
            IOHIDManagerRegisterInputReportCallback(manager, xiaomiRemoteInputReportReceived, context)
        }

        IOHIDManagerScheduleWithRunLoop(
            manager,
            CFRunLoopGetMain(),
            Self.inputRunLoopMode.rawValue
        )

        // Never seize the discovery manager. It includes unselected devices.
        let result = IOHIDManagerOpen(manager, IOOptionBits(kIOHIDOptionsTypeNone))
        guard result == kIOReturnSuccess else {
            IOHIDManagerUnscheduleFromRunLoop(
                manager,
                CFRunLoopGetMain(),
                Self.inputRunLoopMode.rawValue
            )
            let code = String(format: "0x%08x", UInt32(bitPattern: result))
            Log.hid.error("HID manager open failed: \(result) (\(code, privacy: .public))")
            return
        }

        self.manager = manager
        // IOHIDManager may not replay a matching callback for devices that were
        // already connected before the manager was opened. Register those
        // devices explicitly so launch order does not affect detection.
        refreshDevices()
        Log.hid.info("HID discovery started")
    }

    func stop() {
        volumeGuard.stop()
        closeManager()
    }

    /// Reopen HID discovery without restarting the suppression guard. The
    /// guard restores and reapplies mappings through several `hidutil` calls;
    /// recycling it here would make every rescan slow and churn system state.
    func rescan() {
        closeManager()
        start()
    }

    private func closeManager() {
        onG10SourcesChange?(.disconnected)
        accessoryBattery.update(buttons: [])
        stopTouchInputs()
        guard let manager else { return }
        IOHIDManagerRegisterDeviceMatchingCallback(manager, nil, nil)
        IOHIDManagerRegisterDeviceRemovalCallback(manager, nil, nil)
        IOHIDManagerRegisterInputValueCallback(manager, nil, nil)
        IOHIDManagerRegisterInputReportCallback(manager, nil, nil)
        IOHIDManagerUnscheduleFromRunLoop(
            manager,
            CFRunLoopGetMain(),
            Self.inputRunLoopMode.rawValue
        )
        for id in Array(siriButtons.keys) { closeSiriButtons(id) }
        IOHIDManagerClose(manager, IOOptionBits(kIOHIDOptionsTypeNone))
        self.manager = nil
        updateConnectedProfiles([])
        connectedDevices.removeAll()
        inputState.reset()
        parsers.removeAll()
        if isConnected {
            isConnected = false
            onConnectionChange?(false)
        }
    }

    fileprivate func deviceMatched(_ device: IOHIDDevice) {
        refreshDevices()
    }

    private func refreshDevices(excluding removed: IOHIDDevice? = nil) {
        guard let manager else { return }
        let devices = RemoteHIDPresence.currentDevices(
            in: (IOHIDManagerCopyDevices(manager) as? Set<IOHIDDevice>) ?? [], excluding: removed)
        let snapshot = devices.map { device in
            RemoteHIDPresence.Device(
                vendorID: (IOHIDDeviceGetProperty(device, kIOHIDVendorIDKey as CFString) as? NSNumber)?.intValue,
                productID: (IOHIDDeviceGetProperty(device, kIOHIDProductIDKey as CFString) as? NSNumber)?.intValue,
                name: IOHIDDeviceGetProperty(device, kIOHIDProductKey as CFString) as? String,
                transport: IOHIDDeviceGetProperty(device, kIOHIDTransportKey as CFString) as? String,
                modelNumber: RemoteHIDIdentity.modelNumber(entry: IOHIDDeviceGetService(device)),
                physicalID: (IOHIDDeviceGetProperty(device, "PhysicalDeviceUniqueID" as CFString) as? String)
                    ?? (IOHIDDeviceGetProperty(device, kIOHIDLocationIDKey as CFString) as? NSNumber)?.stringValue
                    ?? String(describing: ObjectIdentifier(device)))
        }
        updateConnectedProfiles(RemoteHIDPresence.connectedProfiles(devices: snapshot, profiles: presenceProfiles,
                                                                   confirmedModelNumber: modelNumber))
        for device in devices { updateDevice(device, candidates: devices) }
        if managesSiriButtons, operationMode == .mapping, siriButtons.values.contains(where: { $0.access == .shared }) {
            let count = snapshot.filter { $0.vendorID == profiles[0].vendorID && $0.productID == profiles[0].productID }.count
            let release = SiriButtonAccess.sharedToRelease(opened: siriButtons.mapValues(\.access), matchingCount: count)
            for id in release {
                if let device = siriButtons[id]?.device { removeDevice(device) }
            }
            if !release.isEmpty {
                onSuppressionFailure?(tr("部分同代遥控器无法打开，共享按键已恢复原生模式。请重新连接。", "Some remotes of this generation are unavailable. Shared buttons reverted to native mode. Reconnect the remotes."))
            }
        }
        // Adding or removing another remote of the same generation does not
        // change isConnected, but it does change which battery we can show.
        let buttons: [RemoteAccessoryBattery.Source] = devices.compactMap { device in
            guard let profile = parsers[ObjectIdentifier(device)]?.profile, profile.usesAccessoryBattery else { return nil }
            let id = IOHIDDeviceGetProperty(device, kIOHIDPhysicalDeviceUniqueIDKey as CFString) as? String
            return .init(profile: profile, physicalID: id)
        }
        let g10IDs = buttons.filter { $0.profile.adapter == .g10sProBT }.map(\.physicalID)
        onG10SourcesChange?(RemoteHIDSources(physicalIDs: g10IDs))
        accessoryBattery.update(buttons: buttons)
        updateProtection()
    }

    private var presenceProfiles: [RemoteProfile] {
        profiles + RemoteProfiles.all.filter { candidate in !profiles.contains { $0.id == candidate.id } }
    }

    private func updateConnectedProfiles(_ ids: Set<String>) {
        guard connectedProfileIDs != ids else { return }
        connectedProfileIDs = ids
        onProfileConnectionsChange?(ids)
    }

    private func updateDevice(_ device: IOHIDDevice, candidates: Set<IOHIDDevice>) {
        let id = ObjectIdentifier(device)
        let vendor = (IOHIDDeviceGetProperty(device, kIOHIDVendorIDKey as CFString) as? NSNumber)?.intValue
        let product = (IOHIDDeviceGetProperty(device, kIOHIDProductIDKey as CFString) as? NSNumber)?.intValue
        let name = IOHIDDeviceGetProperty(device, kIOHIDProductKey as CFString) as? String
        let transport = IOHIDDeviceGetProperty(device, kIOHIDTransportKey as CFString) as? String
        let deviceModel = RemoteHIDIdentity.modelNumber(entry: IOHIDDeviceGetService(device))
        let physicalCandidates = Set(candidates.filter {
            (IOHIDDeviceGetProperty($0, kIOHIDVendorIDKey as CFString) as? NSNumber)?.intValue == vendor
                && (IOHIDDeviceGetProperty($0, kIOHIDProductIDKey as CFString) as? NSNumber)?.intValue == product
        }.map {
            (IOHIDDeviceGetProperty($0, "PhysicalDeviceUniqueID" as CFString) as? String)
                ?? (IOHIDDeviceGetProperty($0, kIOHIDLocationIDKey as CFString) as? NSNumber)?.stringValue
                ?? String(describing: ObjectIdentifier($0))
        })
        guard let profile = profiles.first(where: {
            $0.matchesHIDDevice(vendorID: vendor, productID: product, name: name, transport: transport,
                                confirmedModelNumber: modelNumber, deviceModelNumber: deviceModel,
                                isOnlyCandidate: physicalCandidates.count == 1)
        }) else {
            removeDevice(device)
            return
        }
        guard !connectedDevices.contains(id) else { return }
        if managesSiriButtons {
            guard let access = SiriButtonAccess.open(profile: profile, mapping: operationMode == .mapping,
                property: { (IOHIDDeviceGetProperty(device, $0 as CFString) as? NSNumber)?.intValue },
                attempt: { IOHIDDeviceOpen(device, $0) }) else {
                Log.hid.error("Siri Remote button interface unavailable")
                return
            }
            siriButtons[id] = (device, access)
            IOHIDDeviceRegisterInputValueCallback(device, xiaomiRemoteInputValueChanged,
                                                   Unmanaged.passUnretained(self).toOpaque())
            IOHIDDeviceScheduleWithRunLoop(device, CFRunLoopGetMain(), Self.inputRunLoopMode.rawValue)
            Log.hid.notice("Siri Remote buttons exclusive=\(access == .exclusive, privacy: .public)")
        }
        connectedDevices.insert(id)
        parsers[id] = XiaomiRemoteHIDParser(profile: profile)
        parsers[id]?.voiceMode = voiceMode
        parsers[id]?.voiceTapAvailable = voiceTapAvailable
        startTouchInput(device)
        Log.hid.info("Remote HID accepted model=\(deviceModel ?? profile.model, privacy: .public) profile=\(profile.id, privacy: .public)")
        // The guard keeps retrying until the corresponding event service is ready.
        if !isConnected {
            isConnected = true
            Log.hid.info("Remote connected")
            onConnectionChange?(true)
        }
    }

    fileprivate func deviceRemoved(_ device: IOHIDDevice) {
        removeDevice(device)
        refreshDevices(excluding: device)
    }

    private func closeSiriButtons(_ id: ObjectIdentifier) {
        guard let opened = siriButtons.removeValue(forKey: id) else { return }
        IOHIDDeviceRegisterInputValueCallback(opened.device, nil, nil)
        IOHIDDeviceUnscheduleFromRunLoop(opened.device, CFRunLoopGetMain(), Self.inputRunLoopMode.rawValue)
        IOHIDDeviceClose(opened.device, opened.access.options)
    }

    private func startTouchInput(_ device: IOHIDDevice) {
        let id = ObjectIdentifier(device)
        guard onTouch != nil, let profile = parsers[id]?.profile, profile.adapter == .siriRemote,
              let source = SiriRemoteSource(device: device) else { return }
        let touch = SiriRemoteTouch()
        touchInputs[id] = touch
        touch.start(profile: profile, source: source) { [weak self] frame in
            guard let self else { return }
            if case .contact = frame {
                if let active = self.activeTouch, active != id { self.onTouch?(.cancelled) }
                self.activeTouch = id
            }
            // Keep ownership through lift so removal can cancel a pending click.
            guard self.activeTouch == id else { return }
            self.onTouch?(frame)
        }
    }

    private func stopTouchInputs() {
        touchInputs.values.forEach { $0.stop() }
        touchInputs.removeAll()
        activeTouch = nil
    }

    private func stopTouchInput(_ id: ObjectIdentifier) {
        touchInputs.removeValue(forKey: id)?.stop()
        if activeTouch == id {
            activeTouch = nil
            onTouch?(.cancelled)
        }
    }

    private func removeDevice(_ device: IOHIDDevice) {
        let id = ObjectIdentifier(device)
        closeSiriButtons(id)
        stopTouchInput(id)
        _ = parsers.removeValue(forKey: id)?.reset()
        connectedDevices.remove(id)
        for input in inputState.remove(id) {
            onButtonCancelled?(input)
            onButtonInput?(input, false, nil)
        }
        if connectedDevices.isEmpty && isConnected {
            isConnected = false
            Log.hid.info("Remote disconnected")
            onConnectionChange?(false)
        }
    }

    fileprivate func acceptsReport(from sender: UnsafeMutableRawPointer) -> Bool {
        // The discovery manager also observes keyboards that share the
        // remote's VID/PID. Never include their reports in diagnostic logs.
        let device = Unmanaged<AnyObject>.fromOpaque(sender).takeUnretainedValue()
        return connectedDevices.contains(ObjectIdentifier(device))
    }

    fileprivate func handleValue(_ value: IOHIDValue) {
        let element = IOHIDValueGetElement(value)
        let usagePage = IOHIDElementGetUsagePage(element)
        let usage = IOHIDElementGetUsage(element)
        let intVal = IOHIDValueGetIntegerValue(value)

        let device = IOHIDElementGetDevice(element)
        let id = ObjectIdentifier(device)
        guard let parser = parsers[id] else { return }
        let events = parser.parse(usagePage: usagePage, usage: usage, value: intVal)
        // Keyboard array payloads and rollover elements duplicate the individual
        // key values. Keep diagnostics focused on actual button usages.
        if traceInputs && usage != UInt32.max && !(usagePage == 0x07 && usage <= 0x03) {
            let usageDescription = String(format: "page=0x%02x usage=0x%02x", usagePage, usage)
            let mappedInputs = events.map { "\($0.input.rawValue):\($0.isPressed ? "down" : "up")" }.joined(separator: ",")
            Log.hid.notice("\(usageDescription, privacy: .public) value=\(intVal) mapped=\(mappedInputs, privacy: .public)")
        }
        if events.contains(where: \.isPressed), touchInputs[id]?.needsReconnect == true {
            stopTouchInput(id)
            startTouchInput(device)
        }
        for event in events {
            let siriKey = event.input == .options && parser.profile.adapter == .siriRemote
            if let edge = inputState.update(event, source: id, exclusive: siriKey) {
                let source = siriKey && edge.isPressed ? SiriRemoteSource(device: device) : nil
                onButtonInput?(edge.input, edge.isPressed, source)
            }
        }
    }
}

private func xiaomiRemoteDeviceMatched(
    context: UnsafeMutableRawPointer?,
    result: IOReturn,
    sender: UnsafeMutableRawPointer?,
    device: IOHIDDevice
) {
    guard let context else { return }
    // The manager is scheduled on the main run loop, so callbacks arrive on the main thread.
    MainActor.assumeIsolated {
        let manager = Unmanaged<XiaomiRemoteHIDManager>.fromOpaque(context).takeUnretainedValue()
        manager.deviceMatched(device)
    }
}

private func xiaomiRemoteDeviceRemoved(
    context: UnsafeMutableRawPointer?,
    result: IOReturn,
    sender: UnsafeMutableRawPointer?,
    device: IOHIDDevice
) {
    guard let context else { return }
    // The manager is scheduled on the main run loop, so callbacks arrive on the main thread.
    MainActor.assumeIsolated {
        let manager = Unmanaged<XiaomiRemoteHIDManager>.fromOpaque(context).takeUnretainedValue()
        manager.deviceRemoved(device)
    }
}

private func xiaomiRemoteInputValueChanged(
    context: UnsafeMutableRawPointer?,
    result: IOReturn,
    sender: UnsafeMutableRawPointer?,
    value: IOHIDValue
) {
    guard let context else { return }
    // The manager is scheduled on the main run loop, so callbacks arrive on the main thread.
    MainActor.assumeIsolated {
        let manager = Unmanaged<XiaomiRemoteHIDManager>.fromOpaque(context).takeUnretainedValue()
        manager.handleValue(value)
    }
}

private func xiaomiRemoteInputReportReceived(
    context: UnsafeMutableRawPointer?,
    result: IOReturn,
    sender: UnsafeMutableRawPointer?,
    type: IOHIDReportType,
    reportID: UInt32,
    report: UnsafeMutablePointer<UInt8>,
    reportLength: CFIndex
) {
    guard result == kIOReturnSuccess, type == kIOHIDReportTypeInput, reportLength > 0,
          let context, let sender else { return }
    let manager = Unmanaged<XiaomiRemoteHIDManager>.fromOpaque(context).takeUnretainedValue()
    guard MainActor.assumeIsolated({ manager.acceptsReport(from: sender) }) else { return }
    let prefix = UnsafeBufferPointer(start: report, count: min(reportLength, 16))
        .map { String(format: "%02x", $0) }.joined(separator: " ")
    Log.hid.notice("report id=\(reportID) length=\(reportLength) prefix=\(prefix, privacy: .public)")
}
