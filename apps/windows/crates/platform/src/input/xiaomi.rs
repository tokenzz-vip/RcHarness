//! A Xiaomi voice press can also hold the system F5 key. After Raw Input has
//! identified the device and the UI accepted the press, filter typematic F5.
//! Never eat the break that ends the physical hold.
use std::{
    cell::{Cell, RefCell},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};
use windows::Win32::UI::{
    Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F5},
    WindowsAndMessaging::*,
};

const IDLE: u8 = 0;
const HELD: u8 = 1;
const FILTERING: u8 = 2;

#[derive(Clone, Default)]
pub(super) struct VoiceKey(Arc<AtomicU8>);

impl VoiceKey {
    pub(super) fn arm(&self) -> bool {
        self.arm_with(|| unsafe { GetAsyncKeyState(VK_F5.0.into()) < 0 })
    }

    fn arm_with(&self, native_down: impl FnOnce() -> bool) -> bool {
        // Raw Input owns the physical hold. A transiently clear system key
        // state only means we can skip the synthetic break, not the filter.
        self.filter_repeats() && native_down() && self.0.load(Ordering::Acquire) == FILTERING
    }

    pub(super) fn filter_repeats(&self) -> bool {
        self.0
            .compare_exchange(HELD, FILTERING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub(super) fn disarm(&self) {
        self.0.store(IDLE, Ordering::Release);
    }
}

thread_local! {
    static VOICE: RefCell<Option<VoiceKey>> = const { RefCell::new(None) };
    // A lost break must not suppress a later, unrelated press. Windows starts
    // repeating within a second and subsequent makes arrive much faster.
    static LAST_MAKE: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn repeat(last: &Cell<Option<Instant>>, event: &KBDLLHOOKSTRUCT, now: Instant) -> bool {
    if event.vkCode != u32::from(VK_F5.0)
        || event.scanCode != 0x3f
        || event.flags.contains(LLKHF_INJECTED)
    {
        return false;
    }
    if event.flags.contains(LLKHF_UP)
        || !last
            .get()
            .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(2))
    {
        last.set(None);
        return false;
    }
    last.set(Some(now));
    true
}

fn suppress(event: &KBDLLHOOKSTRUCT) -> bool {
    event.vkCode == u32::from(VK_F5.0)
        && VOICE.with_borrow(|key| {
            key.as_ref()
                .is_some_and(|k| k.0.load(Ordering::Acquire) == FILTERING)
        })
        && LAST_MAKE.with(|last| repeat(last, event, Instant::now()))
}

#[cfg(not(test))]
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};

#[cfg(not(test))]
unsafe extern "system" fn filter(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // Windows owns this record for the duration of the callback. No
        // device handle is available here. The raw worker scopes the hook.
        let event = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if suppress(event) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

pub(super) struct RepeatFilter {
    pub(super) owner: usize,
    handle: HHOOK,
}

impl RepeatFilter {
    pub(super) fn install(owner: usize, key: &VoiceKey) -> windows::core::Result<Self> {
        // Prepare on the raw input thread before publishing the button.
        // Pass everything through until the UI accepts this dictation start.
        #[cfg(not(test))]
        let handle = unsafe {
            use windows::Win32::System::LibraryLoader::GetModuleHandleW;
            SetWindowsHookExW(
                WH_KEYBOARD_LL,
                Some(filter),
                Some(GetModuleHandleW(None)?.into()),
                0,
            )?
        };
        #[cfg(test)]
        let handle = HHOOK::default();
        VOICE.set(Some(key.clone()));
        LAST_MAKE.set(Some(Instant::now()));
        key.0.store(HELD, Ordering::Release);
        Ok(Self { owner, handle })
    }
}

impl Drop for RepeatFilter {
    fn drop(&mut self) {
        if let Some(key) = VOICE.take() {
            key.disarm();
        }
        LAST_MAKE.set(None);
        if !self.handle.is_invalid() {
            let _ = unsafe { UnhookWindowsHookEx(self.handle) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_requires_both_a_physical_hold_and_an_accepted_mapping() {
        let f5 = KBDLLHOOKSTRUCT {
            vkCode: VK_F5.0.into(),
            scanCode: 0x3f,
            ..Default::default()
        };
        let key = VoiceKey::default();
        assert!(!suppress(&f5));
        let filter = RepeatFilter::install(11, &key).unwrap();
        assert_eq!(key.0.load(Ordering::Acquire), HELD);
        assert!(!suppress(&f5));
        assert!(key.arm_with(|| true));
        assert!(suppress(&f5));
        key.disarm();
        assert!(!suppress(&f5));
        drop(filter);
        assert!(!suppress(&f5));
    }

    #[test]
    fn host_tap_filters_only_until_native_release_or_cancellation_without_a_synthetic_break() {
        let key = VoiceKey::default();
        let f5 = KBDLLHOOKSTRUCT {
            vkCode: VK_F5.0.into(),
            scanCode: 0x3f,
            ..Default::default()
        };
        assert!(!key.filter_repeats());
        for cancelled in [true, false] {
            let filter = RepeatFilter::install(11, &key).unwrap();
            assert!(key.filter_repeats());
            assert!(suppress(&f5));
            assert!(!key.arm_with(|| panic!("tap needs no F5 release")));
            if cancelled {
                key.disarm();
                assert!(!suppress(&f5));
            }
            assert!(!suppress(&KBDLLHOOKSTRUCT {
                flags: LLKHF_UP,
                ..f5
            }));
            drop(filter);
            assert!(!suppress(&f5));
            assert!(!key.filter_repeats());
        }
    }

    #[test]
    fn a_clear_initial_f5_state_does_not_let_the_first_repeat_interrupt_right_ctrl() {
        let key = VoiceKey::default();
        assert!(!key.arm_with(|| panic!("no verified F5 press")));
        let filter = RepeatFilter::install(11, &key).unwrap();
        assert!(!key.arm_with(|| false));
        let f5 = KBDLLHOOKSTRUCT {
            vkCode: VK_F5.0.into(),
            scanCode: 0x3f,
            ..Default::default()
        };
        assert!(suppress(&f5));
        drop(filter);
        assert!(!suppress(&f5));
        let filter = RepeatFilter::install(11, &key).unwrap();
        assert!(!key.arm_with(|| {
            drop(filter);
            true
        }));
        assert!(!suppress(&f5));
    }

    #[test]
    fn only_physical_f5_repeats_inside_the_hold_are_filtered() {
        let start = Instant::now();
        let last = Cell::new(Some(start));
        let f5 = KBDLLHOOKSTRUCT {
            vkCode: VK_F5.0.into(),
            scanCode: 0x3f,
            ..Default::default()
        };
        let at = |ms| start + Duration::from_millis(ms);
        for event in [
            KBDLLHOOKSTRUCT { vkCode: 0xa3, ..f5 },
            KBDLLHOOKSTRUCT { scanCode: 0, ..f5 },
            KBDLLHOOKSTRUCT {
                flags: LLKHF_INJECTED,
                ..f5
            },
            KBDLLHOOKSTRUCT {
                flags: LLKHF_INJECTED | LLKHF_UP,
                ..f5
            },
        ] {
            assert!(!repeat(&last, &event, at(10)));
        }
        for ms in (500..7600).step_by(33) {
            assert!(repeat(&last, &f5, at(ms)));
        }
        let up = KBDLLHOOKSTRUCT {
            flags: LLKHF_UP,
            ..f5
        };
        assert!(!repeat(&last, &up, at(7600)));
        assert!(!repeat(&last, &f5, at(7620)));
        last.set(Some(start));
        assert!(!repeat(&last, &f5, at(3000)));
        assert!(!repeat(&last, &f5, at(3033)));
    }
}
