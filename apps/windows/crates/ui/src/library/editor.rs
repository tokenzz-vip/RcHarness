use super::*;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use mapping::Reference as Target;

pub(super) struct Editor {
    pub(super) index: Option<usize>,
    name: Entity<InputState>,
    pub(super) tags: Vec<String>,
    draft: Draft,
    pub(super) error: Option<String>,
    scroll: gpui_kit::ScrollHandle,
}

enum Draft {
    Profile,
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
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let settings = &self.settings;
        let mut name = String::new();
        let mut tags = vec![];
        let draft = match self.page {
            Page::Profiles => {
                if let Some(i) = index {
                    name = settings
                        .profile_name(&settings.current().profiles[i])
                        .to_owned();
                }
                Draft::Profile
            }
            Page::Apps => Draft::App {
                exe: input("", tr("例如 Code.exe", "e.g. Code.exe"), w, cx),
            },
            Page::Macros => {
                let steps = if let Some(i) = index {
                    let item = &settings.macros[i];
                    tags = item.tags.clone();
                    name = settings.macro_name(item).to_owned();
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
                    Vec::new()
                };
                Draft::Macro(steps)
            }
            _ => return,
        };
        self.library.deleting = None;
        self.library.assigning = None;
        let placeholder = match self.page {
            Page::Profiles => tr("方案名称", "Profile name"),
            Page::Macros => tr("组合动作名称", "Macro name"),
            _ => tr("输入名称", "Enter a name"),
        };
        let name = input(&name, placeholder, w, cx);
        let exe = match &draft {
            Draft::App { exe } => Some(exe),
            _ => None,
        };
        for field in std::iter::once(&name).chain(exe) {
            cx.subscribe_in(
                field,
                w,
                |this, field, event: &InputEvent, w, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter {
                        secondary: false,
                        shift: false,
                    } if this.library.editor.as_ref().is_some_and(|e| {
                        (&e.name == field || matches!(&e.draft, Draft::App { exe } if exe == field))
                            && e.can_submit(&this.settings, cx)
                    }) =>
                    {
                        this.apply_editor(w, cx)
                    }
                    _ => (),
                },
            )
            .detach();
        }
        if self.page != Page::Macros || index.is_none() {
            name.update(cx, |input, cx| {
                input.focus(w, cx);
                input.select_all(w, cx);
            });
        }
        self.library.editor = Some(Editor {
            index,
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
            prompt: Some(
                tr(
                    "选择 Windows 应用程序 (.exe)",
                    "Select a Windows app (.exe)",
                )
                .into(),
            ),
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
                    this.notices.warn(tr(
                        "请选择有效的 .exe 应用程序文件",
                        "Choose a valid .exe file",
                    ));
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn duplicate_profile(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        let original = &next.current().profiles[i];
        let name = unique_name(
            next.profile_name(original),
            tr("的复制", " copy"),
            next.current().profiles.iter().map(|p| p.name.as_str()),
        );
        append_profile(&mut next, i, name, &self.undo);
        match next.save(&self.path) {
            Ok(()) => {
                self.notices.success(tr_format!(
                    "已复制按键方案「{}」",
                    "Duplicated profile “{}”",
                    next.profile_label(next.edited_profile())
                ));
                self.settings = next;
                self.runtime.refresh_shortcuts(&self.settings);
                self.runtime.dirty = None;
                self.navigate(Page::Mapping, w, cx);
                self.rename_profile(w, cx);
            }
            Err(message) => {
                self.notices.error(message);
                cx.notify();
            }
        }
    }

    fn apply_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.tools = Default::default();
        let Some(editor) = &self.library.editor else {
            return;
        };
        let mut next = self.settings.clone();
        if let Err(message) = editor.apply(&mut next, &self.undo, true, cx) {
            self.notices.error(message);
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
            if let Some(index) = index {
                self.library.profile_preview = Some(index);
            } else {
                self.notices.success(tr_format!(
                    "已创建按键方案「{}」",
                    "Created profile “{}”",
                    self.settings.profile_label(self.settings.edited_profile())
                ));
                self.navigate(Page::Mapping, w, cx);
            }
        } else if self.page == Page::Macros {
            self.edit_item(Some(index.unwrap_or(self.settings.macros.len() - 1)), w, cx);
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
                editor.index = Some(next.macros.len() - 1);
            }
            editor.error = None;
            if next.macros != self.settings.macros {
                self.settings = next;
                self.runtime.refresh_shortcuts(&self.settings);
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
        if let Some(Editor {
            draft: Draft::Macro(steps),
            ..
        }) = &mut self.library.editor
            && let Some(step) = steps.get_mut(i)
        {
            change(&mut step.filter);
            cx.notify();
        }
    }
}

fn unique_name<'a>(base: &str, suffix: &str, names: impl Iterator<Item = &'a str>) -> String {
    let used: std::collections::HashSet<_> = names.map(|n| n.trim().to_lowercase()).collect();
    (1..)
        .map(|n| {
            let tail = if n == 1 {
                suffix.to_owned()
            } else {
                format!("{suffix} {n}")
            };
            let head = base
                .trim()
                .chars()
                .take(128 - tail.chars().count())
                .collect::<String>();
            format!("{head}{tail}")
        })
        .find(|name| !used.contains(&name.to_lowercase()))
        .unwrap()
}

fn append_profile(s: &mut Settings, source: usize, name: String, undo: &UndoHistory) {
    let profiles = &s.current().profiles;
    let id = fresh_id("profile", profiles.iter().map(|p| p.id.as_str()), undo);
    let profile = Profile {
        id: id.clone(),
        name,
        bindings: profiles[source].bindings.clone(),
    };
    let current = s.current_mut();
    current.edited_profile = id;
    current.profiles.push(profile);
}

pub(crate) fn profile_name_error(
    settings: &Settings,
    draft: &str,
    excluding: Option<&str>,
) -> Option<&'static str> {
    let name = draft.trim().to_lowercase();
    if name.is_empty() {
        return Some(tr("方案名称不能为空", "Enter a profile name"));
    }
    if draft.trim().chars().count() > 128 || draft.trim().chars().any(char::is_control) {
        return Some(tr(
            "方案名称不能包含控制字符或超过 128 字",
            "Use up to 128 characters without control characters",
        ));
    }
    settings
        .current()
        .profiles
        .iter()
        .any(|p| {
            Some(p.id.as_str()) != excluding
                && (p.name.trim().to_lowercase() == name
                    || settings.profile_name(p).trim().to_lowercase() == name)
        })
        .then_some(tr(
            "已存在同名方案，请使用其他名称",
            "A profile with this name already exists",
        ))
}

fn macro_name_error(
    settings: &Settings,
    draft: &str,
    excluding: Option<usize>,
) -> Option<&'static str> {
    let name = draft.trim().to_lowercase();
    if name.is_empty() {
        return Some(tr("组合动作名称不能为空", "Enter a macro name"));
    }
    if draft.trim().chars().count() > 128 || draft.trim().chars().any(char::is_control) {
        return Some(tr(
            "组合动作名称不能包含控制字符或超过 128 字",
            "Use up to 128 characters without control characters",
        ));
    }
    settings
        .macros
        .iter()
        .enumerate()
        .any(|(i, m)| {
            Some(i) != excluding
                && (m.name.trim().to_lowercase() == name
                    || settings.macro_name(m).trim().to_lowercase() == name)
        })
        .then_some(tr(
            "已存在同名组合动作，请使用其他名称",
            "A macro with this name already exists",
        ))
}

impl Editor {
    pub(super) fn remove_tag(&mut self, id: &str) {
        self.tags.retain(|tag| tag != id);
        if let Draft::Macro(steps) = &mut self.draft {
            for step in steps {
                step.filter.retain(|tag| tag != id);
            }
        }
    }

    pub(super) fn has_draft(&self, settings: &Settings, cx: &App) -> bool {
        !matches!(self.draft, Draft::Macro(_))
            || self.error.is_some()
            || self.index.is_none_or(|i| {
                settings.macro_name(&settings.macros[i]) != self.name.read(cx).value().trim()
            })
    }

    fn can_submit(&self, settings: &Settings, cx: &App) -> bool {
        let name = self.name.read(cx).value();
        match &self.draft {
            Draft::Profile => profile_name_error(
                settings,
                &name,
                self.index
                    .map(|i| settings.current().profiles[i].id.as_str()),
            )
            .is_none(),
            Draft::Macro(steps) => {
                !steps.is_empty()
                    && macro_name_error(settings, &name, self.index).is_none()
                    && steps.iter().all(|step| step.step(cx).is_ok())
            }
            Draft::App { exe } => valid_exe(exe.read(cx).value().trim()),
        }
    }

    fn apply(
        &self,
        settings: &mut Settings,
        undo: &UndoHistory,
        commit_name: bool,
        cx: &App,
    ) -> Result<(), String> {
        let draft_name = self.name.read(cx).value();
        // Committing unchanged English display text must keep the saved name.
        let name = if matches!(self.draft, Draft::Macro(_))
            && let Some(i) = self.index
            && (!commit_name || settings.macro_name(&settings.macros[i]) == draft_name.trim())
        {
            settings.macros[i].name.clone()
        } else {
            draft_name.trim().to_owned()
        };
        if name.is_empty() && !matches!(self.draft, Draft::App { .. }) {
            return Err(tr("请填写名称", "Enter a name").into());
        }
        match &self.draft {
            Draft::Profile => {
                if let Some(i) = self.index {
                    settings.current_mut().profiles[i].rename(&name);
                } else {
                    let source = settings
                        .current()
                        .profiles
                        .iter()
                        .position(|p| p.id == settings.current().edited_profile)
                        .ok_or(tr(
                            "编辑中的方案不存在",
                            "Selected profile no longer exists",
                        ))?;
                    append_profile(settings, source, name, undo);
                }
            }
            Draft::App { exe, .. } => {
                let exe = exe.read(cx).value().trim().to_owned();
                if !valid_exe(&exe) {
                    return Err(tr(
                        "请填写应用的进程名，如 Code.exe",
                        "Enter the app’s process name, e.g. Code.exe",
                    )
                    .into());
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
                if let Some(error) = macro_name_error(settings, &name, self.index) {
                    return Err(error.into());
                }
                if fields.is_empty() {
                    return Err(tr("请先添加至少一个步骤", "Add at least one step").into());
                }
                let steps = fields
                    .iter()
                    .enumerate()
                    .map(|(i, row)| {
                        row.step(cx).map_err(|message| {
                            tr_format!("第 {} 步{message}", "Step {} · {message}", i + 1)
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(i) = self.index {
                    let item = &mut settings.macros[i];
                    item.name = name;
                    item.tags = self.tags.clone();
                    item.steps = steps;
                } else {
                    let id = fresh_id("macro", settings.macros.iter().map(|m| m.id.as_str()), undo);
                    settings.macros.push(Macro {
                        id,
                        name,
                        tags: self.tags.clone(),
                        steps,
                    });
                }
            }
        }
        Ok(())
    }

    pub(super) fn render(&self, dashboard: &Dashboard, cx: &Context<Dashboard>) -> Div {
        let mut form = column().gap_4();
        let name = title_input(
            &self.name,
            if matches!(self.draft, Draft::Macro(_)) {
                tr("组合动作名称", "Macro name")
            } else {
                tr("应用名称（可选）", "App name (optional)")
            },
        );
        match &self.draft {
            Draft::Profile => {
                let draft = self.name.read(cx).value();
                let error = if self.index.is_none() && draft.is_empty() {
                    None
                } else {
                    profile_name_error(
                        &dashboard.settings,
                        &draft,
                        self.index
                            .map(|i| dashboard.settings.current().profiles[i].id.as_str()),
                    )
                };
                let (title, symbol) = if self.index.is_some() {
                    (tr("重命名按键方案", "Rename profile"), Symbol::Pencil)
                } else {
                    (tr("新建按键方案", "New profile"), Symbol::Plus)
                };
                form = form
                    .child(
                        row()
                            .child(Icon::new(symbol).size(px(17.)))
                            .child(heading(title).text_size(px(17.)).line_height(px(21.))),
                    )
                    .child(mapping::profile_name_field(
                        &dashboard.settings,
                        &self.name,
                        error,
                        cx,
                    ));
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
                    tr("从运行中选择", "Running apps"),
                    choices,
                    cx,
                    |this, value, w, cx| {
                        if let Some(Editor {
                            draft: Draft::App { exe, .. },
                            ..
                        }) = &this.library.editor
                        {
                            exe.update(cx, |field, cx| field.set_value(value, w, cx));
                            cx.notify();
                        }
                    },
                );
                form = form
                    .child(heading(tr("添加应用", "Add app")).text_size(px(18.)).line_height(px(22.)))
                    .child(field(tr("应用名称（可选）", "App name (optional)"), name, cx))
                    .child(caption(tr("进程名", "Process name"), cx))
                    .child(
                        row()
                            .child(div().flex_1().min_w(px(0.)).child(title_input(exe, tr("进程名", "Process name"))))
                            .child(select)
                            .child(Button::new("exe-name").small().body_label(tr("从文件选择", "Browse"))
                                .on_click(cx.listener(|this, _, w, cx| this.pick_exe_name(w, cx)))),
                    )
                    .when(!exe.read(cx).value().trim().is_empty() && !self.can_submit(&dashboard.settings, cx), |d| {
                        d.child(caption(tr("请填写应用的进程名，如 Code.exe", "Enter the app’s process name, e.g. Code.exe"), cx).text_color(cx.theme().danger))
                    })
                    .child(caption(
                        tr("仅按文件名匹配，不保存路径。要允许启动程序，请在添加后选择启动文件。重复添加会保留绑定并重新启用。", "Only the file name is saved for matching. To launch the app, choose its executable after adding it. Adding an existing app enables it again and keeps its links."),
                        cx,
                    ));
            }
            Draft::Macro(steps) => {
                let choices: Rc<[_]> = step_choices(&dashboard.settings, self.index).into();
                let name_error =
                    macro_name_error(&dashboard.settings, &self.name.read(cx).value(), self.index);
                form = form
                    .child(row().child(div().flex_1().min_w(px(0.)).child(name)).when(
                        name_error.is_none()
                            && self.index.is_some_and(|i| {
                                dashboard.settings.macro_name(&dashboard.settings.macros[i])
                                    != self.name.read(cx).value().trim()
                            }),
                        |d| {
                            d.child(
                                action_button("save-name", tr("保存名称", "Save name"))
                                    .disabled(!self.can_submit(&dashboard.settings, cx))
                                    .on_click(
                                        cx.listener(|this, _, w, cx| this.apply_editor(w, cx)),
                                    ),
                            )
                        },
                    ))
                    .when_some(name_error, |d, error| {
                        d.child(caption(error, cx).text_color(cx.theme().danger))
                    })
                    .child(
                        row()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr("标签", "Tags")),
                            )
                            .child(dashboard.tag_popover(Some(&self.tags), cx)),
                    )
                    .when_some(self.error.clone(), |d, error| {
                        d.child(
                            caption(tr_format!("暂未保存 · {error}", "Unsaved · {error}"), cx)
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
                            .when(steps.is_empty(), |d| {
                                d.child(
                                    caption(
                                        tr(
                                            "还没有步骤，点击下方“添加步骤”开始配置。",
                                            "Click Add step to start building this macro.",
                                        ),
                                        cx,
                                    )
                                    .py_3(),
                                )
                            })
                            .children(steps.iter().enumerate().map(|(i, row)| {
                                row.render(i, steps.len(), choices.clone(), dashboard, cx)
                            }))
                            .child(
                                row().child(
                                    Button::new("add-step")
                                        .icon(Icon::new(Symbol::Plus))
                                        .small()
                                        .h(px(22.))
                                        .body_label(tr("添加步骤", "Add step"))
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
                    action_button("discard", tr("取消", "Cancel")).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.tools = Default::default();
                            this.library.editor = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    action_button(
                        "commit",
                        if matches!(self.draft, Draft::Profile) && self.index.is_none() {
                            tr("创建", "Create")
                        } else {
                            tr("保存", "Save")
                        },
                    )
                    .disabled(!self.can_submit(&dashboard.settings, cx))
                    .primary()
                    .on_click(cx.listener(|this, _, w, cx| this.apply_editor(w, cx))),
                ),
        )
    }
}

fn fresh_macro_name(macros: &[Macro]) -> String {
    unique_name(
        tr("新组合动作", "New macro"),
        "",
        macros.iter().map(|m| m.name.as_str()),
    )
}

fn step_menu(settings: &Settings, selected: &Action) -> Vec<(String, Action)> {
    mapping::action_menu(settings, selected, 0)
        .into_iter()
        .filter(|(_, action)| action.can_be_step())
        .collect()
}

fn step_choices(settings: &Settings, editing: Option<usize>) -> Vec<(String, Action)> {
    let mut choices = action_choices(settings)
        .into_iter()
        .filter(|(_, action)| mapping::reference(action).is_some())
        .map(|(label, action)| {
            if matches!(action, Action::Macro(_)) {
                (settings.action_label(&action), action)
            } else {
                (label, action)
            }
        })
        .collect::<Vec<_>>();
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
            Action::Shortcut(_) if !mapping::custom_shortcut(&action) => Self::Other(action),
            Action::Shortcut(keys) => {
                let keys = input(&keys, shortcut::empty(), w, cx);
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
        let delay = input(&delay.to_string(), tr("毫秒", "ms"), w, cx);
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
        }
    }

    fn step(&self, cx: &App) -> Result<Step, &'static str> {
        let action = match &self.input {
            StepInput::Shortcut(field) => {
                let value = field.read(cx).value();
                if !valid_shortcut(value.trim()) {
                    return Err(tr(
                        "的快捷键无效，请使用 Ctrl+C 等格式",
                        "Enter a valid shortcut, e.g. Ctrl+C",
                    ));
                }
                Action::Shortcut(value.trim().to_owned())
            }
            StepInput::Text(field) => {
                let value = field.read(cx).value();
                if value.is_empty() {
                    return Err(tr("的文字不能为空", "Enter some text"));
                }
                Action::Text(value.to_string())
            }
            StepInput::Other(action) if mapping::needs_reference(action) => {
                return Err(tr(
                    "请选择要执行的组合动作、常用语或应用",
                    "Choose a macro, phrase or app",
                ));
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
            .ok_or(tr(
                "的等待时间应为 0 到 60000 毫秒",
                "Enter a delay from 0 to 60,000 ms",
            ))?;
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
            .child(div().font_weight(FontWeight::SEMIBOLD).child(tr_format!(
                "步骤 {}",
                "Step {}",
                i + 1
            )))
            .child(div().flex_1())
            .child(
                button("step-up", Symbol::ArrowUp, tr("上移", "Move up"))
                    .disabled(i == 0)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_steps(cx, |steps, _| steps.swap(i, i - 1))
                    })),
            )
            .child(
                button("step-down", Symbol::ArrowDown, tr("下移", "Move down"))
                    .disabled(i + 1 == count)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_steps(cx, |steps, _| steps.swap(i, i + 1))
                    })),
            )
            .child(
                button(
                    "step-delete",
                    Symbol::CircleMinus,
                    tr("移除步骤", "Remove step"),
                )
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
        choices: Rc<[(String, Action)]>,
        dashboard: &Dashboard,
        cx: &Context<Dashboard>,
    ) -> Div {
        let selected = match &self.input {
            StepInput::Shortcut(_) => Action::Shortcut(String::new()),
            StepInput::Text(_) => Action::Text(String::new()),
            StepInput::Other(action) => action.clone(),
        };
        let picker = |id: &'static str, label: String, items: Vec<(String, Action)>| {
            shared_picker(
                Button::new((id, i)).flex_1().h(px(24.)),
                label,
                items.into(),
                cx,
                move |this, action, w, cx| {
                    this.change_steps(cx, |steps, cx| {
                        let Some(step) = steps.get_mut(i) else {
                            return;
                        };
                        let keep_input = match (&step.input, &action) {
                            (StepInput::Text(_), Action::Text(_)) => true,
                            (StepInput::Shortcut(_), Action::Shortcut(key)) => key.is_empty(),
                            _ => false,
                        };
                        if !keep_input {
                            step.input = StepInput::new(action, w, cx);
                        }
                    });
                },
            )
        };
        let menu = step_menu(&dashboard.settings, &selected);
        let field = |name: &'static str| {
            row().child(
                div()
                    .w(px(if english() { 68. } else { 52. }))
                    .flex_shrink_0()
                    .child(name),
            )
        };
        let mut group = column()
            .p_3()
            .gap_2()
            .rounded_md()
            .bg(cx.theme().foreground.opacity(0.045))
            .child(Self::step_header(i, count, cx))
            .child(field(tr("执行动作", "Action")).child(picker(
                "step",
                mapping::action_title(&selected),
                menu,
            )))
            .when_some(mapping::action_note(&selected), |d, note| {
                d.child(caption(note, cx).line_height(px(16.)))
            });
        if let Some(kind) = mapping::reference(&selected) {
            let (label, placeholder, empty) = match kind {
                Target::Macro => (
                    tr("组合动作", "Macro"),
                    tr("选择组合动作", "Choose a macro"),
                    Action::Macro(String::new()),
                ),
                Target::Phrase => (
                    tr("常用语", "Phrase"),
                    tr("选择常用语", "Choose a phrase"),
                    Action::Phrase(String::new()),
                ),
                Target::App => (
                    tr("应用", "App"),
                    tr("选择应用", "Choose an app"),
                    Action::OpenApp(String::new()),
                ),
            };
            let mut options = choices
                .iter()
                .filter(|(_, a)| mapping::reference(a) == Some(kind))
                .cloned()
                .collect::<Vec<_>>();
            let chosen = options
                .iter()
                .find(|(_, a)| a == &selected)
                .map(|(name, _)| name.clone())
                .unwrap_or_else(|| {
                    if mapping::needs_reference(&selected) {
                        placeholder.to_owned()
                    } else {
                        dashboard.settings.action_label(&selected)
                    }
                });
            let mut outside = false;
            let mut no_matches = false;
            if kind == Target::Macro {
                group = group.child(
                    field(tr("筛选标签", "Filter tags")).child(dashboard.tag_picker(
                        &self.filter,
                        false,
                        Some(i),
                        cx,
                    )),
                );
                if !self.filter.is_empty() {
                    let eligible = dashboard
                        .settings
                        .macros
                        .iter()
                        .filter(|m| m.matches_tags(&self.filter))
                        .map(|m| &m.id)
                        .collect::<std::collections::HashSet<_>>();
                    options
                        .retain(|(_, a)| matches!(a, Action::Macro(id) if eligible.contains(id)));
                    no_matches = options.is_empty();
                    outside = !mapping::needs_reference(&selected)
                        && !options.iter().any(|(_, a)| a == &selected);
                    if outside {
                        options.insert(
                            0,
                            (
                                tr_format!("{chosen}（当前已选）", "{chosen} (selected)"),
                                selected.clone(),
                            ),
                        );
                    }
                }
            }
            if kind != Target::App {
                options.insert(0, (placeholder.to_owned(), empty));
            }
            group = group
                .child(field(label).child(picker("step-target", chosen, options)))
                .when(no_matches, |d| {
                    d.child(caption(tr("这些标签下没有组合动作，请切换标签。", "No macros match. Try different tags."), cx))
                })
                .when(outside, |d| {
                    d.child(caption(
                        tr("当前已选动作不在这些标签下，现有绑定保持不变。", "The selected macro is outside this filter. Its binding stays in place."),
                        cx,
                    ))
                });
        }
        let group = match &self.input {
            StepInput::Shortcut(keys) => group.child(dashboard.shortcut_binding(keys, i, cx)),
            StepInput::Text(text) => group.child(
                Textarea::new(text)
                    .aria_label(tr("输入文字", "Text"))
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
            tr_format!("{:.1} 秒", "{:.1} s", ms as f64 / 1000.)
        } else {
            tr_format!("{} 秒", "{} s", ms as f64 / 1000.)
        };
        group.child(
            row()
                .child(caption(tr("执行后等待", "Delay"), cx))
                .child(
                    div().flex_1().child(
                        Slider::new(&self.slider).accessibility_label(tr(
                            "执行后等待（毫秒）",
                            "Delay after action (ms)",
                        )),
                    ),
                )
                .when(self.precise, |r| {
                    r.child(
                        div().w(px(70.)).child(
                            Input::new(&self.delay)
                                .small()
                                .text_size(px(BODY_SIZE))
                                .aria_label(tr("等待毫秒数", "Delay in milliseconds")),
                        ),
                    )
                    .child(caption(tr("毫秒", "ms"), cx))
                })
                .child(
                    Button::new(("precise-delay", i))
                        .xsmall()
                        .ghost()
                        .min_w(px(45.))
                        .px_0()
                        .map(|button| {
                            if self.precise {
                                button.body_label(tr("完成", "Done"))
                            } else {
                                button.sized_label(seconds, CAPTION_SIZE)
                            }
                        })
                        .tooltip(tr(
                            "精确设置等待毫秒数（0–60,000）",
                            "Set the exact delay in milliseconds (0–60,000)",
                        ))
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
    fn profile_names_are_checked_without_the_fixed_prefix_and_copies_keep_the_mappings() {
        let mut s = Settings::default();
        let original = s.current().profiles[1].clone();
        let duplicate = format!(" {} ", original.name.to_uppercase());
        assert_eq!(
            profile_name_error(&s, &duplicate, None),
            Some("已存在同名方案，请使用其他名称")
        );
        assert!(profile_name_error(&s, &duplicate, Some(&original.id)).is_none());
        assert_eq!(profile_name_error(&s, "  ", None), Some("方案名称不能为空"));
        let name = unique_name(
            &original.name,
            "的复制",
            s.current().profiles.iter().map(|p| p.name.as_str()),
        );
        let active = s.profile().clone();
        append_profile(&mut s, 1, name, &UndoHistory::default());
        assert_eq!(s.profile(), &active);
        assert_eq!(s.edited_profile().bindings, original.bindings);
        assert_ne!(s.edited_profile().id, original.id);
        assert_eq!(s.edited_profile().name, format!("{}的复制", original.name));
        s.validate().unwrap();
        let long = "长".repeat(128);
        let first = unique_name(&long, "的复制", std::iter::empty());
        let second = unique_name(&long, "的复制", [first.as_str()].into_iter());
        assert_eq!(second.chars().count(), 128);
        assert!(second.ends_with("的复制 2"));
    }

    #[test]
    fn step_picker_keeps_builtin_keys_and_requires_an_explicit_target() {
        let settings = Settings::default();
        let menu = step_menu(&settings, &Action::Shortcut(String::new()));
        assert!(
            menu.iter()
                .any(|(_, action)| mapping::custom_shortcut(action))
        );
        assert!(
            menu.iter()
                .any(|(_, action)| *action == Action::Shortcut("Enter".into()))
        );
        assert!(!menu.iter().any(|(_, action)| matches!(
            action,
            Action::MouseMode | Action::Disabled | Action::Switcher
        )));
        assert!(
            menu.iter()
                .any(|(_, action)| matches!(action, Action::Phrase(id) if id.is_empty()))
        );
        let targets = step_choices(&settings, None);
        assert!(
            targets
                .iter()
                .all(|(_, action)| mapping::reference(action).is_some()
                    && !mapping::needs_reference(action))
        );
    }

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
        assert_eq!(fresh_macro_name(&s.macros), "新组合动作 5");
    }
}
