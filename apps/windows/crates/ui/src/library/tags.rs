use super::*;

pub(super) struct Manager {
    name: Entity<InputState>,
    editing: Option<usize>,
}

fn toggle(ids: &mut Vec<String>, id: &str) {
    if let Some(i) = ids.iter().position(|item| item == id) {
        ids.remove(i);
    } else {
        ids.push(id.to_owned());
    }
}

impl Dashboard {
    pub(super) fn manage_tags(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.library.deleting = None;
        self.library.manager = Some(Manager {
            name: cx.new(|cx| InputState::new(w, cx).placeholder("标签名称")),
            editing: None,
        });
        cx.notify();
    }

    fn edit_tag(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(manager) = &mut self.library.manager else {
            return;
        };
        let name = self.settings.macro_tags[i].name.clone();
        manager
            .name
            .update(cx, |field, cx| field.set_value(name, w, cx));
        manager.editing = Some(i);
        self.library.deleting = None;
        cx.notify();
    }

    fn commit_tag(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(manager) = &self.library.manager else {
            return;
        };
        let name = manager.name.read(cx).value().trim().to_owned();
        let mut next = self.settings.clone();
        if let Some(index) = manager.editing {
            next.macro_tags[index].name = name;
        } else {
            let id = editor::fresh_id("tag", next.tags().map(|tag| tag.id.as_str()), &self.undo);
            next.macro_tags.push(MacroTag { id, name });
        }
        if let Err(error) = next.save(&self.path) {
            self.status = error;
            cx.notify();
            return;
        }
        self.settings = next;
        self.runtime.dirty = None;
        self.status = "标签已保存".into();
        self.manage_tags(w, cx);
    }

    // Selection in the editor belongs to its draft. Filtering the library never
    // mutates an action or causes an application switch.
    pub(crate) fn tag_buttons(&self, draft: Option<&[String]>, cx: &Context<Self>) -> Div {
        self.tag_selection(draft, None, cx)
    }

    pub(super) fn tag_selection(
        &self,
        values: Option<&[String]>,
        step: Option<usize>,
        cx: &Context<Self>,
    ) -> Div {
        let selected = values.unwrap_or(&self.library.tag_filter);
        let assigning = values.is_some() && step.is_none();
        let mut buttons = row().flex_wrap();
        if assigning {
            buttons = buttons.child(caption("标签（可多选）", cx));
        } else {
            buttons = buttons.child(
                Button::new(("all-tags", step.unwrap_or(MAX_MACRO_STEPS)))
                    .small()
                    .body_label("全部标签")
                    .when(selected.is_empty(), |b| b.primary())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(i) = step {
                            this.change_step_filter(i, Vec::clear, cx);
                        } else {
                            this.library.tag_filter.clear();
                        }
                        this.library.deleting = None;
                        cx.notify();
                    })),
            );
        }
        buttons.children(self.settings.tags().enumerate().map(|(i, tag)| {
            let id = tag.id.clone();
            let selected = selected.contains(&id);
            let name = if tag.name.chars().count() > 12 {
                format!("{}…", tag.name.chars().take(11).collect::<String>())
            } else {
                tag.name.clone()
            };
            Button::new((
                if step.is_some() {
                    "step-filter"
                } else if assigning {
                    "tag-assign"
                } else {
                    "tag-filter"
                },
                i * MAX_MACRO_STEPS + step.unwrap_or(0),
            ))
            .small()
            .body_label(name)
            .tooltip(tag.name.clone())
            .when(selected, |b| b.primary())
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(i) = step {
                    this.change_step_filter(i, |tags| toggle(tags, &id), cx);
                } else if assigning {
                    if let Some(editor) = &mut this.library.editor {
                        toggle(&mut editor.tags, &id);
                        this.store_macro(cx);
                    }
                } else {
                    toggle(&mut this.library.tag_filter, &id);
                    this.library.deleting = None;
                }
                cx.notify();
            }))
        }))
    }
}

impl Manager {
    pub(super) fn render(&self, dashboard: &Dashboard, cx: &Context<Dashboard>) -> Div {
        let custom = &dashboard.settings.macro_tags;
        let buttons = row()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(title_input(&self.name, "标签名称")),
            )
            .when(self.editing.is_some(), |bar| {
                bar.child(
                    action_button("cancel-tag-edit", "取消")
                        .on_click(cx.listener(|this, _, w, cx| this.manage_tags(w, cx))),
                )
            })
            .child(
                action_button(
                    "save-tag",
                    if self.editing.is_some() {
                        "保存名称"
                    } else {
                        "新建标签"
                    },
                )
                .primary()
                .on_click(cx.listener(|this, _, w, cx| this.commit_tag(w, cx))),
            );
        let builtins = BUILTIN_TAGS
            .iter()
            .map(|tag| tag.name.as_str())
            .collect::<Vec<_>>()
            .join("、");
        let mut page =
            column()
                .child(
                    row()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(18.))
                                .line_height(px(22.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("管理标签"),
                        )
                        .child(action_button("close-manager", "返回组合动作").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.library.manager = None;
                                this.library.deleting = None;
                                cx.notify();
                            }),
                        )),
                )
                .child(
                    row()
                        .child(heading("内置标签"))
                        .child(caption("· 只读", cx)),
                )
                .child(div().text_size(px(BODY_SIZE)).child(builtins))
                .child(heading("自定义标签"))
                .child(buttons);
        if self.editing.is_none() {
            page = page.children(dashboard.undo_controls(cx));
        }
        page.children(custom.iter().enumerate().map(|(i, tag)| {
            let count = dashboard
                .settings
                .macros
                .iter()
                .filter(|m| m.tags.contains(&tag.id))
                .count();
            let deleting = dashboard.library.deleting == Some(i);
            let detail = if deleting {
                format!("将从 {count} 个组合动作中移除此标签，保留所有动作和绑定。")
            } else {
                format!("{count} 个组合动作")
            };
            let line = row()
                .py_2()
                .child(details(tag.name.clone(), detail, cx).font_weight(FontWeight::NORMAL));
            if deleting {
                line.child(
                    Button::new(("cancel-tag-delete", i))
                        .small()
                        .body_label("取消")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.library.deleting = None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new(("confirm-tag-delete", i))
                        .small()
                        .danger()
                        .body_label("确认删除")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change_library(Some(LibraryItem::Tag(i)), cx)
                        })),
                )
            } else {
                line.child(
                    Button::new(("rename-tag", i))
                        .small()
                        .sized_label("改名", 11.)
                        .disabled(self.editing.is_some())
                        .on_click(cx.listener(move |this, _, w, cx| this.edit_tag(i, w, cx))),
                )
                .child(
                    Button::new(("remove-tag", i))
                        .small()
                        .ghost()
                        .sized_label("删除", 11.)
                        .disabled(self.editing.is_some())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.library.deleting = Some(i);
                            cx.notify();
                        })),
                )
            }
        }))
    }
}
