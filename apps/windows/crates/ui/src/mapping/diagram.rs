//! Only image geometry lives here. Key availability comes from the catalog.
use super::*;
use gpui_kit::{PathBuilder, canvas, point};

type Marker = (&'static str, f32, f32);

// Unit-square centers from RemoteArtworkView.markerPositions(for:), calibrated
// against the same unscaled PNG crops. The image and hit regions share bounds.
pub(crate) fn layout(artwork: &str) -> (f32, &'static [Marker]) {
    match artwork {
        "controller-dashboard-xiaomi-rc001.png" => (
            249. / 984.,
            &[
                ("power", 0.261, 0.071),
                ("options", 0.735, 0.071),
                ("buttonA", 0.502, 0.234),
                ("dpadUp", 0.502, 0.153),
                ("dpadDown", 0.502, 0.315),
                ("dpadLeft", 0.207, 0.234),
                ("dpadRight", 0.797, 0.234),
                ("buttonB", 0.293, 0.392),
                ("home", 0.293, 0.486),
                ("menu", 0.293, 0.579),
                ("rightShoulder", 0.703, 0.392),
                ("leftShoulder", 0.703, 0.486),
                ("buttonY", 0.703, 0.579),
            ],
        ),
        "controller-dashboard-xiaomi-remote.png" => (
            260. / 1025.,
            &[
                ("power", 0.240, 0.070),
                ("options", 0.760, 0.070),
                ("buttonA", 0.498, 0.226),
                ("dpadUp", 0.50, 0.15),
                ("dpadDown", 0.50, 0.31),
                ("dpadLeft", 0.20, 0.235),
                ("dpadRight", 0.80, 0.235),
                ("buttonB", 0.291, 0.383),
                ("rightShoulder", 0.705, 0.383),
                ("home", 0.291, 0.478),
                ("leftShoulder", 0.705, 0.478),
                ("menu", 0.291, 0.574),
                ("buttonY", 0.705, 0.574),
            ],
        ),
        "controller-dashboard-google-g9n9n.png" => (
            392. / 1333.,
            &[
                ("buttonA", 0.423, 0.154),
                ("dpadUp", 0.423, 0.060),
                ("dpadDown", 0.423, 0.248),
                ("dpadLeft", 0.155, 0.154),
                ("dpadRight", 0.691, 0.154),
                ("buttonB", 0.242, 0.353),
                ("options", 0.638, 0.355),
                ("home", 0.242, 0.478),
                ("mute", 0.638, 0.482),
                ("youtube", 0.242, 0.603),
                ("netflix", 0.638, 0.608),
                ("power", 0.245, 0.726),
                ("inputSource", 0.640, 0.728),
                ("rightShoulder", 0.964, 0.233),
                ("leftShoulder", 0.964, 0.314),
            ],
        ),
        _ => (0., &[]),
    }
}

const DIRECTIONS: [&str; 4] = ["dpadUp", "dpadDown", "dpadLeft", "dpadRight"];
const SECTION_GAP: f32 = 24.;
const DIRECTION_HEIGHT: f32 = 72.;
const DIRECTION_HEADER: f32 = 16.;
const DIRECTION_SECTION: f32 = SECTION_GAP * 2. + DIRECTION_HEADER + INLINE_GAP + DIRECTION_HEIGHT;
const MAX_CARD_HEIGHT: f32 = 68.;
const MAX_DIAGRAM_HEIGHT: f32 = 6. * MAX_CARD_HEIGHT + 5. * CONTROLS_GAP;
const LABEL_SPACE: f32 = 24.;

fn direction_width(width: f32) -> f32 {
    (width - 3. * INLINE_GAP) / 4.
}

/// Mirrors MappingLayout in MappingPage.swift. Each dimension is in logical pixels.
#[derive(Clone, Copy)]
struct Layout {
    left: &'static [&'static str],
    right: &'static [&'static str],
    markers: &'static [Marker],
    height: f32,
    gap: f32,
    card: f32,
    center: f32,
    width: f32,
    image_h: f32,
    top: f32,
    cast: bool,
    pro: bool,
}

impl Layout {
    fn new(artwork: &str, width: f32, available: f32) -> Self {
        let cast = artwork == "controller-dashboard-google-g9n9n.png";
        let pro = artwork == "controller-dashboard-xiaomi-remote.png";
        let (aspect, markers) = super::layout(artwork);
        let left: &[_] = if cast {
            &["buttonA", "buttonB", "home", "youtube", "power"]
        } else {
            &["power", "buttonB", "home", "menu"]
        };
        let right: &[_] = if cast {
            &[
                "rightShoulder",
                "leftShoulder",
                "options",
                "mute",
                "netflix",
                "inputSource",
            ]
        } else {
            &[
                "options",
                "buttonA",
                "rightShoulder",
                "leftShoulder",
                "buttonY",
            ]
        };
        let rows = right.len() as f32;
        let height = available.clamp(0., MAX_DIAGRAM_HEIGHT);
        let gaps = rows - 1.;
        let grid = height.min(rows * MAX_CARD_HEIGHT + gaps * CONTROLS_GAP);
        let gap = ((grid - rows * MAX_CARD_HEIGHT) / gaps).clamp(INLINE_GAP, CONTROLS_GAP);
        let card = ((grid - gaps * gap) / rows).max(0.);
        let center = (width * 0.21).clamp(164., 224.);
        let image_h = (height * 0.83)
            .min(height - LABEL_SPACE)
            .min((center - 64.) * 3.2)
            .max(0.);
        let top = ((height - image_h - LABEL_SPACE) / 2.).max(0.);
        Self {
            left,
            right,
            markers,
            height,
            gap,
            card,
            center,
            width: image_h * aspect,
            image_h,
            top,
            cast,
            pro,
        }
    }
    fn location(self, key: &str) -> (f32, f32) {
        let &(_, x, y) = self
            .markers
            .iter()
            .find(|m| m.0 == key)
            .expect("artwork coordinate");
        (x, y)
    }
    fn connector(self, key: &str) -> (f32, f32) {
        let (x, y) = self.location(key);
        if self.cast {
            return match key {
                "buttonA" => (x + 0.065, 0.128),
                "rightShoulder" | "leftShoulder" => (x, y),
                "inputSource" => (x + 0.055, y),
                _ if self.left.contains(&key) => (x - 0.065, y),
                _ => (x + 0.065, y),
            };
        }
        if self.pro {
            return match key {
                "power" => (0.175, y),
                "options" => (0.825, y),
                "buttonA" => (0.610, 0.2),
                "buttonB" => (0.205, y),
                "home" | "menu" => (0.2, y),
                _ => (0.8, y),
            };
        }
        match key {
            "buttonA" => (0.610, 0.208),
            _ if self.left.contains(&key) => (x - 0.075, y),
            _ => (x + 0.075, y),
        }
    }
    fn button(self, key: &str) -> (f32, f32) {
        if self.cast {
            return match key {
                "leftShoulder" | "rightShoulder" => (self.width * 0.05, self.image_h * 0.078),
                "power" | "inputSource" => (self.width * 0.18, self.image_h * 0.055),
                "buttonA" => (self.width * 0.26, self.image_h * 0.098),
                _ => (self.width * 0.27, self.image_h * 0.095),
            };
        }
        let diameter = self.width
            * match key {
                "power" | "options" if self.pro => 0.22,
                "power" | "options" => 0.25,
                "buttonA" => 0.43,
                _ => 0.33,
            };
        (diameter, diameter)
    }
    // Keep OK and all quadrants distinct while enlarging the narrow volume rocker.
    fn hit_size(self, key: &str) -> (f32, f32) {
        let (w, h) = self.button(key);
        if DIRECTIONS.contains(&key) {
            (self.width * 0.15, self.width * 0.15)
        } else if self.cast && key == "buttonA" {
            (w, w)
        } else {
            (w.max(14.), h)
        }
    }
    fn left_edge(self) -> f32 {
        (self.center - self.width) / 2.
    }

    fn connectors(
        self,
        preview: Option<&'static str>,
        held: std::collections::BTreeSet<&'static str>,
    ) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let p = |x, y| bounds.origin + point(px(x), px(y));
                let t = cx.theme();
                let base = t.foreground.opacity(if t.is_dark() { 0.2 } else { 0.12 });
                let active = |k: &str| held.contains(k) || (held.is_empty() && preview == Some(k));
                // Draw highlighted leaders last. The neutral lines stop at the image edge.
                for emphasis in [false, true] {
                    for (keys, dir) in [(self.left, 1.), (self.right, -1.)] {
                        for (i, &key) in keys
                            .iter()
                            .enumerate()
                            .filter(|(_, k)| active(k) == emphasis)
                        {
                            let (x, y) = self.connector(key);
                            let x = self.left_edge() + x * self.width;
                            let y = self.top + y * self.image_h;
                            let start_y = self.card / 2. + i as f32 * (self.card + self.gap);
                            let (start, entry) = if dir > 0. {
                                (2., self.left_edge())
                            } else {
                                (self.center - 2., self.left_edge() + self.width)
                            };
                            let lane = entry - dir * 12.;
                            let mut path = PathBuilder::stroke(px(if held.contains(key) {
                                2.
                            } else if emphasis {
                                1.5
                            } else {
                                1.
                            }));
                            path.move_to(p(start, start_y));
                            path.cubic_bezier_to(p(entry, y), p(lane, start_y), p(lane, y));
                            if emphasis {
                                path.line_to(p(x, y));
                                path.move_to(p(x - dir * 4., y - 2.5));
                                path.line_to(p(x, y));
                                path.line_to(p(x - dir * 4., y + 2.5));
                            }
                            if let Ok(path) = path.build() {
                                window.paint_path(path, if emphasis { t.primary } else { base });
                            }
                        }
                    }
                }
                // Light only the relevant sector of the ring. The Chromecast photo
                // has offset inner and outer ellipses.
                let (cx0, cy0) = self.location("buttonA");
                for (key, angle) in DIRECTIONS.into_iter().zip([-90., 90., 180., 0.]) {
                    if !active(key) {
                        continue;
                    }
                    let mut vertices = Vec::with_capacity(42);
                    for outer in [true, false] {
                        let (x, rx, ry) = match (self.cast, outer) {
                            (true, true) => (0.448, self.width * 0.356, self.image_h * 0.135),
                            (true, false) => (cx0, self.width * 0.139, self.image_h * 0.051),
                            (false, _) => {
                                let r = self.width * if outer { 0.415 } else { 0.225 };
                                (cx0, r, r)
                            }
                        };
                        for i in 0..=20 {
                            let a = (angle + (i as f32 - 10.) * if outer { 4.2 } else { -4.2 })
                                .to_radians();
                            vertices.push(p(
                                self.left_edge() + x * self.width + rx * a.cos(),
                                self.top + cy0 * self.image_h + ry * a.sin(),
                            ));
                        }
                    }
                    for (mut path, color) in [
                        (
                            PathBuilder::fill(),
                            t.primary
                                .opacity(if held.contains(key) { 0.4 } else { 0.22 }),
                        ),
                        (PathBuilder::stroke(px(1.6)), t.primary),
                    ] {
                        path.add_polygon(&vertices, true);
                        if let Ok(path) = path.build() {
                            window.paint_path(path, color)
                        }
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

pub(crate) type OverviewAnchors = Vec<(&'static str, f32)>;

/// The native overview scales the same leader endpoints to its own photo bounds.
pub(crate) fn overview_layout(artwork: &str) -> (OverviewAnchors, OverviewAnchors) {
    let layout = Layout::new(artwork, 971., 459.);
    let anchors = |keys: &[&'static str]| {
        keys.iter()
            .map(|&key| (key, layout.connector(key).1))
            .collect()
    };
    (anchors(layout.left), anchors(layout.right))
}

impl Dashboard {
    fn artwork_panel(&self, l: Layout, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let hits = l.markers.iter().enumerate().map(|(i, &(key, x, y))| {
            let directional = DIRECTIONS.contains(&key);
            let (w, h) = l.button(key);
            let pressed = self.runtime.held.contains(key);
            let active = self.emphasized(key);
            let (hit_w, hit_h) = l.hit_size(key);
            div()
                .id(("remote-key", i))
                .role(Role::Button)
                .aria_label(mapping_name(key))
                .absolute()
                .left(px(l.left_edge() + x * l.width - hit_w / 2.))
                .top(px(l.top + y * l.image_h - hit_h / 2.))
                .w(px(hit_w))
                .h(px(hit_h))
                .cursor_pointer()
                .when(active && !directional, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px((hit_w - w) / 2.))
                            .top(px((hit_h - h) / 2.))
                            .w(px(w))
                            .h(px(h))
                            .rounded_full()
                            .border(px(if pressed { 2. } else { 1.5 }))
                            .border_color(t.primary)
                            .bg(t.primary.opacity(if pressed { 0.4 } else { 0.22 })),
                    )
                })
                .on_hover(
                    cx.listener(move |this, inside, _, cx| this.preview_key(key, *inside, cx)),
                )
                .on_click(cx.listener(move |this, _, w, cx| this.open_trigger(key, 0, w, cx)))
                .test_support()
        });
        div()
            .relative()
            .flex_shrink_0()
            .w(px(l.center))
            .h(px(l.height))
            .child(
                div()
                    .absolute()
                    .top(px(l.top))
                    .left(px(l.left_edge()))
                    .w(px(l.width))
                    .h(px(l.image_h))
                    .rounded(px(l.width * 0.24))
                    .shadow_md()
                    .child(
                        img(self.remote_image.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
            )
            .child(
                caption(self.settings.remote().model.clone(), cx)
                    .absolute()
                    .top(px(l.top + l.image_h + INLINE_GAP))
                    .w_full()
                    .text_center()
                    .font_family("Consolas")
                    .text_size(px(11.))
                    .line_height(px(14.)),
            )
            .children(hits)
            .child(l.connectors(self.diagram, self.runtime.held.clone()))
    }

    pub(super) fn key_diagram(&self, width: f32, height: f32, cx: &Context<Self>) -> Div {
        let l = Layout::new(
            &self.settings.remote().artwork,
            width,
            height - DIRECTION_SECTION,
        );
        let side_width = (width - l.center) / 2.;
        let stack = |keys: &[&'static str]| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .gap(px(l.gap))
                .children(
                    keys.iter()
                        .map(|&k| self.mapping_card(k, side_width, l.card, cx)),
                )
        };
        let pad = drawn_icon(
            r#"<path stroke-width="1.65" d="M12 1 16 5 12 9 8 5Z M23 12 19 16 15 12 19 8Z M12 15 16 19 12 23 8 19Z M9 12 5 16 1 12 5 8Z"/>"#,
        );
        let nav = row()
            .w_full()
            .h(px(DIRECTION_HEADER))
            .flex_shrink_0()
            .gap(px(INLINE_GAP))
            .text_size(px(BODY_SIZE))
            .font_weight(FontWeight::SEMIBOLD)
            .child(pad.size(px(16.)))
            .child("方向键")
            .when(self.runtime.engine.mouse_mode(), |d| {
                d.child(caption("鼠标模式已开启", cx).font_weight(FontWeight::NORMAL))
            })
            .child(
                div().flex_1().h(px(16.)).child(
                    div()
                        .w_full()
                        .h(px(8.))
                        .border_b_1()
                        .border_color(cx.theme().foreground.opacity(0.16)),
                ),
            );
        column()
            .gap(px(0.))
            .h(px(height))
            .pb(px(SECTION_GAP))
            .child(
                row()
                    .h(px(l.height))
                    .flex_shrink_0()
                    .items_start()
                    .gap(px(0.))
                    .child(stack(l.left))
                    .child(self.artwork_panel(l, cx))
                    .child(stack(l.right)),
            )
            .child(div().flex_1().min_h(px(SECTION_GAP)))
            .child(column().gap(px(INLINE_GAP)).child(nav).child(
                row().gap(px(INLINE_GAP)).children(DIRECTIONS.map(|key| {
                    self.mapping_card(key, direction_width(width), DIRECTION_HEIGHT, cx)
                })),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_image_centers_the_remote_and_aligns_the_top_leaders() {
        // docs/images/key-mapping.png is 1120 × 820 logical points at 2x.
        let artwork = "controller-dashboard-xiaomi-rc001.png";
        let (width, height) = canvas_size(1120., 820.);
        assert_eq!((width, height), (971., 603.));
        let l = Layout::new(artwork, width, height - DIRECTION_SECTION);
        assert_eq!(l.height, 459.);
        assert_eq!((l.card, l.gap), (68., 12.));
        assert!((l.top - 27.).abs() < 1.);
        assert!((l.image_h - 381.).abs() < 1.);
        let (left, right) = overview_layout(artwork);
        for (column, index, key, screen_y) in [
            (&left, 0, "power", 207.),
            (&left, 1, "buttonB", 329.),
            (&right, 0, "options", 207.),
            (&right, 1, "buttonA", 259.),
        ] {
            let (anchor, y) = column[index];
            assert_eq!(anchor, key);
            assert!((153. + l.top + y * l.image_h - screen_y).abs() < 1.);
        }
    }
    #[test]
    fn direction_cells_fit_five_glyphs_and_keep_the_reference_insets_at_full_size() {
        for viewport in 1020..=1280 {
            let (width, _) = canvas_size(viewport as f32, 772.);
            let card = direction_width(width);
            let (font, inset) = trigger_metrics(card);
            let text = (card - 2. * CARD_PADDING - 2. * SEPARATOR_WIDTH) / 3. - 2. * inset;
            assert!(
                text >= 5. * font + 1.,
                "viewport {viewport} clips 上一个会话"
            );
            assert!(font >= 12. * 0.92);
            if viewport >= 1120 {
                assert_eq!((font, inset), (12., 4.));
            }
        }
    }
    #[test]
    fn six_rows_fit_at_minimum_size_and_large_windows_keep_the_diagram_bounded() {
        let artwork = "controller-dashboard-google-g9n9n.png";
        let (w, h) = canvas_size(1020., 772.);
        assert_eq!((w, h), (871., 555.));
        let l = Layout::new(artwork, w, h - DIRECTION_SECTION);
        assert_eq!(l.gap, 8.);
        assert!((l.card * 6. + l.gap * 5. - 411.).abs() < 0.01);
        let (w, h) = canvas_size(1920., 1080.);
        let l = Layout::new(artwork, w, h - DIRECTION_SECTION);
        assert_eq!(
            (w, l.height, l.center, l.card, l.gap),
            (1120., 468., 224., 68., 12.)
        );
    }
    #[test]
    fn every_key_has_a_unique_card_and_hit_target_at_each_window_size() {
        for r in remotes() {
            for (width, height) in [(871., 411.), (971., 459.), (1120., 468.)] {
                let l = Layout::new(&r.artwork, width, height);
                assert_eq!(l.markers.len(), r.inputs.len());
                let cards: Vec<_> = l
                    .left
                    .iter()
                    .chain(l.right)
                    .chain(&DIRECTIONS)
                    .copied()
                    .collect();
                assert_eq!(cards.len(), r.inputs.len());
                for k in &r.inputs {
                    assert_eq!(cards.iter().filter(|&&a| a == k).count(), 1);
                    let (x, y) = l.location(k);
                    assert!((0.0..1.0).contains(&x) && (0.0..1.0).contains(&y));
                    if !DIRECTIONS.contains(&k.as_str()) {
                        let (x, y) = l.connector(k);
                        assert!((0.0..1.0).contains(&x) && (0.0..1.0).contains(&y));
                    }
                }
                for (i, &(key, x, y)) in l.markers.iter().enumerate() {
                    let (w, h) = l.hit_size(key);
                    for &(other, u, v) in &l.markers[..i] {
                        let (ow, oh) = l.hit_size(other);
                        assert!(
                            (x - u).abs() * l.width >= (w + ow) * 0.5
                                || (y - v).abs() * l.image_h >= (h + oh) * 0.5,
                            "{key} overlaps {other}"
                        );
                    }
                }
                assert!(l.card >= 54.);
                assert!(l.left_edge() >= 32.);
            }
        }
    }
}
