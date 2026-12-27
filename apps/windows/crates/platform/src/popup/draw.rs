//! Paint once into a compatible bitmap to keep held-key navigation flicker-free.
use super::{
    PopupBody, PopupContent,
    images::{self, AppIcons},
};
mod overview;
mod phrases;
use rcharness_core::model::Accent;
use windows::{
    Win32::{
        Foundation::{COLORREF, RECT},
        Graphics::Gdi::*,
    },
    core::w,
};

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

fn color(rgb: u32) -> COLORREF {
    COLORREF(rgb.swap_bytes() >> 8)
}

struct Palette {
    background: u32,
    card: u32,
    text: u32,
    muted: u32,
    border: u32,
    accent: u32,
}

impl Palette {
    fn new(dark: bool, accent: Accent) -> Self {
        let accent = match accent {
            Accent::Graphite => 0x414b5e,
            Accent::Cobalt => 0x215bd4,
            Accent::Teal => 0x04766e,
            Accent::Iris => 0x6946c4,
        };
        if dark {
            Self {
                background: 0x191c23,
                card: 0x242831,
                text: 0xf5f7fb,
                muted: 0xb5bfd0,
                border: 0x393e49,
                accent,
            }
        } else {
            Self {
                background: 0xffffff,
                card: 0xf2f5f9,
                text: 0x182033,
                muted: 0x56647b,
                border: 0xdfe4ec,
                accent,
            }
        }
    }
}

// GDI accepts integer pixel heights. Round the logical size once at the
// monitor DPI so fractional scales don't consistently shrink small labels.
fn font_px(size: i32, dpi: i32) -> i32 {
    (size * dpi + 48) / 96
}

fn font(height: i32, weight: FONT_WEIGHT, family: windows::core::PCWSTR) -> HFONT {
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            DEFAULT_PITCH.0.into(),
            family,
        )
    }
}

struct Canvas {
    dc: HDC,
    palette: Palette,
    heading: HFONT,
    bold: HFONT,
    normal: HFONT,
    small: HFONT,
    symbol: HFONT,
    dpi: i32,
}

impl Canvas {
    fn px(&self, logical: i32) -> i32 {
        logical * self.dpi / 96
    }

    fn card(&self, area: RECT, fill: u32, border: u32, radius: i32) {
        unsafe {
            SetDCBrushColor(self.dc, color(fill));
            SetDCPenColor(self.dc, color(border));
            let diameter = self.px(2 * radius);
            let _ = RoundRect(
                self.dc,
                area.left,
                area.top,
                area.right,
                area.bottom,
                diameter,
                diameter,
            );
        }
    }

    fn label(&self, area: RECT, text: &str, font: HFONT, rgb: u32, align: DRAW_TEXT_FORMAT) {
        if text.is_empty() || area.right <= area.left || area.bottom <= area.top {
            return;
        }
        let mut text: Vec<_> = text
            .replace(['\n', '\r', '\t'], " ")
            .encode_utf16()
            .collect();
        let mut area = area;
        unsafe {
            SelectObject(self.dc, font.into());
            SetTextColor(self.dc, color(rgb));
            DrawTextW(
                self.dc,
                &mut text,
                &mut area,
                align | DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
            );
        }
    }

    fn draw(
        &self,
        area: RECT,
        content: &PopupContent,
        icons: Option<&AppIcons>,
        dark: bool,
        source: HDC,
    ) {
        match &content.body {
            PopupBody::Shortcuts { .. } => self.overview(area, content),
            PopupBody::Apps { apps, selected } => {
                self.apps(area, content, apps, *selected, icons, dark)
            }
            // Query the window DC, not the offscreen compatible bitmap.
            PopupBody::Phrases(cards) => {
                self.phrases(area, content, cards, super::win::hovered(source))
            }
        }
    }

    fn apps(
        &self,
        area: RECT,
        content: &PopupContent,
        apps: &[(String, String)],
        selected: usize,
        icons: Option<&AppIcons>,
        dark: bool,
    ) {
        let (bg, selection, ink) = if dark {
            (0x323234, 0x505053, 0xf1f1f1)
        } else {
            (0xc2c2c2, 0xdbdbdb, 0x393939)
        };
        let (w, h) = (area.right, area.bottom);
        let pad = self.px(24).min(w / 9);
        let top = (h - self.px(140)).max(h / 3) / 2;
        let bottom = h - top;
        self.card(area, bg, bg, 26);
        let title = rect(pad, top - self.px(31), w - pad, top - self.px(15));
        let icon_unit = self.px(6);
        for i in 0..4 {
            let x = pad + (i % 2) * self.px(8);
            let y = title.top + self.px(1) + (i / 2) * self.px(8);
            self.card(rect(x, y, x + icon_unit, y + icon_unit), bg, ink, 2);
        }
        self.label(
            rect(pad + self.px(22), title.top, w - pad, title.bottom),
            &content.title,
            self.bold,
            ink,
            DT_LEFT,
        );
        self.label(title, &content.subtitle, self.small, ink, DT_RIGHT);
        self.label(
            rect(pad, bottom, w - pad, h),
            &content.hint,
            self.small,
            ink,
            DT_CENTER,
        );
        let Some(icons) = icons else { return };
        let count = icons.len() as i32;
        if count == 0 {
            return;
        }
        let step = ((w - 2 * pad) / count).min(self.px(132));
        let left = (w - step * count) / 2;
        let gap = self.px(4);
        let size = self
            .px(76)
            .min(step - 2 * gap)
            .min((bottom - top) * 3 / 5)
            .max(1);
        let y = (top + bottom - size - self.px(24)) / 2;
        for i in 0..count {
            let x = left + i * step;
            let index = icons.start + i as usize;
            let middle = x + step / 2;
            if index == selected {
                let inset = self.px(2);
                let outline = if content.accent == Accent::Graphite {
                    ink
                } else {
                    self.palette.accent
                };
                self.card(
                    rect(x + gap, top, x + step - gap, bottom),
                    outline,
                    outline,
                    10,
                );
                self.card(
                    rect(
                        x + gap + inset,
                        top + inset,
                        x + step - gap - inset,
                        bottom - inset,
                    ),
                    selection,
                    selection,
                    8,
                );
            }
            icons.draw(
                i as usize,
                self.dc,
                rect(middle - size / 2, y, middle - size / 2 + size, y + size),
            );
            self.label(
                rect(x + gap, y + size, x + step - gap, bottom - self.px(8)),
                &apps[index].1,
                self.normal,
                ink,
                DT_CENTER,
            );
        }
    }
}

pub(super) fn paint(
    dc: HDC,
    area: RECT,
    content: &PopupContent,
    dark: bool,
    dpi: i32,
    icons: Option<&AppIcons>,
) {
    unsafe {
        let buffer = CreateCompatibleDC(Some(dc));
        let bitmap = CreateCompatibleBitmap(dc, area.right, area.bottom);
        let buffered = !buffer.0.is_null() && !bitmap.0.is_null();
        let target = if buffered { buffer } else { dc };
        let saved = SaveDC(target);
        if buffered {
            SelectObject(target, bitmap.into());
        }
        SelectObject(target, GetStockObject(DC_BRUSH));
        SelectObject(target, GetStockObject(DC_PEN));
        SetBkMode(target, TRANSPARENT);
        let scaled = |size| font_px(size, dpi);
        let (palette, heading, bold, normal, small) = match &content.body {
            PopupBody::Shortcuts { columns, .. } => {
                let rows = columns[0].len().max(columns[1].len()).max(1) as i32;
                let height = ((area.bottom - 204 * dpi / 96) / rows / 5).clamp(8, scaled(12));
                let mut c = Palette::new(dark, content.accent);
                if dark {
                    c.background = 0x202021;
                    c.card = 0x303031;
                    c.border = 0x494949;
                    c.muted = 0xcececf;
                } else {
                    c.background = 0xf7f7f7;
                    c.card = 0xffffff;
                    c.text = 0x262626;
                    c.border = 0xe2e2e2;
                    c.muted = 0x636363;
                }
                (c, scaled(18), height, height, scaled(13))
            }
            PopupBody::Apps { .. } => (
                Palette::new(dark, content.accent),
                scaled(13),
                scaled(13),
                scaled(12),
                scaled(11),
            ),
            PopupBody::Phrases(_) => {
                let mut c = Palette::new(dark, content.accent);
                if dark {
                    c.background = 0x262627;
                    c.card = 0x353536;
                    c.text = 0xf2f2f3;
                    c.muted = 0xbdbdbf;
                    c.border = 0x373738;
                    if content.accent == Accent::Graphite {
                        c.accent = 0xffffff;
                    }
                } else {
                    c.background = 0xf4f4f5;
                    c.card = 0xe8e8e9;
                    c.text = 0x222223;
                    c.muted = 0x656568;
                    c.border = 0xe1e1e2;
                }
                // PhrasePadView scales its labels from a 212 pt disk.
                let (_, _, radius) = super::phrase_disk(area.right, area.bottom, dpi);
                let pad_font = |size: i32| ((size * radius + 53) / 106).max(1);
                (c, scaled(14), pad_font(15), pad_font(11), scaled(11))
            }
        };
        let (heading_weight, normal_weight) = match &content.body {
            PopupBody::Phrases(_) => (FW_MEDIUM, FW_MEDIUM),
            PopupBody::Apps { .. } => (FW_SEMIBOLD, FW_MEDIUM),
            PopupBody::Shortcuts { .. } => (FW_SEMIBOLD, FW_NORMAL),
        };
        let canvas = Canvas {
            dc: target,
            palette,
            dpi,
            symbol: font(bold, FW_NORMAL, w!("Segoe MDL2 Assets")),
            heading: font(heading, heading_weight, w!("Microsoft YaHei UI")),
            bold: font(bold, FW_SEMIBOLD, w!("Microsoft YaHei UI")),
            normal: font(normal, normal_weight, w!("Microsoft YaHei UI")),
            small: font(small, FW_NORMAL, w!("Microsoft YaHei UI")),
        };
        canvas.draw(area, content, icons, dark, dc);
        if buffered {
            let _ = BitBlt(
                dc,
                0,
                0,
                area.right,
                area.bottom,
                Some(buffer),
                0,
                0,
                SRCCOPY,
            );
        }
        let _ = RestoreDC(target, saved);
        if !buffer.0.is_null() {
            let _ = DeleteDC(buffer);
        }
        for font in [
            canvas.heading,
            canvas.bold,
            canvas.normal,
            canvas.small,
            canvas.symbol,
        ] {
            let _ = DeleteObject(font.into());
        }
        if !bitmap.0.is_null() {
            let _ = DeleteObject(bitmap.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::font_px;

    #[test]
    fn popup_type_uses_nearest_pixel_at_fractional_dpi() {
        assert_eq!([11, 12, 13, 18].map(|n| font_px(n, 96)), [11, 12, 13, 18]);
        assert_eq!([11, 12, 13, 18].map(|n| font_px(n, 120)), [14, 15, 16, 23]);
        assert_eq!([11, 12, 13, 18].map(|n| font_px(n, 144)), [17, 18, 20, 27]);
    }
}
