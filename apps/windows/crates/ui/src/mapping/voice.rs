//! Keep the hold and tap drafts independent of the currently active shortcut.
use super::*;
use gpui_kit::component::radio::Radio;
mod picker;

pub(super) struct VoiceDraft {
    mic: bool,
    // Keep the selected mode if the user tries the remote mic and switches
    // back to the computer mic before saving.
    preferred_tap: bool,
    hold: Entity<InputState>,
    tap: Entity<InputState>,
}

fn tap_selected(remote: &Remote, mic: bool, preferred_tap: bool) -> bool {
    !remote.supports_voice_hold() || (preferred_tap && remote.voice_tap_available(mic))
}

fn apply_voice(s: &mut Settings, mic: bool, preferred_tap: bool, hold: String, tap: String) {
    // Use the same active/alternate swap as the guide. Older settings without
    // a separate alternate shortcut remain shared until one field is edited.
    let toggle = tap_selected(s.remote(), mic, preferred_tap);
    s.set_remote_microphone(mic);
    let r = s.current_mut();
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
            preferred_tap: r.voice_toggle,
            hold,
            tap,
        }
    }

    pub(super) fn incomplete(&self, cx: &App) -> bool {
        [&self.hold, &self.tap]
            .into_iter()
            .any(|field| !valid_shortcut(field.read(cx).value().trim()))
    }

    pub(super) fn apply(&self, s: &mut Settings, cx: &App) {
        apply_voice(
            s,
            self.mic,
            self.preferred_tap,
            self.hold.read(cx).value().trim().to_owned(),
            self.tap.read(cx).value().trim().to_owned(),
        );
    }
}

fn shortcut_hint(remote: &Remote, mic: bool) -> &'static str {
    if !remote.supports_voice_hold() {
        tr(
            "只需将点按快捷键设为与听写工具中的按键一致。",
            "Only the tap shortcut needs to match your dictation app.",
        )
    } else if !remote.voice_tap_available(mic) {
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
        let can_tap = remote.voice_tap_available(draft.mic);
        let can_hold = remote.supports_voice_hold();
        let selected_tap = tap_selected(remote, draft.mic, draft.preferred_tap);
        let mic_note = if draft.mic {
            tr(
                "请在输入法或听写工具中选择与「连接与语音」页接收设备配对的录音端。",
                "In your dictation app, select the mic paired with the receiver.",
            )
        } else if !self.readiness().output_ready {
            tr(
                "若要使用遥控器麦克风，请先在「连接与语音」中选择接收设备。",
                "First choose a receiver under Connection & Voice.",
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
                "使用遥控器麦克风时，{} 仅支持长按模式。关闭后可使用点按模式。",
                "{} only supports hold mode with its microphone on. Turn it off to use tap mode.",
                remote.display_name()
            )
        } else if draft.mic {
            tr("Chromecast 点按收音为实验性功能。\n首次使用请确认松手后仍能收音，不兼容时可切回长按模式。", "Tap mode on Chromecast is experimental.\nCheck that recording continues after release. If it stops, use hold mode.").to_owned()
        } else {
            tr("请与输入法的点按快捷键保持一致。松手后若无法继续收音，可切回长按模式。", "Match the tap shortcut in your input method. If recording stops on release, use hold mode.").to_owned()
        };
        let cards = [(false, &draft.hold), (true, &draft.tap)]
            .into_iter()
            .map(|(tap, field)| {
                let title = if tap { tr("点按模式", "Tap") } else { tr("长按模式", "Hold") };
                let disabled = if tap { !can_tap } else { !can_hold };
                let detail = if tap && disabled {
                    tr("可以预存使用电脑麦克风时的点按快捷键。", "You can save a tap shortcut for use with your computer’s mic.")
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
                    .checked(selected_tap == tap)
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
                            draft.preferred_tap = tap;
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
                        let reason = if tap {
                            tr("使用遥控器麦克风时不可用", "Unavailable with the remote mic")
                        } else {
                            tr("此遥控器不可用", "Unavailable on this remote")
                        };
                        d.child(caption(reason, cx).font_weight(FontWeight::NORMAL))
                    }))
                    .child(caption(detail, cx).line_height(px(16.)));
                // Both shortcuts remain editable even when one mode is unavailable.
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
                    .child(shortcut_hint(remote, draft.mic)),
            )
            .child(
                row().gap(px(12.)).child(microphone).child(
                    caption(mic_note, cx)
                        .line_height(px(16.))
                        .min_w(px(0.))
                        .flex_1(),
                ),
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
            for mic in [true, false] {
                let hint = shortcut_hint(remote, mic);
                if remote.is_g10() {
                    assert!(hint.contains(tr("点按", "tap")));
                    assert!(!hint.contains(tr("长按", "hold")));
                    assert!(tap_selected(remote, mic, false));
                } else if !mic || remote.supports_mic_toggle() {
                    assert!(hint.contains(tr("两种", "both")));
                } else {
                    assert!(hint.contains(tr("长按", "hold")));
                    assert!(!hint.contains(tr("点按", "tap")));
                }
            }
        }
    }

    #[test]
    fn xiaomi_mic_changes_only_override_tap_while_the_remote_mic_is_on() {
        for id in ["xiaomi-rc001", "xiaomi-rc003-ms"] {
            let mut s = Settings {
                selected_remote: id.into(),
                ..Settings::default()
            };
            let remote = s.remote();
            let preferred_tap = true;
            assert!(!tap_selected(remote, false, false));
            for mic in [false, true, false] {
                assert_eq!(tap_selected(remote, mic, preferred_tap), !mic);
                apply_voice(
                    &mut s,
                    mic,
                    preferred_tap,
                    "RCtrl".into(),
                    "LAlt+LCtrl".into(),
                );
                let r = s.current();
                assert_eq!(r.remote_mic, mic);
                assert_eq!(r.voice_toggle, !mic);
                assert_eq!(r.voice_shortcut, if mic { "RCtrl" } else { "LAlt+LCtrl" });
                assert_eq!(r.voice_shortcut_for(false), "RCtrl");
                assert_eq!(r.voice_shortcut_for(true), "LAlt+LCtrl");
                assert!(!r.sync_wechat());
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
        apply_voice(
            &mut s,
            false,
            true,
            "Ctrl+Alt+V".into(),
            "Ctrl+Alt+V".into(),
        );
        assert!(s.current().alternate_voice_shortcut.is_none());
        apply_voice(&mut s, false, true, "Ctrl+Alt+V".into(), "Ctrl+F9".into());
        assert_eq!(s.current().voice_shortcut, "Ctrl+F9");
        assert_eq!(
            s.current().alternate_voice_shortcut.as_deref(),
            Some("Ctrl+Alt+V")
        );
        apply_voice(&mut s, false, false, "Ctrl+F8".into(), "Esc".into());
        let r = s.current_mut();
        assert_eq!(r.voice_shortcut, "Ctrl+F8");
        assert_eq!(r.alternate_voice_shortcut.as_deref(), Some("Esc"));
        r.set_voice_toggle(true);
        assert_eq!(r.voice_shortcut, "Esc");
        assert_eq!(r.alternate_voice_shortcut.as_deref(), Some("Ctrl+F8"));
    }
}
