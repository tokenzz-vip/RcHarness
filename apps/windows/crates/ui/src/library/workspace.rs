use super::*;

#[derive(Default)]
pub(super) struct MacroFilter {
    query: String,
    tags: Vec<String>,
}

impl MacroFilter {
    pub(super) fn remove_tag(&mut self, id: &str) {
        self.tags.retain(|tag| tag != id);
    }

    // A rename or tag assignment can hide the edited macro. As in MacrosPage,
    // only a change to the sidebar filter should move the editor to another row.
    fn should_reselect(
        &mut self,
        query: &str,
        tags: &[String],
        selected: Option<usize>,
        visible: &[usize],
    ) -> bool {
        if self.query == query && self.tags == tags {
            return false;
        }
        query.clone_into(&mut self.query);
        tags.clone_into(&mut self.tags);
        selected.is_some_and(|i| !visible.contains(&i))
    }
}

fn sidebar(
    title: &'static str,
    prompt: &'static str,
    search: &Entity<InputState>,
    controls: Div,
    below_search: Option<Div>,
    cx: &App,
) -> Div {
    div()
        .w(px(253.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .min_h(px(0.))
        .border_r_1()
        .border_color(cx.theme().border)
        .bg(rgb(if cx.theme().is_dark() {
            0x202020
        } else {
            0xf2f2f2
        }))
        .child(
            row()
                .h(px(48.))
                .flex_shrink_0()
                .px_4()
                .justify_between()
                .child(heading(title))
                .child(controls),
        )
        .child(
            column()
                .gap_2()
                .px_4()
                .pb_3()
                .child(search_input(search, prompt, cx))
                .children(below_search),
        )
}

fn workspace(page: Page, side: Div, detail: impl IntoElement, cx: &App) -> Div {
    div()
        .size_full()
        .flex()
        .overflow_hidden()
        .when(page == Page::Profiles, |d| {
            d.rounded(px(10.))
                .border_1()
                .border_color(cx.theme().border)
        })
        .bg(page_bg(cx))
        .child(side)
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .min_w(px(0.))
                .when(page == Page::Macros, |d| d.p_5())
                .child(detail),
        )
}

fn add(title: &'static str, cx: &Context<Dashboard>) -> Button {
    Button::new("library-add")
        .secondary()
        .small()
        .h(px(28.))
        .w(px(36.))
        .icon(Icon::new(Symbol::Plus))
        .accessibility_label(title)
        .tooltip(title)
        .on_click(cx.listener(|this, _, w, cx| {
            this.library
                .search
                .update(cx, |f, cx| f.set_value("", w, cx));
            this.edit_item(None, w, cx);
        }))
}

impl Dashboard {
    pub(super) fn profiles(&mut self, w: &Window, cx: &Context<Self>) -> Div {
        let s = &self.settings;
        let colors = dashboard::palette(s.accent, cx.theme().is_dark());
        let config = s.current();
        let query = self.library.search.read(cx).value().trim().to_lowercase();
        let items = config
            .profiles
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let names = s
                    .apps
                    .iter()
                    .filter(|a| a.profiles.get(&s.selected_remote) == Some(&p.id))
                    .collect::<Vec<_>>();
                let title = s.profile_label(p);
                if !title.to_lowercase().contains(&query)
                    && !names.iter().any(|a| a.name.to_lowercase().contains(&query))
                {
                    return None;
                }
                Some((i, title, names))
            })
            .collect::<Vec<_>>();
        let target = items
            .iter()
            .find(|(i, _, _)| Some(*i) == self.library.profile_preview)
            .or_else(|| {
                items
                    .iter()
                    .find(|(i, _, _)| config.profiles[*i].id == config.active_profile)
            })
            .or_else(|| items.first());
        let visible: Vec<_> = items.iter().map(|(i, _, _)| *i).collect();
        let current = target.and_then(|(i, _, _)| visible.iter().position(|n| n == i));
        if let Some(row) = current {
            self.library.reveal_selection(visible[row], row);
        }
        let mut list = div()
            .flex_1()
            .min_h(px(0.))
            .id("profiles")
            .track_focus(&self.library.list_focus)
            .overflow_y_scroll()
            .track_scroll(&self.library.list)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, w, cx| {
                if let Some(delta) = arrow_delta(event) {
                    cx.stop_propagation();
                    w.prevent_default();
                    if let Some(i) = current
                        .and_then(|row| row.checked_add_signed(delta))
                        .and_then(|row| visible.get(row))
                    {
                        this.library.profile_preview = Some(*i);
                        cx.notify();
                    }
                }
            }))
            .p_2()
            .border_t_1()
            .border_color(cx.theme().border);
        for (i, title, apps) in &items {
            let i = *i;
            let p = &config.profiles[i];
            let selected = target.is_some_and(|t| t.0 == i);
            let summary = if apps.is_empty() {
                "未绑定应用".to_owned()
            } else {
                apps.iter()
                    .map(|a| a.name.as_str())
                    .collect::<Vec<_>>()
                    .join("、")
            };
            let hint = format!("{title} · {summary}");
            list = list.child(
                row()
                    .id(("preview-profile", i))
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                    .when(selected && self.library.list_focus.is_focused(w), |d| {
                        d.border_1().border_color(colors.ink)
                    })
                    .h(px(52.))
                    .mb_1()
                    .px_2()
                    .cursor_pointer()
                    .rounded_md()
                    .when(selected, |d| d.bg(colors.selection).text_color(colors.ink))
                    .when(!selected, |d| d.hover(|d| d.bg(cx.theme().muted)))
                    .child(
                        div()
                            .size(px(32.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .bg(cx.theme().foreground.opacity(0.075))
                            .when(!selected, |d| d.text_color(cx.theme().muted_foreground))
                            .child(
                                Icon::new(if apps.is_empty() {
                                    Symbol::Keyboard
                                } else {
                                    Symbol::Square
                                })
                                .size(px(18.)),
                            ),
                    )
                    .child(details(title.clone(), summary, cx).gap_1())
                    .when(config.active_profile == p.id, |d| {
                        d.child(
                            if s.mapping_enabled {
                                Icon::new(Symbol::CircleCheck).text_color(colors.ink)
                            } else {
                                Icon::new(Symbol::CirclePause)
                                    .text_color(cx.theme().muted_foreground)
                            }
                            .size(px(15.)),
                        )
                    })
                    .when(config.default_profile == p.id, |d| {
                        d.child(caption("默认", cx).flex_shrink_0())
                    })
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.library.list_focus.focus(w, cx);
                        this.library.profile_preview = Some(i);
                        this.library.deleting = None;
                        cx.notify();
                    })),
            );
        }
        let side = sidebar(
            "全部方案",
            "搜索方案或应用",
            &self.library.search,
            row().child(add("新建方案", cx)),
            None,
            cx,
        )
        .child(list.vertical_scrollbar(&self.library.list));
        let Some((i, title, apps)) = target else {
            return workspace(
                Page::Profiles,
                side,
                div().size_full().flex().items_center().child(empty_state(
                    Icon::new(Symbol::Search),
                    "没有匹配的方案",
                    "试试其他方案名称或绑定应用名称。",
                    cx,
                )),
                cx,
            );
        };
        let i = *i;
        let p = &config.profiles[i];
        let default = config.default_profile == p.id;
        let status = |label, color: gpui_kit::Hsla| {
            caption(label, cx)
                .line_height(px(15.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .bg(color.opacity(0.1))
                .rounded_full()
                .px(px(9.))
                .py(px(5.))
                .flex_shrink_0()
        };
        let header = row()
            .child(
                div()
                    .size(px(48.))
                    .mr_2()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(if let Some(app) = apps.first() {
                        app_icon(&app.exe, 36.)
                    } else {
                        Icon::new(Symbol::Keyboard)
                            .size(px(25.))
                            .text_color(colors.ink)
                            .into_any_element()
                    }),
            )
            .child(
                heading(title.clone())
                    .text_size(px(18.))
                    .line_height(px(22.))
                    .min_w(px(0.))
                    .truncate(),
            )
            .when(default, |r| {
                r.child(
                    status("默认", cx.theme().muted_foreground)
                        .id("default-help")
                        .tooltip(|w, cx| {
                            Tooltip::new("前台应用没有绑定可用方案时，使用此方案。").build(w, cx)
                        }),
                )
            })
            .when(config.active_profile == p.id, |r| {
                r.child(if s.mapping_enabled {
                    status("当前生效", colors.ink)
                } else {
                    status("映射已暂停", cx.theme().warning)
                })
            })
            .child(div().flex_1())
            .child(
                action_button("edit-bindings", "编辑按键")
                    .primary()
                    .icon(Icon::new(Symbol::Pencil))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        let c = this.settings.current_mut();
                        c.active_profile = c.profiles[i].id.clone();
                        this.save(cx);
                        this.navigate(Page::Mapping, w, cx);
                    })),
            );
        let actions = row()
            .flex_grow(1.)
            .justify_end()
            .flex_wrap()
            .when(!default, |r| {
                r.child(
                    action_button("default-profile", "设为默认").on_click(cx.listener(
                        move |this, _, _, cx| {
                            let remote = this.settings.current_mut();
                            let was_default = remote.active_profile == remote.default_profile;
                            remote.default_profile = remote.profiles[i].id.clone();
                            if was_default {
                                this.settings.activate_app(&this.runtime.front);
                            }
                            if this.save(cx) {
                                this.notices.success(format!(
                                    "已将「{}」设为当前型号的默认方案",
                                    this.settings
                                        .profile_label(&this.settings.current().profiles[i])
                                ));
                            }
                        },
                    )),
                )
            })
            .child(
                action_button("copy-profile", "复制方案")
                    .on_click(cx.listener(move |this, _, w, cx| this.duplicate_profile(i, w, cx))),
            )
            .when(!default || p.id != "default", |d| {
                d.child(edit_button(i, "重命名", cx))
            });
        let actions = self
            .library_row(
                i,
                actions,
                !default && !p.is_builtin() && apps.is_empty(),
                cx,
            )
            .child(
                action_button("manage-bindings", "管理绑定")
                    .on_click(cx.listener(|this, _, w, cx| this.navigate(Page::Apps, w, cx))),
            );
        let info = card(cx)
            .p(px(15.))
            .gap_3()
            .flex_shrink_0()
            .child(header)
            .child(
                row()
                    .flex_wrap()
                    .gap_y_3()
                    .child(
                        row()
                            .flex_wrap()
                            .child(Icon::new(Symbol::Link).size(px(14.)))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("绑定应用"))
                            .when(apps.is_empty(), |r| {
                                r.child(caption("未绑定应用", cx).text_size(px(BODY_SIZE)))
                            })
                            .children(apps.iter().enumerate().map(|(index, app)| {
                                let hint = if app.enabled {
                                    app.name.clone()
                                } else {
                                    format!("{}（已停用）", app.name)
                                };
                                div()
                                    .relative()
                                    .size(px(28.))
                                    .flex_shrink_0()
                                    .p(px(2.))
                                    .id(("profile-app", index))
                                    .aria_label(hint.clone())
                                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                                    .child(
                                        div()
                                            .when(!app.enabled, |d| d.opacity(0.65))
                                            .child(app_icon(&app.exe, 24.)),
                                    )
                                    .when(!app.enabled, |d| {
                                        d.child(
                                            div()
                                                .absolute()
                                                .bottom_0()
                                                .right_0()
                                                .rounded_full()
                                                .bg(page_bg(cx))
                                                .child(
                                                    Icon::new(Symbol::CirclePause)
                                                        .size(px(11.))
                                                        .text_color(cx.theme().muted_foreground),
                                                ),
                                        )
                                    })
                            })),
                    )
                    .child(actions),
            );
        workspace(
            Page::Profiles,
            side,
            scrolled(
                "profile-details",
                column().items_center().p_4().child(
                    column()
                        .max_w(px(880.))
                        .gap_4()
                        .child(info)
                        .child(self.profile_preview(i, cx)),
                ),
            ),
            cx,
        )
    }

    pub(super) fn macros(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let colors = dashboard::palette(self.settings.accent, cx.theme().is_dark());
        let search = self.library.search.read(cx).value();
        let query = search.trim().to_lowercase();
        let visible = self
            .settings
            .macros
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                m.matches_tags(&self.library.tag_filter) && m.name.to_lowercase().contains(&query)
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if self.library.macro_filter.should_reselect(
            &search,
            &self.library.tag_filter,
            self.library.editor.as_ref().and_then(|e| e.index),
            &visible,
        ) {
            self.library.editor = None;
        }
        if self.library.editor.is_none()
            && let Some(&i) = visible.first()
        {
            self.edit_item(Some(i), w, cx);
        }
        let selected = self.library.editor.as_ref().and_then(|e| e.index);
        if let Some(i) = selected
            && let Some(row) = visible.iter().position(|n| *n == i)
        {
            self.library.reveal_selection(i, row);
        }
        let controls = row()
            .child(
                Button::new("manage-tags")
                    .secondary()
                    .small()
                    .w(px(36.))
                    .h(px(28.))
                    .icon(Icon::new(Symbol::Tag))
                    .accessibility_label("管理标签")
                    .tooltip("管理标签")
                    .on_click(cx.listener(|this, _, w, cx| this.manage_tags(w, cx))),
            )
            .child(add("新建组合动作", cx));
        let mut list = div()
            .flex_1()
            .min_h(px(0.))
            .id("macros")
            .overflow_y_scroll()
            .p_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .track_scroll(&self.library.list);
        if self.settings.macros.is_empty() {
            list = list
                .child(empty_state(
                    Page::Macros.symbol(),
                    "还没有组合动作",
                    "把多个本机操作连成一次顺手的按键。",
                    cx,
                ))
                .child(
                    action_button("create-first", "创建第一个组合动作")
                        .w_full()
                        .primary()
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.library
                                .search
                                .update(cx, |f, cx| f.set_value("", w, cx));
                            this.edit_item(None, w, cx);
                        })),
                );
        } else if visible.is_empty() {
            list = list
                .child(empty_state(
                    Icon::new(Symbol::Search),
                    "没有匹配的组合动作",
                    "试试其他名称或标签。",
                    cx,
                ))
                .child(
                    Button::new("reset-filter")
                        .small()
                        .ghost()
                        .body_label("显示全部动作")
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.library
                                .search
                                .update(cx, |f, cx| f.set_value("", w, cx));
                            this.library.tag_filter.clear();
                            cx.notify();
                        })),
                );
        }
        for i in visible {
            let item = &self.settings.macros[i];
            let tags = self
                .settings
                .tags()
                .filter(|t| item.tags.contains(&t.id))
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>()
                .join(" · ");
            let desc = if tags.is_empty() {
                format!("{} 个步骤", item.steps.len())
            } else {
                format!("{} 个步骤 · {tags}", item.steps.len())
            };
            let name = item.name.clone();
            list = list.child(
                row()
                    .id(("macro", i))
                    .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
                    .px_3()
                    .mb_1()
                    .h(px(48.))
                    .rounded_md()
                    .cursor_pointer()
                    .when(selected == Some(i), |d| {
                        d.bg(colors.selection).text_color(colors.ink)
                    })
                    .when(selected != Some(i), |d| d.hover(|d| d.bg(cx.theme().muted)))
                    .child(details(item.name.clone(), desc, cx))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if selected != Some(i) {
                            this.edit_item(Some(i), w, cx)
                        }
                    })),
            );
        }
        let side = sidebar(
            "组合动作",
            "搜索组合动作",
            &self.library.search,
            controls,
            Some(row().child(self.tag_popover(None, cx))),
            cx,
        )
        .child(list.vertical_scrollbar(&self.library.list));
        let Some(editor) = &self.library.editor else {
            return workspace(
                Page::Macros,
                side,
                div().size_full().flex().items_center().child(empty_state(
                    Page::Macros.symbol(),
                    "选择一个组合动作",
                    "选择后可编辑执行步骤和遥控器绑定。",
                    cx,
                )),
                cx,
            );
        };
        let mut right = card(cx)
            .h_full()
            .p(px(15.))
            .gap_4()
            .child(
                row()
                    .child(
                        Icon::new(Symbol::SlidersHorizontal)
                            .size(px(16.))
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(heading("编辑组合动作")),
            )
            .child(editor.render(self, cx).flex_1().min_h(px(0.)));
        if let Some(i) = selected {
            let actions = self.library_row(
                i,
                row()
                    .justify_between()
                    .pt_4()
                    .border_t_1()
                    .border_color(cx.theme().border),
                true,
                cx,
            );
            let actions = actions.child(
                binding::button(i, Action::Macro(self.settings.macros[i].id.clone()), cx)
                    .disabled(editor.error.is_some())
                    .tooltip(if editor.error.is_some() {
                        "请先完成步骤配置"
                    } else {
                        "把此动作绑定到遥控器按键"
                    })
                    .primary(),
            );
            right = right.child(actions);
        }
        workspace(Page::Macros, side, right, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::MacroFilter;

    #[test]
    fn macro_selection_follows_filter_changes_but_not_edits() {
        let mut filter = MacroFilter::default();
        let tags = ["a".to_owned()];
        let both = ["a".to_owned(), "b".to_owned()];
        assert!(!filter.should_reselect("", &both, Some(2), &[1, 2]));
        filter.remove_tag("b");
        assert!(!filter.should_reselect("", &tags, Some(2), &[1]));
        assert!(!filter.should_reselect("", &tags, Some(2), &[1, 2]));
        // Removing A in the editor must not send the next tag click to row 1.
        assert!(!filter.should_reselect("", &tags, Some(2), &[1]));
        assert!(filter.should_reselect("copy", &tags, Some(2), &[1]));
        // A rename can remove the last match without closing the editor.
        assert!(!filter.should_reselect("copy", &tags, Some(1), &[]));
        assert!(filter.should_reselect("copy", &[], Some(1), &[2]));
        assert!(!filter.should_reselect("", &[], None, &[1, 2]));
    }
}
