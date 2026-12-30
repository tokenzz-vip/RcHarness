//! Mapping edits stay local until all three trigger assignments are valid.
use super::voice::VoiceDraft;
use super::*;
use gpui_kit::component::scroll::ScrollableElement;
use preferences::{segment, segments};

pub(crate) fn profile_name_field(
    settings: &Settings,
    value: &Entity<InputState>,
    error: Option<&'static str>,
    cx: &App,
) -> Div {
    let prefix = settings.profile_prefix();
    let field = Input::new(value)
        .text_size(px(BODY_SIZE))
        .aria_label("方案名称")
        .when(!prefix.is_empty(), |input| {
            input.prefix(
                div()
                    .id("profile-prefix")
                    .font_family("Consolas")
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(cx.theme().muted_foreground)
                    .aria_label(format!("固定前缀 {prefix}，不可修改或删除"))
                    .tooltip(|w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new("遥控器固定前缀，不可修改或删除")
                            .build(w, cx)
                    })
                    .child(prefix),
            )
        });
    column()
        .gap(px(6.))
        .child(field)
        .when_some(error, |c, message| {
            c.child(caption(message, cx).text_color(cx.theme().danger))
        })
}

fn editor_field(label: &'static str) -> Div {
    row().gap(px(INLINE_GAP)).child(
        div()
            .w(px(52.))
            .flex_shrink_0()
            .whitespace_nowrap()
            .child(label),
    )
}

fn action_sheet_size(action: &Action) -> (f32, f32) {
    if matches!(action, Action::Macro(_)) {
        (560., 460.)
    } else {
        (560., 420.)
    }
}

pub(super) enum Mode {
    Voice(VoiceDraft),
    Rename,
    Actions([Action; 3], usize),
}

fn category(value: &Action) -> usize {
    match value {
        Action::Shortcut(s) if !s.is_empty() => 1,
        Action::RapidDelete => 1,
        Action::Macro(_)
        | Action::Text(_)
        | Action::Shortcut(_)
        | Action::Phrase(_)
        | Action::PhraseEnglish(_)
        | Action::OpenApp(_) => 3,
        _ => 2,
    }
}

// The Mac editor selects a kind of action first, then its target in a
// separate field. Incomplete references live only in the unsaved editor.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reference {
    Macro,
    Phrase,
    App,
}

pub(crate) fn reference(action: &Action) -> Option<Reference> {
    match action {
        Action::Macro(_) => Some(Reference::Macro),
        Action::Phrase(_) | Action::PhraseEnglish(_) => Some(Reference::Phrase),
        Action::OpenApp(_) => Some(Reference::App),
        _ => None,
    }
}

pub(crate) fn needs_reference(action: &Action) -> bool {
    matches!(action, Action::Macro(id) | Action::Phrase(id) | Action::PhraseEnglish(id) | Action::OpenApp(id) if id.is_empty())
}

pub(crate) fn custom_shortcut(action: &Action) -> bool {
    matches!(action, Action::Shortcut(_)) && !basic_actions().any(|a| &a == action)
}

pub(crate) fn action_menu(
    settings: &Settings,
    selected: &Action,
    filter: usize,
) -> Vec<(String, Action)> {
    let mut menu = vec![("未设置".to_string(), Action::Disabled)];
    if filter == 0 || filter == 3 || custom_shortcut(selected) {
        menu.push((
            shortcut::ACTION_NAME.into(),
            Action::Shortcut(String::new()),
        ));
    }
    for (empty, available) in [
        (
            Action::OpenApp(String::new()),
            settings.apps.iter().any(|a| a.enabled),
        ),
        (Action::Phrase(String::new()), true),
        (Action::Macro(String::new()), !settings.macros.is_empty()),
    ] {
        let label = action_title(&empty);
        if reference(selected) == reference(&empty) {
            menu.push((label, selected.clone()));
        } else if available && (filter == 0 || filter == 3) {
            menu.push((label, empty));
        }
    }
    if filter == 0 || filter == 3 || matches!(selected, Action::Text(_)) {
        menu.push(("自定义文字…".into(), Action::Text(String::new())));
    }
    menu.extend(
        basic_actions()
            .map(|a| (action_title(&a), a))
            .filter(|(_, a)| filter == 0 || a == selected || category(a) == filter),
    );
    menu
}

pub(crate) fn action_title(action: &Action) -> String {
    match action {
        Action::Shortcut(key) => match key.as_str() {
            "" => shortcut::ACTION_NAME.into(),
            "Esc" => "Escape".into(),
            "Up" => "方向键 ↑".into(),
            "Down" => "方向键 ↓".into(),
            "Left" => "方向键 ←".into(),
            "Right" => "方向键 →".into(),
            "Ctrl+C" => "复制 (Ctrl+C)".into(),
            "Ctrl+V" => "粘贴 (Ctrl+V)".into(),
            "BrowserBack" => "浏览器后退".into(),
            "BrowserForward" => "浏览器前进".into(),
            "PageUp" => "Page Up".into(),
            "PageDown" => "Page Down".into(),
            "Enter" | "Backspace" | "Delete" => key.clone(),
            _ => shortcut::display(key),
        },
        Action::Text(_) => "自定义文字…".into(),
        Action::Macro(_) => "执行组合动作".into(),
        Action::Phrase(_) | Action::PhraseEnglish(_) => "输入常用语".into(),
        Action::OpenApp(_) => "打开应用".into(),
        _ => action.label(),
    }
}

pub(crate) fn action_note(action: &Action) -> Option<&'static str> {
    Some(match action {
        Action::RapidDelete => {
            "按住连续退格，松开即停止。可绑定到长按手势，保留单击的原有动作。双击或组合动作中执行一次退格。"
        }
        Action::StopMapping => {
            "关闭遥控器映射，恢复原生按键。返回映射模式时，请打开主面板的「遥控器映射」开关，或点击托盘菜单的模式项。"
        }
        Action::MouseMode => {
            "触发同一手势可进入或退出鼠标模式。绑定了切换手势的按键在两种模式中都执行其按键映射。"
        }
        Action::PhrasePad => {
            "唤出独立常用语浮层。上下左右和确认键各对应一条常用语，单击输入内容1，双击输入内容2。返回或主页关闭。"
        }
        Action::Overview => "浮层显示当前生效方案的按键配置。按遥控器上的任意键即可关闭。",
        Action::ShowDesktop => "通过 Win+D 在显示桌面和恢复窗口之间切换。",
        Action::SwitchApp => {
            "打开 Windows 应用切换器。同一按键每按一次切换一项，按住连续切换。停止操作 2 秒后自动进入，返回或主页取消。"
        }
        Action::Switcher => {
            "仅显示在「应用绑定」中已启用且正在运行的应用。同一按键每按一次切换一项，按住连续切换。停止操作 2 秒后自动进入。左右键也可选择，确认 OK 立即进入，返回或主页取消。"
        }
        _ => return None,
    })
}

fn action_error(actions: &[Action; 3], slot: usize, current: &str) -> Option<&'static str> {
    for (i, action) in actions.iter().enumerate() {
        match action {
            Action::Shortcut(keys)
                if !valid_shortcut(if slot == i { current.trim() } else { keys }) =>
            {
                return Some("请为所选触发方式设置快捷键。");
            }
            Action::Text(text) if (if slot == i { current } else { text }).is_empty() => {
                return Some("请为所选触发方式输入文字。");
            }
            _ if needs_reference(action) => return Some("请选择要绑定的组合动作、常用语或应用。"),
            _ => {}
        }
    }
    None
}

impl Edit {
    fn error(&self, settings: &Settings, cx: &App) -> Option<&'static str> {
        match &self.mode {
            Mode::Voice(draft) => draft
                .incomplete(cx)
                .then_some("请为所选触发方式设置快捷键。"),
            Mode::Actions(actions, _) => {
                action_error(actions, self.slot, &self.value.read(cx).value())
            }
            Mode::Rename => library::profile_name_error(
                settings,
                &self.value.read(cx).value(),
                Some(&settings.current().active_profile),
            ),
        }
    }

    fn store_input(&mut self, cx: &App) {
        if let Mode::Actions(actions, _) = &mut self.mode {
            let field = self.value.read(cx).value();
            match &mut actions[self.slot] {
                Action::Text(t) => *t = field.to_string(),
                Action::Shortcut(t) => *t = field.trim().to_owned(),
                _ => (),
            }
        }
    }
}
impl Dashboard {
    pub(super) fn open_trigger(
        &mut self,
        key: &'static str,
        slot: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if key == "options" {
            self.refresh_outputs(cx);
        }
        let b = self.settings.effective_binding(key);
        let actions = [b.single, b.double, b.long];
        let initial = match &actions[slot] {
            _ if key == "options" => self.settings.current().voice_shortcut.clone(),
            Action::Text(t) | Action::Shortcut(t) => t.clone(),
            _ => String::new(),
        };
        let value = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder(if matches!(actions[slot], Action::Text(_)) {
                    "输入文字"
                } else {
                    shortcut::EMPTY
                })
                .default_value(initial)
        });
        let mut changes = vec![watch_input(&value, cx)];
        let custom_shortcut = actions.each_ref().map(custom_shortcut);
        let mode = if key == "options" {
            Mode::Voice(VoiceDraft::new(
                self.settings.current(),
                value.clone(),
                &mut changes,
                w,
                cx,
            ))
        } else {
            Mode::Actions(actions, 0)
        };
        self.tools = Default::default();
        self.edit = Some(Edit {
            mode,
            custom_shortcut,
            _changes: changes,
            key: key.to_owned(),
            slot,
            value,
        });
        self.confirm_reset = false;
        self.focus.focus(w, cx);
        self.diagram = Some(key);
        cx.notify();
    }
    pub(crate) fn rename_active_profile(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.diagram = None;
        let value = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("方案名称")
                .default_value(self.settings.profile().name.clone())
        });
        value.update(cx, |input, cx| {
            input.focus(w, cx);
            input.select_all(w, cx);
        });
        self.edit = Some(Edit {
            _changes: vec![watch_input(&value, cx)],
            custom_shortcut: [false; 3],
            key: String::new(),
            slot: 0,
            value,
            mode: Mode::Rename,
        });
        cx.notify();
    }
    fn choose_action(
        &mut self,
        slot: usize,
        action: Option<Action>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = &mut self.edit else { return };
        edit.store_input(cx);
        let Mode::Actions(actions, _) = &mut edit.mode else {
            return;
        };
        if let Some(value) = action {
            // Reselecting the action type must not erase the edited field.
            if matches!(value, Action::Text(_)) && matches!(actions[slot], Action::Text(_))
                || matches!(&value, Action::Shortcut(keys) if keys.is_empty())
                    && edit.custom_shortcut[slot]
            {
                return;
            }
            edit.custom_shortcut[slot] = custom_shortcut(&value);
            actions[slot] = value;
        }
        if edit.slot != slot || !matches!(actions[slot], Action::Macro(_)) {
            self.library.tag_filter.clear();
        }
        edit.slot = slot;
        let value = match &actions[slot] {
            Action::Text(t) | Action::Shortcut(t) => t.clone(),
            _ => String::new(),
        };
        edit.value.update(cx, |field, cx| {
            field.set_placeholder(
                if matches!(actions[slot], Action::Text(_)) {
                    "输入文字"
                } else {
                    shortcut::EMPTY
                },
                w,
                cx,
            );
            field.set_value(value, w, cx);
        });
        self.tools = Default::default();
        cx.notify();
    }
    pub(crate) fn close_mapping(&mut self, cx: &mut Context<Self>) {
        self.tools = Default::default();
        self.edit = None;
        self.diagram = None;
        self.confirm_reset = false;
        self.library.tag_filter.clear();
        cx.notify();
    }
    pub(crate) fn save_sheet(&mut self, cx: &mut Context<Self>) {
        if self
            .edit
            .as_ref()
            .is_some_and(|e| e.error(&self.settings, cx).is_some())
        {
            return;
        }
        let mut next = self.settings.clone();
        let mut voice = false;
        if self.confirm_reset {
            next.reset_active_profile();
        } else if let Some(edit) = &mut self.edit {
            edit.store_input(cx);
            match &edit.mode {
                Mode::Rename => {
                    next.profile_mut().name = edit.value.read(cx).value().trim().to_owned()
                }
                Mode::Actions(actions, _) => {
                    let b = self.settings.effective_binding(&edit.key);
                    for (i, (a, original)) in
                        actions.iter().zip([b.single, b.double, b.long]).enumerate()
                    {
                        if *a == original || backlight(next.remote(), &edit.key, i) {
                            continue;
                        }
                        if let Err(e) = set_action(&mut next, &edit.key, i, a.clone()) {
                            self.notices.error(e);
                            cx.notify();
                            return;
                        }
                    }
                }
                Mode::Voice(draft) => {
                    draft.apply(next.current_mut(), cx);
                    voice = true;
                }
            }
        }
        if voice && next.current().remote_mic && !self.settings.current().remote_mic {
            let Some(device) = self.selected_output() else {
                self.notices
                    .fault(NoticeSource::Receiver, "请先选择可用的接收设备。");
                cx.notify();
                return;
            };
            next.current_mut().audio_device = device.key.clone();
        }
        // Save validates the entire draft. Keep the editor and the live bindings
        // intact on failure, including the current audio connection.
        if let Err(e) = next.save(&self.path) {
            self.notices
                .fault(NoticeSource::MappingSave, format!("保存失败 · {e}"));
            cx.notify();
            return;
        }
        self.notices.resolve(NoticeSource::MappingSave);
        self.runtime.dirty = None;
        if voice && next.current() != self.settings.current() {
            // Cancellation can record additional usage. Leave it dirty for the
            // next flush and only replace the voice settings for this model.
            self.cancel_input(true);
            self.settings.current_mut().clone_from(next.current());
            self.runtime.reconnect(&self.settings, self.guide.as_ref());
        } else {
            self.settings = next;
        }
        self.runtime.refresh_shortcuts(&self.settings);
        self.close_mapping(cx);
    }
    fn edit_actions(
        &self,
        edit: &Edit,
        actions: &[Action; 3],
        filter: usize,
        cx: &Context<Self>,
    ) -> Div {
        let slot = edit.slot;
        let selected = if edit.custom_shortcut[slot] {
            &Action::Shortcut(String::new())
        } else {
            &actions[slot]
        };
        let choices = action_menu(&self.settings, selected, filter);
        let title = action_title(selected);
        let gestures = segments(cx).flex_1().children(
            self.settings
                .remote()
                .gesture_titles(&edit.key)
                .into_iter()
                .enumerate()
                .map(|(i, g)| {
                    segment("slot", i, g, slot == i, cx)
                        .role(Role::Button)
                        .aria_label(g)
                        .on_click(
                            cx.listener(move |this, _, w, cx| this.choose_action(i, None, w, cx)),
                        )
                        .test_support()
                }),
        );
        if backlight(self.settings.remote(), &edit.key, slot) {
            return column()
                .gap(px(16.))
                .child(editor_field("触发方式").child(gestures))
                .child(editor_field("执行动作").child(backlight_label()))
                .child(caption(
                    "长按可开关遥控器的按键背光。Windows 收不到长按信号，无法自定义此动作。",
                    cx,
                ));
        }
        let categories = segments(cx).flex_1().children(
            ["全部", "基本按键", "系统与媒体", "自定义"]
                .into_iter()
                .enumerate()
                .map(|(i, g)| {
                    segment("category", i, g, filter == i, cx)
                        .role(Role::Button)
                        .aria_label(g)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(Edit {
                                mode: Mode::Actions(_, f),
                                ..
                            }) = &mut this.edit
                            {
                                *f = i;
                            }
                            cx.notify();
                        }))
                        .test_support()
                }),
        );
        let picker = |id: &'static str, title: String, options: Vec<(String, Action)>| {
            library::shared_picker(
                Button::new(id).flex_1().h(px(24.)),
                title,
                options.into(),
                cx,
                move |this, action, w, cx| this.choose_action(slot, Some(action), w, cx),
            )
        };
        let mut panel = column()
            .gap(px(CONTROLS_GAP))
            .child(editor_field("执行动作").child(picker("choose-action", title, choices)))
            .when_some(action_note(selected), |p, note| {
                p.child(caption(note, cx).line_height(px(16.)))
            });
        if let Some(kind) = reference(selected) {
            let tags = &self.library.tag_filter;
            let (field, placeholder) = match kind {
                Reference::Macro => ("组合动作", "选择组合动作"),
                Reference::Phrase => ("常用语", "选择常用语"),
                Reference::App => ("应用", "选择应用"),
            };
            if kind == Reference::Macro {
                panel = panel.child(
                    editor_field("筛选标签").child(
                        row()
                            .flex_1()
                            .min_w(px(0.))
                            .child(self.tag_popover(None, cx)),
                    ),
                );
            }
            let mut options: Vec<_> = filtered_actions(&self.settings, tags)
                .into_iter()
                .filter(|(_, a)| reference(a) == Some(kind))
                .map(|(name, action)| {
                    let title = match &action {
                        Action::Macro(_) => self.settings.action_label(&action),
                        _ => name,
                    };
                    (title, action)
                })
                .collect();
            let matched = options.iter().find(|(_, a)| a == selected);
            let outside =
                kind == Reference::Macro && !needs_reference(selected) && matched.is_none();
            let title = if needs_reference(selected) {
                placeholder.to_owned()
            } else {
                matched
                    .map(|(name, _)| name.clone())
                    .unwrap_or_else(|| self.settings.action_label(selected))
            };
            let empty = options.is_empty();
            if outside {
                options.insert(0, (format!("{title}（当前已选）"), selected.clone()));
            }
            if kind != Reference::App {
                options.insert(
                    0,
                    (
                        placeholder.to_owned(),
                        if kind == Reference::Macro {
                            Action::Macro(String::new())
                        } else {
                            Action::Phrase(String::new())
                        },
                    ),
                );
            }
            panel = panel
                .child(editor_field(field).child(picker("choose-target", title, options)))
                .when(kind == Reference::Phrase, |p| {
                    p.child(
                        row().child(
                            Button::new("manage-phrases")
                                .link()
                                .xsmall()
                                .px_0()
                                .text_color(cx.theme().ring)
                                .sized_label("管理常用语", CAPTION_SIZE)
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.navigate(Page::Phrases, w, cx)
                                })),
                        ),
                    )
                })
                .when(empty && kind == Reference::Macro, |p| {
                    p.child(caption("这些标签下没有组合动作，请切换标签。", cx))
                })
                .when(outside, |p| {
                    p.child(caption(
                        "当前已选动作不在这些标签下，现有绑定保持不变。",
                        cx,
                    ))
                });
        }
        match selected {
            Action::Shortcut(_) if edit.custom_shortcut[slot] => {
                panel = panel.child(self.shortcut_binding(&edit.value, 0, cx))
            }
            Action::Text(_) => {
                panel = panel.child(
                    editor_field("输入文字").child(
                        div().flex_1().min_w(px(0.)).child(
                            Input::new(&edit.value)
                                .text_size(px(BODY_SIZE))
                                .aria_label("自定义操作"),
                        ),
                    ),
                )
            }
            _ => {}
        }
        column()
            .gap(px(16.))
            .child(editor_field("触发方式").child(gestures))
            .child(editor_field("动作分类").child(categories))
            .child(panel)
    }
    pub(crate) fn mapping_sheet(&self, cx: &Context<Self>) -> Option<Div> {
        let mut header = None;
        let mut width = 560.;
        let mut height = None;
        let mut form = column().p(px(PAGE_PADDING)).gap(px(16.));
        let mut footer = row()
            .border_t_1()
            .border_color(cx.theme().border)
            .px(px(PAGE_PADDING))
            .py(px(16.));
        let mut done = false;
        let error = self
            .edit
            .as_ref()
            .and_then(|edit| edit.error(&self.settings, cx));
        let renaming = matches!(self.edit.as_ref().map(|e| &e.mode), Some(Mode::Rename));
        if self.confirm_reset {
            let apps = self.bound_apps();
            let name = self.settings.profile_label(self.settings.profile());
            form = form
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.))
                        .child(format!("恢复「{name}」的默认映射？")),
                )
                .child("将覆盖此方案的自定义按键映射，且无法撤销。全局按键和语音快捷键保持不变。")
                .when(!apps.is_empty(), |d| {
                    d.child(format!(
                        "此方案已绑定：{}。恢复后对这些应用同时生效。",
                        app_names(&apps)
                    ))
                });
        } else {
            let edit = self.edit.as_ref()?;
            let key = edit.key.as_str();
            match &edit.mode {
                Mode::Voice(draft) => {
                    height = Some(560.);
                    header = Some(editor_header(
                        "options",
                        "语音键 · 语音模式".into(),
                        "固定语音触发 · 对当前遥控器的所有方案和应用生效".to_owned(),
                        cx,
                    ));
                    form = form.py(px(16.)).child(self.voice_cards(draft, cx));
                    footer = footer.py(px(12.));
                }
                Mode::Rename => {
                    width = 420.;
                    footer = row().px(px(PAGE_PADDING)).pb(px(PAGE_PADDING));
                    form = form
                        .pb(px(16.))
                        .child(
                            row()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(17.))
                                .child(Icon::new(Glyph::Pencil).size(px(18.)))
                                .child("重命名按键方案"),
                        )
                        .child(profile_name_field(&self.settings, &edit.value, error, cx));
                }
                Mode::Actions(actions, filter) => {
                    let slot = edit.slot;
                    let fixed = backlight(self.settings.remote(), key, slot);
                    let help = if fixed {
                        "遥控器内置功能".into()
                    } else if self.settings.current().globals.contains_key(key) {
                        "全局按键 · 对当前遥控器的所有方案和应用生效".to_owned()
                    } else {
                        format!(
                            "按键方案：{}",
                            self.settings.profile_label(self.settings.profile())
                        )
                    };
                    let (w, h) = action_sheet_size(&actions[slot]);
                    width = w;
                    let remote = self.settings.remote();
                    let name = mapping_name(remote, key);
                    let title = if remote.gesture_titles(key) == GESTURES {
                        format!("{name} · {}", GESTURES[slot])
                    } else {
                        name.to_owned()
                    };
                    height = Some(if fixed { 320. } else { h });
                    header = Some(editor_header(key, title, help, cx));
                    form = form.child(self.edit_actions(edit, actions, *filter, cx));
                    if fixed {
                        let b = self.settings.effective_binding(key);
                        done = actions[0] == b.single && actions[1] == b.double;
                    } else {
                        footer = footer.child(
                            Button::new("clear-action")
                                .small()
                                .body_label("清除动作")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.choose_action(slot, Some(Action::Disabled), w, cx)
                                })),
                        );
                    }
                }
            }
        }
        let buttons = footer
            .flex_shrink_0()
            .when_some(error.filter(|_| !renaming), |d, message| {
                d.child(caption(message, cx))
            })
            .child(div().flex_1())
            .child(
                Button::new("dismiss-sheet")
                    .small()
                    .body_label("取消")
                    .on_click(cx.listener(|this, _, _, cx| this.close_mapping(cx))),
            )
            .child(
                Button::new("save-sheet")
                    .small()
                    .disabled(error.is_some())
                    .map(|button| {
                        if self.confirm_reset {
                            button.danger()
                        } else {
                            button.primary()
                        }
                    })
                    .body_label(if self.confirm_reset {
                        "恢复当前方案"
                    } else if done {
                        "完成"
                    } else {
                        "保存"
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.save_sheet(cx))),
            );
        Some(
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
                        .id("mapping-sheet")
                        .role(Role::Dialog)
                        .aria_label(if self.confirm_reset {
                            "恢复当前方案"
                        } else if renaming {
                            "重命名按键方案"
                        } else {
                            "编辑按键映射"
                        })
                        .tab_group()
                        .w(px(width))
                        .when_some(height, |d, h| d.h(px(h)))
                        .max_h(relative(0.95))
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .rounded(px(20.))
                        .bg(panel_bg(cx))
                        .border_1()
                        .border_color(cx.theme().foreground.opacity(0.14))
                        .shadow_lg()
                        .children(header)
                        .child(
                            div()
                                .overflow_y_scrollbar()
                                .id("mapping-form")
                                .min_h(px(0.))
                                .when(height.is_some(), |d| d.flex_1())
                                .child(form),
                        )
                        .child(buttons),
                ),
        )
    }
}

fn editor_header(key: &str, title: String, help: String, cx: &App) -> Div {
    row()
        .flex_shrink_0()
        .gap(px(CONTROLS_GAP))
        .border_b_1()
        .border_color(cx.theme().border)
        .px(px(PAGE_PADDING))
        .py(px(if key == "options" { 16. } else { PAGE_PADDING }))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(44.))
                .rounded(px(6.))
                .bg(cx.theme().primary.opacity(0.1))
                .text_color(cx.theme().ring)
                .child(symbol(key).size(px(22.))),
        )
        .child(
            column()
                .flex_1()
                .min_w(px(0.))
                .gap(px(5.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.))
                        .line_height(px(22.))
                        .child(title),
                )
                .child(
                    caption(help, cx)
                        .text_size(px(BODY_SIZE))
                        .line_height(px(17.))
                        .truncate(),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_shortcut_is_distinct_from_a_preset_in_each_filter() {
        let settings = Settings::default();
        let preset = Action::Shortcut("Ctrl+C".into());
        let draft = Action::Shortcut(String::new());
        assert!(!custom_shortcut(&preset));
        assert!(custom_shortcut(&draft));
        assert!(custom_shortcut(&Action::Shortcut("Ctrl+F17".into())));
        let all = action_menu(&settings, &preset, 0);
        assert_eq!(all[1], (shortcut::ACTION_NAME.to_owned(), draft.clone()));
        assert_eq!(all.iter().filter(|(_, a)| a == &preset).count(), 1);
        assert_eq!(card_title(&settings, &preset), "复制 (Ctrl+C)");
        assert_eq!(card_title(&settings, &Action::SwitchApp), "切换应用");
        assert_eq!(card_title(&settings, &Action::RapidDelete), "快速删除");
        for i in 0..4 {
            assert!(
                action_menu(&settings, &draft, i)
                    .iter()
                    .any(|(_, a)| a == &draft)
            );
        }
    }

    #[test]
    fn edits_in_other_gestures_still_prevent_saving_an_incomplete_draft() {
        let mut actions = [
            Action::Disabled,
            Action::Text("".into()),
            Action::Shortcut("Enter".into()),
        ];
        assert_eq!(action_error(&actions, 1, "已填"), None);
        assert_eq!(
            action_error(&actions, 2, "Enter"),
            Some("请为所选触发方式输入文字。")
        );
        actions[1] = Action::Disabled;
        assert_eq!(
            action_error(&actions, 2, "Ctrl+"),
            Some("请为所选触发方式设置快捷键。")
        );
    }

    #[test]
    fn an_action_type_has_one_row_and_keeps_the_current_reference_across_filters() {
        let settings = Settings::default();
        for action in [
            Action::Macro(settings.macros[0].id.clone()),
            Action::Phrase(settings.phrases[0].id.clone()),
            Action::PhraseEnglish(settings.phrases[0].id.clone()),
            Action::OpenApp(settings.apps[0].exe.clone()),
        ] {
            for filter in 0..4 {
                let menu = action_menu(&settings, &action, filter);
                let targets: Vec<_> = menu
                    .iter()
                    .filter(|(_, a)| reference(a) == reference(&action))
                    .collect();
                assert_eq!(targets.len(), 1);
                assert_eq!(targets[0].1, action);
                assert!(!needs_reference(&targets[0].1));
            }
        }
    }

    #[test]
    fn new_reference_types_require_an_explicit_target_before_saving() {
        let menu = action_menu(&Settings::default(), &Action::Disabled, 3);
        let targets: Vec<_> = menu
            .iter()
            .filter(|(_, a)| reference(a).is_some())
            .collect();
        assert_eq!(targets.len(), 3);
        assert!(targets.iter().all(|(_, a)| needs_reference(a)));
        assert!(!needs_reference(&Action::Disabled));
    }

    #[test]
    fn action_editor_tracks_the_selected_action() {
        let shortcut = Action::Shortcut("Ctrl+Alt+V".into());
        let action = Action::Macro("previous".into());
        assert_eq!(action_sheet_size(&shortcut), (560., 420.));
        assert_eq!(action_sheet_size(&action), (560., 460.));
    }
}
