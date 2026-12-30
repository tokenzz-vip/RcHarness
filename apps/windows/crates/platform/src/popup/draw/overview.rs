//! Read-only mapping canvas. The settings page supplies its column order and
//! connector heights so the popup uses exactly the same remote geometry.
use super::*;
use rcharness_core::language::english;
use rcharness_core::model::PAD_KEYS;
use windows::Win32::Foundation::POINT;

struct CardFonts {
    scope: HFONT,
    direction: HFONT,
    section: HFONT,
    model: HFONT,
}

fn symbol(key: &str) -> &'static str {
    // Segoe MDL2 Assets, included with Windows 10 and newer.
    match key {
        "power" => "\u{e7e8}",
        "options" => "\u{e720}",
        "buttonA" => "\u{eccb}",
        "buttonB" => "\u{e72b}",
        "home" => "\u{e80f}",
        "menu" => "\u{e700}",
        "mute" => "\u{e74f}",
        "leftShoulder" | "rightShoulder" => "\u{e767}",
        "dpadUp" => "\u{e70e}",
        "dpadDown" => "\u{e70d}",
        "dpadLeft" => "\u{e76b}",
        "dpadRight" => "\u{e76c}",
        "pageUp" => "\u{e74a}",
        "pageDown" => "\u{e74b}",
        "delete" => "\u{e750}",
        "playPause" | "youtube" => "\u{e768}",
        _ => "\u{e7f4}",
    }
}

impl Canvas {
    fn divider(&self, x: i32, y: i32, right: i32, bottom: i32) {
        unsafe {
            SetDCPenColor(self.dc, color(self.palette.border));
            let _ = MoveToEx(self.dc, x, y, None);
            let _ = LineTo(self.dc, right, bottom);
        }
    }

    fn key_card(
        &self,
        fonts: &CardFonts,
        area: RECT,
        key: &str,
        titles: [&str; 3],
        row: &[String; 4],
        (scope, pressed): (&str, bool),
    ) {
        let c = &self.palette;
        let height = area.bottom - area.top;
        let pad = self.px(8).min(height / 8);
        let x = area.left + pad;
        let right = area.right - pad;
        let top = area.top + pad / 2;
        let gestures = top + (height - pad) / 3;
        let bottom = area.bottom - pad;
        let ink = if pressed { c.accent } else { c.text };
        self.card(area, c.card, if pressed { c.accent } else { c.border }, 6);
        let icon = self.px(14).min(height / 3);
        self.label(
            rect(x, top, x + icon, gestures),
            symbol(key),
            self.symbol,
            ink,
            DT_CENTER,
        );
        self.label(
            rect(x + icon + pad / 2, top, right, gestures),
            &row[0],
            self.bold,
            ink,
            DT_LEFT,
        );
        self.label(
            rect(x, top, right, gestures),
            scope,
            if key == "options" {
                self.normal
            } else {
                fonts.scope
            },
            c.accent,
            DT_RIGHT,
        );
        if key == "options" || row[3].is_empty() {
            let trigger = if row[1] == "—" { 3 } else { 1 };
            let action = &row[trigger];
            self.label(
                rect(x, gestures, right, bottom),
                action,
                self.normal,
                c.muted,
                DT_LEFT,
            );
            return;
        }
        let slots: &[usize] = if row[2].is_empty() {
            &[0, 2]
        } else {
            &[0, 1, 2]
        };
        // Match the dashboard when a long direction action can use space
        // from an unassigned Hold. Measure in the actual scaled GDI font.
        let width = (right - x).max(0);
        let direction = PAD_KEYS[..4].contains(&key);
        let extra = if direction && english() && slots.len() == 3 && row[3] == "—" {
            let needed = self.text_width(&row[2], fonts.direction) + pad + 1;
            (needed - width / 3).clamp(0, width / 6)
        } else {
            0
        };
        let split = |i| {
            x + width * i / slots.len() as i32
                + match i {
                    1 => -extra / 2,
                    2 => (extra + 1) / 2,
                    _ => 0,
                }
        };
        for (i, &slot) in slots.iter().enumerate() {
            let i = i as i32;
            if i != 0 {
                self.divider(split(i), gestures, split(i), bottom);
            }
            let left = split(i) + pad / 2;
            let end = split(i + 1) - pad / 2;
            let mid = (gestures + bottom) / 2;
            self.label(
                rect(left, gestures, end, mid),
                titles[slot],
                self.normal,
                c.muted,
                DT_LEFT,
            );
            let action = &row[slot + 1];
            let (font, ink) = if action == "—" {
                (self.normal, c.muted)
            } else if direction {
                (fonts.direction, c.text)
            } else {
                (self.bold, c.text)
            };
            self.label(rect(left, mid, end, bottom), action, font, ink, DT_LEFT);
        }
    }

    pub(super) fn overview(&self, area: RECT, content: &PopupContent) {
        let PopupBody::Shortcuts {
            mouse,
            pressed,
            remote,
            columns,
            rows,
            scopes,
            header,
        } = &content.body
        else {
            return;
        };
        let c = &self.palette;
        let compact = font_px(11, self.dpi);
        let fonts = CardFonts {
            scope: font(compact, FW_MEDIUM, w!("Microsoft YaHei UI")),
            direction: font(compact, FW_SEMIBOLD, w!("Microsoft YaHei UI")),
            section: font(font_px(13, self.dpi), FW_SEMIBOLD, w!("Microsoft YaHei UI")),
            model: font(compact, FW_NORMAL, w!("Consolas")),
        };
        let (w, h) = (area.right, area.bottom);
        let pad = self.px(16).min((w / 20).min(h / 18));
        let header_h = self.px(70).min(h / 6);
        self.card(area, c.background, c.border, 16);
        self.divider(0, header_h, w, header_h);
        let margin = self.px(20).min(w / 9);
        self.label(
            rect(margin, header_h / 7, w * 2 / 3, header_h * 4 / 7),
            &content.title,
            self.heading,
            c.text,
            DT_LEFT,
        );
        self.label(
            rect(margin, header_h / 2, w * 2 / 3, header_h * 6 / 7),
            &content.subtitle,
            self.small,
            c.muted,
            DT_LEFT,
        );
        let [left, y, right, bottom] = super::super::overview_close(w, h, self.dpi);
        let close = rect(left, y, right, bottom);
        if *mouse {
            let right = left - self.px(16);
            self.label(
                rect(right - self.px(90), y, right - self.px(62), bottom),
                "\u{e962}",
                self.symbol,
                c.accent,
                DT_CENTER,
            );
            self.label(
                rect(right - self.px(60), y, right, bottom),
                tr("鼠标模式", "Mouse"),
                self.normal,
                c.accent,
                DT_RIGHT,
            );
        }
        self.card(close, c.card, c.border, 7);
        self.label(close, tr("关闭", "Close"), self.small, c.text, DT_CENTER);
        let top = header_h + pad;
        let bottom = h - self.px(40).min(h / 16);
        let dir_h = self.px(72).min((bottom - top) / 6);
        let dir_y = bottom - dir_h;
        let canvas_h = (dir_y - top - self.px(48).min(h / 12)).max(1);
        let row_count = columns.iter().map(Vec::len).max().unwrap_or(1).max(1) as i32;
        let spacing = self.px(11).min(canvas_h / row_count / 7);
        let card_h = (canvas_h - spacing * (row_count - 1)) / row_count;
        let center_w = self.px(224).min(w / 4);
        let column_w = (w - center_w) / 2 - pad;
        let image_h = (canvas_h * 83 / 100).min(center_w * 2).max(1);
        let image_y = top + (canvas_h - image_h - self.px(24).min(canvas_h / 8)) / 2;
        let (left, right) = images::remote(self.dc, &remote.artwork, w / 2, image_y, image_h);
        self.label(
            rect(
                pad + column_w,
                image_y + image_h,
                w - pad - column_w,
                top + canvas_h,
            ),
            &remote.model,
            fonts.model,
            c.muted,
            DT_CENTER,
        );

        let active = |i: usize| pressed.get(i).copied().unwrap_or_default();
        let card = |index: usize, area| {
            if let (Some(key), Some(row), Some(scope)) = (
                remote.physical_inputs().nth(index),
                rows.get(index),
                scopes.get(index),
            ) {
                self.key_card(
                    &fonts,
                    area,
                    key,
                    remote.gesture_titles(key),
                    row,
                    (scope, active(index)),
                );
            }
        };
        for (side, entries) in columns.iter().enumerate() {
            let (x, from, to) = if side == 0 {
                (pad, pad + column_w + self.px(2), left)
            } else {
                (w - pad - column_w, w - pad - column_w - self.px(2), right)
            };
            for (i, &(index, anchor)) in entries.iter().enumerate() {
                let y = top + i as i32 * (card_h + spacing);
                card(index, rect(x, y, x + column_w, y + card_h));
                let y0 = y + card_h / 2;
                let y1 = image_y + image_h * anchor as i32 / 1000;
                unsafe {
                    SetDCPenColor(
                        self.dc,
                        color(if active(index) { c.accent } else { c.border }),
                    );
                    let _ = PolyBezier(
                        self.dc,
                        &[
                            POINT { x: from, y: y0 },
                            POINT {
                                x: (from + to) / 2,
                                y: y0,
                            },
                            POINT {
                                x: (from + to * 4) / 5,
                                y: y1,
                            },
                            POINT { x: to, y: y1 },
                        ],
                    );
                }
            }
        }
        let dir_label = dir_y - self.px(16).min(h / 32);
        let gap = pad / 2;
        self.label(
            rect(
                pad,
                dir_label - gap * 2,
                pad + self.px(76),
                dir_label + gap * 2,
            ),
            &header[0],
            fonts.section,
            c.text,
            DT_LEFT,
        );
        let mut start = pad + self.px(64);
        if *mouse {
            self.label(
                rect(
                    start,
                    dir_label - gap * 2,
                    start + self.px(62),
                    dir_label + gap * 2,
                ),
                tr("鼠标模式", "Mouse"),
                self.normal,
                c.muted,
                DT_LEFT,
            );
            start += self.px(68);
        }
        self.divider(start, dir_label, w - pad, dir_label);
        for (i, key) in PAD_KEYS[..4].iter().enumerate() {
            if let Some(index) = remote.physical_inputs().position(|k| k == key) {
                let start = |n| pad + (w - 2 * pad + gap) * n / 4;
                card(
                    index,
                    rect(start(i as i32), dir_y, start(i as i32 + 1) - gap, bottom),
                );
            }
        }
        unsafe {
            // GDI cannot delete a font while it is selected into the DC.
            SelectObject(self.dc, self.normal.into());
            for handle in [fonts.scope, fonts.direction, fonts.section, fonts.model] {
                let _ = DeleteObject(handle.into());
            }
        }
    }
}
