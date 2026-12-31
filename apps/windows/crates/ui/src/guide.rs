//! First run and repeatable hardware checks. The guide takes over routing
//! while it is visible, including when a completed installation is rechecked.
use super::*;
use GuideStep::*;
use connection::{Symbol, badge, card, form_caption, form_checkbox};
use gpui_kit::component::{Disableable, Icon, scroll::ScrollableElement, switch::Switch};
use std::{fs, path::Path};

pub(super) fn resume(path: &Path) -> Setup {
    Setup::resume(&fs::read_to_string(path.with_extension("setup")).unwrap_or_default())
}

fn label(step: GuideStep) -> &'static str {
    match step {
        Welcome => tr("欢迎使用", "Welcome"),
        Access => tr("系统权限", "Permissions"),
        Remote => tr("连接遥控器", "Connect remote"),
        Audio => tr("麦克风设置", "Microphone"),
        Shortcut => tr("语音快捷键", "Voice shortcut"),
        Trial => tr("试用语音", "Test voice"),
        Finish => tr("设置完成", "Finish"),
    }
}

impl Dashboard {
    pub(super) fn readiness(&self) -> Readiness {
        let r = self.settings.current();
        Readiness {
            listening: self.runtime.listening(),
            connected: self.runtime.connected,
            needs_audio: r.remote_mic || self.guide.as_ref().is_some_and(|g| g.awaiting_receiver),
            voice_ready: self.runtime.voice_ready,
            output_ready: self.selected_output().is_some(),
        }
    }

    pub(super) fn guide_input_lost(&mut self) {
        if let Some(g) = &mut self.guide {
            g.input_lost();
            self.edit = None;
            self.tools = Default::default();
        }
    }

    pub(super) fn guide_audio_lost(&mut self) {
        if let Some(g) = &mut self.guide
            && g.step > Audio
        {
            g.go_back(Audio);
            self.edit = None;
            self.tools = Default::default();
            self.cancel();
        }
    }

    pub(super) fn save_bookmark(&mut self) {
        if !self.settings.setup_done
            && let Some(g) = &self.guide
        {
            let file = self.path.with_extension("setup");
            if let Err(e) = fs::create_dir_all(file.parent().unwrap())
                .and_then(|_| fs::write(file, g.step.bookmark()))
            {
                self.notices.error(tr_format!(
                    "向导进度保存失败 · {e}",
                    "Couldn’t save setup progress · {e}"
                ));
            }
        }
    }

    pub(super) fn open_guide(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.guide.is_some() || self.feedback_busy(cx) {
            return;
        }
        self.cancel();
        // Like a fresh launch, reopening Setup selects key mapping. The
        // guide consumes ordinary keys until it is dismissed or completed.
        self.settings.mapping_enabled = true;
        self.navigate(Page::Connection, w, cx);
        self.guide = Some(if self.settings.setup_done {
            Setup::default()
        } else {
            resume(&self.path)
        });
        self.runtime.reconnect(&self.settings, self.guide.as_ref());
        cx.notify();
    }

    pub(super) fn pause_guide(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.save_bookmark();
        self.cancel();
        self.guide = None;
        self.refresh_foreground();
        self.runtime.reconnect(&self.settings, None);
        self.navigate(Page::Settings, w, cx);
    }

    fn guide_step(&mut self, back: Option<GuideStep>, w: &mut Window, cx: &mut Context<Self>) {
        let before = self.guide.as_ref().map(|g| g.step);
        self.poll_input();
        self.refresh_outputs(cx);
        let live = self.readiness();
        let testing = self.tone_pending();
        let Some(g) = &mut self.guide else { return };
        if Some(g.step) != before {
            cx.notify();
            return;
        }
        if let Some(step) = back {
            g.go_back(step);
        } else {
            if self.edit.is_some() || testing || !g.can_continue(live) {
                cx.notify();
                return;
            }
            if g.advance(live) {
                let mut next = self.settings.clone();
                next.setup_done = true;
                if let Err(e) = next.save(&self.path) {
                    self.notices
                        .error(tr_format!("保存失败 · {e}", "Save failed · {e}"));
                    cx.notify();
                    return;
                }
                self.cancel();
                self.guide = None;
                self.settings = next;
                self.refresh_foreground();
                self.runtime.reconnect(&self.settings, None);
                self.navigate(Page::Mapping, w, cx);
                return;
            }
        }
        let step = g.step;
        self.cancel();
        self.tools = Default::default();
        self.edit = None;
        self.runtime.pcm_received = false;
        if step <= Access {
            self.runtime.reconnect(&self.settings, self.guide.as_ref());
        }
        if step == Trial {
            // Trial statistics and the temporary permission to run the voice
            // shortcut never affect a paused installation or its statistics.
            let mut trial = Box::new(self.settings.clone());
            trial.mapping_enabled = true;
            self.trial = Some(trial);
        }
        self.save_bookmark();
        self.focus.focus(w, cx);
        cx.notify();
    }

    fn subtitle(&self, step: GuideStep) -> SharedString {
        let app = platform::display_name();
        match step {
            Welcome => {
                tr("用几步连接遥控器，配置按键和语音输入。你可以随时暂停，之后从设置中继续。", "Connect your remote and set up buttons and voice input. You can pause anytime and resume in Settings.").into()
            }
            Access => {
                tr_format!("逐项检查后返回{app}，状态会自动刷新。权限由 Windows 管理。", "Windows manages permissions. Return to {app} after each check to refresh the status.")
                    .into()
            }
            Remote => tr("选择手中的型号，在 Windows 蓝牙设置中完成配对，再按一下方向键。", "Choose your model, pair it in Windows Bluetooth settings, then press a direction button.").into(),
            Audio if self.readiness().needs_audio => {
                tr("把遥控器音频送到接收设备，再让语音应用使用同一个麦克风。", "Send remote audio to a receiver and choose the paired microphone in your dictation app.").into()
            }
            Audio => tr("在输入法或听写工具中选择收音设备。", "Choose the microphone in your input method or dictation app.").into(),
            Shortcut => {
                tr_format!("让{app}发送的快捷键与目标输入法或听写工具的语音快捷键保持一致。", "Use the same voice shortcut in {app} and your input method or dictation app.")
                    .into()
            }
            Trial => tr("打开目标应用的文本输入框，用遥控器说一句话。结束后返回这里确认结果。", "Click a text field in your app, dictate a short sentence with the remote, then return here to confirm the result.").into(),
            Finish => tr("连接和语音试用已确认。接下来可以使用默认按键，或为常用应用调整方案。", "Your remote and voice input are ready. Use the default buttons or customize profiles for your apps.").into(),
        }
    }

    fn blocking_hint(&self, g: &Setup) -> Option<&'static str> {
        let live = self.readiness();
        if g.can_continue(live) {
            return None;
        }
        if !live.listening {
            return Some(tr(
                "请检查系统权限，刷新遥控器输入状态。",
                "Check permissions and refresh the remote input status.",
            ));
        }
        if !live.connected || live.needs_audio && !live.voice_ready {
            return Some(if live.needs_audio {
                tr(
                    "等待当前遥控器的按键和语音连接，可返回连接步骤重新检查。",
                    "Waiting for button and voice connections. Return to Connect remote to check them.",
                )
            } else {
                tr(
                    "等待当前遥控器的按键连接。",
                    "Waiting for the remote’s button connection.",
                )
            });
        }
        if g.step == Remote {
            return None;
        }
        if live.needs_audio && !live.output_ready {
            return Some(tr(
                "请检查接收设备，刷新设备后重新选择。",
                "Check the receiver, refresh devices and select it again.",
            ));
        }
        (g.step >= Trial).then_some(tr(
            "请完成一次语音试用，并确认目标应用已正确收到文字。",
            "Complete the voice test and confirm that the text appeared in your app.",
        ))
    }

    fn choose_remote(&self, cx: &Context<Self>) -> Div {
        let choices = remotes()
            .iter()
            .map(|remote| (remote.display_name().to_owned(), remote.id.clone()))
            .collect();
        row()
            .child(tr("选择型号", "Model"))
            .child(library::shared_picker(
                Button::new("remote").flex_1().h(px(21.)),
                self.settings.remote().display_name().to_owned(),
                choices,
                cx,
                Self::select_remote,
            ))
    }

    fn check_remote(&self, g: &Setup, cx: &Context<Self>) -> Div {
        let remote = self.settings.remote();
        let (first, second, hint) = if remote.is_g10() {
            ("buttonA", "buttonB", connection::g10_pairing())
        } else if remote.supports("inputSource") {
            (
                "buttonB",
                "home",
                tr(
                    "同时长按约 3 秒，直到指示灯开始闪烁，再在蓝牙设置中选择遥控器并点击“连接”。",
                    "Hold both for about 3 seconds until the light flashes. Select the remote in Bluetooth settings and click Connect.",
                ),
            )
        } else {
            (
                "home",
                "menu",
                tr(
                    "保持同时长按，直到遥控器出现在蓝牙设置的设备列表中，再松开并选择对应设备。",
                    "Hold both until the remote appears in Bluetooth settings, then release and select it.",
                ),
            )
        };
        let chip = |key: &'static str| {
            row()
                .gap(px(5.))
                .child(mapping::symbol(key).size(px(14.)))
                .rounded(px(6.))
                .bg(cx.theme().foreground.opacity(0.06))
                .font_weight(FontWeight::SEMIBOLD)
                .px_2()
                .py(px(5.))
                .child(key_name(key))
        };
        let hardware = card(Symbol::Remote, tr("遥控器型号", "Remote model"), cx)
            .child(self.choose_remote(cx))
            .when(remote.display_name() != remote.model, |d| {
                d.child(form_caption(remote.model.clone(), cx))
            })
            .child(
                column()
                    .gap_2()
                    .child(
                        row()
                            .child(tr("蓝牙配对：同时长按", "To pair, hold"))
                            .child(chip(first))
                            .child(secondary("+", cx))
                            .child(chip(second)),
                    )
                    .child(form_caption(hint, cx)),
            )
            .child(
                row().child(self.bluetooth()).child(
                    self.form_button("reconnect", tr("重新连接", "Reconnect"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.restart(cx);
                        })),
                ),
            );
        let needs_audio = self.readiness().needs_audio;
        let mut checks = card(
            Symbol::Radio,
            tr("连接与按键检查", "Test connection and buttons"),
            cx,
        )
        .child(status(
            tr("按键连接", "Buttons"),
            self.runtime.connected,
            tr("待完成", "Pending"),
            cx,
        ))
        .when(!remote.is_g10() || needs_audio, |d| {
            d.child(status(
                if needs_audio {
                    tr("语音连接", "Voice")
                } else {
                    tr("语音连接（可选）", "Voice (optional)")
                },
                self.runtime.voice_ready,
                tr("待完成", "Pending"),
                cx,
            ))
            .child(form_caption(
                localize_status(&self.runtime.voice_status).to_owned(),
                cx,
            ))
        });
        if needs_audio && !self.runtime.voice_ready {
            checks = checks.child(self.remote_microphone(cx));
        }
        checks = checks.child(divider(cx));
        if g.tested.is_empty() {
            checks = checks.child(
                row()
                    .child(Symbol::Hand.icon(cx).text_color(cx.theme().foreground))
                    .child(
                        row()
                            .gap_0()
                            .child(tr("按一下", "Press "))
                            .child(emphasis(tr("非语音键", "any button except Voice"), cx))
                            .child(tr("，检查按键是否能被接收。", " to test input.")),
                    ),
            );
        } else {
            let keys: Vec<_> = g.tested.iter().map(|k| key_name(k)).collect();
            checks = checks.child(
                row()
                    .text_color(rgb(0x35c759))
                    .child(IconName::CircleCheck)
                    .child(tr_format!(
                        "已收到：{}",
                        "Received · {}",
                        keys.join(tr("、", ", "))
                    )),
            );
        }
        row()
            .items_start()
            .gap(px(24.))
            .child(
                div()
                    .flex()
                    .w(px(130.))
                    .h(px(396.))
                    .flex_shrink_0()
                    .justify_center()
                    .items_center()
                    .id("guide-remote")
                    .role(gpui_kit::Role::Image)
                    .aria_label(remote.display_name().to_owned())
                    .child(self.remote_art(90., 356., cx)),
            )
            .child(
                column()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(16.))
                    .child(hardware)
                    .child(checks.child(form_caption(
                        tr("此步骤中的按键仅用于检测，不执行已配置的动作。", "During this step, button presses only test input. Assigned actions stay off."),
                        cx,
                    ))),
            )
    }

    fn guide_body(&self, g: &Setup, cx: &Context<Self>) -> Div {
        let app = platform::display_name();
        let live = self.readiness();
        let r = self.settings.current();
        let group = column().gap(px(match g.step {
            Access => 24.,
            _ => 16.,
        }));
        let keyboard = || {
            self.form_button("keyboard", tr("打开键盘设置", "Keyboard settings"))
                .on_click(|_, _, cx| cx.open_url("ms-settings:typing"))
        };
        let tool_buttons = || {
            row()
                .gap(px(10.))
                .child(keyboard())
                .child(self.sound_settings(tr("系统声音设置", "Sound settings")))
        };
        match g.step {
            Welcome => group.child(card(Symbol::Remote, tr("用遥控器操作常用应用", "Control your favorite apps"), cx)
                .child(tr("方向键、确认键和自定义动作，让你在 ChatGPT、Claude、Cursor 等应用中切换对话、发送常用语。", "Use directions, OK and custom actions to switch chats and insert phrases in ChatGPT, Claude, Cursor and other apps."))
                .child(divider(cx))
                .child(row().child(Symbol::Shield.icon(cx)).child(tr("检查系统权限与设备连接", "Check permissions and connect the remote")))
                .child(row().child(Symbol::Microphone.icon(cx)).child(tr("选择麦克风与语音快捷键", "Choose a mic and voice shortcut")))
                .child(row().child(Symbol::Check.icon(cx)).child(tr("实际试用，再确认完成", "Test voice input and confirm the result"))))
                .child(card(Symbol::List, tr("开始前准备", "Before you start"), cx)
                    .child(self.choose_remote(cx))
                    .child(tr("准备好支持的蓝牙遥控器和一个语音输入工具。使用遥控器麦克风时，Windows 需要已有的回环设备。", "Have a supported Bluetooth remote and a dictation app ready. On Windows, the remote mic requires an installed loopback audio device."))
                    .child(secondary(tr_format!("{app}负责连接遥控器和输入工具，语音识别由你选择的输入法或听写工具完成。", "{app} connects your remote to your input method or dictation app, which transcribes your speech."), cx))),
            Access => group.child(
                row()
                    .child(div().id("microphone-label")
                        .child(tr("使用遥控器麦克风", "Use remote mic"))
                        .when(!self.tone_pending(), |d| d.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                            this.set_remote_microphone(!this.readiness().needs_audio, cx);
                        }))))
                    .child(Switch::new("microphone")
                        .accessibility_label(tr("使用遥控器麦克风", "Use remote mic"))
                        .checked(live.needs_audio)
                        .disabled(self.tone_pending())
                        .on_change(cx.listener(|this, checked, _, cx| this.set_remote_microphone(*checked, cx))))
            )
                .child(card(Symbol::Shield, tr("系统权限", "Permissions"), cx)
                .child(status(tr("遥控器输入监听", "Remote input"), live.listening, tr("未就绪", "Not ready"), cx).font_weight(FontWeight::MEDIUM))
                .when(!live.listening, |d| d.child(form_caption(localize_status(&self.runtime.input_status).to_owned(), cx)))
                .child(permission_row(tr("蓝牙", "Bluetooth"), "bluetooth", tr("打开蓝牙设置", "Bluetooth settings"), "ms-settings:bluetooth"))
                .child(form_caption(tr("请打开蓝牙。在 Windows 上，系统原生按键可能同时生效，权限更高的应用可能拒绝快捷键。", "Turn on Bluetooth. Windows may also handle some buttons directly. Apps running as administrator may block shortcuts."), cx))
                .child(divider(cx))
                .child(permission_row(tr("麦克风", "Microphone"), "privacy", tr("打开麦克风设置", "Microphone settings"), "ms-settings:privacy-microphone"))
                .child(form_caption(self.permission_hint(), cx)))
                .child(row().child(self.form_button("refresh-permissions", tr("刷新权限状态", "Refresh permissions"))
                    .on_click(cx.listener(|this,_,_,cx| { this.refresh_outputs(cx); this.restart(cx); }))))
                .child(row().child(Symbol::Info.icon(cx)).child(secondary(tr_format!("如果仍收不到按键，请退出并重新打开{app}，向导会保留进度。", "Still no input? Quit and reopen {app}. Your progress is saved."), cx))),
            Remote => group.child(self.check_remote(g, cx)),
            Audio if live.needs_audio => group.child(self.microphone_panel(cx))
                .child(card(Symbol::Wave, tr("选择接收设备", "Choose a receiver"), cx)
                    .child(self.receiver(cx))
                    .child(self.remote_microphone(cx))
                    .child(self.test_controls(cx))),
            Audio => group.child(card(Symbol::Microphone, tr("选择麦克风", "Choose a microphone"), cx)
                    .child(tr("请在语音工具中选择要使用的麦克风。", "Select your preferred mic in your dictation app."))
                    .child(tool_buttons())),
            Shortcut => group.child(self.voice_shortcut(cx))
                .child(card(Symbol::List, tr("在输入工具中检查", "Check your dictation app"), cx)
                    .child(row().gap_0().child(tr("1. 打开", "1. Open voice settings in your ")).child(emphasis(tr("输入法", "input method"), cx)).child(tr("或听写工具的语音设置。", " or dictation app.")))
                    .child(if r.remote_mic { self.selected_output().and_then(|d| d.capture.as_ref())
                            .map_or_else(|| tr("2. 选择与接收设备对应的录音端。", "2. Choose the recording device paired with the receiver.").to_owned(), |input| tr_format!("2. 麦克风选择“{input}”。", "2. Choose “{input}” as your mic.")) }
                        else { tr("2. 在语音工具内选择要使用的麦克风。", "2. Select the microphone you want to use.").into() })
                    .child(tr("3. 设置相同的快捷键和触发方式。", "3. Match the shortcut and trigger mode."))
                    .child(secondary(tr("检查系统键盘设置中该快捷键的用途，避免同时触发系统动作。", "Check Windows keyboard settings for conflicts with system shortcuts."), cx))
                    .child(tool_buttons()).child(divider(cx))
                    .child(form_checkbox("configured", tr("我已在目标工具中设置相同的麦克风和快捷键", "I’ve selected the same mic and shortcut in my app")).checked(g.configured)
                        .disabled(self.edit.is_some())
                        .on_change(cx.listener(|this, checked, _, cx| {
                            if let Some(g) = &mut this.guide {g.configured = *checked;}
                            cx.notify();
                        })))),
            Trial => {
                let trial = card(Symbol::Wave, tr("说一句话，检查整条链路", "Test voice input"), cx)
                    .child(if r.voice_toggle {
                        tr("在目标应用中点击文本输入框，点按语音键说“用遥控器开始工作”，再按一次结束。确认文字出现后，返回这里。", "Click a text field in your app. Press Voice, say “Let’s get started”, then press Voice again. Check that the text appears, then return here.")
                    } else {
                        tr("在目标应用中点击文本输入框，按住语音键说“用遥控器开始工作”，松开结束。确认文字出现后，返回这里。", "Click a text field in your app. Hold Voice, say “Let’s get started”, then release it. Check that the text appears, then return here.")
                    })
                    .child(divider(cx))
                    .child(status(tr("语音会话已开始", "Voice input started"), g.voice_started(), tr("等待按下语音键", "Waiting for Voice"), cx))
                    .when(r.remote_mic, |d| d
                        .child(status(tr("收到遥控器音频", "Remote audio received"), g.received_samples(), tr("等待遥控器音频", "Waiting for audio"), cx))
                        .child(status(tr("音频输出", "Audio output"), g.received_samples() && live.output_ready, tr("等待音频输出", "Waiting for output"), cx)))
                    .child(status(tr("语音会话已结束", "Voice input ended"), g.passed(), if r.voice_toggle {tr("等待再次按键", "Press Voice again")} else {tr("等待松开语音键", "Release Voice")}, cx))
                    .child(form_checkbox("confirmed", tr("已在目标应用中确认语音输入正常", "I confirmed the text appeared in my app")).checked(g.confirmed).disabled(!g.passed())
                        .on_change(cx.listener(|this, checked, _, cx| {
                            if let Some(g) = &mut this.guide && g.passed() {g.confirmed = *checked;}
                            cx.notify();
                        })));
                let help = card(Symbol::Unknown, tr("如果没有出现文字", "If no text appeared"), cx);
                group.child(trial).child(if r.remote_mic {
                    help.child(secondary(tr("返回上一步核对快捷键。也可以发送测试音，在目标语音应用中观察麦克风输入电平。", "Go back and check the shortcut. You can also play a test tone and watch the mic input level in your dictation app."), cx))
                        .child(form_caption(self.permission_hint(), cx))
                        .child(self.test_controls(cx))
                } else { help.child(tr("返回上一步核对快捷键，并检查听写工具的麦克风权限和输入设备。", "Go back and check the shortcut. Check mic access and the input device in your dictation app.")) })
            }
            Finish => group.child(card(Symbol::Check, tr("准备就绪", "Ready to go"), cx)
                .child(status(tr("系统权限", "Permissions"), live.listening, tr("待完成", "Pending"), cx))
                .child(status(self.settings.remote().display_name().to_owned(), live.connected && !g.tested.is_empty(), tr("待完成", "Pending"), cx))
                .when(r.remote_mic, |d| d.child(status(self.selected_output().map_or_else(|| tr("接收设备", "Receiver").into(), |d| d.name.clone()), live.output_ready && live.voice_ready, tr("待完成", "Pending"), cx)))
                .child(status(tr("语音试用已确认", "Voice test confirmed"), g.passed() && g.confirmed, tr("待完成", "Pending"), cx)))
                .child(card(Symbol::Keyboard, tr("接下来可以做什么", "Next steps"), cx)
                    .child(tr("在“按键”中查看默认映射，在“应用绑定”中为各个应用选择按键方案。长按确认键可以唤出常用语。", "Review the defaults in Button Mapping and select profiles in Apps. Hold OK to open your phrases."))
                    .child(secondary(if self.runtime.tray.is_some() { tr_format!("关闭窗口后，{app}仍在系统托盘运行。需要再次检查时，可从“设置”重新运行向导。", "{app} stays in the system tray when you close the window. Run setup again from Settings anytime.") }
                        else { tr("需要再次检查时，可从“设置”重新运行向导。", "Run setup again from Settings anytime.").to_owned() }, cx))),
        }
    }

    fn guide_header(&self, step: GuideStep, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let colors = dashboard::palette(self.settings.accent, t.is_dark());
        let steps = GuideStep::steps();
        let mut header = row().w_full().max_w(px(900.)).mx_auto().gap_0();
        for (index, &target) in steps.iter().enumerate() {
            let current = target == step;
            let previous = target < step;
            let line = |show: bool, done: bool| {
                div().h(px(2.)).flex_1().when(show, |d| {
                    d.bg(if done {
                        colors.ink
                    } else {
                        t.foreground.opacity(0.12)
                    })
                })
            };
            let number = div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded_full()
                .border_1()
                .font_weight(FontWeight::SEMIBOLD)
                .border_color(if previous {
                    colors.ink
                } else if current {
                    colors.action
                } else {
                    t.foreground.opacity(0.18)
                })
                .when(previous, |d| {
                    d.bg(colors.selection)
                        .text_color(colors.ink)
                        .child(Icon::new(IconName::Check).size(px(12.)))
                })
                .when(!previous, |d| d.child((index + 1).to_string()))
                .when(current, |d| {
                    d.bg(t.primary).text_color(t.primary_foreground)
                });
            header = header.child(
                column()
                    .id(("step", index))
                    .role(if previous {
                        gpui_kit::Role::Button
                    } else {
                        gpui_kit::Role::Label
                    })
                    .aria_label(tr_format!(
                        "第 {} 步，{}",
                        "Step {} · {}",
                        index + 1,
                        label(target)
                    ))
                    .aria_value(if current {
                        tr("当前步骤", "Current step")
                    } else if previous {
                        tr("已完成，可返回", "Completed, click to return")
                    } else {
                        tr("待完成", "Pending")
                    })
                    .flex_1()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(CAPTION_SIZE))
                    .line_height(px(15.))
                    .text_color(if current {
                        t.foreground
                    } else {
                        t.muted_foreground
                    })
                    .when(current, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(
                        row()
                            .gap(px(8.))
                            .w_full()
                            .child(line(index > 0, target <= step))
                            .child(number)
                            .child(line(index + 1 < steps.len(), previous)),
                    )
                    .child(label(target))
                    .when(previous, |d| {
                        d.cursor_pointer()
                            .tab_index(0)
                            .focus_visible(|d| d.rounded(px(6.)).border_1().border_color(t.ring))
                            .active(|d| d.opacity(0.72))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.guide_step(Some(target), w, cx)
                            }))
                    }),
            );
        }
        div()
            .w_full()
            .flex_shrink_0()
            .bg(panel_bg(cx))
            .px(px(36.))
            .pt(px(28.))
            .pb(px(16.))
            .child(
                header
                    .id("guide-progress")
                    .role(gpui_kit::Role::Group)
                    .aria_label(tr("设置向导进度", "Setup progress")),
            )
    }

    pub(super) fn guide_page(&self, g: &Setup, cx: &Context<Self>) -> Div {
        let steps = GuideStep::steps();
        let pos = steps
            .iter()
            .position(|&step| step == g.step)
            .unwrap_or_default();
        let content = column()
            .max_w(px(840.))
            .mx_auto()
            .min_h(px(480.))
            .py(px(28.))
            .justify_center()
            .gap(px(24.))
            .child(
                column()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .line_height(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .id("guide-title")
                            .role(gpui_kit::Role::Heading)
                            .aria_label(label(g.step))
                            .child(label(g.step)),
                    )
                    .child(secondary(self.subtitle(g.step), cx)),
            )
            .child(self.guide_body(g, cx));
        let footer = column()
            .gap(px(10.))
            .px(px(36.))
            .py(px(20.))
            .when_some(self.blocking_hint(g), |d, hint| {
                d.child(
                    row()
                        .child(Symbol::Info.icon(cx))
                        .child(secondary(hint, cx)),
                )
            })
            .child(
                row()
                    .gap(px(12.))
                    .when_some(pos.checked_sub(1), |d, prev| {
                        d.child(
                            self.form_button("previous", tr("上一步", "Back"))
                                .h(px(28.))
                                .px(px(8.))
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.guide_step(Some(steps[prev]), w, cx)
                                })),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        self.form_button(
                            "pause",
                            if self.settings.setup_done {
                                tr("返回设置", "Back to Settings")
                            } else {
                                tr("稍后设置", "Set up later")
                            },
                        )
                        .h(px(28.))
                        .px(px(8.))
                        .on_click(cx.listener(|this, _, w, cx| this.pause_guide(w, cx))),
                    )
                    .child(
                        self.form_button(
                            "next",
                            match g.step {
                                Finish => tr("开始使用", "Get started"),
                                Welcome => tr("开始设置", "Start setup"),
                                _ => tr("继续", "Continue"),
                            },
                        )
                        .h(px(28.))
                        .px(px(8.))
                        .primary()
                        .disabled(
                            !g.can_continue(self.readiness())
                                || self.edit.is_some()
                                || self.tone_pending(),
                        )
                        .on_click(cx.listener(|this, _, w, cx| this.guide_step(None, w, cx))),
                    ),
            );
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, w, cx| {
                if this.tools.picking() {
                    this.picker_key(event, w, cx);
                } else if this.edit.is_some() {
                    this.record_key(event, w, cx);
                } else if this.focus.is_focused(w)
                    && !event.is_held
                    && !event.keystroke.modifiers.modified()
                    && matches!(event.keystroke.key.as_str(), "return" | "enter")
                    && !this.tone_pending()
                    && this.runtime.last_key.is_none()
                    && this
                        .guide
                        .as_ref()
                        .is_some_and(|g| g.can_continue(this.readiness()))
                {
                    cx.stop_propagation();
                    w.prevent_default();
                    this.guide_step(None, w, cx);
                }
            }))
            .text_size(px(BODY_SIZE))
            .line_height(px(16.))
            .bg(page_bg(cx))
            .text_color(cx.theme().foreground)
            .child(self.guide_header(g.step, cx))
            .child(divider(cx))
            .child(
                div()
                    .overflow_y_scrollbar()
                    .id(("setup-content", pos))
                    .flex_1()
                    .min_h(px(0.))
                    .px(px(36.))
                    .child(content),
            )
            .child(divider(cx))
            .child(footer)
            .children(self.shortcut_picker(cx))
            .children(self.notice(cx))
    }
}

fn permission_row(
    title: &'static str,
    id: &'static str,
    label: &'static str,
    url: &'static str,
) -> Div {
    row()
        .justify_between()
        .child(div().font_weight(FontWeight::MEDIUM).child(title))
        .child(
            Button::new(id)
                .small()
                .h(px(20.))
                .px(px(7.))
                .action_label(label)
                .on_click(move |_, _, cx| cx.open_url(url)),
        )
}

fn status(title: impl Into<SharedString>, ready: bool, pending: &'static str, cx: &App) -> Div {
    row()
        .gap(px(12.))
        .justify_between()
        .child(title.into())
        .child(badge(
            if ready {
                tr("已就绪", "Ready")
            } else {
                pending
            },
            ready,
            cx,
        ))
}

fn secondary(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

fn emphasis(text: &'static str, cx: &App) -> Div {
    div()
        .font_weight(FontWeight::BOLD)
        .text_color(connection::error_color(cx))
        .child(text)
}

pub(super) fn divider(cx: &App) -> Div {
    div()
        .w_full()
        .flex_shrink_0()
        .h(px(1.))
        .bg(cx.theme().border)
}
