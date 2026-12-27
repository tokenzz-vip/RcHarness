use super::dashboard::{palette, toggle};
use super::*;
use gpui_kit::{
    assets::IconName as Symbol,
    component::{Disableable, Icon},
};

pub(super) use platform::updates::installed as version;

fn separator(cx: &App) -> Div {
    div().w_full().h(px(1.)).bg(cx.theme().border)
}

fn pref(
    icon: Symbol,
    name: &'static str,
    detail: &'static str,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    row()
        .gap(px(12.))
        .py(px(6.))
        .child(
            row().w(px(28.)).flex_shrink_0().justify_center().child(
                Icon::new(icon)
                    .size(px(17.))
                    .text_color(cx.theme().muted_foreground),
            ),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .pr(px(18.))
                .child(
                    div()
                        .line_height(px(16.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(name),
                )
                .when(!detail.is_empty(), |d| {
                    d.child(caption(detail, cx).line_height(px(15.)))
                }),
        )
        .child(control)
}

pub(super) fn segment(
    id: &'static str,
    i: usize,
    label: &'static str,
    selected: bool,
    cx: &App,
) -> gpui_kit::Stateful<Div> {
    div()
        .id((id, i))
        .flex()
        .items_center()
        .justify_center()
        .h(px(22.))
        .flex_1()
        .cursor_pointer()
        .text_size(px(BODY_SIZE))
        .rounded(px(5.))
        .hover(|d| d.bg(cx.theme().foreground.opacity(0.05)))
        .when(selected, |d| {
            d.bg(if cx.theme().is_dark() {
                rgb(0x585858)
            } else {
                rgb(0xffffff)
            })
            .shadow_sm()
            .font_weight(FontWeight::MEDIUM)
        })
        .child(label)
}

pub(super) fn segments(cx: &App) -> Div {
    row()
        .p(px(2.))
        .gap(px(1.))
        .rounded(px(7.))
        .w(px(240.))
        .bg(cx.theme().muted)
}

fn section(icon: Symbol, name: &'static str, cx: &App) -> Div {
    panel(cx).child(
        row()
            .child(
                Icon::new(icon)
                    .size(px(16.))
                    .text_color(cx.theme().muted_foreground),
            )
            .line_height(px(19.))
            .text_size(px(15.))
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
                        let updates = platform::updates::preferences_path(&current);
                        let guide = current.with_extension("setup");
                        let archive = current.with_extension("before-g10s.json");
                        if [current, backup, recovery, updates, guide, archive]
                            .iter()
                            .any(|protected| {
                                path.as_os_str().eq_ignore_ascii_case(protected.as_os_str())
                            })
                        {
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
        if let Some(next) = &self.pending {
            return section(Symbol::ArrowUpDown, "配置导入与导出", cx)
                .child(caption("当前配置", cx))
                .child(summary(&self.settings))
                .child(caption("替换后", cx))
                .child(summary(next))
                .child(caption("仅导入你已验证的配置。替换会覆盖本机设置与统计，并保留一份恢复副本。映射和遥控器麦克风将关闭。核对按键和音频设备后，可手动重新开启。", cx))
                .child(row().justify_end()
                    .child(Button::new("cancel-import").body_label("取消").on_click(cx.listener(|this, _, _, cx| {
                        this.pending = None;
                        this.status = "已取消替换".into();
                        cx.notify();
                    })))
                    .child(Button::new("apply-import").primary().body_label("确认替换").on_click(cx.listener(|this, _, w, cx| {
                        if let Some(next) = this.pending.take() {
                            this.replace_settings(next, w, cx);
                        }
                    }))));
        }
        let backup = self.path.with_extension("before-import.json");
        pref(
            Symbol::ArrowUpDown,
            "配置导入与导出",
            "备份全局按键、鼠标设置、键位方案、应用绑定、组合动作和常用语。",
            row()
                .child(
                    Button::new("export")
                        .small()
                        .body_label("导出配置")
                        .on_click(cx.listener(|this, _, _, cx| this.export_backup(cx))),
                )
                .child(
                    Button::new("import")
                        .small()
                        .body_label("导入配置")
                        .on_click(cx.listener(|this, _, _, cx| this.preview_backup(false, cx))),
                )
                .child(
                    Button::new("restore")
                        .small()
                        .body_label("恢复替换前配置")
                        .disabled(!backup.is_file())
                        .on_click(cx.listener(|this, _, _, cx| this.preview_backup(true, cx))),
                ),
            cx,
        )
    }

    pub(crate) fn preferences(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let startup = platform::startup();
        let startup_controls = row()
            .gap(px(16.))
            .child(
                row()
                    .id("startup")
                    .cursor_pointer()
                    .child("登录时启动")
                    .child(toggle(startup, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.status = match platform::set_startup(!startup) {
                            Ok(()) => String::new(),
                            Err(error) => format!("无法更改登录启动设置 · {error}"),
                        };
                        cx.notify();
                    })),
            )
            .child(
                row()
                    .id("launch-panel")
                    .cursor_pointer()
                    .child("启动时打开主面板")
                    .child(toggle(!self.settings.start_hidden, cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.start_hidden = !this.settings.start_hidden;
                        this.save(cx);
                    })),
            );
        let themes = segments(cx).children(
            [("跟随系统", "system"), ("浅色", "light"), ("深色", "dark")]
                .into_iter()
                .enumerate()
                .map(|(i, (name, mode))| {
                    segment("theme", i, name, self.settings.theme == mode, cx).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.settings.theme = mode.to_owned();
                            this.save(cx);
                        }),
                    )
                }),
        );
        let options = [
            ("经典灰", Accent::Graphite),
            ("钴蓝", Accent::Cobalt),
            ("湖蓝绿", Accent::Teal),
            ("鸢尾紫", Accent::Iris),
        ];
        let current = self.settings.accent;
        let accents = row()
            .w(px(240.))
            .flex_shrink_0()
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(cx.theme().ring)
                    .child(
                        options
                            .iter()
                            .find(|(_, accent)| *accent == current)
                            .unwrap()
                            .0,
                    ),
            )
            .children(options.into_iter().enumerate().map(|(i, (name, accent))| {
                let colors = palette(accent, cx.theme().is_dark());
                let selected = current == accent;
                row()
                    .id(("accent", i))
                    .size(px(30.))
                    .rounded_full()
                    .cursor_pointer()
                    .justify_center()
                    .when(selected, |item| {
                        item.border(px(1.5)).border_color(colors.ink)
                    })
                    .child(
                        row()
                            .size(px(22.))
                            .rounded_full()
                            .justify_center()
                            .bg(colors.action)
                            .when(selected, |dot| {
                                dot.child(
                                    Icon::new(Symbol::Check)
                                        .size(px(13.))
                                        .text_color(rgb(0xffffff)),
                                )
                            }),
                    )
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(name).build(window, cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.accent = accent;
                        this.save(cx);
                    }))
            }));
        let general = section(Symbol::Settings, "通用", cx)
            .gap(px(12.))
            .child(self.backup_controls(cx))
            .child(separator(cx))
            .child(pref(Symbol::Power, "启动行为", "", startup_controls, cx))
            .child(separator(cx))
            .child(pref(
                Symbol::CaseSensitive,
                "显示键位方案前缀",
                "显示方案所属遥控器的固定前缀，隐藏不影响已保存的方案。",
                toggle(self.settings.show_prefix, cx)
                    .id("prefix")
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.show_prefix = !this.settings.show_prefix;
                        this.save(cx);
                    })),
                cx,
            ))
            .child(separator(cx))
            .child(pref(
                Symbol::Globe,
                "应用语言",
                "",
                caption("简体中文", cx).text_size(px(13.)),
                cx,
            ))
            .child(separator(cx))
            .child(pref(
                Symbol::Contrast,
                "主题模式",
                "更改窗口与弹窗的明暗外观。",
                themes,
                cx,
            ))
            .child(separator(cx))
            .child(pref(
                Symbol::Palette,
                "颜色模式",
                "用于选中项、主要操作和按键反馈。",
                accents,
                cx,
            ))
            .child(separator(cx))
            .child(pref(
                Symbol::RotateCcw,
                "首次使用",
                "按所选型号逐步检查权限和遥控器功能，可随时继续未完成的设置。",
                Button::new("guide")
                    .small()
                    .body_label(if self.settings.setup_done {
                        "重新运行设置向导"
                    } else {
                        "继续设置向导"
                    })
                    .on_click(cx.listener(|this, _, w, cx| this.open_guide(w, cx))),
                cx,
            ));
        let permissions = section(Symbol::ShieldCheck, "权限", cx)
            .gap(px(12.))
            .child(pref(
                Symbol::Bluetooth,
                "蓝牙",
                "配对遥控器并检查 Windows 蓝牙设置。",
                Button::new("bluetooth-settings")
                    .small()
                    .body_label("打开蓝牙设置")
                    .on_click(|_, _, cx| cx.open_url("ms-settings:bluetooth")),
                cx,
            ))
            .child(separator(cx))
            .child(pref(
                Symbol::Keyboard,
                "输入监控",
                "Windows 通过 Raw Input 接收遥控器按键。权限更高的应用可能拒绝快捷键。",
                caption(
                    if self.runtime.listening() {
                        "已启用"
                    } else {
                        "未启用"
                    },
                    cx,
                ),
                cx,
            ))
            .child(separator(cx))
            .child(pref(
                Symbol::Mic,
                "麦克风",
                self.permission_hint(),
                Button::new("mic-settings")
                    .small()
                    .body_label("打开系统设置")
                    .on_click(|_, _, cx| cx.open_url("ms-settings:privacy-microphone")),
                cx,
            ));
        let support = section(Symbol::Stethoscope, "诊断与支持", cx).child(
            row()
                .child(
                    caption("复制权限和连接状态，帮助排查问题。", cx)
                        .text_size(px(13.))
                        .flex_1(),
                )
                .child(
                    Button::new("copy-diagnostic")
                        .small()
                        .body_label("复制诊断信息")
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
                    Button::new("refresh-status")
                        .small()
                        .body_label("刷新状态")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh_outputs(cx);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("feedback")
                        .small()
                        .body_label("提交反馈")
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.status.clear();
                            this.feedback = Some(feedback::Feedback::new(w, cx));
                            cx.notify();
                        })),
                ),
        );
        column()
            .gap(px(16.))
            .child(self.about(cx))
            .child(permissions)
            .child(general)
            .child(support)
            .into_any_element()
    }

    pub(super) fn statistics_controls(&self, cx: &Context<Self>) -> Div {
        let periods = segments(cx).w(px(230.)).children(
            [("今天", Some(1)), ("最近 7 天", Some(7)), ("全部", None)]
                .into_iter()
                .enumerate()
                .map(|(i, (name, period))| {
                    segment("stats-period", i, name, self.period == period, cx).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.period = period;
                            this.confirm_clear = false;
                            cx.notify();
                        }),
                    )
                }),
        );
        let controls = if self.confirm_clear {
            row()
                .child(caption(
                    "将删除所有按键次数和语音时长记录，且无法恢复。",
                    cx,
                ))
                .child(
                    Button::new("cancel-clear")
                        .small()
                        .body_label("取消")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirm_clear = false;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("confirm-clear")
                        .danger()
                        .small()
                        .body_label("清除统计")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirm_clear = false;
                            this.settings.stats = Stats::default();
                            this.save(cx);
                        })),
                )
        } else {
            row().child(
                Button::new("clear-stats")
                    .small()
                    .sized_label("清除统计", 11.)
                    .disabled(self.settings.stats == Stats::default())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.confirm_clear = true;
                        cx.notify();
                    })),
            )
        };

        if self.confirm_clear {
            return controls;
        }
        row().gap(px(16.)).child(periods).child(controls).child(
            row()
                .child(
                    Icon::new(Symbol::Lock)
                        .size(px(14.))
                        .text_color(cx.theme().muted_foreground),
                )
                .child(caption("数据仅存本机", cx)),
        )
    }

    pub(crate) fn statistics(&self, cx: &mut Context<Self>) -> AnyElement {
        let summary = self
            .settings
            .stats
            .usage_summary(platform::local_day(), self.period);
        let stats = &summary.totals;
        let mut keys: Vec<_> = stats.by_key.iter().filter(|(_, n)| **n > 0).collect();
        keys.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
        let colors = palette(self.settings.accent, cx.theme().is_dark());
        let rank = |i: usize| {
            row()
                .size(px(22.))
                .justify_center()
                .rounded(px(4.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(11.))
                .text_color(if i < 3 {
                    colors.ink
                } else {
                    cx.theme().muted_foreground
                })
                .bg(if i < 3 {
                    colors.selection
                } else {
                    cx.theme().muted
                })
                .child((i + 1).to_string())
        };
        let totals = row().gap(px(12.)).children(
            [
                ("按键总次数", stats.presses.to_string()),
                ("语音时长", duration(stats.voice_ms)),
                ("使用天数", summary.active_days.to_string()),
                (
                    "最长单次语音",
                    duration(stats.longest.first().copied().unwrap_or(0)),
                ),
            ]
            .into_iter()
            .map(|(name, value)| {
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(12.))
                    .rounded(px(10.))
                    .p(px(15.))
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(panel_bg(cx))
                    .child(caption(name, cx).text_size(px(13.)).line_height(px(16.)))
                    .child(
                        div()
                            .text_size(px(26.))
                            .line_height(px(32.))
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(value),
                    )
            }),
        );
        let ranking = section(Symbol::ChartColumn, "按键使用排行 · 全部按键", cx)
            .flex_1()
            .min_w(px(0.))
            .when(keys.is_empty(), |list| {
                list.child(caption("此时间范围内还没有按键记录", cx))
            })
            .when(!keys.is_empty(), |panel| {
                panel.child(
                    column()
                        .gap(px(8.))
                        .children(keys.into_iter().enumerate().map(|(i, (key, value))| {
                            row()
                                .min_h(px(24.))
                                .child(rank(i))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .truncate()
                                        .child(key_name(key).to_owned()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_family("Consolas")
                                        .text_right()
                                        .child(format!("{value} 次")),
                                )
                        })),
                )
            });
        let sessions =
            section(Symbol::AudioLines, "单次语音时长排行 · 前 15 次", cx)
                .flex_1()
                .min_w(px(0.))
                .when(summary.sessions.is_empty(), |list| {
                    list.child(caption("此时间范围内还没有语音记录", cx))
                })
                .when(!summary.sessions.is_empty(), |panel| {
                    panel.child(column().gap(px(8.)).children(
                        summary.sessions.iter().enumerate().map(|(i, session)| {
                            row()
                                .min_h(px(24.))
                                .child(rank(i))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(duration(session.duration_ms)),
                                )
                                .child(div().flex_1())
                                .child(caption(charts::date(session.day), cx))
                        }),
                    ))
                });
        let empty =
            summary.active_days == 0 && !summary.has_undated_history && summary.sessions.is_empty();
        column()
            .gap(px(16.))
            .child(
                row()
                    .justify_between()
                    .child(caption(
                        "统计所选时段内所有遥控器的使用情况，同名按键合并计数。",
                        cx,
                    ))
                    .child(caption(charts::range(&summary), cx)),
            )
            .child(totals)
            .when(summary.has_undated_history, |page| {
                page.child(caption(
                    "总计包含未记录日期的旧数据。图表、使用天数和单次语音排行只统计有日期的记录。",
                    cx,
                ))
            })
            .when(empty, |page| {
                page.child(panel(cx).child(column().items_center().py(px(35.)).gap(px(8.))
                    .child(div().pb(px(5.)).child(Icon::new(Symbol::ChartColumn).size(px(32.)).text_color(cx.theme().muted_foreground.opacity(0.55))))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("此时间范围内还没有使用记录"))
                    .child(caption("使用遥控器按键或语音后，这里会显示次数、时长和排行。统计仅保存在这台电脑。",cx).max_w(px(360.)).text_center())))
            })
            .when(!empty, |page| {
                page.child(charts::trends(&summary, cx))
                    .child(row().gap(px(16.)).items_start().child(ranking).child(sessions))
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
