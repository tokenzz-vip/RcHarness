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
        Welcome => "欢迎使用",
        Access => "系统权限",
        Remote => "连接遥控器",
        Audio => "麦克风设置",
        Shortcut => "语音快捷键",
        Trial => "试用语音",
        Finish => "设置完成",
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
                self.notices.error(format!("向导进度保存失败 · {e}"));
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
                    self.notices.error(format!("保存失败 · {e}"));
                    cx.notify();
                    return;
                }
                self.cancel();
                self.guide = None;
                self.settings = next;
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
        match step {
            Welcome => {
                "用几步连接遥控器，配置按键和语音输入。你可以随时暂停，之后从设置中继续。".into()
            }
            Access => {
                format!("逐项检查后返回{DISPLAY_NAME}，状态会自动刷新。权限由 Windows 管理。")
                    .into()
            }
            Remote => "选择手中的型号，在 Windows 蓝牙设置中完成配对，再按一下方向键。".into(),
            Audio if self.readiness().needs_audio => {
                "把遥控器音频送到接收设备，再让语音应用使用同一个麦克风。".into()
            }
            Audio => "在输入法或听写工具中选择收音设备。".into(),
            Shortcut => {
                format!("让{DISPLAY_NAME}发送的快捷键与目标输入法或听写工具的语音快捷键保持一致。")
                    .into()
            }
            Trial => "打开目标应用的文本输入框，用遥控器说一句话。结束后返回这里确认结果。".into(),
            Finish => "连接和语音试用已确认。接下来可以使用默认按键，或为常用应用调整方案。".into(),
        }
    }

    fn blocking_hint(&self, g: &Setup) -> Option<&'static str> {
        let live = self.readiness();
        if g.can_continue(live) {
            return None;
        }
        if !live.listening {
            return Some("请检查系统权限，刷新遥控器输入状态。");
        }
        if !live.connected || live.needs_audio && !live.voice_ready {
            return Some(if live.needs_audio {
                "等待当前遥控器的按键和语音连接，可返回连接步骤重新检查。"
            } else {
                "等待当前遥控器的按键连接。"
            });
        }
        if g.step == Remote {
            return None;
        }
        if live.needs_audio && !live.output_ready {
            return Some("请检查接收设备，刷新设备后重新选择。");
        }
        (g.step >= Trial).then_some("请完成一次语音试用，并确认目标应用已正确收到文字。")
    }

    fn choose_remote(&self, cx: &Context<Self>) -> Div {
        let choices = remotes()
            .iter()
            .map(|remote| (remote.short_name.clone(), remote.id.clone()))
            .collect();
        row().child("选择型号").child(library::shared_picker(
            Button::new("remote").flex_1().h(px(21.)),
            self.settings.remote().short_name.clone(),
            choices,
            cx,
            Self::select_remote,
        ))
    }

    fn check_remote(&self, g: &Setup, cx: &Context<Self>) -> Div {
        let remote = self.settings.remote();
        let (first, second, hint) = if remote.is_g10() {
            ("buttonA", "buttonB", connection::G10_PAIRING)
        } else if remote.supports("inputSource") {
            (
                "buttonB",
                "home",
                "同时长按约 3 秒，直到指示灯开始闪烁，再在蓝牙设置中选择遥控器并点击“连接”。",
            )
        } else {
            (
                "home",
                "menu",
                "保持同时长按，直到遥控器出现在蓝牙设置的设备列表中，再松开并选择对应设备。",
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
        let hardware = card(Symbol::Remote, "遥控器型号", cx)
            .child(self.choose_remote(cx))
            .when(remote.short_name != remote.model, |d| {
                d.child(form_caption(remote.model.clone(), cx))
            })
            .child(
                column()
                    .gap_2()
                    .child(
                        row()
                            .child("蓝牙配对：同时长按")
                            .child(chip(first))
                            .child(secondary("+", cx))
                            .child(chip(second)),
                    )
                    .child(form_caption(hint, cx)),
            )
            .child(
                row().child(self.bluetooth()).child(
                    self.form_button("reconnect", "重新连接")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.restart(cx);
                        })),
                ),
            );
        let needs_audio = self.readiness().needs_audio;
        let mut checks = card(Symbol::Radio, "连接与按键检查", cx)
            .child(status("按键连接", self.runtime.connected, "待完成", cx))
            .when(!remote.is_g10() || needs_audio, |d| {
                d.child(status(
                    if needs_audio {
                        "语音连接"
                    } else {
                        "语音连接（可选）"
                    },
                    self.runtime.voice_ready,
                    "待完成",
                    cx,
                ))
                .child(form_caption(self.runtime.voice_status.clone(), cx))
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
                            .child("按一下")
                            .child(emphasis("非语音键", cx))
                            .child("，检查按键是否能被接收。"),
                    ),
            );
        } else {
            let keys: Vec<_> = g.tested.iter().map(|k| key_name(k)).collect();
            checks = checks.child(
                row()
                    .text_color(rgb(0x35c759))
                    .child(IconName::CircleCheck)
                    .child(format!("已收到：{}", keys.join("、"))),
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
                    .aria_label(remote.short_name.clone())
                    .child(self.remote_art(90., 356., cx)),
            )
            .child(
                column()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(16.))
                    .child(hardware)
                    .child(checks.child(form_caption(
                        "此步骤中的按键仅用于检测，不执行已配置的动作。",
                        cx,
                    ))),
            )
    }

    fn guide_body(&self, g: &Setup, cx: &Context<Self>) -> Div {
        let live = self.readiness();
        let r = self.settings.current();
        let group = column().gap(px(match g.step {
            Access => 24.,
            _ => 16.,
        }));
        let keyboard = || {
            self.form_button("keyboard", "打开键盘设置")
                .on_click(|_, _, cx| cx.open_url("ms-settings:typing"))
        };
        let tool_buttons = || {
            row()
                .gap(px(10.))
                .child(keyboard())
                .child(self.sound_settings("系统声音设置"))
        };
        match g.step {
            Welcome => group.child(card(Symbol::Remote, "用遥控器操作常用应用", cx)
                .child("方向键、确认键和自定义动作，让你在 ChatGPT、Claude、Cursor 等应用中切换对话、发送常用语。")
                .child(divider(cx))
                .child(row().child(Symbol::Shield.icon(cx)).child("检查系统权限与设备连接"))
                .child(row().child(Symbol::Microphone.icon(cx)).child("选择麦克风与语音快捷键"))
                .child(row().child(Symbol::Check.icon(cx)).child("实际试用，再确认完成")))
                .child(card(Symbol::List, "开始前准备", cx)
                    .child(self.choose_remote(cx))
                    .child("准备好支持的蓝牙遥控器和一个语音输入工具。使用遥控器麦克风时，Windows 需要已有的回环设备。")
                    .child(secondary(format!("{DISPLAY_NAME}负责连接遥控器和输入工具，语音识别由你选择的输入法或听写工具完成。"), cx))),
            Access => group.child(
                row()
                    .child(div().id("microphone-label")
                        .child("使用遥控器麦克风")
                        .when(!self.tone_pending(), |d| d.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                            this.set_remote_microphone(!this.readiness().needs_audio, cx);
                        }))))
                    .child(Switch::new("microphone")
                        .accessibility_label("使用遥控器麦克风")
                        .checked(live.needs_audio)
                        .disabled(self.tone_pending())
                        .on_change(cx.listener(|this, checked, _, cx| this.set_remote_microphone(*checked, cx))))
            )
                .child(card(Symbol::Shield, "系统权限", cx)
                .child(status("遥控器输入监听", live.listening, "未就绪", cx).font_weight(FontWeight::MEDIUM))
                .when(!live.listening, |d| d.child(form_caption(self.runtime.input_status.clone(), cx)))
                .child(permission_row("蓝牙", "bluetooth", "打开蓝牙设置", "ms-settings:bluetooth"))
                .child(form_caption("请打开蓝牙。在 Windows 上，系统原生按键可能同时生效，权限更高的应用可能拒绝快捷键。", cx))
                .child(divider(cx))
                .child(permission_row("麦克风", "privacy", "打开麦克风设置", "ms-settings:privacy-microphone"))
                .child(form_caption(self.permission_hint(), cx)))
                .child(row().child(self.form_button("refresh-permissions", "刷新权限状态")
                    .on_click(cx.listener(|this,_,_,cx| { this.refresh_outputs(cx); this.restart(cx); }))))
                .child(row().child(Symbol::Info.icon(cx)).child(secondary(format!("如果仍收不到按键，请退出并重新打开{DISPLAY_NAME}，向导会保留进度。"), cx))),
            Remote => group.child(self.check_remote(g, cx)),
            Audio if live.needs_audio => group.child(self.microphone_panel(cx))
                .child(card(Symbol::Wave, "选择接收设备", cx)
                    .child(self.receiver(cx))
                    .child(self.remote_microphone(cx))
                    .child(self.test_controls(cx))),
            Audio => group.child(card(Symbol::Microphone, "选择麦克风", cx)
                    .child("请在语音工具中选择要使用的麦克风。")
                    .child(tool_buttons())),
            Shortcut => group.child(self.voice_shortcut(cx))
                .child(card(Symbol::List, "在输入工具中检查", cx)
                    .child(row().gap_0().child("1. 打开").child(emphasis("输入法", cx)).child("或听写工具的语音设置。"))
                    .child(if r.remote_mic { self.selected_output().and_then(|d| d.capture.as_ref())
                            .map_or_else(|| "2. 选择与接收设备对应的录音端。".to_owned(), |input| format!("2. 麦克风选择“{input}”。")) }
                        else { "2. 在语音工具内选择要使用的麦克风。".into() })
                    .child("3. 设置相同的快捷键和触发方式。")
                    .child(secondary("检查系统键盘设置中该快捷键的用途，避免同时触发系统动作。", cx))
                    .child(tool_buttons()).child(divider(cx))
                    .child(form_checkbox("configured", "我已在目标工具中设置相同的麦克风和快捷键").checked(g.configured)
                        .disabled(self.edit.is_some())
                        .on_change(cx.listener(|this, checked, _, cx| {
                            if let Some(g) = &mut this.guide {g.configured = *checked;}
                            cx.notify();
                        })))),
            Trial => {
                let trial = card(Symbol::Wave, "说一句话，检查整条链路", cx)
                    .child(if r.voice_toggle {
                        "在目标应用中点击文本输入框，点按语音键说“用遥控器开始工作”，再按一次结束。确认文字出现后，返回这里。"
                    } else {
                        "在目标应用中点击文本输入框，按住语音键说“用遥控器开始工作”，松开结束。确认文字出现后，返回这里。"
                    })
                    .child(divider(cx))
                    .child(status("语音会话已开始", g.voice_started(), "等待按下语音键", cx))
                    .when(r.remote_mic, |d| d
                        .child(status("收到遥控器音频", g.received_samples(), "等待遥控器音频", cx))
                        .child(status("音频输出", g.received_samples() && live.output_ready, "等待音频输出", cx)))
                    .child(status("语音会话已结束", g.passed(), if r.voice_toggle {"等待再次按键"} else {"等待松开语音键"}, cx))
                    .child(form_checkbox("confirmed", "已在目标应用中确认语音输入正常").checked(g.confirmed).disabled(!g.passed())
                        .on_change(cx.listener(|this, checked, _, cx| {
                            if let Some(g) = &mut this.guide && g.passed() {g.confirmed = *checked;}
                            cx.notify();
                        })));
                let help = card(Symbol::Unknown, "如果没有出现文字", cx);
                group.child(trial).child(if r.remote_mic {
                    help.child(secondary("返回上一步核对快捷键。也可以发送测试音，在目标语音应用中观察麦克风输入电平。", cx))
                        .child(form_caption(self.permission_hint(), cx))
                        .child(self.test_controls(cx))
                } else { help.child("返回上一步核对快捷键，并检查听写工具的麦克风权限和输入设备。") })
            }
            Finish => group.child(card(Symbol::Check, "准备就绪", cx)
                .child(status("系统权限", live.listening, "待完成", cx))
                .child(status(self.settings.remote().short_name.clone(), live.connected && !g.tested.is_empty(), "待完成", cx))
                .when(r.remote_mic, |d| d.child(status(self.selected_output().map_or_else(|| "接收设备".into(), |d| d.name.clone()), live.output_ready && live.voice_ready, "待完成", cx)))
                .child(status("语音试用已确认", g.passed() && g.confirmed, "待完成", cx)))
                .child(card(Symbol::Keyboard, "接下来可以做什么", cx)
                    .child("在“按键”中查看默认映射，在“应用绑定”中为各个应用选择按键方案。长按确认键可以唤出常用语。")
                    .child(secondary(if self.runtime.tray.is_some() { format!("关闭窗口后，{DISPLAY_NAME}仍在系统托盘运行。需要再次检查时，可从“设置”重新运行向导。") }
                        else { "需要再次检查时，可从“设置”重新运行向导。".to_owned() }, cx))),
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
                    .aria_label(format!("第 {} 步，{}", index + 1, label(target)))
                    .aria_value(if current {
                        "当前步骤"
                    } else if previous {
                        "已完成，可返回"
                    } else {
                        "待完成"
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
                    .aria_label("设置向导进度"),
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
                            self.form_button("previous", "上一步")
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
                                "返回设置"
                            } else {
                                "稍后设置"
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
                                Finish => "开始使用",
                                Welcome => "开始设置",
                                _ => "继续",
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
        .child(badge(if ready { "已就绪" } else { pending }, ready, cx))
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
