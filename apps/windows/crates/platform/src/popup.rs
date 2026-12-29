//! Structured data for overlays. No padded text or font assumptions escape
//! the native renderer. All labels and hints are supplied by the UI.
use rcharness_core::model::{Accent, Remote};

#[cfg(windows)]
mod draw;
#[cfg(windows)]
mod images;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::Popup;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopupContent {
    pub title: String,
    pub subtitle: String,
    pub hint: String,
    pub accent: Accent,
    pub body: PopupBody,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PopupBody {
    Shortcuts {
        remote: &'static Remote,
        /// Row index and leader end point in thousandths of the image height.
        columns: [Vec<(usize, u16)>; 2],
        scopes: Vec<&'static str>,
        header: [String; 4],
        /// Label, single, double, hold. Empty cells are hidden, “—” means unbound.
        rows: Vec<[String; 4]>,
    },
    Apps {
        /// Executable name and display name, in switcher order.
        apps: Vec<(String, String)>,
        selected: usize,
    },
    /// Up, down, left, right, OK. Each card has a direction and two titles.
    Phrases(Box<[[String; 3]; 5]>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupAction {
    Close,
    Phrase(usize),
}

#[cfg(any(windows, test))]
fn phrase_disk(width: i32, height: i32, dpi: i32) -> (i32, i32, i32) {
    let radius = (122 * dpi / 96)
        .min(width / 2)
        .min((height - 96 * dpi / 96) / 2)
        .max(0);
    (width / 2, height / 2 - 8 * dpi / 96, radius)
}

#[cfg(any(windows, test))]
fn overview_close(width: i32, height: i32, dpi: i32) -> [i32; 4] {
    let right = width - (20 * dpi / 96).min(width / 9);
    let y = (70 * dpi / 96).min(height / 6) / 2;
    let half = (15 * dpi / 96).min(y);
    [right - 44 * dpi / 96, y - half, right, y + half]
}

#[cfg(any(windows, test))]
impl PopupBody {
    fn hit(&self, width: i32, height: i32, dpi: i32, x: i32, y: i32) -> Option<PopupAction> {
        if x < 0 || y < 0 || x >= width || y >= height {
            return None;
        }
        let inside =
            |[left, top, right, bottom]: [i32; 4]| x >= left && x < right && y >= top && y < bottom;
        match self {
            Self::Shortcuts { .. } => {
                inside(overview_close(width, height, dpi)).then_some(PopupAction::Close)
            }
            Self::Apps { .. } => None,
            Self::Phrases(_) => {
                if inside([
                    width - 40 * dpi / 96,
                    12 * dpi / 96,
                    width - 16 * dpi / 96,
                    36 * dpi / 96,
                ]) {
                    return Some(PopupAction::Close);
                }
                let (cx, cy, radius) = phrase_disk(width, height, dpi);
                if radius == 0 {
                    return None;
                }
                let (dx, dy) = ((x - cx) as f32, (y - cy) as f32);
                let r = dx.hypot(dy);
                let ratio = r / radius as f32;
                if ratio <= 0.34 {
                    return Some(PopupAction::Phrase(4));
                }
                // Leave the circular divider and the angular gaps inert, just like the pad.
                if !(0.36..=1.).contains(&ratio) || dx.abs().min(dy.abs()) > r * 0.6883546 {
                    return None;
                }
                let index = if dx.abs() > dy.abs() {
                    if dx < 0. { 2 } else { 3 }
                } else if dy < 0. {
                    0
                } else {
                    1
                };
                Some(PopupAction::Phrase(index))
            }
        }
    }

    fn size(&self, work_width: i32, work_height: i32, dpi: i32) -> (i32, i32) {
        let (width, height, margin) = match self {
            Self::Shortcuts { columns, .. } => {
                (1100, if columns[1].len() > 5 { 710 } else { 630 }, 32)
            }
            Self::Apps { apps, .. } => ((48 + 132 * apps.len() as i32).clamp(360, 920), 256, 48),
            Self::Phrases(_) => (296, 340, 24),
        };
        let fit = |ideal: i32, available: i32| {
            (ideal * dpi / 96).min((available - margin * dpi / 96).max(1))
        };
        (fit(width, work_width), fit(height, work_height))
    }
}

#[cfg(any(windows, test))]
fn visible_apps(count: usize, selected: usize, limit: usize) -> std::ops::Range<usize> {
    let len = count.min(limit);
    let start = selected.saturating_sub(len / 2).min(count - len);
    start..start + len
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_windows_fit_the_monitor_work_area() {
        let phrases = PopupBody::Phrases(Box::default());
        assert_eq!(phrases.size(1920, 1040, 144), (444, 510));
        let mut overview = PopupBody::Shortcuts {
            remote: &rcharness_core::model::remotes()[0],
            columns: [vec![(0, 0); 4], vec![(0, 0); 5]],
            scopes: vec![],
            header: Default::default(),
            rows: vec![Default::default(); 13],
        };
        assert_eq!(overview.size(1280, 680, 144), (1232, 632));
        assert_eq!(overview.size(1920, 1040, 96), (1100, 630));
        if let PopupBody::Shortcuts { columns, .. } = &mut overview {
            columns[1].push((13, 720));
        }
        assert_eq!(overview.size(1920, 1040, 96), (1100, 710));
        let switcher = PopupBody::Apps {
            apps: vec![Default::default(); 6],
            selected: 4,
        };
        assert_eq!(switcher.size(1920, 1040, 96), (840, 256));
        assert_eq!(switcher.size(800, 480, 144), (728, 384));
    }

    #[test]
    fn pad_sectors_follow_dpi_and_leave_the_dividers_inert() {
        let pad = PopupBody::Phrases(Box::default());
        for dpi in [96, 144, 192] {
            let hit = |x: i32, y: i32| {
                pad.hit(
                    296 * dpi / 96,
                    340 * dpi / 96,
                    dpi,
                    x * dpi / 96,
                    y * dpi / 96,
                )
            };
            for (i, (x, y)) in [(148, 60), (148, 264), (48, 162), (248, 162), (148, 162)]
                .into_iter()
                .enumerate()
            {
                assert_eq!(hit(x, y), Some(PopupAction::Phrase(i)));
            }
            assert_eq!(hit(268, 24), Some(PopupAction::Close));
            for (x, y) in [(148, 35), (188, 202), (148, 205), (3, 162)] {
                assert_eq!(hit(x, y), None);
            }
        }
    }

    #[test]
    fn the_active_application_stays_in_view_at_both_ends() {
        assert_eq!(visible_apps(3, 1, 6), 0..3);
        assert_eq!(visible_apps(12, 0, 5), 0..5);
        assert_eq!(visible_apps(12, 7, 5), 5..10);
        assert_eq!(visible_apps(12, 11, 5), 7..12);
    }
}
