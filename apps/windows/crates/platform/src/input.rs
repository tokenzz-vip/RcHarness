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

/// Only keyboard packets from a verified remote carry a native Windows key.
/// HID usages alone don't establish that Windows also delivered a keystroke.
#[derive(Clone, Copy, Debug)]
pub struct NativeKey(pub(super) u16);

impl NativeKey {
    pub fn matches(self, action: &rcharness_core::model::Action) -> bool {
        use rcharness_core::model::Action;
        let token = match action {
            Action::Shortcut(keys) => keys.as_str(),
            Action::VolumeUp => "VolumeUp",
            Action::VolumeDown => "VolumeDown",
            Action::Mute => "Mute",
            Action::PlayPause => "PlayPause",
            _ => return false,
        };
        super::desktop::key_code(token) == Some(self.0)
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
        native: Option<NativeKey>,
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

    /// A tap fires after physical release. Filter repeats during the press
    /// without synthesizing an F5 release or touching the system key state.
    pub fn filter_voice_tap_repeats(&self) {
        #[cfg(windows)]
        self.readers.xiaomi_f5.filter_repeats();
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

#[cfg(test)]
mod tests {
    use super::*;
    use rcharness_core::{
        engine::{Effect, Engine},
        model::{Action, Binding, Settings, remotes},
    };

    #[test]
    fn only_skip_identical_native_single_keys_and_keep_custom_shortcuts() {
        for remote in remotes() {
            let mut s = Settings {
                selected_remote: remote.id.clone(),
                ..Settings::default()
            };
            for (key, vk) in [
                ("dpadLeft", 0x25),
                ("dpadUp", 0x26),
                ("dpadRight", 0x27),
                ("dpadDown", 0x28),
                ("buttonA", 13),
                ("rightShoulder", 0xaf),
                ("leftShoulder", 0xae),
                ("pageUp", 0x21),
                ("pageDown", 0x22),
                ("delete", 8),
            ] {
                if !remote.supports(key) {
                    continue;
                }
                let native = NativeKey(vk);
                let mut engine = Engine::default();
                assert!(native.matches(&s.effective_binding(key).single));
                assert!(
                    engine
                        .handle_with_native(&mut s, 0, key, Input::Down, |a| native.matches(a))
                        .is_empty()
                );
                assert!(engine.handle(&mut s, 20, key, Input::Up).is_empty());
                assert!(engine.advance(&mut s, 1000).is_empty());
                s.profile_mut().bindings.insert(
                    key.into(),
                    Binding {
                        single: Action::Shortcut("Ctrl+Down".into()),
                        ..Default::default()
                    },
                );
                assert_eq!(
                    engine
                        .handle_with_native(&mut s, 1100, key, Input::Down, |a| native.matches(a)),
                    [Effect::Shortcut("Ctrl+Down".into(), true)]
                );
                assert_eq!(
                    engine.handle(&mut s, 1110, key, Input::Cancel),
                    [Effect::Shortcut("Ctrl+Down".into(), false)]
                );
            }
        }
        assert!(!NativeKey(13).matches(&Action::Shortcut("NumEnter".into())));
        assert!(NativeKey(13).matches(&Action::Shortcut("Return".into())));
    }
}
