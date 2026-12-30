//! Windows device, desktop, and audio adapters.
pub mod desktop;
pub mod feedback;
pub mod input;
pub mod keyboard_layout;
#[cfg(windows)]
mod native;
mod popup;
#[cfg(windows)]
pub use popup::Popup;
pub use popup::{PopupAction, PopupBody, PopupContent};
pub mod program;
#[cfg(windows)]
mod tray;
pub mod voice;
#[cfg(windows)]
pub use native::{activate, foreground, open_app, running, set_startup, single_instance, startup};
#[cfg(windows)]
pub use tray::Tray;

/// Visible title shared by the dashboard, tray and second-launch window lookup.
pub const DISPLAY_NAME: &str = "逍遥控";

#[derive(Clone, Copy, Debug)]
pub enum TrayAction {
    Show,
    Guide,
    Reset,
    Repository,
    Website,
    Mapping,
    Mouse,
    Overview,
    Suspend,
    Resume,
    Exit,
}

#[cfg(not(windows))]
mod preview {
    pub fn single_instance() -> Result<(), String> {
        Ok(())
    }
    pub fn foreground() -> Option<String> {
        None
    }
    pub fn running() -> Vec<String> {
        Vec::new()
    }
    pub fn open_app(exe: &str) -> Result<(), String> {
        activate(exe)
    }
    pub fn activate(_: &str) -> Result<(), String> {
        Err("需要 Windows 桌面".into())
    }
    pub fn startup() -> bool {
        false
    }
    pub fn set_startup(_: bool) -> Result<(), String> {
        Err("需要 Windows 桌面".into())
    }
    pub struct Tray;
    impl Tray {
        pub fn start() -> Result<Self, String> {
            Err("系统托盘需要 Windows".into())
        }
        pub fn update(&self, _: &str, _: bool, _: bool, _: bool, _: bool, _: bool) {}
        pub fn poll(&self) -> Option<super::TrayAction> {
            None
        }
    }
    #[derive(Default)]
    pub struct Popup;
    impl Popup {
        pub fn show(&mut self, _: &super::PopupContent) {}
        pub fn set_dark(&mut self, _: bool) {}
        pub fn hide(&mut self) {}
        pub fn poll(&self) -> Option<super::PopupAction> {
            None
        }
    }
}
#[cfg(not(windows))]
pub use preview::*;
pub mod updates;

#[cfg(windows)]
pub fn local_day() -> u32 {
    let date = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    rcharness_core::statistics::ordinal(date.wYear, date.wMonth, date.wDay)
}
#[cfg(not(windows))]
pub fn local_day() -> u32 {
    0
}
