use super::*;

pub(super) enum Manager {
    Catalog,
    Edit {
        name: Entity<InputState>,
        index: Option<usize>,
        error: Option<String>,
    },
    Delete(usize),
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
        self.tools.stop();
        self.library.deleting = None;
        self.library.manager = Some(Manager::Catalog);
        self.focus.focus(w, cx);
        cx.notify();
    }

    fn edit_tag(&mut self, index: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let initial = index
            .map(|i| self.settings.macro_tags[i].name.clone())
            .unwrap_or_default();
        let name = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder(tr("标签名称", "Tag name"))
                .default_value(initial)
        });
        cx.subscribe_in(&name, w, |this, _, ev: &InputEvent, w, cx| match ev {
            InputEvent::PressEnter {
                secondary: false,
                shift: false,
            } => this.commit_tag(w, cx),
            InputEvent::Change => {
                if let Some(Manager::Edit { error, .. }) = &mut this.library.manager {
                    *error = None;
                    cx.notify();
                }
            }
            _ => (),
        })
        .detach();
        name.focus_handle(cx).focus(w, cx);
        self.library.manager = Some(Manager::Edit {
            name,
            index,
            error: None,
        });
        cx.notify();
    }

    fn commit_tag(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Manager::Edit { name, index, error }) = &mut self.library.manager else {
            return;
        };
        let mut next = self.settings.clone();
        let draft = name.read(cx).value().trim().to_owned();
        if let Some(i) = index {
            next.macro_tags[*i].name = draft;
        } else {
            let id = editor::fresh_id("tag", next.tags().map(|tag| tag.id.as_str()), &self.undo);
            next.macro_tags.push(MacroTag { id, name: draft });
        }
        if let Err(message) = next.save(&self.path) {
            *error = Some(message);
            name.focus_handle(cx).focus(w, cx);
            cx.notify();
            return;
        }
        self.settings = next;
        self.runtime.dirty = None;
        self.manage_tags(w, cx);
    }

    pub(crate) fn tag_popover(&self, draft: Option<&[String]>, cx: &Context<Self>) -> Popover {
        self.tag_picker(
            draft.unwrap_or(&self.library.tag_filter),
            draft.is_some(),
            None,
            cx,
        )
    }

    pub(super) fn tag_picker(
        &self,
        selected: &[String],
        assigning: bool,
        step: Option<usize>,
        cx: &Context<Self>,
    ) -> Popover {
        let instance = step.unwrap_or(MAX_MACRO_STEPS);
        let (id, empty, label) = if assigning {
            (
                "macro-tag-assignment",
                tr("选择标签", "Select tags"),
                tr("选择动作标签", "Select macro tags"),
            )
        } else {
            (
                "macro-tag-filter",
                tr("全部标签", "All tags"),
                tr("按标签筛选组合动作", "Filter macros by tag"),
            )
        };
        let names = self
            .settings
            .tags()
            .filter(|t| selected.contains(&t.id))
            .map(|tag| self.settings.tag_name(tag))
            .collect::<Vec<_>>();
        let mut visible = names.len().min(if assigning { 5 } else { 2 });
        let limit = if assigning { 32 } else { 12 };
        while visible > 0
            && names[..visible]
                .iter()
                .map(|n| n.chars().count() + 1)
                .sum::<usize>()
                > limit
        {
            visible -= 1;
        }
        let chip = |name: String| {
            div()
                .h(px(20.))
                .line_height(px(18.))
                .text_size(px(BODY_SIZE))
                .px(px(6.))
                .rounded(px(4.))
                .bg(cx.theme().foreground.opacity(0.045))
                .border_1()
                .border_color(cx.theme().border)
                .child(name)
        };
        let trigger = Button::new((id, instance))
            .w_full()
            .small()
            .h(px(28.))
            .dropdown_caret(true)
            .accessibility_label(label)
            .tooltip(tr(
                "可选择多个标签，再次点击可取消",
                "Choose multiple tags. Click again to deselect.",
            ))
            .child(
                row()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .gap_1()
                    .when(names.is_empty(), |d| {
                        d.child(control_label(empty.into(), BODY_SIZE, FontWeight::NORMAL))
                    })
                    .children(names[..visible].iter().map(|n| chip((*n).to_owned())))
                    .when(visible < names.len(), |d| {
                        d.child(chip(format!("+{}", names.len() - visible)))
                    }),
            );
        let colors = dashboard::palette(self.settings.accent, cx.theme().is_dark());
        let items = (!assigning)
            .then_some((tr("全部标签", "All tags"), None))
            .into_iter()
            .chain(
                self.settings
                    .tags()
                    .map(|t| (self.settings.tag_name(t), Some(t.id.clone()))),
            );
        let list = div()
            .id(if assigning {
                "assign-tags"
            } else {
                "filter-tags"
            })
            .max_h(px(320.))
            .overflow_y_scrollbar()
            .children(items.enumerate().map(|(i, (name, tag))| {
                let checked = tag
                    .as_ref()
                    .map_or_else(|| selected.is_empty(), |id| selected.contains(id));
                let title = name.to_owned();
                row()
                    .id((id, i * (MAX_MACRO_STEPS + 1) + instance))
                    .cursor_pointer()
                    .px_2()
                    .h(px(28.))
                    .rounded(px(4.))
                    .when(checked, |d| d.bg(colors.selection).text_color(colors.ink))
                    .when(!checked, |d| d.hover(|h| h.bg(cx.theme().muted)))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_size(px(BODY_SIZE))
                            .child(title.clone()),
                    )
                    .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                    .when(checked, |d| d.child(Icon::new(Symbol::Check).size(px(14.))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(i) = step {
                            this.change_step_filter(
                                i,
                                |tags| {
                                    if let Some(tag) = &tag {
                                        toggle(tags, tag)
                                    } else {
                                        tags.clear()
                                    }
                                },
                                cx,
                            );
                        } else if assigning {
                            if let (Some(editor), Some(tag)) = (&mut this.library.editor, &tag) {
                                toggle(&mut editor.tags, tag);
                                this.store_macro(cx);
                            }
                        } else if let Some(tag) = &tag {
                            toggle(&mut this.library.tag_filter, tag);
                        } else {
                            this.library.tag_filter.clear();
                        }
                        cx.notify();
                    }))
            }));
        Popover::new((
            if assigning {
                "macro-assignment-popup"
            } else {
                "macro-filter-popup"
            },
            instance,
        ))
        .trigger_style(gpui_kit::StyleRefinement::default().flex_1().min_w(px(0.)))
        .trigger(trigger)
        .w(px(220.))
        .p_1()
        .child(list)
    }
}

impl Manager {
    pub(super) fn is_catalog(&self) -> bool {
        matches!(self, Self::Catalog)
    }

    pub(super) fn render(&self, dashboard: &Dashboard, cx: &Context<Dashboard>) -> Div {
        let custom = &dashboard.settings.macro_tags;
        let cancel = || {
            action_button("cancel-tag", tr("取消", "Cancel"))
                .on_click(cx.listener(|this, _, w, cx| this.manage_tags(w, cx)))
        };
        match self {
            Self::Edit { name, index, error } => column()
                .gap_4()
                .child(dialog_title(if index.is_some() {
                    tr("修改标签名称", "Rename tag")
                } else {
                    tr("新建标签", "New tag")
                }))
                .child(
                    column()
                        .gap_2()
                        .child(tr("标签名称", "Tag name"))
                        .child(title_input(name, tr("标签名称", "Tag name")))
                        .when_some(error.clone(), |d, msg| {
                            d.child(caption(msg, cx).text_color(cx.theme().danger))
                        }),
                )
                .child(
                    row().justify_end().child(cancel()).child(
                        action_button("save-tag", tr("保存", "Save"))
                            .primary()
                            .on_click(cx.listener(|this, _, w, cx| this.commit_tag(w, cx))),
                    ),
                ),
            &Self::Delete(i) => {
                let tag = &custom[i];
                let count = dashboard
                    .settings
                    .macros
                    .iter()
                    .filter(|m| m.tags.contains(&tag.id))
                    .count();
                let detail = if count > 0 {
                    let noun = if count == 1 { "macro" } else { "macros" };
                    tr_format!(
                        "将从 {count} 个组合动作中移除此标签，动作及按键绑定会保留。",
                        "Remove this tag from {count} {noun}. All actions and button mappings are kept."
                    )
                } else {
                    tr("目前没有组合动作使用此标签。", "No macros use this tag.").to_owned()
                };
                column()
                    .gap_4()
                    .child(
                        heading(tr_format!("删除「{}」？", "Delete “{}”?", tag.name))
                            .text_size(px(18.))
                            .line_height(px(22.)),
                    )
                    .child(caption(detail, cx).text_size(px(BODY_SIZE)))
                    .child(
                        row().justify_end().child(cancel()).child(
                            action_button("confirm-tag-delete", tr("删除标签", "Delete tag"))
                                .danger()
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.change_library(Some(LibraryItem::Tag(i)), cx);
                                    this.manage_tags(w, cx);
                                })),
                        ),
                    )
            }
            Self::Catalog => column()
                .gap_4()
                .child(dialog_title(tr("管理标签", "Manage tags")))
                .child(
                    column()
                        .gap_2()
                        .child(
                            row()
                                .child(heading(tr("内置标签", "Built-in tags")))
                                .child(
                                    Icon::new(Symbol::Lock)
                                        .size(px(12.))
                                        .text_color(cx.theme().muted_foreground),
                                )
                                .child(caption(tr("只读", "Read-only"), cx)),
                        )
                        .child(row().flex_wrap().children(BUILTIN_TAGS.iter().map(|tag| {
                            div().w(px(94.)).flex().child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.))
                                    .bg(cx.theme().foreground.opacity(0.045))
                                    .child(dashboard.settings.tag_name(tag).to_owned()),
                            )
                        }))),
                )
                .child(
                    row()
                        .justify_between()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .pt_4()
                        .child(heading(tr("自定义标签", "Custom tags")))
                        .child(
                            action_button("new-tag", tr("新建标签", "New tag"))
                                .icon(Icon::new(Symbol::Plus))
                                .on_click(cx.listener(|this, _, w, cx| this.edit_tag(None, w, cx))),
                        ),
                )
                .when(custom.is_empty(), |d| {
                    d.child(
                        caption(tr("暂无自定义标签", "No custom tags"), cx)
                            .py_2()
                            .text_size(px(BODY_SIZE)),
                    )
                })
                .when(!custom.is_empty(), |d| {
                    d.child(
                        div()
                            .id("custom-tags")
                            .max_h(px(240.))
                            .overflow_y_scrollbar()
                            .pr_2()
                            .children(custom.iter().enumerate().map(|(i, tag)| {
                                let name = tag.name.clone();
                                row()
                                    .h(px(34.))
                                    .when(i > 0, |d| d.border_t_1().border_color(cx.theme().border))
                                    .child(
                                        div()
                                            .flex_1()
                                            .truncate()
                                            .child(name.clone())
                                            .id(("tag-name", i))
                                            .tooltip(move |w, cx| {
                                                Tooltip::new(name.clone()).build(w, cx)
                                            }),
                                    )
                                    .child(
                                        Button::new(("rename-tag", i))
                                            .xsmall()
                                            .sized_label(tr("改名", "Rename"), 11.)
                                            .accessibility_label(tr_format!(
                                                "修改「{}」名称",
                                                "Rename “{}”",
                                                tag.name
                                            ))
                                            .on_click(cx.listener(move |this, _, w, cx| {
                                                this.edit_tag(Some(i), w, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new(("remove-tag", i))
                                            .xsmall()
                                            .ghost()
                                            .text_color(cx.theme().danger)
                                            .sized_label(tr("删除", "Delete"), 11.)
                                            .accessibility_label(tr_format!(
                                                "删除「{}」",
                                                "Delete “{}”",
                                                tag.name
                                            ))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.library.manager = Some(Manager::Delete(i));
                                                cx.notify();
                                            })),
                                    )
                            })),
                    )
                })
                .child(
                    row().justify_end().child(
                        action_button("close-manager", tr("完成", "Done"))
                            .primary()
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.library.manager = None;
                                this.focus.focus(w, cx);
                                cx.notify();
                            })),
                    ),
                ),
        }
    }
}
