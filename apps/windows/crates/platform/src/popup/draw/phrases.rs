//! The five sectors share their logical disk with the native hit test.
//! Rasterise the annular edges at device resolution to keep the narrow gaps
//! visible at fractional scaling, then draw native text over the bitmap.
use super::*;
use windows::Win32::Foundation::SIZE;

fn mix(background: u32, foreground: u32, opacity: f32) -> u32 {
    let channel = |shift: u32| {
        let a = ((background >> shift) & 255) as f32;
        let b = ((foreground >> shift) & 255) as f32;
        ((a + (b - a) * opacity).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

// Return the nearest key and distance to its edge, positive inside.
// Each direction covers 87°, leaving a 3° gap beside the next sector.
fn sector(x: f32, y: f32, radius: f32) -> (usize, f32) {
    let distance = (x * x + y * y).sqrt();
    if distance < radius * 0.35 {
        return (4, radius * 0.34 - distance);
    }
    let (key, along, across) = if x.abs() > y.abs() {
        (if x < 0. { 2 } else { 3 }, x.abs(), y.abs())
    } else {
        (if y < 0. { 0 } else { 1 }, y.abs(), x.abs())
    };
    let (sin, cos) = 43.5_f32.to_radians().sin_cos();
    let edge = (radius - distance)
        .min(distance - radius * 0.36)
        .min(along * sin - across * cos);
    (key, edge)
}

impl Canvas {
    fn disk_background(&self, x: i32, y: i32, r: i32, hovered: Option<usize>) {
        let c = &self.palette;
        let fill = mix(c.background, c.text, 0.12);
        let fills = [fill, mix(fill, c.accent, 0.1)];
        let strokes = [mix(fill, c.text, 0.16), mix(fill, c.text, 0.24)];
        let diameter = r * 2;
        let stroke = self.dpi as f32 / 96.;
        let mut pixels = Vec::with_capacity((diameter * diameter) as usize);
        for dy in -r..r {
            for dx in -r..r {
                let (index, d) = sector(dx as f32 + 0.5, dy as f32 + 0.5, r as f32);
                let active = usize::from(Some(index) == hovered);
                let color = if d < -0.5 {
                    c.background
                } else if d < 0.5 {
                    mix(c.background, strokes[active], d + 0.5)
                } else if d < stroke + 0.5 {
                    mix(strokes[active], fills[active], (d + 0.5 - stroke).max(0.))
                } else {
                    fills[active]
                };
                pixels.push(color);
            }
        }
        let spec = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: diameter,
                biHeight: -diameter,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // A top-down 32bpp DIB stores BGRX bytes, little-endian 0x00RRGGBB.
        unsafe {
            SetDIBitsToDevice(
                self.dc,
                x - r,
                y - r,
                diameter as u32,
                diameter as u32,
                0,
                0,
                0,
                diameter as u32,
                pixels.as_ptr().cast(),
                &spec,
                DIB_RGB_COLORS,
            );
        }
    }

    fn text_width(&self, text: &str, font: HFONT) -> i32 {
        let mut size = SIZE::default();
        unsafe {
            SelectObject(self.dc, font.into());
            let _ =
                GetTextExtentPoint32W(self.dc, &text.encode_utf16().collect::<Vec<_>>(), &mut size);
        }
        size.cx
    }

    fn short_title(&self, title: &str, width: i32) -> Option<String> {
        if self.text_width(title, self.normal) <= width {
            return None;
        }
        let chars = title.chars().collect::<Vec<_>>();
        let mut lo = 0;
        let mut hi = chars.len();
        let candidate = |n: usize| {
            chars
                .iter()
                .take(n.div_ceil(2))
                .copied()
                .chain(std::iter::once('…'))
                .chain(chars[chars.len() - n / 2..].iter().copied())
                .collect::<String>()
        };
        while hi > lo + 1 {
            let n = (lo + hi) / 2;
            if self.text_width(&candidate(n), self.normal) <= width {
                lo = n
            } else {
                hi = n
            }
        }
        Some(candidate(lo))
    }

    // A long title has to fit on screen even if it contains no spaces.
    fn title_tip(&self, area: RECT, title: &str, above: bool) {
        let padding = self.px(8);
        let width = area.right - 6 * padding;
        let mut lines = Vec::new();
        let mut line = String::new();
        for ch in title.chars() {
            line.push(ch);
            if self.text_width(&line, self.small) > width && line.len() > ch.len_utf8() {
                line.pop();
                lines.push(line);
                line = ch.to_string();
            }
        }
        lines.push(line);
        let line_h = self.px(15);
        let height = 2 * padding + line_h * lines.len() as i32;
        let top = if above {
            self.px(42)
        } else {
            area.bottom - self.px(50) - height
        };
        self.card(
            rect(2 * padding, top, area.right - 2 * padding, top + height),
            self.palette.card,
            self.palette.border,
            6,
        );
        for (i, line) in lines.iter().enumerate() {
            let y = top + padding + i as i32 * line_h;
            self.label(
                rect(3 * padding, y, area.right - 3 * padding, y + line_h),
                line,
                self.small,
                self.palette.text,
                DT_CENTER,
            );
        }
    }

    pub(super) fn phrases(
        &self,
        area: RECT,
        content: &PopupContent,
        cards: &[[String; 3]; 5],
        hovered: Option<usize>,
    ) {
        let c = &self.palette;
        let (w, h) = (area.right, area.bottom);
        let (x, y, r) = super::super::phrase_disk(w, h, self.dpi);
        if r <= 0 {
            return;
        }
        let pad = self.px(12).min(w / 12);
        self.card(area, c.background, c.border, 16);
        self.label(
            rect(pad, self.px(12), w - self.px(40), self.px(36)),
            &content.title,
            self.heading,
            c.text,
            DT_LEFT,
        );
        self.label(
            rect(w - self.px(40), self.px(12), w - self.px(16), self.px(36)),
            "\u{e711}",
            self.symbol,
            c.muted,
            DT_CENTER,
        );
        self.disk_background(x, y, r, hovered);
        let mut tip = None;
        let offset = r * 68 / 106;
        let half_width = r * 30 / 106;
        let centers = [(0, -offset), (0, offset), (-offset, 0), (offset, 0), (0, 0)];
        for (i, (dx, dy)) in centers.into_iter().enumerate() {
            let (cx, cy) = (x + dx, y + dy);
            let (symbol, font) = if i == 4 {
                ("OK", self.bold)
            } else {
                (
                    ["\u{e70e}", "\u{e70d}", "\u{e76b}", "\u{e76c}"][i],
                    self.symbol,
                )
            };
            self.label(
                rect(cx - half_width, cy - self.px(20), cx + half_width, cy),
                symbol,
                font,
                c.text,
                DT_CENTER,
            );
            let (title, ink) = if cards[i][1].is_empty() {
                (tr("未分配", "Unassigned"), c.muted)
            } else {
                (cards[i][1].as_str(), c.text)
            };
            let short = self.short_title(title, 2 * half_width);
            self.label(
                rect(
                    cx - half_width,
                    cy + self.px(2),
                    cx + half_width,
                    cy + self.px(22),
                ),
                short.as_deref().unwrap_or(title),
                self.normal,
                ink,
                DT_CENTER,
            );
            if hovered == Some(i) && short.is_some() {
                tip = Some((title, dy > 0));
            }
        }
        if let Some((title, above)) = tip {
            self.title_tip(area, title, above);
        }
        let bottom = h - pad;
        self.label(
            rect(pad, bottom - self.px(34), w - pad, bottom - self.px(17)),
            &content.hint,
            self.small,
            c.muted,
            DT_CENTER,
        );
        let line = rect(pad, bottom - self.px(16), w - pad, bottom);
        if let Some((before, after)) = content.subtitle.split_once("Esc") {
            let before_width = self.text_width(before, self.small);
            let after_width = self.text_width(after, self.small);
            let key_width = self.px(27);
            let mut left = (w - before_width - after_width - key_width) / 2;
            self.label(
                rect(left, line.top, left + before_width, line.bottom),
                before,
                self.small,
                c.muted,
                DT_LEFT,
            );
            left += before_width;
            let key = rect(left, line.top, left + key_width, line.bottom);
            self.card(key, c.card, c.card, 4);
            self.label(key, "esc", self.small, c.muted, DT_CENTER);
            left += key_width;
            self.label(
                rect(left, line.top, w - pad, line.bottom),
                after,
                self.small,
                c.muted,
                DT_LEFT,
            );
        } else {
            self.label(line, &content.subtitle, self.small, c.muted, DT_CENTER);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_key_has_a_separate_face() {
        for (i, (x, y)) in [(0., -78.), (0., 78.), (-78., 0.), (78., 0.), (0., 0.)]
            .into_iter()
            .enumerate()
        {
            let (which, d) = sector(x, y, 122.);
            assert_eq!(i, which);
            assert!(d > 0.);
        }
        for (x, y) in [(43., 0.), (65., 65.), (123., 0.), (-75., 75.)] {
            assert!(sector(x, y, 122.).1 < 0.);
        }
    }
}
