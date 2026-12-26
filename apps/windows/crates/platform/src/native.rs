#[cfg(not(test))]
use crate::desktop::{Event, Key};
#[cfg(not(test))]
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::{
    Win32::{
        Foundation::*,
        System::{Registry::*, Threading::*},
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, HSTRING, PCWSTR, PWSTR, w},
};

#[cfg(not(test))]
fn keyboard(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS, down: bool) -> INPUT {
    let mut flags = flags;
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    if matches!(vk,0x21..=0x28|0x2d|0x2e|0x5b|0xa6..=0xb3) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}
#[cfg(not(test))]
fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

#[cfg(not(test))]
pub(super) fn post(events: &[Event]) -> Result<(), String> {
    for batch in events.chunks(128) {
        let input = batch
            .iter()
            .map(|event| match *event {
                Event::Key(Key::Virtual(code), down) => {
                    keyboard(code, 0, KEYBD_EVENT_FLAGS(0), down)
                }
                Event::Unicode(unit, down) => keyboard(0, unit, KEYEVENTF_UNICODE, down),
                Event::Move(x, y) => mouse(x, y, 0, MOUSEEVENTF_MOVE),
                Event::Scroll(d) => mouse(0, 0, d * 120, MOUSEEVENTF_WHEEL),
                Event::Key(Key::Mouse(right), down) => mouse(
                    0,
                    0,
                    0,
                    match (right, down) {
                        (false, true) => MOUSEEVENTF_LEFTDOWN,
                        (false, false) => MOUSEEVENTF_LEFTUP,
                        (true, true) => MOUSEEVENTF_RIGHTDOWN,
                        (true, false) => MOUSEEVENTF_RIGHTUP,
                    },
                ),
            })
            .collect::<Vec<_>>();
        // INPUT objects, including all union members, live through this synchronous call.
        if unsafe { SendInput(&input, size_of::<INPUT>() as i32) } != input.len() as u32 {
            return Err("Windows 拒绝了部分输入，请检查前台应用权限。".into());
        }
    }
    Ok(())
}

fn process_name(hwnd: HWND) -> Option<String> {
    let mut pid = 0;
    let mut name = [0u16; 4096];
    let mut length = name.len() as u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let query = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(name.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(handle);
        query.ok()?;
    }
    let path = String::from_utf16_lossy(&name[..length as usize]);
    Some(path.rsplit('\\').next()?.to_string())
}
pub fn foreground() -> Option<String> {
    process_name(unsafe { GetForegroundWindow() })
}
fn windows() -> Vec<(String, HWND)> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // EnumWindows invokes callbacks synchronously on the calling thread.
        if unsafe { IsWindowVisible(hwnd).as_bool() }
            && let Some(exe) = process_name(hwnd)
        {
            let list = unsafe { &mut *(data.0 as *mut Vec<(String, HWND)>) };
            if !list.iter().any(|(name, _)| name.eq_ignore_ascii_case(&exe)) {
                list.push((exe, hwnd));
            }
        }
        BOOL(1)
    }
    let mut entries = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(collect),
            LPARAM(std::ptr::from_mut(&mut entries) as isize),
        );
    }
    entries
}
pub fn running() -> Vec<String> {
    windows().into_iter().map(|(exe, _)| exe).collect()
}
pub fn open_app(exe: &str) -> Result<(), String> {
    if running().iter().any(|name| name.eq_ignore_ascii_case(exe)) {
        activate(exe)
    } else {
        super::program::launch(exe)
    }
}
pub fn activate(exe: &str) -> Result<(), String> {
    let (_, hwnd) = windows()
        .into_iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(exe))
        .ok_or_else(|| format!("{exe} 未运行"))?;
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd)
            .as_bool()
            .then_some(())
            .ok_or_else(|| "系统未允许切换前台应用".into())
    }
}

// Keep the handle until process exit. A second launch should only raise the dashboard.
pub fn single_instance() -> Result<(), String> {
    unsafe {
        let _instance =
            CreateMutexW(None, false, w!("Local\\tokenzz.RcHarness")).map_err(|e| e.to_string())?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(hwnd) = FindWindowW(None, w!("RcHarness")) {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
            return Err("RcHarness 已启动".into());
        }
    }
    Ok(())
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APP: PCWSTR = w!("RcHarness");
pub fn startup() -> bool {
    let mut len = 0;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            APP,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut len),
        )
        .is_ok()
    }
}
pub fn set_startup(enable: bool) -> Result<(), String> {
    let result = if enable {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let value: Vec<u16> = format!("\"{}\" --background", exe.display())
            .encode_utf16()
            .chain(Some(0))
            .collect();
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                APP,
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                (value.len() * 2) as u32,
            )
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, APP) }
    };
    result.ok().map_err(|e| e.to_string())
}

// A non-activating native popup keeps the target editor focused during remote selection.
#[derive(Default)]
pub struct Popup(Option<HWND>);
impl Popup {
    pub fn show(&mut self, text: &str) {
        unsafe {
            if self.0.is_none() {
                self.0 = CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_STATICEDGE,
                    w!("STATIC"),
                    None,
                    WS_POPUP | WS_BORDER | WINDOW_STYLE(0x80),
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    None,
                    None,
                )
                .ok();
            }
            let Some(hwnd) = self.0 else { return };
            let height = 32 + 24 * text.lines().count() as i32;
            let width = 580;
            let x = (GetSystemMetrics(SM_CXSCREEN) - width) / 2;
            let y = (GetSystemMetrics(SM_CYSCREEN) - height) / 2;
            let _ = SetWindowTextW(hwnd, &HSTRING::from(text));
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    pub fn hide(&mut self) {
        if let Some(hwnd) = self.0 {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}
impl Drop for Popup {
    fn drop(&mut self) {
        if let Some(hwnd) = self.0.take() {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}
