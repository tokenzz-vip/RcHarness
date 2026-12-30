//! The UI keeps a snapshot of endpoint metadata. Native streams and samples
//! stay on the worker, including during an explicit loopback test.
use super::*;
use platform::voice::{self, CableStatus, Devices, Endpoint, MicPermission};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(crate) struct AudioState {
    devices: Devices,
    permission: Option<MicPermission>,
    scan_error: Option<String>,
    refreshing: bool,
    testing: Option<Arc<AtomicBool>>,
    result: Option<(Endpoint, Result<(), String>)>,
}

fn permission_status(permission: Option<MicPermission>) -> (&'static str, &'static str) {
    match permission {
        Some(MicPermission::Allowed) => (
            "已允许",
            "微信输入法引擎已有权限。请在输入法中核对录音设备。",
        ),
        Some(MicPermission::DeniedByUser) => (
            "已拒绝",
            "请在 Windows 麦克风设置中允许微信输入法引擎访问麦克风，再返回刷新。",
        ),
        Some(MicPermission::DeniedBySystem) => (
            "系统限制",
            "系统限制了微信输入法使用麦克风，请检查系统开关和组织策略。",
        ),
        Some(MicPermission::Prompt) => ("待授权", "请在微信输入法发起语音输入时确认麦克风授权。"),
        Some(MicPermission::NotRunning) => (
            "未运行",
            "未检测到微信输入法引擎。使用微信输入法时，请启动后刷新。",
        ),
        Some(MicPermission::Unknown) => (
            "无法确认",
            "无法读取微信输入法的麦克风权限，请在系统设置中检查。",
        ),
        None => ("检测中", "正在检查微信输入法的麦克风权限…"),
    }
}

fn cable_status(status: CableStatus) -> (&'static str, &'static str) {
    match status {
        CableStatus::Ready => (
            "已配对",
            "输入法使用系统默认麦克风时，请确认默认输入与录音端一致。",
        ),
        CableStatus::Missing => (
            "未检测到",
            "可从 VB-Audio 官网安装 VB-CABLE，安装后刷新设备。也可以使用已有的回环设备。",
        ),
        CableStatus::Disabled => (
            "设备已禁用",
            "请在系统声音设置中启用 CABLE Input 和 CABLE Output。",
        ),
        CableStatus::Incomplete => (
            "配对不完整",
            "未找到同一条虚拟线的两个可用端口，请检查播放和录音设备。",
        ),
        CableStatus::Ambiguous => (
            "无法自动推荐",
            "检测到多个端口。请核对设备名称，只有配对明确的虚拟线可以回读。",
        ),
    }
}

// While a receiver is pending, a previously unavailable saved endpoint can
// reappear during a refresh. A test tone still needs an explicit selection.
fn receiver_key<'a>(saved: &'a str, guide: Option<&Setup>) -> Option<&'a str> {
    (!saved.is_empty() && !guide.is_some_and(|g| g.awaiting_receiver)).then_some(saved)
}

impl Dashboard {
    fn receiver_device(&self) -> Option<&Endpoint> {
        let key = receiver_key(&self.settings.current().audio_device, self.guide.as_ref())?;
        self.audio_state.devices.selected(key)
    }

    pub(crate) fn selected_output(&self) -> Option<&Endpoint> {
        self.receiver_device().filter(|d| d.available())
    }

    pub(crate) fn permission_hint(&self) -> &'static str {
        permission_status(self.audio_state.permission).1
    }

    pub(crate) fn refresh_outputs(&mut self, cx: &mut Context<Self>) {
        if self.audio_state.refreshing {
            return;
        }
        self.audio_state.refreshing = true;
        cx.spawn(async move |view, cx| {
            let (scan, permission) = cx.background_spawn(async { voice::inspect() }).await;
            let _ = view.update(cx, |this, cx| {
                let state = &mut this.audio_state;
                state.refreshing = false;
                state.permission = Some(permission);
                state.scan_error = scan.as_ref().err().cloned();
                state.devices = scan.unwrap_or_default();
                if let Some((tested, _)) = &state.result
                    && state.devices.selected(&tested.key) != Some(tested)
                {
                    state.result = None;
                }
                if this.settings.current().remote_mic
                    && this.selected_output().is_none()
                    && this
                        .guide
                        .as_ref()
                        .is_some_and(|g| g.step > GuideStep::Audio)
                {
                    this.guide_audio_lost();
                    this.notices
                        .fault(NoticeSource::Receiver, "接收设备已不可用，请重新选择。");
                } else if this.selected_output().is_some() {
                    this.notices.resolve(NoticeSource::Receiver);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn tone_pending(&self) -> bool {
        self.audio_state.testing.is_some()
    }

    pub(crate) fn stop_audio_test(&self) {
        if let Some(cancel) = &self.audio_state.testing {
            cancel.store(true, Ordering::Release);
        }
    }

    fn test_output(&mut self, cx: &mut Context<Self>) {
        if self.tone_pending() || self.runtime.engine.voice_busy() || self.audio_state.refreshing {
            return;
        }
        let Some(device) = self.selected_output().cloned() else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.audio_state.testing = Some(cancel.clone());
        self.audio_state.result = None;
        cx.spawn(async move |view, cx| {
            let (device, result) = cx
                .background_spawn(async move {
                    let result = voice::test_output(&device, &cancel);
                    (device, result)
                })
                .await;
            let _ = view.update(cx, |this, cx| {
                if let Some(cancel) = this.audio_state.testing.take()
                    && !cancel.load(Ordering::Acquire)
                    && this.selected_output() == Some(&device)
                {
                    this.audio_state.result = Some((device, result));
                    this.refresh_outputs(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn refresh_audio_button(&self, cx: &Context<Self>) -> Button {
        self.form_button(
            "refresh-audio",
            if self.guide.is_some() {
                "刷新设备"
            } else {
                "刷新音频设备"
            },
        )
        .loading(self.audio_state.refreshing)
        .disabled(self.audio_state.refreshing || self.tone_pending())
        .on_click(cx.listener(|this, _, _, cx| {
            this.refresh_outputs(cx);
            cx.notify();
        }))
    }

    pub(crate) fn test_controls(&self, cx: &Context<Self>) -> Div {
        let selected = self.selected_output();
        let read_back = selected.is_some_and(|d| d.capture.is_some());
        let pending = self.tone_pending();
        let test = self
            .form_button(
                "tone",
                if read_back {
                    "测试虚拟麦克风"
                } else {
                    "发送 1 秒测试音"
                },
            )
            .loading(pending)
            .disabled(
                selected.is_none()
                    || pending
                    || self.audio_state.refreshing
                    || self.runtime.engine.voice_busy(),
            )
            .on_click(cx.listener(|this, _, _, cx| this.test_output(cx)));
        let result = self
            .audio_state
            .result
            .as_ref()
            .filter(|(d, _)| Some(d) == selected);
        let message = match result {
            Some((_, Err(e))) => form_caption(e.clone(), cx).text_color(error_color(cx)),
            Some((_, Ok(()))) if read_back => form_caption(
                if self.settings.current().remote_mic {
                    "已从虚拟麦克风读回测试音。实际听写还需要输入法获得麦克风权限。"
                } else {
                    "虚拟线可正常传音。勾选「使用遥控器麦克风」即可用遥控器收音。"
                },
                cx,
            ),
            Some((_, Ok(()))) => {
                form_caption("测试音已播放，请在目标应用中检查麦克风输入电平。", cx)
            }
            None if read_back => {
                form_caption("发送短测试音，仅从配对的虚拟录音端回读，不保存音频。", cx)
            }
            None => form_caption(
                "发送测试音时，在目标语音应用的麦克风设置中查看输入电平。选择扬声器会外放声音。",
                cx,
            ),
        };
        let setup_audio = self
            .guide
            .as_ref()
            .is_some_and(|g| g.step == GuideStep::Audio);
        let controls = row()
            .when(self.guide.is_none() || setup_audio, |d| {
                d.child(self.refresh_audio_button(cx))
            })
            .when(setup_audio, |d| {
                d.child(self.sound_settings("系统声音设置"))
            })
            .child(test)
            .when_some(result, |d, (_, result)| {
                let label = match (result.is_ok(), read_back) {
                    (true, true) => "回读通过",
                    (true, false) => "已播放",
                    (false, _) => "测试失败",
                };
                d.child(badge(label, result.is_ok(), cx))
            })
            .when(self.guide.is_none(), |d| {
                d.child(div().flex_1()).child(self.voice_badge(cx))
            });
        column().gap(px(16.)).child(controls).child(message)
    }

    fn choose_output(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.tone_pending()
            || self.audio_state.refreshing
            || !self
                .audio_state
                .devices
                .outputs
                .iter()
                .any(|d| d.key == key && d.available())
            || self.selected_output().is_some_and(|d| d.key == key)
        {
            return;
        }
        // In the wizard, audio is requested on the permissions step and
        // confirmed here by explicitly choosing the receiving endpoint.
        let requested = self.guide.is_some() && self.readiness().needs_audio;
        if let Some(g) = self.guide.as_mut() {
            g.awaiting_receiver = false;
        }
        let current = self.settings.current_mut();
        let enabled = current.remote_mic;
        current.remote_mic = requested;
        current.audio_device = key.into();
        self.notices.resolve(NoticeSource::Receiver);
        self.audio_state.result = None;
        if self.restart(cx) && enabled && !requested {
            self.notices
                .warn("接收设备已更换，请重新勾选「使用遥控器麦克风」。");
        }
    }

    pub(crate) fn receiver(&self, cx: &Context<Self>) -> Div {
        let state = &self.audio_state;
        let devices = &state.devices;
        let selected = self.receiver_device();
        let recommended = devices.recommended();
        let label = match selected {
            Some(device) => device.name.as_str(),
            None if receiver_key(&self.settings.current().audio_device, self.guide.as_ref())
                .is_none() =>
            {
                "选择播放端"
            }
            None if state.refreshing => "正在检测设备…",
            None => "所选设备不可用",
        };
        let busy = state.refreshing || self.tone_pending();
        let owner = cx.weak_entity();
        let remote = self.settings.selected_remote.clone();
        let choices: Vec<_> = devices
            .outputs
            .iter()
            .map(|d| {
                let title = if !d.available() {
                    format!("{} · 未配对", d.name)
                } else if Some(d) == recommended {
                    format!("{} · 推荐", d.name)
                } else {
                    d.name.clone()
                };
                (title, d.key.clone(), Some(d) == selected, d.available())
            })
            .collect();
        let picker = select_button("audio-receiver", label.to_owned(), cx)
            .w_full()
            .accessibility_label(format!("接收设备，{label}"))
            .disabled(choices.is_empty() || busy)
            .tooltip(label.to_owned())
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.scrollable(true).max_h(px(320.)).min_w(px(340.));
                for (title, key, checked, available) in &choices {
                    let owner = owner.clone();
                    let key = key.clone();
                    let remote = remote.clone();
                    menu = menu.item(
                        menu_item(title.clone())
                            .checked(*checked)
                            .disabled(!*available)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |this, cx| {
                                    if this.settings.selected_remote == remote {
                                        this.choose_output(&key, cx);
                                    }
                                });
                            }),
                    );
                }
                menu
            });
        let hint = match selected {
            Some(d) if !d.available() => "配对的录音端不可用，请检查虚拟声卡。".into(),
            Some(Endpoint {
                capture: Some(input),
                ..
            }) => format!("在目标语音应用的麦克风设置中，选择「{input}」。"),
            Some(_) => "在输入法中选择对应的回环录音端。选择扬声器会外放声音。".into(),
            None => match recommended {
                Some(d) => format!("推荐使用 {}，在输入法中选择对应的录音端。", d.name),
                None => "请选择回环设备的播放端，避免将语音发送到扬声器。".into(),
            },
        };
        column()
            .gap(px(16.))
            .child(
                row()
                    .child("接收设备")
                    .child(div().flex_1().min_w(px(0.)).child(picker))
                    .when_some(recommended, |row, d| {
                        if Some(d) == selected {
                            row.child(badge("推荐", true, cx))
                        } else {
                            row.child(
                                self.form_button("recommend", "使用推荐设备")
                                    .disabled(busy)
                                    .tooltip(d.name.clone())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(d) = this.audio_state.devices.recommended() {
                                            this.choose_output(&d.key.clone(), cx);
                                        }
                                    })),
                            )
                        }
                    }),
            )
            .child(if self.guide.is_some() {
                div().child(hint)
            } else {
                form_caption(hint, cx)
            })
            .when(self.guide.is_some(), |d| {
                d.child(div().text_color(cx.theme().muted_foreground).child(
                    "仅当目标应用使用系统默认输入时，才需要在系统声音设置中选择对应的录音端。",
                ))
            })
    }

    fn voice_badge(&self, cx: &App) -> AnyElement {
        let (label, good) = if !self.readiness().output_ready {
            ("等待接收设备", false)
        } else if !self.settings.current().remote_mic {
            ("遥控器收音已关闭", false)
        } else if self.runtime.pcm_received {
            ("已收到遥控器音频", true)
        } else if self.runtime.engine.voice_active() {
            ("等待遥控器音频", false)
        } else if !self.runtime.voice_ready {
            ("等待蓝牙语音连接", false)
        } else {
            ("等待按下语音键", true)
        };
        let detail = format!("收音：{}\n输出：{label}", self.runtime.voice_status);
        badge(label, good, cx)
            .id("audio-status")
            .role(gpui_kit::Role::Label)
            .aria_label(format!("音频状态：{label}"))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(detail.clone()).build(window, cx)
            })
            .into_any_element()
    }

    pub(crate) fn microphone_panel(&self, cx: &Context<Self>) -> Div {
        let state = &self.audio_state;
        let devices = &state.devices;
        let cable = devices.cable_status;
        let (status, hint) = if let Some(error) = state.scan_error.as_ref() {
            ("检测失败", error.as_str())
        } else if state.permission.is_none() {
            ("检测中", "正在检测虚拟声卡…")
        } else {
            cable_status(cable)
        };
        let (permission, detail) = permission_status(state.permission);
        let hint = match self
            .selected_output()
            .and_then(|d| devices.matches_default_input(d))
        {
            Some(true) if cable == CableStatus::Ready => {
                "系统默认输入已匹配。输入法可使用系统默认麦克风。"
            }
            Some(false) if cable == CableStatus::Ready => {
                "系统默认输入与虚拟线不匹配，请在输入法中指定配对的录音端。"
            }
            _ => hint,
        };
        let default = devices.default_input.as_deref().unwrap_or("未检测到");
        card(Symbol::Microphone, "虚拟麦克风与权限", cx)
            .child(
                row()
                    .child("VB-CABLE")
                    .child(div().flex_1())
                    .child(badge(status, cable == CableStatus::Ready, cx))
            )
            .child(form_caption(hint.to_owned(), cx))
            .child(
                row()
                    .when(
                        cable == CableStatus::Missing
                            && state.scan_error.is_none()
                            && state.permission.is_some(),
                        |r| {
                            r.child(
                                self.form_button("get-cable", "前往官网安装").on_click(
                                    |_, _, cx| cx.open_url("https://vb-audio.com/Cable/"),
                                ),
                            )
                        },
                    )
                    .when(self.guide.is_none(), |d| d.child(self.sound_settings("系统默认输入")))
                    .when(self.guide.is_some(), |d| d.child("系统默认输入"))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .child(default.to_owned())
                            .id("default-input")
                            .tooltip({
                                let name = default.to_owned();
                                move |w,cx| gpui_kit::component::tooltip::Tooltip::new(name.clone()).build(w, cx)
                            }),
                    ),
            )
            .child(divider(cx))
            .child(
                row()
                    .child("微信输入法麦克风权限")
                    .child(badge(
                        permission,
                        state.permission == Some(MicPermission::Allowed),
                        cx,
                    ))
                    .child(div().flex_1())
                    .child(
                        self.form_button("mic-privacy", "麦克风设置")
                            .on_click(|_, _, cx| cx.open_url("ms-settings:privacy-microphone")),
                    ),
            )
            .child(form_caption(detail, cx).line_height(px(17.)))
            .when(
                self.settings.current().remote_mic
                    && self.settings.current().voice_toggle
                    && self.selected_output().is_some_and(|d| d.is_cable),
                |panel| {
                    panel
                        .child(
                            form_checkbox("wechat-tap-sync", "自动同步微信输入法点按状态")
                                .checked(self.settings.current().sync_wechat())
                                .disabled(self.runtime.engine.voice_busy())
                                .on_change(cx.listener(|this, enabled, _, cx| {
                                    this.settings.current_mut().wechat_tap_sync = Some(*enabled);
                                    this.restart(cx);
                                })),
                        )
                        .child(form_caption(
                            "微信已在录音时直接送音，手动关掉语音框后自动停止收音。使用其他听写工具时请关闭。",
                            cx,
                        ).line_height(px(17.)))
                },
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_receiver_hides_an_old_endpoint_until_explicit_selection() {
        let mut guide = Setup::default();
        let saved = "existing-receiver";
        assert_eq!(receiver_key("", Some(&guide)), None);
        assert_eq!(receiver_key(saved, None), Some(saved));
        guide.awaiting_receiver = true;
        assert_eq!(receiver_key(saved, Some(&guide)), None);
        guide.awaiting_receiver = false;
        assert_eq!(receiver_key(saved, Some(&guide)), Some(saved));
    }

    #[test]
    fn microphone_access_is_independent_of_cable_health() {
        assert_eq!(cable_status(CableStatus::Ready).0, "已配对");
        let (status, hint) = permission_status(Some(MicPermission::DeniedByUser));
        assert_eq!(status, "已拒绝");
        assert!(hint.contains("微信输入法引擎"));
        for permission in [
            None,
            Some(MicPermission::NotRunning),
            Some(MicPermission::Unknown),
        ] {
            assert_ne!(permission_status(permission).0, status);
        }
    }
}
