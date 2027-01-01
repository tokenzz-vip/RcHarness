use super::*;

// The six transparent badges come from docs/images/harness-switcher.png.
// They identify presets only, not installation or trust.
pub(crate) fn app_icon(exe: &str, size: f32) -> AnyElement {
    use std::sync::LazyLock;
    macro_rules! badge {
        ($file:literal) => {{
            static ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
                Arc::new(Image::from_bytes(
                    ImageFormat::Png,
                    include_bytes!(concat!("../../../../assets/icons/", $file, ".png")).to_vec(),
                ))
            });
            ICON.clone()
        }};
    }
    let image = match exe.to_ascii_lowercase().as_str() {
        "chatgpt.exe" => badge!("chatgpt"),
        "claude.exe" => badge!("claude"),
        "cursor.exe" => badge!("cursor"),
        "deepseek.exe" => badge!("deepseek"),
        "workbuddy.exe" => badge!("workbuddy"),
        "opencode.exe" => badge!("opencode"),
        _ => {
            return Icon::new(Symbol::SquareDashed)
                .size(px(size * 0.65))
                .into_any_element();
        }
    };
    img(image).size(px(size)).into_any_element()
}

// Turning off automatic switching leaves the profile available for editing.
fn select_bound_profile(settings: &mut Settings, index: usize) -> bool {
    let Some(id) = settings
        .apps
        .get(index)
        .and_then(|app| app.profiles.get(&settings.selected_remote))
    else {
        return false;
    };
    settings.current_mut().edited_profile = id.clone();
    true
}

impl Dashboard {
    fn edit_app_profile(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if select_bound_profile(&mut self.settings, i) {
            self.navigate(Page::Mapping, w, cx);
            self.save(cx);
        }
    }

    pub(super) fn applications(&self, cx: &Context<Self>) -> AnyElement {
        let s = &self.settings;
        let colors = dashboard::palette(s.accent, cx.theme().is_dark());
        let profiles = &s.current().profiles;
        let choices: Rc<[_]> = std::iter::once((tr("未绑定方案", "No profile").to_owned(), None))
            .chain(
                profiles
                    .iter()
                    .map(|p| (s.profile_label(p), Some(p.id.clone()))),
            )
            .collect();
        let mut body = card(cx).w_full().px(px(15.)).pt(px(15.)).flex_shrink_0()
            .child(row().child(Page::Apps.symbol().size(px(15.)).text_color(cx.theme().muted_foreground))
                .child(heading(tr("应用列表", "Apps"))).child(div().flex_1())
                .child(action_button("library-add", tr("添加应用", "Add app")).primary().w(px(94.)).icon(Icon::new(Symbol::Plus))
                    .on_click(cx.listener(|this, _, w, cx| this.edit_item(None,w,cx)))))
            .child(div().py_4().line_height(px(16.)).text_color(cx.theme().muted_foreground).child(tr_format!(
                "当前遥控器：{}。切换到下列应用时，自动启用对应方案。多个应用可共用同一方案。", "{} · Switching to a listed app activates its assigned profile. Apps can share a profile.", s.remote().display_name())));
        if s.apps.is_empty() {
            body = body.child(
                column()
                    .items_center()
                    .py_4()
                    .child(empty_state(
                        Page::Apps.symbol(),
                        tr("尚未添加应用", "No apps yet"),
                        tr(
                            "选择应用，为当前遥控器绑定专用按键方案。",
                            "Choose an app to assign a profile for this remote.",
                        ),
                        cx,
                    ))
                    .child(
                        Button::new("first-app")
                            .body_label(tr("选择一个应用", "Choose an app"))
                            .on_click(cx.listener(|this, _, w, cx| this.edit_item(None, w, cx))),
                    ),
            );
        }
        for (i, app) in s.apps.iter().enumerate() {
            let running = self
                .runtime
                .running
                .iter()
                .any(|e| e.eq_ignore_ascii_case(&app.exe));
            let builtin = is_builtin_app(&app.exe);
            let status = if !app.enabled {
                tr("已停用", "Disabled")
            } else if running {
                tr("运行中", "Running")
            } else {
                tr("未运行", "Not running")
            };
            let binding = app.profiles.get(&s.selected_remote);
            let label = profiles
                .iter()
                .find(|p| Some(&p.id) == binding)
                .map(|p| s.profile_label(p))
                .unwrap_or_else(|| tr("未绑定方案", "No profile").to_owned());
            let selected = s.mapping_enabled
                && app.enabled
                && binding == Some(&s.current().active_profile)
                && self
                    .runtime
                    .front()
                    .is_some_and(|front| front.eq_ignore_ascii_case(&app.exe));
            let help = tr_format!(
                "编辑{}绑定的按键方案",
                "Edit the profile linked to {}",
                app.name
            );
            let toggle_help = tr_format!(
                "启用「{}」的应用绑定",
                "Enable profile switching for “{}”",
                app.name
            );
            let name = row()
                .gap_3()
                .id(("app-name", i))
                .flex_1()
                .min_w(px(0.))
                .when(binding.is_some(), |d| {
                    d.cursor_pointer()
                        .role(gpui_kit::Role::Button)
                        .tab_index(0)
                        .aria_label(help.clone())
                        .tooltip(move |w, cx| Tooltip::new(help.clone()).build(w, cx))
                        .on_click(
                            cx.listener(move |this, _, w, cx| this.edit_app_profile(i, w, cx)),
                        )
                })
                .child(
                    div()
                        .size(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(!app.enabled, |d| d.opacity(0.45))
                        .child(app_icon(&app.exe, 40.)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(7.))
                        .child(
                            row()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(14.))
                                        .line_height(px(17.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(app.name.clone()),
                                )
                                .child(
                                    caption(tr("当前", "Active"), cx)
                                        .font_weight(FontWeight::MEDIUM)
                                        .px(px(6.))
                                        .py(px(2.))
                                        .line_height(px(15.))
                                        .rounded_full()
                                        .text_color(colors.ink)
                                        .bg(colors.selection)
                                        .flex_shrink_0()
                                        .when(!selected, |d| d.opacity(0.)),
                                ),
                        )
                        .child(
                            row()
                                .gap(px(5.))
                                .line_height(px(15.))
                                .child(div().size(px(7.)).rounded_full().bg(
                                    if app.enabled && running {
                                        rgb(0x35c759).into()
                                    } else {
                                        cx.theme().muted_foreground
                                    },
                                ))
                                .child(caption(status, cx))
                                .when(builtin, |r| {
                                    r.child(caption(tr("· 内置", "· Built-in"), cx))
                                }),
                        ),
                );
            let toggle = dashboard::toggle(app.enabled, cx)
                .id(("toggle-app", i))
                .tab_index(0)
                .role(gpui_kit::Role::Switch)
                .aria_toggled(app.enabled.into())
                .aria_label(toggle_help.clone())
                .tooltip(move |w, cx| Tooltip::new(toggle_help.clone()).build(w, cx))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let app = &mut this.settings.apps[i];
                    app.enabled = !app.enabled;
                    this.save(cx);
                }));
            let line = row()
                .gap(px(12.))
                .h(px(84.))
                .border_t_1()
                .border_color(cx.theme().border)
                .child(name)
                .child(div().w(px(190.)).flex().justify_end().child(shared_picker(
                    Button::new(("binding", i)).w(px(190.)).h(px(22.)),
                    label,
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
                )))
                .child(
                    Button::new(("edit-app-keys", i))
                        .xsmall()
                        .h(px(18.))
                        .min_w(px(57.))
                        .sized_label(tr("编辑方案", "Edit profile"), 11.)
                        .disabled(binding.is_none())
                        .on_click(
                            cx.listener(move |this, _, w, cx| this.edit_app_profile(i, w, cx)),
                        ),
                )
                .child(toggle)
                .child({
                    let exe = app.exe.clone();
                    let trigger = Button::new(("more-app", i))
                        .ghost()
                        .small()
                        .size(px(22.))
                        .icon(Icon::new(Symbol::Ellipsis))
                        .accessibility_label(tr_format!(
                            "{} 的更多操作",
                            "More actions for {}",
                            app.name
                        ))
                        .tooltip(tr_format!("{} 的更多操作", "More actions for {}", app.name));
                    let open = self.library.more == Some(i);
                    Popover::new(("app-menu", i))
                        .trigger(trigger)
                        .anchor(gpui_kit::Anchor::TopRight)
                        .open(open)
                        .on_open_change(cx.listener(move |this, open: &bool, _, cx| {
                            if *open {
                                this.library.more = Some(i);
                            } else if this.library.more == Some(i) {
                                this.library.more = None;
                            }
                            cx.notify();
                        }))
                        .p_1()
                        .w(px(192.))
                        .when(open, |menu| {
                            let actions = column()
                                .gap_1()
                                .child(caption(exe.clone(), cx).px_2().truncate())
                                .child(
                                    Button::new(("open-app", i))
                                        .small()
                                        .w_full()
                                        .ghost()
                                        .body_label(tr("打开应用", "Open app"))
                                        .disabled(
                                            !running && platform::program::selected(&exe).is_none(),
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Err(e) = platform::open_app(&exe) {
                                                this.notices.error(e)
                                            }
                                            this.library.more = None;
                                            cx.notify();
                                        })),
                                )
                                .child(self.program_button(i, app, cx).w_full());
                            menu.child(self.library_row(i, actions, !builtin, cx))
                        })
                });
            body = body.child(line);
        }
        scrolled(
            "application-list",
            column().gap_4().child(body).child(
                row()
                    .child(
                        Icon::new(Symbol::Info)
                            .size(px(13.))
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(caption(
                        tr(
                            "停用应用会保留绑定。移除应用绑定后，按键方案仍会保留。",
                            "Disabling an app keeps its link. Unlinking an app keeps its profile.",
                        ),
                        cx,
                    )),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_a_disabled_app_keeps_the_live_profile_and_respects_the_remote() {
        let mut s = Settings::default();
        let i = s.apps.iter().position(|a| a.exe == "Claude.exe").unwrap();
        s.apps[i].enabled = false;
        s.activate_app("Cursor.exe");
        assert!(select_bound_profile(&mut s, i));
        assert_eq!(s.edited_profile().id, "claude.exe");
        assert_eq!(s.profile().id, "cursor.exe");
        assert!(!s.apps[i].enabled);
        s.activate_app("Claude.exe");
        assert_eq!(s.profile().id, "default");
        s.apps[i].profiles.remove(&s.selected_remote);
        s.current_mut().edited_profile = "default".into();
        assert!(!select_bound_profile(&mut s, i));
        assert_eq!(s.edited_profile().id, "default");
        s.selected_remote = remotes()[1].id.clone();
        assert!(select_bound_profile(&mut s, i));
        assert_eq!(s.edited_profile().id, "claude.exe");
    }
}
