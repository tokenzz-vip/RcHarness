//! On RC001 the render session can become muted about 100 ms after WeType
//! starts recording, even though both ends of VB-CABLE remain unmuted.
use super::super::RecorderProbe;
use std::{
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};
use windows::Win32::Media::Audio::{IAudioClient, ISimpleAudioVolume};

const WINDOW: Duration = Duration::from_millis(400);
const INTERVAL: Duration = Duration::from_millis(20);

pub(super) struct Watch {
    volume: ISimpleAudioVolume,
    start: Instant,
    check: Check,
}

impl Watch {
    pub(super) fn new(client: &IAudioClient) -> Option<Self> {
        // Use the service on our own stream, never endpoint volume or the
        // volume of a session found by enumerating other applications.
        let volume: ISimpleAudioVolume = unsafe { client.GetService().ok()? };
        let check = Check::arm(muted(&volume))?;
        Some(Self {
            volume,
            start: Instant::now(),
            check,
        })
    }

    pub(super) fn poll(&mut self, render_id: &str) -> bool {
        let volume = &self.volume;
        self.check.poll(
            self.start.elapsed(),
            || muted(volume),
            // Resolve the exact VB-CABLE pair and verify its sole recorder
            // off the Bluetooth thread, only if a new mute was observed.
            || RecorderProbe::start(render_id.to_owned(), true)?.request(),
            || unsafe {
                let _ = volume.SetMute(false, std::ptr::null());
            },
        )
    }
}

fn muted(volume: &ISimpleAudioVolume) -> Option<bool> {
    Some(unsafe { volume.GetMute().ok()? }.as_bool())
}

struct Check {
    next: Duration,
    pending: Option<Receiver<Option<bool>>>,
}

impl Check {
    fn arm(initial: Option<bool>) -> Option<Self> {
        (initial == Some(false)).then_some(Self {
            next: INTERVAL,
            pending: None,
        })
    }

    /// Returning false discards this watch, including any outstanding query.
    fn poll(
        &mut self,
        elapsed: Duration,
        muted: impl FnOnce() -> Option<bool>,
        verify: impl FnOnce() -> Option<Receiver<Option<bool>>>,
        restore: impl FnOnce(),
    ) -> bool {
        if elapsed >= WINDOW {
            return false;
        }
        if let Some(reply) = &self.pending {
            match reply.try_recv() {
                Err(TryRecvError::Empty) => return true,
                Ok(Some(true)) if muted() == Some(true) => restore(),
                _ => {}
            }
            return false;
        }
        if elapsed < self.next {
            return true;
        }
        self.next = elapsed + INTERVAL;
        match muted() {
            Some(false) => true,
            Some(true) => {
                self.pending = verify();
                self.pending.is_some()
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn existing_mute_and_unknown_volume_never_arm() {
        assert!(Check::arm(Some(true)).is_none());
        assert!(Check::arm(None).is_none());
    }

    #[test]
    fn only_a_new_mute_during_verified_wetype_start_is_restored_once() {
        for recorder in [Some(true), Some(false), None] {
            for still_muted in [Some(true), Some(false), None] {
                let mut check = Check::arm(Some(false)).unwrap();
                let (tx, rx) = mpsc::channel();
                let mut restored = 0;
                assert!(check.poll(
                    Duration::from_millis(33),
                    || Some(false),
                    || panic!(),
                    || panic!()
                ));
                assert!(check.poll(
                    Duration::from_millis(98),
                    || Some(true),
                    || Some(rx),
                    || panic!()
                ));
                assert!(check.poll(
                    Duration::from_millis(101),
                    || panic!(),
                    || panic!(),
                    || panic!()
                ));
                tx.send(recorder).unwrap();
                assert!(!check.poll(
                    Duration::from_millis(112),
                    || still_muted,
                    || panic!(),
                    || restored += 1
                ));
                assert_eq!(
                    restored,
                    usize::from(recorder == Some(true) && still_muted == Some(true))
                );
            }
        }
    }

    #[test]
    fn late_or_failed_verification_cannot_unmute_a_session() {
        let mut check = Check::arm(Some(false)).unwrap();
        let (tx, rx) = mpsc::channel();
        assert!(check.poll(
            Duration::from_millis(90),
            || Some(true),
            || Some(rx),
            || panic!()
        ));
        tx.send(Some(true)).unwrap();
        assert!(!check.poll(WINDOW, || panic!(), || panic!(), || panic!()));
        let mut check = Check::arm(Some(false)).unwrap();
        assert!(!check.poll(
            Duration::from_millis(90),
            || Some(true),
            || None,
            || panic!()
        ));
    }
}
