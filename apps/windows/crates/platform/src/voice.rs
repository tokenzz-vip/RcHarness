//! Voice transport lives on a dedicated MTA. The dashboard only receives
//! button edges, connection status and battery level, never samples.
use std::sync::{atomic::AtomicBool, mpsc::Receiver};

#[cfg(windows)]
mod audio;
#[cfg(any(windows, test))]
mod codec;
mod endpoints;
#[cfg(windows)]
mod gatt;
mod permission;
#[cfg(windows)]
mod wechat;
pub use endpoints::{CableStatus, Devices, Endpoint};
pub use permission::MicPermission;

/// No polling at idle. Each request has its own reply channel, so a delayed
/// snapshot cannot be consumed by the next dictation session.
pub struct RecorderProbe(std::sync::mpsc::SyncSender<std::sync::mpsc::Sender<Option<bool>>>);

impl RecorderProbe {
    #[cfg(windows)]
    pub fn new(render_key: String) -> Option<Self> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let probe = Self(tx);
        std::thread::Builder::new()
            .name("WeType recording state".into())
            .spawn(move || {
                let _ = with_mta(|| {
                    if let Some(recorder) = wechat::WechatRecorder::new(&render_key) {
                        for reply in rx {
                            let _ = reply.send(recorder.active());
                        }
                    }
                    Ok(())
                });
            })
            .ok()?;
        Some(probe)
    }

    #[cfg(not(windows))]
    pub fn new(_: String) -> Option<Self> {
        None
    }

    pub fn request(&self) -> Option<Receiver<Option<bool>>> {
        let (reply, result) = std::sync::mpsc::channel();
        self.0.try_send(reply).ok()?;
        Some(result)
    }
}

// Run from the background executor. Bind all COM objects to the calling
// worker and return only plain data to the UI.
#[cfg(windows)]
fn with_mta<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
        .map_err(|e| format!("无法初始化 Windows 音频服务 · {e}"))?;
    let _apartment = Apartment;
    work()
}

#[cfg(not(windows))]
fn with_mta<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    work()
}

pub fn inspect() -> (Result<Devices, String>, MicPermission) {
    with_mta(|| Ok((endpoints::scan(), permission::wechat_permission())))
        .unwrap_or_else(|error| (Err(error), MicPermission::Unknown))
}

pub fn test_output(output: &Endpoint, cancel: &AtomicBool) -> Result<(), String> {
    #[cfg(windows)]
    return with_mta(|| {
        if let Some(capture) = &output.capture_key {
            audio::test_cable(&output.key, capture, cancel)
        } else {
            audio::test_tone(&output.key, cancel)
        }
    });
    #[cfg(not(windows))]
    {
        let _ = (output, cancel);
        Err("需要 Windows 音频设备".into())
    }
}

#[cfg(all(test, windows))]
#[test]
#[ignore = "Sends a test signal only through a verified local VB-CABLE pair"]
fn verify_local_cable() {
    let (devices, permission) = inspect();
    let devices = devices.unwrap();
    let output = devices.recommended().expect("no unambiguous VB-CABLE pair");
    eprintln!(
        "{} -> {:?}, WeType {permission:?}",
        output.name, output.capture
    );
    assert!(output.is_cable && output.capture.is_some());
    test_output(output, &AtomicBool::new(false)).unwrap();
}

pub enum Event {
    Status(String),
    Ready,
    Battery(u8),
    Button(bool),
    AudioStarted(u64),
    Ended(u64),
    Drained(u64),
    Cancel(String),
}
#[cfg(windows)]
enum Command {
    Open { session: u64, hid_tap: bool },
    Cancel,
    Finish(u64),
}

pub struct Voice {
    pub events: Receiver<Event>,
    #[cfg(windows)]
    commands: std::sync::mpsc::Sender<Command>,
}
impl Voice {
    pub fn open(&self, session: u64, hid_tap: bool) {
        #[cfg(windows)]
        let _ = self.commands.send(Command::Open { session, hid_tap });
        #[cfg(not(windows))]
        let _ = (session, hid_tap);
    }

    pub fn cancel(&self) {
        #[cfg(windows)]
        let _ = self.commands.send(Command::Cancel);
    }

    pub fn finish(&self, id: u64) {
        #[cfg(windows)]
        let _ = self.commands.send(Command::Finish(id));
        #[cfg(not(windows))]
        let _ = id;
    }
}

#[cfg(windows)]
pub fn connect(
    id: &str,
    device: Option<String>,
    gain: u8,
    toggle: bool,
    monitor: Option<&crate::input::Monitor>,
) -> Option<Voice> {
    let remote = rcharness_core::model::remotes()
        .iter()
        .find(|remote| remote.id == id && remote.has_voice())?;
    let (tx, events) = std::sync::mpsc::channel();
    let (commands, rx) = std::sync::mpsc::channel();
    let readers = monitor.map(|m| m.readers.clone()).unwrap_or_default();
    std::thread::Builder::new()
        .name("Remote voice".into())
        .spawn(move || gatt::run(remote, device, gain, toggle, tx, rx, readers))
        .ok()?;
    Some(Voice { events, commands })
}
#[cfg(not(windows))]
pub fn connect(
    _: &str,
    _: Option<String>,
    _: u8,
    _: bool,
    _: Option<&crate::input::Monitor>,
) -> Option<Voice> {
    None
}
