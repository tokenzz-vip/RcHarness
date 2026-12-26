use super::*;
use gpui_kit::component::input::{Input, InputState};
use library::picker;

pub(super) struct Edit {
    key: String,
    slot: usize,
    text: bool,
    value: Entity<InputState>,
    recording: bool,
}

const GESTURES: [&str; 3] = ["单击", "双击", "长按"];

pub(super) fn action_choices(s: &Settings) -> Vec<(String, Action)> {
    filtered_actions(s, &[])
}

fn filtered_actions(s: &Settings, filter: &[String]) -> Vec<(String, Action)> {
    use Action::*;
    let mut actions = vec![Disabled];
    for key in [
        "Enter",
        "Esc",
        "Backspace",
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
        RapidDelete,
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
                    "例如 Ctrl+Shift+N"
                })
                .default_value(initial)
        });
        self.edit = Some(Edit {
            key,
            slot,
            text,
            value,
            recording: false,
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
        if let Some(edit) = &mut self.edit
            && edit.recording
        {
            cx.stop_propagation();
            w.prevent_default();
            if event.is_held {
                return;
            }
            if let Some(keys) = shortcut(event) {
                edit.value
                    .update(cx, |value, cx| value.set_value(keys, w, cx));
                edit.recording = false;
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
            next.current_mut().voice_shortcut = value.trim().into();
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
        self.edit = None;
        self.settings = next;
        self.save(cx);
    }

    pub(super) fn editing(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let edit = self.edit.as_ref()?;
        let name = if edit.key == "options" {
            "语音快捷键".to_owned()
        } else {
            format!("{} · {}", key_name(&edit.key), GESTURES[edit.slot])
        };
        Some(
            row()
                .bg(cx.theme().muted)
                .rounded_lg()
                .p_3()
                .child(name)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(Input::new(&edit.value).aria_label("自定义操作")),
                )
                .when(!edit.text, |el| {
                    el.child(
                        Button::new("record")
                            .small()
                            .label(if edit.recording {
                                "请按下快捷键"
                            } else {
                                "录制"
                            })
                            .on_click(cx.listener(|this, _, w, cx| {
                                if let Some(edit) = this.edit.as_mut() {
                                    edit.recording = !edit.recording;
                                }
                                this.focus.focus(w, cx);
                                cx.notify();
                            })),
                    )
                })
                .child(
                    Button::new("discard-edit")
                        .small()
                        .label("取消")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.edit = None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("save-edit")
                        .small()
                        .primary()
                        .label("保存")
                        .on_click(cx.listener(|this, _, _, cx| this.commit_edit(cx))),
                )
                .into_any_element(),
        )
    }

    pub(super) fn mapping(&self, cx: &Context<Self>) -> AnyElement {
        let s = &self.settings;
        let r = s.current();
        let t = cx.theme();
        let mut actions = filtered_actions(s, &self.library.tag_filter);
        actions.insert(1, ("自定义快捷键…".into(), Action::Shortcut(String::new())));
        actions.insert(2, ("自定义文字…".into(), Action::Text(String::new())));
        let actions: std::rc::Rc<[(String, Action)]> = actions.into();
        let title = row()
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("按键映射"),
            )
            .child(div().flex_1())
            .child(picker(
                "active",
                s.profile_label(s.profile()),
                r.profiles
                    .iter()
                    .map(|p| (s.profile_label(p), p.id.clone()))
                    .collect(),
                cx,
                |this, id, _, cx| {
                    this.edit = None;
                    this.confirm_reset = false;
                    this.settings.current_mut().active_profile = id;
                    this.save(cx);
                },
            ))
            .child(
                Button::new("reset")
                    .small()
                    .label("恢复方案默认值")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.confirm_reset = !this.confirm_reset;
                        cx.notify();
                    })),
            );
        let mut page = column().child(title).child(
            row()
                .child(caption(
                    "点击动作更换或录制快捷键。全局按键对所有方案生效。",
                    cx,
                ))
                .child(div().flex_1())
                .child(
                    Button::new("filter")
                        .small()
                        .ghost()
                        .label(if self.show_filters {
                            "收起筛选"
                        } else {
                            "筛选组合动作"
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_filters = !this.show_filters;
                            if !this.show_filters {
                                this.library.tag_filter.clear();
                            }
                            cx.notify();
                        })),
                ),
        );
        if self.show_filters {
            page = page.child(self.tag_buttons(None, cx));
        }
        if self.confirm_reset {
            page =
                page.child(
                    row()
                        .rounded_lg()
                        .p_3()
                        .bg(t.muted)
                        .child(div().flex_1().child("重置当前方案？全局按键将保留。"))
                        .child(Button::new("cancel-reset").small().label("取消").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.confirm_reset = false;
                                cx.notify();
                            }),
                        ))
                        .child(
                            Button::new("confirm-reset")
                                .small()
                                .primary()
                                .label("确认重置")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.reset_active_profile();
                                    this.confirm_reset = false;
                                    this.edit = None;
                                    this.save(cx);
                                })),
                        ),
                );
        }
        let mut table = column()
            .gap_0()
            .rounded_lg()
            .border_1()
            .border_color(t.border)
            .child(
                row()
                    .bg(t.muted.opacity(0.6))
                    .h_10()
                    .px_3()
                    .child(caption("按键", cx).w(px(88.)))
                    .children(GESTURES.map(|label| caption(label, cx).flex_1()))
                    .child(caption("作用域", cx).w(px(64.))),
            );
        for (i, key) in s.remote().inputs.iter().enumerate() {
            let active = self.runtime.last_key.is_some_and(|(last, _)| key == last);
            let mut line = row()
                .px_3()
                .h_11()
                .border_t_1()
                .border_color(t.border)
                .when(active, |el| el.bg(rgb(0x35c759).opacity(0.16)))
                .child(div().w(px(88.)).child(key_name(key).to_owned()));
            if key == "options" {
                line = line
                    .child(div().flex_1().child(caption(
                        format!(
                            "{}  ·  {}",
                            r.voice_shortcut,
                            if r.voice_toggle {
                                "点按切换"
                            } else {
                                "按住说话"
                            }
                        ),
                        cx,
                    )))
                    .child(
                        Button::new("voice-edit")
                            .small()
                            .label("语音设置")
                            .on_click(
                                cx.listener(|this, _, w, cx| {
                                    this.navigate(Page::Connection, w, cx)
                                }),
                            ),
                    );
            } else {
                let b = s.effective_binding(key);
                for (slot, action) in [b.single, b.double, b.long].iter().enumerate() {
                    let cell = div().flex_1().min_w(px(0.)).overflow_hidden();
                    if slot != 0 && s.remote().single_only(key) {
                        line = line.child(cell.child(caption("仅单击", cx)));
                    } else {
                        let name = key.clone();
                        let mut label = s.action_label(action);
                        // Preserve the operation or chat number in narrow cells.
                        if matches!(action, Action::Macro(_))
                            && label.chars().count() > 12
                            && let Some((app, description)) = label.split_once('-')
                            && s.apps.iter().any(|a| a.name == app)
                        {
                            label = description.to_owned();
                        }
                        line = line.child(cell.child(library::shared_picker(
                            ("map", i * 3 + slot),
                            label,
                            actions.clone(),
                            cx,
                            move |this, value, w, cx| match &value {
                                Action::Shortcut(v) | Action::Text(v) if v.is_empty() => {
                                    this.start_edit(
                                        name.clone(),
                                        slot,
                                        matches!(value, Action::Text(_)),
                                        w,
                                        cx,
                                    )
                                }
                                _ => {
                                    this.edit = None;
                                    set_action(&mut this.settings, name.clone(), slot, value);
                                    this.save(cx);
                                }
                            },
                        )));
                    }
                }
                let name = key.clone();
                let global = r.globals.contains_key(key);
                line = line.child(
                    Button::new(("global", i))
                        .small()
                        .w(px(64.))
                        .label(if global { "全局" } else { "方案" })
                        .when(global, |b| b.primary())
                        .tooltip("切换为全局时，冲突的鼠标按键将清空")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.edit = None;
                            let binding = this.settings.effective_binding(&name);
                            let current = this.settings.current_mut();
                            if current.globals.remove(&name).is_none() {
                                current.globals.insert(name.clone(), binding);
                                current.clear_mouse_conflicts();
                            }
                            this.save(cx);
                        })),
                );
            }
            table = table.child(line);
            if self.edit.as_ref().is_some_and(|e| e.key == *key) {
                table = table.children(self.editing(cx));
            }
        }
        page.child(table).into_any_element()
    }
}
