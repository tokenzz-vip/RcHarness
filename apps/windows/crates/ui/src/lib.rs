//! Windows dashboard. OS events and synthetic output pass through Runtime.
use gpui_kit::component::Sizable as _;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Div, ElementId, Entity, FocusHandle, FontWeight,
    Image, ImageFormat, KeyDownEvent, ObjectFit, PathPromptOptions, SharedString, Task,
    TestSupportExt, Window,
    component::{
        ActiveTheme, IconName, Theme, ThemeMode,
        button::{Button, ButtonVariants},
        menu::PopupMenuItem,
    },
    div, img,
    prelude::*,
    px, relative, rgb,
};
use library::Library;
use notice::NoticeSource;
use preferences::localize_status;
use rcharness_core::language::{AppLanguage, english, tr};
use rcharness_core::model::Action;
use rcharness_core::model::*;
use rcharness_core::tr_format;
use rcharness_platform as platform;
use runtime::Runtime;
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

mod about;
mod charts;
mod guide;
use rcharness_core::setup::{Readiness, Setup, Step as GuideStep};
mod connection;
mod dashboard;
mod feedback;
mod library;
mod mapping;
mod notice;
mod preferences;
use dashboard::{page_bg, panel_bg, theme};
mod runtime;
mod shortcut;
mod updates;
use mapping::{Edit, action_choices};

// SettingsStyle uses a separate one-point divider. GPUI includes it in the box.
const SIDEBAR_WIDTH: f32 = 108. + 1.;
const HEADER_HEIGHT: f32 = 76. + 1.;
const PAGE_PADDING: f32 = 20.;
const PANEL_INSET: f32 = 16.;
const BODY_SIZE: f32 = 13.;
const CAPTION_SIZE: f32 = 12.;

fn product_name() -> String {
    tr("逍遥控 · RcHarness", "RcHarness").to_owned()
}

// GPUI sets its own font size inside Button and PopupMenu. Style the visible
// label directly so that changing control metrics doesn't change typography.
trait ButtonText {
    fn body_label(self, text: impl Into<SharedString>) -> Self;
    fn action_label(self, text: impl Into<SharedString>) -> Self;
    fn sized_label(self, text: impl Into<SharedString>, size: f32) -> Self;
}

fn control_label(text: SharedString, size: f32, weight: FontWeight) -> Div {
    div()
        .min_w(px(0.))
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(px(size))
        .font_weight(weight)
        .child(text)
}

impl ButtonText for Button {
    fn body_label(self, text: impl Into<SharedString>) -> Self {
        self.sized_label(text, BODY_SIZE)
    }

    fn action_label(self, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        self.accessibility_label(text.clone()).child(control_label(
            text,
            BODY_SIZE,
            FontWeight::MEDIUM,
        ))
    }

    fn sized_label(self, text: impl Into<SharedString>, size: f32) -> Self {
        let text = text.into();
        self.accessibility_label(text.clone())
            .child(control_label(text, size, FontWeight::NORMAL))
    }
}

fn menu_item(text: impl Into<SharedString>) -> PopupMenuItem {
    let text = text.into();
    PopupMenuItem::element(move |_, _| {
        control_label(text.clone(), BODY_SIZE, FontWeight::NORMAL)
            .flex_1()
            .id("option-label")
            .role(gpui_kit::Role::Label)
            .aria_value(text.clone())
    })
}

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
}

pub struct Dashboard {
    language: AppLanguage,
    settings: Settings,
    path: PathBuf,
    page: Page,
    notices: notice::Notices,
    runtime: Runtime,
    guide: Option<Setup>,
    trial: Option<Box<Settings>>,
    audio_state: connection::AudioState,
    reveal_global_keys: bool,
    library: Library,
    undo: library::UndoHistory,
    edit: Option<Edit>,
    diagram: Option<&'static str>,
    tools: shortcut::Tools,
    pending: Option<preferences::ImportPreview>,
    feedback: Option<feedback::Feedback>,
    backup_task: Option<Task<()>>,
    export_task: Option<Task<()>>,
    period: Option<u32>,
    confirm_clear: bool,
    confirm_reset: Option<mapping::ProfileTarget>,
    logo: Arc<Image>,
    about_window: about::AboutWindow,
    remote_image: Arc<Image>,
    updates: updates::Updater,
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
        G10_ID => png!("g10s-pro-bt"),
        _ => unreachable!("unregistered remote"),
    };
    Arc::new(Image::from_bytes(ImageFormat::Png, data.to_vec()))
}

fn session_settings(path: &std::path::Path) -> (Settings, String) {
    let (mut settings, status) = if path.exists() {
        match Settings::load(path) {
            Ok(s) => (s, String::new()),
            Err(e) => match Settings::restore(path) {
                Ok(s) => (
                    s,
                    tr_format!(
                        "配置损坏，已读取上次备份 · {e}",
                        "Configuration damaged. Loaded the last backup · {e}"
                    ),
                ),
                Err(_) => (
                    Settings::default(),
                    tr_format!(
                        "配置不可用，正在使用默认方案 · {e}",
                        "Configuration unavailable. Using defaults · {e}"
                    ),
                ),
            },
        }
    } else {
        (Settings::default(), String::new())
    };
    // Operation mode is session-local on macOS. The v1 backup field
    // remains readable, but a previous pause never disables a new launch.
    settings.mapping_enabled = true;
    (settings, status)
}

fn apply_language(language: AppLanguage, window: &mut Window) {
    language.apply(&platform::system_language());
    gpui_kit::component::set_locale(tr("zh-CN", "en"));
    window.set_window_title(platform::display_name());
}

impl Dashboard {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let path = path();
        let language = AppLanguage::load(&path);
        apply_language(language, window);
        let (settings, status) = session_settings(&path);
        theme(&settings, cx);
        let guide = (!settings.setup_done).then(|| guide::resume(&path));
        let runtime = Runtime::new(&settings, guide.as_ref());
        let focus = cx.focus_handle();
        cx.on_blur(&focus, window, |this, _, cx| {
            if this.tools.recording().is_some() {
                this.tools.stop();
                cx.notify();
            }
        })
        .detach();
        cx.observe_window_activation(window, |this, w, cx| {
            this.runtime.rematch_front = true;
            if w.is_window_active() {
                if this.guide.is_some()
                    || matches!(this.page, Page::Connection | Page::Settings)
                    || this.page == Page::Mapping && this.edit.is_some()
                {
                    this.refresh_outputs(cx);
                    cx.notify();
                }
            } else if this.tools.recording().is_some() {
                this.tools.stop();
                cx.notify();
            }
        })
        .detach();
        cx.observe_window_appearance(window, |this, _, cx| {
            if this.settings.theme == "system" {
                theme(&this.settings, cx)
            }
        })
        .detach();
        if cfg!(windows) {
            if runtime.tray.is_some() {
                let owner = cx.weak_entity();
                window.on_window_should_close(cx, move |window, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        if this.guide.is_some() {
                            this.pause_guide(window, cx);
                        } else if this.page == Page::Mapping {
                            this.close_mapping(cx);
                        }
                    });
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
        let mut dashboard = Self {
            language,
            about_window: about::AboutWindow::Closed,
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
            focus,
            settings,
            updates: updates::Updater::load(&path),
            path,
            notices: Default::default(),
            runtime,
            guide,
            trial: None,
            audio_state: Default::default(),
            reveal_global_keys: false,
            edit: None,
            diagram: None,
            tools: Default::default(),
            pending: None,
            feedback: None,
            backup_task: None,
            export_task: None,
            period: Some(7),
            confirm_clear: false,
            confirm_reset: None,
            library: Library::new(window, cx),
            undo: Default::default(),
        };
        if !status.is_empty() {
            dashboard.notices.warn(status);
        }
        dashboard.refresh_foreground();
        dashboard.refresh_outputs(cx);
        dashboard
    }

    fn program_button(&self, i: usize, app: &AppBinding, cx: &Context<Self>) -> Button {
        let exe = app.exe.clone();
        let existing = platform::program::selected(&exe);
        let label = if existing.is_some() {
            tr("解除启动", "Unlink")
        } else {
            tr("选择程序", "Choose app")
        };
        let tooltip = existing
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| {
                tr_format!(
                    "选择 {exe}，允许通过按键启动该程序。仅保存在本机。",
                    "Select {exe} to launch it with a button. The path stays on this PC."
                )
            });
        Button::new(("program", i))
            .small()
            .ghost()
            .body_label(label)
            .tooltip(tooltip)
            .on_click(cx.listener(move |this, _, _, cx| {
                if existing.is_some() {
                    match platform::program::set(&exe, None) {
                        Ok(()) => this
                            .notices
                            .success(tr("已解除启动文件", "Launch file unlinked")),
                        Err(e) => this.notices.error(e),
                    }
                    cx.notify();
                    return;
                }
                let dialog = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(
                        tr_format!("选择允许启动的 {exe}", "Choose the copy of {exe} to launch")
                            .into(),
                    ),
                });
                let exe = exe.clone();
                this.backup_task = Some(cx.spawn(async move |view, cx| {
                    let result = match dialog.await {
                        Ok(Ok(Some(paths))) if !paths.is_empty() => {
                            platform::program::set(&exe, Some(&paths[0]))
                        }
                        Ok(Ok(_)) => return,
                        _ => Err(tr("无法选择程序", "Could not select the app").into()),
                    };
                    let _ = view.update(cx, |this, cx| {
                        match result {
                            Ok(()) => this.notices.success(tr_format!(
                                "现可通过按键启动 {exe}",
                                "You can now launch {exe} with a button."
                            )),
                            Err(e) => this.notices.error(e),
                        }
                        cx.notify();
                    });
                }));
            }))
    }

    fn feedback_busy(&mut self, cx: &mut Context<Self>) -> bool {
        if self
            .feedback
            .as_ref()
            .is_some_and(feedback::Feedback::is_submitting)
        {
            self.notices
                .info(tr("正在提交反馈，请稍候", "Sending feedback. Please wait."));
            cx.notify();
            return true;
        }
        false
    }

    fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.feedback_busy(cx) {
            return;
        }
        self.page = page;
        self.library = Library::new(window, cx);
        self.edit = None;
        self.diagram = None;
        self.tools = Default::default();
        self.confirm_clear = false;
        self.confirm_reset = None;
        self.pending = None;
        self.feedback = None;
        self.backup_task = None;
        if page == Page::Apps {
            self.runtime.running = self.running_apps();
        }
        if matches!(page, Page::Connection | Page::Settings) {
            self.refresh_outputs(cx);
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) -> bool {
        self.refresh_foreground();
        if self.page == Page::Settings {
            theme(&self.settings, cx);
        }
        self.runtime.refresh_shortcuts(&self.settings);
        let result = self.settings.save(&self.path);
        let saved = result.is_ok();
        match result {
            Ok(()) => self.runtime.dirty = None,
            Err(e) => self
                .notices
                .error(tr_format!("保存失败 · {e}", "Could not save · {e}")),
        }
        cx.notify();
        saved
    }

    fn replace_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut preview) = self.pending.take() else {
            return;
        };
        self.cancel();
        match self.settings.commit_import(&self.path, &preview.settings) {
            Err(e) => {
                preview.error = Some(tr_format!(
                    "替换失败 · {e}",
                    "Could not replace settings · {e}"
                ));
                self.pending = Some(preview);
            }
            Ok(next) => {
                self.settings = next;
                self.refresh_foreground();
                self.undo = Default::default();
                self.remote_image = artwork(self.settings.remote());
                self.runtime.reconnect(&self.settings, self.guide.as_ref());
                theme(&self.settings, cx);
                self.navigate(Page::Settings, window, cx);
                self.notices.warn(tr(
                    "配置已替换，请确认按键与音频设置后再开启映射。",
                    "Settings replaced. Check buttons and audio before enabling mapping.",
                ));
            }
        }
        cx.notify();
    }

    fn select_remote(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        if id == self.settings.selected_remote || self.feedback_busy(cx) {
            return;
        }
        self.cancel();
        self.settings.selected_remote = id;
        self.notices.resolve(NoticeSource::Receiver);
        self.notices.resolve(NoticeSource::Voice);
        self.refresh_foreground();
        self.remote_image = artwork(self.settings.remote());
        if let Some(g) = &mut self.guide {
            g.awaiting_receiver = false;
            g.input_lost();
            self.save_bookmark();
        }
        self.runtime.reconnect(&self.settings, self.guide.as_ref());
        if self.guide.is_none() && matches!(self.page, Page::Macros | Page::Phrases) {
            // Preserve shared drafts and filters, but close the model-specific assignment.
            self.library.dismiss_assignment();
            self.tools = Default::default();
        } else {
            self.navigate(self.page, w, cx);
        }
        self.save(cx);
    }
}

fn row() -> Div {
    div().flex().items_center().gap_2()
}
fn column() -> Div {
    div().flex().flex_col().gap_3().w_full().flex_shrink_0()
}
fn panel(cx: &App) -> Div {
    column()
        .gap(px(16.))
        .rounded(px(10.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(panel_bg(cx))
        // SettingsPanel draws its stroke inside the 16 pt padding.
        .p(px(PANEL_INSET - 1.))
        .text_size(px(BODY_SIZE))
        .line_height(px(16.))
}

fn caption(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(CAPTION_SIZE))
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

fn picker_indicator(cx: &App) -> Div {
    row()
        .size(px(16.))
        .flex_shrink_0()
        .rounded(px(4.))
        .justify_center()
        .bg(cx.theme().primary)
        .text_color(cx.theme().primary_foreground)
        .child(gpui_kit::component::Icon::new(IconName::ChevronsUpDown).size(px(13.)))
}

fn dialog_title(title: &'static str) -> Div {
    div()
        .text_size(px(18.))
        .line_height(px(22.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}

fn sheet(id: &'static str, width: f32, content: Div, cx: &App) -> Div {
    div()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(0).opacity(0.24))
        .child(
            div()
                .id(id)
                .role(gpui_kit::Role::Dialog)
                .tab_group()
                .w(px(width))
                .max_h(relative(0.95))
                .overflow_y_scroll()
                .rounded(px(16.))
                .border_1()
                .border_color(cx.theme().border)
                .bg(panel_bg(cx))
                .shadow_lg()
                .p(px(PAGE_PADDING - 1.))
                .child(content),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_enables_mapping_even_after_a_pause_or_unfinished_setup() {
        let dir = std::env::temp_dir().join(format!("rcharness-launch-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.json");
        assert!(session_settings(&path).0.mapping_enabled);
        for setup_done in [false, true] {
            let saved = Settings {
                mapping_enabled: false,
                setup_done,
                selected_remote: G10_ID.into(),
                ..Settings::default()
            };
            let json = saved.to_json().unwrap();
            std::fs::write(&path, &json).unwrap();
            let (launched, status) = session_settings(&path);
            assert!(status.is_empty());
            assert!(launched.mapping_enabled);
            assert_eq!(launched.setup_done, setup_done);
            assert_eq!(launched.selected_remote, G10_ID);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), json);
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn control_text_overrides_the_inherited_button_style() {
        for (size, expected, weight) in [
            (BODY_SIZE, 13., FontWeight::NORMAL),
            (BODY_SIZE, 13., FontWeight::MEDIUM),
            (CAPTION_SIZE, 12., FontWeight::NORMAL),
            (11., 11., FontWeight::NORMAL),
        ] {
            let mut label = control_label("设置".into(), size, weight);
            let text = label.text_style();
            assert_eq!(text.font_size, Some(px(expected).into()));
            assert_eq!(text.font_weight, Some(weight));
        }
    }
}
