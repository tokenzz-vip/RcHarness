import Foundation
import IOBluetooth
import IOKit.hid
import SiriRemoteSupport

typealias SiriRemoteSource = SiriRemoteSupport.SiriRemoteSource

extension SiriRemoteSource {
    /// Resolve the actual button owner from a single, current HID snapshot.
    /// Replacements of the same model need not cause a profile change.
    func liveControl<T>(for product: Int, in controls: [T], source: (T) -> SiriRemoteSource) -> T? {
        guard productID == product, Self.liveSources(product: product, in: controls.map(source)) != nil else {
            return nil
        }
        return uniqueMatch(in: controls, source: source)
    }

    func connection(to management: SiriRemoteSource, lookup: (String) -> UInt16?) -> UInt16? {
        guard matches(management), let address = address ?? management.address,
              SiriLiveRemote.validAddress(address),
              let handle = lookup(address), handle <= 0x0EFF else { return nil }
        return handle
    }

    func liveConnection(to management: SiriRemoteSource, transport: String?, multiple: Bool = false,
                        lookup: (String) -> UInt16?) -> UInt16? {
        let handle = connection(to: management, lookup: lookup)
        // For a BLE HID device the classic lookup can warm up from nil to 0
        // without identifying its audio link. Require full reports for this
        // press, including when the actual BLE link itself uses handle zero.
        if handle == 0, multiple || transport?.replacingOccurrences(of: " ", with: "") == kIOHIDTransportBluetoothLowEnergyValue {
            return nil
        }
        return handle
    }
}

@MainActor
final class SiriRemoteTransport: SiriLiveTransport {
    private let service = SiriMicrophoneClient()
    private var selectedProduct: Int?
    private var liveParser: SiriRemoteAudioParser?
    var awaitingLiveControl: Bool { liveParser?.awaitingControl == true }
    private var device: IOHIDDevice?
    private var activated = false

    func select(_ profile: RemoteProfile) {
        selectedProduct = profile.adapter == .siriRemote ? profile.productID : nil
    }

    func prepareLive(receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        guard SiriServiceRegistration.state == .enabled else {
            receive(.failure(tr("请先在系统设置中允许 Siri Remote 语音服务在后台运行。",
                "Allow the Siri Remote voice service to run in the background in System Settings.")))
            return
        }
        let controls = SiriRemoteSource.managementDevices().map(\.source)
        guard let product = selectedProduct, controls.contains(where: { $0.productID == product }) else {
            receive(.failure(tr("未找到所选型号的 Siri Remote，请检查蓝牙连接或切换型号。",
                "No Siri Remote of this model was found. Check Bluetooth or choose another model.")))
            return
        }
        guard let remotes = SiriRemoteSource.liveSources(product: product, in: controls) else {
            receive(.failure(tr("无法区分已连接的 Siri Remote，请重新连接后再启用。",
                "The connected Siri Remotes could not be distinguished. Reconnect your remote and try again.")))
            return
        }
        // Both processes check the inventory while opening the session only.
        let snapshot = Set(remotes.compactMap(SiriLiveRemote.init))
        service.prepareLive(product: product, remotes: snapshot, receive: receive)
    }

    var canResumeLive: Bool {
        service.hasConfirmedLiveSession && SiriServiceRegistration.state == .enabled
    }

    func open(source: SiriRemoteSource, receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        close()
        guard service.hasConfirmedLiveSession else {
            receive(.failure(tr("实时诊断已结束，请重新启用遥控器麦克风。", "Live diagnostics ended. Enable the remote microphone again.")))
            return
        }
        guard SiriServiceRegistration.state == .enabled else {
            receive(.failure(tr("请先在系统设置中允许 Siri Remote 语音服务在后台运行。",
                "Allow the Siri Remote voice service to run in the background in System Settings.")))
            return
        }
        let controls = SiriRemoteSource.managementDevices()
        guard let product = selectedProduct,
              let control = source.liveControl(for: product, in: controls, source: { $0.source }) else {
            receive(.failure(tr("无法确定按下 Siri 键的遥控器，请检查连接后重试。",
                "Couldn’t identify which remote sent the Siri button press. Check the connection and try again.")))
            return
        }
        guard IOHIDDeviceOpen(control.device, 0) == kIOReturnSuccess else {
            receive(.failure(tr("无法打开这只 Siri Remote 的麦克风管理接口，请重新连接。", "Couldn’t open microphone controls. Reconnect this Siri Remote.")))
            return
        }
        device = control.device
        openLivePress(source: source, management: control.source, device: control.device,
                      multiple: controls.count > 1, receive: receive)
    }

    private func lookup(_ address: String) -> UInt16? {
        guard let peer = IOBluetoothDevice(addressString: address), peer.isConnected() else { return nil }
        return peer.connectionHandle
    }

    private func openLivePress(source: SiriRemoteSource, management: SiriRemoteSource,
                               device: IOHIDDevice, multiple: Bool,
                               receive: @escaping (SiriRemoteTransportEvent) -> Void) {
        let transport = IOHIDDeviceGetProperty(device, kIOHIDTransportKey as CFString) as? String
        let handle = source.liveConnection(to: management, transport: transport, multiple: multiple, lookup: lookup)
        let verifyControl = multiple && handle == nil
        AudioDiagnostics.log("[RcHarness] Siri Remote live press known_connection=\(handle != nil) verify_control=\(verifyControl)")
        liveParser = SiriRemoteAudioParser(liveConnection: handle, requireControlPair: verifyControl)
        var bound = false
        service.livePacket = { [weak self] packet in
            guard let self, let frames = self.liveParser?.receive(packet), !frames.isEmpty,
                  let connection = self.liveParser?.lockedConnection else { return }
            if !bound {
                bound = true
                AudioDiagnostics.log("[RcHarness] Siri Remote live voice stream verified")
                receive(.bound(connection))
            }
            for frame in frames { receive(.frame(frame)) }
        }
        // Only this button owner's management interface receives the pair.
        // A single "on" byte also occurs in unrelated BLE writes.
        if verifyControl, Self.setMicrophone(device, enabled: false) != kIOReturnSuccess {
            receive(.failure(tr("无法核对这只 Siri Remote 的麦克风控制指令，请松开侧键后重试。",
                "Couldn’t verify the microphone command for this Siri Remote. Release the side button and try again.")))
            return
        }
        let result = Self.setMicrophone(device, enabled: true)
        activated = result == kIOReturnSuccess
        if !activated {
            let code = String(format: "0x%08x", UInt32(bitPattern: result))
            receive(.failure(tr("遥控器未接受麦克风启用指令（\(code)），请松开侧键后重新连接。",
                "The remote rejected the microphone command (\(code)). Release the side button and reconnect.")))
        }
    }

    private static func setMicrophone(_ device: IOHIDDevice, enabled: Bool) -> IOReturn {
        let report: [UInt8] = [0x98, enabled ? 1 : 0]
        return IOHIDDeviceSetReport(device, kIOHIDReportTypeFeature, 0x98, report, report.count)
    }

    @discardableResult
    func close() -> Bool {
        service.livePacket = nil
        liveParser = nil
        let stopped = !activated || device.map { Self.setMicrophone($0, enabled: false) == kIOReturnSuccess } == true
        if !stopped {
            Log.hid.error("Siri Remote microphone stop report failed")
        }
        activated = false
        if let device { IOHIDDeviceClose(device, 0) }
        device = nil
        return stopped
    }

    func revoke() {
        close()
        service.revoke()
        selectedProduct = nil
    }
}
