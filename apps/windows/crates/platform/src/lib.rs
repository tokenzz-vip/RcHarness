//! Windows device, desktop, and audio adapters.
pub mod desktop;
pub mod feedback;
mod foreground;
pub use foreground::ForegroundMonitor;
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
pub use native::{
    activate, foreground_app, open_app, running, set_startup, single_instance, startup,
};
#[cfg(windows)]
pub use tray::Tray;

pub fn foreground() -> Option<String> {
    foreground_app().map(|(_, name)| name)
}

/// Windows display language, independent of the region used for number formats.
#[cfg(windows)]
pub fn system_language() -> String {
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    use windows::core::PWSTR;
    let mut count = 0;
    let mut length = 0;
    unsafe {
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length).is_err()
            || length == 0
        {
            return String::new();
        }
        let mut names = vec![0u16; length as usize];
        if GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(PWSTR(names.as_mut_ptr())),
            &mut length,
        )
        .is_err()
        {
            return String::new();
        }
        String::from_utf16_lossy(names.split(|&ch| ch == 0).next().unwrap_or_default())
    }
}

#[cfg(not(windows))]
pub fn system_language() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

/// The second-launch lookup recognizes both window titles.
pub const DISPLAY_NAME: &str = "逍遥控";

pub fn display_name() -> &'static str {
    rcharness_core::language::tr(DISPLAY_NAME, "RcHarness")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    About,
    CheckUpdates,
    Settings,
    Feedback,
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

#[derive(Clone, Copy, Default)]
pub struct TrayControls {
    pub mapping: bool,
    pub mouse: bool,
    pub guide: bool,
    pub editing: bool,
    pub checking_updates: bool,
}

impl TrayControls {
    // Validate when the menu opens and again when the UI receives the command.
    pub fn allows(self, action: TrayAction) -> bool {
        use TrayAction::*;
        match action {
            Settings | Feedback | Guide | Reset => !self.guide && !self.editing,
            CheckUpdates => !self.checking_updates,
            Mapping => !self.guide,
            Mouse | Overview => !self.guide && self.mapping,
            _ => true,
        }
    }
}

#[cfg(not(windows))]
mod preview {
    use rcharness_core::language::tr;
    pub fn single_instance() -> Result<(), String> {
        Ok(())
    }
    pub fn foreground_app() -> Option<(u32, String)> {
        None
    }
    pub fn running() -> Vec<String> {
        Vec::new()
    }
    pub fn open_app(exe: &str) -> Result<(), String> {
        activate(exe)
    }
    pub fn activate(_: &str) -> Result<(), String> {
        Err(tr("需要 Windows 桌面", "Windows desktop required").into())
    }
    pub fn startup() -> bool {
        false
    }
    pub fn set_startup(_: bool) -> Result<(), String> {
        Err(tr("需要 Windows 桌面", "Windows desktop required").into())
    }
    pub struct Tray;
    impl Tray {
        pub fn start() -> Result<Self, String> {
            Err(tr("系统托盘需要 Windows", "System tray requires Windows").into())
        }
        pub fn update(&self, _: &str, _: super::TrayControls, _: bool, _: bool) {}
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
