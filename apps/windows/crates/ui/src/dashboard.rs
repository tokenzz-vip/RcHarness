//! Metrics, palette and navigation mirror SettingsStyle and DashboardView.
use super::*;
use gpui_kit::component::{Icon, menu::DropdownMenu, tooltip::Tooltip};
use gpui_kit::{Hsla, component::scroll::ScrollableElement};

const NAVIGATION: [Page; 7] = [
    Page::Mapping,
    Page::Apps,
    Page::Profiles,
    Page::Macros,
    Page::Phrases,
    Page::Connection,
    Page::Settings,
];

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Mapping => tr("按键映射", "Button Mapping"),
            Self::Apps => tr("应用绑定", "Apps"),
            Self::Profiles => tr("键位方案", "Profiles"),
            Self::Macros => tr("组合动作", "Macros"),
            Self::Phrases => tr("常用语", "Phrases"),
            Self::Connection => tr("连接与语音", "Connection & Voice"),
            Self::Settings => tr("设置", "Settings"),
            Self::Statistics => tr("使用统计", "Statistics"),
        }
    }
    fn short_title(self) -> &'static str {
        match self {
            Self::Mapping => tr("按键", "Buttons"),
            Self::Connection => tr("连接", "Connection"),
            Self::Statistics => tr("统计", "Statistics"),
            _ => self.title(),
        }
    }
    pub(super) fn symbol(self) -> Icon {
        let data = match self {
            Self::Mapping => {
                r#"<rect x="1.4" y="5.2" width="21.2" height="13.6" rx="2.4"/><path d="M5 9h.1m3.4 0h.1m3.4 0h.1m3.4 0h.1m3.4 0h.1M5 12h.1m3.4 0h.1m3.4 0h.1m3.4 0h.1m3.4 0h.1M8 15h8"/>"#
            }
            Self::Apps => {
                return glyph(
                    r#"<g stroke-width="2"><rect x="2" y="2" width="8" height="8" rx="2"/><rect x="2" y="14" width="8" height="8" rx="2"/><rect x="14" y="14" width="8" height="8" rx="2"/><path d="M18 2C19 5 20 6 23 7C20 8 19 9 18 12C17 9 16 8 13 7C16 6 17 5 18 2Z"/></g>"#,
                    24.,
                );
            }
            Self::Profiles => {
                r#"<rect x=".8" y="5" width="10.4" height="5.7" rx="1.2"/><rect x="3" y="14" width="9.6" height="5" rx="1.2"/><rect x="14.4" y="6.6" width="8.5" height="11.6" rx="1.5"/>"#
            }
            Self::Macros => {
                r#"<path d="M12 2 2.6 7.5 12 13 21.4 7.5ZM6.4 9.8l-3.8 2.3L12 17.6l9.4-5.5-3.8-2.3M6.4 14.4l-3.8 2.2L12 22l9.4-5.4-3.8-2.2"/>"#
            }
            Self::Phrases => {
                r#"<path d="M9.5 17.2 6 21v-3.8a3 3 0 0 1-3-3V6.7a3 3 0 0 1 3-3h12a3 3 0 0 1 3 3v7.5a3 3 0 0 1-3 3H9.5ZM7 9h10M7 12.3h7"/>"#
            }
            Self::Connection => {
                r#"<path d="M12 6.5 14 4a5 5 0 1 1 7 7l-3.8 3.7a5 5 0 0 1-7-1L10 13M12 17.5 10 20a5 5 0 1 1-7-7l3.8-3.7a5 5 0 0 1 7 1l.2.7"/>"#
            }
            Self::Settings => return Icon::new(IconName::Settings).size(px(24.)),
            Self::Statistics => {
                r#"<rect x="1" y="9" width="5" height="11" rx="1.2"/><rect x="9.5" y="6" width="5" height="14" rx="1.2"/><rect x="18" y="3" width="5" height="17" rx="1.2"/>"#
            }
        };
        glyph(data, 26.)
    }
}

fn glyph(body: &str, size: f32) -> Icon {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="black" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
    );
    Icon::default().data(svg.as_bytes()).size(px(size))
}

fn shade(dark: bool, light: u32, night: u32) -> Hsla {
    rgb(if dark { night } else { light }).into()
}
pub(super) fn error_color(cx: &App) -> Hsla {
    shade(cx.theme().is_dark(), 0xae3040, 0xff9697)
}
pub(super) fn warning(cx: &App) -> Hsla {
    shade(cx.theme().is_dark(), 0x8b4a08, 0xffbe72)
}
pub(super) fn page_bg(cx: &App) -> Hsla {
    shade(cx.theme().is_dark(), 0xf7f7f7, 0x1a1a1a)
}
pub(super) fn panel_bg(cx: &App) -> Hsla {
    shade(cx.theme().is_dark(), 0xffffff, 0x262626)
}

pub(super) fn battery_icon(level: Option<u8>) -> Icon {
    // Same quarter-charge thresholds as macOS batterySymbol(for:).
    let fill = match level {
        Some(88..) => 16,
        Some(63..) => 12,
        Some(38..) => 8,
        Some(13..) => 4,
        _ => 0,
    };
    glyph(
        &format!(
            r#"<rect x="1" y="6" width="20" height="12" rx="3"/><path d="M23 10v4"/><rect x="3" y="8" width="{fill}" height="8" rx="1" fill="black" stroke="none"/>"#
        ),
        18.,
    )
}

pub(super) fn connection_dot(connected: bool) -> Div {
    div()
        .size(px(6.))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(if connected { 0x35c759 } else { 0x888888 }))
}

fn remote_menu_item(
    remote: &'static Remote,
    current: bool,
    snapshot: Entity<Option<std::collections::BTreeSet<String>>>,
    owner: gpui_kit::WeakEntity<Dashboard>,
) -> PopupMenuItem {
    let view = owner.clone();
    PopupMenuItem::element(move |_, cx| {
        let connected = snapshot.read(cx).as_ref().map_or_else(
            || {
                current
                    && view
                        .read_with(cx, |this, _| this.runtime.connected)
                        .unwrap_or(false)
            },
            |ids| ids.contains(&remote.id),
        );
        let status = if connected {
            tr("已连接", "Connected")
        } else {
            tr("未连接", "Disconnected")
        };
        row()
            .flex_1()
            .gap(px(12.))
            .child(
                control_label(remote.display_name().into(), BODY_SIZE, FontWeight::NORMAL).flex_1(),
            )
            .child(connection_dot(connected))
            .id(SharedString::from(format!("remote-option-{}", remote.id)))
            .role(gpui_kit::Role::Label)
            .aria_label(tr_format!(
                "{}，{status}",
                "{}, {status}",
                remote.display_name()
            ))
            .tooltip(move |w, cx| Tooltip::new(status).build(w, cx))
    })
    .checked(current)
    .disabled(current)
    .on_click(move |_, w, cx| {
        let _ = owner.update(cx, |this, cx| this.select_remote(remote.id.clone(), w, cx));
    })
}

pub(super) struct Palette {
    pub(super) ink: Hsla,
    pub(super) selection: Hsla,
    pub(super) action: Hsla,
    sidebar: Hsla,
}
pub(super) fn palette(accent: Accent, dark: bool) -> Palette {
    let [ink, selection, action, sidebar] = match (accent, dark) {
        (Accent::Graphite, false) => [0x363636, 0xdbdbdb, 0x505050, 0xefefef],
        (Accent::Graphite, true) => [0xeeeeee, 0x414141, 0x737373, 0x212121],
        (Accent::Cobalt, false) => [0x174fa6, 0xd8e7fc, 0x1d60c5, 0xedf1f7],
        (Accent::Cobalt, true) => [0x9cc6ff, 0x243e60, 0x266ed8, 0x1f232b],
        (Accent::Teal, false) => [0x075e59, 0xceeae5, 0x08756e, 0xecf2f1],
        (Accent::Teal, true) => [0x82dcd0, 0x1d4441, 0x0b8076, 0x1c2525],
        (Accent::Iris, false) => [0x583b9e, 0xe7dff9, 0x6c4bc0, 0xf1eff6],
        (Accent::Iris, true) => [0xcab5ff, 0x403458, 0x795bce, 0x24212a],
    }
    .map(|c| rgb(c).into());
    Palette {
        ink,
        selection,
        action,
        sidebar,
    }
}

pub(super) fn theme(settings: &Settings, cx: &mut App) {
    match settings.theme.as_str() {
        "light" => Theme::change(ThemeMode::Light, None, cx),
        "dark" => Theme::change(ThemeMode::Dark, None, cx),
        _ => Theme::sync_system_appearance(None, cx),
    }
    #[cfg(windows)]
    let ui_font = {
        static FAMILY: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
        *FAMILY.get_or_init(|| {
            if cx
                .text_system()
                .all_font_names()
                .iter()
                .any(|f| f == "Noto Sans SC")
            {
                "Noto Sans SC"
            } else {
                "Microsoft YaHei UI"
            }
        })
    };
    Theme::update(cx, |t| {
        let dark = t.is_dark();
        let colors = palette(settings.accent, dark);
        #[cfg(windows)]
        {
            t.font_family = if english() { "Segoe UI" } else { ui_font }.into();
        }
        t.primary = colors.action;
        t.primary_hover = colors.action.opacity(0.87);
        t.primary_active = colors.action.opacity(0.76);
        t.primary_foreground = rgb(0xffffff).into();
        // GPUI buttons resolve their own palette even after primary changes.
        t.button_primary = t.primary;
        t.button_primary_foreground = t.primary_foreground;
        t.button_primary_hover = t.primary_hover;
        t.button_primary_active = t.primary_active;
        t.button_secondary = shade(dark, 0xefefef, 0x363636);
        t.button_secondary_hover = shade(dark, 0xe1e1e1, 0x444444);
        t.button_secondary_active = shade(dark, 0xd1d1d1, 0x515151);
        t.ring = colors.ink;
        t.background = shade(dark, 0xffffff, 0x262626);
        t.foreground = shade(dark, 0x202020, 0xf1f1f1);
        t.button_secondary_foreground = t.foreground;
        t.muted_foreground = shade(dark, 0x5c5c5c, 0xbdbdbd);
        t.muted = shade(dark, 0xf2f2f2, 0x363636);
        t.border = shade(dark, 0xe1e1e1, 0x414141);
    });
}

pub(super) fn toggle(on: bool, cx: &App) -> Div {
    row()
        .w(px(32.))
        .h(px(18.))
        .p(px(2.))
        .rounded_full()
        .flex_shrink_0()
        .bg(if on {
            cx.theme().primary
        } else {
            cx.theme().foreground.opacity(0.16)
        })
        .when(on, |d| d.justify_end())
        .child(
            div()
                .size(px(14.))
                .rounded_full()
                .bg(rgb(0xffffff))
                .shadow_sm(),
        )
}

impl Dashboard {
    fn nav_item(&self, page: Page, colors: &Palette, cx: &Context<Self>) -> Div {
        let selected = self.page == page;
        div().px(px(8.)).py(px(2.)).w_full().flex_shrink_0().child(
            div()
                .id(("nav", page as usize))
                .tab_index(0)
                .focus_visible(|d| d.border_1().border_color(colors.ink))
                .role(gpui_kit::Role::Tab)
                .aria_label(page.title())
                .aria_selected(selected)
                .rounded(px(10.))
                .w_full()
                .h(px(60.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .justify_center()
                .items_center()
                .cursor_pointer()
                .text_color(if selected {
                    colors.ink
                } else {
                    cx.theme().foreground.opacity(0.76)
                })
                .when(!selected, |d| {
                    d.hover(|d| {
                        d.bg(cx.theme().foreground.opacity(0.035))
                            .text_color(cx.theme().foreground.opacity(0.95))
                    })
                    .active(|d| d.bg(cx.theme().foreground.opacity(0.075)))
                })
                .when(selected, |d| {
                    d.bg(colors.selection).font_weight(FontWeight::SEMIBOLD)
                })
                .on_click(cx.listener(move |this, _, w, cx| {
                    if this.page != page {
                        this.navigate(page, w, cx);
                    }
                }))
                .child(row().size(px(28.)).justify_center().child(page.symbol()))
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .child(page.short_title()),
                )
                .test_support(),
        )
    }

    fn sidebar(&self, cx: &Context<Self>) -> Div {
        let colors = palette(self.settings.accent, cx.theme().is_dark());
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .border_r_1()
            .border_color(cx.theme().border)
            .bg(colors.sidebar)
            .child(
                column()
                    .gap(px(6.))
                    // Only the sidebar respects the Mac window's top safe area.
                    .pt(px(29. + 12.))
                    .pb(px(20.))
                    .items_center()
                    .child(
                        row()
                            .h(px(64.))
                            .justify_center()
                            .child(img(self.logo.clone()).size(px(60.))),
                    )
                    .child(
                        div()
                            .text_size(px(15.))
                            .line_height(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(platform::display_name()),
                    ),
            )
            .child(
                div()
                    .id("navigation")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .gap(px(2.))
                    .children(NAVIGATION.map(|page| self.nav_item(page, &colors, cx))),
            )
            .child(
                div()
                    .pb(px(10.))
                    .child(self.nav_item(Page::Statistics, &colors, cx)),
            )
    }

    fn device_menu(&self, header: bool, cx: &Context<Self>) -> AnyElement {
        let t = cx.theme();
        let connected = self.runtime.connected;
        let selected = self.settings.remote();
        let arrow = Icon::new(IconName::ChevronDown)
            .size(px(14.))
            .text_color(t.muted_foreground);
        let label = div()
            .text_size(px(13.))
            .whitespace_nowrap()
            .font_weight(if header {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .child(selected.display_name());
        let item = if header {
            let status = if connected {
                rgb(0x35c759).into()
            } else {
                warning(cx)
            };
            let dot = div().size(px(8.)).rounded_full().bg(status);
            row().gap(px(8.)).child(row().w(px(13.)).justify_center().child(glyph(r#"<rect x="8" y="1.5" width="8" height="21" rx="2"/><circle cx="12" cy="7" r="2.2"/><path d="M10.8 12h.1m2.2 0h.1M10.8 15h.1m2.2 0h.1M10.8 18h.1"/>"#,22.).text_color(t.muted_foreground).flex_shrink_0()))
                .child(div().flex().flex_col().gap(px(3.)).line_height(px(15.)).child(label)
                    .child(row().text_size(px(CAPTION_SIZE)).font_weight(FontWeight::MEDIUM).gap(px(6.)).child(dot)
                        .child(div().text_color(status).child(if connected{tr("已连接", "Connected")}else{tr("未连接", "Disconnected")}))
                        .when_some(self.runtime.battery.filter(|_| connected), |d, v| {
                            d.child(battery_icon(Some(v)).text_color(t.muted_foreground))
                             .child(caption(format!("{v}%"), cx))
                        })))
                .child(div().ml(px(12.)).child(arrow))
        } else {
            row()
                .w_full()
                .child(label)
                .child(div().flex_1())
                .child(connection_dot(connected))
                .child(arrow)
        };
        let owner = cx.weak_entity();
        let h = if header { 46. } else { 36. };
        Button::new(if header { "device-card" } else { "remote" })
            .ghost()
            .tooltip(tr("更换遥控器", "Change remote"))
            .accessibility_label(tr_format!(
                "更换遥控器，当前：{}",
                "Change remote (current: {})",
                selected.display_name()
            ))
            .h(px(h))
            .px(px(0.))
            .when(!header, |b| b.w_full())
            .child(
                item.h(px(h))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(t.border)
                    .px(px(if header { 12. } else { 8. }))
                    .bg(if header {
                        t.muted.opacity(0.8)
                    } else {
                        panel_bg(cx)
                    }),
            )
            .dropdown_menu(move |mut menu, _, cx| {
                // A menu owns its snapshot. No continuous device probes in the
                // background, and no change of Raw Input listener on preview.
                let snapshot = cx.new(|_| None);
                let state = snapshot.clone();
                cx.spawn(async move |menu, cx| {
                    while menu.upgrade().is_some() {
                        let ids = cx
                            .background_spawn(async { platform::input::connected_remotes() })
                            .await;
                        if menu
                            .update(cx, |_, cx| {
                                if state.read(cx).as_ref() != Some(&ids) {
                                    state.update(cx, |state, _| *state = Some(ids));
                                    cx.notify();
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                        cx.background_executor().timer(Duration::from_secs(2)).await;
                    }
                })
                .detach();
                menu = menu.min_w(px(if english() { 228. } else { 192. }));
                for remote in remotes() {
                    menu = menu.item(remote_menu_item(
                        remote,
                        selected.id == remote.id,
                        snapshot.clone(),
                        owner.clone(),
                    ));
                }
                menu
            })
            .into_any_element()
    }

    pub(super) fn remote_picker(&self, cx: &Context<Self>) -> AnyElement {
        self.device_menu(false, cx)
    }

    fn mode_button(&self, cx: &Context<Self>) -> Button {
        let t = cx.theme();
        let p = palette(self.settings.accent, t.is_dark());
        let mouse = self.runtime.engine.mouse_mode();
        let (label, hint, icon) = if mouse {
            (
                tr("鼠标模式", "Mouse mode"),
                tr("切换到按键模式", "Switch to button mode"),
                glyph(r#"<path d="M4 2l15 10-7 1-4 7L4 2Z"/>"#, 16.),
            )
        } else {
            (
                tr("按键模式", "Button mode"),
                tr("切换到鼠标模式", "Switch to mouse mode"),
                Page::Mapping.symbol().size(px(16.)),
            )
        };
        Button::new("dashboard-mode")
            .ghost()
            .h(px(30.))
            .px_0()
            .tooltip(hint)
            .accessibility_label(tr_format!("当前模式：{label}", "Current mode: {label}"))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_mouse(cx)))
            .child(
                row()
                    .id("dashboard-mode-label")
                    .cursor_pointer()
                    .gap(px(8.))
                    .h(px(30.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if mouse { p.ink.opacity(0.35) } else { t.border })
                    .hover(|d| d.border_color(p.ink))
                    .bg(if mouse {
                        p.selection
                    } else {
                        t.muted.opacity(0.8)
                    })
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if mouse {
                        p.ink
                    } else {
                        t.foreground.opacity(0.78)
                    })
                    .child(icon)
                    .child(label),
            )
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let header = row()
            .h(px(HEADER_HEIGHT))
            .px(px(PAGE_PADDING))
            .gap(px(16.))
            .flex_shrink_0()
            .bg(panel_bg(cx))
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(20.))
                    .child(self.page.title()),
            )
            .child(div().flex_1());
        if self.page == Page::Statistics {
            return header.child(self.statistics_controls(cx));
        }
        let enabled = self.settings.mapping_enabled;
        header
            .when(enabled, |d| d.child(self.mode_button(cx)))
            .child(
                row()
                    .id("mapping-state")
                    .role(gpui_kit::Role::Switch)
                    .aria_label(if enabled { tr("映射中", "Mapping") } else { tr("已暂停", "Paused") })
                    .aria_toggled(enabled.into())
                    .tab_index(0)
                    .cursor_pointer()
                    .tooltip(|w, cx| {
                        Tooltip::new(tr("关闭后，遥控器按原生方式工作；重新开启此开关可恢复映射。", "Turn off to use the remote’s native controls. Turn on to resume mapping."))
                            .build(w, cx)
                    })
                    .h(px(42.))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_mapping(cx)))
                    .child(
                        div()
                            .when(!enabled, |d| d.text_color(warning(cx)))
                            .child(if enabled { tr("映射中", "Mapping") } else { tr("已暂停", "Paused") }),
                    )
                    .child(toggle(enabled, cx)),
            )
            .child(self.device_menu(true, cx))
    }
}

fn settings_shortcut(event: &KeyDownEvent) -> bool {
    !event.is_held
        && !event.prefer_character_input
        && event.keystroke.modifiers == gpui_kit::Modifiers::control()
        && matches!(event.keystroke.key.as_str(), "," | "comma")
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.tools.recording().is_some() && !self.focus.is_focused(window) {
            self.tools.stop();
        }
        if let Some(guide) = &self.guide {
            return self.guide_page(guide, cx);
        }
        let page = match self.page {
            Page::Apps | Page::Profiles | Page::Phrases | Page::Macros => {
                self.library_page(window, cx)
            }
            Page::Mapping => self.mapping(window, cx),
            Page::Connection => self.connection(window, cx),
            Page::Settings => self.preferences(window, cx),
            Page::Statistics => self.statistics(cx),
        };
        let content = div()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .when(
                !matches!(self.page, Page::Connection | Page::Macros),
                |pane| pane.p(px(PAGE_PADDING)),
            )
            .child(page);
        let content = if matches!(self.page, Page::Settings | Page::Statistics) {
            content
                .overflow_y_scrollbar()
                .id(("panel", self.page as usize))
                .into_any_element()
        } else {
            content.id(("panel", self.page as usize)).into_any_element()
        };
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .capture_key_up(cx.listener(Self::record_key_up))
            .on_modifiers_changed(cx.listener(Self::record_modifiers))
            .flex()
            .bg(page_bg(cx))
            .text_color(cx.theme().foreground)
            .text_size(px(13.))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, w, cx| {
                // Open menus handle Enter, arrows and Esc before their parent sheet.
                if gpui_kit::component::GlobalState::is_in_deferred_context(cx) {
                    return;
                }
                if this.tools.picking() {
                    this.picker_key(event, w, cx);
                } else if this.tools.recording().is_some() {
                    this.record_key(event, w, cx);
                } else if settings_shortcut(event)
                    && this
                        .tray_controls(cx)
                        .allows(platform::TrayAction::Settings)
                {
                    cx.stop_propagation();
                    w.prevent_default();
                    this.navigate(Page::Settings, w, cx);
                } else if this.page == Page::Mapping
                    && this.edit.is_some()
                    && !event.is_held
                    && !event.keystroke.modifiers.modified()
                    && matches!(event.keystroke.key.as_str(), "return" | "enter")
                {
                    cx.stop_propagation();
                    w.prevent_default();
                    this.save_sheet(cx);
                } else if this.library_key(event, w, cx) {
                    cx.stop_propagation();
                    w.prevent_default();
                } else if !event.is_held && event.keystroke.key == "escape" {
                    if this.pending.is_some() || this.confirm_clear {
                        this.cancel_confirmation(w, cx);
                    } else if this.feedback.is_some() {
                        if !this.feedback_busy(cx) {
                            this.feedback = None;
                        }
                    } else if this.page == Page::Mapping
                        && (this.edit.is_some() || this.confirm_reset.is_some())
                    {
                        this.close_mapping(cx);
                    } else {
                        return;
                    }
                    cx.stop_propagation();
                    w.prevent_default();
                    this.focus.focus(w, cx);
                    cx.notify();
                }
            }))
            .child(self.sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(self.header(cx))
                    .child(content)
                    .children(self.undo_controls(cx)),
            )
            .when(!self.notices.needs_attention(), |root| {
                root.children(self.notice(cx))
            })
            .when(
                self.page == Page::Mapping && !self.tools.picking(),
                |root| root.children(self.mapping_sheet(cx)),
            )
            .children(self.library_sheet(cx))
            .children(self.import_sheet(cx))
            .children(self.clear_statistics_sheet(cx))
            .children(self.feedback.as_ref().map(|form| form.render(self, cx)))
            .children(self.shortcut_picker(cx))
            .when(self.notices.needs_attention(), |root| {
                root.children(self.notice(cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Keystroke, Modifiers};

    #[test]
    fn settings_uses_a_single_ctrl_comma_press_and_leaves_text_input_alone() {
        let mut event = KeyDownEvent {
            keystroke: Keystroke {
                key: ",".into(),
                key_char: None,
                modifiers: Modifiers::control(),
            },
            is_held: false,
            prefer_character_input: false,
        };
        assert!(settings_shortcut(&event));
        event.keystroke.key = "comma".into();
        assert!(settings_shortcut(&event));
        event.is_held = true;
        assert!(!settings_shortcut(&event));
        event.is_held = false;
        event.prefer_character_input = true;
        assert!(!settings_shortcut(&event));
        event.prefer_character_input = false;
        event.keystroke.modifiers.alt = true;
        assert!(!settings_shortcut(&event));
        event.keystroke.modifiers = Modifiers::none();
        assert!(!settings_shortcut(&event));
    }
}
