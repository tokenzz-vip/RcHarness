//! A transient key selection. Only confirmation changes the draft or setup.
use super::*;
use gpui_kit::{
    Anchor, RenderOnce, StyleRefinement, canvas,
    component::{
        Selectable,
        popover::{Popover, PopoverState},
        scroll::ScrollableElement,
    },
};
use std::{cell::Cell, rc::Rc};

const GLYPHS: [&str; 6] = ["Win", "Win", "Alt", "Alt", "Ctrl", "Ctrl"];

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct Choice(u8);

impl Choice {
    fn from_shortcut(value: &str, tap: bool) -> Self {
        if !valid_shortcut(value) {
            return Self::default();
        }
        let mut result = Self::default();
        for token in value.split('+') {
            // Match the left-side VK aliases used by the Windows sender.
            let token = match token.trim().to_ascii_lowercase().as_str() {
                "win" | "windows" | "meta" => "LWin",
                "alt" => "LAlt",
                "ctrl" | "control" => "LCtrl",
                _ => token.trim(),
            };
            let Some(index) = VOICE_MODIFIER_KEYS
                .iter()
                .position(|k| k.eq_ignore_ascii_case(token))
            else {
                return Self::default();
            };
            if result.has(index) || result.count() == limit(tap) {
                return Self::default();
            }
            result.0 |= 1 << index;
        }
        result
    }

    fn count(self) -> u32 {
        self.0.count_ones()
    }
    fn has(self, i: usize) -> bool {
        self.0 & (1 << i) != 0
    }
    fn choose(&mut self, index: usize, tap: bool) {
        if !tap {
            self.0 = 1 << index;
        } else if self.has(index) || self.count() < 2 {
            self.0 ^= 1 << index;
        }
    }
    fn value(self) -> Option<String> {
        (self.count() != 0).then(|| {
            VOICE_MODIFIER_KEYS
                .into_iter()
                .enumerate()
                .filter_map(|(i, k)| self.has(i).then_some(k))
                .collect::<Vec<_>>()
                .join("+")
        })
    }

    fn replacement(self, original: &str, tap: bool) -> Option<String> {
        // The bitset loses spelling and press order. Keep both if the user
        // confirms the same keys, including after deselecting and reselecting.
        if self == Self::from_shortcut(original, tap) {
            return None;
        }
        self.value()
    }
}

fn limit(tap: bool) -> u32 {
    if tap { 2 } else { 1 }
}

fn layout(top: f32, bottom: f32, height: f32) -> (Anchor, f32) {
    let above = (top - 20.).max(0.);
    let below = (height - bottom - 20.).max(0.);
    if below >= 344. || below >= above {
        (Anchor::TopCenter, below.min(344.))
    } else {
        (Anchor::BottomCenter, above.min(344.))
    }
}

struct PickerState {
    bounds: Cell<Option<(f32, f32)>>,
    focus: FocusHandle,
    selected: Choice,
    open: bool,
}

type Confirm = Rc<dyn Fn(Choice, &mut Window, &mut App)>;

#[derive(IntoElement)]
struct Picker {
    tap: bool,
    value: String,
    confirm: Confirm,
}

impl Dashboard {
    pub(crate) fn voice_picker(
        &self,
        tap: bool,
        field: Option<&Entity<InputState>>,
        cx: &Context<Self>,
    ) -> Div {
        let owner = cx.weak_entity();
        let value = field.map_or_else(
            || self.settings.current().voice_shortcut.clone(),
            |field| field.read(cx).value().to_string(),
        );
        let field = field.map(Entity::downgrade);
        let original = value.clone();
        let confirm: Confirm = Rc::new(move |chosen, w, cx| {
            let Some(value) = chosen.replacement(&original, tap) else {
                return;
            };
            if let Some(target) = &field {
                let _ = target.update(cx, |field, cx| field.set_value(value, w, cx));
            } else {
                let _ = owner.update(cx, |this, cx| {
                    let r = this.settings.current_mut();
                    if r.voice_toggle != tap || r.voice_shortcut == value {
                        return;
                    }
                    let was_synced = r.sync_wechat();
                    r.set_voice_shortcut(value);
                    let sync_changed = was_synced != r.sync_wechat();
                    if let Some(g) = &mut this.guide {
                        g.configured = false;
                        g.reset_trial();
                    }
                    if sync_changed {
                        this.restart(cx);
                    } else {
                        this.save(cx);
                    }
                });
            }
        });
        row()
            .gap(px(12.))
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr("快捷键", "Shortcut")),
            )
            .child(div().flex_1().min_w(px(0.)).child(Picker {
                tap,
                value,
                confirm,
            }))
    }
}

impl RenderOnce for Picker {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            tap,
            value,
            confirm,
        } = self;
        let id = usize::from(tap);
        let initial = Choice::from_shortcut(&value, tap);
        let state = w.use_keyed_state(("voice-panel", id), cx, |_, cx| PickerState {
            bounds: Cell::new(None),
            focus: cx.focus_handle(),
            selected: initial,
            open: false,
        });
        let data = state.read(cx);
        let focus = data.focus.clone();
        let (anchor, height) = data
            .bounds
            .get()
            .map_or((Anchor::TopCenter, 344.), |(top, bottom)| {
                layout(top, bottom, w.viewport_size().height.into())
            });
        let bounds_state = state.clone();
        let opening = state.clone();
        let t = cx.theme();
        let title = if tap {
            tr("点按快捷键", "Tap shortcut")
        } else {
            tr("长按快捷键", "Hold shortcut")
        };
        let mut caps = row().gap(px(6.)).flex_1().min_w(px(0.)).overflow_hidden();
        for (i, token) in value.split('+').enumerate() {
            let label = VOICE_MODIFIER_KEYS
                .iter()
                .position(|k| k.eq_ignore_ascii_case(token.trim()))
                .map_or(token, |index| {
                    shortcut::key_title(VOICE_MODIFIER_KEYS[index])
                });
            if i > 0 {
                caps = caps.child(div().text_color(t.muted_foreground).child("+"));
            }
            caps = caps.child(
                control_label(label.to_owned().into(), CAPTION_SIZE, FontWeight::MEDIUM)
                    .line_height(px(15.))
                    .rounded(px(4.))
                    .px(px(6.))
                    .py(px(3.))
                    .bg(t.muted),
            );
        }
        let trigger = Button::new(("voice-shortcut", id))
            .w_full()
            .h(px(36.))
            .px(px(11.))
            .rounded(px(6.))
            .border_1()
            .border_color(if data.open {
                t.ring
            } else {
                t.foreground.opacity(0.12)
            })
            .tooltip(tr("打开按键选择面板", "Open key picker"))
            .accessibility_label(tr_format!(
                "{title}，当前：{}",
                "{title} · {}",
                shortcut::display(&value)
            ))
            .child(
                row()
                    .relative()
                    .w_full()
                    .child(caps)
                    .child(
                        Icon::new(if data.open {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .size(px(14.))
                        .text_color(t.muted_foreground),
                    )
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, _, cx| {
                                bounds_state.read(cx).bounds.set(Some((
                                    f32::from(bounds.center().y) - 18.,
                                    f32::from(bounds.center().y) + 18.,
                                )));
                            },
                        )
                        .absolute()
                        .inset_0(),
                    ),
            );
        Popover::new(("voice-popover", id))
            .trigger_style(StyleRefinement::default().w_full())
            .trigger(trigger)
            .anchor(anchor)
            .arrow(true)
            .track_focus(&focus)
            .p_0()
            .on_open_change(move |open, _, cx| {
                opening.update(cx, |state, cx| {
                    state.open = *open;
                    state.selected = initial;
                    cx.notify();
                })
            })
            .content(move |_, _, cx| panel(title, tap, height, &state, confirm.clone(), cx))
    }
}

fn panel(
    title: &'static str,
    tap: bool,
    height: f32,
    state: &Entity<PickerState>,
    confirm: Confirm,
    cx: &Context<PopoverState>,
) -> Div {
    let t = cx.theme();
    let data = state.read(cx);
    let chosen = data.selected;
    let count = chosen.count();
    let hint = if !tap {
        tr(
            "选择一个按键，点击其他按键即可更换",
            "Choose a key. Click another to change it.",
        )
    } else if count == 2 {
        tr(
            "已选满两个按键，先取消一个即可更换",
            "Two keys selected. Deselect one to change it.",
        )
    } else {
        tr(
            "选择一个或两个按键，再次点击可取消",
            "Choose up to two keys. Click again to deselect.",
        )
    };
    let choose = |i: usize| {
        let active = chosen.has(i);
        let disabled = tap && count == 2 && !active;
        let draft = state.clone();
        Button::new(("voice-key", i))
            .ghost()
            .h(px(40.))
            .px(px(10.))
            .flex_1()
            .rounded(px(10.))
            .border_1()
            .border_color(if active {
                t.ring.opacity(0.5)
            } else {
                t.foreground.opacity(0.10)
            })
            .bg(if active {
                t.primary.opacity(0.12)
            } else {
                t.foreground.opacity(0.028)
            })
            .toggled(active)
            .selected(active)
            .disabled(disabled)
            .accessibility_label(tr_format!(
                "{}，{}",
                "{}, {}",
                shortcut::display(VOICE_MODIFIER_KEYS[i]),
                if active {
                    tr("已选择", "Selected")
                } else {
                    tr("未选择", "Not selected")
                }
            ))
            .tooltip(if disabled {
                tr(
                    "最多选择两个按键，先取消一个已选按键即可更换",
                    "You can select up to two keys. Deselect one first.",
                )
                .to_owned()
            } else {
                shortcut::display(VOICE_MODIFIER_KEYS[i])
            })
            .child(
                row()
                    .gap(px(6.))
                    .w_full()
                    .child(
                        control_label(GLYPHS[i].into(), 12., FontWeight::MEDIUM)
                            .w(px(30.))
                            .line_height(px(24.))
                            .text_center()
                            .rounded(px(4.))
                            .bg(t.foreground.opacity(0.045)),
                    )
                    .child(
                        control_label(
                            shortcut::key_title(VOICE_MODIFIER_KEYS[i]).into(),
                            BODY_SIZE,
                            FontWeight::NORMAL,
                        )
                        .flex_1(),
                    )
                    .when(active, |d| {
                        d.child(Icon::new(IconName::Check).size(px(12.)).text_color(t.ring))
                    }),
            )
            .on_click(move |_, _, cx| {
                draft.update(cx, |state, cx| {
                    state.selected.choose(i, tap);
                    cx.notify();
                })
            })
    };
    let grid = column()
        .gap(px(8.))
        .p(px(16.))
        .child(
            Button::new("voice-fn")
                .ghost()
                .disabled(true)
                .h(px(40.))
                .px(px(10.))
                .w_full()
                .rounded(px(10.))
                .border_1()
                .border_color(t.foreground.opacity(0.10))
                .accessibility_label(tr(
                    "Fn / 地球键（Windows 不支持）",
                    "Fn / Globe (unsupported on Windows)",
                ))
                .child(
                    row()
                        .gap(px(6.))
                        .w_full()
                        .child(
                            control_label("Fn".into(), 12., FontWeight::MEDIUM)
                                .w(px(30.))
                                .line_height(px(24.))
                                .text_center()
                                .rounded(px(4.))
                                .bg(t.foreground.opacity(0.045)),
                        )
                        .child(control_label(
                            tr("地球键（Windows 不支持）", "Globe (unsupported on Windows)").into(),
                            BODY_SIZE,
                            FontWeight::NORMAL,
                        )),
                ),
        )
        .children([0, 2, 4].map(|i| row().gap(px(8.)).child(choose(i)).child(choose(i + 1))));
    let keyboard = confirm.clone();
    column()
        .gap_0()
        .w(px(360.))
        .h(px(height))
        .track_focus(&data.focus)
        .capture_key_down(cx.listener(move |popover, event: &KeyDownEvent, w, cx| {
            let key = event.keystroke.key.as_str();
            if !matches!(key, "escape" | "return" | "enter") {
                return;
            }
            cx.stop_propagation();
            w.prevent_default();
            if event.is_held {
                return;
            }
            if key == "escape" {
                popover.dismiss(w, cx);
            } else if !event.keystroke.modifiers.modified() && count > 0 {
                keyboard(chosen, w, cx);
                popover.dismiss(w, cx);
            }
        }))
        .child(
            column()
                .gap(px(4.))
                .p(px(16.))
                .border_b_1()
                .border_color(t.border)
                .child(control_label(title.into(), 18., FontWeight::SEMIBOLD).line_height(px(22.)))
                .child(
                    control_label(hint.into(), BODY_SIZE, FontWeight::NORMAL)
                        .text_color(t.muted_foreground)
                        .line_height(px(17.)),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .child(grid)
                .overflow_y_scrollbar()
                .id("voice-grid"),
        )
        .child(
            row()
                .gap(px(8.))
                .px(px(16.))
                .py(px(12.))
                .border_t_1()
                .border_color(t.border)
                .child(
                    control_label(
                        tr_format!("已选 {count} / {}", "{count} / {} selected", limit(tap)).into(),
                        BODY_SIZE,
                        FontWeight::MEDIUM,
                    )
                    .text_color(t.muted_foreground)
                    .flex_1(),
                )
                .child(
                    Button::new("voice-cancel")
                        .small()
                        .body_label(tr("取消", "Cancel"))
                        .on_click(cx.listener(|popover, _, w, cx| popover.dismiss(w, cx))),
                )
                .child(
                    Button::new("voice-accept")
                        .small()
                        .primary()
                        .disabled(count == 0)
                        .action_label(tr("使用快捷键", "Use shortcut"))
                        .on_click(cx.listener(move |popover, _, w, cx| {
                            if count > 0 {
                                confirm(chosen, w, cx);
                                popover.dismiss(w, cx);
                            }
                        })),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_modifiers_preselect_the_left_keys_without_rewriting_unchanged_shortcuts() {
        for (source, physical) in [
            ("Ctrl", "LCtrl"),
            ("Control", "LCtrl"),
            ("ALT", "LAlt"),
            ("Win", "LWin"),
            ("windows", "LWin"),
            ("Meta", "LWin"),
            ("RCtrl", "RCtrl"),
        ] {
            let mut choice = Choice::from_shortcut(source, false);
            assert_eq!(choice.value().as_deref(), Some(physical));
            assert_eq!(choice.replacement(source, false), None);
            choice.choose(1, false);
            assert_eq!(choice.replacement(source, false).as_deref(), Some("RWin"));
        }
        for source in ["Ctrl+Alt", "Alt + coNTRol", "LCtrl+LAlt", "lAlt+LCtrl"] {
            let mut choice = Choice::from_shortcut(source, true);
            assert_eq!(choice.value().as_deref(), Some("LAlt+LCtrl"));
            assert_eq!(choice.replacement(source, true), None);
            choice.choose(2, true);
            assert_eq!(choice.replacement(source, true).as_deref(), Some("LCtrl"));
            choice.choose(2, true);
            assert_eq!(choice.replacement(source, true), None);
        }
        for source in [
            "Ctrl+Control",
            "Ctrl+RCtrl",
            "Ctrl+Alt+V",
            "Shift",
            "Win+Alt+Ctrl",
        ] {
            assert_eq!(Choice::from_shortcut(source, true).count(), 0);
        }
        assert_eq!(Choice::from_shortcut("Ctrl+Alt", false).count(), 0);
    }

    #[test]
    fn hold_replaces_a_single_modifier_and_unknown_shortcuts_are_not_rewritten() {
        let mut hold = Choice::from_shortcut("Ctrl+Alt+V", false);
        assert_eq!(hold.value(), None);
        assert_eq!(Choice::from_shortcut("Ctrl+Alt+V", true).value(), None);
        assert_eq!(Choice::from_shortcut("LAlt+RAlt", false).value(), None);
        hold.choose(1, false);
        hold.choose(2, false);
        hold.choose(2, false);
        assert_eq!(hold.value().as_deref(), Some("LAlt"));
        assert_eq!(Choice::from_shortcut("Fn", true).value(), None);
    }

    #[test]
    fn tap_accepts_left_right_pairs_in_fixed_order_and_requires_deselecting_first() {
        for (i, key) in VOICE_MODIFIER_KEYS.into_iter().enumerate() {
            for j in (i + 1)..6 {
                let mut choice = Choice::default();
                choice.choose(j, true);
                choice.choose(i, true);
                let pair = choice.value().unwrap();
                assert!(valid_shortcut(&pair), "{pair}");
                assert_eq!(
                    Choice::from_shortcut(&pair, true).value(),
                    Some(pair.clone())
                );
                assert!(pair.starts_with(key));
                if let Some(third) = (0..6).find(|k| *k != i && *k != j) {
                    choice.choose(third, true);
                    assert_eq!(choice.value(), Some(pair));
                }
                choice.choose(i, true);
                choice.choose(j, true);
                assert_eq!(choice.value(), None);
            }
        }
    }

    #[test]
    fn opens_below_when_possible_otherwise_uses_larger_side_with_screen_margin() {
        assert_eq!(layout(240., 276., 772.), (Anchor::TopCenter, 344.));
        assert_eq!(layout(510., 546., 772.), (Anchor::BottomCenter, 344.));
        assert_eq!(layout(345., 381., 700.), (Anchor::BottomCenter, 325.));
    }
}
