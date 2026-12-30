//! Only the active editor receives these events. A key-down previews a
//! candidate. No field changes until the full chord has been released.
use super::*;
use gpui_kit::{KeyUpEvent, Modifiers, ModifiersChangedEvent};

#[derive(Default)]
pub(super) struct Capture {
    down: usize,
    single: Option<&'static str>,
    multiple_modifiers: bool,
    candidate: Option<String>,
    error: Option<&'static str>,
}

fn chord(key: &str, modifiers: Modifiers) -> Option<String> {
    let mut keys: Vec<_> = [
        (modifiers.control, "Ctrl"),
        (modifiers.alt, "Alt"),
        (modifiers.shift, "Shift"),
        (modifiers.platform, "Win"),
    ]
    .into_iter()
    .filter_map(|(active, name)| active.then_some(name))
    .collect();
    let key = match key {
        "back" => "BrowserBack".into(),
        "forward" => "BrowserForward".into(),
        k => keyboard::canonical(&k.to_ascii_uppercase()).to_owned(),
    };
    keys.push(&key);
    let value = keys.join("+");
    valid_shortcut(&value).then_some(value)
}

impl Capture {
    fn press(&mut self, key: &str, modifiers: Modifiers) {
        self.single = None;
        self.down += 1;
        if self.down > 1 || self.candidate.is_some() {
            self.error = Some(tr(
                "一次只能录制一个主键，请松开后重试。",
                "Record one main key at a time. Release the keys and try again.",
            ));
        } else if self.error.is_none() {
            self.candidate = chord(key, modifiers);
            if self.candidate.is_none() {
                self.error = Some(tr(
                    "暂不支持这个键，请重新录制或手动输入。",
                    "Unsupported key. Try again or type the shortcut manually.",
                ));
            }
        }
    }

    fn modifiers(&mut self, modifiers: Modifiers, side: Option<&'static str>) -> Option<String> {
        if modifiers.modified() {
            self.multiple_modifiers |= modifiers.number_of_modifiers() != 1;
            if !self.multiple_modifiers && self.down == 0 && self.candidate.is_none() {
                self.single = side;
            } else {
                self.single = None;
            }
        }
        self.finish(modifiers)
    }

    fn release(&mut self, modifiers: Modifiers) -> Option<String> {
        self.down = self.down.checked_sub(1)?;
        self.finish(modifiers)
    }

    fn finish(&mut self, modifiers: Modifiers) -> Option<String> {
        if self.down != 0 || modifiers.modified() {
            return None;
        }
        let attempt = std::mem::take(self);
        if attempt.error.is_some() {
            return None;
        }
        attempt
            .candidate
            .or_else(|| attempt.single.map(str::to_owned))
    }

    fn hint(&self) -> (String, bool) {
        if let Some(error) = self.error {
            (error.to_owned(), true)
        } else if let Some(keys) = self.candidate.as_deref().or(self.single) {
            (
                tr_format!(
                    "已识别 {}，请松开按键。",
                    "Detected {}. Release the keys.",
                    display(keys)
                ),
                true,
            )
        } else {
            (
                tr(
                    "请按下并松开快捷键，离开窗口将取消录制。",
                    "Press and release the shortcut. Leaving this window cancels recording.",
                )
                .into(),
                false,
            )
        }
    }
}

impl Dashboard {
    // Recording claims the dashboard focus handle. A different input in
    // this window must receive its own keys even before on_blur is delivered.
    fn recording_active(&mut self, w: &Window, cx: &mut Context<Self>) -> bool {
        if self.tools.recording().is_none() {
            return false;
        }
        if !w.is_window_active() || !self.focus.is_focused(w) {
            self.tools.stop();
            cx.notify();
            return false;
        }
        true
    }

    pub(super) fn recording_hint(
        &self,
        field: &Entity<InputState>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if self.tools.recording.as_ref() != Some(&field.downgrade()) {
            return None;
        }
        let (hint, retry) = self.tools.capture.hint();
        Some(
            row()
                .child(caption(hint, cx).text_color(cx.theme().ring).flex_1())
                .when(retry, |r| {
                    r.child(
                        Button::new("retry-recording")
                            .small()
                            .sized_label(tr("重新录制", "Try again"), CAPTION_SIZE)
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.tools.capture = Capture::default();
                                this.focus.focus(w, cx);
                                cx.notify();
                            })),
                    )
                }),
        )
    }

    pub(crate) fn record_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.recording_active(w, cx) {
            return;
        }
        cx.stop_propagation();
        w.prevent_default();
        if !event.is_held {
            self.tools
                .capture
                .press(&event.keystroke.key, event.keystroke.modifiers);
            cx.notify();
        }
    }

    pub(crate) fn record_key_up(
        &mut self,
        event: &KeyUpEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.recording_active(w, cx) {
            return;
        }
        cx.stop_propagation();
        w.prevent_default();
        let value = self.tools.capture.release(event.keystroke.modifiers);
        self.apply_recording(value, w, cx);
    }

    pub(crate) fn record_modifiers(
        &mut self,
        event: &ModifiersChangedEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.recording_active(w, cx) {
            return;
        }
        let side = if event.modifiers.number_of_modifiers() == 1 {
            keyboard_layout::single_modifier()
        } else {
            None
        };
        let value = self.tools.capture.modifiers(event.modifiers, side);
        self.apply_recording(value, w, cx);
    }

    fn apply_recording(&mut self, value: Option<String>, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(value) = value
            && let Some(field) = self.tools.recording()
        {
            self.tools.stop();
            field.update(cx, |input, cx| input.set_value(value, w, cx));
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_commits_on_last_release_in_either_order() {
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        let none = Modifiers::none();
        let mut capture = Capture::default();
        assert_eq!(capture.modifiers(ctrl, Some("RCtrl")), None);
        capture.press("v", ctrl);
        assert_eq!(capture.release(ctrl), None);
        assert_eq!(capture.modifiers(none, None).as_deref(), Some("Ctrl+V"));
        capture.press("enter", ctrl);
        assert_eq!(capture.modifiers(none, None), None);
        assert_eq!(capture.release(none).as_deref(), Some("Ctrl+Enter"));
        assert_eq!(capture.release(none), None);
    }

    #[test]
    fn extra_main_keys_and_modifier_pairs_do_not_commit_a_partial_chord() {
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        let both = Modifiers {
            shift: true,
            ..ctrl
        };
        let none = Modifiers::none();
        let mut capture = Capture::default();
        assert_eq!(capture.modifiers(both, None), None);
        assert_eq!(capture.modifiers(ctrl, Some("RCtrl")), None);
        assert_eq!(capture.modifiers(none, None), None);
        capture.press("c", ctrl);
        capture.press("v", ctrl);
        assert!(capture.hint().0.contains("一个主键"));
        assert_eq!(capture.release(ctrl), None);
        assert_eq!(capture.release(ctrl), None);
        assert_eq!(capture.modifiers(none, None), None);
        assert_eq!(capture.modifiers(ctrl, Some("RCtrl")), None);
        assert_eq!(capture.modifiers(none, None).as_deref(), Some("RCtrl"));
    }

    #[test]
    fn cancelled_attempts_do_not_leak_into_the_next_recording() {
        let mut tools = Tools::default();
        let none = Modifiers::none();
        tools.capture.press("escape", none);
        tools.stop();
        assert_eq!(tools.capture.release(none), None);
        tools.capture.press("menu", none);
        assert_eq!(tools.capture.release(none), None);
        tools.capture.press("back", none);
        assert_eq!(tools.capture.release(none).as_deref(), Some("BrowserBack"));
        tools.capture.press("escape", none);
        assert_eq!(tools.capture.release(none).as_deref(), Some("Esc"));
    }
}
