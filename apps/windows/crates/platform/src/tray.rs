//! The GPUI thread already pumps Win32 messages. Keep menu callbacks tiny and
//! defer changes to the dashboard until after the native popup has returned.
use super::TrayAction;
use std::{cell::RefCell, collections::VecDeque};
use windows::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};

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
}
const TRAY_MESSAGE: u32 = WM_APP + 1;
fn menu(hwnd: HWND) -> Option<TrayAction> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        STATE.with_borrow(|state| {
            let title = format!("RcHarness · {}\0", state.model)
                .encode_utf16()
                .collect::<Vec<_>>();
            let items = [
                (0, PCWSTR(title.as_ptr()), MF_GRAYED),
                (1, w!("打开 RcHarness"), MF_STRING),
                (6, w!("设置向导"), MF_STRING),
                (0, PCWSTR::null(), MF_SEPARATOR),
                (
                    2,
                    if state.mapping {
                        w!("模式：映射")
                    } else {
                        w!("模式：原生")
                    },
                    MF_STRING,
                ),
                (
                    5,
                    w!("鼠标模式"),
                    if state.mouse { MF_CHECKED } else { MF_STRING },
                ),
                (3, w!("查看快捷键"), MF_STRING),
                (7, w!("恢复当前方案的默认映射"), MF_STRING),
                (0, PCWSTR::null(), MF_SEPARATOR),
                (8, w!("GitHub"), MF_STRING),
                (9, w!("官网"), MF_STRING),
                (0, PCWSTR::null(), MF_SEPARATOR),
                (4, w!("退出 RcHarness"), MF_STRING),
            ];
            for (id, label, mut flags) in items {
                if (state.guide && matches!(id, 2 | 3 | 5 | 7))
                    || (!state.mapping && matches!(id, 3 | 5))
                {
                    flags |= MF_GRAYED;
                }
                let _ = AppendMenuW(menu, flags, id, label);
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
pub struct Tray(NOTIFYICONDATAW, Option<HICON>);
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
            let owned = CreateIconFromResourceEx(
                include_bytes!("../../../../../assets/brand/rcharness-icon-v2.png"),
                true,
                0x30000,
                32,
                32,
                LR_DEFAULTCOLOR,
            )
            .ok();
            let icon = match owned {
                Some(icon) => icon,
                None => LoadIconW(None, IDI_APPLICATION).map_err(|e| e.to_string())?,
            };
            let mut info = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
                uCallbackMessage: TRAY_MESSAGE,
                hIcon: icon,
                ..Default::default()
            };
            for (dst, src) in info.szTip.iter_mut().zip("RcHarness".encode_utf16()) {
                *dst = src;
            }
            if !Shell_NotifyIconW(NIM_ADD, &info).as_bool() {
                if let Some(icon) = owned {
                    let _ = DestroyIcon(icon);
                }
                let _ = DestroyWindow(hwnd);
                return Err("无法添加系统托盘图标".into());
            }
            Ok(Self(info, owned))
        }
    }
    pub fn update(&self, model: &str, mapping: bool, mouse: bool, guide: bool) {
        STATE.with_borrow_mut(|state| {
            if state.model != model {
                model.clone_into(&mut state.model);
            }
            state.mapping = mapping;
            state.mouse = mouse;
            state.guide = guide;
        });
    }
    pub fn poll(&self) -> Option<TrayAction> {
        COMMANDS.with_borrow_mut(VecDeque::pop_front)
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.0);
            if let Some(icon) = self.1 {
                let _ = DestroyIcon(icon);
            }
            let _ = DestroyWindow(self.0.hWnd);
        }
    }
}
