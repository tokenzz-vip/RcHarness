//! G9N9N Consumer Control report 1. A matching ATVV notification can wake
//! a state query when Windows omits WM_INPUT. It never identifies a key.
use rcharness_core::model::Remote;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Devices::HumanInterfaceDevice::{HIDD_ATTRIBUTES, HidD_GetAttributes, HidD_GetInputReport},
        Foundation::{GENERIC_READ, HANDLE, LPARAM, WPARAM},
        Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        },
        UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP},
    },
    core::{Owned, PCWSTR},
};

pub(super) const SAMPLE_READY: u32 = WM_APP + 2;
pub(super) const STALE: Duration = Duration::from_millis(420);

type Report = [u8; 3];

/// Normalize the indexed layouts documented in Remote Buddy's g9n9n-buttons.md.
/// Windows supplies the ID separately from the 1, 2 or 8 payload bytes. Never
/// guess whether a lone 1 is a report ID or the power button. The device's
/// own descriptor translates the resulting slots to Consumer usages.
pub(super) fn indexed(report: &[u8]) -> Option<Report> {
    let [1, payload @ ..] = report else {
        return None;
    };
    let (a, b) = match payload {
        [a] | [a, 0, 0, 0, 0, 0, 0, 0] => (*a, 0),
        [a, b] => (*a, *b),
        _ => return None,
    };
    (a <= 17 && b <= 17).then_some([1, a, b])
}

struct Reader {
    address: u64,
    wake: SyncSender<()>,
    samples: Receiver<Option<Report>>,
}

#[derive(Clone, Default)]
pub(crate) struct Readers(Arc<Mutex<HashMap<usize, Reader>>>);

impl Readers {
    pub(super) fn attach(
        &self,
        id: usize,
        thread_id: u32,
        remote: &'static Remote,
        address: u64,
        path: Vec<u16>,
    ) {
        let (wake, requests) = mpsc::sync_channel(1);
        let (send, samples) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("chromecast-hid".into())
            .spawn(move || {
                // The synchronous control transfer must not block the input or audio threads.
                // Removal drops both channels, including any results from a reused handle.
                while requests.recv().is_ok() {
                    let Some(handle) = open(remote, &path) else {
                        continue;
                    };
                    let began = Instant::now();
                    track_press(
                        |held| {
                            let start = Instant::now();
                            let report = sample(*handle);
                            // Do not re-press a key after the listener has cancelled a stalled read.
                            if held && start.elapsed() >= STALE {
                                None
                            } else {
                                report
                            }
                        },
                        || {
                            // Recheck a held button in case its release notification was lost.
                            began.elapsed() < Duration::from_secs(15)
                                && !matches!(
                                    requests.recv_timeout(Duration::from_millis(4)),
                                    Err(mpsc::RecvTimeoutError::Disconnected)
                                )
                        },
                        |report| {
                            send.send(report).is_ok()
                                && unsafe {
                                    PostThreadMessageW(
                                        thread_id,
                                        SAMPLE_READY,
                                        WPARAM(id),
                                        LPARAM(0),
                                    )
                                    .is_ok()
                                }
                        },
                    );
                }
            });
        if worker.is_ok()
            && let Ok(mut readers) = self.0.lock()
        {
            readers.insert(
                id,
                Reader {
                    address,
                    wake,
                    samples,
                },
            );
        }
    }

    pub(crate) fn wake(&self, address: u64) {
        if let Ok(readers) = self.0.lock() {
            for reader in readers.values().filter(|r| r.address == address) {
                let _ = reader.wake.try_send(());
            }
        }
    }

    pub(super) fn take(&self, id: usize) -> Option<Option<Report>> {
        self.0.lock().ok()?.get(&id)?.samples.try_recv().ok()
    }

    pub(super) fn remove(&self, id: usize) {
        if let Ok(mut readers) = self.0.lock() {
            readers.remove(&id);
        }
    }
}

fn open(remote: &Remote, path: &[u16]) -> Option<Owned<HANDLE>> {
    // The path comes from the already verified Bluetooth HID interface.
    unsafe {
        let file = Owned::new(
            CreateFileW(
                PCWSTR(path.as_ptr()),
                GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .ok()?,
        );
        let mut attrs = HIDD_ATTRIBUTES {
            Size: size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        (HidD_GetAttributes(*file, &mut attrs) != 0
            && attrs.VendorID == remote.vendor_id
            && attrs.ProductID == remote.product_id)
            .then_some(file)
    }
}

fn sample(handle: HANDLE) -> Option<Report> {
    // HidD_GetInputReport has no byte count. Leave a nonzero sentinel in
    // the padding so a normal three-byte reply cannot enable this path.
    let mut bytes = [0xff; 9];
    bytes[0] = 1;
    if unsafe { HidD_GetInputReport(handle, bytes.as_mut_ptr().cast(), bytes.len() as u32) } == 0 {
        return None;
    }
    indexed(&bytes)
}

fn track_press(
    mut read: impl FnMut(bool) -> Option<Report>,
    mut wait: impl FnMut() -> bool,
    mut send: impl FnMut(Option<Report>) -> bool,
) {
    let mut held = false;
    loop {
        let report = read(held);
        let pressed = !matches!(report, None | Some([1, 0, 0]));
        if !held && !pressed {
            break;
        }
        // Repeated samples refresh the watchdog. Buttons deduplicates the edges.
        if !send(report) || !pressed {
            break;
        }
        held = true;
        if !wait() {
            send(None);
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: Report = [1, 7, 0];
    const UP: Report = [1, 3, 0];
    const RELEASED: Report = [1, 0, 0];

    #[test]
    fn report_one_keeps_its_id_across_payload_widths() {
        for code in [0, 1, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15, 17] {
            let expected = Some([1, code, 0]);
            assert_eq!(indexed(&[1, code]), expected);
            assert_eq!(indexed(&[1, code, 0]), expected);
            assert_eq!(indexed(&[1, code, 0, 0, 0, 0, 0, 0, 0]), expected);
        }
        assert_eq!(indexed(&[1, 7, 3]), Some([1, 7, 3]));
        assert_eq!(indexed(&[1, 0, 7]), Some([1, 0, 7]));
    }

    #[test]
    fn unknown_slots_other_ids_and_partial_writes_are_not_releases() {
        for invalid in [18, 255] {
            assert_eq!(indexed(&[1, invalid]), None);
            assert_eq!(indexed(&[1, 7, invalid]), None);
        }
        assert_eq!(indexed(&[1]), None);
        assert_eq!(indexed(&[0, 2]), None);
        assert_eq!(indexed(&[2, 0x41, 0]), None);
        assert_eq!(indexed(&[1, 0, 0, 0, 0, 0, 0, 0]), None);
        assert_eq!(indexed(&[2, 7, 0, 0, 0, 0, 0, 0, 0]), None);
        assert_eq!(indexed(&[1, 7, 0, 0, 0, 0, 0, 0, 0xff]), None);
        assert_eq!(indexed(&[1, 7, 3, 0, 0, 0, 0, 0, 0]), None);
        assert_eq!(indexed(&[1, 7, 0, 1, 0, 0, 0, 0, 0]), None);
    }

    fn replay(samples: &[Option<Report>]) -> Vec<Option<Report>> {
        let mut values = samples.iter().copied();
        let mut output = vec![];
        let mut remaining = samples.len();
        track_press(
            |_| values.next().unwrap(),
            || {
                remaining -= 1;
                remaining > 0
            },
            |report| {
                output.push(report);
                true
            },
        );
        output
    }

    #[test]
    fn repeated_samples_keep_the_original_press_until_release() {
        let mut hold = vec![Some(OK); 8];
        hold.push(Some(RELEASED));
        assert_eq!(replay(&hold), hold);
        assert_eq!(
            replay(&[Some(OK), Some(UP), Some(RELEASED)]),
            [Some(OK), Some(UP), Some(RELEASED)]
        );
    }

    #[test]
    fn idle_voice_stops_do_nothing_and_failed_or_timed_out_holds_cancel() {
        assert!(replay(&[None]).is_empty());
        assert!(replay(&[Some(RELEASED), Some(OK)]).is_empty());
        assert_eq!(replay(&[Some(OK), None]), [Some(OK), None]);
        assert_eq!(replay(&[Some(OK), Some(OK)]), [Some(OK), Some(OK), None]);
    }

    #[test]
    fn wake_requires_the_same_bluetooth_device_and_removal_discards_late_samples() {
        let readers = Readers::default();
        let (wake, requests) = mpsc::sync_channel(1);
        let (send, samples) = mpsc::channel();
        readers.0.lock().unwrap().insert(
            1,
            Reader {
                address: 123,
                wake,
                samples,
            },
        );
        readers.wake(124);
        assert!(requests.try_recv().is_err());
        readers.wake(123);
        assert!(requests.try_recv().is_ok());
        send.send(Some(OK)).unwrap();
        assert_eq!(readers.take(1), Some(Some(OK)));
        send.send(Some(RELEASED)).unwrap();
        readers.remove(1);
        assert_eq!(readers.take(1), None);
        assert!(send.send(Some(OK)).is_err());
    }
}
