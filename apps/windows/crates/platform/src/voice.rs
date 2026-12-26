//! Voice transport lives on a dedicated MTA. The dashboard only receives
//! button edges, connection status and battery level, never samples.
use std::sync::mpsc::Receiver;

#[cfg(windows)]
mod audio;
#[cfg(any(windows, test))]
mod codec;
#[cfg(windows)]
mod gatt;
#[cfg(windows)]
pub use audio::{devices, test_tone};
#[cfg(not(windows))]
pub fn devices() -> Vec<String> {
    Vec::new()
}
#[cfg(not(windows))]
pub fn test_tone(_: &str) -> Result<(), String> {
    Err("需要 Windows 音频设备".into())
}

pub enum Event {
    Status(String),
    Battery(u8),
    Button(bool),
    AudioStarted,
    Ended,
    Drained(u64),
    Cancel(String),
}
#[cfg(windows)]
enum Command {
    Open,
    Cancel,
    Finish(u64),
}

pub struct Voice {
    pub events: Receiver<Event>,
    #[cfg(windows)]
    commands: std::sync::mpsc::Sender<Command>,
}
impl Voice {
    pub fn set_capture(&self, on: bool) {
        #[cfg(windows)]
        let _ = self
            .commands
            .send(if on { Command::Open } else { Command::Cancel });
        #[cfg(not(windows))]
        let _ = on;
    }

    pub fn finish(&self, id: u64) {
        #[cfg(windows)]
        let _ = self.commands.send(Command::Finish(id));
        #[cfg(not(windows))]
        let _ = id;
    }
}

#[cfg(windows)]
pub fn connect(id: &str, device: Option<String>, gain: u8, toggle: bool) -> Option<Voice> {
    let remote = rcharness_core::model::remotes()
        .iter()
        .find(|remote| remote.id == id && remote.has_voice())?;
    let (tx, events) = std::sync::mpsc::channel();
    let (commands, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("Remote voice".into())
        .spawn(move || gatt::run(remote, device, gain, toggle, tx, rx))
        .ok()?;
    Some(Voice { events, commands })
}
#[cfg(not(windows))]
pub fn connect(_: &str, _: Option<String>, _: u8, _: bool) -> Option<Voice> {
    None
}
