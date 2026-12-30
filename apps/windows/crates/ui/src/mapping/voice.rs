//! Keep the hold and tap drafts independent of the currently active shortcut.
use super::*;
use gpui_kit::component::radio::Radio;
mod picker;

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
        active: Entity<InputState>,
        changes: &mut Vec<gpui_kit::Subscription>,
        w: &mut Window,
        cx: &mut Context<Dashboard>,
    ) -> Self {
        let alternate = r.voice_shortcut_for(!r.voice_toggle).to_owned();
        let other = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder(tr("例如 Ctrl+Alt+V", "e.g. Ctrl+Alt+V"))
                .default_value(alternate)
        });
        changes.push(watch_input(&other, cx));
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

fn shortcut_hint(remote: &Remote) -> &'static str {
    if !remote.supports_voice_hold() {
        tr(
            "只需将点按快捷键设为与听写工具中的按键一致。",
            "Only the tap shortcut needs to match your dictation app.",
        )
    } else if !remote.supports_mic_toggle() {
        tr(
            "请将长按快捷键设为与语音工具相同的按键。",
            "Match the hold shortcut to your dictation app.",
        )
    } else {
        tr(
            "两种模式分别绑定快捷键，请与语音工具的设置保持一致。",
            "Each mode has its own shortcut. Match both to your dictation app.",
        )
    }
}

impl Dashboard {
    pub(super) fn voice_cards(&self, draft: &VoiceDraft, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let remote = self.settings.remote();
        let can_tap = remote.supports_mic_toggle();
        let can_hold = remote.supports_voice_hold();
        let mic_note = if draft.mic {
            tr(
                "请在输入法或听写工具中选择与「连接与语音」页接收设备配对的录音端。",
                "In your dictation app, select the recording device paired with the receiver under Connection & Voice.",
            )
        } else if !self.readiness().output_ready {
            tr(
                "若要使用遥控器麦克风，请先在「连接与语音」中选择接收设备。",
                "To use the remote mic, choose a receiver under Connection & Voice first.",
            )
        } else {
            tr(
                "请在输入法或听写工具中选择电脑上的麦克风。",
                "In your dictation app, select your computer’s microphone.",
            )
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
                    this.tools = Default::default();
                    cx.notify();
                }
            }));
        let tip = if !can_hold {
            tr_format!(
                "{} 无法可靠报告松手，语音键仅支持点按模式。",
                "{} may miss button releases. Only tap mode is available.",
                remote.display_name()
            )
        } else if !can_tap {
            tr_format!(
                "{} 使用任一麦克风都只支持长按模式。",
                "{} supports only hold mode with either mic.",
                remote.display_name()
            )
        } else if draft.mic {
            tr("Chromecast 点按收音为实验性功能。\n首次使用请确认松手后仍能收音，不兼容时可切回长按模式。", "Tap mode on Chromecast is experimental.\nCheck that recording continues after release. If it stops, use hold mode.").to_owned()
        } else {
            tr("点按模式需与输入法的点按快捷键一致。首次使用请确认松手后仍能收音，不兼容时可切回长按模式。", "Match the tap shortcut in your input method. Check that recording continues after release. If it stops, use hold mode.").to_owned()
        };
        let cards = [(false, &draft.hold), (true, &draft.tap)]
            .into_iter()
            .map(|(tap, field)| {
                let title = if tap { tr("点按模式", "Tap") } else { tr("长按模式", "Hold") };
                let disabled = if tap { !can_tap } else { !can_hold };
                let detail = if tap && disabled {
                    tr("此型号不支持点按开始或结束听写。", "This remote cannot start or stop dictation with a tap.")
                } else if tap {
                    tr("按一次开始说话，再按语音键结束，也可按其他遥控器按键结束。", "Press Voice to start. Press it again or press another remote button to stop.")
                } else if disabled {
                    tr("可以预存长按快捷键，但此遥控器不会触发它。", "You can save a hold shortcut, but this remote won’t trigger it.")
                } else if draft.mic {
                    tr("按住说话，松手结束。尾音排空后释放快捷键。", "Hold to speak and release to stop. The shortcut stays active until the last audio plays.")
                } else {
                    tr("按住说话，松手结束。", "Hold to speak and release to stop.")
                };
                let id = usize::from(tap);
                let select = Radio::new(("voice-mode", id))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .label(title)
                    .checked(draft.toggle == tap)
                    .disabled(disabled)
                    .on_change(cx.listener(move |this, _, _, cx| {
                        if disabled {
                            return;
                        }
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
                let card = column()
                    .gap(px(8.))
                    .p(px(10.))
                    .rounded(px(6.))
                    .bg(t.muted.opacity(0.8))
                    .child(row().justify_between().child(select).when(disabled, |d| {
                        d.child(caption(tr("此遥控器不可用", "Unavailable on this remote"), cx).font_weight(FontWeight::NORMAL))
                    }))
                    .child(caption(detail, cx).line_height(px(16.)));
                if tap && disabled {
                    return card;
                }
                // The G10 keeps an editable hold shortcut even though it only triggers taps.
                card.child(self.voice_picker(tap, Some(field), cx)).child(
                    caption(
                        if tap {
                            tr("选择一个按键，或两个不同按键的组合。", "Choose one key or two different keys.")
                        } else if disabled {
                            tr("无需修改此快捷键。", "You can leave this shortcut unchanged.")
                        } else {
                            tr("选择一个按键。", "Choose one key.")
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
                    .child(shortcut_hint(remote)),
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
    fn voice_instructions_only_require_supported_modes() {
        for remote in remotes() {
            let hint = shortcut_hint(remote);
            if remote.is_g10() {
                assert!(hint.contains(tr("点按", "tap")));
                assert!(!hint.contains(tr("长按", "hold")));
            } else if remote.supports_mic_toggle() {
                assert!(hint.contains(tr("两种", "both")));
            } else {
                assert!(hint.contains(tr("长按", "hold")));
                assert!(!hint.contains(tr("点按", "tap")));
            }
        }
    }

    #[test]
    fn voice_edit_preserves_the_other_mode_even_for_legacy_settings() {
        let mut s = Settings {
            selected_remote: "google-g9n9n".into(),
            ..Settings::default()
        };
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
