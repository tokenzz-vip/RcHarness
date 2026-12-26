//! Resolve logical actions to Windows input. Reference counts are per key, so
//! ending a second shortcut cannot release a modifier held by the first.
use rcharness_core::engine::Effect;
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq, Copy, Clone, PartialOrd, Ord)]
pub(crate) enum Key {
    Virtual(u16),
    Mouse(bool),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Key(Key, bool),
    Unicode(u16, bool),
    Move(i32, i32),
    Scroll(i32),
}

fn key_code(key: &str) -> Option<u16> {
    let token = key.trim().to_ascii_lowercase();
    Some(match token.as_str() {
        "win" | "windows" | "meta" => 0x5b,
        "ctrl" | "control" => 0x11,
        "alt" => 0x12,
        "shift" => 0x10,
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

#[derive(Default)]
pub struct Sender {
    keys: BTreeMap<Key, u32>,
}

impl Sender {
    fn transition(&mut self, key: Key, down: bool, out: &mut Vec<Event>) {
        if down {
            let n = self.keys.entry(key).or_default();
            if *n == 0 {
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

    fn plan(&mut self, effect: &Effect) -> Result<Vec<Event>, String> {
        let mut out = Vec::new();
        match effect {
            Effect::Shortcut(binding, down) => {
                let mut keys = binding
                    .split('+')
                    .map(|part| key_code(part).map(Key::Virtual))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| format!("不支持的快捷键 {binding}"))?;
                if !down {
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
            _ => return Err("此动作需要窗口处理".into()),
        }
        Ok(out)
    }
    pub fn send(&mut self, effect: &Effect) -> Result<(), String> {
        let previous = self.keys.clone();
        let events = self.plan(effect)?;
        if let Err(error) = post(&events) {
            for key in previous.keys() {
                self.keys.entry(*key).or_insert(1);
            }
            self.release();
            return Err(error);
        }
        Ok(())
    }
    pub fn release(&mut self) {
        let keys = std::mem::take(&mut self.keys);
        let events = keys
            .into_keys()
            .rev()
            .map(|key| Event::Key(key, false))
            .collect::<Vec<_>>();
        if !events.is_empty() {
            let _ = post(&events);
        }
    }
}

#[cfg(all(windows, not(test)))]
fn post(events: &[Event]) -> Result<(), String> {
    super::native::post(events)
}
#[cfg(any(not(windows), test))]
fn post(_: &[Event]) -> Result<(), String> {
    Err("预览模式不发送系统事件".into())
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
        let result = sender.plan(&Effect::Shortcut("Ctrl+BadKey".into(), true));
        assert!(sender.keys.is_empty());
        assert!(result.is_err());
        assert_eq!(sender.plan(&Effect::Text("中🌍".into())).unwrap().len(), 6);
    }
}
