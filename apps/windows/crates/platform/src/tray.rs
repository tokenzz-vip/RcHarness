//! The GPUI thread already pumps Win32 messages. Keep menu callbacks tiny and
//! defer changes to the dashboard until after the native popup has returned.
use super::{TrayAction, display_name};
use rcharness_core::language::{english, tr};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{GetBitmapBits, SetBitmapBits},
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        },
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, Owned, w},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Status {
    connected: bool,
    voice_ready: bool,
    mapping: bool,
    mouse: bool,
    dark: bool,
    english: bool,
}

impl Status {
    fn description(self) -> String {
        let connection = if self.connected {
            tr("遥控器已连接", "Remote connected")
        } else {
            tr("遥控器未连接", "Remote disconnected")
        };
        let voice = if self.voice_ready {
            tr(" · 语音已就绪", " · Voice ready")
        } else {
            ""
        };
        let mode = if self.mouse {
            tr("鼠标模式", "Mouse mode")
        } else if self.mapping {
            tr("映射模式", "Mapping mode")
        } else {
            tr("原生模式", "Native mode")
        };
        format!("{} · {connection}{voice} · {mode}", display_name())
    }
}

fn dark_taskbar() -> bool {
    let mut light = 0u32;
    let mut len = size_of_val(&light) as u32;
    unsafe {
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut len),
        );
    }
    light == 0
}

fn png(bytes: &[u8]) -> Option<Owned<HICON>> {
    unsafe {
        let icon = CreateIconFromResourceEx(bytes, true, 0x30000, 32, 32, LR_DEFAULTCOLOR).ok()?;
        Some(Owned::new(icon))
    }
}

// Match MenuBarIcon.make's template rendering on a dark taskbar. Keep
// the shared mark's exact alpha coverage, replacing only its tint.
fn white_mark(icon: HICON) -> Option<Owned<HICON>> {
    let mut info = ICONINFO::default();
    let mut pixels = [[0u8; 4]; 32 * 32];
    let size = size_of_val(&pixels) as i32;
    unsafe {
        GetIconInfo(icon, &mut info).ok()?;
        // GetIconInfo gives the caller both bitmaps. CreateIconIndirect
        // makes its own copies before these two handles are released.
        let _color = Owned::new(info.hbmColor);
        let _mask = Owned::new(info.hbmMask);
        if GetBitmapBits(info.hbmColor, size, pixels.as_mut_ptr().cast()) != size {
            return None;
        }
        for pixel in &mut pixels {
            *pixel = [pixel[3]; 4]; // Premultiplied BGRA.
        }
        if SetBitmapBits(info.hbmColor, size as u32, pixels.as_ptr().cast()) != size {
            return None;
        }
        Some(Owned::new(CreateIconIndirect(&info).ok()?))
    }
}

#[derive(Default)]
struct MenuState {
    model: String,
    mapping: bool,
    mouse: bool,
    guide: bool,
}

thread_local! {
    static STATE: RefCell<MenuState> = RefCell::default();
    static COMMANDS:RefCell<VecDeque<TrayAction>> = const { RefCell::new(VecDeque::new()) };
    static DARK: Cell<bool> = Cell::new(dark_taskbar());
}
const TRAY_MESSAGE: u32 = WM_APP + 1;
fn menu(hwnd: HWND) -> Option<TrayAction> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        STATE.with_borrow(|state| {
            let title = format!("{} · {}", display_name(), state.model);
            let items = [
                (0, title.as_str(), MF_GRAYED),
                (1, tr("打开逍遥控", "Open RcHarness"), MF_STRING),
                (6, tr("设置向导", "Setup wizard"), MF_STRING),
                (0, "", MF_SEPARATOR),
                (
                    2,
                    if state.mapping {
                        tr("模式：映射", "Mode: Mapping")
                    } else {
                        tr("模式：原生", "Mode: Native")
                    },
                    MF_STRING,
                ),
                (
                    5,
                    tr("鼠标模式", "Mouse mode"),
                    if state.mouse { MF_CHECKED } else { MF_STRING },
                ),
                (3, tr("查看快捷键", "Show shortcuts"), MF_STRING),
                (
                    7,
                    tr("恢复编辑中方案的默认映射", "Reset selected profile"),
                    MF_STRING,
                ),
                (0, "", MF_SEPARATOR),
                (8, "GitHub", MF_STRING),
                (9, tr("官网", "Website"), MF_STRING),
                (0, "", MF_SEPARATOR),
                (4, tr("退出逍遥控", "Quit RcHarness"), MF_STRING),
            ];
            for (id, label, mut flags) in items {
                if (state.guide && matches!(id, 2 | 3 | 5 | 7))
                    || (!state.mapping && matches!(id, 3 | 5))
                {
                    flags |= MF_GRAYED;
                }
                let _ = AppendMenuW(menu, flags, id, &HSTRING::from(label));
            }
        });
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            cursor.x,
            cursor.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        match chosen.0 {
            1 => Some(TrayAction::Show),
            2 => Some(TrayAction::Mapping),
            3 => Some(TrayAction::Overview),
            5 => Some(TrayAction::Mouse),
            6 => Some(TrayAction::Guide),
            7 => Some(TrayAction::Reset),
            8 => Some(TrayAction::Repository),
            9 => Some(TrayAction::Website),
            4 => Some(TrayAction::Exit),
            _ => None,
        }
    }
}
unsafe extern "system" fn messages(hwnd: HWND, id: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if id == WM_SETTINGCHANGE || id == WM_THEMECHANGED {
        DARK.set(dark_taskbar());
    }
    if id == WM_POWERBROADCAST {
        let command = match w.0 as u32 {
            PBT_APMSUSPEND => Some(TrayAction::Suspend),
            PBT_APMRESUMEAUTOMATIC => Some(TrayAction::Resume),
            _ => None,
        };
        if let Some(action) = command {
            COMMANDS.with_borrow_mut(|q| q.push_back(action));
        }
        return LRESULT(1);
    }
    if id == TRAY_MESSAGE {
        let action = match l.0 as u32 {
            WM_LBUTTONUP => Some(TrayAction::Show),
            WM_RBUTTONUP => menu(hwnd),
            _ => None,
        };
        if let Some(action) = action {
            COMMANDS.with_borrow_mut(|queue| queue.push_back(action));
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, id, w, l) }
}
const MARK: &[u8] = include_bytes!("../../../../../assets/brand/rcharness-mark-v2.png");
const APP_ICON: &[u8] = include_bytes!("../../../../../assets/brand/rcharness-icon-v2.png");

pub struct Tray {
    info: NOTIFYICONDATAW,
    regular: Option<Owned<HICON>>,
    light: Option<Owned<HICON>>,
    mouse: Option<Owned<HICON>>,
    status: Cell<Option<Status>>,
}
impl Tray {
    pub fn start() -> Result<Self, String> {
        unsafe {
            let class = w!("Tokenzz.RcHarness.Notification");
            let module = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let wc = WNDCLASSW {
                lpfnWndProc: Some(messages),
                lpszClassName: class,
                hInstance: module.into(),
                ..Default::default()
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class,
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(module.into()),
                None,
            )
            .map_err(|e| e.to_string())?;
            let regular = png(MARK);
            let light = regular.as_deref().copied().and_then(white_mark);
            let mouse = png(APP_ICON);
            let icon = match regular.as_deref().or(mouse.as_deref()) {
                Some(icon) => *icon,
                None => LoadIconW(None, IDI_APPLICATION).map_err(|e| e.to_string())?,
            };
            let mut info = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
                uCallbackMessage: TRAY_MESSAGE,
                hIcon: if DARK.get() {
                    light.as_deref().copied().unwrap_or(icon)
                } else {
                    icon
                },
                ..Default::default()
            };
            for (dst, src) in info.szTip.iter_mut().zip(display_name().encode_utf16()) {
                *dst = src;
            }
            if !Shell_NotifyIconW(NIM_ADD, &info).as_bool() {
                let _ = DestroyWindow(hwnd);
                return Err(tr("无法添加系统托盘图标", "Could not add the tray icon").into());
            }
            Ok(Self {
                info,
                regular,
                light,
                mouse,
                status: Cell::new(None),
            })
        }
    }
    pub fn update(
        &self,
        model: &str,
        mapping: bool,
        mouse: bool,
        guide: bool,
        connected: bool,
        voice_ready: bool,
    ) {
        STATE.with_borrow_mut(|state| {
            if state.model != model {
                model.clone_into(&mut state.model);
            }
            state.mapping = mapping;
            state.mouse = mouse;
            state.guide = guide;
        });
        let status = Status {
            mapping,
            mouse,
            connected,
            voice_ready,
            dark: !mouse && DARK.get(),
            english: english(),
        };
        let previous = self.status.replace(Some(status));
        if previous == Some(status) {
            return;
        }
        let mut info = self.info;
        info.uFlags = NIF_TIP;
        info.szTip.fill(0);
        for (dst, src) in info
            .szTip
            .iter_mut()
            .zip(status.description().encode_utf16())
        {
            *dst = src;
        }
        if previous.is_none_or(|old| old.mouse != mouse || old.dark != status.dark) {
            info.uFlags |= NIF_ICON;
            let selected = if mouse {
                &self.mouse
            } else if status.dark {
                &self.light
            } else {
                &self.regular
            };
            if let Some(icon) = selected.as_deref() {
                info.hIcon = *icon;
            }
        }
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &info) };
    }
    pub fn poll(&self) -> Option<TrayAction> {
        COMMANDS.with_borrow_mut(VecDeque::pop_front)
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.info);
            let _ = DestroyWindow(self.info.hWnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_tracks_connection_voice_and_mode_independently() {
        let mut status = Status::default();
        assert_eq!(status.description(), "逍遥控 · 遥控器未连接 · 原生模式");
        status.mapping = true;
        status.connected = true;
        assert_eq!(status.description(), "逍遥控 · 遥控器已连接 · 映射模式");
        status.voice_ready = true;
        assert_eq!(
            status.description(),
            "逍遥控 · 遥控器已连接 · 语音已就绪 · 映射模式"
        );
        status.mouse = true;
        status.connected = false;
        assert_eq!(
            status.description(),
            "逍遥控 · 遥控器未连接 · 语音已就绪 · 鼠标模式"
        );
    }

    #[test]
    fn both_shared_tray_icons_decode_without_registering_a_tray() {
        let regular = png(MARK).unwrap();
        assert!(white_mark(*regular).is_some());
        assert!(png(APP_ICON).is_some());
    }
}
