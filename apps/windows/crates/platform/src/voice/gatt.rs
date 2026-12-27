//! Only paired devices are considered. Match the model (or Google's PnP ID)
//! before subscribing to a microphone service. Never route to a default speaker.
use super::{
    Command, Event,
    audio::Output,
    codec::{Capture, Signal},
};
use rcharness_core::model::Remote;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    time::{Duration, Instant},
};
use windows::{
    Devices::{
        Bluetooth::{BluetoothConnectionStatus, BluetoothLEDevice, GenericAttributeProfile::*},
        Enumeration::DeviceInformation,
    },
    Foundation::TypedEventHandler,
    Storage::Streams::{DataReader, DataWriter, IBuffer},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{GUID, Result as WinResult},
};

const fn atvv(n: u128) -> GUID {
    GUID::from_u128(0xab5e0000_5a21_4f05_bc7d_af01f617b664 | (n << 96))
}
const fn sig(n: u128) -> GUID {
    GUID::from_u128(0x00000000_0000_1000_8000_00805f9b34fb | (n << 96))
}
fn characteristic(
    device: &BluetoothLEDevice,
    service: GUID,
    id: GUID,
) -> WinResult<GattCharacteristic> {
    device
        .GetGattServicesForUuidAsync(service)?
        .join()?
        .Services()?
        .GetAt(0)?
        .GetCharacteristicsForUuidAsync(id)?
        .join()?
        .Characteristics()?
        .GetAt(0)
}
fn bytes(buffer: IBuffer) -> WinResult<Vec<u8>> {
    let mut data = vec![0; buffer.Length()?.min(1024) as usize];
    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut data)?;
    Ok(data)
}
fn read(c: &GattCharacteristic) -> WinResult<Vec<u8>> {
    let result = c.ReadValueAsync()?.join()?;
    bytes(result.Value()?)
}
fn identity(d: &BluetoothLEDevice, r: &Remote) -> bool {
    if let Ok(v) = characteristic(d, sig(0x180a), sig(0x2a24)).and_then(|c| read(&c)) {
        let model = String::from_utf8_lossy(&v);
        if r.voice_model_numbers.iter().any(|m| {
            m.eq_ignore_ascii_case(
                model.trim_matches(|c: char| c.is_whitespace() || c.is_control()),
            )
        }) {
            return true;
        }
    }
    if r.id == "google-g9n9n"
        && let Ok(v) = characteristic(d, sig(0x180a), sig(0x2a50)).and_then(|c| read(&c))
        && let [1 | 2, vl, vh, pl, ph, _, _] = v[..]
    {
        return u16::from_le_bytes([vl, vh]) == r.vendor_id
            && u16::from_le_bytes([pl, ph]) == r.product_id;
    }
    false
}
fn find(r: &Remote) -> Result<BluetoothLEDevice, String> {
    let selector =
        BluetoothLEDevice::GetDeviceSelectorFromPairingState(true).map_err(|e| e.to_string())?;
    let candidates = DeviceInformation::FindAllAsyncAqsFilter(&selector)
        .and_then(|op| op.join())
        .map_err(|e| e.to_string())?;
    let mut matched = None;
    for i in 0..candidates.Size().unwrap_or(0) {
        let Ok(info) = candidates.GetAt(i) else {
            continue;
        };
        let Ok(name) = info.Name() else { continue };
        let name = name.to_string_lossy().trim().to_lowercase();
        if !r.bluetooth_names.contains(&name)
            && !r
                .bluetooth_name_fragments
                .iter()
                .any(|part| name.contains(part))
        {
            continue;
        }
        let Ok(device) = info
            .Id()
            .and_then(|id| BluetoothLEDevice::FromIdAsync(&id))
            .and_then(|op| op.join())
        else {
            continue;
        };
        if identity(&device, r) {
            if matched.is_some() {
                return Err("检测到多只同型号遥控器，请断开其余设备".into());
            }
            matched = Some(device);
        }
    }
    matched.ok_or_else(|| "未找到已配对且型号匹配的语音设备".into())
}

struct Subscription(GattCharacteristic, i64);
impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.0.RemoveValueChanged(self.1);
    }
}
#[derive(Copy, Clone)]
enum Packet {
    Control,
    Audio,
    Battery,
}
fn subscribe(
    c: GattCharacteristic,
    kind: Packet,
    sender: &mpsc::SyncSender<(Packet, Vec<u8>)>,
    overflow: &Arc<AtomicBool>,
) -> Result<Subscription, String> {
    let tx = sender.clone();
    let dropped = Arc::clone(overflow);
    let token = c
        .ValueChanged(&TypedEventHandler::<
            GattCharacteristic,
            GattValueChangedEventArgs,
        >::new(move |_, args| {
            if let Some(event) = args.as_ref() {
                let data = bytes(event.CharacteristicValue()?)?;
                // Neither a lost STOP nor a hole in a stateful ADPCM stream
                // can be safely ignored. Fail closed on a full worker queue.
                if tx.try_send((kind, data)).is_err() {
                    dropped.store(true, Ordering::Release);
                }
            }
            Ok(())
        }))
        .map_err(|e| e.to_string())?;
    let sub = Subscription(c, token);
    let status = sub
        .0
        .WriteClientCharacteristicConfigurationDescriptorAsync(
            GattClientCharacteristicConfigurationDescriptorValue::Notify,
        )
        .and_then(|op| op.join())
        .map_err(|e| e.to_string())?;
    if status != GattCommunicationStatus::Success {
        return Err("蓝牙设备拒绝通知订阅".into());
    }
    Ok(sub)
}
fn write(c: &GattCharacteristic, data: &[u8]) -> Result<(), String> {
    fn send(c: &GattCharacteristic, data: &[u8]) -> WinResult<GattCommunicationStatus> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(data)?;
        let mode = if c
            .CharacteristicProperties()?
            .contains(GattCharacteristicProperties::Write)
        {
            GattWriteOption::WriteWithResponse
        } else {
            GattWriteOption::WriteWithoutResponse
        };
        c.WriteValueWithOptionAsync(&writer.DetachBuffer()?, mode)?
            .join()
    }
    if send(c, data).map_err(|e| e.to_string())? != GattCommunicationStatus::Success {
        return Err("遥控器拒绝语音命令".into());
    }
    Ok(())
}

struct Stream {
    command: GattCharacteristic,
    capture: Capture,
    session_id: u64,
}

impl Stream {
    fn close(&mut self, now: u64) -> Result<(), String> {
        if let Some(command) = self.capture.close(now) {
            write(&self.command, &command)?;
        }
        Ok(())
    }
    fn apply(&self, signals: Vec<Signal>, events: &Sender<Event>) -> Result<(), String> {
        for signal in signals {
            let event = match signal {
                Signal::Write(command) => {
                    write(&self.command, &command)?;
                    continue;
                }
                Signal::Button(down) => Event::Button(down),
                Signal::End => Event::Ended(self.session_id),
            };
            events.send(event).map_err(|_| "语音控制已退出")?;
        }
        Ok(())
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.close(0);
    }
}

fn session(
    r: &Remote,
    device: Option<&str>,
    gain: u8,
    toggle: bool,
    events: &Sender<Event>,
    commands: &Receiver<Command>,
    readers: &crate::input::Readers,
) -> Result<(), String> {
    let peripheral = find(r)?;
    let google_address = (r.id == "google-g9n9n")
        .then(|| peripheral.BluetoothAddress().ok())
        .flatten();
    let (tx, rx) = mpsc::sync_channel(96);
    let overflow = Arc::new(AtomicBool::new(false));
    let _battery = characteristic(&peripheral, sig(0x180f), sig(0x2a19))
        .ok()
        .and_then(|c| {
            if let Ok(v) = read(&c)
                && let Some(level @ 0..=100) = v.first()
            {
                let _ = events.send(Event::Battery(*level));
            }
            subscribe(c, Packet::Battery, &tx, &overflow).ok()
        });
    let channel = |n| {
        characteristic(&peripheral, atvv(1), atvv(n))
            .map_err(|e| format!("ATVV 通道 {n} 不可用 · {e}"))
    };
    let mut stream = Stream {
        command: channel(2)?,
        session_id: 0,
        capture: Capture::new(r.id == "google-g9n9n", device.is_some(), toggle),
    };
    let _control = subscribe(channel(4)?, Packet::Control, &tx, &overflow)?;
    let _audio = if device.is_some() {
        Some(subscribe(channel(3)?, Packet::Audio, &tx, &overflow)?)
    } else {
        None
    };
    write(&stream.command, &stream.capture.capabilities())?;
    let began = Instant::now();
    let now = || began.elapsed().as_millis() as u64;
    let mut output: Option<Output> = None;
    let mut first_packet = true;
    let mut check = Instant::now();
    loop {
        if overflow.load(Ordering::Acquire) {
            return Err("蓝牙语音数据积压，已停止收音".into());
        }
        match commands.try_recv() {
            Err(TryRecvError::Disconnected) => return Ok(()),
            Ok(Command::Cancel) => {
                if let Some(mut out) = output.take() {
                    out.flush()?;
                }
                stream.close(now())?;
            }
            Ok(Command::Finish(id)) => {
                if let Some(command) = stream.capture.finish(now(), id) {
                    write(&stream.command, &command)?;
                }
            }
            Ok(Command::Open { session, hid_tap }) => {
                stream.session_id = session;
                if let Some(name) = device {
                    let signals = stream.capture.open(now(), hid_tap)?;
                    if let Some(out) = output.as_mut() {
                        out.flush()?;
                    } else {
                        output = Some(Output::open(name)?);
                    }
                    stream.apply(signals, events)?;
                    if let Some(out) = output.as_mut() {
                        let early = stream.capture.take_early();
                        first_packet = early.is_empty();
                        out.play(early)?;
                        if !first_packet {
                            let _ = events.send(Event::AudioStarted(stream.session_id));
                        }
                    }
                }
            }
            _ => {}
        }
        if !stream.capture.ready() && began.elapsed() > Duration::from_secs(6) {
            return Err("语音协议协商超时".into());
        }
        if check.elapsed() > Duration::from_secs(1) {
            if peripheral.ConnectionStatus().ok() != Some(BluetoothConnectionStatus::Connected) {
                return Err("蓝牙语音已断开".into());
            }
            check = Instant::now();
        }
        let output_empty = match output.as_mut() {
            Some(out) => out.is_drained()?,
            None => true,
        };
        if let Some(id) = stream.capture.drained(now(), output_empty) {
            output = None;
            let _ = events.send(Event::Drained(id));
        }
        if let Some(command) = stream.capture.tick(now())? {
            write(&stream.command, &command)?;
        }
        let Ok((kind, data)) = rx.recv_timeout(Duration::from_millis(12)) else {
            continue;
        };
        match kind {
            Packet::Battery => {
                if let Some(level @ 0..=100) = data.first() {
                    let _ = events.send(Event::Battery(*level));
                }
            }
            Packet::Control if data.first() == Some(&11) => {
                stream.capture.negotiate(&data)?;
                let _ = events.send(Event::Ready);
            }
            Packet::Control => {
                // This may be either a voice STOP or a physical key edge.
                // It carries no key code. Only the matching HID device can supply one.
                if data == [0, 2]
                    && let Some(address) = google_address
                {
                    readers.wake(address);
                }
                let signals = stream.capture.control(now(), &data)?;
                stream.apply(signals, events)?;
            }
            Packet::Audio => {
                let pcm = stream.capture.pcm(now(), &data, gain);
                if let Some(out) = output.as_mut()
                    && !pcm.is_empty()
                {
                    out.play(pcm)?;
                    if first_packet {
                        first_packet = false;
                        let _ = events.send(Event::AudioStarted(stream.session_id));
                    }
                }
            }
        }
    }
}

pub fn run(
    r: &Remote,
    device: Option<String>,
    gain: u8,
    toggle: bool,
    events: Sender<Event>,
    commands: Receiver<Command>,
    readers: crate::input::Readers,
) {
    if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
        let _ = events.send(Event::Cancel("无法初始化 Windows 蓝牙服务".into()));
        return;
    }
    loop {
        if events
            .send(Event::Status("正在连接蓝牙语音…".into()))
            .is_err()
        {
            break;
        }
        match session(
            r,
            device.as_deref(),
            gain,
            toggle,
            &events,
            &commands,
            &readers,
        ) {
            Ok(()) => break,
            Err(e) => {
                if events.send(Event::Cancel(e)).is_err() {
                    break;
                }
            }
        }
        // A reconnect never replays a capture request from the previous session.
        let retry = Instant::now() + Duration::from_secs(10);
        while let Some(wait) = retry.checked_duration_since(Instant::now()) {
            match commands.recv_timeout(wait) {
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    unsafe { RoUninitialize() };
                    return;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Ok(_) => {
                    let _ = events.send(Event::Cancel("设备重连中".into()));
                }
            }
        }
    }
    unsafe { RoUninitialize() };
}
