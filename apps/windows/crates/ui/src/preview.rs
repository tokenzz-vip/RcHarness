//! Local gesture preview. No physical remote or OS event injection is involved.
use gpui_kit::{
    component::{ActiveTheme, button::Button},
    prelude::*,
    *,
};
use rcharness_core::gestures::{
    DOUBLE_TAP_WINDOW_MS, Gesture, GestureRecognizer, Input, LONG_PRESS_DELAY_MS, Output,
};
use std::time::{Duration, Instant};

pub struct GesturePanel {
    recognizer: GestureRecognizer,
    start: Instant,
    timer: Option<Task<()>>,
    pressed: bool,
    last: Option<Gesture>,
    counts: [u32; 3],
}

impl GesturePanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.input(Input::Cancel, cx);
            }
        })
        .detach();
        Self {
            recognizer: GestureRecognizer::new(true, true),
            start: Instant::now(),
            timer: None,
            pressed: false,
            last: None,
            counts: [0; 3],
        }
    }

    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn input(&mut self, input: Input, cx: &mut Context<Self>) {
        self.pressed = input == Input::Down;
        let outputs = self.recognizer.handle(self.now_ms(), input);
        self.update(outputs, cx);
    }

    fn update(&mut self, outputs: Vec<Output>, cx: &mut Context<Self>) {
        for output in outputs.into_iter().filter(|o| o.pressed) {
            self.last = Some(output.gesture);
            let index = match output.gesture {
                Gesture::Single => 0,
                Gesture::Double => 1,
                Gesture::Long => 2,
            };
            self.counts[index] += 1;
        }
        // Replacing the task cancels the previous deadline on the second press or release.
        self.timer = self.recognizer.next_deadline_ms().map(|deadline| {
            let delay = Duration::from_millis(deadline.saturating_sub(self.now_ms()));
            let wake = cx.background_executor().timer(delay);
            cx.spawn(async move |view, cx| {
                wake.await;
                let _ = view.update(cx, |this, cx| {
                    let outputs = this.recognizer.advance(this.now_ms());
                    this.update(outputs, cx);
                });
            })
        });
        cx.notify();
    }
}

impl Render for GesturePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let rows = [
            (Gesture::Single, "单击", "按下后松开".to_string()),
            (
                Gesture::Double,
                "双击",
                format!("{DOUBLE_TAP_WINDOW_MS} 毫秒内再按一次"),
            ),
            (
                Gesture::Long,
                "长按",
                format!("按住至少 {LONG_PRESS_DELAY_MS} 毫秒"),
            ),
        ];
        let pad = div()
            .id("ok")
            .role(Role::Button)
            .aria_label("模拟遥控器确认键")
            .flex()
            .items_center()
            .justify_center()
            .size(px(128.))
            .rounded_full()
            .cursor_pointer()
            .bg(if self.pressed {
                rgb(0x2365d6).into()
            } else {
                theme.primary
            })
            .text_color(if self.pressed {
                rgb(0xffffff).into()
            } else {
                theme.primary_foreground
            })
            .text_3xl()
            .font_weight(FontWeight::SEMIBOLD)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.input(Input::Down, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.input(Input::Up, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.pressed {
                        this.input(Input::Cancel, cx);
                    }
                }),
            )
            .child("OK")
            .test_support();

        div()
            .size_full()
            .flex()
            .flex_col()
            .px_7()
            .py_5()
            .gap_2()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("按键手势"),
                    )
                    .child(Button::new("clear").label("清零").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.input(Input::Cancel, cx);
                            this.last = None;
                            this.counts = [0; 3];
                        },
                    ))),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child("用鼠标操作 OK 键，查看每种手势的识别次数。"),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap_8()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(176.))
                            .rounded_full()
                            .bg(theme.muted)
                            .child(pad),
                    )
                    .child(
                        div().flex_1().flex().flex_col().gap_2().children(
                            rows.into_iter()
                                .enumerate()
                                .map(|(i, (gesture, label, hint))| {
                                    let selected = self.last == Some(gesture);
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_3()
                                        .px_3()
                                        .h(px(50.))
                                        .rounded_lg()
                                        .when(selected, |row| row.bg(theme.muted))
                                        .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                                        .child(
                                            div().flex_1().text_sm().text_color(muted).child(hint),
                                        )
                                        .child(
                                            div()
                                                .text_lg()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(self.counts[i].to_string()),
                                        )
                                }),
                        ),
                    ),
            )
            .child(
                div()
                    .border_t_1()
                    .border_color(theme.border)
                    .pt_2()
                    .text_sm()
                    .text_color(muted)
                    .child("本地模拟 · 无需连接遥控器，操作仅在此窗口生效。"),
            )
    }
}
