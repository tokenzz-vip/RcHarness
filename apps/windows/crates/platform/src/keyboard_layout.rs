//! Show printable shortcuts in physical ANSI order without changing their Windows VK tokens.
use std::collections::BTreeMap;

pub type Keycaps = BTreeMap<&'static str, (&'static str, String)>;

/// GPUI's modifier event merges the two sides. Resolve it from the current
/// window thread's message state only while the shortcut recorder has focus.
pub fn single_modifier() -> Option<&'static str> {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetKeyState, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU,
            VK_RSHIFT, VK_RWIN,
        };
        let mut pressed = [
            (VK_LCONTROL, "LCtrl"),
            (VK_RCONTROL, "RCtrl"),
            (VK_LMENU, "LAlt"),
            (VK_RMENU, "RAlt"),
            (VK_LSHIFT, "LShift"),
            (VK_RSHIFT, "RShift"),
            (VK_LWIN, "LWin"),
            (VK_RWIN, "RWin"),
        ]
        .into_iter()
        .filter(|(vk, _)| unsafe { GetKeyState(i32::from(vk.0)) < 0 });
        let (_, token) = pressed.next()?;
        pressed.next().is_none().then_some(token)
    }
    #[cfg(not(windows))]
    None
}

/// Keys arrive in US ANSI order. Translate them once when opening the picker,
/// so switching input languages mid-edit cannot change what a click means.
pub fn keycaps(positions: impl Iterator<Item = &'static str>) -> Keycaps {
    #[cfg(not(windows))]
    {
        let _ = positions;
        Keycaps::new()
    }
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            MAPVK_VK_TO_VSC, MapVirtualKeyW, ToUnicode,
        };
        // Set 1 scan codes for the printable positions in the four rows.
        let scans = [0x29]
            .into_iter()
            .chain(2..=13)
            .chain(16..=27)
            .chain([0x2b])
            .chain(30..=40)
            .chain(44..=53);
        let positions: BTreeMap<_, _> = scans.zip(positions).collect();
        let mut result = Keycaps::new();
        for &token in positions.values() {
            let Some(vk) = super::desktop::key_code(token).map(u32::from) else {
                continue;
            };
            let scan = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) };
            let Some(&position) = positions.get(&scan) else {
                continue;
            };
            // No modifiers, no change to the user's pending dead-key state.
            let mut buffer = [0; 8];
            let count = unsafe { ToUnicode(vk, scan, Some(&[0; 256]), &mut buffer, 4) };
            let label = if count == 0 {
                token.to_owned()
            } else {
                String::from_utf16_lossy(&buffer[..count.unsigned_abs() as usize]).to_uppercase()
            };
            result.insert(position, (token, label));
        }
        // Never hide or duplicate a binding on a non-ANSI layout.
        if result.len() == positions.len() {
            result
        } else {
            Keycaps::new()
        }
    }
}
