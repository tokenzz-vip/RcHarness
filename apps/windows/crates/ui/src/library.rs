//! Editors keep changes in local fields until the whole draft passes validation.
use super::*;
use gpui_kit::component::{
    Disableable, Sizable,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::{DropdownMenu, PopupMenuItem},
};
use rcharness_core::model::Action;
use std::rc::Rc;

mod editor;
mod phrases;
mod tags;
use editor::Editor;
pub(super) use rcharness_core::model::UndoHistory;

pub(crate) fn picker<T: Clone + 'static>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    choices: Vec<(String, T)>,
    cx: &Context<Dashboard>,
    select: impl Fn(&mut Dashboard, T, &mut Window, &mut Context<Dashboard>) + 'static,
) -> AnyElement {
    shared_picker(id, label, choices.into(), cx, select)
}

// A long macro and the application list each reuse the same menu in many rows.
pub(super) fn shared_picker<T: Clone + 'static>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    choices: Rc<[(String, T)]>,
    cx: &Context<Dashboard>,
    select: impl Fn(&mut Dashboard, T, &mut Window, &mut Context<Dashboard>) + 'static,
) -> AnyElement {
    let label = label.into();
    let short = if label.chars().count() > 12 {
        format!("{}…", label.chars().take(11).collect::<String>())
    } else {
        label.to_string()
    };
    let owner = cx.weak_entity();
    let select = Rc::new(select);
    Button::new(id)
        .small()
        .label(short)
        .tooltip(label.clone())
        .dropdown_caret(true)
        .disabled(choices.is_empty())
        .dropdown_menu(move |mut menu, _, _| {
            menu = menu.scrollable(true).max_h(px(320.)).min_w(px(154.));
            for (name, value) in choices.iter() {
                let (owner, select, value) = (owner.clone(), select.clone(), value.clone());
                menu = menu.item(
                    PopupMenuItem::new(name.clone())
                        .checked(name.as_str() == label.as_ref())
                        .on_click(move |_, window, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                select(this, value.clone(), window, cx);
                            });
                        }),
                );
            }
            menu
        })
        .into_any_element()
}

pub(crate) struct Library {
    search: Entity<InputState>,
    editor: Option<Editor>,
    deleting: Option<usize>,
    assigning: Option<&'static str>,
    pub(super) tag_filter: Vec<String>,
    manager: Option<tags::Manager>,
}

impl Library {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Dashboard>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("搜索"));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.library.deleting = None;
                cx.notify();
            }
        })
        .detach();
        Self {
            search,
            editor: None,
            deleting: None,
            assigning: None,
            tag_filter: vec![],
            manager: None,
        }
    }
}

fn details(title: String, description: String, cx: &App) -> Div {
    div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .child(caption(description, cx).truncate())
}

impl Dashboard {
    fn undo_controls(&self, cx: &Context<Self>) -> Option<Div> {
        let name = self.undo.last_name()?;
        Some(
            row()
                .child(caption(format!("已删除「{name}」"), cx).truncate().flex_1())
                .child(
                    Button::new("undo-delete")
                        .small()
                        .label("撤销删除")
                        .on_click(cx.listener(|this, _, _, cx| this.change_library(None, cx))),
                ),
        )
    }

    pub(crate) fn library_page(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(manager) = &self.library.manager {
            return manager.render(self, cx).into_any_element();
        }
        let (title, summary, add) = match self.page {
            Page::Profiles => (
                "键位方案",
                "每个遥控器独立保存方案。多个应用可以共用同一方案。",
                "新建方案",
            ),
            Page::Apps => (
                "应用绑定",
                "切换前台应用时启用对应方案。未绑定或已停用时使用默认方案。",
                "添加应用",
            ),
            Page::Phrases => (
                "常用语",
                "每条可保存两组内容，在按键映射或组合动作中选择要输入的内容。",
                "新建常用语",
            ),
            Page::Macros => (
                "组合动作",
                "按顺序执行多个步骤。每步结束后可以等待指定的毫秒数。",
                "新建组合动作",
            ),
            _ => unreachable!(),
        };
        let heading = div()
            .text_2xl()
            .font_weight(FontWeight::SEMIBOLD)
            .child(title);
        if let Some(editor) = &self.library.editor {
            return column()
                .child(heading)
                .child(editor.render(self, cx))
                .into_any_element();
        }
        let header =
            row().justify_between().child(heading).child(
                row()
                    .when(self.page == Page::Macros, |buttons| {
                        buttons.child(
                            Button::new("manage-tags")
                                .label("管理标签")
                                .on_click(cx.listener(|this, _, w, cx| this.manage_tags(w, cx))),
                        )
                    })
                    .child(
                        div().w(px(180.)).child(
                            Input::new(&self.library.search)
                                .cleanable(true)
                                .aria_label("搜索列表"),
                        ),
                    )
                    .child(Button::new("library-add").primary().label(add).on_click(
                        cx.listener(|this, _, w, cx| this.edit_item(None, false, w, cx)),
                    )),
            );
        let query = self.library.search.read(cx).value().trim().to_lowercase();
        let matches = |value: &str| query.is_empty() || value.to_lowercase().contains(&query);
        let mut rows = Vec::new();
        let settings = &self.settings;
        match self.page {
            Page::Profiles => {
                let current = settings.current();
                for (i, profile) in current.profiles.iter().enumerate() {
                    let apps = settings
                        .apps
                        .iter()
                        .filter(|app| {
                            app.profiles.get(&settings.selected_remote) == Some(&profile.id)
                        })
                        .map(|app| app.name.as_str())
                        .collect::<Vec<_>>();
                    let label = settings.profile_label(profile);
                    if !matches(&label)
                        && !matches(&profile.name)
                        && !apps.iter().any(|name| matches(name))
                    {
                        continue;
                    }
                    let active = current.active_profile == profile.id;
                    let default = current.default_profile == profile.id;
                    let can_delete = !default && apps.is_empty() && profile.id != "default";
                    let description = if apps.is_empty() {
                        "未绑定应用".into()
                    } else {
                        apps.join("、")
                    };
                    let row = row()
                        .child(details(label, description, cx))
                        .child(
                            Button::new(("use-profile", i))
                                .small()
                                .label(if active { "使用中" } else { "启用" })
                                .disabled(active)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let remote = this.settings.current_mut();
                                    remote.active_profile = remote.profiles[i].id.clone();
                                    this.save(cx);
                                })),
                        )
                        .child(
                            Button::new(("default-profile", i))
                                .small()
                                .label(if default { "默认" } else { "设为默认" })
                                .disabled(default)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let remote = this.settings.current_mut();
                                    let using_default =
                                        remote.active_profile == remote.default_profile;
                                    remote.default_profile = remote.profiles[i].id.clone();
                                    if using_default {
                                        // The front app may explicitly use the old default.
                                        this.settings.activate_app(&this.runtime.front);
                                    }
                                    this.save(cx);
                                })),
                        )
                        .child(
                            Button::new(("copy-profile", i))
                                .small()
                                .ghost()
                                .label("复制")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.edit_item(Some(i), true, w, cx)
                                })),
                        )
                        .child(edit_button(i, "改名", cx));
                    rows.push(self.library_row(i, row, can_delete, cx));
                }
            }
            Page::Apps => {
                let profiles = &settings.current().profiles;
                let choices: Rc<[_]> = std::iter::once(("未绑定".to_owned(), None))
                    .chain(
                        profiles
                            .iter()
                            .map(|p| (settings.profile_label(p), Some(p.id.clone()))),
                    )
                    .collect();
                for (i, app) in settings.apps.iter().enumerate() {
                    if !matches(&app.name) && !matches(&app.exe) {
                        continue;
                    }
                    let binding = app.profiles.get(&settings.selected_remote);
                    let current = profiles
                        .iter()
                        .find(|p| Some(&p.id) == binding)
                        .map(|p| settings.profile_label(p))
                        .unwrap_or_else(|| "未绑定".to_owned());
                    let row = row()
                        .child(details(
                            app.name.clone(),
                            if self.runtime.front.eq_ignore_ascii_case(&app.exe) {
                                format!("当前 · {}", app.exe)
                            } else {
                                app.exe.clone()
                            },
                            cx,
                        ))
                        .child(self.program_button(i, app, cx))
                        .child(shared_picker(
                            ("binding", i),
                            current,
                            choices.clone(),
                            cx,
                            move |this, profile, _, cx| {
                                let app = &mut this.settings.apps[i];
                                let key = &this.settings.selected_remote;
                                if let Some(id) = profile {
                                    app.profiles.insert(key.clone(), id);
                                } else {
                                    app.profiles.remove(key);
                                }
                                this.save(cx);
                            },
                        ))
                        .child(
                            Button::new(("toggle-app", i))
                                .small()
                                .label(if app.enabled { "停用" } else { "启用" })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let app = &mut this.settings.apps[i];
                                    app.enabled = !app.enabled;
                                    this.save(cx);
                                })),
                        );
                    rows.push(self.library_row(i, row, !is_builtin_app(&app.exe), cx));
                }
            }
            Page::Phrases => rows = self.phrase_rows(&query, cx),
            Page::Macros => {
                for (i, item) in settings.macros.iter().enumerate() {
                    if !matches(&item.name) || !item.matches_tags(&self.library.tag_filter) {
                        continue;
                    }
                    let steps = item
                        .steps
                        .iter()
                        .take(3)
                        .map(|s| settings.action_label(&s.action))
                        .collect::<Vec<_>>()
                        .join(" → ");
                    let names = settings
                        .tags()
                        .filter(|tag| item.tags.contains(&tag.id))
                        .map(|tag| tag.name.as_str())
                        .collect::<Vec<_>>()
                        .join("、");
                    let names = if names.is_empty() {
                        "无标签"
                    } else {
                        &names
                    };
                    let summary = format!("{} 步 · {names} · {steps}", item.steps.len());
                    let row = row()
                        .child(details(item.name.clone(), summary, cx))
                        .child(edit_button(i, "编辑", cx));
                    rows.push(self.library_row(i, row, true, cx));
                }
            }
            _ => unreachable!(),
        }
        let empty = rows.is_empty();
        column()
            .child(header)
            .child(caption(summary, cx))
            .children(self.undo_controls(cx))
            .when(self.page == Page::Macros, |page| {
                page.child(self.tag_buttons(None, cx))
            })
            .when(self.page == Page::Phrases, |page| {
                page.child(self.phrase_pad(cx))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded_lg()
                    .when(empty, |list| {
                        list.child(
                            caption(
                                if query.is_empty() {
                                    "还没有条目，点击右上角添加。"
                                } else {
                                    "没有符合条件的结果。"
                                },
                                cx,
                            )
                            .p_5(),
                        )
                    })
                    .children(rows.into_iter().enumerate().map(|(i, row)| {
                        row.px_4().py_3().when(i > 0, |row| {
                            row.border_t_1().border_color(cx.theme().border)
                        })
                    })),
            )
            .into_any_element()
    }

    fn library_row(&self, i: usize, row: Div, can_delete: bool, cx: &Context<Self>) -> Div {
        if !can_delete {
            return row;
        }
        if self.library.deleting == Some(i) {
            return row
                .child(
                    Button::new(("cancel-delete", i))
                        .small()
                        .label("取消")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.library.deleting = None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new(("confirm-delete", i))
                        .small()
                        .danger()
                        .label("确认删除")
                        .on_click(cx.listener(move |this, _, _, cx| this.remove_item(i, cx))),
                );
        }
        row.child(
            Button::new(("delete", i))
                .small()
                .ghost()
                .label("删除")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.library.deleting = Some(i);
                    cx.notify();
                })),
        )
    }

    fn remove_item(&mut self, i: usize, cx: &mut Context<Self>) {
        let item = match self.page {
            Page::Profiles => LibraryItem::Profile(i),
            Page::Apps => LibraryItem::App(i),
            Page::Phrases => LibraryItem::Phrase(i),
            Page::Macros => LibraryItem::Macro(i),
            _ => return,
        };
        self.change_library(Some(item), cx);
    }

    fn change_library(&mut self, item: Option<LibraryItem>, cx: &mut Context<Self>) {
        let persist = |next: &Settings| next.save(&self.path);
        let result = match item {
            Some(item) => self
                .undo
                .delete(&mut self.settings, item, &self.runtime.front, persist),
            None => self
                .undo
                .undo(&mut self.settings, &self.runtime.front, persist),
        };
        match result {
            Ok(()) => {
                self.runtime.dirty = None;
                self.library
                    .tag_filter
                    .retain(|id| self.settings.tags().any(|tag| &tag.id == id));
                self.status = if item.is_some() {
                    "已删除"
                } else {
                    "已撤销删除"
                }
                .into();
            }
            Err(e) => self.status = e,
        }
        self.library.deleting = None;
        cx.notify();
    }

    fn save_library(&mut self, mut next: Settings, cx: &mut Context<Self>) {
        if self.page == Page::Apps && !self.runtime.front.is_empty() {
            next.activate_app(&self.runtime.front);
        }
        if let Err(message) = next.save(&self.path) {
            self.status = message;
            cx.notify();
            return;
        }
        self.library.editor = None;
        self.settings = next;
        self.runtime.dirty = None;
        self.status = "已保存".into();
        cx.notify();
    }
}

fn edit_button(i: usize, title: &'static str, cx: &Context<Dashboard>) -> Button {
    Button::new(("edit", i))
        .small()
        .label(title)
        .on_click(cx.listener(move |this, _, w, cx| this.edit_item(Some(i), false, w, cx)))
}
