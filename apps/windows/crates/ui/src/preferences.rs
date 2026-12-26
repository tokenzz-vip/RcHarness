use super::library::picker;
use super::*;
use gpui_kit::component::Disableable;

pub(super) fn version() -> &'static str {
    option_env!("RC_HARNESS_WINDOWS_VERSION")
        .filter(|s| !s.is_empty())
        .unwrap_or(env!("CARGO_PKG_VERSION"))
}

fn title(text: &'static str) -> Div {
    div()
        .text_2xl()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

fn section(name: &'static str, cx: &App) -> Div {
    column()
        .p_4()
        .border_1()
        .border_color(cx.theme().border)
        .rounded_lg()
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .child(name),
        )
}

fn summary(settings: &Settings) -> String {
    let profiles: usize = settings.remotes.values().map(|r| r.profiles.len()).sum();
    let globals: usize = settings.remotes.values().map(|r| r.globals.len()).sum();
    let bindings: usize = settings.apps.iter().map(|a| a.profiles.len()).sum();
    format!(
        "当前型号 {} · {} 个型号 · {} 个方案 · {} 个全局按键\n{} 个应用 · {} 个绑定 · {} 条常用语 · {} 个五向分配 · {} 个组合动作 · {} 次按键",
        settings.remote().short_name,
        settings.remotes.len(),
        profiles,
        globals,
        settings.apps.len(),
        bindings,
        settings.phrases.len(),
        settings.phrase_pad.len(),
        settings.macros.len(),
        settings.stats.presses
    )
}

// Both fields can also contain driver or OS errors with machine-specific data.
// Only known, static messages can be copied verbatim.
fn diagnostic_status(status: &str) -> &str {
    match status {
        "" => "未知",
        "未启用"
        | "映射已关闭"
        | "等待设置"
        | "等待按键连接"
        | "按键已连接"
        | "等待按键重连"
        | "无法枚举遥控器输入设备"
        | "未确认所选遥控器的蓝牙型号，请检查选项并重新连接"
        | "正在连接蓝牙语音…"
        | "语音连接不可用"
        | "蓝牙语音已连接"
        | "蓝牙语音已断开"
        | "未找到已配对且型号匹配的语音设备"
        | "语音协议协商超时"
        | "语音超时，已停止收音"
        | "此遥控器的语音格式不受支持"
        | "无效的语音同步帧"
        | "设备重连中" => status,
        _ => "其他状态（已省略详情）",
    }
}

pub(super) fn diagnostic(
    settings: &Settings,
    input: &str,
    voice: &str,
    battery: Option<u8>,
) -> String {
    let remote = settings.current();
    let battery = battery
        .filter(|level| *level <= 100)
        .map_or_else(|| "未知".into(), |level| format!("{level}%"));
    // Never include free-form settings, application paths, or recorded content.
    format!(
        "RcHarness {} · {} {}\n配置版本 {}\n遥控器 {} · 电量 {battery}\n按键输入 {}\n蓝牙语音 {}\n映射 {} · 遥控器麦克风 {} · 已选择接收设备 {}",
        version(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        settings.version,
        settings.remote().model,
        diagnostic_status(input),
        diagnostic_status(voice),
        settings.mapping_enabled,
        remote.remote_mic,
        !remote.audio_device.is_empty()
    )
}

fn duration(ms: u64) -> String {
    let seconds = ms / 1000;
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

impl Dashboard {
    // Only one preview request may publish a result. Navigating away or
    // selecting another file drops the previous task, including late reads.
    fn preview_backup(&mut self, restore: bool, cx: &mut Context<Self>) {
        self.pending = None;
        let dialog = (!restore).then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("选择 Windows 配置文件".into()),
            })
        });
        let backup = self.path.with_extension("before-import.json");
        self.backup_task = Some(cx.spawn(async move |view, cx| {
            let path = if let Some(dialog) = dialog {
                match dialog.await {
                    Ok(Ok(Some(paths))) => {
                        let Some(path) = paths.into_iter().next() else {
                            return;
                        };
                        path
                    }
                    Ok(Ok(None)) => return,
                    _ => {
                        let _ = view.update(cx, |this, cx| {
                            this.status = "无法打开配置文件选择窗口".into();
                            cx.notify();
                        });
                        return;
                    }
                }
            } else {
                backup
            };
            let result = cx
                .background_spawn(async move { Settings::load(&path) })
                .await;
            let _ = view.update(cx, |this, cx| {
                match result {
                    Ok(settings) => {
                        this.pending = Some(settings);
                        this.status = "请核对配置，确认后再替换".into();
                    }
                    Err(message) => this.status = format!("无法读取配置 · {message}"),
                }
                cx.notify();
            });
        }));
    }

    fn export_backup(&self, cx: &mut Context<Self>) {
        let initial = std::env::home_dir().unwrap_or_default();
        let dialog = cx.prompt_for_new_path(&initial, Some("RcHarness-Windows.json"));
        let settings = self.settings.clone();
        let current = self.path.clone();
        cx.spawn(async move |view, cx| {
            let status = match dialog.await {
                Ok(Ok(None)) => return,
                Ok(Ok(Some(path))) => {
                    cx.background_spawn(async move {
                        let backup = current.with_extension("before-import.json");
                        let recovery = current.with_extension("bak");
                        if [current, backup, recovery].iter().any(|protected| {
                            path.as_os_str().eq_ignore_ascii_case(protected.as_os_str())
                        }) {
                            return "请选择其他位置，避免覆盖当前配置或恢复副本".to_owned();
                        }
                        match settings.save_export(&path) {
                            Ok(()) => "已导出 Windows 配置".to_owned(),
                            Err(error) => format!("导出失败 · {error}"),
                        }
                    })
                    .await
                }
                _ => "无法打开保存窗口".to_owned(),
            };
            let _ = view.update(cx, |this, cx| {
                this.status = status;
                cx.notify();
            });
        })
        .detach();
    }

    fn backup_controls(&self, cx: &Context<Self>) -> Div {
        let section = section("配置导入与导出", cx);
        if let Some(next) = &self.pending {
            return section
                .child(caption("当前配置", cx))
                .child(summary(&self.settings))
                .child(caption("替换后", cx))
                .child(summary(next))
                .child(caption("仅导入你已验证的配置。替换会覆盖本机设置与统计，并保留一份恢复副本。映射和遥控器麦克风将关闭。核对按键和音频设备后，可手动重新开启。", cx))
                .child(row().justify_end()
                    .child(Button::new("cancel-import").label("取消").on_click(cx.listener(|this, _, _, cx| {
                        this.pending = None;
                        this.status = "已取消替换".into();
                        cx.notify();
                    })))
                    .child(Button::new("apply-import").primary().label("确认替换").on_click(cx.listener(|this, _, w, cx| {
                        if let Some(next) = this.pending.take() {
                            this.replace_settings(next, w, cx);
                        }
                    }))));
        }
        let backup = self.path.with_extension("before-import.json");
        section
            .child(caption(
                "备份包含应用绑定、常用语和本机设置，请妥善保存。",
                cx,
            ))
            .child(
                row()
                    .child(
                        Button::new("import")
                            .label("导入配置")
                            .on_click(cx.listener(|this, _, _, cx| this.preview_backup(false, cx))),
                    )
                    .child(
                        Button::new("export")
                            .label("导出配置")
                            .on_click(cx.listener(|this, _, _, cx| this.export_backup(cx))),
                    )
                    .child(
                        Button::new("restore")
                            .label("恢复替换前配置")
                            .disabled(!backup.is_file())
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.preview_backup(true, cx)),
                            ),
                    ),
            )
    }

    pub(crate) fn preferences(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(feedback) = &self.feedback {
            return feedback.render(cx).into_any_element();
        }
        let themes = vec![
            ("跟随系统".to_owned(), "system"),
            ("浅色".to_owned(), "light"),
            ("深色".to_owned(), "dark"),
        ];
        let label = themes
            .iter()
            .find(|(_, id)| *id == self.settings.theme)
            .map(|(label, _)| label.clone())
            .unwrap_or_else(|| "跟随系统".into());
        let startup = rcharness_platform::startup();
        let general = section("通用", cx)
            .child(self.appearance(cx))
            .child(row().justify_between().child("主题模式").child(picker(
                "theme",
                label,
                themes,
                cx,
                |this, theme, _, cx| {
                    this.settings.theme = theme.to_owned();
                    this.save(cx);
                },
            )))
            .child(
                row()
                    .justify_between()
                    .child("登录 Windows 后在后台启动")
                    .child(
                        Button::new("startup")
                            .label(if startup { "关闭" } else { "开启" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.status = match rcharness_platform::set_startup(!startup) {
                                    Ok(()) if startup => "已关闭登录启动".into(),
                                    Ok(()) => "已开启登录启动".into(),
                                    Err(error) => format!("无法更改登录启动设置 · {error}"),
                                };
                                cx.notify();
                            })),
                    ),
            );
        let support = section("诊断与支持", cx)
            .child(caption(
                "诊断信息包括版本、系统、遥控器型号、电量、连接状态和功能开关。反馈时可选择附上。",
                cx,
            ))
            .child(
                row()
                    .child(
                        Button::new("copy-diagnostic")
                            .label("复制诊断信息")
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(diagnostic(
                                    &this.settings,
                                    &this.runtime.input_status,
                                    &this.runtime.voice_status,
                                    this.runtime.battery,
                                )));
                                this.status = "诊断信息已复制到剪贴板".into();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("feedback")
                            .label("撰写反馈")
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.feedback = Some(feedback::Feedback::new(w, cx));
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("github-issue")
                            .label("直接打开 GitHub")
                            .on_click(|_, _, cx| {
                                cx.open_url(feedback::ISSUE_URL);
                            }),
                    ),
            );
        column()
            .child(title("设置"))
            .child(
                row()
                    .justify_between()
                    .child(caption(
                        format!("RcHarness for Windows · {}", version()),
                        cx,
                    ))
                    .child(
                        Button::new("check-updates")
                            .loading(self.update_pending)
                            .label("检查更新")
                            .on_click(cx.listener(|this, _, _, cx| this.check_updates(cx))),
                    ),
            )
            .child(general)
            .child(self.backup_controls(cx))
            .child(support)
            .into_any_element()
    }

    pub(crate) fn statistics(&self, cx: &mut Context<Self>) -> AnyElement {
        let stats = self
            .settings
            .stats
            .summary(platform::local_day(), self.period);
        let periods = vec![
            ("今天".into(), Some(1)),
            ("近 7 天".into(), Some(7)),
            ("全部".into(), None),
        ];
        let period = picker(
            "period",
            match self.period {
                Some(1) => "今天",
                Some(_) => "近 7 天",
                None => "全部",
            },
            periods,
            cx,
            |this, value, _, cx| {
                this.period = value;
                this.confirm_clear = false;
                cx.notify();
            },
        );
        let controls = if self.confirm_clear {
            row()
                .child(caption("清空全部记录后无法撤销", cx))
                .child(
                    Button::new("cancel-clear")
                        .label("取消")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirm_clear = false;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("confirm-clear")
                        .danger()
                        .label("确认清空")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirm_clear = false;
                            this.settings.stats = Stats::default();
                            this.save(cx);
                        })),
                )
        } else {
            row().child(
                Button::new("clear-stats")
                    .label("清空统计")
                    .disabled(self.settings.stats == Stats::default())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.confirm_clear = true;
                        cx.notify();
                    })),
            )
        };
        let mut keys: Vec<_> = stats.by_key.iter().collect();
        keys.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
        let peak = keys.first().map_or(1, |(_, value)| **value).max(1);
        let totals = row().children(
            [
                ("按键总次数", stats.presses.to_string()),
                ("语音时长", duration(stats.voice_ms)),
            ]
            .into_iter()
            .map(|(name, value)| {
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap_1()
                    .rounded_lg()
                    .p_4()
                    .bg(cx.theme().muted)
                    .child(caption(name, cx))
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(value),
                    )
            }),
        );
        let ranking = section("按键排行", cx)
            .when(keys.is_empty(), |list| {
                list.child(caption("还没有按键记录。", cx))
            })
            .children(keys.into_iter().map(|(key, value)| {
                row()
                    .child(div().w(px(120.)).truncate().child(key_name(key).to_owned()))
                    .child(
                        div()
                            .flex_1()
                            .h(px(8.))
                            .bg(cx.theme().muted)
                            .rounded_full()
                            .child(
                                div()
                                    .bg(cx.theme().primary)
                                    .h_full()
                                    .rounded_full()
                                    .w(relative(*value as f32 / peak as f32)),
                            ),
                    )
                    .child(div().min_w(px(70.)).text_right().child(value.to_string()))
            }));
        column()
            .child(
                row()
                    .justify_between()
                    .child(title("使用统计"))
                    .child(period)
                    .child(controls),
            )
            .child(caption(
                "汇总本机的按键次数、日期和语音时长。不会记录声音和听写内容。",
                cx,
            ))
            .child(totals)
            .child(ranking)
            .when(!stats.longest.is_empty(), |page| {
                page.child(section("最长语音记录", cx).children(
                    stats.longest.iter().take(15).enumerate().map(|(i, ms)| {
                        row()
                            .justify_between()
                            .child(caption(format!("第 {} 名", i + 1), cx))
                            .child(duration(*ms))
                    }),
                ))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Settings, diagnostic, duration};

    #[test]
    fn duration_keeps_hours_beyond_one_day() {
        assert_eq!(duration(0), "0:00:00");
        assert_eq!(duration(90_061_999), "25:01:01");
    }

    #[test]
    fn diagnostics_omit_user_text_and_device_names() {
        let mut settings = Settings::default();
        settings.current_mut().audio_device = "PRIVATE-DEVICE".into();
        settings.apps[0].name = "PRIVATE-APP".into();
        settings.phrases[0].text = "PRIVATE-TEXT".into();
        let report = diagnostic(&settings, "PRIVATE-PATH", "蓝牙语音已连接 PRIVATE-ID", None);
        assert!(!report.contains("PRIVATE-"));
        assert!(report.contains("电量 未知"));
    }

    #[test]
    fn diagnostics_include_known_connection_states_and_battery() {
        let report = diagnostic(
            &Settings::default(),
            "按键已连接",
            "语音协议协商超时",
            Some(73),
        );
        assert!(report.contains("按键已连接"));
        assert!(report.contains("语音协议协商超时"));
        assert!(report.contains("电量 73%"));
    }
}
