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

pub(super) const G10_PAIRING: &str =
    "仅支持蓝牙直连。同时长按 OK 和返回键，待指示灯闪烁后，在 Windows 蓝牙设置中连接 G10_REMOTE。";

const REMOTE_PANEL_WIDTH: f32 = 224.;
const SCROLLBAR_WIDTH: f32 = 15.;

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
        .bg(color.opacity(0.11))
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

fn select_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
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
                .child(Icon::new(IconName::ChevronsUpDown).size(px(16.))),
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
        self.form_button("bluetooth", "打开蓝牙设置")
            .on_click(|_, _, cx| cx.open_url("ms-settings:bluetooth"))
    }

    pub(super) fn remote_art(&self, max_width: f32, max_height: f32) -> Div {
        let (ratio, markers) = mapping::layout(&self.settings.remote().artwork);
        let (width, height) = artwork_size(ratio, max_width, max_height);
        let last = self
            .runtime
            .last_key
            .map(|(key, _)| self.settings.remote().physical_input(key));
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
            .children(
                markers
                    .iter()
                    .filter(|&&(key, _, _)| last == Some(key) || self.physical_pressed(key))
                    .map(|&(_, x, y)| {
                        div()
                            .absolute()
                            .left(px(x * width - 5.))
                            .top(px(y * height - 5.))
                            .size(px(10.))
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(0xffffff))
                            .bg(rgb(0x35c759))
                    }),
            )
    }

    pub(super) fn remote_microphone(&self, cx: &Context<Self>) -> Checkbox {
        let live = self.readiness();
        let can_prepare = self
            .guide
            .as_ref()
            .is_some_and(|g| g.step <= GuideStep::Audio);
        form_checkbox("microphone", "使用遥控器麦克风")
            .checked(live.needs_audio)
            .disabled(
                self.tone_pending() || !live.needs_audio && !live.output_ready && !can_prepare,
            )
            .on_change(cx.listener(|this, checked, _, cx| {
                let waiting = *checked && this.selected_output().is_none();
                if let Some(g) = &mut this.guide {
                    g.awaiting_receiver = waiting;
                } else if waiting {
                    this.status = "请先选择可用的接收设备。".into();
                    cx.notify();
                    return;
                }
                if *checked && let Some(device) = this.selected_output() {
                    this.settings.current_mut().audio_device = device.key.clone();
                }
                let supports = this.settings.remote().supports_mic_toggle();
                let r = this.settings.current_mut();
                r.remote_mic = *checked && !waiting;
                if r.remote_mic && !supports {
                    r.set_voice_toggle(false);
                }
                if this.guide.is_some() {
                    this.tools = Default::default();
                    this.edit = None;
                }
                this.restart(cx);
            }))
    }

    pub(super) fn voice_shortcut(&self, cx: &Context<Self>) -> Div {
        let r = self.settings.current();
        let toggle_allowed = !r.remote_mic || self.settings.remote().supports_mic_toggle();
        let mode = if r.voice_toggle {
            "点按开始 / 结束"
        } else {
            "按住说话"
        };
        card(Symbol::Keyboard, "语音触发方式", cx)
            .child(self.remote_microphone(cx))
            .child(form_caption(
                if r.remote_mic {
                    "使用遥控器麦克风，并在语音工具中选择对应的回环录音端。"
                } else if !self.readiness().output_ready {
                    if self.guide.is_some() {
                        "使用其他麦克风。若要使用遥控器麦克风，请返回「系统权限」开启，再选择接收设备。"
                    } else {
                        "使用其他麦克风。若要使用遥控器麦克风，请先在「连接与语音」中选择接收设备。"
                    }
                } else {
                    "关闭后使用其他麦克风，需在语音工具内做调整。"
                },
                cx,
            ))
            .when(
                toggle_allowed && self.settings.remote().supports_voice_hold(),
                |d| {
                    d.child(
                        row().gap(px(12.)).child("触发方式").child(
                            row()
                                .flex_1()
                                .gap_0()
                                .rounded(px(6.))
                                .p(px(2.))
                                .bg(cx.theme().muted)
                                .children(
                                    [(false, "按住说话"), (true, "点按开始 / 结束")]
                                        .into_iter()
                                        .enumerate()
                                        .map(|(index, (toggle, title))| {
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
                                        }),
                                ),
                        ),
                    )
                },
            )
            .child(self.voice_picker(r.voice_toggle, None, cx))
            .child(format!("在语音工具中，把“{mode}”快捷键设为上方按键。"))
            .child(form_caption(
                if self.settings.remote().is_g10() {
                    "按一次开始说话，再按语音键结束。"
                } else if !r.remote_mic {
                    "目标工具使用其他麦克风，请在语音工具内做调整。"
                } else if toggle_allowed {
                    "点按模式会让遥控器麦克风持续收音，第二次按键结束。"
                } else {
                    "此型号使用遥控器麦克风时仅支持按住说话。"
                },
                cx,
            ))
    }

    fn slider(&self, gain: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let id = self.settings.selected_remote.clone();
        let owner = cx.weak_entity();
        let r = self.settings.current();
        let (name, start, min, max) = if gain {
            ("增益", r.gain_db as f32, 0., 24.)
        } else {
            ("指针速度", r.mouse_speed as f32, 1., 40.)
        };
        let slider =
            window.use_keyed_state(SharedString::from(format!("{id}-{name}")), cx, |_, cx| {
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
            });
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
                    .child(Slider::new(&slider).accessibility_label(name)),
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
        card(Symbol::Wave, "遥控器语音", cx)
            .gap(px(12.))
            .child(self.receiver(cx))
            .child(
                row()
                    .justify_between()
                    .child(self.remote_microphone(cx))
                    .child(self.voice_badge(cx)),
            )
            .child(self.slider(true, window, cx))
            .child(form_caption(
                "0 dB 不额外放大。增益会放大环境噪声，可从 6–12 dB 开始。",
                cx,
            ))
            .child(divider(cx))
            .child(self.test_controls(cx))
    }

    fn mouse(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let r = self.settings.current();
        let action = if self.runtime.engine.mouse_mode() {
            "退出鼠标模式"
        } else {
            "进入鼠标模式"
        };
        let mut clicks = row().gap_4();
        for (i, (title, key, other)) in [
            ("鼠标左键", &r.mouse_left, &r.mouse_right),
            ("鼠标右键", &r.mouse_right, &r.mouse_left),
        ]
        .into_iter()
        .enumerate()
        {
            let mut choices = vec![("未设置".to_owned(), String::new())];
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
                            "未设置"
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
        card(Symbol::Mouse, "鼠标模式设置", cx)
            .child(clicks)
            .child(div().text_color(cx.theme().muted_foreground).child(
                if self.settings.remote().is_g10() {
                    "按住方向键移动指针。开启遥控器自带的飞鼠时，OK 键由系统处理。关闭飞鼠后可恢复 OK 键映射。"
                } else {
                    "按住方向键移动指针。左右键可选未设为全局按键的实体键，方向键和语音键除外。"
                },
            ))
            .child(self.slider(false, window, cx))
            .child(
                row().justify_end().child(
                    Button::new("mouse")
                        .small()
                        .h(px(20.))
                        .body_label(action)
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
        let info = |name: &'static str, connected: bool, hint: &String| {
            column()
                .flex_1()
                .gap_1()
                .child(form_caption(name, cx))
                .child(
                    row()
                        .gap(px(5.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(dashboard::connection_dot(connected))
                        .child(if connected {
                            "已连接"
                        } else {
                            "等待连接"
                        }),
                )
                .id(name)
                .tooltip({
                    let text = hint.clone();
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
                    .child(heading(Symbol::Radio, "连接信息", cx))
                    .child(div().flex_1())
                    .child(
                        self.form_button("retry", "立即重新连接")
                            .disabled(!self.settings.mapping_enabled)
                            .on_click(cx.listener(|this, _, _, cx| this.restart(cx))),
                    )
                    .child(self.bluetooth()),
            )
            .child(
                row()
                    .gap(px(16.))
                    .items_start()
                    .child(info(
                        "按键连接",
                        self.runtime.connected,
                        &self.runtime.input_status,
                    ))
                    .child(if mic_off {
                        column()
                            .flex_1()
                            .gap_1()
                            .child(form_caption("遥控器麦克风", cx))
                            .child(form_caption("已关闭", cx))
                            .into_any_element()
                    } else {
                        info(
                            "语音连接",
                            self.runtime.voice_ready,
                            &self.runtime.voice_status,
                        )
                        .into_any_element()
                    })
                    .child(
                        column()
                            .w(px(62.))
                            .gap_1()
                            .child(form_caption("电量", cx))
                            .child(
                                row()
                                    .gap(px(8.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(cx.theme().muted_foreground)
                                    .child(
                                        Icon::new(match battery {
                                            Some(75..) => IconName::BatteryFull,
                                            Some(35..) => IconName::BatteryMedium,
                                            Some(_) => IconName::BatteryLow,
                                            None => IconName::Battery,
                                        })
                                        .size(px(16.)),
                                    )
                                    .child(
                                        battery.map_or_else(|| "未知".into(), |v| format!("{v}%")),
                                    ),
                            ),
                    ),
            )
            .when(
                self.settings.remote().is_g10() && !self.runtime.connected,
                |d| d.child(G10_PAIRING),
            )
            .when(mic_off, |d| {
                d.child(form_caption(
                    "当前使用听写工具选择的麦克风。可在「按键 → 语音键」中开启遥控器麦克风。",
                    cx,
                ))
            })
    }

    pub(super) fn connection(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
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
                            .child(remote.short_name.clone()),
                    )
                    .when(remote.short_name != remote.model, |d| {
                        d.child(
                            caption(remote.model.clone(), cx)
                                .text_size(px(11.))
                                .line_height(px(14.))
                                .font_family("Consolas"),
                        )
                    }),
            )
            .child(self.remote_art(REMOTE_PANEL_WIDTH - 2. * PANEL_INSET, 400.))
            .child(div().w_full().h(px(36.)).child(self.remote_picker(cx)));
        let right = div()
            .overflow_y_scrollbar()
            .id("connection-scroll")
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .child(
                column()
                    .gap(px(16.))
                    .py(px(PAGE_PADDING))
                    .pr(px(PAGE_PADDING + SCROLLBAR_WIDTH))
                    .child(self.connection_info(cx))
                    .child(self.audio(window, cx))
                    .child(self.microphone_panel(cx))
                    .child(self.global_keys(cx))
                    .child(self.mouse(window, cx)),
            );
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
