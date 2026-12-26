//! Windows dashboard. OS events and synthetic output pass through Runtime.
//! The gesture preview has its own isolated recognizer and never posts input.
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Div, ElementId, Entity, FocusHandle, FontWeight,
    Image, ImageFormat, KeyDownEvent, ObjectFit, PathPromptOptions, SharedString, Task,
    TestSupportExt, Window,
    component::{
        ActiveTheme, IconName, Theme, ThemeMode,
        button::{Button, ButtonVariants},
    },
    div, img,
    prelude::*,
    px, relative, rgb,
};
use library::Library;
use rcharness_core::model::Action;
use rcharness_core::model::*;
use rcharness_platform as platform;
use runtime::Runtime;
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

mod connection;
mod feedback;
mod library;
mod mapping;
mod preferences;
mod preview;
mod runtime;
use mapping::{Edit, action_choices};

#[derive(Copy, Clone, PartialEq, Eq)]
enum Page {
    Mapping,
    Apps,
    Profiles,
    Connection,
    Phrases,
    Macros,
    Statistics,
    Settings,
    Preview,
}

const PAGES: [(Page, &str, IconName); 9] = [
    (Page::Mapping, "按键映射", IconName::LayoutDashboard),
    (Page::Apps, "应用绑定", IconName::WindowRestore),
    (Page::Profiles, "键位方案", IconName::GalleryVerticalEnd),
    (Page::Connection, "连接与语音", IconName::Network),
    (Page::Phrases, "常用语", IconName::BookOpen),
    (Page::Macros, "组合动作", IconName::SquareTerminal),
    (Page::Statistics, "使用统计", IconName::ChartPie),
    (Page::Preview, "手势测试", IconName::Play),
    (Page::Settings, "设置", IconName::Settings),
];

pub struct Dashboard {
    settings: Settings,
    path: PathBuf,
    page: Page,
    status: String,
    runtime: Runtime,
    library: Library,
    undo: library::UndoHistory,
    edit: Option<Edit>,
    pending: Option<Settings>,
    feedback: Option<feedback::Feedback>,
    backup_task: Option<Task<()>>,
    period: Option<u32>,
    confirm_clear: bool,
    confirm_reset: bool,
    show_filters: bool,
    preview: Entity<preview::GesturePanel>,
    logo: Arc<Image>,
    remote_image: Arc<Image>,
    devices: Vec<String>,
    update_pending: bool,
    focus: FocusHandle,
}

fn path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("rcharness-ui-preview"))
        .join("RcHarness")
        .join("settings.json")
}

fn artwork(remote: &Remote) -> Arc<Image> {
    macro_rules! png {
        ($file:literal) => {
            include_bytes!(concat!(
                "../../../../../assets/remotes/controller-dashboard-",
                $file,
                ".png"
            ))
            .as_slice()
        };
    }
    let data = match remote.id.as_str() {
        "xiaomi-rc001" => png!("xiaomi-rc001"),
        "xiaomi-rc003-ms" => png!("xiaomi-remote"),
        "google-g9n9n" => png!("google-g9n9n"),
        "g10s-pro-bt" => png!("g10s-pro-bt"),
        _ => unreachable!("unregistered remote"),
    };
    Arc::new(Image::from_bytes(ImageFormat::Png, data.to_vec()))
}

fn theme(settings: &Settings, cx: &mut App) {
    match settings.theme.as_str() {
        "light" => Theme::change(ThemeMode::Light, None, cx),
        "dark" => Theme::change(ThemeMode::Dark, None, cx),
        _ => Theme::sync_system_appearance(None, cx),
    }
    let palette = match settings.accent {
        Accent::Graphite => return,
        Accent::Cobalt => (0x215bd4, 0x184bb8, 0x133fa2),
        Accent::Teal => (0x04766e, 0x03665f, 0x02564e),
        Accent::Iris => (0x6946c4, 0x5c3bb4, 0x4e309b),
    };
    Theme::update(cx, |theme| {
        theme.primary = rgb(palette.0).into();
        theme.primary_hover = rgb(palette.1).into();
        theme.primary_active = rgb(palette.2).into();
        theme.primary_foreground = rgb(0xffffff).into();
        theme.ring = theme.primary;
    });
}

impl Dashboard {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let path = path();
        let (settings, status) = if path.exists() {
            match Settings::load(&path) {
                Ok(s) => (s, String::new()),
                Err(e) => match Settings::restore(&path) {
                    Ok(s) => (s, format!("配置损坏，已读取上次备份 · {e}")),
                    Err(_) => (
                        Settings::default(),
                        format!("配置不可用，正在使用默认方案 · {e}"),
                    ),
                },
            }
        } else {
            (Settings::default(), String::new())
        };
        theme(&settings, cx);
        let runtime = Runtime::new(&settings);
        cx.observe_window_appearance(window, |this, _, cx| {
            if this.settings.theme == "system" {
                theme(&this.settings, cx)
            }
        })
        .detach();
        if cfg!(windows) {
            if runtime.tray.is_some() {
                window.on_window_should_close(cx, |window, _| {
                    window.minimize_window();
                    false
                });
                if (std::env::args().any(|a| a == "--background") || settings.start_hidden)
                    && settings.setup_done
                {
                    window.minimize_window();
                }
            }
            cx.spawn_in(window, async move |view, cx| {
                loop {
                    let Ok(delay) = view.update_in(cx, |this, window, cx| this.poll(window, cx))
                    else {
                        break;
                    };
                    cx.background_executor()
                        .timer(Duration::from_millis(delay))
                        .await;
                }
            })
            .detach();
        }
        cx.on_app_quit(|this, _| {
            this.shutdown();
            async {}
        })
        .detach();
        cx.on_release(|this, _| this.shutdown()).detach();
        Self {
            page: if settings.setup_done {
                Page::Mapping
            } else {
                Page::Connection
            },
            logo: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../../../../assets/brand/rcharness-icon-v2.png").to_vec(),
            )),
            remote_image: artwork(settings.remote()),
            devices: platform::voice::devices(),
            focus: cx.focus_handle(),
            settings,
            path,
            status,
            runtime,
            edit: None,
            pending: None,
            feedback: None,
            backup_task: None,
            period: None,
            confirm_clear: false,
            confirm_reset: false,
            show_filters: false,
            update_pending: false,
            library: Library::new(window, cx),
            undo: Default::default(),
            preview: cx.new(|cx| preview::GesturePanel::new(window, cx)),
        }
    }

    fn program_button(&self, i: usize, app: &AppBinding, cx: &Context<Self>) -> Button {
        let exe = app.exe.clone();
        let existing = platform::program::selected(&exe);
        let label = if existing.is_some() {
            "解除启动"
        } else {
            "选择程序"
        };
        let tooltip = existing
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("选择 {exe}，允许通过按键启动该程序。仅保存在本机。"));
        Button::new(("program", i))
            .small()
            .ghost()
            .label(label)
            .tooltip(tooltip)
            .on_click(cx.listener(move |this, _, _, cx| {
                if existing.is_some() {
                    this.status = platform::program::set(&exe, None)
                        .map_or_else(|e| e, |_| "已解除启动文件".into());
                    cx.notify();
                    return;
                }
                let dialog = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(format!("选择允许启动的 {exe}").into()),
                });
                let exe = exe.clone();
                this.backup_task = Some(cx.spawn(async move |view, cx| {
                    let result = match dialog.await {
                        Ok(Ok(Some(paths))) if !paths.is_empty() => {
                            platform::program::set(&exe, Some(&paths[0]))
                        }
                        Ok(Ok(_)) => return,
                        _ => Err("无法选择程序".into()),
                    };
                    let _ = view.update(cx, |this, cx| {
                        this.status =
                            result.map_or_else(|e| e, |_| format!("现可通过按键启动 {exe}"));
                        cx.notify();
                    });
                }));
            }))
    }

    fn appearance(&self, cx: &Context<Self>) -> Div {
        let accents = [
            ("经典灰", Accent::Graphite),
            ("钴蓝", Accent::Cobalt),
            ("湖蓝绿", Accent::Teal),
            ("鸢尾紫", Accent::Iris),
        ];
        let label = accents
            .iter()
            .find(|a| a.1 == self.settings.accent)
            .unwrap()
            .0;
        column()
            .child(
                row()
                    .justify_between()
                    .child("颜色模式")
                    .child(library::picker(
                        "accent",
                        label,
                        accents
                            .into_iter()
                            .map(|(name, a)| (name.to_owned(), a))
                            .collect(),
                        cx,
                        |this, color, _, cx| {
                            this.settings.accent = color;
                            this.save(cx);
                        },
                    )),
            )
            .child(
                row().justify_between().child("显示键位方案前缀").child(
                    Button::new("prefix")
                        .small()
                        .label(if self.settings.show_prefix {
                            "已开启"
                        } else {
                            "已关闭"
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.show_prefix = !this.settings.show_prefix;
                            this.save(cx);
                        })),
                ),
            )
            .child(
                row().justify_between().child("手动启动时打开主面板").child(
                    Button::new("hidden")
                        .small()
                        .label(if self.settings.start_hidden {
                            "已关闭"
                        } else {
                            "已开启"
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.start_hidden = !this.settings.start_hidden;
                            this.save(cx);
                        })),
                ),
            )
    }

    fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.show_filters = false;
        self.library = Library::new(window, cx);
        self.edit = None;
        self.confirm_clear = false;
        self.confirm_reset = false;
        self.pending = None;
        self.feedback = None;
        self.backup_task = None;
        if page == Page::Connection {
            self.devices = platform::voice::devices();
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::Apps && !self.runtime.front.is_empty() {
            self.settings.activate_app(&self.runtime.front);
        }
        if self.page == Page::Settings {
            theme(&self.settings, cx);
        }
        match self.settings.save(&self.path) {
            Ok(()) => {
                self.status = "已保存".into();
                self.runtime.dirty = None;
            }
            Err(e) => self.status = format!("保存失败 · {e}"),
        }
        cx.notify();
    }

    fn replace_settings(
        &mut self,
        mut next: Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel();
        next.mapping_enabled = false;
        for r in next.remotes.values_mut() {
            r.remote_mic = false;
        }
        if let Err(e) = self
            .settings
            .save_export(&self.path.with_extension("before-import.json"))
            .and_then(|_| next.save(&self.path))
        {
            self.status = format!("替换失败 · {e}");
        } else {
            self.settings = next;
            self.runtime.front.clear();
            self.undo = Default::default();
            self.remote_image = artwork(self.settings.remote());
            self.runtime.reconnect(&self.settings);
            theme(&self.settings, cx);
            self.navigate(Page::Settings, window, cx);
            self.status = "配置已替换，请确认按键与音频设置后再开启映射。".into();
        }
        cx.notify();
    }

    fn remote_picker(&self, cx: &Context<Self>) -> AnyElement {
        library::picker(
            "remote",
            self.settings.remote().short_name.clone(),
            remotes()
                .iter()
                .map(|r| (r.short_name.clone(), r.id.clone()))
                .collect(),
            cx,
            |this, id, w, cx| {
                if id == this.settings.selected_remote {
                    return;
                }
                this.cancel();
                this.settings.selected_remote = id;
                if !this.runtime.front.is_empty() {
                    this.settings.activate_app(&this.runtime.front);
                }
                this.remote_image = artwork(this.settings.remote());
                this.runtime.reconnect(&this.settings);
                this.navigate(this.page, w, cx);
                this.save(cx);
            },
        )
    }

    fn check_updates(&mut self, cx: &mut Context<Self>) {
        if self.update_pending {
            return;
        }
        self.status = "正在检查 Windows 预览版…".into();
        self.update_pending = true;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async { platform::updates::check() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.update_pending = false;
                this.status = match result {
                    Ok(Some(tag)) => {
                        cx.open_url(&format!(
                            "https://github.com/tokenzz-vip/RcHarness/releases/tag/{tag}"
                        ));
                        format!("发现 {tag}，已打开下载页")
                    }
                    Ok(None) => "当前已是最新 Windows 预览版".into(),
                    Err(e) => format!("检查更新失败 · {e}"),
                };
                cx.notify();
            });
        })
        .detach();
    }
}

fn row() -> Div {
    div().flex().items_center().gap_2()
}
fn column() -> Div {
    div().flex().flex_col().gap_3().w_full().flex_shrink_0()
}
fn caption(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.page {
            Page::Apps | Page::Profiles | Page::Phrases | Page::Macros => {
                self.library_page(window, cx)
            }
            Page::Mapping => self.mapping(cx),
            Page::Connection => self.connection(cx),
            Page::Settings => self.preferences(window, cx),
            Page::Statistics => self.statistics(cx),
            Page::Preview => div()
                .w_full()
                .h(px(442.))
                .child(self.preview.clone())
                .into_any_element(),
        };
        let t = cx.theme();
        let all = PAGES.into_iter().enumerate().map(|(i, (id, name, icon))| {
            let label = if id == Page::Connection && !self.settings.remote().has_voice() {
                "连接与按键"
            } else {
                name
            };
            row()
                .id(("nav", i))
                .h_10()
                .px_3()
                .rounded_lg()
                .cursor_pointer()
                .gap_3()
                .hover(|s| s.bg(t.muted))
                .when(self.page == id, |s| {
                    s.bg(t.primary.opacity(0.11))
                        .shadow_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .on_click(cx.listener(move |this, _, w, cx| this.navigate(id, w, cx)))
                .child(icon)
                .child(label)
                .test_support()
        });
        let enabled = self.settings.mapping_enabled && self.settings.setup_done;
        let side = div()
            .w(px(186.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .bg(t.muted.opacity(0.62))
            .border_r_1()
            .border_color(t.border)
            .child(
                row()
                    .px_2()
                    .h_16()
                    .gap_2()
                    .child(img(self.logo.clone()).size_9())
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("RcHarness"),
                    ),
            )
            .children(all)
            .child(div().flex_1())
            .child(
                Button::new("quit")
                    .ghost()
                    .label("退出 RcHarness")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.shutdown();
                        cx.quit();
                    })),
            );
        let top = row()
            .flex_shrink_0()
            .h(px(60.))
            .border_b_1()
            .border_color(t.border)
            .px_6()
            .child(div().size_2().rounded_full().bg(if self.runtime.connected {
                rgb(0x18a971)
            } else {
                rgb(0xc68a34)
            }))
            .child(
                caption(self.runtime.input_status.clone(), cx)
                    .max_w(px(258.))
                    .truncate(),
            )
            .when_some(self.runtime.battery, |el, v| {
                el.child(caption(format!("· 电量 {v}%"), cx))
            })
            .child(div().flex_1())
            .child(
                Button::new("mapping-state")
                    .small()
                    .when(enabled, |b| b.primary())
                    .label(if enabled { "映射中" } else { "启用映射" })
                    .on_click(cx.listener(|this, _, w, cx| {
                        if this.settings.setup_done {
                            this.toggle_mapping(cx);
                        } else {
                            this.navigate(Page::Connection, w, cx);
                        }
                    })),
            )
            .child(self.remote_picker(cx));
        let status = if self.status.is_empty() {
            if cfg!(windows) {
                "就绪"
            } else {
                "本机预览 · 系统输入仅在 Windows 上可用"
            }
        } else {
            &self.status
        };
        let footer = row()
            .h_10()
            .flex_shrink_0()
            .px_6()
            .border_t_1()
            .border_color(t.border)
            .child(caption(status.to_owned(), cx).flex_1().truncate())
            .when(self.runtime.engine.mouse_mode(), |el| el.child("鼠标模式"))
            .when(self.runtime.engine.voice_active(), |el| {
                el.child(IconName::Mic).child("语音输入中")
            });
        div()
            .size_full()
            .track_focus(&self.focus)
            .flex()
            .bg(t.background)
            .text_color(t.foreground)
            .capture_key_down(cx.listener(|this, event, w, cx| this.record_key(event, w, cx)))
            .child(side)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(top)
                    .child(
                        div()
                            .id(("panel", self.page as usize))
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .p_6()
                            .child(page),
                    )
                    .child(footer),
            )
    }
}
