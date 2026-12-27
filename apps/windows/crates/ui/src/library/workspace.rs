use super::*;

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
        .bg(panel_bg(cx))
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
        .small()
        .h(px(28.))
        .w(px(36.))
        .icon(Icon::new(Symbol::Plus))
        .tooltip(title)
        .on_click(cx.listener(|this, _, w, cx| {
            this.library
                .search
                .update(cx, |f, cx| f.set_value("", w, cx));
            this.edit_item(None, false, w, cx);
        }))
}

impl Dashboard {
    pub(super) fn profiles(&self, cx: &Context<Self>) -> Div {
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
        let mut list = div()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scrollbar()
            .id("profiles")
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
            list = list.child(
                row()
                    .id(("preview-profile", i))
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
                            .bg(cx.theme().muted)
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
                    .on_click(cx.listener(move |this, _, _, cx| {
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
        .child(list);
        let Some((i, title, apps)) = target else {
            return workspace(
                Page::Profiles,
                side,
                caption("没有匹配的方案，试试其他方案名称或绑定应用名称。", cx),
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
                r.child(status("默认", cx.theme().muted_foreground))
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
        let actions =
            row()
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
                                this.save(cx);
                            },
                        )),
                    )
                })
                .child(action_button("copy-profile", "复制方案").on_click(
                    cx.listener(move |this, _, w, cx| this.edit_item(Some(i), true, w, cx)),
                ))
                .child(edit_button(i, "重命名", cx))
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
                            .children(apps.iter().map(|app| {
                                div()
                                    .size(px(28.))
                                    .p(px(2.))
                                    .when(!app.enabled, |d| d.opacity(0.65))
                                    .child(app_icon(&app.exe, 24.))
                            })),
                    )
                    .child(self.library_row(
                        i,
                        actions,
                        !default && !p.is_builtin() && apps.is_empty(),
                        cx,
                    )),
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
        let query = self.library.search.read(cx).value().trim().to_lowercase();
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
        if self
            .library
            .editor
            .as_ref()
            .is_some_and(|e| e.index.is_some_and(|i| !visible.contains(&i)))
        {
            self.library.editor = None;
        }
        if self.library.editor.is_none()
            && let Some(&i) = visible.first()
        {
            self.edit_item(Some(i), false, w, cx);
        }
        let selected = self.library.editor.as_ref().and_then(|e| e.index);
        let summary = self
            .settings
            .tags()
            .filter(|t| self.library.tag_filter.contains(&t.id))
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>()
            .join(" · ");
        let controls = row()
            .child(
                Button::new("manage-tags")
                    .small()
                    .w(px(36.))
                    .h(px(28.))
                    .icon(Icon::new(Symbol::Tag))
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
        if visible.is_empty() {
            list = list.child(caption("没有匹配的组合动作", cx)).child(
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
            list = list.child(
                row()
                    .id(("macro", i))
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
                            this.edit_item(Some(i), false, w, cx)
                        }
                    })),
            );
        }
        let side = sidebar(
            "组合动作",
            "搜索组合动作",
            &self.library.search,
            controls,
            Some(
                div().child(
                    Button::new("tag-summary")
                        .w_full()
                        .small()
                        .h(px(28.))
                        .dropdown_caret(true)
                        .body_label(if summary.is_empty() {
                            "全部标签".into()
                        } else {
                            summary.chars().take(16).collect::<String>()
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.library.expanded_filter = !this.library.expanded_filter;
                            cx.notify();
                        })),
                ),
            ),
            cx,
        )
        .when(self.library.expanded_filter, |d| {
            d.child(
                div()
                    .id("tag-scroller")
                    .max_h(px(148.))
                    .overflow_y_scroll()
                    .px_3()
                    .pb_2()
                    .child(self.tag_buttons(None, cx)),
            )
        })
        .child(list.vertical_scrollbar(&self.library.list));
        let Some(editor) = &self.library.editor else {
            return workspace(Page::Macros, side, caption("选择一个组合动作", cx), cx);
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
            let mut actions = self.library_row(
                i,
                row()
                    .justify_between()
                    .pt_4()
                    .border_t_1()
                    .border_color(cx.theme().border),
                true,
                cx,
            );
            if self.library.deleting != Some(i) {
                actions = actions.child(
                    binding::button(i, Action::Macro(self.settings.macros[i].id.clone()), cx)
                        .disabled(editor.error.is_some())
                        .primary(),
                );
            }
            right = right.child(actions);
        }
        workspace(Page::Macros, side, right, cx)
    }
}
