//! Library actions preview the exact destination before changing a binding.
use super::*;

pub(super) struct Assignment {
    action: Action,
    target: mapping::ProfileTarget,
    key: String,
    slot: usize,
}

pub(super) fn button(i: usize, action: Action, cx: &Context<Dashboard>) -> Button {
    action_button(("bind-item", i), tr("绑定到遥控器", "Assign button"))
        .icon(Icon::new(Symbol::Gamepad2))
        .tooltip(tr("绑定到遥控器", "Assign button"))
        .on_click(cx.listener(move |this, _, w, cx| {
            this.tools.stop();
            this.focus.focus(w, cx);
            this.library.deleting = None;
            this.library.binding = Some(Assignment {
                action: action.clone(),
                target: mapping::ProfileTarget::capture(&this.settings),
                key: "buttonA".into(),
                slot: 0,
            });
            cx.notify();
        }))
}

impl Assignment {
    fn apply(&self, s: &mut Settings) -> Result<(), &'static str> {
        if !self.target.matches(s) {
            return Err(tr(
                "型号或编辑方案已变更，请重新选择",
                "The remote or selected profile changed. Select it again.",
            ));
        }
        s.set_binding_action(
            &self.target.profile,
            &self.key,
            self.slot,
            self.action.clone(),
        )
    }

    pub(super) fn render(&self, s: &Settings, cx: &Context<Dashboard>) -> Div {
        let config = s.current();
        let key = &self.key;
        let profile = config.profiles.iter().find(|p| p.id == self.target.profile);
        let global = config.globals.get(key);
        let current = profile.map(|p| s.profile_binding(p, key));
        let previous = current
            .map(|b| {
                let action = [&b.single, &b.double, &b.long][self.slot];
                match action {
                    Action::Shortcut(_) | Action::OpenApp(_) => mapping::card_title(s, action),
                    _ => s.action_label(action),
                }
            })
            .unwrap_or_else(|| Action::Disabled.label());
        let scope = if global.is_some() {
            tr(
                "全局按键 · 影响当前型号的所有方案",
                "Global button · All profiles for this remote",
            )
            .to_owned()
        } else {
            profile.map_or_else(String::new, |p| s.profile_label(p))
        };
        let mut page = column()
            .child(
                div()
                    .text_size(px(18.))
                    .line_height(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("绑定到遥控器", "Assign button")),
            )
            .child(s.action_label(&self.action));
        if let Action::Phrase(id) | Action::PhraseEnglish(id) = &self.action
            && s.phrases
                .iter()
                .any(|p| &p.id == id && !p.english_text.is_empty())
        {
            page = page.child(
                row()
                    .child(caption(tr("输入内容", "Insert"), cx))
                    .child(picker(
                        "phrase-content",
                        if matches!(self.action, Action::Phrase(_)) {
                            tr("内容 1", "Text 1")
                        } else {
                            tr("内容 2", "Text 2")
                        },
                        vec![
                            (tr("内容 1", "Text 1").into(), Action::Phrase(id.clone())),
                            (
                                tr("内容 2", "Text 2").into(),
                                Action::PhraseEnglish(id.clone()),
                            ),
                        ],
                        cx,
                        |this, action, _, cx| {
                            if let Some(draft) = &mut this.library.binding {
                                draft.action = action;
                                cx.notify();
                            }
                        },
                    )),
            );
        }
        let keys = s
            .remote()
            .physical_inputs()
            .filter(|k| *k != "options")
            .map(|k| (s.remote().key_name(k).to_owned(), k.clone()))
            .collect();
        let gestures = s.remote().gesture_titles(key);
        let slots = gestures
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !mapping::backlight(s.remote(), key, *i))
            .map(|(i, name)| (name.to_owned(), i))
            .collect();
        page.child(
            row()
                .child(caption(tr("按键", "Button"), cx))
                .child(picker(
                    "binding-key",
                    s.remote().key_name(key).to_owned(),
                    keys,
                    cx,
                    |this, key, _, cx| {
                        if let Some(draft) = &mut this.library.binding {
                            if mapping::backlight(this.settings.remote(), &key, draft.slot) {
                                draft.slot = 0;
                            }
                            draft.key = key;
                            cx.notify();
                        }
                    },
                ))
                .child(caption(tr("手势", "Gesture"), cx))
                .child(picker(
                    "binding-slot",
                    gestures[self.slot],
                    slots,
                    cx,
                    |this, slot, _, cx| {
                        if let Some(draft) = &mut this.library.binding {
                            draft.slot = slot;
                            cx.notify();
                        }
                    },
                )),
        )
        .child(
            column()
                .p_3()
                .rounded_lg()
                .bg(cx.theme().muted)
                .child(format!("{} · {scope}", s.remote().display_name()))
                .child(caption(
                    tr_format!("原动作 · {previous}", "Current action · {previous}"),
                    cx,
                )),
        )
        .child(
            row()
                .justify_end()
                .child(
                    action_button("cancel-binding", tr("取消", "Cancel")).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.library.binding = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    action_button("commit-binding", tr("保存绑定", "Save"))
                        .primary()
                        .on_click(cx.listener(|this, _, _, cx| {
                            let Some(draft) = &this.library.binding else {
                                return;
                            };
                            let mut next = this.settings.clone();
                            if let Err(e) = draft.apply(&mut next) {
                                this.notices.error(e);
                                cx.notify();
                                return;
                            }
                            this.save_library(next, cx);
                        })),
                ),
        )
    }
}

impl Dashboard {
    pub(super) fn profile_preview(&self, i: usize, cx: &Context<Self>) -> Div {
        let s = &self.settings;
        let colors = dashboard::palette(s.accent, cx.theme().is_dark());
        let profile = &s.current().profiles[i];
        let keys = s.remote().physical_inputs().filter(|key| *key != "options");
        let mut configured = 0;
        let mut cells = Vec::new();
        for key in keys {
            let global = s.current().globals.get(key);
            let binding = s.profile_binding(profile, key);
            let gestures = gesture_titles();
            let assigned = gestures
                .into_iter()
                .zip([&binding.single, &binding.double, &binding.long])
                .enumerate()
                .filter_map(|(slot, (gesture, action))| {
                    if mapping::backlight(s.remote(), key, slot) {
                        Some((gesture, tr("切换背光", "Backlight").to_string()))
                    } else if *action != Action::Disabled {
                        let label = match action {
                            Action::Shortcut(_) | Action::OpenApp(_) => {
                                mapping::card_title(s, action)
                            }
                            _ => s.action_label(action),
                        };
                        Some((gesture, label))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            let mut cell = div()
                .flex_1()
                .min_w(px(0.))
                .px_3()
                .py(px(10.))
                .line_height(px(15.))
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    row()
                        .line_height(px(16.))
                        .child(mapping::symbol(key).size(px(15.)))
                        .justify_between()
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(s.remote().key_name(key)),
                        )
                        .when(global.is_some(), |r| {
                            r.child(
                                caption(tr("全局", "Global"), cx)
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .line_height(px(14.))
                                    .px(px(6.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .text_color(colors.ink)
                                    .bg(colors.selection),
                            )
                        }),
                );
            if assigned.is_empty() {
                cell = cell.child(caption(tr("未设置", "None"), cx));
            } else {
                configured += 1;
                for (gesture, action) in &assigned {
                    cell = cell.child(
                        row()
                            .gap_1()
                            .when(assigned.len() > 1 || *gesture != gestures[0], |r| {
                                r.child(
                                    caption(*gesture, cx)
                                        .w(px(if english() { 44. } else { 24. }))
                                        .flex_shrink_0(),
                                )
                            })
                            .child(
                                caption(action.clone(), cx)
                                    .truncate()
                                    .flex_1()
                                    .min_w(px(0.)),
                            ),
                    );
                }
            }
            cells.push(cell);
        }
        let total = cells.len();
        let right = cells.split_off(total.div_ceil(2));
        let mut grid = div()
            .w_full()
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(page_bg(cx));
        for (i, (left, right)) in cells
            .into_iter()
            .zip(right.into_iter().chain(std::iter::once(div().flex_1())))
            .enumerate()
        {
            grid = grid.child(
                div()
                    .flex()
                    .when(i > 0, |d| d.border_t_1().border_color(cx.theme().border))
                    .child(left)
                    .child(right.border_l_1().border_color(cx.theme().border)),
            );
        }
        card(cx)
            .p(px(15.))
            .gap_3()
            .flex_shrink_0()
            .child(
                row()
                    .child(
                        Icon::new(Symbol::Keyboard)
                            .size(px(15.))
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(heading(tr("按键预览", "Button preview")).mr_1())
                    .child(caption(
                        tr_format!(
                            "已设置 {configured} / {total} 个按键",
                            "{configured} / {total} assigned"
                        ),
                        cx,
                    )),
            )
            .child(grid)
    }

    pub(super) fn deletion_preview(&self, i: usize, target: Action, cx: &Context<Self>) -> Div {
        let impact = self.settings.library_impact(&target);
        let blocked = impact.requires_unbinding();
        let title = match &target {
            Action::Phrase(_) => self.settings.phrases[i].title.clone(),
            Action::Macro(_) => self
                .settings
                .macro_name(&self.settings.macros[i])
                .to_owned(),
            _ => self.settings.action_label(&target),
        };
        let used = blocked || !impact.slots.is_empty();
        let mut panel = column()
            .gap(px(24.))
            .child(
                heading(tr_format!("删除「{title}」？", "Delete “{title}”?"))
                    .line_height(px(22.))
                    .text_size(px(18.)),
            )
            .when(used, |d| {
                d.child(
                    caption(
                        tr(
                            "该项目正在被使用，删除将影响以下配置。",
                            "This item is in use. Deleting it affects the following assignments.",
                        ),
                        cx,
                    )
                    .text_size(px(BODY_SIZE)),
                )
            });
        if !impact.slots.is_empty() {
            let count = impact.slots.len();
            let keys = impact
                .slots
                .into_iter()
                .map(key_name)
                .collect::<Vec<_>>()
                .join(tr("、", ", "));
            panel = panel.child(
                caption(
                    tr_format!(
                        "{count} 个五向分配将解除 · {keys}",
                        "Pad slots cleared ({count}) · {keys}"
                    ),
                    cx,
                )
                .text_size(px(BODY_SIZE)),
            );
        }
        if blocked {
            panel = panel.child(
                caption(
                    tr_format!(
                        "影响 {} 个组合动作、{} 个按键。请先解除直接引用，再删除。", "Macros affected · {}. Buttons affected · {}. Remove direct references before deleting.",
                        impact.macros.len(),
                        impact.mappings.len()
                    ),
                    cx,
                )
                .text_size(px(BODY_SIZE)),
            );
            let macros = impact.macros.into_iter().map(|usage| {
                let kind = if usage.direct {
                    tr("直接引用", "Direct")
                } else {
                    tr("间接引用", "Indirect")
                };
                caption(
                    tr_format!(
                        "组合动作 · {} · {kind}",
                        "Macro · {} · {kind}",
                        self.settings.macro_name(usage.item)
                    ),
                    cx,
                )
                .text_size(px(BODY_SIZE))
            });
            let mappings = impact.mappings.into_iter().map(|usage| {
                let remote = remotes().iter().find(|r| r.short_name == usage.remote);
                let key = remote.map_or(usage.key, |r| r.physical_input(usage.key));
                let mut titles = remote.map_or_else(gesture_titles, |r| r.gesture_titles(key));
                if key != usage.key {
                    titles[0] = titles[2];
                }
                let gestures = titles
                    .into_iter()
                    .zip(usage.gestures)
                    .filter_map(|(gesture, kind)| {
                        kind.map(|kind| match kind {
                            Reference::Direct => gesture.to_owned(),
                            Reference::Indirect => {
                                tr_format!("{gesture}（间接）", "{gesture} (indirect)")
                            }
                        })
                    })
                    .collect::<Vec<_>>()
                    .join(tr("、", ", "));
                caption(
                    format!(
                        "{} · {} · {} · {gestures}",
                        remote.map_or(usage.remote, Remote::display_name),
                        usage.profile.unwrap_or(tr("全局按键", "Global buttons")),
                        remote.map_or_else(|| key_name(key), |r| r.key_name(key))
                    ),
                    cx,
                )
                .text_size(px(BODY_SIZE))
            });
            panel = panel.child(
                div()
                    .id(("impact", i))
                    .max_h(px(300.))
                    .bg(cx.theme().foreground.opacity(0.045))
                    .rounded(px(10.))
                    .p_4()
                    .overflow_y_scroll()
                    .children(macros)
                    .children(mappings),
            );
        }
        panel
            .when(!blocked, |d| {
                d.child(
                    caption(tr("删除后可在窗口底部撤销，恢复原内容、顺序及五向分配。", "Use Undo at the bottom of the window to restore the item, its position and phrase pad assignments."), cx)
                        .text_size(px(BODY_SIZE)),
                )
            })
            .child(self.delete_buttons(
                i,
                (!blocked).then_some(if used { tr("仍然删除", "Delete anyway") } else { tr("删除", "Delete") }),
                cx,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binding_keeps_the_original_profile_respects_globals_and_rejects_voice() {
        for remote in remotes() {
            let mut s = Settings {
                selected_remote: remote.id.clone(),
                ..Settings::default()
            };
            let mut draft = Assignment {
                action: Action::Phrase(s.phrases[0].id.clone()),
                target: mapping::ProfileTarget::capture(&s),
                key: "buttonA".into(),
                slot: 1,
            };
            assert!(s.activate_app("Cursor.exe"));
            let front = s.profile().clone();
            draft.apply(&mut s).unwrap();
            assert_eq!(
                s.current().profiles[0].bindings["buttonA"].double,
                draft.action
            );
            assert_eq!(s.profile(), &front);
            draft.key = remote.physical_input("home").into();
            draft.slot = 2;
            draft.apply(&mut s).unwrap();
            assert_eq!(s.current().globals[&draft.key].long, draft.action);
            assert_eq!(s.profile(), &front);
            if remote.is_g10() {
                assert_eq!(s.effective_binding("home").single, draft.action);
                draft.key = "menu".into();
                let original = s.clone();
                assert!(draft.apply(&mut s).is_err());
                assert_eq!(s, original);
            }
            draft.key = "buttonA".into();
            draft.slot = 0;
            let active = s.selected_remote.clone();
            s.selected_remote = remotes()
                .iter()
                .find(|r| r.id != active)
                .unwrap()
                .id
                .clone();
            let original = s.clone();
            assert!(draft.apply(&mut s).is_err());
            assert_eq!(s, original);
            s.selected_remote = active;
            draft.key = "options".into();
            let original = s.clone();
            for slot in 0..3 {
                draft.slot = slot;
                assert!(draft.apply(&mut s).is_err());
                assert_eq!(s, original);
            }
            s.validate().unwrap();
        }
    }
}
