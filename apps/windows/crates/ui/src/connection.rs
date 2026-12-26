use super::*;
use gpui_kit::component::Disableable;
use library::picker;

fn card(title: &'static str, cx: &App) -> Div {
    column()
        .rounded_xl()
        .border_1()
        .border_color(cx.theme().border)
        .p_4()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_lg()
                .child(title),
        )
}
fn field(name: &'static str, value: impl IntoElement) -> Div {
    row().child(div().flex_1().child(name)).child(value)
}

impl Dashboard {
    fn tone(&mut self, cx: &mut Context<Self>) {
        let output = self.settings.current().audio_device.clone();
        self.status = format!("正在向 {output} 播放测试音");
        let task = cx
            .background_executor()
            .spawn(async move { platform::voice::test_tone(&output) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.status = match result {
                    Ok(()) => "测试音已播放，请检查目标应用的输入电平".into(),
                    Err(e) => format!("测试音失败 · {e}"),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn audio(&self, cx: &Context<Self>) -> Div {
        let r = self.settings.current();
        let available = self.devices.contains(&r.audio_device);
        let mic = r.remote_mic;
        let toggle_allowed = !mic || self.settings.remote().supports_mic_toggle();
        let label = if r.audio_device.is_empty() {
            "选择播放端点"
        } else {
            &r.audio_device
        };
        let choices = self
            .devices
            .iter()
            .map(|d| (d.clone(), d.clone()))
            .collect();
        let mut voice = card("遥控器语音", cx)
            .child(caption(self.runtime.voice_status.clone(), cx))
            .when(mic, |el| {
                el.child(caption(
                    if self.runtime.pcm_received {
                        "已收到遥控器音频并写入所选设备，请在听写工具中核对文字。"
                    } else if self.runtime.engine.voice_active() {
                        "语音快捷键已触发，正在等待遥控器音频。"
                    } else {
                        "请在目标应用试说一句话。测试音只能检查输出设备。"
                    },
                    cx,
                ))
            })
            .child(field(
                "语音快捷键",
                Button::new("shortcut")
                    .small()
                    .label(r.voice_shortcut.clone())
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.start_edit("options".into(), 0, false, w, cx)
                    })),
            ))
            .children(self.editing(cx))
            .child(field(
                "触发方式",
                picker(
                    "trigger",
                    if r.voice_toggle {
                        "点按切换"
                    } else {
                        "按住说话"
                    },
                    if toggle_allowed {
                        vec![("按住说话".into(), false), ("点按切换".into(), true)]
                    } else {
                        vec![("按住说话".into(), false)]
                    },
                    cx,
                    |this, toggle, _, cx| {
                        this.settings.current_mut().voice_toggle = toggle;
                        this.restart(cx);
                    },
                ),
            ))
            .child(caption(
                "将快捷键设为目标应用的语音热键。若使用电脑麦克风，请保持下方遥控器麦克风关闭。",
                cx,
            ))
            .child(
                div()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_3()
                    .child("音频输出"),
            )
            .child(caption(
                "请选虚拟音频设备的播放端，在目标应用选对应的录音端。选择扬声器会外放声音。",
                cx,
            ))
            .child(
                row()
                    .child(picker(
                        "output",
                        label.to_string(),
                        choices,
                        cx,
                        |this, device, _, cx| {
                            let current = this.settings.current_mut();
                            if device != current.audio_device {
                                current.remote_mic = false;
                                current.audio_device = device;
                                this.restart(cx);
                            }
                        },
                    ))
                    .child(
                        Button::new("refresh")
                            .small()
                            .label("刷新设备")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.devices = platform::voice::devices();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("tone")
                            .small()
                            .label("测试音")
                            .disabled(!available || self.runtime.engine.voice_active())
                            .on_click(cx.listener(|this, _, _, cx| this.tone(cx))),
                    ),
            )
            .child(field(
                "使用遥控器麦克风",
                Button::new("mic")
                    .small()
                    .when(mic, |b| b.primary())
                    .label(if mic { "已开启" } else { "开启" })
                    .disabled(!mic && !available)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let supports = this.settings.remote().supports_mic_toggle();
                        let r = this.settings.current_mut();
                        r.remote_mic = !r.remote_mic;
                        if r.remote_mic && !supports {
                            r.voice_toggle = false;
                        }
                        this.restart(cx);
                    })),
            ))
            .child(field(
                "麦克风增益",
                picker(
                    "gain",
                    format!("+{} dB", r.gain_db),
                    (0..=24).map(|v| (format!("+{v} dB"), v)).collect(),
                    cx,
                    |this, gain, _, cx| {
                        this.settings.current_mut().gain_db = gain;
                        this.restart(cx);
                    },
                ),
            ));
        if !available && !r.audio_device.is_empty() {
            voice = voice.child(caption("所选设备不可用，请刷新设备或重新选择。", cx));
        }
        if !toggle_allowed {
            voice = voice.child(caption("此型号使用遥控器麦克风时仅支持按住说话。", cx));
        }
        voice
    }

    fn mouse(&self, cx: &Context<Self>) -> Div {
        let r = self.settings.current();
        let active = self.runtime.engine.mouse_mode();
        let mut panel = card("鼠标模式", cx)
            .child(field(
                "方向键控制指针",
                Button::new("mouse")
                    .small()
                    .when(active, |b| b.primary())
                    .label(if active {
                        "退出鼠标模式"
                    } else {
                        "进入鼠标模式"
                    })
                    .disabled(!self.settings.setup_done || !self.settings.mapping_enabled)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_mouse(cx))),
            ))
            .child(field(
                "指针速度",
                picker(
                    "speed",
                    r.mouse_speed.to_string(),
                    (1..=40).map(|i| (i.to_string(), i)).collect(),
                    cx,
                    |this, speed, _, cx| {
                        this.settings.current_mut().mouse_speed = speed;
                        this.save(cx);
                    },
                ),
            ));
        for (i, (title, key, other)) in [
            ("左键", &r.mouse_left, &r.mouse_right),
            ("右键", &r.mouse_right, &r.mouse_left),
        ]
        .into_iter()
        .enumerate()
        {
            let mut choices = vec![("未分配".to_owned(), String::new())];
            choices.extend(
                self.settings
                    .remote()
                    .inputs
                    .iter()
                    .filter(|k| {
                        !PAD_KEYS[..4].contains(&k.as_str())
                            && *k != "options"
                            && !r.globals.contains_key(*k)
                            && *k != other
                    })
                    .map(|k| (key_name(k).to_owned(), k.clone())),
            );
            panel = panel.child(field(
                title,
                picker(
                    ("click", i),
                    if key.is_empty() {
                        "未分配"
                    } else {
                        key_name(key)
                    }
                    .to_owned(),
                    choices,
                    cx,
                    move |this, key, _, cx| {
                        let r = this.settings.current_mut();
                        if i == 0 {
                            r.mouse_left = key;
                        } else {
                            r.mouse_right = key;
                        }
                        this.save(cx);
                    },
                ),
            ));
        }
        panel
    }

    fn global_keys(&self, cx: &Context<Self>) -> Div {
        let s = &self.settings;
        let mut panel = card("全局按键", cx).child(caption(
            "选择空闲按键可转移整组动作。原按键恢复为方案设置，冲突的鼠标点击绑定将解除。",
            cx,
        ));
        if s.current().globals.is_empty() {
            return panel.child(caption("请先在按键映射中将按键设为全局。", cx));
        }
        for (index, (source, binding)) in s.current().globals.iter().enumerate() {
            let choices = s
                .remote()
                .inputs
                .iter()
                .filter(|k| k.as_str() != "options" && !s.current().globals.contains_key(*k))
                .map(|k| (key_name(k).to_owned(), k.clone()))
                .collect();
            let id = source.clone();
            let summary = format!(
                "{}   ·   {}",
                key_name(source),
                s.action_label(&binding.single)
            );
            panel = panel.child(row().child(div().flex_1().truncate().child(summary)).child(
                picker(
                    ("global-target", index),
                    "移至按键",
                    choices,
                    cx,
                    move |this, target, _, cx| {
                        if this.settings.move_global(&id, &target) {
                            this.save(cx);
                        }
                    },
                ),
            ));
        }
        panel
    }

    pub(super) fn connection(&self, cx: &Context<Self>) -> AnyElement {
        let remote = self.settings.remote();
        let ready = self.settings.setup_done;
        let how = match remote.id.as_str() {
            "g10s-pro-bt" => {
                "同时长按 OK 和返回，指示灯闪烁后连接 G10_REMOTE。关闭飞鼠再测试按键。"
            }
            "google-g9n9n" => {
                "同时长按返回和主页，待指示灯闪烁后，在蓝牙设置中选择 Chromecast 遥控器。"
            }
            _ => "同时长按主页和菜单，待遥控器出现在蓝牙列表后松开，再选择对应设备。",
        };
        let title = if !ready {
            "连接你的遥控器"
        } else if remote.has_voice() {
            "连接与语音"
        } else {
            "连接与按键"
        };
        let mut steps = card(
            if ready {
                "蓝牙连接"
            } else {
                "先在 Windows 中配对"
            },
            cx,
        )
        .child(caption(how, cx))
        .child(
            row()
                .child(
                    Button::new("pair")
                        .small()
                        .label("打开蓝牙设置")
                        .on_click(cx.listener(|_, _, _, cx| cx.open_url("ms-settings:bluetooth"))),
                )
                .when(ready, |el| {
                    el.child(
                        Button::new("retry")
                            .small()
                            .label("重新连接")
                            .disabled(!self.settings.mapping_enabled)
                            .on_click(cx.listener(|this, _, _, cx| this.restart(cx))),
                    )
                }),
        )
        .child(caption(
            "映射仅针对所选型号。Windows 可能同时执行原按键的系统操作。",
            cx,
        ));
        if ready {
            steps = steps
                .child(caption(self.runtime.input_status.clone(), cx))
                .when_some(self.runtime.last_key, |el, (key, _)| {
                    el.child(format!("刚刚按下了{}", key_name(key)))
                });
        } else {
            steps = steps.child(
                Button::new("setup")
                    .primary()
                    .label("启用映射并查看按键")
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.settings.setup_done = true;
                        this.settings.mapping_enabled = true;
                        this.restart(cx);
                        this.navigate(Page::Mapping, w, cx);
                    })),
            );
        }
        let left = div()
            .flex_shrink_0()
            .w(px(210.))
            .flex()
            .flex_col()
            .gap_3()
            .items_center()
            .rounded_xl()
            .bg(cx.theme().muted.opacity(0.64))
            .p_4()
            .child(
                img(self.remote_image.clone())
                    .w(px(150.))
                    .h(px(294.))
                    .object_fit(ObjectFit::Contain),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(remote.short_name.clone()),
            )
            .child(caption(remote.model.clone(), cx))
            .child(caption("在右上角切换型号", cx));
        let mut right = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap_4()
            .child(steps);
        if remote.has_voice() {
            right = right.child(self.audio(cx));
        }
        column()
            .gap_4()
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                row()
                    .items_start()
                    .gap_4()
                    .child(left)
                    .child(right.child(self.global_keys(cx)).child(self.mouse(cx))),
            )
            .into_any_element()
    }
}
