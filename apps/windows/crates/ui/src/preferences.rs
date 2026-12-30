use super::dashboard::{palette, toggle};
use super::*;
use gpui_kit::{
    assets::IconName as Symbol,
    component::{Disableable, Icon, tooltip::Tooltip},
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
        .tab_index(0)
        .role(gpui_kit::Role::RadioButton)
        .aria_label(label)
        .aria_selected(selected)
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

pub(super) struct ImportPreview {
    pub settings: Settings,
    pub source: String,
    pub restore: bool,
    pub error: Option<String>,
}

fn import_counts(s: &Settings) -> [(&'static str, u64); 9] {
    [
        ("遥控器配置（含全局按键）", s.remotes.len() as u64),
        (
            "全局按键",
            s.remotes.values().map(|r| r.globals.len() as u64).sum(),
        ),
        (
            "按键方案",
            s.remotes.values().map(|r| r.profiles.len() as u64).sum(),
        ),
        ("应用", s.apps.len() as u64),
        (
            "应用绑定",
            s.apps.iter().map(|a| a.profiles.len() as u64).sum(),
        ),
        ("组合动作", s.macros.len() as u64),
        ("常用语", s.phrases.len() as u64),
        ("五向分配", s.phrase_pad.len() as u64),
        ("按键总次数", s.stats.presses),
    ]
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
        "{} {} · {} {}\n配置版本 {}\n遥控器 {} · 电量 {battery}\n按键输入 {}\n蓝牙语音 {}\n映射 {} · 遥控器麦克风 {} · 已选择接收设备 {}",
        product_name(),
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
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

impl Dashboard {
    // Only one preview request may publish a result. Navigating away or
    // selecting another file drops the previous task, including late reads.
    fn preview_backup(&mut self, restore: bool, cx: &mut Context<Self>) {
        self.pending = None;
        let operation = if restore {
            NoticeSource::Restore
        } else {
            NoticeSource::Import
        };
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
                            this.notices.fault(operation, "无法打开配置文件选择窗口");
                            cx.notify();
                        });
                        return;
                    }
                }
            } else {
                backup
            };
            let source = path.to_string_lossy().into_owned();
            let result = cx
                .background_spawn(async move { Settings::load(&path) })
                .await;
            let _ = view.update(cx, |this, cx| {
                match result {
                    Ok(settings) => {
                        this.notices.resolve(operation);
                        this.pending = Some(ImportPreview {
                            settings,
                            source,
                            restore,
                            error: None,
                        });
                    }
                    Err(message) => this
                        .notices
                        .fault(operation, format!("无法读取配置 · {message}")),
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
                        let voice = current.with_extension("before-voice.json");
                        if [current, backup, recovery, updates, guide, archive, voice]
                            .iter()
                            .any(|protected| {
                                path.as_os_str().eq_ignore_ascii_case(protected.as_os_str())
                            })
                        {
                            return Err("请选择其他位置，避免覆盖当前配置或恢复副本".to_owned());
                        }
                        settings
                            .save_export(&path)
                            .map_err(|error| format!("导出失败 · {error}"))
                    })
                    .await
                }
                _ => Err("无法打开保存窗口".to_owned()),
            };
            let _ = view.update(cx, |this, cx| {
                match status {
                    Ok(()) => {
                        this.notices.resolve(NoticeSource::Export);
                        this.notices.success("已导出 Windows 配置");
                    }
                    Err(error) => this.notices.fault(NoticeSource::Export, error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn import_sheet(&self, cx: &Context<Self>) -> Option<Div> {
        let preview = self.pending.as_ref()?;
        let title = if preview.restore {
            "恢复替换前配置"
        } else {
            "导入配置"
        };
        let source = preview.source.clone();
        let heading = column().gap(px(8.))
            .child(dialog_title(title))
            .child(caption(source.clone(), cx).id("import-source")
                .text_size(px(BODY_SIZE)).truncate()
                .tooltip(move |w, cx| Tooltip::new(source.clone()).build(w, cx)))
            .child(caption("将替换各遥控器的全局按键、鼠标设置、键位方案及应用绑定，以及共用的组合动作、常用语和五向分配。", cx).text_size(px(BODY_SIZE)));
        let comparison = |name: &'static str, before: String, after: String| {
            row()
                .gap(px(24.))
                .child(div().flex_1().child(name))
                .child(
                    div()
                        .w(px(126.))
                        .text_right()
                        .truncate()
                        .text_color(cx.theme().muted_foreground)
                        .child(before.clone())
                        .id((ElementId::from("before"), name))
                        .tooltip(move |w, cx| Tooltip::new(before.clone()).build(w, cx)),
                )
                .child(
                    div()
                        .w(px(126.))
                        .text_right()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(after.clone())
                        .id((ElementId::from("after"), name))
                        .tooltip(move |w, cx| Tooltip::new(after.clone()).build(w, cx)),
                )
        };
        let counts = import_counts(&self.settings)
            .into_iter()
            .zip(import_counts(&preview.settings));
        let table = column()
            .p(px(PANEL_INSET))
            .gap(px(10.))
            .bg(cx.theme().foreground.opacity(0.045))
            .rounded(px(10.))
            .child(
                comparison(
                    "替换范围",
                    "当前".into(),
                    if preview.restore {
                        "恢复后"
                    } else {
                        "导入后"
                    }
                    .into(),
                )
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().muted_foreground)
                .text_size(px(CAPTION_SIZE)),
            )
            .child(separator(cx))
            .child(comparison(
                "当前型号",
                self.settings.remote().short_name.clone(),
                preview.settings.remote().short_name.clone(),
            ))
            .children(counts.map(|((name, before), (_, after))| {
                comparison(name, before.to_string(), after.to_string())
            }));
        let form = column().gap(px(24.)).line_height(px(17.))
            .child(heading)
            .child(table)
            .child(column().gap(px(6.))
                .child(caption("仅导入你信任的配置。本机设置与统计也会被替换。映射和遥控器麦克风将关闭，请核对按键和音频设备后再开启。", cx)
                    .text_color(dashboard::warning(cx)))
                .child(caption("替换前会自动保存当前配置，可从设置中的“恢复替换前配置”找回，重启后仍可恢复。每次替换保留最近一份备份。", cx)))
            .when_some(preview.error.clone(), |d, e| d.child(div().text_color(cx.theme().danger).child(e)))
            .child(row().justify_end()
                .child(Button::new("cancel-import").body_label("取消").on_click(cx.listener(|this, _, w, cx| {
                    this.cancel_confirmation(w, cx);
                })))
                .child(Button::new("apply-import").primary()
                    .body_label(if preview.restore { "恢复配置" } else { "替换配置" })
                    .on_click(cx.listener(|this, _, w, cx| this.replace_settings(w, cx)))));
        Some(sheet("import-preview", 528., form, cx))
    }

    pub(super) fn cancel_confirmation(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.pending = None;
        self.confirm_clear = false;
        self.focus.focus(w, cx);
        cx.notify();
    }

    fn backup_controls(&self, cx: &Context<Self>) -> Div {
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
                        .tooltip(if backup.is_file() {
                            "恢复最近一次替换前保存的配置"
                        } else {
                            "首次替换配置后可恢复，重启应用后仍保留"
                        })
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
                    .tab_index(0)
                    .role(gpui_kit::Role::Switch)
                    .aria_label("登录时启动")
                    .aria_toggled((startup).into())
                    .cursor_pointer()
                    .child("登录时启动")
                    .child(toggle(startup, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Err(error) = platform::set_startup(!startup) {
                            this.notices
                                .error(format!("无法更改登录启动设置 · {error}"));
                        }
                        cx.notify();
                    })),
            )
            .child(
                row()
                    .id("launch-panel")
                    .tab_index(0)
                    .role(gpui_kit::Role::Switch)
                    .aria_label("启动时打开主面板")
                    .aria_toggled((!self.settings.start_hidden).into())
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
                            if this.settings.theme != mode {
                                this.settings.theme = mode.to_owned();
                                this.save(cx);
                            }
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
                    .tab_index(0)
                    .role(gpui_kit::Role::RadioButton)
                    .aria_label(name)
                    .aria_selected(selected)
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
                        if this.settings.accent != accent {
                            this.settings.accent = accent;
                            this.save(cx);
                        }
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
                    .tab_index(0)
                    .role(gpui_kit::Role::Switch)
                    .aria_label("显示键位方案前缀")
                    .aria_toggled((self.settings.show_prefix).into())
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
                            this.notices.success("诊断信息已复制");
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
                            this.backup_task = None;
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
        let clear = Button::new("clear")
            .small()
            .sized_label("清除统计", 11.)
            .on_click(cx.listener(|this, _, w, cx| {
                this.confirm_clear = true;
                this.focus.focus(w, cx);
                cx.notify();
            }));
        row().gap(px(16.)).child(periods).child(clear).child(
            row()
                .child(
                    Icon::new(Symbol::Lock)
                        .size(px(14.))
                        .text_color(cx.theme().muted_foreground),
                )
                .child(caption("数据仅存本机", cx)),
        )
    }

    pub(super) fn clear_statistics_sheet(&self, cx: &Context<Self>) -> Option<Div> {
        self.confirm_clear.then(|| {
            let content = column()
                .gap(px(16.))
                .child(dialog_title("清除使用统计？"))
                .child(
                    caption("将删除所有按键次数和语音时长记录，且无法恢复。", cx)
                        .text_size(px(BODY_SIZE)),
                )
                .child(
                    row()
                        .justify_end()
                        .child(Button::new("cancel-clear").body_label("取消").on_click(
                            cx.listener(|this, _, w, cx| this.cancel_confirmation(w, cx)),
                        ))
                        .child(
                            Button::new("confirm-clear")
                                .danger()
                                .body_label("清除统计")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let mut next = this.settings.clone();
                                    next.stats = Stats::default();
                                    match next.save(&this.path) {
                                        Ok(()) => {
                                            this.settings = next;
                                            this.runtime.dirty = None;
                                        }
                                        Err(e) => this.notices.error(format!("清除统计失败 · {e}")),
                                    }
                                    this.cancel_confirmation(w, cx);
                                })),
                        ),
                );
            sheet("clear-statistics", 380., content, cx)
        })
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
                            .text_size(px((278. / value.len() as f32).min(26.)))
                            .line_height(px(32.))
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(value.clone())
                            .id(name)
                            .tooltip(move |w, cx| Tooltip::new(value.clone()).build(w, cx)),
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
                caption("统计所选时段内所有遥控器的使用情况，同名按键合并计数。", cx)
                    .id("usage-summary").tooltip({
                        let range = charts::range(&summary);
                        move |w, cx| gpui_kit::component::tooltip::Tooltip::new(range.clone()).build(w, cx)
                    }),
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
    use super::{Settings, diagnostic, duration, import_counts};

    #[test]
    fn import_preview_compares_the_same_rows_and_counts_cross_remote_bindings() {
        let mut s = Settings::default();
        let before = import_counts(&s);
        let bindings = s.apps[0].profiles.len() as u64;
        assert!(bindings > 1);
        s.apps[0].profiles.clear();
        s.phrases.pop();
        s.stats.presses = 123;
        let after = import_counts(&s);
        assert_eq!(before.map(|row| row.0), after.map(|row| row.0));
        assert_eq!(after[3], before[3]);
        assert_eq!(after[4], ("应用绑定", before[4].1 - bindings));
        assert_eq!(after[6], ("常用语", before[6].1 - 1));
        assert_eq!(after[8], ("按键总次数", 123));
    }

    #[test]
    fn duration_uses_total_minutes_and_two_digit_seconds() {
        assert_eq!(duration(0), "0:00");
        assert_eq!(duration(3_600_000), "60:00");
        assert_eq!(duration(90_061_999), "1501:01");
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
        assert!(report.starts_with("逍遥控 · RcHarness "));
        assert!(report.contains("按键已连接"));
        assert!(report.contains("语音协议协商超时"));
        assert!(report.contains("电量 73%"));
    }
}
