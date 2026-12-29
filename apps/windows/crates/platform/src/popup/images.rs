//! Win32 can decode a PNG icon resource directly. Keep only the current
//! switcher's visible icons and release owned handles when it closes.
use super::visible_apps;
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::HDC,
    UI::WindowsAndMessaging::*,
};

struct Icon(HICON);

impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

impl Icon {
    fn png(bytes: &[u8], w: i32, h: i32) -> Option<Self> {
        if w <= 0 || h <= 0 {
            return None;
        }
        unsafe {
            CreateIconFromResourceEx(bytes, true, 0x30000, w, h, LR_DEFAULTCOLOR)
                .ok()
                .map(Self)
        }
    }
    fn window(hwnd: HWND) -> Option<Self> {
        // Query class metadata without sending messages to another application.
        for field in [GCLP_HICON, GCLP_HICONSM] {
            #[cfg(target_pointer_width = "64")]
            let handle = unsafe { GetClassLongPtrW(hwnd, field) };
            #[cfg(target_pointer_width = "32")]
            let handle = unsafe { GetClassLongW(hwnd, field) as usize };
            if handle != 0
                && let Ok(icon) = unsafe { CopyIcon(HICON(handle as *mut _)) }
            {
                return Some(Self(icon));
            }
        }
        None
    }
    fn draw(&self, dc: HDC, area: RECT) {
        unsafe {
            let _ = DrawIconEx(
                dc,
                area.left,
                area.top,
                self.0,
                area.right - area.left,
                area.bottom - area.top,
                0,
                None,
                DI_NORMAL,
            );
        }
    }
}

fn badge(exe: &str) -> Option<&'static [u8]> {
    macro_rules! app {
        ($name:literal) => {
            include_bytes!(concat!("../../../../assets/icons/", $name, ".png"))
        };
    }
    Some(match exe.to_ascii_lowercase().as_str() {
        "chatgpt.exe" => app!("chatgpt"),
        "claude.exe" => app!("claude"),
        "cursor.exe" => app!("cursor"),
        "deepseek.exe" => app!("deepseek"),
        "workbuddy.exe" => app!("workbuddy"),
        "opencode.exe" => app!("opencode"),
        _ => return None,
    })
}

pub(super) struct AppIcons {
    pub(super) start: usize,
    size: i32,
    icons: Vec<(String, Option<Icon>)>,
}

impl AppIcons {
    pub(super) fn load(
        apps: &[(String, String)],
        selected: usize,
        width: i32,
        dpi: i32,
        previous: Option<&std::rc::Rc<Self>>,
    ) -> std::rc::Rc<Self> {
        let available = width - 48 * dpi / 96;
        let range = visible_apps(
            apps.len(),
            selected,
            (available * 96 / (132 * dpi)).clamp(1, 6) as usize,
        );
        let start = range.start;
        let visible = &apps[range];
        let size = 76 * dpi / 96;
        if let Some(old) = previous
            && old.start == start
            && old.size == size
            && old
                .icons
                .iter()
                .map(|(name, _)| name)
                .eq(visible.iter().map(|(name, _)| name))
        {
            return old.clone();
        }
        let mut windows = None;
        let icons = visible
            .iter()
            .map(|(exe, _)| {
                let icon = badge(exe)
                    .and_then(|png| Icon::png(png, size, size))
                    .or_else(|| {
                        windows
                            .get_or_insert_with(crate::native::windows)
                            .iter()
                            .find(|(name, _)| name.eq_ignore_ascii_case(exe))
                            .and_then(|(_, hwnd)| Icon::window(*hwnd))
                    })
                    .or_else(|| unsafe {
                        CopyIcon(LoadIconW(None, IDI_APPLICATION).ok()?)
                            .ok()
                            .map(Icon)
                    });
                (exe.clone(), icon)
            })
            .collect();
        std::rc::Rc::new(Self { start, size, icons })
    }
    pub(super) fn len(&self) -> usize {
        self.icons.len()
    }
    pub(super) fn draw(&self, index: usize, dc: HDC, area: RECT) {
        if let Some(icon) = &self.icons[index].1 {
            icon.draw(dc, area);
        }
    }
}

fn remote_png(artwork: &str) -> Option<&'static [u8]> {
    macro_rules! remote {
        ($file:literal) => {
            include_bytes!(concat!("../../../../../../assets/remotes/", $file))
        };
    }
    Some(match artwork {
        "controller-dashboard-xiaomi-rc001.png" => remote!("controller-dashboard-xiaomi-rc001.png"),
        "controller-dashboard-xiaomi-remote.png" => {
            remote!("controller-dashboard-xiaomi-remote.png")
        }
        "controller-dashboard-google-g9n9n.png" => remote!("controller-dashboard-google-g9n9n.png"),
        "controller-dashboard-g10s-pro-bt.png" => remote!("controller-dashboard-g10s-pro-bt.png"),
        _ => return None,
    })
}

pub(super) fn remote(dc: HDC, artwork: &str, center: i32, top: i32, height: i32) -> (i32, i32) {
    let Some(data) = remote_png(artwork) else {
        return (center, center);
    };
    // PNG IHDR dimensions are big endian and come from the embedded artwork.
    let dimension = |i: usize| i32::from_be_bytes(data[i..i + 4].try_into().unwrap());
    let width = height * dimension(16) / dimension(20);
    let left = center - width / 2;
    if let Some(icon) = Icon::png(data, width, height) {
        icon.draw(
            dc,
            RECT {
                left,
                top,
                right: left + width,
                bottom: top + height,
            },
        );
    }
    (left, left + width)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn png_resources_decode_without_creating_a_window() {
        for remote in rcharness_core::model::remotes() {
            let png = remote_png(&remote.artwork).unwrap();
            assert!(Icon::png(png, 82, 318).is_some());
        }
        let settings = rcharness_core::model::Settings::default();
        for app in settings.apps {
            assert!(Icon::png(badge(&app.exe).unwrap(), 76, 76).is_some());
        }
    }
}
