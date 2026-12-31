//! Resolve logical actions to Windows input. Reference counts are per key, so
//! ending a second shortcut cannot release a modifier held by the first.
use rcharness_core::{
    engine::Effect,
    model::{RemoteSettings, Settings, valid_shortcut},
};
use rcharness_core::{language::tr, tr_format};
use std::collections::BTreeMap;

/// An executable can own multiple windows. For delayed text delivery, track
/// the foreground window and its focused control without reading their text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FocusTarget {
    window: usize,
    control: usize,
    process: u32,
}

#[cfg(windows)]
pub fn focus_target() -> Option<FocusTarget> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GUITHREADINFO, GetGUIThreadInfo, GetWindowThreadProcessId,
    };
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    let mut process = 0;
    // Thread 0 requests one snapshot of the current foreground queue.
    unsafe {
        GetGUIThreadInfo(0, &mut info).ok()?;
        if info.hwndActive.0.is_null()
            || GetWindowThreadProcessId(info.hwndActive, Some(&mut process)) == 0
        {
            return None;
        }
    }
    Some(FocusTarget {
        window: info.hwndActive.0 as usize,
        control: info.hwndFocus.0 as usize,
        process,
    })
}

#[cfg(not(windows))]
pub fn focus_target() -> Option<FocusTarget> {
    None
}

#[derive(Debug, PartialEq, Eq, Copy, Clone, PartialOrd, Ord)]
pub(crate) enum Key {
    Virtual(u16),
    // Shares VK_RETURN with Enter, but has its own press/release lifetime.
    NumEnter,
    Mouse(bool),
}

impl Key {
    pub(super) fn from_token(token: &str) -> Option<Self> {
        if token.trim().eq_ignore_ascii_case("NumEnter") {
            Some(Self::NumEnter)
        } else {
            key_code(token).map(Self::Virtual)
        }
    }

    fn is_modifier(self) -> bool {
        matches!(self, Self::Virtual(0x10..=0x12 | 0x5b..=0x5c | 0xa0..=0xa5))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Key(Key, bool),
    Unicode(u16, bool),
    Move(i32, i32),
    Scroll(i32),
}

pub(super) fn key_code(key: &str) -> Option<u16> {
    let token = key.trim().to_ascii_lowercase();
    if let [b'n', b'u', b'm', digit @ b'0'..=b'9'] = token.as_bytes() {
        return Some(0x60 + u16::from(digit - b'0'));
    }
    Some(match token.as_str() {
        // Generic modifiers use the left key. Share its hold count when a
        // standalone left modifier overlaps a chord such as Ctrl+V.
        "win" | "windows" | "meta" | "lwin" => 0x5b,
        "ctrl" | "control" | "lctrl" => 0x11,
        "alt" | "lalt" => 0x12,
        "shift" | "lshift" => 0x10,
        "rwin" => 0x5c,
        "rshift" => 0xa1,
        "rctrl" => 0xa3,
        "ralt" => 0xa5,
        "capslock" => 0x14,
        "help" => 0x2f,
        "numclear" => 0x0c,
        "numequals" => 0x92, // VK_OEM_NEC_EQUAL, distinct from VK_OEM_PLUS
        "nummultiply" => 0x6a,
        "numadd" => 0x6b,
        "numsubtract" => 0x6d,
        "numdecimal" => 0x6e,
        "numdivide" => 0x6f,
        "backspace" => 8,
        "tab" => 9,
        "enter" | "return" => 13,
        "esc" | "escape" => 27,
        "space" => 32,
        "pageup" => 33,
        "pagedown" => 34,
        "end" => 35,
        "home" => 36,
        "left" => 37,
        "up" => 38,
        "right" => 39,
        "down" => 40,
        "insert" => 45,
        "delete" | "del" => 46,
        "volumedown" => 0xae,
        "volumeup" => 0xaf,
        "mute" => 0xad,
        "playpause" => 0xb3,
        "browserback" => 0xa6,
        "browserforward" => 0xa7,
        "," => 0xbc,
        "." => 0xbe,
        "-" => 0xbd,
        "=" => 0xbb,
        "/" => 0xbf,
        "[" => 0xdb,
        "]" => 0xdd,
        ";" => 0xba,
        "'" => 0xde,
        "\\" => 0xdc,
        "`" => 0xc0,
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => {
            s.as_bytes()[0].to_ascii_uppercase() as u16
        }
        s if s.starts_with('f') => {
            0x6f + s[1..]
                .parse::<u16>()
                .ok()
                .filter(|v| (1..=24).contains(v))?
        }
        _ => return None,
    })
}

struct Chord {
    owners: u32,
    // Release exactly the physical modifiers chosen on the first press.
    keys: Vec<Key>,
}

// The IME can keep both hotkeys registered when the user changes mode or remote.
// Avoid its left Ctrl+Alt prefix only for ordinary shortcuts with a main key.
fn use_right_alt(settings: &Settings, keys: &[Key]) -> bool {
    let shortcuts = || {
        settings.remotes.values().flat_map(|remote| {
            std::iter::once(remote.voice_shortcut.as_str())
                .chain(remote.alternate_voice_shortcut.as_deref())
        })
    };
    keys.contains(&Key::Virtual(0x11))
        && keys.contains(&Key::Virtual(0x12))
        && keys.iter().any(|key| !key.is_modifier())
        && shortcuts().any(RemoteSettings::is_left_ctrl_alt)
        && !shortcuts().any(|shortcut| {
            shortcut
                .split('+')
                .any(|part| part.trim().eq_ignore_ascii_case("RAlt"))
        })
}

#[derive(Default)]
pub struct Sender {
    keys: BTreeMap<Key, u32>,
    chords: BTreeMap<Vec<Key>, Chord>,
    // A blocked foreground window can also reject the emergency key-ups.
    // Retry only those releases, never the failed action or its text.
    pending_releases: Vec<Event>,
}

// SendInput reports the length of the prefix it inserted. Tests supply an
// in-memory receiver with the same contract, including partial batches.
trait Receiver: FnMut(&[Event]) -> Result<(), usize> {}
impl<F: FnMut(&[Event]) -> Result<(), usize>> Receiver for F {}

impl Sender {
    fn transition(&mut self, key: Key, down: bool, out: &mut Vec<Event>) {
        if down {
            let n = self.keys.entry(key).or_default();
            // A new chord can invoke the same main key with different
            // modifiers. Retrigger that key, but retain the original owner's
            // hold and avoid sending duplicate modifier or drag presses.
            if *n == 0 || (!key.is_modifier() && !matches!(key, Key::Mouse(_))) {
                out.push(Event::Key(key, true));
            }
            *n += 1;
        } else if let Some(n) = self.keys.get_mut(&key) {
            *n -= 1;
            if *n == 0 {
                self.keys.remove(&key);
                out.push(Event::Key(key, false));
            }
        }
    }

    #[cfg(test)]
    fn plan(&mut self, effect: &Effect) -> Result<Vec<Event>, String> {
        self.plan_with(effect, |_| false)
    }

    fn plan_with(
        &mut self,
        effect: &Effect,
        prefer_right_alt: impl FnOnce(&[Key]) -> bool,
    ) -> Result<Vec<Event>, String> {
        let mut out = Vec::new();
        match effect {
            Effect::Shortcut(binding, down) => {
                if !valid_shortcut(binding) {
                    return Err(tr_format!(
                        "不支持的快捷键 {binding}",
                        "Unsupported shortcut {binding}"
                    ));
                }
                let mut keys = binding
                    .split('+')
                    .map(Key::from_token)
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| {
                        tr_format!("不支持的快捷键 {binding}", "Unsupported shortcut {binding}")
                    })?;
                // Share the exact same chord even if aliases or modifier order
                // differ. Ignore stale releases from earlier sessions.
                let mut id = keys.clone();
                id.sort_unstable();
                if *down {
                    if let Some(chord) = self.chords.get_mut(&id) {
                        chord.owners += 1;
                        return Ok(out);
                    }
                    if prefer_right_alt(&keys)
                        && let Some(alt) = keys.iter_mut().find(|k| **k == Key::Virtual(0x12))
                    {
                        *alt = Key::Virtual(0xa5);
                    }
                    self.chords.insert(
                        id,
                        Chord {
                            owners: 1,
                            keys: keys.clone(),
                        },
                    );
                } else {
                    let Some(chord) = self.chords.get_mut(&id) else {
                        return Ok(out);
                    };
                    chord.owners -= 1;
                    if chord.owners != 0 {
                        return Ok(out);
                    }
                    keys = self.chords.remove(&id).unwrap().keys;
                    keys.reverse();
                }
                for key in keys {
                    self.transition(key, *down, &mut out);
                }
            }
            Effect::Text(text) => {
                for unit in text.encode_utf16() {
                    out.extend([Event::Unicode(unit, true), Event::Unicode(unit, false)]);
                }
            }
            Effect::Move(x, y) => out.push(Event::Move(*x, *y)),
            Effect::Scroll(delta) => out.push(Event::Scroll(*delta)),
            Effect::Click(right, down) => self.transition(Key::Mouse(*right), *down, &mut out),
            _ => return Err(tr("此动作需要窗口处理", "This action requires a window").into()),
        }
        Ok(out)
    }
    pub fn send(&mut self, effect: &Effect) -> Result<(), String> {
        self.send_with(effect, post)
    }

    pub fn send_mapped(&mut self, effect: &Effect, settings: &Settings) -> Result<(), String> {
        self.send_routed(
            effect,
            || false,
            |keys| {
                #[cfg(windows)]
                return use_right_alt(settings, keys) && super::native::can_use_right_alt();
                #[cfg(not(windows))]
                use_right_alt(settings, keys)
            },
            post,
        )
    }

    pub fn send_voice_start(
        &mut self,
        effect: &Effect,
        monitor: &crate::input::Monitor,
    ) -> Result<(), String> {
        self.send_guarded(effect, || monitor.protect_voice_f5(), post)
    }

    fn send_with(&mut self, effect: &Effect, receive: impl Receiver) -> Result<(), String> {
        self.send_guarded(effect, || false, receive)
    }

    fn send_guarded(
        &mut self,
        effect: &Effect,
        protect_f5: impl FnOnce() -> bool,
        receive: impl Receiver,
    ) -> Result<(), String> {
        self.send_routed(effect, protect_f5, |_| false, receive)
    }

    fn send_routed(
        &mut self,
        effect: &Effect,
        protect_f5: impl FnOnce() -> bool,
        prefer_right_alt: impl FnOnce(&[Key]) -> bool,
        mut receive: impl Receiver,
    ) -> Result<(), String> {
        self.retry_releases(&mut receive)?;
        let previous = self.keys.clone();
        let mut events = self.plan_with(effect, prefer_right_alt)?;
        // SendInput does not clear physically held keys. Close the native F5
        // before pressing the dictation chord in the same ordered batch. Never
        // release a key owned by another mapping or by the chord itself.
        let f5 = Key::Virtual(0x74);
        if matches!(effect, Effect::Shortcut(_, true))
            && !events.is_empty()
            && !self.keys.contains_key(&f5)
            && protect_f5()
        {
            events.insert(0, Event::Key(f5, false));
        }
        if !events.is_empty()
            && let Err(sent) = receive(&events)
        {
            // Only keys present before this batch or pressed by its accepted
            // prefix belong to us. Never release an unaccepted modifier.
            self.keys = previous;
            for event in &events[..sent] {
                match event {
                    Event::Key(key, true) => {
                        self.keys.insert(*key, 1);
                    }
                    Event::Key(key, false) => {
                        self.keys.remove(key);
                    }
                    _ => {}
                }
            }
            if let Some(Event::Unicode(unit, true)) = events[..sent].last() {
                self.pending_releases.push(Event::Unicode(*unit, false));
            }
            self.release_with(receive);
            return Err(if cfg!(windows) {
                tr(
                    "Windows 拒绝了部分输入，请检查前台应用权限。",
                    "Windows blocked some input. Check the active app’s permissions.",
                )
                .into()
            } else {
                tr(
                    "预览模式不发送系统事件",
                    "Preview mode does not send system events",
                )
                .into()
            });
        }
        Ok(())
    }

    fn retry_releases(&mut self, receive: &mut impl Receiver) -> Result<(), String> {
        if !self.pending_releases.is_empty() {
            if let Err(sent) = receive(&self.pending_releases) {
                self.pending_releases.drain(..sent);
                return Err(tr(
                    "尚有按键未能释放，请切换到普通权限窗口后重试。",
                    "Some keys are still held. Switch to a non-elevated window and retry.",
                )
                .into());
            }
            self.pending_releases.clear();
        }
        Ok(())
    }

    pub fn release(&mut self) {
        self.release_with(post);
    }

    fn release_with(&mut self, mut receive: impl Receiver) {
        self.chords.clear();
        let keys = std::mem::take(&mut self.keys);
        self.pending_releases
            .extend(keys.into_keys().rev().map(|key| Event::Key(key, false)));
        // Keep the modifiers down until the keys they modify are up.
        self.pending_releases
            .sort_by_key(|event| matches!(event, Event::Key(key, false) if key.is_modifier()));
        let _ = self.retry_releases(&mut receive);
    }
}

#[cfg(all(windows, not(test)))]
fn post(events: &[Event]) -> Result<(), usize> {
    super::native::post(events)
}
#[cfg(any(not(windows), test))]
fn post(_: &[Event]) -> Result<(), usize> {
    Err(0)
}
impl Drop for Sender {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_ctrl_alt_shortcuts_avoid_the_other_remotes_voice_pair() {
        use rcharness_core::{engine::Engine, model::Action};
        let mut settings = Settings {
            selected_remote: "xiaomi-rc001".into(),
            ..Settings::default()
        };
        settings.current_mut().voice_shortcut = "RCtrl".into();
        let mut sender = Sender::default();
        let mut engine = Engine::default();
        let mut tested = Vec::new();
        for item in settings.macros.clone() {
            let effects = engine.run(&mut settings, 0, Action::Macro(item.id));
            for effect in effects {
                let Effect::Shortcut(ref shortcut, down) = effect else {
                    continue;
                };
                if !shortcut.starts_with("Ctrl+Alt+") {
                    continue;
                }
                // The tap hotkey is registered system-wide by the IME, not
                // necessarily by the selected remote. Change it before Up.
                settings
                    .remotes
                    .get_mut("google-g9n9n")
                    .unwrap()
                    .voice_shortcut = if down { "Ctrl+Alt" } else { "F5" }.into();
                let events = sender
                    .plan_with(&effect, |keys| use_right_alt(&settings, keys))
                    .unwrap();
                let main = Key::from_token(shortcut.rsplit('+').next().unwrap()).unwrap();
                let mut expected = [Key::Virtual(0x11), Key::Virtual(0xa5), main];
                if down {
                    tested.push(shortcut.clone());
                } else {
                    expected.reverse();
                }
                assert_eq!(
                    events,
                    expected.map(|key| Event::Key(key, down)),
                    "{shortcut}"
                );
            }
        }
        tested.sort();
        assert_eq!(
            tested,
            [
                "Ctrl+Alt+1",
                "Ctrl+Alt+2",
                "Ctrl+Alt+3",
                "Ctrl+Alt+4",
                "Ctrl+Alt+5",
                "Ctrl+Alt+6",
                "Ctrl+Alt+B",
                "Ctrl+Alt+Enter",
                "Ctrl+Alt+F"
            ]
        );
        assert!(sender.keys.is_empty() && sender.chords.is_empty());
    }

    #[test]
    fn saved_tap_shortcut_still_protects_double_down_after_returning_to_hold() {
        use rcharness_core::{engine::Engine, gestures::Input};
        let mut settings = Settings::default();
        let remote = settings.current_mut();
        remote.set_voice_toggle(true);
        remote.set_voice_shortcut("LAlt+LCtrl".into());
        remote.set_voice_toggle(false);
        remote.set_voice_shortcut("RCtrl".into());
        let mut settings = Settings::from_json(&settings.to_json().unwrap()).unwrap();
        assert_eq!(settings.current().voice_shortcut, "RCtrl");
        assert_eq!(settings.current().voice_shortcut_for(true), "LAlt+LCtrl");
        let mut engine = Engine::default();
        let mut sender = Sender::default();
        let mut events = vec![];
        for (ms, edge) in [
            (0, Input::Down),
            (20, Input::Up),
            (108, Input::Down),
            (130, Input::Up),
        ] {
            for effect in engine.handle(&mut settings, ms, "dpadDown", edge) {
                events.extend(
                    sender
                        .plan_with(&effect, |keys| use_right_alt(&settings, keys))
                        .unwrap(),
                );
            }
        }
        let chord = [Key::Virtual(0x11), Key::Virtual(0xa5), Key::Virtual(0x33)];
        assert_eq!(
            events,
            chord
                .into_iter()
                .map(|key| Event::Key(key, true))
                .chain(chord.into_iter().rev().map(|key| Event::Key(key, false)))
                .collect::<Vec<_>>()
        );
        assert!(sender.keys.is_empty() && sender.chords.is_empty());
    }

    #[test]
    fn either_voice_mode_can_reserve_right_alt_even_on_another_model() {
        let mut settings = Settings::default();
        settings.current_mut().set_voice_shortcut("Ctrl+Alt".into());
        let ordinary = [Key::Virtual(0x11), Key::Virtual(0x12), Key::Virtual(0x33)];
        assert!(use_right_alt(&settings, &ordinary));
        for reserved in ["RAlt", "LCtrl+RAlt", "RAlt+RCtrl"] {
            let other = settings.remotes.get_mut("google-g9n9n").unwrap();
            other.set_voice_toggle(false);
            other.set_voice_shortcut(reserved.into());
            other.set_voice_toggle(true);
            assert!(!use_right_alt(&settings, &ordinary));
            settings
                .remotes
                .get_mut("google-g9n9n")
                .unwrap()
                .set_voice_toggle(false);
            assert!(!use_right_alt(&settings, &ordinary));
        }
    }

    #[test]
    fn voice_shortcuts_and_unrelated_layouts_keep_the_requested_modifiers() {
        let mut s = Settings::default();
        let ordinary = [Key::Virtual(0x11), Key::Virtual(0x12), Key::Virtual(0x33)];
        assert!(!use_right_alt(&s, &ordinary));
        s.current_mut().voice_shortcut = "LAlt+LCtrl".into();
        assert!(use_right_alt(&s, &ordinary));
        assert!(!use_right_alt(&s, &ordinary[..2]));
        let mut sender = Sender::default();
        for shortcut in ["Ctrl+Alt", "Ctrl+Alt+V", "RCtrl"] {
            let planned = sender
                .plan(&Effect::Shortcut(shortcut.into(), true))
                .unwrap();
            assert!(!planned.contains(&Event::Key(Key::Virtual(0xa5), true)));
            sender
                .plan(&Effect::Shortcut(shortcut.into(), false))
                .unwrap();
        }
        s.remotes.get_mut("google-g9n9n").unwrap().voice_shortcut = "RAlt".into();
        assert!(!use_right_alt(&s, &ordinary));
    }

    #[test]
    fn xiaomi_f5_releases_before_the_voice_chord_and_never_owns_its_stop() {
        let mut sender = Sender::default();
        let right = Key::Virtual(0xa3);
        let shortcut = |down| Effect::Shortcut("RCtrl".into(), down);
        sender
            .send_guarded(
                &shortcut(true),
                || true,
                |events: &[Event]| {
                    assert_eq!(
                        events,
                        [
                            Event::Key(Key::Virtual(0x74), false),
                            Event::Key(right, true)
                        ]
                    );
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(
            sender.plan(&shortcut(false)).unwrap(),
            [Event::Key(right, false)]
        );
        assert!(sender.keys.is_empty());
        sender
            .send_guarded(
                &shortcut(true),
                || false,
                |events: &[Event]| {
                    assert_eq!(events, [Event::Key(right, true)]);
                    Ok(())
                },
            )
            .unwrap();
        sender.plan(&shortcut(false)).unwrap();
        sender.plan(&Effect::Shortcut("F5".into(), true)).unwrap();
        sender
            .send_guarded(
                &shortcut(true),
                || panic!("mapped F5 already held"),
                |events: &[Event]| {
                    assert_eq!(events, [Event::Key(right, true)]);
                    Ok(())
                },
            )
            .unwrap();
        assert!(sender.keys.contains_key(&Key::Virtual(0x74)));
    }

    #[test]
    fn failed_voice_start_never_releases_an_unaccepted_modifier() {
        for accepted in [0, 1, 2] {
            let mut sender = Sender::default();
            let mut batches = 0;
            let start = Effect::Shortcut("Ctrl+Alt".into(), true);
            let result = sender.send_guarded(
                &start,
                || true,
                |events: &[Event]| {
                    batches += 1;
                    if batches == 1 {
                        assert_eq!(
                            events,
                            [
                                Event::Key(Key::Virtual(0x74), false),
                                Event::Key(Key::Virtual(0x11), true),
                                Event::Key(Key::Virtual(0x12), true)
                            ]
                        );
                        return Err(accepted);
                    }
                    assert_eq!(events, [Event::Key(Key::Virtual(0x11), false)]);
                    Ok(())
                },
            );
            assert!(result.is_err());
            assert_eq!(batches, if accepted == 2 { 2 } else { 1 });
            assert!(sender.keys.is_empty() && sender.chords.is_empty());
        }
    }

    #[test]
    fn keypad_and_main_keys_have_independent_lifetimes() {
        let mut sender = Sender::default();
        let mut plan = |s: &str, down| sender.plan(&Effect::Shortcut(s.into(), down)).unwrap();
        let enter = Key::Virtual(13);
        let ctrl = Key::Virtual(17);
        assert_eq!(
            plan("Ctrl+Enter", true),
            [Event::Key(ctrl, true), Event::Key(enter, true)]
        );
        assert_eq!(
            plan("Ctrl+NumEnter", true),
            [Event::Key(Key::NumEnter, true)]
        );
        assert_eq!(plan("Ctrl+Return", false), [Event::Key(enter, false)]);
        assert_eq!(
            plan("CTRL+NUMENTER", false),
            [Event::Key(Key::NumEnter, false), Event::Key(ctrl, false)]
        );
        for digit in 0..=9 {
            let binding = format!("Num{digit}");
            let key = Key::Virtual(0x60 + digit);
            assert_eq!(plan(&binding, true), [Event::Key(key, true)]);
            assert_eq!(plan(&binding, false), [Event::Key(key, false)]);
        }
        assert!(sender.keys.is_empty());
    }

    #[test]
    fn voice_modifier_pairs_press_in_order_and_release_in_reverse() {
        let tokens = ["LWin", "RWin", "LAlt", "RAlt", "LCtrl", "RCtrl"];
        for (i, left) in tokens.iter().enumerate() {
            for right in &tokens[i + 1..] {
                let mut sender = Sender::default();
                let keys = format!("{left}+{right}");
                let a = Key::from_token(left).unwrap();
                let b = Key::from_token(right).unwrap();
                assert_ne!(a, b);
                assert_eq!(
                    sender.plan(&Effect::Shortcut(keys.clone(), true)).unwrap(),
                    [Event::Key(a, true), Event::Key(b, true)]
                );
                assert_eq!(
                    sender.plan(&Effect::Shortcut(keys, false)).unwrap(),
                    [Event::Key(b, false), Event::Key(a, false)]
                );
                assert!(sender.keys.is_empty());
            }
        }
    }

    #[test]
    fn standalone_left_modifiers_share_holds_with_chords_and_release_after_main_keys() {
        for name in ["Ctrl", "Shift", "Alt", "Win"] {
            let mut sender = Sender::default();
            let mut plan = |s: &str, down| sender.plan(&Effect::Shortcut(s.into(), down)).unwrap();
            let left = format!("L{name}");
            let right = format!("R{name}");
            let lkey = Key::from_token(&left).unwrap();
            let rkey = Key::from_token(&right).unwrap();
            assert_ne!(lkey, rkey);
            assert_eq!(plan(&left, true), [Event::Key(lkey, true)]);
            assert_eq!(plan(&right, true), [Event::Key(rkey, true)]);
            assert_eq!(
                plan(&format!("{name}+A"), true),
                [Event::Key(Key::Virtual(b'A'.into()), true)]
            );
            assert!(plan(&left, false).is_empty());
            sender.release_with(|events: &[Event]| {
                assert_eq!(events.len(), 3);
                assert_eq!(events[0], Event::Key(Key::Virtual(b'A'.into()), false));
                assert!(events.contains(&Event::Key(lkey, false)));
                assert!(events.contains(&Event::Key(rkey, false)));
                Ok(())
            });
            assert!(sender.keys.is_empty());
        }
    }

    #[test]
    fn denied_release_is_retried_before_any_new_press_or_text() {
        let mut sender = Sender::default();
        let ctrl = Key::Virtual(17);
        let v = Key::Virtual(b'V'.into());
        sender
            .send_with(&Effect::Shortcut("Ctrl+V".into(), true), |_: &[Event]| {
                Ok(())
            })
            .unwrap();
        let mut calls = 0;
        let rejected = sender.send_with(
            &Effect::Shortcut("Ctrl+V".into(), false),
            |events: &[Event]| {
                calls += 1;
                assert_eq!(events, [Event::Key(v, false), Event::Key(ctrl, false)]);
                Err(0)
            },
        );
        assert!(rejected.is_err());
        assert_eq!(calls, 2);
        let blocked = sender.send_with(
            &Effect::Text("never replay".into()),
            |events: &[Event]| {
                assert_eq!(events, [Event::Key(v, false), Event::Key(ctrl, false)]);
                Err(1)
            },
        );
        assert!(blocked.is_err());
        assert_eq!(sender.pending_releases, [Event::Key(ctrl, false)]);
        let mut batches = 0;
        sender
            .send_with(&Effect::Click(true, true), |events: &[Event]| {
                batches += 1;
                match batches {
                    1 => assert_eq!(events, [Event::Key(ctrl, false)]),
                    2 => assert_eq!(events, [Event::Key(Key::Mouse(true), true)]),
                    _ => panic!("unexpected replay"),
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(batches, 2);
        assert!(sender.pending_releases.is_empty());
        sender.release_with(|events: &[Event]| {
            assert_eq!(events, [Event::Key(Key::Mouse(true), false)]);
            Ok(())
        });
        sender.release_with(|_: &[Event]| panic!("release already accepted"));
    }

    #[test]
    fn partial_chord_releases_only_the_accepted_prefix_and_previous_drag() {
        let mut sender = Sender::default();
        sender
            .send_with(&Effect::Click(false, true), |_: &[Event]| Ok(()))
            .unwrap();
        let ctrl = Key::Virtual(17);
        let alt = Key::Virtual(18);
        let mut calls = 0;
        assert!(
            sender
                .send_with(
                    &Effect::Shortcut("Ctrl+Alt+V".into(), true),
                    |events: &[Event]| {
                        calls += 1;
                        if calls == 1 {
                            assert_eq!(
                                events,
                                [
                                    Event::Key(ctrl, true),
                                    Event::Key(alt, true),
                                    Event::Key(Key::Virtual(b'V'.into()), true)
                                ]
                            );
                            Err(1)
                        } else {
                            assert_eq!(
                                events,
                                [
                                    Event::Key(Key::Mouse(false), false),
                                    Event::Key(ctrl, false)
                                ]
                            );
                            Err(0)
                        }
                    }
                )
                .is_err()
        );
        assert_eq!(calls, 2);
        sender.release_with(|events: &[Event]| {
            assert_eq!(
                events,
                [
                    Event::Key(Key::Mouse(false), false),
                    Event::Key(ctrl, false)
                ]
            );
            Ok(())
        });
        assert!(sender.pending_releases.is_empty());
        assert!(sender.keys.is_empty());
        assert!(sender.chords.is_empty());
    }

    #[test]
    fn partial_text_retries_only_the_unpaired_unicode_release() {
        let mut sender = Sender::default();
        let mut calls = 0;
        assert!(
            sender
                .send_with(&Effect::Text("abc".into()), |events: &[Event]| {
                    calls += 1;
                    if calls == 1 {
                        assert_eq!(events.len(), 6);
                        Err(3)
                    } else {
                        assert_eq!(events, [Event::Unicode(b'b'.into(), false)]);
                        Ok(())
                    }
                })
                .is_err()
        );
        assert_eq!(calls, 2);
        assert!(sender.pending_releases.is_empty());
    }

    #[test]
    fn overlapping_shortcuts_share_control_and_release_in_reverse_order() {
        let mut sender = Sender::default();
        let mut plan = |s: &str, d| sender.plan(&Effect::Shortcut(s.into(), d)).unwrap();
        let ctrl = Key::Virtual(17);
        let first = plan("Ctrl+C", true);
        let second = plan("Ctrl+Alt+V", true);
        let end1 = plan("Ctrl+C", false);
        let end2 = plan("Ctrl+Alt+V", false);
        assert_eq!(first[0], Event::Key(ctrl, true));
        assert_eq!(second.len(), 2);
        assert_eq!(end1.len(), 1);
        assert_eq!(end2.last(), Some(&Event::Key(ctrl, false)));
        assert!(sender.keys.is_empty());
    }
    #[test]
    fn invalid_shortcut_does_not_hold_modifiers() {
        let mut sender = Sender::default();
        for chord in ["Ctrl+BadKey", "RCtrl+V", "Ctrl+LAlt"] {
            assert!(sender.plan(&Effect::Shortcut(chord.into(), true)).is_err());
            assert!(sender.keys.is_empty());
        }
        assert_eq!(sender.plan(&Effect::Text("中🌍".into())).unwrap().len(), 6);
    }

    #[test]
    fn shared_main_key_retriggers_but_releases_only_with_last_owner() {
        let mut sender = Sender::default();
        let mut plan = |s: &str, d| sender.plan(&Effect::Shortcut(s.into(), d)).unwrap();
        let letter = Key::Virtual(b'C'.into());
        let ctrl = Key::Virtual(17);
        let shift = Key::Virtual(16);
        assert_eq!(
            plan("Ctrl+C", true),
            [Event::Key(ctrl, true), Event::Key(letter, true)]
        );
        assert_eq!(
            plan("Ctrl+Shift+C", true),
            [Event::Key(shift, true), Event::Key(letter, true)]
        );
        assert_eq!(plan("Ctrl+Shift+C", false), [Event::Key(shift, false)]);
        assert_eq!(
            plan("Ctrl+C", false),
            [Event::Key(letter, false), Event::Key(ctrl, false)]
        );
        assert!(sender.keys.is_empty());
    }

    #[test]
    fn identical_chords_share_edges_and_unmatched_releases_do_nothing() {
        let mut sender = Sender::default();
        let mut plan = |s: &str, d| sender.plan(&Effect::Shortcut(s.into(), d)).unwrap();
        assert_eq!(plan("Ctrl+Alt+V", true).len(), 3);
        assert!(plan("Alt+Control+v", true).is_empty());
        assert!(plan("Alt+V", false).is_empty());
        assert!(plan("Ctrl+Alt+V", false).is_empty());
        assert_eq!(plan("Ctrl+Alt+V", false).len(), 3);
        assert!(sender.keys.is_empty());
        assert!(sender.chords.is_empty());
    }
}
