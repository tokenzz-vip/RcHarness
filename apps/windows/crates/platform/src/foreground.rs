//! The UI thread pumps Win32 messages. An out-of-context callback on that
//! thread only invalidates the snapshot. The caller also polls as a fallback.
use std::cell::Cell;

#[cfg(windows)]
use windows::{Win32::UI::Accessibility::HWINEVENTHOOK, core::Owned};

thread_local! {
    static CHANGED: Cell<bool> = const { Cell::new(false) };
}

pub struct ForegroundMonitor {
    #[cfg(windows)]
    _hook: Owned<HWINEVENTHOOK>,
}

impl Default for ForegroundMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl ForegroundMonitor {
    pub fn new() -> Self {
        Self {
            #[cfg(all(windows, not(test)))]
            _hook: subscribe(),
            #[cfg(all(windows, test))]
            _hook: Owned::default(),
        }
    }

    pub fn changed(&self) -> bool {
        CHANGED.replace(false)
    }
}

#[cfg(all(windows, not(test)))]
fn subscribe() -> Owned<HWINEVENTHOOK> {
    use windows::Win32::{
        Foundation::HWND,
        UI::{
            Accessibility::SetWinEventHook,
            WindowsAndMessaging::{EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT},
        },
    };

    unsafe extern "system" fn notify(
        _: HWINEVENTHOOK,
        _: u32,
        _: HWND,
        _: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        CHANGED.set(true);
    }

    // Owned calls UnhookWinEvent on this thread and skips invalid handles
    // when the OS refuses the hook. Neither the callback nor the hook owns UI data.
    unsafe {
        Owned::new(SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(notify),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreground_notifications_request_one_fresh_snapshot() {
        let monitor = ForegroundMonitor::new();
        assert!(!monitor.changed());
        CHANGED.set(true);
        CHANGED.set(true);
        assert!(monitor.changed());
        assert!(!monitor.changed());
    }
}
