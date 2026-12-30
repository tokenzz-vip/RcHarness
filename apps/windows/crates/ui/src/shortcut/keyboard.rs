//! Keyboard geometry and selection are independent of the field being edited.
use super::{english, tr, tr_format, valid_shortcut};

pub(super) const MODIFIERS: [&str; 4] = ["Ctrl", "Alt", "Shift", "Win"];
// Keep the rows and key widths in sync with StandardShortcutKeyboard on macOS.
pub(super) const MAIN: &[&str] = &[
    "Esc F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12",
    "` 1 2 3 4 5 6 7 8 9 0 - = Backspace",
    "Tab Q W E R T Y U I O P [ ] \\",
    "CapsLock A S D F G H J K L ; ' Enter",
    "Z X C V B N M , . / Space",
];
pub(super) const NAVIGATION: &[&str] =
    &["Help Home PageUp Delete End PageDown", "Left Up Down Right"];
pub(super) const EXTENDED: &[&str] = &["F13 F14 F15 F16 F17 F18 F19 F20"];
pub(super) const KEYPAD: &[&str] = &[
    "NumClear NumEquals NumDivide NumMultiply",
    "Num7 Num8 Num9 NumSubtract",
    "Num4 Num5 Num6 NumAdd",
    "Num1 Num2 Num3 NumEnter",
    "Num0 NumDecimal",
];
pub(super) const SINGLE: &str = "LWin RWin LAlt RAlt LShift RShift LCtrl RCtrl SingleFn";

pub(super) fn printable() -> impl Iterator<Item = &'static str> {
    MAIN.iter()
        .flat_map(|row| row.split_whitespace())
        .filter(|token| token.len() == 1)
}

pub(super) fn key_metrics(token: &str, is_english: bool) -> (f32, f32) {
    if is_english && single(token) {
        // Keep full left/right names on one row, using the spare space on Fn.
        let width = match token {
            "RWin" | "RCtrl" => 62.,
            "LAlt" => 46.,
            "RAlt" | "LShift" => 56.,
            "RShift" => 64.,
            "SingleFn" => 30.,
            _ => 52.,
        };
        return (width, 12.);
    }
    let width = match token {
        "Esc" => 44.,
        "Backspace" => 54.,
        "Tab" => 53.,
        "CapsLock" => 60.,
        "Enter" => 62.,
        "Space" => 162.,
        "Help" => 42.,
        "Home" => 46.,
        "PageUp" => 53.,
        "End" => 36.,
        "PageDown" => 65.,
        "NumClear" | "NumMultiply" | "Num7" | "Num4" | "Num1" | "NumSubtract" | "NumAdd"
        | "NumEnter" => 42.,
        "Num0" => 75.,
        _ if MODIFIERS.contains(&token) || token == "Fn" => 88.,
        _ if single(token) => 52.,
        _ => 30.,
    };
    let font_size = match token {
        "CapsLock" | "PageDown" => 11.,
        "NumEnter" | "PageUp" | "LShift" | "RShift" => 12.,
        _ => super::BODY_SIZE,
    };
    (width, font_size)
}

pub(crate) fn title(token: &str) -> &str {
    match token {
        "Backspace" => "⌫",
        "CapsLock" => "Caps Lock",
        "Enter" => "Return",
        "Delete" => "⌦",
        "PageUp" => "Page Up",
        "PageDown" => "Page Down",
        "Left" => "←",
        "Up" => "↑",
        "Down" => "↓",
        "Right" => "→",
        "NumClear" => "Clear",
        "NumEquals" => "=",
        "NumDivide" => "/",
        "NumMultiply" => "×",
        "NumSubtract" => "-",
        "NumAdd" => "+",
        "NumEnter" => "Enter",
        "NumDecimal" => ".",
        "SingleFn" => "Fn",
        "LWin" => tr("左 Win", "Left Win"),
        "RWin" => tr("右 Win", "Right Win"),
        "LAlt" => tr("左 Alt", "Left Alt"),
        "RAlt" => tr("右 Alt", "Right Alt"),
        "LShift" => tr("左 Shift", "Left Shift"),
        "RShift" => tr("右 Shift", "Right Shift"),
        "LCtrl" => tr("左 Ctrl", "Left Ctrl"),
        "RCtrl" => tr("右 Ctrl", "Right Ctrl"),
        _ => token.strip_prefix("Num").unwrap_or(token),
    }
}

pub(super) fn name(token: &str, label: &str) -> String {
    match token {
        "Esc" => "Escape".into(),
        "Backspace" => "Backspace".into(),
        "Delete" => "Forward Delete".into(),
        "Left" => tr("左方向键", "Left arrow").into(),
        "Up" => tr("上方向键", "Up arrow").into(),
        "Down" => tr("下方向键", "Down arrow").into(),
        "Right" => tr("右方向键", "Right arrow").into(),
        "Fn" | "SingleFn" => tr("Windows 不支持模拟 Fn 键", "Windows cannot simulate Fn").into(),
        _ if token.starts_with("Num") => tr_format!("数字键盘 {label}", "Numpad {label}"),
        _ if single(token) && !english() => label.replace(' ', "侧 "),
        _ => label.to_owned(),
    }
}

fn single(token: &str) -> bool {
    SINGLE
        .split_whitespace()
        .any(|key| key.eq_ignore_ascii_case(token))
}

pub(super) fn canonical(key: &str) -> &str {
    match key.to_ascii_lowercase().as_str() {
        "control" => "Ctrl",
        "meta" | "windows" => "Win",
        "escape" => "Esc",
        "return" => "Enter",
        "del" => "Delete",
        _ => MODIFIERS
            .into_iter()
            .chain(
                MAIN.iter()
                    .chain(NAVIGATION)
                    .chain(EXTENDED)
                    .chain(KEYPAD)
                    .copied()
                    .chain([SINGLE])
                    .flat_map(str::split_whitespace),
            )
            .find(|k| k.eq_ignore_ascii_case(key))
            .unwrap_or(key),
    }
}

pub(super) fn preview(value: &str, layout: &super::keyboard_layout::Keycaps) -> String {
    value
        .split('+')
        .map(str::trim)
        .map(canonical)
        .map(|token| {
            if let Some((_, label)) = layout
                .values()
                .find(|(key, _)| key.eq_ignore_ascii_case(token))
            {
                return label.clone();
            }
            if token.starts_with("Num") || single(token) {
                return name(token, title(token));
            }
            title(token).to_owned()
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[derive(Default)]
pub(super) struct Selection {
    original: Option<String>,
    modifiers: [bool; MODIFIERS.len()],
    main: Option<String>,
}

impl Selection {
    pub(super) fn new(value: &str) -> Self {
        let mut draft = Self::default();
        if valid_shortcut(value) {
            draft.original = Some(value.to_owned());
            for token in value.split('+').map(str::trim).map(canonical) {
                if let Some(i) = MODIFIERS.iter().position(|m| m.eq_ignore_ascii_case(token)) {
                    draft.modifiers[i] = true;
                } else {
                    draft.main = Some(token.to_owned());
                }
            }
            // A saved pair like LCtrl+RAlt has no single key to highlight.
            // Preserve the pair in the preview until either side is chosen.
            if value.contains('+') && draft.main.as_deref().is_some_and(single) {
                draft.main = None;
            }
            // A legacy modifier-only binding has no main key to edit.
            if draft.main.is_none() {
                draft.modifiers.fill(false);
            }
        }
        draft
    }

    pub(super) fn selected(&self, token: &str) -> bool {
        if let Some(i) = MODIFIERS.iter().position(|&m| m == token) {
            self.modifiers[i]
        } else {
            self.main
                .as_ref()
                .is_some_and(|key| key.eq_ignore_ascii_case(token))
        }
    }

    pub(super) fn choose(&mut self, token: &str) {
        if let Some(i) = MODIFIERS.iter().position(|&m| m == token) {
            if self.main.as_deref().is_some_and(single) {
                self.main = None;
            }
            self.modifiers[i] = !self.modifiers[i];
        } else {
            if self.selected(token) {
                return;
            }
            if single(token) {
                self.modifiers.fill(false);
            }
            self.main = Some(token.to_owned());
        }
        self.original = None;
    }

    // Preserve even legacy modifier-only chords until the user changes a key.
    // New chords need a main key, or one explicit left/right modifier.
    pub(super) fn shortcut(&self) -> Option<String> {
        if let Some(original) = &self.original {
            return Some(original.clone());
        }
        let main = self.main.as_deref()?;
        let mut keys = MODIFIERS
            .into_iter()
            .zip(self.modifiers)
            .filter_map(|(key, active)| active.then_some(key))
            .collect::<Vec<_>>();
        keys.push(main);
        Some(keys.join("+"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reselecting_the_main_key_preserves_the_original_until_an_edit() {
        let original = "control + Meta + escape";
        let mut draft = Selection::new(original);
        assert!(draft.selected("Ctrl") && draft.selected("Win") && draft.selected("Esc"));
        draft.choose("Esc");
        assert_eq!(draft.shortcut().as_deref(), Some(original));
        draft.choose("F20");
        assert_eq!(draft.shortcut().as_deref(), Some("Ctrl+Win+F20"));
        draft.choose("Ctrl");
        assert_eq!(draft.shortcut().as_deref(), Some("Win+F20"));
        for existing in [
            "Ctrl+Alt",
            "Ctrl+F24",
            "Insert",
            "BrowserBack",
            "Alt+return",
            "RShift",
            "NumEnter",
        ] {
            assert_eq!(
                Selection::new(existing).shortcut().as_deref(),
                Some(existing)
            );
        }
    }

    #[test]
    fn standalone_keys_clear_chords_and_cannot_be_combined() {
        let mut draft = Selection::new("Ctrl+");
        assert_eq!(draft.shortcut(), None);
        draft.choose("Alt");
        assert_eq!(draft.shortcut(), None);
        draft.choose("Num1");
        assert_eq!(draft.shortcut().as_deref(), Some("Alt+Num1"));
        assert!(!draft.selected("1"));
        draft.choose("RCtrl");
        assert_eq!(draft.shortcut().as_deref(), Some("RCtrl"));
        assert!(!draft.selected("Alt") && !draft.selected("Ctrl"));
        draft.choose("Shift");
        assert!(!draft.selected("RCtrl"));
        assert_eq!(draft.shortcut(), None);
        draft.choose("K");
        assert_eq!(draft.shortcut().as_deref(), Some("Shift+K"));
    }

    #[test]
    fn a_pair_of_physical_modifiers_does_not_preselect_the_last_one() {
        for (pair, last) in [("LCtrl+RAlt", "RAlt"), ("LWin+RWin", "RWin")] {
            let mut draft = Selection::new(pair);
            assert!(pair.split('+').all(|key| !draft.selected(key)));
            assert_eq!(draft.shortcut().as_deref(), Some(pair));
            draft.choose(last);
            assert_eq!(draft.shortcut().as_deref(), Some(last));
            assert!(draft.selected(last));
        }
    }

    #[test]
    fn legacy_modifier_chords_stay_intact_until_the_first_choice() {
        let mut draft = Selection::new("Ctrl+Alt");
        assert!(!draft.selected("Ctrl") && !draft.selected("Alt"));
        assert_eq!(draft.shortcut().as_deref(), Some("Ctrl+Alt"));
        draft.choose("K");
        assert_eq!(draft.shortcut().as_deref(), Some("K"));
    }

    #[test]
    fn preview_uses_the_keycaps_and_distinguishes_keypad_tokens() {
        let layout = [("Y", ("Z", "Ž".to_owned()))].into();
        assert_eq!(preview("ctrl+LEFT", &layout), "Ctrl+←");
        assert_eq!(preview("ALT+BACKSPACE", &layout), "Alt+⌫");
        assert_eq!(preview("control+z", &layout), "Ctrl+Ž");
        assert_eq!(preview("1", &layout), "1");
        assert_eq!(preview("num1", &layout), "数字键盘 1");
        assert_eq!(preview("rshift", &layout), "右侧 Shift");
    }

    #[test]
    fn standalone_modifiers_fit_their_labels_in_both_languages() {
        for token in SINGLE.split_whitespace() {
            assert_eq!(key_metrics(token, false).0, 52.);
        }
        // Rounded-up Segoe UI Semibold widths at 12 px, plus border and padding.
        for (key, text) in [
            ("RWin", 55.),
            ("RAlt", 48.),
            ("RShift", 58.),
            ("RCtrl", 52.),
        ] {
            let (width, size) = key_metrics(key, true);
            assert_eq!(size, 12.);
            assert!(width >= text + 4., "{key}: {width}");
        }
    }

    #[test]
    fn rows_fit_without_wrapping_and_each_key_can_be_saved() {
        let mut tokens = std::collections::BTreeSet::new();
        for (rows, limit) in [
            (MAIN, 506.),
            (NAVIGATION, 329.),
            (EXTENDED, 329.),
            (KEYPAD, 153.),
            (&[SINGLE][..], 506.),
        ] {
            for row in rows {
                for is_english in [false, true] {
                    let total = row
                        .split_whitespace()
                        .map(|key| key_metrics(key, is_english).0 + 3.)
                        .sum::<f32>()
                        - 3.;
                    assert!(total <= limit, "{row}: {total}, English={is_english}");
                }
                for key in row.split_whitespace() {
                    if key == "SingleFn" {
                        continue;
                    }
                    assert!(tokens.insert(key), "{key}");
                    let mut draft = Selection::default();
                    draft.choose("Ctrl");
                    draft.choose(key);
                    assert!(valid_shortcut(&draft.shortcut().unwrap()), "{key}");
                }
            }
        }
        assert_eq!(printable().count(), 47);
        assert_eq!(tokens.len(), 109);
    }
}
