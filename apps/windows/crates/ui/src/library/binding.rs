//! Library actions preview the exact destination before changing a binding.
use super::*;

const GESTURES: [&str; 3] = ["单击", "双击", "长按"];

pub(super) struct Assignment {
    action: Action,
    profile: String,
    key: String,
    slot: usize,
}

pub(super) fn button(i: usize, action: Action, cx: &Context<Dashboard>) -> Button {
    action_button(("bind-item", i), "绑定到遥控器")
        .icon(Icon::new(Symbol::Gamepad2))
        .tooltip("绑定到遥控器")
        .on_click(cx.listener(move |this, _, _, cx| {
            this.library.deleting = None;
            this.library.binding = Some(Assignment {
                action: action.clone(),
                profile: this.settings.current().active_profile.clone(),
                key: "buttonA".into(),
                slot: 0,
            });
            cx.notify();
        }))
}

impl Assignment {
    fn apply(&self, s: &mut Settings) -> Result<(), &'static str> {
        if self.key == "options" || !s.remote().supports(&self.key) {
            return Err("此按键不支持所选手势");
        }
        // A foreground change while editing must not redirect this write.
        let config = s.current_mut();
        let binding = if let Some(global) = config.globals.get_mut(&self.key) {
            global
        } else {
            config
                .profiles
                .iter_mut()
                .find(|p| p.id == self.profile)
                .ok_or("方案已变更，请重新选择")?
                .bindings
                .entry(self.key.clone())
                .or_default()
        };
        match self.slot {
            0 => binding.single = self.action.clone(),
            1 => binding.double = self.action.clone(),
            2 => binding.long = self.action.clone(),
            _ => return Err("请选择手势"),
        }
        Ok(())
    }

    pub(super) fn render(&self, s: &Settings, cx: &Context<Dashboard>) -> Div {
        let config = s.current();
        let key = &self.key;
        let profile = config.profiles.iter().find(|p| p.id == self.profile);
        let global = config.globals.get(key);
        let current = global.or_else(|| profile?.bindings.get(key));
        let previous = current
            .map(|b| s.action_label([&b.single, &b.double, &b.long][self.slot]))
            .unwrap_or_else(|| Action::Disabled.label());
        let scope = if global.is_some() {
            "全局按键 · 影响当前型号的所有方案".to_owned()
        } else {
            profile.map_or_else(String::new, |p| s.profile_label(p))
        };
        let mut page = column()
            .child(
                div()
                    .text_size(px(18.))
                    .line_height(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("绑定到遥控器"),
            )
            .child(s.action_label(&self.action));
        if let Action::Phrase(id) | Action::PhraseEnglish(id) = &self.action
            && s.phrases
                .iter()
                .any(|p| &p.id == id && !p.english_text.is_empty())
        {
            page = page.child(row().child(caption("输入内容", cx)).child(picker(
                "phrase-content",
                if matches!(self.action, Action::Phrase(_)) {
                    "内容 1"
                } else {
                    "内容 2"
                },
                vec![
                    ("内容 1".into(), Action::Phrase(id.clone())),
                    ("内容 2".into(), Action::PhraseEnglish(id.clone())),
                ],
                cx,
                |this, action, _, cx| {
                    if let Some(draft) = &mut this.library.binding {
                        draft.action = action;
                        cx.notify();
                    }
                },
            )));
        }
        let keys = s
            .remote()
            .inputs
            .iter()
            .filter(|k| *k != "options")
            .map(|k| (key_name(k).to_owned(), k.clone()))
            .collect();
        let slots = GESTURES
            .into_iter()
            .enumerate()
            .map(|(i, name)| (name.to_owned(), i))
            .collect();
        page.child(
            row()
                .child(caption("按键", cx))
                .child(picker(
                    "binding-key",
                    key_name(key).to_owned(),
                    keys,
                    cx,
                    |this, key, _, cx| {
                        if let Some(draft) = &mut this.library.binding {
                            draft.key = key;
                            cx.notify();
                        }
                    },
                ))
                .child(caption("手势", cx))
                .child(picker(
                    "binding-slot",
                    GESTURES[self.slot],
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
                .child(format!("{} · {scope}", s.remote().short_name))
                .child(caption(format!("原动作 · {previous}"), cx)),
        )
        .child(
            row()
                .justify_end()
                .child(
                    action_button("cancel-binding", "取消").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.library.binding = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    action_button("commit-binding", "保存绑定")
                        .primary()
                        .on_click(cx.listener(|this, _, _, cx| {
                            let Some(draft) = &this.library.binding else {
                                return;
                            };
                            let mut next = this.settings.clone();
                            if let Err(e) = draft.apply(&mut next) {
                                this.status = e.into();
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
        let keys = s.remote().inputs.iter().filter(|key| *key != "options");
        let mut configured = 0;
        let mut cells = Vec::new();
        for key in keys {
            let global = s.current().globals.get(key);
            let binding = global
                .or_else(|| profile.bindings.get(key))
                .cloned()
                .unwrap_or_default();
            let assigned = GESTURES
                .into_iter()
                .zip([&binding.single, &binding.double, &binding.long])
                .filter(|(_, action)| **action != Action::Disabled)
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
                                .child(key_name(key)),
                        )
                        .when(global.is_some(), |r| {
                            r.child(
                                caption("全局", cx)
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
                cell = cell.child(caption("未设置", cx));
            } else {
                configured += 1;
                for &(gesture, action) in &assigned {
                    cell = cell.child(
                        row()
                            .gap_1()
                            .when(assigned.len() > 1 || gesture != GESTURES[0], |r| {
                                r.child(caption(gesture, cx).w(px(24.)).flex_shrink_0())
                            })
                            .child(
                                caption(s.action_label(action), cx)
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
                    .child(heading("按键预览").mr_1())
                    .child(caption(format!("已设置 {configured} / {total} 个按键"), cx)),
            )
            .child(grid)
    }

    pub(super) fn deletion_preview(&self, i: usize, target: Action, cx: &Context<Self>) -> Div {
        let impact = self.settings.library_impact(&target);
        let blocked = impact.requires_unbinding();
        let mut panel = column().gap_2().child(
            row()
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_size(px(18.))
                        .line_height(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("删除「{}」", self.settings.action_label(&target))),
                )
                .child(
                    Button::new(("cancel-delete", i))
                        .small()
                        .body_label("取消")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.library.deleting = None;
                            cx.notify();
                        })),
                )
                .when(!blocked, |line| {
                    line.child(
                        Button::new(("confirm-delete", i))
                            .small()
                            .danger()
                            .body_label("确认删除")
                            .on_click(cx.listener(move |this, _, _, cx| this.remove_item(i, cx))),
                    )
                }),
        );
        if !impact.slots.is_empty() {
            let keys = impact
                .slots
                .into_iter()
                .map(key_name)
                .collect::<Vec<_>>()
                .join("、");
            panel = panel.child(
                caption(format!("删除后将解除五向分配 · {keys}"), cx).text_size(px(BODY_SIZE)),
            );
        }
        if blocked {
            panel = panel.child(
                caption(
                    format!(
                        "影响 {} 个组合动作、{} 个按键。请先解除直接引用，再删除。",
                        impact.macros.len(),
                        impact.mappings.len()
                    ),
                    cx,
                )
                .text_size(px(BODY_SIZE)),
            );
            let macros = impact.macros.into_iter().map(|usage| {
                let kind = if usage.direct {
                    "直接引用"
                } else {
                    "间接引用"
                };
                caption(format!("组合动作 · {} · {kind}", usage.item.name), cx)
                    .text_size(px(BODY_SIZE))
            });
            let mappings = impact.mappings.into_iter().map(|usage| {
                let gestures = GESTURES
                    .into_iter()
                    .zip(usage.gestures)
                    .filter_map(|(gesture, kind)| {
                        kind.map(|kind| match kind {
                            Reference::Direct => gesture.to_owned(),
                            Reference::Indirect => format!("{gesture}（间接）"),
                        })
                    })
                    .collect::<Vec<_>>()
                    .join("、");
                caption(
                    format!(
                        "{} · {} · {} · {gestures}",
                        usage.remote,
                        usage.profile.unwrap_or("全局按键"),
                        key_name(usage.key)
                    ),
                    cx,
                )
                .text_size(px(BODY_SIZE))
            });
            panel = panel.child(
                div()
                    .id(("impact", i))
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .children(macros)
                    .children(mappings),
            );
        }
        panel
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
                profile: s.current().active_profile.clone(),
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
            draft.key = "home".into();
            draft.slot = 2;
            draft.apply(&mut s).unwrap();
            assert_eq!(s.current().globals["home"].long, draft.action);
            assert_eq!(s.profile(), &front);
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
