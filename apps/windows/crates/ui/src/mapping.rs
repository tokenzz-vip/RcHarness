use super::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
mod diagram;

pub(crate) use diagram::{layout, live_highlights, overview_layout};
use gpui_kit::Role;
use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{Disableable, Icon, menu::DropdownMenu};
mod sheet;
mod voice;
use sheet::Mode;
pub(crate) use sheet::{
    Reference, action_menu, action_note, action_title, custom_shortcut, needs_reference,
    profile_name_field, reference,
};

// Dialogs keep their destination even when the foreground changes behind them.
pub(super) struct ProfileTarget {
    remote: String,
    pub(super) profile: String,
}

impl ProfileTarget {
    pub(super) fn capture(s: &Settings) -> Self {
        Self {
            remote: s.selected_remote.clone(),
            profile: s.current().edited_profile.clone(),
        }
    }

    pub(super) fn matches(&self, s: &Settings) -> bool {
        self.remote == s.selected_remote && self.profile == s.current().edited_profile
    }
}

pub(super) struct Edit {
    target: ProfileTarget,
    mode: Mode,
    key: String,
    slot: usize,
    // Keep the custom editor open even when its current chord also has a preset.
    custom_shortcut: [bool; 3],
    value: Entity<InputState>,
    _changes: Vec<gpui_kit::Subscription>,
}

fn app_names(apps: &[&AppBinding]) -> String {
    apps.iter()
        .map(|app| app.name.as_str())
        .collect::<Vec<_>>()
        .join(tr("、", ", "))
}

// The picker already names the edited profile. Only repeat a profile name
// in the status when the foreground app is using a different one.
fn mapping_status(s: &Settings, has_foreground: bool) -> (String, String) {
    if !s.mapping_enabled {
        return (
            tr("映射已暂停", "Paused").into(),
            tr(
                "遥控器按原生方式工作",
                "The remote uses its default behavior",
            )
            .into(),
        );
    }
    if !has_foreground {
        return (
            tr("未识别前台应用", "Foreground app unknown").into(),
            tr(
                "无法确认前台应用，普通按键已暂停",
                "No foreground app. Profile buttons are paused.",
            )
            .into(),
        );
    }
    let name = s.profile_label(s.profile());
    let title = if s.current().active_profile == s.current().edited_profile {
        tr("当前生效", "Active").into()
    } else {
        tr_format!("生效中 · {name}", "Active · {name}")
    };
    (title, name)
}

const MAX_WIDTH: f32 = 1120.;
const BAR_HEIGHT: f32 = 44.;
const FOOTER_HEIGHT: f32 = 44.;
const CONTROLS_GAP: f32 = 12.;
const INLINE_GAP: f32 = 8.;
const CARD_PADDING: f32 = 8.;
const SEPARATOR_WIDTH: f32 = 4.;

// The Mac trigger cell can scale its caption down to 92%. At the minimum
// width, recover a few pixels from the insets too, so five Han glyphs fit.
fn trigger_metrics(card_width: f32) -> (f32, f32) {
    let cell = (card_width - 2. * CARD_PADDING - 2. * SEPARATOR_WIDTH) / 3.;
    let font = ((cell - 10.) / 5.).clamp(CAPTION_SIZE * 0.92, CAPTION_SIZE);
    let inset = ((cell - 5. * font - 2.) / 2.).clamp(1., 4.);
    (font, inset)
}

// Give a long Double action room before truncating it. Keep at least a
// quarter of the card for each neighbour, including the empty Hold target.
fn double_width(card_width: f32, inset: f32, text: f32) -> f32 {
    let available = card_width - 2. * (CARD_PADDING + SEPARATOR_WIDTH);
    (text.ceil() + 2. * inset + 1.).min(available / 2.)
}

pub(super) fn action_choices(s: &Settings) -> Vec<(String, Action)> {
    filtered_actions(s, &[])
}

fn basic_actions() -> impl Iterator<Item = Action> {
    use Action::*;
    let mut actions = vec![
        Shortcut("Enter".into()),
        Shortcut("Backspace".into()),
        RapidDelete,
    ];
    for key in [
        "Esc",
        "Up",
        "Down",
        "Left",
        "Right",
        "Ctrl+C",
        "Ctrl+V",
        "BrowserBack",
        "BrowserForward",
        "Delete",
        "Tab",
        "Space",
        "PageUp",
        "PageDown",
        "Ctrl+Z",
        "Ctrl+A",
        "Ctrl+Enter",
    ] {
        actions.push(Shortcut(key.into()));
    }
    actions.extend([
        VolumeUp,
        VolumeDown,
        Mute,
        PlayPause,
        TaskView,
        ShowDesktop,
        LeftClick,
        RightClick,
        ScrollUp,
        ScrollDown,
        StopMapping,
        MouseMode,
        SwitchApp,
        Switcher,
        PhrasePad,
        Overview,
    ]);
    actions.into_iter()
}

fn filtered_actions(s: &Settings, filter: &[String]) -> Vec<(String, Action)> {
    use Action::*;
    let mut actions = vec![Disabled];
    actions.extend(basic_actions());
    actions.extend(
        s.apps
            .iter()
            .filter(|a| a.enabled)
            .map(|a| OpenApp(a.exe.clone())),
    );
    actions.extend(
        s.macros
            .iter()
            .filter(|m| m.matches_tags(filter))
            .map(|m| Macro(m.id.clone())),
    );
    for p in &s.phrases {
        actions.push(Phrase(p.id.clone()));
        if !p.english_text.is_empty() {
            actions.push(PhraseEnglish(p.id.clone()));
        }
    }
    actions
        .into_iter()
        .map(|a| {
            let name = s.action_label(&a);
            (
                match a {
                    Shortcut(_) => action_title(&a),
                    OpenApp(ref exe) => app_name(s, exe),
                    Macro(_) => tr_format!("组合 · {name}", "Macro · {name}"),
                    Phrase(_) => tr_format!("常用语 1 · {name}", "Phrase 1 · {name}"),
                    PhraseEnglish(_) => tr_format!("常用语 2 · {name}", "Phrase 2 · {name}"),
                    _ => name,
                },
                a,
            )
        })
        .collect()
}

fn app_name(settings: &Settings, exe: &str) -> String {
    settings
        .apps
        .iter()
        .find(|a| a.exe.eq_ignore_ascii_case(exe))
        .map(|a| a.name.clone())
        .unwrap_or_else(|| exe.to_owned())
}

fn set_action(
    s: &mut Settings,
    key: &str,
    slot: usize,
    action: Action,
) -> Result<(), &'static str> {
    let profile = s.current().edited_profile.clone();
    s.set_binding_action(&profile, key, slot, action)
}

pub(crate) fn backlight(remote: &Remote, key: &str, slot: usize) -> bool {
    remote.is_g10() && key == "menu" && slot == 2
}

fn backlight_label() -> Div {
    row().gap(px(5.)).child(drawn_icon(r#"<rect x="5" y="10" width="14" height="12" rx="2"/><path d="M8 10V6a4 4 0 0 1 8 0v4"/>"#).size(px(12.))).child(tr("切换背光", "Backlight"))
}

fn watch_input(value: &Entity<InputState>, cx: &mut Context<Dashboard>) -> gpui_kit::Subscription {
    cx.subscribe(value, |_, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            cx.notify();
        }
    })
}

impl Dashboard {
    fn mapping_covered(&self) -> bool {
        self.edit.is_some() || self.confirm_reset.is_some() || self.feedback.is_some()
    }

    fn preview_key(&mut self, key: &'static str, inside: bool, cx: &mut Context<Self>) {
        if self.mapping_covered() {
            return;
        }
        if inside || self.diagram == Some(key) {
            self.diagram = inside.then_some(key);
            cx.notify();
        }
    }
    pub(super) fn physical_pressed(&self, key: &str) -> bool {
        self.runtime
            .held
            .iter()
            .any(|k| self.settings.remote().physical_input(k) == key)
    }
    fn emphasized(&self, key: &str) -> bool {
        self.physical_pressed(key) || (self.runtime.held.is_empty() && self.diagram == Some(key))
    }

    fn mapping_card(
        &self,
        key: &'static str,
        width: f32,
        height: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let s = &self.settings;
        let t = cx.theme();
        let r = s.current();
        let pressed = self.physical_pressed(key);
        let active = self.emphasized(key);
        let voice = key == "options";
        let gestures = s.remote().gesture_titles(key);
        let shared = gestures != gesture_titles();
        // Keep the 12 pt caption by tightening vertical spacing on short cards.
        let compact = height < 61.;
        let (title_size, inset) = trigger_metrics(width);
        let header = row()
            .gap(px(if voice { INLINE_GAP } else { 6. }))
            .h(px(if compact { 14. } else { 16. }))
            .font_weight(FontWeight::SEMIBOLD)
            .child(symbol(key).size(px(14.)))
            .child(mapping_name(s.remote(), key))
            .child(div().flex_1())
            .when(voice || r.globals.contains_key(key), |d| {
                d.child(
                    div()
                        .text_size(px(if voice { CAPTION_SIZE } else { 11. }))
                        .font_weight(if voice {
                            FontWeight::NORMAL
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(t.ring)
                        .child(tr("全局", "Global")),
                )
            })
            .when(pressed && !shared && !voice, |d| {
                d.child(div().size(px(6.)).rounded_full().bg(rgb(0x35c759)))
            });
        let card = div()
            .id(key)
            .relative()
            .flex()
            .flex_col()
            .min_w(px(0.))
            .w_full()
            .h(px(height))
            .px(px(CARD_PADDING - 1.))
            .py(px(if compact { 1. } else { 3. }))
            .text_size(px(CAPTION_SIZE))
            .line_height(px(if compact { 14. } else { 16. }))
            .gap(px(if compact { 1. } else { 3. }))
            .rounded(px(6.))
            .border_1()
            .border_color(if active {
                t.primary.opacity(if pressed { 0.82 } else { 0.5 })
            } else {
                t.border
            })
            .bg(panel_bg(cx))
            .when(active, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(5.))
                        .bg(t.primary.opacity(if pressed { 0.17 } else { 0.09 }))
                        .when(pressed, |d| d.border_1().border_color(t.primary)),
                )
            })
            .on_hover(cx.listener(move |this, inside, _, cx| this.preview_key(key, *inside, cx)))
            .child(header);
        if voice {
            let title = shortcut::display(&r.voice_shortcut);
            return card
                .justify_center()
                .gap(px(4.))
                .cursor_pointer()
                .role(Role::Button)
                .tab_index(0)
                .focus_visible(|d| d.border_color(t.ring))
                .aria_label(tr("语音键 · 全局", "Voice · Global"))
                .aria_value(title.clone())
                .child(
                    div()
                        .text_color(t.muted_foreground)
                        .truncate()
                        .child(title.clone()),
                )
                .when(!self.mapping_covered(), |card| {
                    card.tooltip(move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(title.clone()).build(w, cx)
                    })
                })
                .on_click(cx.listener(move |this, _, w, cx| this.open_trigger(key, 0, w, cx)))
                .test_support()
                .into_any_element();
        }
        let binding = s.editing_binding(key);
        let expand_double =
            english() && PAD_KEYS[..4].contains(&key) && binding.long == Action::Disabled;
        let mut triggers = row().gap(px(0.)).items_stretch().flex_1();
        for (slot, action) in [binding.single, binding.double, binding.long]
            .iter()
            .enumerate()
        {
            if slot > 0 {
                triggers = triggers.child(
                    div()
                        .w(px(1.))
                        .flex_shrink_0()
                        .mx(px((SEPARATOR_WIDTH - 1.) / 2.))
                        .my(px(4.))
                        .bg(t.border),
                );
            }
            let fixed = backlight(s.remote(), key, slot);
            let mut minimum = 0.;
            let value = if fixed {
                backlight_label().font_weight(FontWeight::SEMIBOLD)
            } else if matches!(action, Action::Disabled) {
                // Match the Mac symbol. The full-width plus loses its horizontal
                // stroke at some 10 px text baselines on Windows.
                div()
                    .flex()
                    .text_color(t.muted_foreground)
                    .child(Icon::new(Glyph::Plus).size(px(10.)))
            } else {
                let title: SharedString = card_title(s, action).into();
                if expand_double && slot == 1 && !title.contains(['\r', '\n']) {
                    let mut run = window.text_style().to_run(title.len());
                    run.font.family = t.font_family.clone();
                    run.font.weight = FontWeight::SEMIBOLD;
                    let line = window.text_system().shape_line(
                        title.clone(),
                        px(title_size),
                        &[run],
                        None,
                    );
                    minimum = double_width(width, inset, line.width().as_f32());
                }
                div()
                    .truncate()
                    .text_ellipsis_middle()
                    .text_size(px(title_size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title)
            };
            let label = tr_format!(
                "{} · {}：{}",
                "{} · {} · {}",
                mapping_name(s.remote(), key),
                gestures[slot],
                if fixed {
                    tr("切换背光", "Backlight").to_string()
                } else {
                    binding_label(s, action)
                }
            );
            let live = shared
                && match (key, slot) {
                    (_, 0) => self.runtime.held.contains(key),
                    ("buttonB", 2) => self.runtime.held.contains("home"),
                    _ => false,
                };
            let cell = div()
                .id(("trigger", slot))
                .role(Role::Button)
                .tab_index(0)
                .focus_visible(|d| d.bg(t.primary.opacity(0.12)))
                .aria_label(label.clone())
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(minimum))
                .px(px(inset))
                .rounded(px(4.))
                .gap(px(if compact { 0. } else { 2. }))
                .cursor_pointer()
                .hover(|d| d.bg(t.primary.opacity(0.08)))
                .active(|d| d.bg(t.primary.opacity(0.15)))
                .child(
                    row()
                        .gap(px(4.))
                        .whitespace_nowrap()
                        .text_color(t.muted_foreground)
                        .child(gestures[slot])
                        .when(live, |d| {
                            d.child(div().size(px(6.)).rounded_full().bg(rgb(0x35c759)))
                        }),
                )
                .child(value)
                .when(!self.mapping_covered(), |cell| {
                    cell.tooltip(move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(w, cx)
                    })
                })
                .on_click(cx.listener(move |this, _, w, cx| this.open_trigger(key, slot, w, cx)))
                .test_support();
            triggers = triggers.child(cell);
        }
        card.child(triggers).into_any_element()
    }

    fn bound_apps(&self) -> Vec<&AppBinding> {
        let s = &self.settings;
        let edited = &s.current().edited_profile;
        s.apps
            .iter()
            .filter(|a| a.profiles.get(&s.selected_remote) == Some(edited))
            .collect()
    }

    fn mapping_bar(&self, cx: &Context<Self>) -> Div {
        let s = &self.settings;
        let r = s.current();
        let t = cx.theme();
        let has_foreground = self.runtime.front().is_some();
        let enabled = s.mapping_enabled && has_foreground;
        let apps = self.bound_apps();
        let binding_description = if apps.is_empty() {
            tr("未绑定应用", "No apps linked").to_owned()
        } else {
            tr_format!(
                "已绑定 {} 个应用：{}",
                "Linked apps ({}) · {}",
                apps.len(),
                app_names(&apps)
            )
        };
        let (state_label, state_description) = mapping_status(s, has_foreground);
        let profiles: Vec<_> = r
            .profiles
            .iter()
            .map(|p| (s.profile_label(p), p.id.clone(), p.id == r.edited_profile))
            .collect();
        let owner = cx.weak_entity();
        let profile = Button::new("edited-profile")
            .tooltip(tr_format!(
                "仅显示「{}」的按键方案",
                "Only profiles for {} appear here",
                s.remote().display_name()
            ))
            .small()
            .ghost()
            .h(px(24.))
            .w(px(242.))
            .px_0()
            .child(
                row()
                    .h(px(22.))
                    .w_full()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(t.border)
                    .pl(px(8.))
                    .pr(px(2.))
                    .shadow_sm()
                    .bg(panel_bg(cx))
                    .child(
                        control_label(
                            s.profile_label(s.edited_profile()).into(),
                            BODY_SIZE,
                            FontWeight::NORMAL,
                        )
                        .flex_1(),
                    )
                    .child(picker_indicator(cx)),
            )
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.min_w(px(242.)).max_h(px(320.)).scrollable(true);
                for (label, id, active) in &profiles {
                    let owner = owner.clone();
                    let id = id.clone();
                    menu = menu.item(menu_item(label.clone()).checked(*active).on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                this.settings.current_mut().edited_profile = id.clone();
                                this.diagram = None;
                                this.save(cx);
                            });
                        },
                    ));
                }
                menu
            });
        let icons = row()
            .id("bound-app-icons")
            .overflow_x_scroll()
            .max_w(px(124.))
            .gap(px(0.))
            .when(apps.is_empty(), |d| d.child(Glyph::AppWindow))
            .children(apps.iter().enumerate().map(|(i, a)| {
                div()
                    .id(("bound", i))
                    .size(px(20.))
                    .when(i > 0, |d| d.ml(px(-4.)))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(panel_bg(cx))
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(if a.enabled { 1. } else { 0.45 })
                    .child(library::app_icon(&a.exe, 16.))
            }));
        row()
            .gap(px(12.))
            .h(px(BAR_HEIGHT))
            .flex_shrink_0()
            .bg(panel_bg(cx))
            .border_1()
            .border_color(t.border)
            .rounded(px(10.))
            .px(px(12.))
            .child(row().child(tr("编辑方案", "Editing")).child(profile))
            .child(
                Button::new("rename-edited-profile").secondary()
                    .small()
                    .icon(Icon::new(Glyph::Pencil))
                    .h(px(28.))
                    .w(px(34.))
                    .disabled(r.edited_profile == "default" && r.default_profile == "default")
                    .tooltip(tr("重命名编辑中的方案", "Rename the selected profile"))
                    .on_click(cx.listener(|this, _, w, cx| this.rename_profile(w, cx))),
            )
            .child(div().h(px(20.)).w(px(1.)).bg(t.border))
            .child(
                row()
                    .id("active-mapping-state")
                    .tooltip(move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(state_description.clone()).build(w, cx)
                    })
                    .gap(px(5.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if enabled { t.ring } else { t.muted_foreground })
                    .child(if enabled {
                        drawn_icon(r#"<path fill="black" stroke="none" fill-rule="evenodd" d="M12 1a11 11 0 1 0 0 22 11 11 0 0 0 0-22ZM6 12l1.5-1.5 3.1 3.3 5.7-7.4L18 7.7l-7.2 9.4Z"/>"#).size(px(14.))
                    } else {
                        Icon::new(Glyph::CirclePause).size(px(14.))
                    })
                    .min_w(px(0.))
                    .child(div().truncate().text_ellipsis_middle().child(state_label)),
            )
            .child(div().flex_1())
            .child(
                row()
                    .id("profile-binding-status")
                    .aria_label(binding_description.clone())
                    .tooltip(move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(binding_description.clone()).build(w, cx)
                    })
                    .text_color(t.muted_foreground)
                    .child(icons)
                    .child(if apps.is_empty() {
                        tr("未绑定应用", "No apps linked")
                    } else {
                        tr("已绑定", "Linked")
                    }),
            )
            .child(
                Button::new("manage-bindings").secondary()
                    .small()
                    .h(px(28.))
                    .action_label(tr("管理绑定", "Manage apps"))
                    .on_click(cx.listener(|this, _, w, cx| this.navigate(Page::Apps, w, cx))),
            )
    }
    pub(super) fn mapping(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let size = window.viewport_size();
        let undo = if self.undo.last_name().is_some() {
            46.
        } else {
            0.
        };
        let (width, height) = canvas_size(f32::from(size.width), f32::from(size.height) - undo);
        let actions = row()
            .w_full()
            .max_w(px(MAX_WIDTH))
            .mx_auto()
            .justify_end()
            .gap(px(CONTROLS_GAP))
            .child(
                Button::new("global-keys")
                    .secondary()
                    .small()
                    .h(px(28.))
                    .action_label(tr("设置全局按键", "Global buttons"))
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.navigate(Page::Connection, w, cx);
                        this.reveal_global_keys = this.page == Page::Connection;
                    })),
            )
            .child(
                Button::new("reset")
                    .secondary()
                    .small()
                    .h(px(28.))
                    .accessibility_label(tr("恢复默认", "Reset"))
                    .child(
                        control_label(
                            tr("恢复默认", "Reset").into(),
                            BODY_SIZE,
                            FontWeight::MEDIUM,
                        )
                        .text_color(dashboard::error_color(cx)),
                    )
                    .tooltip(tr(
                        "恢复编辑中方案的默认映射",
                        "Reset the selected profile to its default mappings",
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.confirm_reset = Some(ProfileTarget::capture(&this.settings));
                        this.diagram = None;
                        cx.notify();
                    })),
            );
        // The footer background spans the whole workspace. Only its controls
        // and the diagram share MappingLayout.maximumWidth.
        let footer = row()
            .h(px(FOOTER_HEIGHT))
            .flex_shrink_0()
            .bg(panel_bg(cx))
            .border_t_1()
            .border_color(cx.theme().border)
            .mt(px(PAGE_PADDING))
            .mb(px(-PAGE_PADDING))
            .mx(px(-PAGE_PADDING))
            .px(px(PAGE_PADDING))
            .child(actions);
        column()
            .gap(px(0.))
            .child(
                column()
                    .max_w(px(MAX_WIDTH))
                    .mx_auto()
                    .gap(px(CONTROLS_GAP))
                    .child(self.mapping_bar(cx))
                    .child(self.key_diagram(width, height, window, cx)),
            )
            .child(footer)
            .into_any_element()
    }
}

fn canvas_size(window_width: f32, window_height: f32) -> (f32, f32) {
    let width = (window_width - SIDEBAR_WIDTH - 2. * PAGE_PADDING).min(MAX_WIDTH);
    let height = window_height
        - HEADER_HEIGHT
        - 2. * PAGE_PADDING
        - BAR_HEIGHT
        - CONTROLS_GAP
        - FOOTER_HEIGHT;
    (width, height)
}

pub(crate) fn mapping_name<'a>(remote: &Remote, key: &'a str) -> &'a str {
    remote.key_name(key)
}

// The filled confirmation ring, +/- speakers and D-pad have no matching
// Lucide icon. Draw them on the same 24 pt grid as the bundled icons.
fn drawn_icon(body: &str) -> Icon {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
    );
    Icon::default().data(svg.as_bytes())
}

pub(super) fn symbol(key: &str) -> Icon {
    match key {
        "power" => {
            drawn_icon(r#"<path stroke-width="2.3" d="M12 1.6v9.2M6.5 5a9.2 9.2 0 1 0 11 0"/>"#)
        }
        "options" => Icon::new(Glyph::Mic),
        "menu" => Icon::new(Glyph::Menu),
        "buttonA" => drawn_icon(
            r#"<circle cx="12" cy="12" r="9.7"/><circle cx="12" cy="12" r="6.3" stroke="none" fill="black"/>"#,
        ),
        "buttonB" => drawn_icon(
            r#"<path stroke-width="2.5" d="m9 3-5 5 5 5M4 8h11a5.7 5.7 0 0 1 0 11.4h-3.5"/>"#,
        ),
        "home" => Icon::new(Glyph::House),
        "buttonY" => Icon::new(Glyph::TvMinimal),
        "dpadUp" => Icon::new(Glyph::ChevronUp),
        "dpadDown" => Icon::new(Glyph::ChevronDown),
        "dpadLeft" => Icon::new(Glyph::ChevronLeft),
        "dpadRight" => Icon::new(Glyph::ChevronRight),
        "leftShoulder" => drawn_icon(r#"<path d="M2 8.8h4L12 4v16l-6-4.8H2Zm13.5 3.2h7"/>"#),
        "rightShoulder" => {
            drawn_icon(r#"<path d="M2 8.8h4L12 4v16l-6-4.8H2Zm13.5 3.2h7M19 8.5v7"/>"#)
        }
        "playPause" => {
            drawn_icon(r#"<path stroke-linejoin="round" d="M2 5l11 7-11 7Z M16 5v14M22 5v14"/>"#)
        }
        "pageUp" => drawn_icon(r#"<path d="M5 3h14M12 6v15M5 13l7-7 7 7"/>"#),
        "pageDown" => drawn_icon(r#"<path d="M5 21h14M12 3v15M5 11l7 7 7-7"/>"#),
        "delete" => drawn_icon(
            r#"<path stroke-linejoin="round" d="m2 12 7-8h11a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H9ZM11 9l6 6m0-6-6 6"/>"#,
        ),
        "mute" => Icon::new(Glyph::VolumeOff),
        "youtube" => drawn_icon(
            r#"<rect x="1.5" y="4.5" width="21" height="15" rx="3"/><path fill="black" stroke="none" d="M10 8v8l6-4Z"/>"#,
        ),
        "netflix" => Icon::new(Glyph::Film),
        "inputSource" => drawn_icon(
            r#"<rect x="7" y="3" width="15" height="12" rx="2"/><path d="M7 8H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-4"/>"#,
        ),
        _ => Icon::new(Glyph::Circle),
    }
}

/// The target picker already distinguishes texts 1 and 2. A standalone
/// binding needs the same distinction when both titles read identically.
pub(crate) fn binding_label(s: &Settings, action: &Action) -> String {
    match action {
        Action::Shortcut(_) => action_title(action),
        Action::OpenApp(exe) => app_name(s, exe),
        Action::Phrase(id) | Action::PhraseEnglish(id)
            if let Some(p) = s.phrases.iter().find(|p| &p.id == id)
                && !p.english_text.is_empty()
                && (p.english_title.is_empty() || p.display_title() == p.english_title) =>
        {
            let number = if matches!(action, Action::Phrase(_)) {
                1
            } else {
                2
            };
            format!("{number} · {}", p.display_title())
        }
        _ => s.action_label(action),
    }
}

pub(crate) fn card_title(s: &Settings, a: &Action) -> String {
    use Action::*;
    match a {
        Switcher => tr("应用列表", "App list"),
        RapidDelete => tr("快速删除", "Fast delete"),
        SwitchApp => tr("切换应用", "Switch app"),
        TaskView => tr("查看所有窗口", "Task view"),
        MouseMode => tr("鼠标模式", "Mouse mode"),
        StopMapping => tr("停止映射", "Pause"),
        Overview if english() => "Shortcuts",
        ShowDesktop if english() => "Desktop",
        PhrasePad if english() => "Phrases",
        Macro(id) => {
            return s
                .macro_card_title(id)
                .map_or_else(|| a.label(), str::to_owned);
        }
        _ => return binding_label(s, a),
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_phrase_titles_still_identify_the_bound_text() {
        let mut s = Settings::default();
        let p = &mut s.phrases[0];
        p.title = "Continue".into();
        p.english_title = p.title.clone();
        let first = Action::Phrase(p.id.clone());
        let second = Action::PhraseEnglish(p.id.clone());
        for (action, label) in [(&first, "1 · Continue"), (&second, "2 · Continue")] {
            assert_eq!(binding_label(&s, action), label);
            assert_eq!(card_title(&s, action), label);
        }
        s.phrases[0].english_title = "Next".into();
        assert_eq!(binding_label(&s, &first), "Continue");
        assert_eq!(binding_label(&s, &second), "Next");
    }

    #[test]
    fn mapping_status_distinguishes_the_editor_from_the_live_profile() {
        let mut s = Settings::default();
        let name = s.profile_label(s.profile());
        assert_eq!(mapping_status(&s, true), ("当前生效".into(), name.clone()));
        s.current_mut().edited_profile = "cursor.exe".into();
        assert_eq!(mapping_status(&s, true), (format!("生效中 · {name}"), name));
        s.activate_app("Cursor.exe");
        assert_eq!(
            mapping_status(&s, true),
            ("当前生效".into(), s.profile_label(s.edited_profile()))
        );
        assert_eq!(mapping_status(&s, false).0, "未识别前台应用");
        s.mapping_enabled = false;
        for has_foreground in [false, true] {
            assert_eq!(mapping_status(&s, has_foreground).0, "映射已暂停");
        }
    }
}
