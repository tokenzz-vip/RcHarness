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
pub(crate) use google::Readers;

#[derive(Debug)]
pub enum Event {
    Connected,
    Disconnected,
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
