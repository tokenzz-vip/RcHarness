//! Usage charts share the exact reporting window used for totals and rankings.
use super::*;
use gpui_kit::{
    Bounds, TextAlign,
    assets::IconName as Symbol,
    canvas,
    component::{
        Icon,
        chart::BarChart,
        plot::{
            PlotLabel,
            label::{Text, measure_text_width},
        },
    },
    point,
};
use rcharness_core::statistics::{Resolution, UsageSummary, calendar_date};
use std::{cell::Cell, rc::Rc};

pub(super) fn date(day: u32) -> String {
    let (year, month, day) = calendar_date(day);
    format!("{year:04}-{month:02}-{day:02}")
}

pub(super) fn range(summary: &UsageSummary) -> String {
    if summary.start == summary.today {
        date(summary.today)
    } else {
        format!("{} – {}", date(summary.start), date(summary.today))
    }
}

fn label(day: u32, resolution: Resolution) -> String {
    let (year, month, day) = calendar_date(day);
    match resolution {
        Resolution::Day => format!("{month}/{day}"),
        Resolution::Month => format!("{year}/{month:02}"),
        Resolution::Year => year.to_string(),
    }
}

fn amount(value: u64, voice: bool) -> String {
    if !voice {
        return value.to_string();
    }
    let tenths = value.saturating_add(50) / 100;
    if tenths.is_multiple_of(10) {
        tr_format!("{}秒", "{}s", tenths / 10)
    } else {
        tr_format!("{}.{}秒", "{}.{}s", tenths / 10, tenths % 10)
    }
}

struct Bar {
    date: SharedString,
    value: u64,
    frame: Cell<Bounds<f32>>,
}

// BarChart uses one fixed 10 px font for both labels. Use its painted frames
// so the two text styles follow the bars through resizing and animation.
fn annotations(bars: Vec<Rc<Bar>>, voice: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let color = cx.theme().muted_foreground;
            let width = f32::from(bounds.size.width);
            let step = bars.get(1).map_or(width, |second| {
                second.frame.get().origin.x - bars[0].frame.get().origin.x
            });
            let mut labels = Vec::new();
            let stride = bars.len().div_ceil(7);
            for (i, bar) in bars.iter().enumerate() {
                let frame = bar.frame.get();
                let x = frame.origin.x + frame.size.width / 2.;
                if bars.len() <= 14 {
                    let text: SharedString = amount(bar.value, voice).into();
                    let natural = measure_text_width(&text, px(CAPTION_SIZE), window);
                    let size = CAPTION_SIZE * ((step - 4.) / natural).clamp(0.75, 1.);
                    labels.push(
                        Text::new(text, point(px(x), px(frame.origin.y - size - 4.)), color)
                            .font_size(px(size))
                            .font_weight(FontWeight::MEDIUM)
                            .align(TextAlign::Center),
                    );
                }
                if i.is_multiple_of(stride) {
                    let half = measure_text_width(&bar.date, px(11.), window) / 2.;
                    let y = frame.origin.y + frame.size.height + 3.;
                    labels.push(
                        Text::new(
                            bar.date.clone(),
                            point(px(x.clamp(half, (width - half).max(half))), px(y)),
                            color,
                        )
                        .font_size(px(11.))
                        .align(TextAlign::Center),
                    );
                }
            }
            PlotLabel::new(labels).paint(&bounds, window, cx);
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn chart(summary: &UsageSummary, voice: bool, cx: &App) -> Div {
    let resolution = summary.resolution;
    let unit = match resolution {
        Resolution::Day => tr("按天汇总", "Daily"),
        Resolution::Month => tr("按月汇总", "Monthly"),
        Resolution::Year => tr("按年汇总", "Yearly"),
    };
    let title = if voice {
        tr("语音时长", "Voice time")
    } else {
        tr("按键次数", "Button presses")
    };
    let panel = panel(cx).flex_1().min_w(px(0.)).child(
        row()
            .child(
                Icon::new(if voice {
                    Symbol::AudioLines
                } else {
                    Symbol::Keyboard
                })
                .size(px(16.))
                .text_color(cx.theme().ring),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(px(15.))
                    .line_height(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(caption(unit, cx)),
    );
    let values: Vec<_> = summary
        .buckets
        .iter()
        .map(|bucket| {
            let value = if voice {
                bucket.voice_ms
            } else {
                bucket.presses
            };
            Rc::new(Bar {
                date: label(bucket.start, resolution).into(),
                value,
                frame: Cell::default(),
            })
        })
        .collect();
    let peak = values.iter().map(|bar| bar.value).max().unwrap_or_default();
    let plot = div().w_full().h(px(185.));
    if peak == 0 {
        return panel.child(plot.flex().items_center().justify_center().child(caption(
            if voice {
                tr(
                    "此时间范围内还没有语音记录",
                    "No voice sessions in this period",
                )
            } else {
                tr(
                    "此时间范围内还没有按键记录",
                    "No button presses in this period",
                )
            },
            cx,
        )));
    }
    let tint = cx.theme().ring.opacity(if voice { 0.78 } else { 1. });
    let chart = BarChart::new(values.clone())
        .id(if voice { "voice-trend" } else { "button-trend" })
        .name(title)
        .band(|bar| bar.date.clone())
        .value(move |bar| {
            if voice {
                bar.value as f64 / 1000.0
            } else {
                bar.value as f64
            }
        })
        .band_tick_count(0)
        .value_axis(true)
        .value_tick_count(if voice || peak.is_multiple_of(2) {
            3
        } else {
            2
        })
        .fill(move |bar, frame, _, _| {
            bar.frame.set(frame);
            tint
        })
        .corner_radii(px(4.))
        .tooltip_value(move |bar, _| amount(bar.value, voice).into());
    // The chart reserves 10 px above its highest bar. Match the Mac 24 px inset.
    panel.child(
        plot.pt(px(14.)).child(
            div()
                .relative()
                .size_full()
                .child(chart)
                .child(annotations(values, voice)),
        ),
    )
}

pub(super) fn trends(summary: &UsageSummary, cx: &App) -> Div {
    row()
        .gap(px(16.))
        .child(chart(summary, false, cx))
        .child(chart(summary, true, cx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcharness_core::statistics::ordinal;

    #[test]
    fn usage_labels_include_zeros_and_round_only_voice_to_tenths() {
        assert_eq!(amount(0, true), "0秒");
        assert_eq!(amount(7000, true), "7秒");
        assert_eq!(amount(7250, true), "7.3秒");
        assert_eq!(amount(7999, true), "8秒");
        assert_eq!(amount(7250, false), "7250");
    }

    #[test]
    fn date_labels_distinguish_partial_calendar_years() {
        let today = ordinal(2026, 1, 1);
        let summary = Stats::default().usage_summary(today, Some(7));
        assert_eq!(range(&summary), "2025-12-26 – 2026-01-01");
        assert_eq!(label(today, Resolution::Day), "1/1");
        assert_eq!(label(today, Resolution::Month), "2026/01");
        assert_eq!(label(today, Resolution::Year), "2026");
        assert_eq!(
            range(&Stats::default().usage_summary(today, None)),
            "2026-01-01"
        );
    }
}
