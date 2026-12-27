use super::*;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};

pub(super) struct Editor {
    pub(super) index: Option<usize>,
    name: Entity<InputState>,
    pub(super) tags: Vec<String>,
    draft: Draft,
    pub(super) error: Option<String>,
    scroll: gpui_kit::ScrollHandle,
}

enum Draft {
    Profile { copy: Option<usize> },
    App { exe: Entity<InputState> },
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
            },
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
                    name = fresh_macro_name(&settings.macros);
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
        self.library.expanded_tags = false;
        let name = input(&name, "输入名称", w, cx);
        if self.page == Page::Macros {
            cx.subscribe(&name, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
        }
        self.library.editor = Some(Editor {
            index: index.filter(|_| !copy),
            name,
            error: None,
            tags,
            draft,
            scroll: Default::default(),
        });
        cx.notify();
    }

    fn pick_exe_name(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Editor {
            draft: Draft::App { exe },
            ..
        }) = &self.library.editor
        else {
            return;
        };
        let target = exe.downgrade();
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 Windows 应用程序 (.exe)".into()),
        });
        self.backup_task = Some(cx.spawn_in(w, async move |view, cx| {
            let name = match dialog.await {
                Ok(Ok(Some(files))) => files
                    .first()
                    .and_then(|p| p.file_name())
                    .and_then(|file| file.to_str())
                    .filter(|name| valid_exe(name))
                    .map(str::to_owned),
                Ok(Ok(None)) => return,
                _ => None,
            };
            let _ = view.update_in(cx, |this, w, cx| {
                let Some(exe) = target.upgrade() else { return };
                if let Some(name) = name {
                    exe.update(cx, |field, cx| field.set_value(name, w, cx));
                } else {
                    this.status = "请选择有效的 .exe 应用程序文件".into();
                }
                cx.notify();
            });
        }));
    }

    fn apply_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.tools = Default::default();
        let Some(editor) = &self.library.editor else {
            return;
        };
        let mut next = self.settings.clone();
        if let Err(message) = editor.apply(&mut next, &self.undo, true, cx) {
            self.status = message;
            cx.notify();
            return;
        }
        let index = editor.index;
        self.save_library(next, cx);
        if self.library.editor.is_some() {
            return;
        }
        if index.is_none() {
            self.library
                .search
                .update(cx, |field, cx| field.set_value("", w, cx));
        }
        if self.page == Page::Profiles {
            self.library.profile_preview =
                Some(index.unwrap_or(self.settings.current().profiles.len() - 1));
        } else if self.page == Page::Macros {
            self.edit_item(Some(index.unwrap_or(0)), false, w, cx);
        }
    }

    // A macro name is a separate draft. Step and tag changes commit as soon
    // as all fields are valid, leaving the last runnable version intact.
    pub(super) fn store_macro(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.library.editor.as_mut() else {
            return;
        };
        if !matches!(editor.draft, Draft::Macro(_)) {
            return;
        }
        let mut next = self.settings.clone();
        if let Err(error) = editor
            .apply(&mut next, &self.undo, false, cx)
            .and_then(|_| next.validate())
        {
            editor.error = Some(error);
        } else {
            if editor.index.is_none() {
                editor.index = Some(0);
                self.library.list.scroll_to_top_of_item(0);
            }
            editor.error = None;
            if next.macros != self.settings.macros {
                self.settings = next;
                self.runtime.dirty.get_or_insert_with(Instant::now);
            }
        }
        cx.notify();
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
            self.tools = Default::default();
            change(steps, cx);
            self.store_macro(cx);
        }
    }

    pub(super) fn change_step_filter(
        &mut self,
        i: usize,
        change: impl FnOnce(&mut Vec<String>),
        cx: &mut Context<Self>,
    ) {
        self.change_steps(cx, |steps, _| {
            if let Some(step) = steps.get_mut(i) {
                change(&mut step.filter);
            }
        });
    }
}

impl Editor {
    fn apply(
        &self,
        settings: &mut Settings,
        undo: &UndoHistory,
        commit_name: bool,
        cx: &App,
    ) -> Result<(), String> {
        let name = if !commit_name && let Some(i) = self.index {
            settings.macros[i].name.clone()
        } else {
            self.name.read(cx).value().trim().to_owned()
        };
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
        let mut form = column().gap_4();
        let name = title_input(&self.name, "名称");
        match &self.draft {
            Draft::Profile { copy } => {
                let label = if copy.is_some() {
                    "副本名称"
                } else {
                    "方案名称"
                };
                form = form
                    .child(heading(label).text_size(px(17.)).line_height(px(21.)))
                    .child(name.min_h(px(32.)).max_h(px(32.)));
            }
            Draft::App { exe } => {
                let choices = dashboard
                    .runtime
                    .running
                    .iter()
                    .map(|s| (s.clone(), s.clone()))
                    .collect();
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
                            .child(div().flex_1().min_w(px(0.)).child(title_input(exe, "进程名")))
                            .child(select)
                            .child(Button::new("exe-name").small().body_label("从文件选择")
                                .on_click(cx.listener(|this, _, w, cx| this.pick_exe_name(w, cx)))),
                    )
                    .child(caption(
                        "仅按文件名匹配，不保存路径。要允许启动程序，请在添加后选择启动文件。重复添加会保留绑定并重新启用。",
                        cx,
                    ));
            }
            Draft::Macro(steps) => {
                let choices: Rc<[_]> = step_choices(&dashboard.settings, self.index).into();
                form = form
                    .child(row().child(div().flex_1().min_w(px(0.)).child(name)).when(
                        self.index.is_some_and(|i| {
                            dashboard.settings.macros[i].name != self.name.read(cx).value().trim()
                        }),
                        |d| {
                            d.child(
                                action_button("save-name", "保存名称").on_click(
                                    cx.listener(|this, _, w, cx| this.apply_editor(w, cx)),
                                ),
                            )
                        },
                    ))
                    .child(
                        row()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("标签"))
                            .child(
                                Button::new("macro-tags")
                                    .small()
                                    .flex_1()
                                    .h(px(28.))
                                    .dropdown_caret(true)
                                    .body_label(if self.tags.is_empty() {
                                        "无标签".to_owned()
                                    } else {
                                        dashboard
                                            .settings
                                            .tags()
                                            .filter(|t| self.tags.contains(&t.id))
                                            .map(|t| t.name.as_str())
                                            .collect::<Vec<_>>()
                                            .join(" · ")
                                            .chars()
                                            .take(28)
                                            .collect()
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.library.expanded_tags = !this.library.expanded_tags;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .when(dashboard.library.expanded_tags, |d| {
                        d.child(
                            div()
                                .id("editor-tags")
                                .max_h(px(120.))
                                .overflow_y_scrollbar()
                                .child(dashboard.tag_buttons(Some(&self.tags), cx)),
                        )
                    })
                    .when_some(self.error.clone(), |d, error| {
                        d.child(
                            caption(format!("暂未保存 · {error}"), cx)
                                .text_color(cx.theme().danger),
                        )
                    })
                    .child(
                        column()
                            .pt_4()
                            .border_t_1()
                            .border_color(cx.theme().border)
                            .id("macro-steps")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .children(steps.iter().enumerate().map(|(i, row)| {
                                row.render(i, steps.len(), choices.clone(), dashboard, cx)
                            }))
                            .child(
                                row().child(
                                    Button::new("add-step")
                                        .icon(Icon::new(Symbol::Plus))
                                        .small()
                                        .h(px(22.))
                                        .body_label("添加步骤")
                                        .disabled(steps.len() >= MAX_MACRO_STEPS)
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.change_steps(cx, |steps, cx| {
                                                steps.push(StepFields::blank(w, cx))
                                            });
                                            if let Some(editor) = &this.library.editor {
                                                editor.scroll.scroll_to_bottom();
                                            }
                                        })),
                                ),
                            )
                            .vertical_scrollbar(&self.scroll),
                    );
            }
        }
        if matches!(self.draft, Draft::Macro(_)) && self.index.is_some() {
            return form;
        }
        form.child(
            row()
                .justify_end()
                .child(
                    action_button("discard", "取消").on_click(cx.listener(|this, _, _, cx| {
                        this.tools = Default::default();
                        this.library.editor = None;
                        cx.notify();
                    })),
                )
                .child(
                    action_button("commit", "保存")
                        .primary()
                        .on_click(cx.listener(|this, _, w, cx| this.apply_editor(w, cx))),
                ),
        )
    }
}

fn fresh_macro_name(macros: &[Macro]) -> String {
    let used: std::collections::HashSet<_> = macros.iter().map(|m| m.name.trim()).collect();
    (1..)
        .map(|n| format!("组合动作 {n}"))
        .find(|name| !used.contains(name.as_str()))
        .unwrap()
}

fn step_choices(settings: &Settings, editing: Option<usize>) -> Vec<(String, Action)> {
    let mut choices = vec![
        (
            shortcut::ACTION_NAME.into(),
            Action::Shortcut(String::new()),
        ),
        ("输入文字".into(), Action::Text(String::new())),
    ];
    choices.extend(action_choices(settings).into_iter().filter(|(_, action)| {
        action.can_be_step() && !matches!(action, Action::Text(_) | Action::Shortcut(_))
    }));
    if let Some(i) = editing {
        let own = &settings.macros[i].id;
        let callers = settings.macro_callers(&Action::Macro(own.clone()));
        choices.retain(|(_, action)| !matches!(action, Action::Macro(id) if id == own || callers.contains(id.as_str())));
    }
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
            Action::Shortcut(keys) => {
                let keys = input(&keys, shortcut::EMPTY, w, cx);
                // The shortcut recorder writes with set_value, which suppresses InputEvent.
                let mut previous = keys.read(cx).value();
                cx.observe(&keys, move |this, field, cx| {
                    let next = field.read(cx).value();
                    if previous != next {
                        previous = next;
                        this.store_macro(cx);
                    }
                })
                .detach();
                Self::Shortcut(keys)
            }
            Action::Text(text) => {
                let text = textarea(&text, w, cx);
                cx.subscribe(&text, |this, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.store_macro(cx);
                    }
                })
                .detach();
                Self::Text(text)
            }
            other => Self::Other(other),
        }
    }
}

struct StepFields {
    input: StepInput,
    delay: Entity<InputState>,
    slider: Entity<SliderState>,
    precise: bool,
    filter: Vec<String>,
    filtering: bool,
}

impl StepFields {
    fn blank(w: &mut Window, cx: &mut Context<Dashboard>) -> Self {
        Self::new(Action::Shortcut(String::new()), 0, w, cx)
    }

    fn new(action: Action, delay: u64, w: &mut Window, cx: &mut Context<Dashboard>) -> Self {
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(3000.)
                .step(100.)
                .default_value(delay.min(3000) as f32)
        });
        let delay = input(&delay.to_string(), "毫秒", w, cx);
        let target = delay.downgrade();
        cx.subscribe_in(&slider, w, move |this, _, event: &SliderEvent, w, cx| {
            if let SliderEvent::Release(SliderValue::Single(ms)) = event
                && let Some(field) = target.upgrade()
            {
                field.update(cx, |field, cx| {
                    field.set_value(ms.round().to_string(), w, cx)
                });
                this.store_macro(cx);
            }
            cx.notify();
        })
        .detach();
        let target = slider.downgrade();
        cx.subscribe_in(&delay, w, move |this, field, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Change) {
                if let Ok(ms) = field.read(cx).value().trim().parse::<u64>()
                    && let Some(slider) = target.upgrade()
                {
                    slider.update(cx, |s, cx| s.set_value(ms.min(3000) as f32, w, cx));
                }
                this.store_macro(cx);
            }
        })
        .detach();
        Self {
            input: StepInput::new(action, w, cx),
            delay,
            slider,
            precise: false,
            filter: vec![],
            filtering: false,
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

    // Keep the button builders out of the shortcut editor's stack frame.
    fn step_header(i: usize, count: usize, cx: &Context<Dashboard>) -> Div {
        let button = |id: &'static str, glyph, label: &'static str| {
            Button::new((id, i))
                .xsmall()
                .ghost()
                .icon(Icon::new(glyph))
                .accessibility_label(label)
                .tooltip(label)
        };
        row()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("步骤 {}", i + 1)),
            )
            .child(div().flex_1())
            .child(
                button("step-up", Symbol::ArrowUp, "上移")
                    .disabled(i == 0)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_steps(cx, |steps, _| steps.swap(i, i - 1))
                    })),
            )
            .child(
                button("step-down", Symbol::ArrowDown, "下移")
                    .disabled(i + 1 == count)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_steps(cx, |steps, _| steps.swap(i, i + 1))
                    })),
            )
            .child(
                button("step-delete", Symbol::CircleMinus, "移除")
                    .disabled(count == 1)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_steps(cx, |steps, _| {
                            steps.remove(i);
                        })
                    })),
            )
    }

    fn render(
        &self,
        i: usize,
        count: usize,
        mut choices: Rc<[(String, Action)]>,
        dashboard: &Dashboard,
        cx: &Context<Dashboard>,
    ) -> Div {
        let mut excluded = false;
        let mut matches = false;
        if !self.filter.is_empty() {
            let eligible: std::collections::HashSet<_> = dashboard
                .settings
                .macros
                .iter()
                .filter(|m| m.matches_tags(&self.filter))
                .map(|m| &m.id)
                .collect();
            choices = choices
                .iter()
                .filter(|(_, action)| {
                    let Action::Macro(id) = action else {
                        return true;
                    };
                    if eligible.contains(id) {
                        matches = true;
                        return true;
                    }
                    if matches!(&self.input, StepInput::Other(current) if current == action) {
                        excluded = true;
                        return true;
                    }
                    false
                })
                .cloned()
                .collect();
        }
        let label = match &self.input {
            StepInput::Shortcut(_) => shortcut::ACTION_NAME.to_owned(),
            StepInput::Text(_) => "输入文字".to_owned(),
            StepInput::Other(action) => choices
                .iter()
                .find(|(_, a)| a == action)
                .map(|(label, _)| label.clone())
                .unwrap_or_else(|| action.label()),
        };
        let select = shared_picker(
            Button::new(("step", i)).flex_1().h(px(28.)),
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
        let group = column()
            .p_3()
            .gap_2()
            .rounded_md()
            .bg(cx.theme().muted)
            .child(Self::step_header(i, count, cx))
            .child(
                row()
                    .child(div().w(px(52.)).child("执行动作"))
                    .child(select)
                    .child(
                        Button::new(("filter-step", i))
                            .small()
                            .h(px(28.))
                            .body_label(if self.filtering { "收起" } else { "筛选" })
                            .tooltip("筛选嵌套组合动作")
                            .when(!self.filter.is_empty(), |b| b.primary())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change_steps(cx, |steps, _| {
                                    steps[i].filtering = !steps[i].filtering
                                })
                            })),
                    ),
            )
            .when(self.filtering, |el| {
                el.child(dashboard.tag_selection(Some(&self.filter), Some(i), cx))
            })
            .when(!self.filter.is_empty() && !matches, |el| {
                el.child(caption("没有匹配的组合动作，请切换标签。", cx))
            })
            .when(excluded, |el| {
                el.child(caption("已选动作不在筛选结果中，当前步骤保持不变。", cx))
            });
        let group = match &self.input {
            StepInput::Shortcut(keys) => group.child(dashboard.shortcut_binding(keys, i, cx)),
            StepInput::Text(text) => group.child(
                Textarea::new(text)
                    .aria_label("输入文字")
                    .text_size(px(BODY_SIZE))
                    .h(px(84.)),
            ),
            StepInput::Other(_) => group,
        };
        let ms = self
            .delay
            .read(cx)
            .value()
            .trim()
            .parse::<u64>()
            .unwrap_or_default();
        let seconds = if ms.is_multiple_of(100) {
            format!("{:.1} 秒", ms as f64 / 1000.)
        } else {
            format!("{} 秒", ms as f64 / 1000.)
        };
        group.child(
            row()
                .child(caption("执行后等待", cx))
                .child(
                    div()
                        .flex_1()
                        .child(Slider::new(&self.slider).accessibility_label("执行后等待（毫秒）")),
                )
                .when(self.precise, |r| {
                    r.child(
                        div().w(px(70.)).child(
                            Input::new(&self.delay)
                                .small()
                                .text_size(px(BODY_SIZE))
                                .aria_label("等待毫秒数"),
                        ),
                    )
                    .child(caption("毫秒", cx))
                })
                .child(
                    Button::new(("precise-delay", i))
                        .xsmall()
                        .ghost()
                        .min_w(px(45.))
                        .px_0()
                        .map(|button| {
                            if self.precise {
                                button.body_label("完成")
                            } else {
                                button.sized_label(seconds, CAPTION_SIZE)
                            }
                        })
                        .tooltip("精确设置等待毫秒数（0–60,000）")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change_steps(cx, |steps, _| steps[i].precise = !steps[i].precise)
                        })),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_choices_exclude_all_paths_to_the_current_macro_but_allow_its_children() {
        let mut s = Settings::default();
        let first = s.macros.len();
        for n in 0..4 {
            let action = if n == 0 {
                Action::Shortcut("Enter".into())
            } else {
                Action::Macro(format!("local-{}", n - 1))
            };
            s.macros.push(Macro {
                id: format!("local-{n}"),
                name: fresh_macro_name(&s.macros),
                tags: general_tags(),
                steps: vec![Step {
                    action,
                    delay_ms: 0,
                }],
            });
        }
        s.validate().unwrap();
        let choices = step_choices(&s, Some(first + 1));
        for n in 0..4 {
            let action = Action::Macro(format!("local-{n}"));
            assert_eq!(choices.iter().any(|(_, a)| a == &action), n == 0);
        }
        assert_eq!(fresh_macro_name(&s.macros), "组合动作 5");
    }
}
