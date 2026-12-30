//! One modal keyboard for mapping, voice, setup, and macro drafts.
use super::*;
use gpui_kit::{
    Role, WeakEntity,
    component::{
        Disableable, Selectable,
        input::{Input, InputState},
        scroll::ScrollableElement,
        tooltip::Tooltip,
    },
};
use platform::keyboard_layout;
mod keyboard;
pub(super) use keyboard::title as key_title;
use keyboard::*;
mod recording;
use recording::Capture;

pub(super) fn action_name() -> &'static str {
    tr("录制的快捷键", "Recorded shortcut")
}
pub(super) fn empty() -> &'static str {
    tr("尚未设置快捷键", "No shortcut set")
}

pub(super) fn display(shortcut: &str) -> String {
    preview(shortcut, &keyboard_layout::Keycaps::new())
}

#[derive(Default)]
pub(super) struct Tools {
    recording: Option<WeakEntity<InputState>>,
    capture: Capture,
    picker: Option<Picker>,
}

struct Picker {
    field: WeakEntity<InputState>,
    selection: Selection,
    layout: keyboard_layout::Keycaps,
    focus: FocusHandle,
}

impl Tools {
    pub(super) fn recording(&self) -> Option<Entity<InputState>> {
        self.recording.as_ref()?.upgrade()
    }

    pub(super) fn stop(&mut self) {
        self.recording = None;
        self.capture = Capture::default();
    }

    pub(super) fn picking(&self) -> bool {
        self.picker.is_some()
    }
}

impl Dashboard {
    pub(super) fn shortcut_binding(
        &self,
        field: &Entity<InputState>,
        id: usize,
        cx: &Context<Self>,
    ) -> Div {
        column()
            .gap(px(8.))
            .child(
                row()
                    .child(
                        div().flex_1().min_w(px(0.)).child(
                            Input::new(field)
                                .disabled(self.tools.recording.as_ref() == Some(&field.downgrade()))
                                .appearance(false)
                                .font_family("Consolas")
                                .text_size(px(BODY_SIZE))
                                .aria_label(tr("快捷键", "Shortcut")),
                        ),
                    )
                    .child(self.shortcut_tools(field, id, cx)),
            )
            .children(self.recording_hint(field, cx))
    }

    pub(super) fn shortcut_tools(
        &self,
        value: &Entity<InputState>,
        id: usize,
        cx: &Context<Self>,
    ) -> Div {
        let target = value.downgrade();
        let recording = self.tools.recording.as_ref() == Some(&target);
        let record_target = target.clone();
        row()
            .child(
                Button::new(("pick-keys", id))
                    .small()
                    .body_label(tr("键盘选键", "Pick keys"))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        let Some(field) = target.upgrade() else {
                            return;
                        };
                        this.tools.stop();
                        let focus = cx.focus_handle();
                        focus.focus(w, cx);
                        this.tools.picker = Some(Picker {
                            field: target.clone(),
                            selection: Selection::new(&field.read(cx).value()),
                            layout: keyboard_layout::keycaps(printable()),
                            focus,
                        });
                        cx.notify();
                    })),
            )
            .child(
                Button::new(("record", id))
                    .small()
                    .body_label(if recording {
                        tr("取消录制", "Cancel recording")
                    } else {
                        tr("录制快捷键", "Record shortcut")
                    })
                    .when(recording, |b| b.primary())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if recording {
                            this.tools.stop();
                        } else {
                            this.cancel_input(true);
                            this.runtime.held.clear();
                            this.tools.capture = Capture::default();
                            this.tools.recording = Some(record_target.clone());
                            this.focus.focus(w, cx);
                        }
                        cx.notify();
                    })),
            )
    }

    fn finish_picker(&mut self, confirm: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &self.tools.picker else {
            return;
        };
        if confirm {
            let Some(value) = picker.selection.shortcut() else {
                return;
            };
            if let Some(field) = picker.field.upgrade()
                && field.read(cx).value().as_ref() != value
            {
                field.update(cx, |field, cx| field.set_value(value, w, cx));
            }
        }
        self.tools.picker = None;
        self.focus.focus(w, cx);
        cx.notify();
    }

    // The parent editor also handles Enter and Escape. Consume them here even
    // when the choice is incomplete, and keep tab traversal inside the dialog.
    pub(super) fn picker_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = &self.tools.picker else {
            return;
        };
        let key = event.keystroke.key.as_str();
        if !matches!(key, "escape" | "enter" | "return" | "tab") {
            return;
        }
        cx.stop_propagation();
        w.prevent_default();
        if event.is_held {
            return;
        }
        if key == "tab" {
            if event.keystroke.modifiers.shift {
                w.focus_prev(cx);
            } else {
                w.focus_next(cx);
            }
            if !picker.focus.contains_focused(w, cx) {
                picker.focus.focus(w, cx);
            }
        } else if key == "escape" || !event.keystroke.modifiers.modified() {
            self.finish_picker(key != "escape", w, cx);
        }
    }

    pub(super) fn shortcut_picker(&self, cx: &Context<Self>) -> Option<Div> {
        let picker = self.tools.picker.as_ref()?;
        let theme = cx.theme();
        let palette = dashboard::palette(self.settings.accent, theme.is_dark());
        let cap = |position: &'static str| {
            let (token, label) = picker
                .layout
                .get(position)
                .map(|(key, label)| (*key, label.as_str()))
                .unwrap_or((position, title(position)));
            let active = picker.selection.selected(token);
            let unavailable = matches!(token, "Fn" | "SingleFn");
            let name = name(token, label);
            Button::new(token)
                .small()
                .ghost()
                .w(px(width(position)))
                .h(px(25.))
                .px(px(1.))
                .rounded(px(5.))
                .border_1()
                .border_color(if active {
                    palette.ink
                } else {
                    theme.foreground.opacity(0.10)
                })
                .bg(if active {
                    palette.selection
                } else {
                    theme.foreground.opacity(0.045)
                })
                .text_color(if active {
                    palette.ink
                } else {
                    theme.foreground
                })
                .toggled(active)
                .selected(active)
                .disabled(unavailable)
                .when(unavailable, |cap| cap.opacity(0.42))
                .accessibility_label(name.clone())
                .tooltip(name)
                .child(control_label(
                    label.to_owned().into(),
                    match token {
                        "CapsLock" | "PageDown" => 11.,
                        "NumEnter" | "PageUp" | "LShift" | "RShift" => 12.,
                        _ => BODY_SIZE,
                    },
                    if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    },
                ))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(picker) = &mut this.tools.picker {
                        picker.selection.choose(token);
                        cx.notify();
                    }
                }))
        };
        let section = |title: &'static str, rows: &[&'static str]| {
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .gap(px(3.))
                .child(
                    caption(title, cx)
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(px(15.)),
                )
                .children(rows.iter().map(|keys| {
                    row()
                        .gap(px(3.))
                        .flex_shrink_0()
                        .children(keys.split_whitespace().map(cap))
                }))
        };
        let keyboard = column()
            .min_w(px(538.))
            .px(px(PANEL_INSET))
            .py(px(8.))
            .gap(px(10.))
            .child(section(
                tr("修饰键", "Modifiers"),
                &["Ctrl Alt Shift Win Fn"],
            ))
            .child(section(tr("主键区", "Main keys"), MAIN))
            .child(
                row()
                    .items_start()
                    .justify_between()
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(section(tr("方向与导航键", "Navigation"), NAVIGATION))
                            .child(section(tr("扩展功能键", "Function keys"), EXTENDED)),
                    )
                    .child(section(tr("数字键盘", "Numpad"), KEYPAD)),
            )
            .child(section(tr("单独修饰键", "Single modifier"), &[SINGLE]));
        let header = column()
            .gap(px(3.))
            .px(px(PANEL_INSET))
            .py(px(10.))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(18.))
                    .line_height(px(22.))
                    .child(tr("键盘选键", "Pick keys")),
            )
            .child(div().text_color(theme.muted_foreground).child(tr(
                "选择一个主键，可搭配修饰键。也可单独使用一个修饰键。",
                "Choose a main key with optional modifiers, or a single modifier on its own.",
            )));
        let shortcut = picker.selection.shortcut();
        let preview = if let Some(value) = &shortcut {
            let text = preview(value, &picker.layout);
            div()
                .min_w(px(0.))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(5.))
                .bg(palette.ink.opacity(0.12))
                .font_family("Consolas")
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(text.clone())
                .id("shortcut-preview")
                .role(Role::Label)
                .aria_label(tr("当前选择", "Current selection"))
                .aria_value(text.clone())
                .tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
                .into_any_element()
        } else {
            div()
                .text_color(theme.muted_foreground)
                .child(tr("尚未选择快捷键", "No shortcut selected"))
                .into_any_element()
        };
        let footer = row()
            .flex_shrink_0()
            .px(px(PANEL_INSET))
            .py(px(9.))
            .border_t_1()
            .border_color(theme.border)
            .child(preview)
            .child(div().flex_1())
            .child(
                Button::new("cancel-keyboard")
                    .small()
                    .body_label(tr("取消", "Cancel"))
                    .on_click(cx.listener(|this, _, w, cx| this.finish_picker(false, w, cx))),
            )
            .child(
                Button::new("use-shortcut")
                    .small()
                    .primary()
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .bg(palette.action)
                    .text_color(rgb(0xffffff))
                    .when(shortcut.is_none(), |b| b.opacity(0.42))
                    .action_label(tr("使用快捷键", "Use shortcut"))
                    .disabled(shortcut.is_none())
                    .on_click(cx.listener(|this, _, w, cx| this.finish_picker(true, w, cx))),
            );
        let mapping = self.page == Page::Mapping && self.guide.is_none();
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .px(px(10.))
                .py(px(20.))
                .bg(rgb(0).opacity(0.24))
                .child(
                    div()
                        .id("shortcut-keyboard")
                        .role(Role::Dialog)
                        .aria_label(tr("键盘选键", "Pick keys"))
                        .track_focus(&picker.focus)
                        .tab_group()
                        .w(px(540.))
                        .max_w_full()
                        .h(px(560.))
                        .max_h_full()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .text_size(px(BODY_SIZE))
                        .line_height(px(16.))
                        .rounded(px(if mapping { 20. } else { 10. }))
                        .bg(rgb(if theme.is_dark() { 0x1c1c1c } else { 0xfcfcfc }))
                        .border_1()
                        .border_color(theme.foreground.opacity(0.14))
                        .shadow_lg()
                        .child(header)
                        .child(
                            div()
                                .overflow_scrollbar()
                                .id("shortcut-keys")
                                .flex_1()
                                .min_h(px(0.))
                                .min_w(px(0.))
                                .child(keyboard),
                        )
                        .child(footer),
                ),
        )
    }
}
