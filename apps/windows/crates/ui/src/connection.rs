use super::*;
use gpui_kit::component::{
    Disableable, Icon,
    checkbox::Checkbox,
    menu::DropdownMenu,
    scroll::ScrollableElement,
    slider::{Slider, SliderEvent, SliderState, SliderValue},
};
use guide::divider;
use library::shared_picker;
mod diagnostics;
pub(super) use diagnostics::AudioState;
mod globals;
mod symbols;
pub(super) use symbols::Symbol;

pub(super) fn g10_pairing() -> &'static str {
    tr(
        "仅支持蓝牙直连。同时长按 OK 和返回键，待指示灯闪烁后，在 Windows 蓝牙设置中连接 G10_REMOTE。",
        "Bluetooth only. Hold OK and Back until the light flashes, then connect to G10_REMOTE in Windows Bluetooth settings.",
    )
}

const REMOTE_PANEL_WIDTH: f32 = 224.;
const SCROLLBAR_WIDTH: f32 = 15.;

fn pairing_hint(remote: &'static Remote, cx: &App) -> Div {
    let [first, second] = &remote.pairing_buttons;
    let chip = |key: &'static str| {
        div()
            .rounded(px(4.))
            .px(px(4.))
            .py(px(2.))
            .bg(cx.theme().foreground.opacity(0.06))
            .text_color(cx.theme().foreground)
            .font_weight(FontWeight::SEMIBOLD)
            .child(if key == "buttonA" {
                "OK"
            } else {
                key_name(key)
            })
    };
    row()
        .gap(px(3.))
        .text_size(px(11.))
        .line_height(px(14.))
        .text_color(cx.theme().muted_foreground)
        .whitespace_nowrap()
        .child(tr("长按", "Hold"))
        .child(chip(first))
        .child("+")
        .child(chip(second))
        .child(tr("进行蓝牙配对", "to pair"))
}

fn heading(symbol: Symbol, name: &'static str, cx: &App) -> Div {
    row().gap(px(8.)).child(symbol.icon(cx)).child(
        div()
            .text_size(px(15.))
            .line_height(px(19.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(name),
    )
}

pub(super) fn card(symbol: Symbol, name: &'static str, cx: &App) -> Div {
    panel(cx).child(heading(symbol, name, cx))
}

pub(super) fn error_color(cx: &App) -> gpui_kit::Hsla {
    rgb(if cx.theme().is_dark() {
        0xff9697
    } else {
        0xae3040
    })
    .into()
}

pub(super) fn badge(title: impl Into<SharedString>, good: bool, cx: &App) -> Div {
    let color: gpui_kit::Hsla = if good {
        rgb(0x35c759).into()
    } else {
        rgb(if cx.theme().is_dark() {
            0xffbe72
        } else {
            0x8b4a08
        })
        .into()
    };
    div()
        .rounded_full()
        .px(px(9.))
        .py(px(5.))
        .text_size(px(CAPTION_SIZE))
        .line_height(px(15.))
        .flex_shrink_0()
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .bg(if good && !cx.theme().is_dark() {
            rgb(0xe5f4e7).into()
        } else {
            color.opacity(0.10)
        })
        .child(title.into())
}

pub(super) fn form_caption(text: impl Into<SharedString>, cx: &App) -> Div {
    caption(text, cx).line_height(px(15.))
}

pub(super) fn form_checkbox(id: &'static str, label: &'static str) -> Checkbox {
    Checkbox::new(id)
        .small()
        .gap(px(5.))
        .text_size(px(BODY_SIZE))
        .label(label)
}

fn select_button(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    let label = label.into();
    Button::new(id)
        .small()
        .h(px(21.))
        .pl(px(7.))
        .pr(px(2.))
        .min_w(px(0.))
        .accessibility_label(label.clone())
        .child(
            row()
                .w_full()
                .text_size(px(BODY_SIZE))
                .line_height(px(16.))
                .child(div().flex_1().truncate().child(label))
                .child(picker_indicator(cx)),
        )
}

// Use the fitted image bounds for both the artwork and live button markers.
fn artwork_size(ratio: f32, max_width: f32, max_height: f32) -> (f32, f32) {
    let height = max_height.min(max_width / ratio);
    (ratio * height, height)
}

impl Dashboard {
    // The setup flow uses regular controls. ConnectionPage uses the smaller
    // control size for its status and audio actions.
    pub(super) fn form_button(&self, id: impl Into<ElementId>, label: &'static str) -> Button {
        let button = Button::new(id).small();
        if self.guide.is_some() {
            button.h(px(20.)).px(px(7.)).body_label(label)
        } else {
            button.h(px(17.)).px(px(6.)).sized_label(label, 11.)
        }
    }

    pub(super) fn sound_settings(&self, label: &'static str) -> Button {
        self.form_button("sound", label)
            .on_click(|_, _, cx| cx.open_url("ms-settings:sound"))
    }

    pub(super) fn bluetooth(&self) -> Button {
        self.form_button("bluetooth", tr("打开蓝牙设置", "Bluetooth settings"))
            .on_click(|_, _, cx| cx.open_url("ms-settings:bluetooth"))
    }

    pub(super) fn remote_art(&self, max_width: f32, max_height: f32, cx: &App) -> Div {
        let remote = self.settings.remote();
        let (ratio, _) = mapping::layout(&remote.artwork);
        let (width, height) = artwork_size(ratio, max_width, max_height);
        div()
            .relative()
            .w(px(width))
            .h(px(height))
            .flex_shrink_0()
            .child(
                img(self.remote_image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
            .when(!self.runtime.held.is_empty(), |image| {
                image.child(mapping::live_highlights(
                    &remote.artwork,
                    width,
                    height,
                    self.runtime
                        .held
                        .iter()
                        .map(|key| remote.physical_input(key))
                        .collect(),
                    cx,
                ))
            })
    }

    pub(super) fn set_remote_microphone(&mut self, checked: bool, cx: &mut Context<Self>) {
        let waiting = checked && self.selected_output().is_none();
        if let Some(g) = &mut self.guide {
            g.awaiting_receiver = waiting;
        } else if waiting {
            self.notices.fault(
                NoticeSource::Receiver,
                tr(
                    "请先选择可用的接收设备。",
                    "Choose an available receiver first.",
                ),
            );
            cx.notify();
            return;
        }
        if checked && let Some(device) = self.selected_output() {
            self.settings.current_mut().audio_device = device.key.clone();
        }
        self.settings.set_remote_microphone(checked && !waiting);
        if !waiting {
            self.notices.resolve(NoticeSource::Receiver);
            self.notices.resolve(NoticeSource::Voice);
        }
        if self.guide.is_some() {
            self.tools = Default::default();
            self.edit = None;
        }
        self.restart(cx);
    }

    pub(super) fn remote_microphone(&self, cx: &Context<Self>) -> Checkbox {
        let live = self.readiness();
        let can_prepare = self
            .guide
            .as_ref()
            .is_some_and(|g| g.step <= GuideStep::Audio);
        form_checkbox("microphone", tr("使用遥控器麦克风", "Use remote mic"))
            .checked(live.needs_audio)
            .disabled(
                self.tone_pending() || !live.needs_audio && !live.output_ready && !can_prepare,
            )
            .on_change(cx.listener(|this, checked, _, cx| {
                this.set_remote_microphone(*checked, cx);
            }))
    }

    pub(super) fn voice_shortcut(&self, cx: &Context<Self>) -> Div {
        let r = self.settings.current();
        let toggle_allowed = self.settings.remote().voice_tap_available(r.remote_mic);
        let mode = if r.voice_toggle {
            tr("点按开始 / 结束", "Tap to toggle")
        } else {
            tr("按住说话", "Hold to talk")
        };
        let hint = if r.remote_mic {
            self.selected_output()
                .and_then(|d| d.capture.as_ref())
                .map_or_else(
                    || tr("在语音工具中选择与接收设备对应的回环录音端。", "In your dictation app, choose the recording device paired with the receiver.").to_owned(),
                    |input| tr_format!("在语音工具中选择「{input}」作为麦克风。", "Select “{input}” as the microphone in your dictation app."),
                )
        } else if !self.readiness().output_ready {
            tr("使用其他麦克风。若要使用遥控器麦克风，请返回「系统权限」开启，再选择接收设备。", "Using a separate mic. To use the remote mic, enable it under Permissions and choose a receiver.")
                .to_owned()
        } else {
            tr(
                "关闭后使用其他麦克风，需在语音工具内做调整。",
                "When this is off, select a different microphone in your dictation app.",
            )
            .to_owned()
        };
        card(Symbol::Keyboard, tr("语音触发方式", "Voice input"), cx)
            .child(self.remote_microphone(cx))
            .child(form_caption(hint, cx))
            .when(
                toggle_allowed && self.settings.remote().supports_voice_hold(),
                |d| {
                    d.child(
                        row().gap(px(12.)).child(tr("触发方式", "Trigger")).child(
                            row()
                                .flex_1()
                                .gap_0()
                                .rounded(px(6.))
                                .p(px(2.))
                                .bg(cx.theme().muted)
                                .children(
                                    [
                                        (false, tr("按住说话", "Hold to talk")),
                                        (true, tr("点按开始 / 结束", "Tap to toggle")),
                                    ]
                                    .into_iter()
                                    .enumerate()
                                    .map(
                                        |(index, (toggle, title))| {
                                            self.form_button(("trigger", index), title)
                                                .h(px(18.))
                                                .flex_1()
                                                .when(toggle != r.voice_toggle, |button| {
                                                    button.ghost()
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if this.settings.current().voice_toggle
                                                        != toggle
                                                    {
                                                        this.settings
                                                            .current_mut()
                                                            .set_voice_toggle(toggle);
                                                        if this.guide.is_some() {
                                                            this.tools = Default::default();
                                                            this.edit = None;
                                                        }
                                                        this.restart(cx);
                                                    }
                                                }))
                                        },
                                    ),
                                ),
                        ),
                    )
                },
            )
            .child(self.voice_picker(r.voice_toggle, None, cx))
            .child(tr_format!(
                "在语音工具中，把“{mode}”快捷键设为上方按键。",
                "Assign the shortcut above to “{mode}” in your dictation app."
            ))
            .child(form_caption(
                if r.voice_toggle {
                    tr(
                        "点按语音键开始说话，再按一次结束。",
                        "Press Voice to start speaking. Press it again to stop.",
                    )
                } else {
                    tr(
                        "按住语音键说话，松开结束。",
                        "Hold Voice to speak and release to stop.",
                    )
                },
                cx,
            ))
    }

    fn slider(&self, gain: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let id = self.settings.selected_remote.clone();
        let owner = cx.weak_entity();
        let r = self.settings.current();
        let (name, start, min, max) = if gain {
            (tr("增益", "Gain"), r.gain_db as f32, 0., 24.)
        } else {
            (
                tr("指针速度", "Pointer speed"),
                r.mouse_speed as f32,
                1.,
                40.,
            )
        };
        let slider = window.use_keyed_state(
            SharedString::from(format!("{id}-{}", if gain { "gain" } else { "speed" })),
            cx,
            |_, cx| {
                cx.subscribe_self(move |_, event: &SliderEvent, cx| {
                    if let SliderEvent::Change(_) = event {
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    } else if let SliderEvent::Release(SliderValue::Single(value)) = event {
                        let _ = owner.update(cx, |this, cx| {
                            if this.settings.selected_remote != id {
                                return;
                            }
                            if gain {
                                let value = *value as u8;
                                if value != this.settings.current().gain_db {
                                    this.settings.current_mut().gain_db = value;
                                    this.restart(cx);
                                }
                            } else {
                                this.settings.current_mut().mouse_speed = *value as i32;
                                this.save(cx);
                            }
                        });
                    }
                })
                .detach();
                SliderState::new()
                    .min(min)
                    .max(max)
                    .step(1.)
                    .default_value(start)
            },
        );
        let value = slider.read(cx).value();
        row()
            .gap(px(12.))
            .h(px(21.))
            .child(name)
            .child(
                div()
                    .flex_1()
                    .when(gain, |d| d.max_w(px(400.)))
                    .px(px(5.))
                    .child(Slider::new(&slider).accessibility_label(if gain {
                        tr("语音增益", "Mic gain")
                    } else {
                        name
                    })),
            )
            .child(
                div()
                    .text_right()
                    .font_family("Consolas")
                    .w(px(if gain { 48. } else { 26. }))
                    .when(gain, |d| d.text_size(px(CAPTION_SIZE)))
                    .child(if gain {
                        format!("{value} dB")
                    } else {
                        value.to_string()
                    }),
            )
    }

    fn audio(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        card(Symbol::Wave, tr("遥控器语音", "Remote audio"), cx)
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr("遥控器麦克风 → 接收设备 → 目标语音应用", "Remote mic → Receiver → Dictation app")),
            )
            .child(self.receiver(cx))
            .child(self.remote_microphone(cx))
            .child(self.slider(true, window, cx))
            .child(form_caption(
                if self.settings.remote().is_g10() {
                    tr("0 dB 不额外放大。音频仍会轻度降噪与限幅。增益会放大环境噪声，可从 6–12 dB 开始。", "At 0 dB, only light noise reduction and limiting apply. Gain also boosts background noise. Try 6–12 dB.")
                } else {
                    tr("0 dB 不额外放大。增益会放大环境噪声，可从 6–12 dB 开始。", "At 0 dB, the signal stays at its original level. Gain also boosts background noise. Try 6–12 dB.")
                },
                cx,
            ))
            .child(self.test_controls(cx))
    }

    fn mouse(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let r = self.settings.current();
        let action = if self.runtime.engine.mouse_mode() {
            tr("退出鼠标模式", "Exit mouse mode")
        } else {
            tr("进入鼠标模式", "Enter mouse mode")
        };
        let mut clicks = row().gap_4();
        for (i, (title, key, other)) in [
            (tr("鼠标左键", "Left click"), &r.mouse_left, &r.mouse_right),
            (tr("鼠标右键", "Right click"), &r.mouse_right, &r.mouse_left),
        ]
        .into_iter()
        .enumerate()
        {
            let mut choices = vec![(tr("未设置", "None").to_owned(), String::new())];
            choices.extend(
                self.settings
                    .remote()
                    .inputs
                    .iter()
                    .filter(|k| {
                        !PAD_KEYS[..4].contains(&k.as_str())
                            && *k != "options"
                            && !r
                                .globals
                                .contains_key(self.settings.remote().physical_input(k))
                            && *k != other
                    })
                    .map(|k| (self.settings.remote().input_label(k).to_owned(), k.clone())),
            );
            let remote = self.settings.selected_remote.clone();
            clicks = clicks.child(
                row()
                    .gap(px(12.))
                    .flex_1()
                    .child(title)
                    .child(shared_picker(
                        Button::new(("click", i)).flex_1().h(px(21.)),
                        if key.is_empty() {
                            tr("未设置", "None")
                        } else {
                            self.settings.remote().input_label(key)
                        }
                        .to_owned(),
                        choices.into(),
                        cx,
                        move |this, key, _, cx| {
                            let current = this.settings.current();
                            let other = if i == 0 {
                                &current.mouse_right
                            } else {
                                &current.mouse_left
                            };
                            if this.settings.selected_remote != remote
                                || !key.is_empty()
                                    && (other == &key
                                        || current.globals.contains_key(
                                            this.settings.remote().physical_input(&key),
                                        ))
                            {
                                return;
                            }
                            let r = this.settings.current_mut();
                            if i == 0 {
                                r.mouse_left = key;
                            } else {
                                r.mouse_right = key;
                            }
                            this.save(cx);
                        },
                    )),
            );
        }
        card(Symbol::Mouse, tr("鼠标模式设置", "Mouse mode"), cx)
            .child(clicks)
            .child(div().text_color(cx.theme().muted_foreground).child(
                if self.settings.remote().is_g10() {
                    tr("按住方向键移动指针。开启遥控器自带的飞鼠时，OK 键由系统处理。关闭飞鼠后可恢复 OK 键映射。", "Hold a direction to move the pointer. Windows handles OK while the air mouse is on. Turn it off to restore your OK mapping.")
                } else {
                    tr("按住方向键移动指针。左右键可选未设为全局按键的实体键，方向键和语音键除外。", "Hold a direction to move the pointer. Assign clicks to any button except global buttons, directions and Voice.")
                },
            ))
            .child(self.slider(false, window, cx))
            .child(
                row().justify_end().child(
                    Button::new("mouse")
                        .small()
                        .h(px(20.))
                        .body_label(action)
                        .tooltip(tr("启用遥控器映射后可进入鼠标模式", "Enable mapping to use mouse mode"))
                        .disabled(!self.settings.mapping_enabled)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_mouse(cx))),
                ),
            )
    }

    fn connection_info(&self, cx: &Context<Self>) -> Div {
        let battery = self
            .runtime
            .connected
            .then_some(self.runtime.battery)
            .flatten();
        let mic_off = self.settings.remote().is_g10() && !self.settings.current().remote_mic;
        let info = |id: &'static str,
                    name: &'static str,
                    value: &'static str,
                    connected: bool,
                    hint: &str| {
            column()
                .flex_1()
                .gap_1()
                .child(form_caption(name, cx))
                .child(
                    row()
                        .gap(px(5.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(dashboard::connection_dot(connected))
                        .child(value),
                )
                .id(id)
                .tooltip({
                    let text = hint.to_owned();
                    move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(w, cx)
                    }
                })
        };
        panel(cx)
            .child(
                row()
                    .min_h(px(21.))
                    .gap(px(12.))
                    .child(heading(Symbol::Radio, tr("连接信息", "Connection"), cx))
                    .child(div().flex_1())
                    .child(
                        self.form_button("retry", tr("立即重新连接", "Reconnect"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.restart(cx);
                            })),
                    )
                    .child(self.bluetooth()),
            )
            .child(
                row()
                    .gap(px(16.))
                    .items_start()
                    .child(info(
                        "button-connection", tr("按键连接", "Buttons"),
                        if self.runtime.connected {
                            tr("已连接", "Connected")
                        } else {
                            tr("等待连接", "Waiting")
                        },
                        self.runtime.connected,
                        localize_status(&self.runtime.input_status),
                    ))
                    .child(if mic_off {
                        info(
                            "remote-mic-state", tr("遥控器麦克风", "Remote mic"),
                            tr("已关闭", "Off"),
                            false,
                            tr("当前使用听写工具选择的麦克风。", "Using the mic selected in your dictation app."),
                        )
                    } else {
                        info(
                            "voice-connection", tr("语音连接", "Voice"),
                            if self.runtime.voice_ready {
                                tr("已连接", "Connected")
                            } else {
                                tr("等待连接", "Waiting")
                            },
                            self.runtime.voice_ready,
                            localize_status(&self.runtime.voice_status),
                        )
                    })
                    .child(
                        column()
                            .w(px(62.))
                            .gap_1()
                            .child(form_caption(tr("电量", "Battery"), cx))
                            .child(
                                row()
                                    .gap(px(8.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(cx.theme().muted_foreground)
                                    .child(dashboard::battery_icon(battery))
                                    .child(
                                        battery.map_or_else(|| tr("未知", "N/A").into(), |v| format!("{v}%")),
                                    ),
                            ),
                    ),
            )
            .when(
                self.settings.remote().is_g10() && !self.runtime.connected,
                |d| d.child(g10_pairing()),
            )
            .when(mic_off, |d| {
                d.child(form_caption(
                    tr("当前使用听写工具选择的麦克风。可在「按键 → 语音键」中开启遥控器麦克风。", "Using the mic selected in your dictation app. To use the remote mic, open Button Mapping → Voice."),
                    cx,
                ))
            })
    }

    pub(super) fn connection(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let remote = self.settings.remote();
        let left = panel(cx)
            .w(px(REMOTE_PANEL_WIDTH))
            .mt(px(PAGE_PADDING))
            .ml(px(PAGE_PADDING))
            .items_center()
            .child(
                column()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(17.))
                            .text_center()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(remote.display_name().to_owned()),
                    )
                    .when(remote.display_name() != remote.model, |d| {
                        d.child(
                            caption(remote.model.clone(), cx)
                                .text_size(px(11.))
                                .line_height(px(14.))
                                .font_family("Consolas"),
                        )
                    }),
            )
            .child(self.remote_art(REMOTE_PANEL_WIDTH - 2. * PANEL_INSET, 400., cx))
            .child(pairing_hint(remote, cx))
            .child(div().w_full().h(px(36.)).child(self.remote_picker(cx)));
        let scroll = window.use_state(cx, |_, _| gpui_kit::ScrollHandle::new());
        let before_globals = [
            self.connection_info(cx),
            self.audio(window, cx),
            self.microphone_panel(cx),
        ];
        if std::mem::take(&mut self.reveal_global_keys) {
            scroll.read(cx).scroll_to_top_of_item(before_globals.len());
        }
        let right = div()
            .relative()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .child(
                column()
                    .id("connection-scroll")
                    .h_full()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(scroll.read(cx))
                    .gap(px(16.))
                    .py(px(PAGE_PADDING))
                    .pr(px(PAGE_PADDING + SCROLLBAR_WIDTH))
                    .children(before_globals)
                    .child(self.global_keys(cx))
                    .child(self.mouse(window, cx)),
            )
            .vertical_scrollbar(scroll.read(cx));
        row()
            .size_full()
            .items_start()
            .gap(px(16.))
            .child(left)
            .child(right)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_remote_fits_both_frames_without_distorting_the_markers() {
        for remote in remotes() {
            let (ratio, markers) = mapping::layout(&remote.artwork);
            for (max_w, max_h) in [(90., 356.), (REMOTE_PANEL_WIDTH - 2. * PANEL_INSET, 400.)] {
                let (width, height) = artwork_size(ratio, max_w, max_h);
                assert!(width > 0. && height > 0.);
                assert!(width <= max_w + 0.001 && height <= max_h + 0.001);
                assert!((width - max_w).abs() < 0.001 || (height - max_h).abs() < 0.001);
                assert!((width / height - ratio).abs() < 0.001);
                for &(_, x, y) in markers {
                    assert!((0. ..=width).contains(&(x * width)));
                    assert!((0. ..=height).contains(&(y * height)));
                }
            }
        }
    }
}
