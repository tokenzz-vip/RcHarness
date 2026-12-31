use crate::DISPLAY_NAME;
use crate::desktop::{Event, Key};
use rcharness_core::{language::tr, tr_format};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::{
    Win32::{
        Foundation::*,
        System::{Registry::*, Threading::*},
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, HSTRING, PCWSTR, PWSTR, w},
};

fn keyboard(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS, down: bool) -> INPUT {
    let mut flags = flags;
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    if matches!(vk, 0x21..=0x28 | 0x2d | 0x2e | 0x5b..=0x5c | 0x6f | 0xa3 | 0xa5..=0xb3) {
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

fn native_input(event: &Event) -> INPUT {
    match *event {
        Event::Key(Key::NumEnter, down) => keyboard(VK_RETURN.0, 0x1c, KEYEVENTF_EXTENDEDKEY, down),
        Event::Key(Key::Virtual(code), down) => {
            // Match the physical F5 break and E0 1D right Ctrl used by Xiaomi
            // dictation. Both edges must carry the same nonzero scan code.
            match VIRTUAL_KEY(code) {
                VK_F5 => return keyboard(code, 0x3f, KEYEVENTF_SCANCODE, down),
                VK_RCONTROL => return keyboard(code, 0x1d, KEYEVENTF_SCANCODE, down),
                _ => {}
            }
            // Right Shift has its own scan code, not an E0 prefix.
            let (vk, scan) = match VIRTUAL_KEY(code) {
                VK_CONTROL => (VK_LCONTROL, 0),
                VK_MENU => (VK_LMENU, 0),
                VK_SHIFT => (VK_LSHIFT, 0),
                VK_RSHIFT => (VK_RSHIFT, 0x36),
                vk => (vk, 0),
            };
            keyboard(vk.0, scan, KEYBD_EVENT_FLAGS(0), down)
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
    }
}

#[cfg(not(test))]
pub(super) fn post(events: &[Event]) -> Result<(), usize> {
    let mut sent = 0;
    for batch in events.chunks(128) {
        let input = batch.iter().map(native_input).collect::<Vec<_>>();
        // INPUT objects, including all union members, live through this synchronous call.
        let accepted = unsafe { SendInput(&input, size_of::<INPUT>() as i32) } as usize;
        sent += accepted;
        if accepted != input.len() {
            return Err(sent);
        }
    }
    Ok(())
}

fn window_process(hwnd: HWND) -> Option<(u32, String)> {
    let mut pid = 0;
    let mut name = [0u16; 4096];
    let mut length = name.len() as u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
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
    let path = String::from_utf16(&name[..length as usize]).ok()?;
    let exe = path.rsplit('\\').next().filter(|name| !name.is_empty())?;
    Some((pid, exe.to_string()))
}

/// Match our own dashboard just like any other foreground process. Only the
/// list of switch targets excludes it. Discard a snapshot that raced a switch.
pub fn foreground_app() -> Option<(u32, String)> {
    let hwnd = unsafe { GetForegroundWindow() };
    let app = window_process(hwnd)?;
    (hwnd == unsafe { GetForegroundWindow() }).then_some(app)
}

/// Only substitute physical Alt on the standard Chinese and US layouts.
/// On other layouts Right Alt can be AltGr or select a different character.
pub(super) fn can_use_right_alt() -> bool {
    unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        thread != 0 && matches!(GetKeyboardLayout(thread).0 as u32, 0x08040804 | 0x04090409)
    }
}
pub(super) fn windows() -> Vec<(String, HWND)> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // EnumWindows invokes callbacks synchronously on the calling thread.
        if unsafe { IsWindowVisible(hwnd).as_bool() }
            && let Some((pid, exe)) = window_process(hwnd)
            && pid != std::process::id()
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
        .ok_or_else(|| tr_format!("{exe} 未运行", "{exe} is not running"))?;
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd)
            .as_bool()
            .then_some(())
            .ok_or_else(|| tr("系统未允许切换前台应用", "Windows blocked the app switch").into())
    }
}

// Keep the handle until process exit. A second launch should only raise the dashboard.
pub fn single_instance() -> Result<(), String> {
    unsafe {
        let _instance =
            CreateMutexW(None, false, w!("Local\\tokenzz.RcHarness")).map_err(|e| e.to_string())?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // An earlier build may still own the mutex during an upgrade.
            if let Ok(hwnd) = FindWindowW(None, &HSTRING::from(DISPLAY_NAME))
                .or_else(|_| FindWindowW(None, w!("RcHarness")))
            {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
            return Err(format!("{DISPLAY_NAME}已启动"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_events_encode_both_edges_without_sending_input() {
        for (token, vk, extended) in [
            ("CapsLock", VK_CAPITAL, false),
            ("Help", VK_HELP, false),
            ("NumClear", VK_CLEAR, false),
            ("NumEquals", VK_OEM_NEC_EQUAL, false),
            ("NumDivide", VK_DIVIDE, true),
            ("NumMultiply", VK_MULTIPLY, false),
            ("NumSubtract", VK_SUBTRACT, false),
            ("NumAdd", VK_ADD, false),
            ("NumDecimal", VK_DECIMAL, false),
            ("NumEnter", VK_RETURN, true),
            ("Enter", VK_RETURN, false),
            ("F5", VK_F5, false),
            ("LCtrl", VK_LCONTROL, false),
            ("RCtrl", VK_RCONTROL, true),
            ("LAlt", VK_LMENU, false),
            ("RAlt", VK_RMENU, true),
            ("LShift", VK_LSHIFT, false),
            ("RShift", VK_RSHIFT, false),
            ("LWin", VK_LWIN, true),
            ("RWin", VK_RWIN, true),
        ] {
            let key = Key::from_token(token).unwrap();
            for down in [true, false] {
                let event = native_input(&Event::Key(key, down));
                assert_eq!(event.r#type, INPUT_KEYBOARD);
                // The keyboard branch above initialized the ki union member.
                let keyboard = unsafe { event.Anonymous.ki };
                assert_eq!(keyboard.wVk, vk, "{token}");
                assert_eq!(
                    keyboard.dwFlags.contains(KEYEVENTF_EXTENDEDKEY),
                    extended,
                    "{token}"
                );
                assert_eq!(keyboard.dwFlags.contains(KEYEVENTF_KEYUP), !down, "{token}");
                if vk == VK_RSHIFT {
                    assert_eq!(keyboard.wScan, 0x36);
                }
                if matches!(vk, VK_RCONTROL | VK_F5) {
                    assert!(keyboard.dwFlags.contains(KEYEVENTF_SCANCODE));
                    assert_eq!(keyboard.wScan, if vk == VK_RCONTROL { 0x1d } else { 0x3f });
                }
            }
        }
    }
}
