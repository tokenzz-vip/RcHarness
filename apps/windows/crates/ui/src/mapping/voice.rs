//! Keep the hold and tap drafts independent of the currently active shortcut.
use super::*;
use gpui_kit::component::radio::Radio;

pub(super) struct VoiceDraft {
    mic: bool,
    toggle: bool,
    hold: Entity<InputState>,
    tap: Entity<InputState>,
}

fn apply_voice(r: &mut RemoteSettings, mic: bool, toggle: bool, hold: String, tap: String) {
    // Use the same active/alternate swap as the guide. Older settings without
    // a separate alternate shortcut remain shared until one field is edited.
    r.remote_mic = mic;
    for (mode, value) in [(false, hold), (true, tap)] {
        r.set_voice_toggle(mode);
        r.set_voice_shortcut(value);
    }
    r.set_voice_toggle(toggle);
}

impl VoiceDraft {
    pub(super) fn new(
        r: &RemoteSettings,
        edit: &mut Edit,
        w: &mut Window,
        cx: &mut Context<Dashboard>,
    ) -> Self {
        let alternate = r
            .alternate_voice_shortcut
            .as_ref()
            .unwrap_or(&r.voice_shortcut)
            .clone();
        let other = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("例如 Ctrl+Alt+V")
                .default_value(alternate)
        });
        edit._changes.push(watch_input(&other, cx));
        let active = edit.value.clone();
        let (hold, tap) = if r.voice_toggle {
            (other, active)
        } else {
            (active, other)
        };
        Self {
            mic: r.remote_mic,
            toggle: r.voice_toggle,
            hold,
            tap,
        }
    }

    pub(super) fn incomplete(&self, cx: &App) -> bool {
        [&self.hold, &self.tap]
            .into_iter()
            .any(|field| !valid_shortcut(field.read(cx).value().trim()))
    }

    pub(super) fn apply(&self, r: &mut RemoteSettings, cx: &App) {
        apply_voice(
            r,
            self.mic,
            self.toggle,
            self.hold.read(cx).value().trim().to_owned(),
            self.tap.read(cx).value().trim().to_owned(),
        );
    }
}

impl Dashboard {
    pub(super) fn voice_cards(&self, draft: &VoiceDraft, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let remote = self.settings.remote();
        let available = !draft.mic || remote.supports_mic_toggle();
        let mic_note = if draft.mic {
            "开启后使用遥控器麦克风，语音工具请选择对应的回环录音端。"
        } else if !self.readiness().output_ready {
            "若要使用遥控器麦克风，请先在「连接与语音」中选择接收设备。"
        } else {
            "关闭后使用其他麦克风，需在语音工具内做调整。"
        };
        // Reuse the same microphone control as setup, replacing its immediate
        // change handler so that Cancel leaves both audio and bindings intact.
        let microphone = self
            .remote_microphone(cx)
            .checked(draft.mic)
            .disabled(self.tone_pending() || !draft.mic && !self.readiness().output_ready)
            .on_change(cx.listener(move |this, on, _, cx| {
                if let Some(Edit {
                    mode: Mode::Voice(draft),
                    ..
                }) = &mut this.edit
                {
                    draft.mic = *on;
                    if *on && !remote.supports_mic_toggle() {
                        draft.toggle = false;
                    }
                    this.tools = Default::default();
                    cx.notify();
                }
            }));
        let tip = if !available {
            format!(
                "使用遥控器麦克风时，{} 仅支持长按模式。关闭后可使用点按模式。",
                remote.short_name
            )
        } else if draft.mic {
            "Chromecast 点按收音为实验性功能。\n首次使用请确认松手后仍能收音，不兼容时可切回长按模式。".to_owned()
        } else {
            "点按模式需与输入法的点按快捷键一致。\n首次使用请确认松手后仍能收音，不兼容时可切回长按模式。".to_owned()
        };
        let cards = [(false, &draft.hold), (true, &draft.tap)]
            .into_iter()
            .map(|(tap, field)| {
                let title = if tap { "点按模式" } else { "长按模式" };
                let detail = if tap {
                    "按一次开始说话，再按语音键结束，也可按其他遥控器按键结束。"
                } else if draft.mic {
                    "按住说话，松手结束。尾音排空后释放快捷键。"
                } else {
                    "按住说话，松手结束。"
                };
                let disabled = tap && !available;
                let id = usize::from(tap);
                let select = Radio::new(("voice-mode", id))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .label(title)
                    .checked(draft.toggle == tap)
                    .disabled(disabled)
                    .on_change(cx.listener(move |this, _, _, cx| {
                        if let Some(Edit {
                            mode: Mode::Voice(draft),
                            ..
                        }) = &mut this.edit
                        {
                            draft.toggle = tap;
                            this.tools = Default::default();
                            cx.notify();
                        }
                    }));
                column()
                    .gap(px(8.))
                    .p(px(10.))
                    .rounded(px(6.))
                    .bg(t.muted.opacity(0.8))
                    .child(row().justify_between().child(select).when(disabled, |d| {
                        d.child(caption("此遥控器不可用", cx).font_weight(FontWeight::NORMAL))
                    }))
                    .child(caption(detail, cx).line_height(px(16.)))
                    .child(
                        row()
                            .child(
                                div().flex_1().min_w(px(0.)).child(
                                    Input::new(field)
                                        .text_size(px(CAPTION_SIZE))
                                        .font_weight(FontWeight::MEDIUM)
                                        .aria_label(if tap {
                                            "点按快捷键"
                                        } else {
                                            "长按快捷键"
                                        }),
                                ),
                            )
                            .child(self.shortcut_tools(field, id, cx)),
                    )
                    .children(self.recording_hint(field, cx))
                    .child(
                        caption(
                            if tap {
                                "设置语音工具的点按快捷键。"
                            } else {
                                "设置语音工具的按住说话快捷键。"
                            },
                            cx,
                        )
                        .line_height(px(16.)),
                    )
            });
        column()
            .gap(px(16.))
            .child(
                div()
                    .text_size(px(BODY_SIZE))
                    .line_height(px(17.))
                    .text_color(t.muted_foreground)
                    .child("两种模式分别绑定快捷键，请与语音工具的设置保持一致。"),
            )
            .child(
                row()
                    .gap(px(12.))
                    .child(microphone)
                    .child(caption(mic_note, cx).line_height(px(16.)).flex_1()),
            )
            .children(cards)
            .child(caption(tip, cx).line_height(px(16.)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_edit_preserves_the_other_mode_even_for_legacy_settings() {
        let mut s = Settings::default();
        let r = s.current_mut();
        r.voice_shortcut = "Ctrl+Alt+V".into();
        r.alternate_voice_shortcut = None;
        apply_voice(r, false, true, "Ctrl+Alt+V".into(), "Ctrl+Alt+V".into());
        assert!(r.alternate_voice_shortcut.is_none());
        apply_voice(r, false, true, "Ctrl+Alt+V".into(), "Ctrl+F9".into());
        assert_eq!(r.voice_shortcut, "Ctrl+F9");
        assert_eq!(r.alternate_voice_shortcut.as_deref(), Some("Ctrl+Alt+V"));
        apply_voice(r, false, false, "Ctrl+F8".into(), "Esc".into());
        assert_eq!(r.voice_shortcut, "Ctrl+F8");
        assert_eq!(r.alternate_voice_shortcut.as_deref(), Some("Esc"));
        r.set_voice_toggle(true);
        assert_eq!(r.voice_shortcut, "Esc");
        assert_eq!(r.alternate_voice_shortcut.as_deref(), Some("Ctrl+F8"));
    }
}
