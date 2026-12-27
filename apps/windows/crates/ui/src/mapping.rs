use super::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
mod diagram;

pub(crate) use diagram::{layout, overview_layout};
use gpui_kit::Role;
use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{Disableable, Icon, menu::DropdownMenu};
mod sheet;
mod voice;
use sheet::Mode;

pub(super) struct Edit {
    mode: Mode,
    key: String,
    slot: usize,
    text: bool,
    value: Entity<InputState>,
    _changes: Vec<gpui_kit::Subscription>,
}

const GESTURES: [&str; 3] = ["单击", "双击", "长按"];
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
        "Delete",
        "Tab",
        "Space",
        "Up",
        "Down",
        "Left",
        "Right",
        "PageUp",
        "PageDown",
        "Ctrl+C",
        "Ctrl+V",
        "BrowserBack",
        "BrowserForward",
        "Ctrl+Z",
        "Ctrl+A",
        "Ctrl+Enter",
    ] {
        actions.push(Shortcut(key.into()));
    }
    actions.extend([
        Switcher,
        SwitchApp,
        ShowDesktop,
        TaskView,
        Overview,
        PhrasePad,
        MouseMode,
        LeftClick,
        RightClick,
        ScrollUp,
        ScrollDown,
        VolumeUp,
        VolumeDown,
        Mute,
        PlayPause,
        StopMapping,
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
                    Shortcut(ref key) if key == "BrowserBack" => "浏览器后退".into(),
                    Shortcut(ref key) if key == "BrowserForward" => "浏览器前进".into(),
                    Macro(_) => format!("组合 · {name}"),
                    Phrase(_) => format!("常用语 1 · {name}"),
                    PhraseEnglish(_) => format!("常用语 2 · {name}"),
                    _ => name,
                },
                a,
            )
        })
        .collect()
}

fn shortcut(event: &KeyDownEvent) -> Option<String> {
    let m = event.keystroke.modifiers;
    let mut keys: Vec<&str> = Vec::new();
    for (active, name) in [
        (m.control, "Ctrl"),
        (m.alt, "Alt"),
        (m.shift, "Shift"),
        (m.platform, "Win"),
    ] {
        if active {
            keys.push(name);
        }
    }
    let key = match event.keystroke.key.as_str() {
        "escape" => "Esc".to_owned(),
        "return" => "Enter".to_owned(),
        k => k.to_ascii_uppercase(),
    };
    keys.push(&key);
    let shortcut = keys.join("+");
    valid_shortcut(&shortcut).then_some(shortcut)
}

fn set_action(s: &mut Settings, key: String, slot: usize, action: Action) {
    let mut binding = s
        .current()
        .globals
        .get(&key)
        .cloned()
        .unwrap_or_else(|| s.effective_binding(&key));
    match slot {
        0 => binding.single = action,
        1 => binding.double = action,
        _ => binding.long = action,
    }
    if s.current().globals.contains_key(&key) {
        s.current_mut().globals.insert(key, binding);
    } else {
        s.profile_mut().bindings.insert(key, binding);
    }
}

fn watch_input(value: &Entity<InputState>, cx: &mut Context<Dashboard>) -> gpui_kit::Subscription {
    cx.subscribe(value, |_, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            cx.notify();
        }
    })
}

impl Dashboard {
    pub(super) fn start_edit(
        &mut self,
        key: String,
        slot: usize,
        text: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let binding = self.settings.effective_binding(&key);
        let initial = if key == "options" {
            self.settings.current().voice_shortcut.clone()
        } else {
            match &[binding.single, binding.double, binding.long][slot] {
                Action::Text(t) if text => t.clone(),
                Action::Shortcut(t) if !text => t.clone(),
                _ => String::new(),
            }
        };
        let value = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder(if text {
                    "输入文字"
                } else {
                    shortcut::EMPTY
                })
                .default_value(initial)
        });
        self.tools = Default::default();
        self.edit = Some(Edit {
            mode: Mode::Direct,
            _changes: vec![watch_input(&value, cx)],
            key,
            slot,
            text,
            value,
        });
        self.confirm_reset = false;
        cx.notify();
    }
    pub(super) fn record_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(field) = self.tools.recording() {
            cx.stop_propagation();
            w.prevent_default();
            if event.is_held {
                return;
            }
            if let Some(keys) = shortcut(event) {
                field.update(cx, |value, cx| value.set_value(keys, w, cx));
                self.tools.stop();
                self.status = "请确认录制结果后保存".into();
            } else {
                self.status = "暂不支持这个键，请重新录制或手动输入".into();
            }
            cx.notify();
        }
    }

    fn commit_edit(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = &self.edit else {
            return;
        };
        let value = edit.value.read(cx).value().to_string();
        let mut next = self.settings.clone();
        if edit.key == "options" {
            next.current_mut().set_voice_shortcut(value.trim().into());
        } else {
            let action = if edit.text {
                Action::Text(value)
            } else {
                Action::Shortcut(value.trim().into())
            };
            set_action(&mut next, edit.key.clone(), edit.slot, action);
        }
        if let Err(e) = next.validate() {
            self.status = e;
            cx.notify();
            return;
        }
        self.tools = Default::default();
        self.edit = None;
        self.diagram = None;
        self.settings = next;
        if let Some(g) = &mut self.guide {
            g.configured = false;
            g.reset_trial();
        }
        self.save(cx);
    }

    pub(super) fn editing(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let edit = self.edit.as_ref()?;
        let name = if edit.key == "options" {
            "语音快捷键".to_owned()
        } else {
            format!("{} · {}", key_name(&edit.key), GESTURES[edit.slot])
        };
        let mut form = column().bg(cx.theme().muted).rounded_lg().p_3().child(
            row().child(name).child(
                div().flex_1().min_w(px(0.)).child(
                    Input::new(&edit.value)
                        .text_size(px(BODY_SIZE))
                        .when(!edit.text, |input| input.font_family("Consolas"))
                        .aria_label("自定义操作"),
                ),
            ),
        );
        if !edit.text {
            form = form.children(self.recording_hint(&edit.value, cx));
        }
        Some(
            form.child(
                row()
                    .flex_wrap()
                    .when(!edit.text, |d| {
                        d.child(self.shortcut_tools(&edit.value, 0, cx))
                    })
                    .child(div().flex_1())
                    .child(
                        Button::new("discard-edit")
                            .small()
                            .body_label("取消")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.tools = Default::default();
                                this.edit = None;
                                this.diagram = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("save-edit")
                            .small()
                            .primary()
                            .body_label("保存")
                            .on_click(cx.listener(|this, _, _, cx| this.commit_edit(cx))),
                    ),
            )
            .into_any_element(),
        )
    }

    fn preview_key(&mut self, key: &'static str, inside: bool, cx: &mut Context<Self>) {
        if self.edit.is_some() || self.confirm_reset {
            return;
        }
        if inside || self.diagram == Some(key) {
            self.diagram = inside.then_some(key);
            cx.notify();
        }
    }
    fn emphasized(&self, key: &str) -> bool {
        self.runtime.held.contains(key)
            || (self.runtime.held.is_empty() && self.diagram == Some(key))
    }

    fn mapping_card(
        &self,
        key: &'static str,
        width: f32,
        height: f32,
        cx: &Context<Self>,
    ) -> AnyElement {
        let s = &self.settings;
        let t = cx.theme();
        let r = s.current();
        let pressed = self.runtime.held.contains(key);
        let active = self.emphasized(key);
        let voice = key == "options";
        // Keep the 12 pt caption by tightening vertical spacing on short cards.
        let compact = height < 61.;
        let (title_size, inset) = trigger_metrics(width);
        let header = row()
            .gap(px(INLINE_GAP))
            .h(px(if compact { 14. } else { 16. }))
            .font_weight(FontWeight::SEMIBOLD)
            .child(symbol(key).size(px(14.)))
            .child(mapping_name(key))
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
                        .child("全局"),
                )
            })
            .when(pressed, |d| {
                d.child(div().size(px(6.)).rounded_full().bg(t.primary))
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
            let title = format!(
                "{} {}",
                if r.voice_toggle { "点按" } else { "按住" },
                r.voice_shortcut
            );
            return card
                .justify_center()
                .gap(px(4.))
                .cursor_pointer()
                .role(Role::Button)
                .aria_label("语音模式")
                .child(div().text_color(t.muted_foreground).truncate().child(title))
                .on_click(cx.listener(move |this, _, w, cx| this.open_trigger(key, 0, w, cx)))
                .test_support()
                .into_any_element();
        }
        let binding = s.effective_binding(key);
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
            let value = if matches!(action, Action::Disabled) {
                // Match the Mac symbol. The full-width plus loses its horizontal
                // stroke at some 10 px text baselines on Windows.
                div()
                    .flex()
                    .text_color(t.muted_foreground)
                    .child(Icon::new(Glyph::Plus).size(px(10.)))
            } else {
                div()
                    .truncate()
                    .text_size(px(title_size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(card_title(s, action))
            };
            let label = format!(
                "{} · {} · {}",
                mapping_name(key),
                GESTURES[slot],
                s.action_label(action)
            );
            let cell = div()
                .id(("trigger", slot))
                .role(Role::Button)
                .aria_label(label.clone())
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .px(px(inset))
                .rounded(px(4.))
                .gap(px(if compact { 0. } else { 2. }))
                .cursor_pointer()
                .hover(|d| d.bg(t.primary.opacity(0.08)))
                .active(|d| d.bg(t.primary.opacity(0.15)))
                .child(div().text_color(t.muted_foreground).child(GESTURES[slot]))
                .child(value)
                .tooltip(move |w, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(w, cx)
                })
                .on_click(cx.listener(move |this, _, w, cx| this.open_trigger(key, slot, w, cx)))
                .test_support();
            triggers = triggers.child(cell);
        }
        card.child(triggers).into_any_element()
    }

    fn mapping_bar(&self, cx: &Context<Self>) -> Div {
        let s = &self.settings;
        let r = s.current();
        let t = cx.theme();
        let enabled = s.mapping_enabled;
        let apps: Vec<_> = s
            .apps
            .iter()
            .filter(|a| a.profiles.get(&s.selected_remote) == Some(&r.active_profile))
            .collect();
        let profiles: Vec<_> = r
            .profiles
            .iter()
            .map(|p| (s.profile_label(p), p.id.clone(), p.id == r.active_profile))
            .collect();
        let owner = cx.weak_entity();
        let profile = Button::new("active")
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
                            s.profile_label(s.profile()).into(),
                            BODY_SIZE,
                            FontWeight::NORMAL,
                        )
                        .flex_1(),
                    )
                    .child(
                        div()
                            .size(px(16.))
                            .rounded(px(4.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(t.primary)
                            .text_color(t.primary_foreground)
                            .child(Icon::new(Glyph::ChevronsUpDown).size(px(13.))),
                    ),
            )
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.min_w(px(242.)).max_h(px(320.)).scrollable(true);
                for (label, id, active) in &profiles {
                    let owner = owner.clone();
                    let id = id.clone();
                    menu = menu.item(menu_item(label.clone()).checked(*active).on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                this.settings.current_mut().active_profile = id.clone();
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
                let name = a.name.clone();
                div()
                    .id(("bound", i))
                    .size(px(20.))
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
                    .tooltip(move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(name.clone()).build(w, cx)
                    })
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
            .child(row().child("编辑方案").child(profile))
            .child(
                Button::new("rename-active")
                    .small()
                    .icon(Icon::new(Glyph::Pencil))
                    .h(px(28.))
                    .w(px(34.))
                    .disabled(r.active_profile == "default" && r.default_profile == "default")
                    .tooltip("重命名当前按键方案")
                    .on_click(cx.listener(|this, _, w, cx| this.open_sheet(Mode::Rename, w, cx))),
            )
            .child(div().h(px(20.)).w(px(1.)).bg(t.border))
            .child(
                row()
                    .gap(px(5.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if enabled {
                        t.primary
                    } else {
                        t.muted_foreground
                    })
                    .child(if enabled {
                        drawn_icon(r#"<path fill="black" stroke="none" fill-rule="evenodd" d="M12 1a11 11 0 1 0 0 22 11 11 0 0 0 0-22ZM6 12l1.5-1.5 3.1 3.3 5.7-7.4L18 7.7l-7.2 9.4Z"/>"#).size(px(14.))
                    } else {
                        Icon::new(Glyph::CirclePause).size(px(14.))
                    })
                    .child(if enabled {
                        "当前生效"
                    } else {
                        "映射已暂停"
                    }),
            )
            .child(div().flex_1())
            .child(
                row()
                    .text_color(t.muted_foreground)
                    .child(icons)
                    .child(if apps.is_empty() {
                        "未绑定应用"
                    } else {
                        "已绑定"
                    }),
            )
            .child(
                Button::new("manage-bindings")
                    .small()
                    .h(px(28.))
                    .action_label("管理绑定")
                    .on_click(cx.listener(|this, _, w, cx| this.navigate(Page::Apps, w, cx))),
            )
    }
    pub(super) fn mapping(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let size = window.viewport_size();
        let (width, height) = canvas_size(f32::from(size.width), f32::from(size.height));
        let actions = row()
            .w_full()
            .max_w(px(MAX_WIDTH))
            .mx_auto()
            .justify_end()
            .gap(px(CONTROLS_GAP))
            .child(
                Button::new("global-keys")
                    .small()
                    .h(px(28.))
                    .action_label("设置全局按键")
                    .on_click(cx.listener(|this, _, w, cx| this.open_sheet(Mode::Globals, w, cx))),
            )
            .child(
                Button::new("reset")
                    .small()
                    .h(px(28.))
                    .accessibility_label("恢复默认")
                    .child(
                        control_label("恢复默认".into(), BODY_SIZE, FontWeight::MEDIUM)
                            .text_color(rgb(0xce2c45)),
                    )
                    .tooltip("恢复当前方案的默认映射")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.confirm_reset = true;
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
                    .child(self.key_diagram(width, height, cx)),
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

pub(crate) fn mapping_name(key: &str) -> &str {
    match key {
        "power" => "电源键",
        "options" => "语音键",
        "buttonY" => "自定义键",
        _ => key_name(key),
    }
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
pub(crate) fn card_title(s: &Settings, a: &Action) -> String {
    use Action::*;
    match a {
        Switcher => "应用列表",
        TaskView => "查看所有窗口",
        MouseMode => "鼠标模式",
        StopMapping => "停止映射",
        VolumeUp => "系统音量 +",
        VolumeDown => "系统音量 −",
        PhrasePad => "唤出常用语",
        Shortcut(k) => match k.as_str() {
            "Esc" => "Escape",
            "BrowserBack" => "浏览器后退",
            "BrowserForward" => "浏览器前进",
            "Up" => "方向键 ↑",
            "Down" => "方向键 ↓",
            "Left" => "方向键 ←",
            "Right" => "方向键 →",
            _ => return k.clone(),
        },
        Macro(_) => {
            let name = s.action_label(a);
            let label = name
                .split_once('-')
                .filter(|(app, _)| s.apps.iter().any(|a| a.name == *app))
                .map_or(name.as_str(), |(_, rest)| rest);
            return label
                .replace("转到最近聊天", "最近聊天 ")
                .replace("会话或标签页", "会话");
        }
        _ => return s.action_label(a),
    }
    .to_owned()
}
