//! Only paired devices are considered. Match the model or verified PnP identity
//! before subscribing to a microphone service. Never route to a default speaker.
mod g10;
use super::{
    Command, Event,
    audio::{Output, WarmOutput},
    codec::{Capture, Signal},
    receiver::Gate,
};
use rcharness_core::model::Remote;
use rcharness_core::tr_format;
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
        if !r.matches_bluetooth_name(&name.to_string_lossy()) {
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
    sender: &mpsc::SyncSender<(Packet, Vec<u8>, Instant)>,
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
                let received = Instant::now();
                let data = bytes(event.CharacteristicValue()?)?;
                // Neither a lost STOP nor a hole in a stateful ADPCM stream
                // can be safely ignored. Fail closed on a full worker queue.
                if tx.try_send((kind, data, received)).is_err() {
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
    delivery: Delivery,
}

#[derive(Default)]
struct Delivery {
    session_id: u64,
    early_end: Option<Instant>,
    permit: Option<std::sync::Weak<()>>,
}

impl Stream {
    fn close(&mut self, now: u64) -> Result<(), String> {
        self.delivery = Delivery::default();
        if let Some(command) = self.capture.close(now) {
            write(&self.command, &command)?;
        }
        Ok(())
    }
    fn apply(
        &mut self,
        signals: Vec<Signal>,
        received: Instant,
        events: &Sender<Event>,
    ) -> Result<(), String> {
        self.delivery.apply(signals, received, events, |command| {
            write(&self.command, command)
        })
    }
}

impl Delivery {
    fn apply(
        &mut self,
        signals: Vec<Signal>,
        received: Instant,
        events: &Sender<Event>,
        mut transmit: impl FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        for signal in signals {
            let event = match signal {
                Signal::Write(command) => {
                    transmit(&command)?;
                    continue;
                }
                Signal::Opened => {
                    if self
                        .permit
                        .take()
                        .and_then(|permit| permit.upgrade())
                        .is_none()
                    {
                        // A cancellation or replacement overtook a blocking write.
                        return Ok(());
                    }
                    Event::Opened(self.session_id)
                }
                Signal::Button(down) => Event::Button(down, received),
                Signal::End => {
                    Event::Ended(self.session_id, self.early_end.take().unwrap_or(received))
                }
                Signal::Status(text) => Event::Status(text.into()),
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

#[cfg(test)]
mod tests;

fn session(
    r: &Remote,
    device: Option<&str>,
    gain: u8,
    toggle: bool,
    events: &Sender<Event>,
    commands: &Receiver<Command>,
    readers: &crate::input::Readers,
) -> Result<(), String> {
    let (peripheral, g10_address) = if r.is_g10() {
        let (device, address) = g10::find(r, readers)?;
        (device, Some(address))
    } else {
        (find(r)?, None)
    };
    let google_address = (r.id == "google-g9n9n")
        .then(|| peripheral.BluetoothAddress().ok())
        .flatten();
    let (tx, rx) = mpsc::sync_channel(96);
    let overflow = Arc::new(AtomicBool::new(false));
    // G10's accessory battery is owned by the input monitor, even when the
    // user has turned the remote microphone off.
    let _battery = (!r.is_g10())
        .then(|| characteristic(&peripheral, sig(0x180f), sig(0x2a19)).ok())
        .flatten()
        .and_then(|c| {
            if let Ok(v) = read(&c)
                && let Some(level @ 0..=100) = v.first()
            {
                let _ = events.send(Event::Battery(*level));
            }
            subscribe(c, Packet::Battery, &tx, &overflow).ok()
        });
    let channel = |n| {
        characteristic(&peripheral, atvv(1), atvv(n)).map_err(|e| {
            tr_format!(
                "ATVV 通道 {n} 不可用 · {e}",
                "ATVV channel {n} unavailable · {e}"
            )
        })
    };
    let mut stream = Stream {
        command: channel(2)?,
        delivery: Delivery::default(),
        capture: if r.is_g10() {
            Capture::g10()
        } else {
            Capture::new(r.id == "google-g9n9n", device.is_some(), toggle)
        },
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
    let mut warm = None;
    let mut gate: Option<Gate> = None;
    let mut hid_ready = true;
    let mut first_packet = true;
    let mut check = Instant::now();
    loop {
        if overflow.load(Ordering::Acquire) {
            return Err("蓝牙语音数据积压，已停止收音".into());
        }
        if let Some(address) = g10_address {
            match readers.g10_address() {
                Some(current) if current != address => return Err("遥控器按键来源已改变".into()),
                None if hid_ready => {
                    hid_ready = false;
                    stream.close(now())?;
                    gate = None;
                    output = None;
                    let _ = events.send(Event::Cancel("请只连接一只遥控器，等待按键连接".into()));
                }
                Some(_) if !hid_ready => {
                    g10::validate(r, readers, address)?;
                    hid_ready = true;
                    if stream.capture.ready() {
                        let _ = events.send(Event::Ready);
                    }
                }
                _ => {}
            }
        }
        match commands.try_recv() {
            Err(TryRecvError::Disconnected) => return Ok(()),
            Ok(Command::Cancel) => {
                gate = None;
                if let Some(mut out) = output.take() {
                    out.flush()?;
                }
                stream.close(now())?;
            }
            Ok(Command::DictationStarted(id, at)) if id == stream.delivery.session_id => {
                if let Some(waiting) = &mut gate {
                    waiting.started(at.saturating_duration_since(began).as_millis() as u64);
                }
            }
            Ok(_) if !hid_ready => {}
            Ok(Command::InputConnected) => {
                if let Some(address) = g10_address
                    && stream.capture.ready()
                {
                    g10::validate(r, readers, address)?;
                    let _ = events.send(Event::Ready);
                }
            }
            Ok(Command::Finish(id)) => {
                if let Some(out) = output.as_mut() {
                    out.stop_watching();
                }
                if let Some(command) = stream.capture.finish(now(), id) {
                    write(&stream.command, &command)?;
                }
            }
            Ok(Command::Open {
                session,
                hid_tap,
                gate: initial,
                permit,
            }) => {
                if let Some(name) = device {
                    if let Some(address) = g10_address {
                        if permit.strong_count() == 0 {
                            continue;
                        }
                        g10::validate(r, readers, address)?;
                        gate = Some(initial.unwrap_or_else(|| Gate::new(None)));
                    }
                    if let Some(out) = output.as_mut() {
                        out.flush()?;
                    } else if r.is_g10() {
                        let prepared = match warm.as_ref() {
                            Some(prepared) => prepared,
                            None => warm.insert(WarmOutput::prepare(name)?),
                        };
                        output = Some(WarmOutput::activate(prepared)?);
                    } else {
                        output = Some(Output::open(name)?);
                    }
                    if !stream.capture.g10_ended_early() {
                        stream.delivery.early_end = None;
                    }
                    stream.delivery.session_id = session;
                    stream.delivery.permit = r.is_g10().then_some(permit);
                    let signals = stream.capture.open(now(), hid_tap)?;
                    stream.apply(signals, Instant::now(), events)?;
                    if let Some(out) = output.as_mut() {
                        if stream.capture.is_xiaomi() {
                            out.watch_wechat_start();
                        }
                        let early = stream.capture.take_early();
                        first_packet = early.is_empty();
                        Gate::route(&mut gate, out, early)?;
                        if !first_packet {
                            let _ = events.send(Event::AudioStarted(stream.delivery.session_id));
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
            Some(out) => Gate::pump(&mut gate, out, now())?,
            None => true,
        };
        if let Some(id) = stream.capture.drained(now(), output_empty) {
            output = None;
            let _ = events.send(Event::Drained(id));
        }
        let signals = stream.capture.poll(now())?;
        stream.apply(signals, Instant::now(), events)?;
        let Ok((kind, data, received)) = rx.recv_timeout(Duration::from_millis(12)) else {
            continue;
        };
        match kind {
            Packet::Battery => {
                if let Some(level @ 0..=100) = data.first() {
                    let _ = events.send(Event::Battery(*level));
                }
            }
            Packet::Control if data.first() == Some(&11) => {
                if stream.capture.ready() {
                    continue;
                }
                stream.capture.negotiate(&data)?;
                if let Some(name) = device.filter(|name| r.is_g10() && !name.is_empty()) {
                    // Setup permits the user to choose an output after the
                    // Bluetooth handshake. Recheck an unavailable one at Open.
                    warm = WarmOutput::prepare(name).ok();
                }
                if hid_ready {
                    let _ = events.send(Event::Ready);
                }
            }
            Packet::Control if !hid_ready => {
                if let [4, _, _, id, ..] = data[..] {
                    write(&stream.command, &[13, id])?;
                }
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
                if stream.capture.g10_ended_early() {
                    // The native stream may already have ended by the time
                    // the UI authorizes the buffered audio.
                    stream.delivery.early_end.get_or_insert(received);
                } else {
                    // An earlier unclaimed native press can expire without
                    // an Open command. Never reuse its STOP timestamp.
                    stream.delivery.early_end = None;
                }
                if let Some(address) = g10_address
                    && signals.contains(&Signal::Button(true))
                {
                    g10::validate(r, readers, address)?;
                }
                stream.apply(signals, received, events)?;
            }
            Packet::Audio => {
                let pcm = stream.capture.pcm(now(), &data, gain);
                if let Some(out) = output.as_mut()
                    && !pcm.is_empty()
                {
                    Gate::route(&mut gate, out, pcm)?;
                    if first_packet {
                        first_packet = false;
                        let _ = events.send(Event::AudioStarted(stream.delivery.session_id));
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
        let waiting_for_hid = r.is_g10() && readers.g10_address().is_none();
        let status = if waiting_for_hid {
            "正在等待遥控器按键连接"
        } else {
            "正在连接蓝牙语音…"
        };
        if events.send(Event::Status(status.into())).is_err() {
            break;
        }
        if !waiting_for_hid {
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
        }
        // A reconnect never replays a capture request from the previous session.
        let retry = Instant::now() + Duration::from_secs(if r.is_g10() { 2 } else { 10 });
        while let Some(wait) = retry.checked_duration_since(Instant::now()) {
            match commands.recv_timeout(wait) {
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    unsafe { RoUninitialize() };
                    return;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Ok(Command::InputConnected)
                    if waiting_for_hid && readers.g10_address().is_some() =>
                {
                    break;
                }
                Ok(Command::InputConnected | Command::Cancel | Command::DictationStarted(..)) => {}
                Ok(_) => {
                    let _ = events.send(Event::Cancel("设备重连中".into()));
                }
            }
        }
    }
    unsafe { RoUninitialize() };
}
