//! Observe only the selected remote. Windows still delivers native keys to other apps.
use rcharness_core::gestures::Input;
use std::{sync::mpsc::Receiver, time::Instant};

#[cfg(any(windows, test))]
mod decode;
#[cfg(windows)]
mod device;
#[cfg(windows)]
mod google;
#[cfg(windows)]
mod raw;
#[cfg(windows)]
mod xiaomi;
#[cfg(windows)]
#[derive(Clone, Default)]
pub(crate) struct Readers {
    google: google::Readers,
    g10: std::sync::Arc<std::sync::atomic::AtomicU64>,
    xiaomi_f5: xiaomi::VoiceKey,
}

#[cfg(windows)]
impl Readers {
    pub(crate) fn wake(&self, address: u64) {
        self.google.wake(address);
    }

    // A single LE address can own multiple HID collections. Zero also
    // invalidates a voice worker on removal or a second remote's arrival.
    pub(crate) fn g10_address(&self) -> Option<u64> {
        let address = self.g10.load(std::sync::atomic::Ordering::Acquire);
        (address != 0).then_some(address)
    }
}

#[derive(Debug)]
pub enum Event {
    Connected,
    Disconnected,
    Battery(Option<u8>),
    Button {
        key: &'static str,
        input: Input,
        at: Instant,
    },
    Error(String),
}

/// Drop this before starting another listener. Raw Input registrations are process-wide.
pub struct Monitor {
    pub events: Receiver<Event>,
    #[cfg(windows)]
    pub(crate) readers: Readers,
    #[cfg(windows)]
    _worker: raw::Worker,
}

impl Monitor {
    /// Only the verified Xiaomi keyboard collection can own this press.
    pub(crate) fn protect_voice_f5(&self) -> bool {
        #[cfg(windows)]
        return self.readers.xiaomi_f5.arm();
        #[cfg(not(windows))]
        false
    }

    pub fn stop_voice_filter(&self) {
        #[cfg(windows)]
        self.readers.xiaomi_f5.disarm();
    }
}

/// Take a read-only snapshot on a background thread. Do not register another
/// input window or infer a button connection from the paired-device list.
pub fn connected_remotes() -> std::collections::BTreeSet<String> {
    #[cfg(windows)]
    return device::connected_remotes();
    #[cfg(not(windows))]
    Default::default()
}

#[cfg(windows)]
pub fn listen(remote_id: &str) -> Result<Monitor, String> {
    let remote = rcharness_core::model::remotes()
        .iter()
        .find(|r| r.id == remote_id)
        .ok_or("未知遥控器型号")?;
    let family = decode::Family::for_id(remote_id).ok_or("此型号尚未适配 Windows 输入")?;
    let (send, events) = std::sync::mpsc::channel();
    let readers = Readers::default();
    let worker = raw::Worker::start(remote, family, send, readers.clone())?;
    Ok(Monitor {
        events,
        readers,
        _worker: worker,
    })
}

#[cfg(not(windows))]
pub fn listen(_: &str) -> Result<Monitor, String> {
    Err("遥控器输入仅在 Windows 上可用".into())
}
