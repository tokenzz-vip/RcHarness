use super::*;

pub(super) struct Editor {
    index: Option<usize>,
    name: Entity<InputState>,
    pub(super) tags: Vec<String>,
    draft: Draft,
}

enum Draft {
    Profile {
        copy: Option<usize>,
    },
    App {
        exe: Entity<InputState>,
        running: Vec<String>,
    },
    Phrase {
        text: Entity<TextareaState>,
        title2: Entity<InputState>,
        text2: Entity<TextareaState>,
    },
    Macro(Vec<StepFields>),
}

fn input(
    text: &str,
    placeholder: &'static str,
    w: &mut Window,
    cx: &mut Context<Dashboard>,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(w, cx)
            .placeholder(placeholder)
            .default_value(text.to_owned())
    })
}

fn textarea(text: &str, w: &mut Window, cx: &mut Context<Dashboard>) -> Entity<TextareaState> {
    cx.new(|cx| {
        TextareaState::new(w, cx)
            .rows(3)
            .default_value(text.to_owned())
    })
}

fn field(label: &'static str, value: impl IntoElement, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .w_full()
        .flex_shrink_0()
        .min_w(px(0.))
        .child(caption(label, cx))
        .child(value)
}

fn phrase_content(
    label: &'static str,
    text: &Entity<TextareaState>,
    cx: &Context<Dashboard>,
) -> Div {
    let source = text.clone();
    column()
        .gap_1()
        .child(
            row().justify_between().child(caption(label, cx)).child(
                Button::new(label)
                    .small()
                    .ghost()
                    .label("复制")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let value = source.read(cx).value().to_string();
                        if value.is_empty() {
                            this.status = "没有可复制的内容".into();
                        } else {
                            cx.write_to_clipboard(ClipboardItem::new_string(value));
                            this.status = "已复制常用语内容".into();
                        }
                        cx.notify();
                    })),
            ),
        )
        .child(Textarea::new(text).aria_label(label).h(px(90.)))
}

pub(super) fn fresh_id<'a>(
    kind: &str,
    ids: impl Iterator<Item = &'a str>,
    undo: &UndoHistory,
) -> String {
    let used = ids.collect::<std::collections::HashSet<_>>();
    (1..)
        .map(|number| format!("{kind}-{number}"))
        .find(|candidate| !used.contains(candidate.as_str()) && !undo.reserves(candidate))
        .unwrap()
}

impl Dashboard {
    pub(super) fn edit_item(
        &mut self,
        index: Option<usize>,
        copy: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let settings = &self.settings;
        let mut name = String::new();
        let mut tags = vec![];
        let draft = match self.page {
            Page::Profiles => {
                if let Some(i) = index {
                    name = settings.current().profiles[i].name.clone();
                    if copy {
                        name.push_str(" 副本");
                    }
                }
                Draft::Profile {
                    copy: index.filter(|_| copy),
                }
            }
            Page::Apps => Draft::App {
                exe: input("", "例如 Code.exe", w, cx),
                running: self.running_apps(),
            },
            Page::Phrases => {
                let phrase = index.map(|i| &settings.phrases[i]);
                if let Some(phrase) = phrase {
                    name = phrase.title.clone();
                }
                Draft::Phrase {
                    text: textarea(phrase.map_or("", |p| p.text.as_str()), w, cx),
                    title2: input(
                        phrase.map_or("", |p| p.english_title.as_str()),
                        "可选",
                        w,
                        cx,
                    ),
                    text2: textarea(phrase.map_or("", |p| p.english_text.as_str()), w, cx),
                }
            }
            Page::Macros => {
                let steps = if let Some(i) = index {
                    let item = &settings.macros[i];
                    tags = item.tags.clone();
                    name = item.name.clone();
                    item.steps
                        .iter()
                        .map(|s| StepFields::new(s.action.clone(), s.delay_ms, w, cx))
                        .collect()
                } else {
                    tags = if self.library.tag_filter.is_empty() {
                        general_tags()
                    } else {
                        self.library.tag_filter.clone()
                    };
                    vec![StepFields::blank(w, cx)]
                };
                Draft::Macro(steps)
            }
            _ => return,
        };
        self.library.deleting = None;
        self.library.assigning = None;
        self.library.editor = Some(Editor {
            index: index.filter(|_| !copy),
            name: input(&name, "输入名称", w, cx),
            tags,
            draft,
        });
        cx.notify();
    }

    fn apply_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.library.editor else {
            return;
        };
        let mut next = self.settings.clone();
        if let Err(message) = editor.apply(&mut next, &self.undo, cx) {
            self.status = message;
            cx.notify();
            return;
        }
        let added = editor.index.is_none();
        self.save_library(next, cx);
        if added && self.library.editor.is_none() {
            self.library
                .search
                .update(cx, |field, cx| field.set_value("", w, cx));
        }
    }

    fn change_steps(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Vec<StepFields>, &mut Context<Self>),
    ) {
        if let Some(Editor {
            draft: Draft::Macro(steps),
            ..
        }) = &mut self.library.editor
        {
            change(steps, cx);
            cx.notify();
        }
    }
}

impl Editor {
    fn apply(&self, settings: &mut Settings, undo: &UndoHistory, cx: &App) -> Result<(), String> {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() && !matches!(self.draft, Draft::App { .. }) {
            return Err("请填写名称".into());
        }
        match &self.draft {
            Draft::Profile { copy } => {
                if let Some(i) = self.index {
                    settings.current_mut().profiles[i].name = name;
                } else {
                    let profiles = &settings.current().profiles;
                    let id = fresh_id("profile", profiles.iter().map(|p| p.id.as_str()), undo);
                    let profile = if let Some(i) = copy {
                        Profile {
                            id,
                            name,
                            ..profiles[*i].clone()
                        }
                    } else {
                        Profile::new(id, name, settings.remote())
                    };
                    let current = settings.current_mut();
                    current.active_profile = profile.id.clone();
                    current.profiles.push(profile);
                }
            }
            Draft::App { exe, .. } => {
                let exe = exe.read(cx).value().trim().to_owned();
                if !valid_exe(&exe) {
                    return Err("请填写应用的进程名，如 Code.exe".into());
                }
                if let Some(app) = settings
                    .apps
                    .iter_mut()
                    .find(|a| a.exe.eq_ignore_ascii_case(&exe))
                {
                    app.enabled = true;
                } else {
                    let name = if name.is_empty() { exe.clone() } else { name };
                    settings.apps.push(AppBinding {
                        exe,
                        name,
                        enabled: true,
                        profiles: Default::default(),
                    });
                }
            }
            Draft::Phrase {
                text,
                title2,
                text2,
            } => {
                let id = match self.index {
                    Some(i) => settings.phrases[i].id.clone(),
                    None => fresh_id(
                        "phrase",
                        settings.phrases.iter().map(|p| p.id.as_str()),
                        undo,
                    ),
                };
                let phrase = Phrase {
                    id,
                    title: name,
                    text: text.read(cx).value().to_string(),
                    english_title: title2.read(cx).value().trim().to_owned(),
                    english_text: text2.read(cx).value().to_string(),
                };
                if let Some(i) = self.index {
                    settings.phrases[i] = phrase;
                } else {
                    settings.phrases.insert(0, phrase);
                }
            }
            Draft::Macro(fields) => {
                if settings.macros.iter().enumerate().any(|(i, m)| {
                    Some(i) != self.index && m.name.trim().to_lowercase() == name.to_lowercase()
                }) {
                    return Err("组合动作名称已存在，请换一个名称".into());
                }
                let steps = fields
                    .iter()
                    .enumerate()
                    .map(|(i, row)| {
                        row.step(cx)
                            .map_err(|message| format!("第 {} 步{message}", i + 1))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(i) = self.index {
                    let item = &mut settings.macros[i];
                    item.name = name;
                    item.tags = self.tags.clone();
                    item.steps = steps;
                } else {
                    let id = fresh_id("macro", settings.macros.iter().map(|m| m.id.as_str()), undo);
                    settings.macros.insert(
                        0,
                        Macro {
                            id,
                            name,
                            tags: self.tags.clone(),
                            steps,
                        },
                    );
                }
            }
        }
        Ok(())
    }

    pub(super) fn render(&self, dashboard: &Dashboard, cx: &Context<Dashboard>) -> Div {
        let mut form = column()
            .p_4()
            .border_1()
            .border_color(cx.theme().border)
            .rounded_lg();
        let name = Input::new(&self.name).aria_label("名称");
        match &self.draft {
            Draft::Profile { copy } => {
                let label = if copy.is_some() {
                    "副本名称"
                } else {
                    "方案名称"
                };
                form = form.child(field(label, name, cx));
            }
            Draft::App { exe, running } => {
                let choices = running.iter().map(|s| (s.clone(), s.clone())).collect();
                let select = picker(
                    "running-apps",
                    "从运行中选择",
                    choices,
                    cx,
                    |this, value, w, cx| {
                        if let Some(Editor {
                            draft: Draft::App { exe, .. },
                            ..
                        }) = &this.library.editor
                        {
                            exe.update(cx, |field, cx| field.set_value(value, w, cx));
                        }
                    },
                );
                form = form
                    .child(field("应用名称（可选）", name, cx))
                    .child(caption("进程名", cx))
                    .child(
                        row()
                            .child(div().flex_1().child(Input::new(exe).aria_label("进程名")))
                            .child(select),
                    )
                    .child(caption(
                        "添加后可选择该应用的键位方案。重复添加会重新启用原有应用。",
                        cx,
                    ));
            }
            Draft::Phrase {
                text,
                title2,
                text2,
            } => {
                form = form
                    .child(field("标题", name, cx))
                    .child(phrase_content("内容 1", text, cx))
                    .child(field(
                        "第二组标题",
                        Input::new(title2).aria_label("第二组标题"),
                        cx,
                    ))
                    .child(phrase_content("内容 2（可选）", text2, cx));
            }
            Draft::Macro(steps) => {
                let mut choices = step_choices(&dashboard.settings);
                if let Some(i) = self.index {
                    let own = &dashboard.settings.macros[i].id;
                    choices.retain(|(_, action)| !matches!(action,Action::Macro(id) if id==own));
                }
                let choices: Rc<[_]> = choices.into();
                form = form
                    .child(field("组合动作名称", name, cx))
                    .child(dashboard.tag_buttons(Some(&self.tags), cx))
                    .child(caption(
                        format!(
                            "每步等待 0–60,000 毫秒。嵌套组合动作展开后最多 {MAX_MACRO_STEPS} 步。"
                        ),
                        cx,
                    ))
                    .children(
                        steps
                            .iter()
                            .enumerate()
                            .map(|(i, row)| row.render(i, steps.len(), choices.clone(), cx)),
                    )
                    .child(
                        row().child(
                            Button::new("add-step")
                                .label("添加步骤")
                                .disabled(steps.len() >= MAX_MACRO_STEPS)
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.change_steps(cx, |steps, cx| {
                                        steps.push(StepFields::blank(w, cx))
                                    });
                                })),
                        ),
                    );
            }
        }
        form.child(
            row()
                .justify_end()
                .child(Button::new("discard").label("取消").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.library.editor = None;
                        cx.notify();
                    },
                )))
                .child(
                    Button::new("commit")
                        .primary()
                        .label("保存")
                        .on_click(cx.listener(|this, _, w, cx| this.apply_editor(w, cx))),
                ),
        )
    }
}

fn step_choices(settings: &Settings) -> Vec<(String, Action)> {
    let mut choices = vec![
        ("快捷键".into(), Action::Shortcut(String::new())),
        ("输入文字".into(), Action::Text(String::new())),
    ];
    choices.extend(action_choices(settings).into_iter().filter(|(_, action)| {
        action.can_be_step() && !matches!(action, Action::Text(_) | Action::Shortcut(_))
    }));
    choices
}

enum StepInput {
    Shortcut(Entity<InputState>),
    Text(Entity<TextareaState>),
    Other(Action),
}

impl StepInput {
    fn new(action: Action, w: &mut Window, cx: &mut Context<Dashboard>) -> Self {
        match action {
            Action::Shortcut(keys) => Self::Shortcut(input(&keys, "例如 Ctrl+C", w, cx)),
            Action::Text(text) => Self::Text(textarea(&text, w, cx)),
            other => Self::Other(other),
        }
    }
}

struct StepFields {
    input: StepInput,
    delay: Entity<InputState>,
}

impl StepFields {
    fn blank(w: &mut Window, cx: &mut Context<Dashboard>) -> Self {
        Self::new(Action::Shortcut(String::new()), 0, w, cx)
    }

    fn new(action: Action, delay: u64, w: &mut Window, cx: &mut Context<Dashboard>) -> Self {
        Self {
            input: StepInput::new(action, w, cx),
            delay: input(&delay.to_string(), "毫秒", w, cx),
        }
    }

    fn step(&self, cx: &App) -> Result<Step, &'static str> {
        let action = match &self.input {
            StepInput::Shortcut(field) => {
                let value = field.read(cx).value();
                if !valid_shortcut(value.trim()) {
                    return Err("的快捷键无效，请使用 Ctrl+C 等格式");
                }
                Action::Shortcut(value.trim().to_owned())
            }
            StepInput::Text(field) => {
                let value = field.read(cx).value();
                if value.is_empty() {
                    return Err("的文字不能为空");
                }
                Action::Text(value.to_string())
            }
            StepInput::Other(action) => action.clone(),
        };
        let delay_ms = self
            .delay
            .read(cx)
            .value()
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|n| *n <= 60_000)
            .ok_or("的等待时间应为 0 到 60000 毫秒")?;
        Ok(Step { action, delay_ms })
    }

    fn render(
        &self,
        i: usize,
        count: usize,
        choices: Rc<[(String, Action)]>,
        cx: &Context<Dashboard>,
    ) -> Div {
        let label = match &self.input {
            StepInput::Shortcut(_) => "快捷键".to_owned(),
            StepInput::Text(_) => "输入文字".to_owned(),
            StepInput::Other(action) => choices
                .iter()
                .find(|(_, a)| a == action)
                .map(|(label, _)| label.clone())
                .unwrap_or_else(|| action.label()),
        };
        let select = shared_picker(
            ("step", i),
            label,
            choices,
            cx,
            move |this, action, w, cx| {
                this.change_steps(cx, |steps, cx| {
                    let current = &mut steps[i].input;
                    if !matches!(
                        (&*current, &action),
                        (StepInput::Text(_), Action::Text(_))
                            | (StepInput::Shortcut(_), Action::Shortcut(_))
                    ) {
                        *current = StepInput::new(action, w, cx);
                    }
                });
            },
        );
        let group = column().p_3().rounded_md().bg(cx.theme().muted).child(
            row()
                .child(caption(format!("{:02}", i + 1), cx))
                .child(select)
                .child(div().flex_1())
                .child(caption("等待", cx))
                .child(
                    div()
                        .w(px(80.))
                        .child(Input::new(&self.delay).small().aria_label("等待毫秒数")),
                )
                .child(caption("毫秒", cx))
                .child(
                    Button::new(("step-up", i))
                        .small()
                        .ghost()
                        .label("上移")
                        .disabled(i == 0)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change_steps(cx, |steps, _| steps.swap(i, i - 1))
                        })),
                )
                .child(
                    Button::new(("step-down", i))
                        .small()
                        .ghost()
                        .label("下移")
                        .disabled(i + 1 == count)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change_steps(cx, |steps, _| steps.swap(i, i + 1))
                        })),
                )
                .child(
                    Button::new(("step-delete", i))
                        .small()
                        .ghost()
                        .label("移除")
                        .disabled(count == 1)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change_steps(cx, |steps, _| {
                                steps.remove(i);
                            })
                        })),
                ),
        );
        match &self.input {
            StepInput::Shortcut(keys) => group.child(
                row()
                    .child(caption("快捷键", cx))
                    .child(div().flex_1().child(Input::new(keys).aria_label("快捷键"))),
            ),
            StepInput::Text(text) => {
                group.child(Textarea::new(text).aria_label("输入文字").h(px(84.)))
            }
            StepInput::Other(_) => group,
        }
    }
}
