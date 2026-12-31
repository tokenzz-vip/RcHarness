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
            tr("已允许", "Allowed"),
            tr(
                "微信输入法引擎已有权限。请在输入法中核对录音设备。",
                "WeType has mic access. Check which recording device it uses.",
            ),
        ),
        Some(MicPermission::DeniedByUser) => (
            tr("已拒绝", "Denied"),
            tr(
                "请在 Windows 麦克风设置中允许微信输入法引擎访问麦克风，再返回刷新。",
                "Allow WeType to use the mic in Windows microphone settings, then refresh.",
            ),
        ),
        Some(MicPermission::DeniedBySystem) => (
            tr("系统限制", "Restricted"),
            tr(
                "系统限制了微信输入法使用麦克风，请检查系统开关和组织策略。",
                "Windows restricts mic access for WeType. Check system settings and organization policies.",
            ),
        ),
        Some(MicPermission::Prompt) => (
            tr("待授权", "Pending"),
            tr(
                "请在微信输入法发起语音输入时确认麦克风授权。",
                "Allow microphone access when you start voice input in WeType.",
            ),
        ),
        Some(MicPermission::NotRunning) => (
            tr("未运行", "Not running"),
            tr(
                "未检测到微信输入法引擎。使用微信输入法时，请启动后刷新。",
                "WeType is not running. If you use it, start it and refresh.",
            ),
        ),
        Some(MicPermission::Unknown) => (
            tr("无法确认", "Unknown"),
            tr(
                "无法读取微信输入法的麦克风权限，请在系统设置中检查。",
                "Unable to read WeType mic permissions. Check Windows settings.",
            ),
        ),
        None => (
            tr("检测中", "Checking"),
            tr(
                "正在检查微信输入法的麦克风权限…",
                "Checking WeType microphone access…",
            ),
        ),
    }
}

fn cable_status(status: CableStatus) -> (&'static str, &'static str) {
    match status {
        CableStatus::Ready => (
            tr("已配对", "Paired"),
            tr(
                "输入法使用系统默认麦克风时，请确认默认输入与录音端一致。",
                "If your dictation app uses the default mic, set the paired recording device as the default input.",
            ),
        ),
        CableStatus::Missing => (
            tr("未检测到", "Not found"),
            tr(
                "可从 VB-Audio 官网安装 VB-CABLE，安装后刷新设备。也可以使用已有的回环设备。",
                "Install VB-CABLE from VB-Audio and refresh devices, or choose an existing loopback device.",
            ),
        ),
        CableStatus::Disabled => (
            tr("设备已禁用", "Disabled"),
            tr(
                "请在系统声音设置中启用 CABLE Input 和 CABLE Output。",
                "Enable CABLE Input and CABLE Output in Windows sound settings.",
            ),
        ),
        CableStatus::Incomplete => (
            tr("配对不完整", "Incomplete pair"),
            tr(
                "未找到同一条虚拟线的两个可用端口，请检查播放和录音设备。",
                "Both ends of the virtual cable must be available. Check playback and recording devices.",
            ),
        ),
        CableStatus::Ambiguous => (
            tr("无法自动推荐", "Multiple devices"),
            tr(
                "检测到多个端口。请核对设备名称，只有配对明确的虚拟线可以回读。",
                "Check the device names. Only a uniquely paired virtual cable supports a loopback test.",
            ),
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
                    this.notices.fault(
                        NoticeSource::Receiver,
                        tr(
                            "接收设备已不可用，请重新选择。",
                            "This receiver is unavailable. Choose another device.",
                        ),
                    );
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
                tr("刷新设备", "Refresh")
            } else {
                tr("刷新音频设备", "Refresh devices")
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
                    tr("测试虚拟麦克风", "Test virtual mic")
                } else {
                    tr("发送 1 秒测试音", "Play 1s test tone")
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
            Some((_, Err(e))) => {
                form_caption(localize_status(e).to_owned(), cx).text_color(error_color(cx))
            }
            Some((_, Ok(()))) if read_back => form_caption(
                if self.settings.current().remote_mic {
                    tr(
                        "已从虚拟麦克风读回测试音。实际听写还需要输入法获得麦克风权限。",
                        "The virtual mic received the tone. Your dictation app still needs microphone access.",
                    )
                } else {
                    tr(
                        "虚拟线可正常传音。勾选「使用遥控器麦克风」即可用遥控器收音。",
                        "Audio reached the virtual mic. Select “Use remote mic” to record from the remote.",
                    )
                },
                cx,
            ),
            Some((_, Ok(()))) => form_caption(
                tr(
                    "测试音已播放，请在目标应用中检查麦克风输入电平。",
                    "Test tone played. Check the input level in your dictation app.",
                ),
                cx,
            ),
            None if read_back => form_caption(
                tr(
                    "发送短测试音，仅从配对的虚拟录音端回读，不保存音频。",
                    "A short tone is captured only from the paired virtual mic. No audio is saved.",
                ),
                cx,
            ),
            None => form_caption(
                tr(
                    "发送测试音时，在目标语音应用的麦克风设置中查看输入电平。选择扬声器会外放声音。",
                    "Watch the mic input level in your dictation app during the test. Choosing speakers plays the tone aloud.",
                ),
                cx,
            ),
        };
        let setup_audio = self
            .guide
            .as_ref()
            .is_some_and(|g| g.step == GuideStep::Audio);
        let controls = row()
            .flex_wrap()
            .when(self.guide.is_none() || setup_audio, |d| {
                d.child(self.refresh_audio_button(cx))
            })
            .when(setup_audio, |d| {
                d.child(self.sound_settings(tr("系统声音设置", "Sound settings")))
            })
            .child(test)
            .when_some(result, |d, (_, result)| {
                let label = match (result.is_ok(), read_back) {
                    (true, true) => tr("回读通过", "Test passed"),
                    (true, false) => tr("已播放", "Played"),
                    (false, _) => tr("测试失败", "Test failed"),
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
        let enabled = self.settings.current().remote_mic;
        self.settings.set_remote_microphone(requested);
        self.settings.current_mut().audio_device = key.into();
        self.notices.resolve(NoticeSource::Receiver);
        self.audio_state.result = None;
        if self.restart(cx) && enabled && !requested {
            self.notices.warn(tr(
                "接收设备已更换，请重新勾选「使用遥控器麦克风」。",
                "Receiver changed. Select “Use remote mic” again.",
            ));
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
                tr("选择播放端", "Choose a playback device")
            }
            None if state.refreshing => tr("正在检测设备…", "Finding devices…"),
            None => tr("所选设备不可用", "Device unavailable"),
        };
        let busy = state.refreshing || self.tone_pending();
        let owner = cx.weak_entity();
        let remote = self.settings.selected_remote.clone();
        let choices: Vec<_> = devices
            .outputs
            .iter()
            .map(|d| {
                let title = if !d.available() {
                    tr_format!("{} · 未配对", "{} · Unpaired", d.name)
                } else if Some(d) == recommended {
                    tr_format!("{} · 推荐", "{} · Recommended", d.name)
                } else {
                    d.name.clone()
                };
                (title, d.key.clone(), Some(d) == selected, d.available())
            })
            .collect();
        let picker = select_button("audio-receiver", label.to_owned(), cx)
            .w_full()
            .accessibility_label(tr_format!("接收设备，{label}", "Receiver, {label}"))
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
            Some(d) if !d.available() => tr("配对的录音端不可用，请检查虚拟声卡。", "The paired recording device is unavailable. Check the virtual audio cable.").into(),
            Some(Endpoint {
                capture: Some(input),
                ..
            }) => tr_format!("在目标语音应用的麦克风设置中，选择「{input}」。", "Select “{input}” as the mic in your dictation app."),
            Some(_) => tr("在输入法中选择对应的回环录音端。选择扬声器会外放声音。", "Choose the matching loopback input in your dictation app. Selecting speakers plays audio aloud.").into(),
            None => match recommended {
                Some(d) => tr_format!("推荐使用 {}，在输入法中选择对应的录音端。", "We recommend {}. Select the paired recording device in your dictation app.", d.name),
                None => tr("请选择回环设备的播放端，避免将语音发送到扬声器。", "Choose a loopback playback device to keep your voice off the speakers.").into(),
            },
        };
        column()
            .gap(px(16.))
            .child(
                row()
                    .child(tr("接收设备", "Receiver"))
                    .child(div().flex_1().min_w(px(0.)).child(picker))
                    .when_some(recommended, |row, d| {
                        if Some(d) == selected {
                            row.child(badge(tr("推荐", "Recommended"), true, cx))
                        } else {
                            row.child(
                                self.form_button("recommend", tr("使用推荐设备", "Use suggested"))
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
                    tr("仅当目标应用使用系统默认输入时，才需要在系统声音设置中选择对应的录音端。", "Only change the default input in Sound settings if your app uses the system default microphone."),
                ))
            })
    }

    fn voice_badge(&self, cx: &App) -> AnyElement {
        let (label, good) = if !self.readiness().output_ready {
            (tr("等待接收设备", "Waiting for receiver"), false)
        } else if !self.settings.current().remote_mic {
            (tr("遥控器收音已关闭", "Remote mic off"), false)
        } else if self.runtime.pcm_received {
            (tr("已收到遥控器音频", "Receiving audio"), true)
        } else if self.runtime.engine.voice_active() {
            (tr("等待遥控器音频", "Waiting for audio"), false)
        } else if !self.runtime.voice_ready {
            (tr("等待蓝牙语音连接", "Waiting for Bluetooth audio"), false)
        } else {
            (tr("等待按下语音键", "Waiting for Voice"), true)
        };
        let detail = tr_format!(
            "收音：{}\n输出：{label}",
            "Input · {}\nOutput · {label}",
            localize_status(&self.runtime.voice_status)
        );
        badge(label, good, cx)
            .id("audio-status")
            .role(gpui_kit::Role::Label)
            .aria_label(tr_format!("音频状态：{label}", "Audio · {label}"))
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
            (tr("检测失败", "Scan failed"), localize_status(error))
        } else if state.permission.is_none() {
            (
                tr("检测中", "Checking"),
                tr("正在检测虚拟声卡…", "Checking virtual audio devices…"),
            )
        } else {
            cable_status(cable)
        };
        let (permission, detail) = permission_status(state.permission);
        let hint = match self
            .selected_output()
            .and_then(|d| devices.matches_default_input(d))
        {
            Some(true) if cable == CableStatus::Ready => tr(
                "系统默认输入已匹配。输入法可使用系统默认麦克风。",
                "The default input matches. Your dictation app can use the default microphone.",
            ),
            Some(false) if cable == CableStatus::Ready => tr(
                "系统默认输入与虚拟线不匹配，请在输入法中指定配对的录音端。",
                "The default input differs. Choose the paired recording device in your dictation app.",
            ),
            _ => hint,
        };
        let default = devices
            .default_input
            .as_deref()
            .unwrap_or(tr("未检测到", "Not found"));
        card(Symbol::Microphone, tr("虚拟麦克风与权限", "Virtual mic and permissions"), cx)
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
                                self.form_button("get-cable", tr("前往官网安装", "Get VB-CABLE")).on_click(
                                    |_, _, cx| cx.open_url("https://vb-audio.com/Cable/"),
                                ),
                            )
                        },
                    )
                    .when(self.guide.is_none(), |d| d.child(self.sound_settings(tr("系统默认输入", "Default input"))))
                    .when(self.guide.is_some(), |d| d.child(tr("系统默认输入", "Default input")))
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
                    .child(tr("微信输入法麦克风权限", "WeType mic access"))
                    .child(badge(
                        permission,
                        state.permission == Some(MicPermission::Allowed),
                        cx,
                    ))
                    .child(div().flex_1())
                    .child(
                        self.form_button("mic-privacy", tr("麦克风设置", "Microphone"))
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
                            form_checkbox("wechat-tap-sync", tr("自动同步微信输入法点按状态", "Sync tap mode with WeType"))
                                .checked(self.settings.current().sync_wechat())
                                .disabled(self.runtime.engine.voice_busy())
                                .on_change(cx.listener(|this, enabled, _, cx| {
                                    this.settings.current_mut().wechat_tap_sync = Some(*enabled);
                                    this.restart(cx);
                                })),
                        )
                        .child(form_caption(
                            tr("微信已在录音时直接送音，手动关掉语音框后自动停止收音。使用其他听写工具时请关闭。", "Send audio directly when WeType is recording and stop when you close its voice panel. Turn this off for other dictation apps."),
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
