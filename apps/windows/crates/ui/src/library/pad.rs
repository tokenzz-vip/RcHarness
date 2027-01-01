use super::*;
use gpui_kit::{ClickEvent, PathBuilder, canvas, point};
use std::cell::Cell;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

// Match PhrasePadLayout's 212 point square and one point inset.
const DIAMETER: f32 = 212.;
const RADIUS: f32 = DIAMETER / 2. - 1.;
const CENTER: f32 = 33.;
const INNER: f32 = RADIUS * 0.36;
const HALF: f32 = 43.5_f32.to_radians();

fn hit(x: f32, y: f32) -> Option<&'static str> {
    let radius = x.hypot(y);
    if radius <= CENTER {
        return Some(PAD_KEYS[4]);
    }
    if !(INNER..=RADIUS).contains(&radius) || x.abs().min(y.abs()) > radius * HALF.sin() {
        return None;
    }
    Some(
        PAD_KEYS[if y.abs() > x.abs() {
            if y < 0. { 0 } else { 1 }
        } else if x < 0. {
            2
        } else {
            3
        }],
    )
}

impl Dashboard {
    fn phrase_disk(&self, cx: &Context<Self>) -> AnyElement {
        let origin = Rc::new(Cell::new(point(px(0.), px(0.))));
        let center = origin.clone();
        let selected = self.library.assigning;
        let background = panel_bg(cx);
        let edge = cx.theme().foreground;
        let accent = cx.theme().primary;
        let fill = if cx.theme().is_dark() { 0.12 } else { 0.115 };
        let disk = canvas(
            move |b, _, _| center.set(b.center()),
            move |bounds, _, window, _| {
                let center = bounds.center();
                let pt =
                    |r: f32, a: f32| point(center.x + px(r * a.cos()), center.y + px(r * a.sin()));
                for (i, angle) in [-FRAC_PI_2, FRAC_PI_2, PI, 0., 0.].into_iter().enumerate() {
                    let active = selected == Some(PAD_KEYS[i]);
                    let mut path = PathBuilder::fill();
                    let mut stroke = PathBuilder::stroke(px(if active { 1.8 } else { 0.8 }));
                    for p in [&mut path, &mut stroke] {
                        if i == 4 {
                            p.move_to(pt(CENTER, 0.));
                            for n in 1..=80 {
                                p.line_to(pt(CENTER, TAU * n as f32 / 80.));
                            }
                        } else {
                            p.move_to(pt(RADIUS, angle - HALF));
                            for n in 1..=32 {
                                p.line_to(pt(RADIUS, angle - HALF + 2. * HALF * n as f32 / 32.));
                            }
                            for n in (0..=32).rev() {
                                p.line_to(pt(INNER, angle - HALF + 2. * HALF * n as f32 / 32.));
                            }
                        }
                        p.close();
                    }
                    if let Ok(p) = path.build() {
                        window.paint_path(p, edge.opacity(if active { 0.16 } else { fill }));
                    }
                    if let Ok(p) = stroke.build() {
                        window.paint_path(p, if active { accent } else { edge.opacity(0.13) });
                    }
                }
            },
        )
        .size_full();
        let mut content = div()
            .relative()
            .size(px(DIAMETER))
            .flex_shrink_0()
            .bg(background)
            .child(disk);
        for (i, (x, y, symbol)) in [
            (106., 38., Some(Symbol::ChevronUp)),
            (106., 174., Some(Symbol::ChevronDown)),
            (38., 106., Some(Symbol::ChevronLeft)),
            (174., 106., Some(Symbol::ChevronRight)),
            (106., 106., None),
        ]
        .into_iter()
        .enumerate()
        {
            let assigned = self
                .settings
                .phrase_pad
                .get(PAD_KEYS[i])
                .and_then(|id| self.settings.phrases.iter().find(|p| &p.id == id));
            let title = assigned.map_or(tr("未分配", "Empty"), Phrase::display_title);
            content = content.child(
                div()
                    .absolute()
                    .left(px(x - 33.))
                    .top(px(y - 33.))
                    .size(px(66.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(4.))
                    .child(if let Some(symbol) = symbol {
                        Icon::new(symbol).size(px(18.)).into_any_element()
                    } else {
                        div()
                            .text_size(px(15.))
                            .line_height(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("OK")
                            .into_any_element()
                    })
                    .child(
                        row()
                            .max_w(px(66.))
                            .gap(px(3.))
                            .text_size(px(11.))
                            .line_height(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .when(assigned.is_none(), |d| {
                                d.text_color(cx.theme().muted_foreground)
                            })
                            .child(div().min_w(px(0.)).truncate().child(title.to_owned()))
                            .when(assigned.is_some(), |d| {
                                d.child(
                                    Icon::new(Symbol::Check)
                                        .size(px(9.))
                                        .text_color(cx.theme().muted_foreground),
                                )
                            }),
                    ),
            );
        }
        content
            .id("phrase-disk")
            .cursor_pointer()
            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                let at = |p: gpui_kit::Point<gpui_kit::Pixels>| {
                    let delta = p - origin.get();
                    hit(f32::from(delta.x), f32::from(delta.y))
                };
                let Some(key) = at(e.position()) else { return };
                if let ClickEvent::Mouse(mouse) = e
                    && at(mouse.down.position) != Some(key)
                {
                    return;
                }
                this.library.deleting = None;
                this.library.assigning = Some(key);
                this.library
                    .search
                    .update(cx, |field, cx| field.set_value("", w, cx));
                this.library.search.focus_handle(cx).focus(w, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn assignment_panel(&self, cx: &Context<Self>) -> Div {
        let instruction = |number, title, detail| {
            row()
                .line_height(px(16.))
                .font_weight(FontWeight::MEDIUM)
                .child(
                    div()
                        .w(px(18.))
                        .text_center()
                        .text_color(cx.theme().primary)
                        .child(number),
                )
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(detail)
        };
        let section = div()
            .flex()
            .flex_col()
            .min_h_full()
            .justify_between()
            .gap(px(24.))
            .child(
                column()
                    .gap_4()
                    .child(
                        row()
                            .child(
                                Icon::new(Symbol::Gamepad2)
                                    .size(px(18.))
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(heading(tr("按键分配", "Phrase pad"))),
                    )
                    .child(
                        caption(tr("把常用语放到遥控器的五个输入位置。", "Assign phrases to five remote buttons."), cx)
                            .text_size(px(BODY_SIZE))
                            .line_height(px(16.)),
                    )
                    .child(
                        row()
                            .bg(page_bg(cx))
                            .rounded_md()
                            .p_2()
                            .line_height(px(15.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(Icon::new(Symbol::Grid2x2).size(px(13.)))
                            .child(caption(
                                tr_format!("{} / 5 个位置已绑定", "{} / 5 assigned", self.settings.phrase_pad.len()),
                                cx,
                            )),
                    ),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .justify_center()
                    .child(self.phrase_disk(cx)),
            )
            .child(
                column()
                    .gap_3()
                    .p(px(11.))
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(page_bg(cx))
                    .child(instruction("①", tr("单击", "Tap"), tr("输入内容 1", "Insert text 1")))
                    .child(instruction("②", tr("双击", "Double"), tr("输入内容 2", "Insert text 2"))),
            )
            .child(
                column()
                    .pt_3()
                    .gap_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .line_height(px(16.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(tr("如何唤出", "Open the pad")),
                    )
                    .child(
                        caption(tr("先在按键映射中绑定“唤出常用语”，再用遥控器打开浮层。", "In Button Mapping, assign a button to open the phrase pad, then press it on the remote."), cx)
                            .line_height(px(15.)),
                    ),
            )
            .child(
                row().flex_shrink_0().child(
                    action_button("back-mapping", tr("返回按键映射", "Button Mapping"))
                        .min_w(px(121.))
                        .icon(Icon::new(Symbol::ArrowLeft))
                        .on_click(
                            cx.listener(|this, _, w, cx| this.navigate(Page::Mapping, w, cx)),
                        ),
                ),
            );
        card(cx)
            .w(px(252.))
            .flex_shrink_0()
            .p(px(15.))
            .child(scrolled("assignment-panel", section))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disk_gaps_and_outer_corners_do_not_accept_clicks() {
        for (i, (x, y)) in [(0., -75.), (0., 75.), (-75., 0.), (75., 0.), (0., 0.)]
            .into_iter()
            .enumerate()
        {
            assert_eq!(hit(x, y), Some(PAD_KEYS[i]));
        }
        assert_eq!(hit(64., 64.), None);
        assert_eq!(hit(36., 0.), None);
        assert_eq!(hit(100., 100.), None);
    }
}
