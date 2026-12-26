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
    core::w,
};

thread_local! {
    static COMMANDS:RefCell<VecDeque<TrayAction>> = const { RefCell::new(VecDeque::new()) };
}
const TRAY_MESSAGE: u32 = WM_APP + 1;
fn menu(hwnd: HWND) -> Option<TrayAction> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (id, label) in [
            (1, w!("打开 RcHarness")),
            (2, w!("启用或停止映射")),
            (5, w!("切换鼠标模式")),
            (3, w!("查看快捷键")),
            (4, w!("退出")),
        ] {
            let _ = AppendMenuW(menu, MF_STRING, id, label);
        }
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
