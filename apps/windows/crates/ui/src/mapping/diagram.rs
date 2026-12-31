//! Only image geometry lives here. Key availability comes from the catalog.
use super::*;
use gpui_kit::{PathBuilder, canvas, point};

type Marker = (&'static str, f32, f32);

const G10_ARTWORK: &str = "controller-dashboard-g10s-pro-bt.png";

// Unit-square centers from RemoteArtworkView.markerPositions(for:), calibrated
// against the same unscaled PNG crops. The image and hit regions share bounds.
pub(crate) fn layout(artwork: &str) -> (f32, &'static [Marker]) {
    match artwork {
        G10_ARTWORK => (
            320. / 1024.,
            &[
                ("power", 99. / 320., 90. / 1024.),
                ("playPause", 99. / 320., 151. / 1024.),
                ("buttonA", 160. / 320., 289. / 1024.),
                ("dpadUp", 160. / 320., 209. / 1024.),
                ("dpadDown", 160. / 320., 369. / 1024.),
                ("dpadLeft", 80. / 320., 289. / 1024.),
                ("dpadRight", 240. / 320., 289. / 1024.),
                ("buttonB", 96. / 320., 429. / 1024.),
                ("menu", 225. / 320., 429. / 1024.),
                ("pageUp", 75. / 320., 505. / 1024.),
                ("pageDown", 75. / 320., 595. / 1024.),
                ("options", 160. / 320., 550. / 1024.),
                ("rightShoulder", 245. / 320., 505. / 1024.),
                ("leftShoulder", 245. / 320., 595. / 1024.),
                ("delete", 118. / 320., 670. / 1024.),
                ("mute", 202. / 320., 670. / 1024.),
            ],
        ),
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
    g10: bool,
}

impl Layout {
    // A photo without action cards shares the fitted button outlines and
    // directional sectors, but has no leaders or offset within its frame.
    fn photo(artwork: &str, width: f32, image_h: f32) -> Self {
        Self {
            left: &[],
            right: &[],
            markers: layout(artwork).1,
            height: image_h,
            gap: 0.,
            card: 0.,
            center: width,
            width,
            image_h,
            top: 0.,
            g10: artwork == G10_ARTWORK,
            cast: artwork == "controller-dashboard-google-g9n9n.png",
            pro: artwork == "controller-dashboard-xiaomi-remote.png",
        }
    }

    fn new(artwork: &str, width: f32, available: f32) -> Self {
        let aspect = layout(artwork).0;
        let photo = Self::photo(artwork, aspect, 1.);
        let Self { g10, cast, .. } = photo;
        let left: &[_] = if g10 {
            &[
                "power",
                "playPause",
                "buttonB",
                "pageUp",
                "pageDown",
                "delete",
            ]
        } else if cast {
            &["buttonA", "buttonB", "home", "youtube", "power"]
        } else {
            &["power", "buttonB", "home", "menu"]
        };
        let right: &[_] = if g10 {
            &[
                "buttonA",
                "menu",
                "rightShoulder",
                "options",
                "leftShoulder",
                "mute",
            ]
        } else if cast {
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
            height,
            gap,
            card,
            center,
            top,
            image_h,
            width: image_h * aspect,
            ..photo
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
        if self.g10 {
            let dx = match key {
                "buttonB" => -46.,
                _ if self.left.contains(&key) => -22.,
                _ => 22.,
            };
            return (x + dx / 320., y);
        }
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
        if self.g10 {
            let scale = self.width / 320.;
            let (w, h) = match key {
                "buttonA" => (88., 88.),
                "buttonB" | "menu" => (110., 46.),
                "options" => (72., 158.),
                "pageUp" | "pageDown" | "rightShoulder" | "leftShoulder" => (68., 72.),
                "delete" | "mute" => (68., 64.),
                "playPause" => (96., 42.),
                _ => (96., 52.),
            };
            return (w * scale, h * scale);
        }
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
    // Separate keyboard focus rectangles. Mouse input uses input_at instead.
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
    fn corner_radius(self, key: &str, w: f32, h: f32) -> f32 {
        if self.g10 && key != "buttonA" {
            10. * self.width / 320.
        } else {
            w.max(h)
        }
    }

    fn highlight(self, key: &str, center: (f32, f32), pressed: bool, cx: &App) -> Div {
        let (w, h) = self.button(key);
        let tint = cx.theme().ring;
        div()
            .absolute()
            .left(px(center.0 - w / 2.))
            .top(px(center.1 - h / 2.))
            .w(px(w))
            .h(px(h))
            .rounded(px(self.corner_radius(key, w, h)))
            .border(px(if pressed { 2. } else { 1.25 }))
            .border_color(tint.opacity(if pressed { 1. } else { 0.9 }))
            .bg(tint.opacity(if pressed { 0.24 } else { 0.10 }))
    }

    // The Chromecast's inner and outer ring are offset ellipses. Use the
    // same sector vertices for painting and for pointer hit testing.
    fn sector(self, angle: f32) -> [(f32, f32); 42] {
        let (cx, cy) = self.location("buttonA");
        std::array::from_fn(|index| {
            let outer = index < 21;
            let (x, rx, ry) = match (self.cast, outer) {
                (true, true) => (0.448, self.width * 0.356, self.image_h * 0.135),
                (true, false) => (cx, self.width * 0.139, self.image_h * 0.051),
                (false, _) if self.g10 => {
                    let r = self.width * (if outer { 116. } else { 48. }) / 320.;
                    (cx, r, r)
                }
                _ => {
                    let r = self.width * if outer { 0.415 } else { 0.225 };
                    (cx, r, r)
                }
            };
            let step = if outer { index } else { 41 - index };
            let a = (angle + (step as f32 - 10.) * 4.2).to_radians();
            (
                x * self.width + rx * a.cos(),
                cy * self.image_h + ry * a.sin(),
            )
        })
    }

    fn input_at(self, x: f32, y: f32) -> Option<&'static str> {
        if !(0. ..self.width).contains(&x) || !(0. ..self.image_h).contains(&y) {
            return None;
        }
        if let Some(key) = self.markers.iter().find_map(|&(key, u, v)| {
            if DIRECTIONS.contains(&key) {
                return None;
            }
            let (w, h) = self.button(key);
            let a = (x - u * self.width).abs();
            let b = (y - v * self.image_h).abs();
            let inside = if self.g10 && key != "buttonA"
                || self.cast && matches!(key, "leftShoulder" | "rightShoulder")
            {
                let r = self.corner_radius(key, w, h).min(w.min(h) / 2.);
                (a - w / 2. + r).max(0.).hypot((b - h / 2. + r).max(0.)) <= r
            } else {
                (2. * a / w).hypot(2. * b / h) <= 1.
            };
            inside.then_some(key)
        }) {
            return Some(key);
        }
        let (_, cy) = self.location("buttonA");
        if (y - cy * self.image_h).abs() > self.width * 0.5 {
            return None;
        }
        for (key, angle) in DIRECTIONS.into_iter().zip([-90., 90., 180., 0.]) {
            let vertices = self.sector(angle);
            let mut inside = false;
            let mut prev = vertices[vertices.len() - 1];
            for (u, v) in vertices {
                if (v > y) != (prev.1 > y) && x < (prev.0 - u) * (y - v) / (prev.1 - v) + u {
                    inside = !inside;
                }
                prev = (u, v);
            }
            if inside {
                return Some(key);
            }
        }
        None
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
                                window.paint_path(path, if emphasis { t.ring } else { base });
                            }
                        }
                    }
                }
                // Light only the relevant sector of the ring. The Chromecast photo
                // has offset inner and outer ellipses.
                for (key, angle) in DIRECTIONS.into_iter().zip([-90., 90., 180., 0.]) {
                    if !active(key) {
                        continue;
                    }
                    let vertices = self
                        .sector(angle)
                        .map(|(x, y)| p(self.left_edge() + x, self.top + y));
                    let pressed = held.contains(key);
                    for (mut path, color) in [
                        (
                            PathBuilder::fill(),
                            t.ring.opacity(if pressed { 0.24 } else { 0.10 }),
                        ),
                        (
                            PathBuilder::stroke(px(if pressed { 2. } else { 1.25 })),
                            t.ring.opacity(if pressed { 1. } else { 0.9 }),
                        ),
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

pub(crate) fn live_highlights(
    artwork: &str,
    width: f32,
    height: f32,
    held: std::collections::BTreeSet<&'static str>,
    cx: &App,
) -> Div {
    let photo = Layout::photo(artwork, width, height);
    let mut layer = div().absolute().inset_0().size_full();
    for &(key, x, y) in photo.markers {
        if held.contains(key) && !DIRECTIONS.contains(&key) {
            layer = layer.child(photo.highlight(key, (x * width, y * height), true, cx));
        }
    }
    if held.iter().any(|key| DIRECTIONS.contains(key)) {
        layer = layer.child(photo.connectors(None, held));
    }
    layer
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
            let pressed = self.physical_pressed(key);
            let active = self.emphasized(key);
            let (hit_w, hit_h) = l.hit_size(key);
            div()
                .id(("remote-key", i))
                .role(Role::Button)
                .aria_label(mapping_name(self.settings.remote(), key))
                .aria_description(tr("编辑此按键的动作", "Edit actions for this button"))
                .tab_index(0)
                .focus_visible(|d| d.rounded_full().border_1().border_color(t.ring))
                .absolute()
                .left(px(l.left_edge() + x * l.width - hit_w / 2.))
                .top(px(l.top + y * l.image_h - hit_h / 2.))
                .w(px(hit_w))
                .h(px(hit_h))
                .when(active && !directional, |d| {
                    d.child(l.highlight(key, (hit_w / 2., hit_h / 2.), pressed, cx))
                })
                .on_click(
                    cx.listener(move |this, event: &gpui_kit::ClickEvent, w, cx| {
                        // Mouse clicks belong to the outline overlay. The keyboard
                        // and assistive technologies activate these focus targets.
                        if !matches!(event, gpui_kit::ClickEvent::Mouse(_)) {
                            this.open_trigger(key, 0, w, cx);
                        }
                    }),
                )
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
            .child({
                use gpui_kit::{ClickEvent, MouseMoveEvent};
                let origin = std::rc::Rc::new(std::cell::Cell::new(point(px(0.), px(0.))));
                let marker = origin.clone();
                let at = move |position: gpui_kit::Point<gpui_kit::Pixels>| {
                    let p = position - origin.get();
                    l.input_at(p.x.into(), p.y.into())
                };
                let hover = at.clone();
                div()
                    .id("remote-outline")
                    .absolute()
                    .occlude()
                    .left(px(l.left_edge()))
                    .top(px(l.top))
                    .w(px(l.width))
                    .h(px(l.image_h))
                    .child(
                        canvas(
                            move |bounds, _, _| marker.set(bounds.origin),
                            |_, _, _, _| {},
                        )
                        .size_full(),
                    )
                    .when_some(self.diagram, |d, key| {
                        let help = tr_format!(
                            "点击编辑{}",
                            "Click to edit {}",
                            mapping_name(self.settings.remote(), key)
                        );
                        d.cursor_pointer().tooltip(move |w, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(help.clone()).build(w, cx)
                        })
                    })
                    .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                        let key = hover(e.position);
                        if this.edit.is_none()
                            && this.confirm_reset.is_none()
                            && this.diagram != key
                        {
                            this.diagram = key;
                            cx.notify();
                        }
                    }))
                    .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                        if !*inside && let Some(key) = this.diagram {
                            this.preview_key(key, false, cx);
                        }
                    }))
                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                        let Some(key) = at(e.position()) else {
                            return;
                        };
                        if let ClickEvent::Mouse(mouse) = e
                            && at(mouse.down.position) != Some(key)
                        {
                            return;
                        }
                        this.open_trigger(key, 0, w, cx);
                    }))
            })
            .child(
                l.connectors(
                    self.diagram,
                    self.runtime
                        .held
                        .iter()
                        .map(|k| self.settings.remote().physical_input(k))
                        .collect(),
                ),
            )
    }

    pub(super) fn key_diagram(
        &self,
        width: f32,
        height: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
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
                        .map(|&k| self.mapping_card(k, side_width, l.card, window, cx)),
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
            .child(tr("方向键", "Direction buttons"))
            .when(self.runtime.engine.mouse_mode(), |d| {
                d.child(
                    caption(tr("鼠标模式已开启", "Mouse mode on"), cx)
                        .font_weight(FontWeight::NORMAL),
                )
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
                    self.mapping_card(key, direction_width(width), DIRECTION_HEIGHT, window, cx)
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
    fn english_double_action_fits_without_crowding_tap_and_hold() {
        for viewport in 1020..=1280 {
            let (width, _) = canvas_size(viewport as f32, 772.);
            let card = direction_width(width);
            let (font, inset) = trigger_metrics(card);
            // Segoe UI Semibold "Add workspace" occupies about seven em.
            let text = 7. * font;
            assert!(double_width(card, inset, text) >= text + 2. * inset);
            let room = card - 2. * (CARD_PADDING + SEPARATOR_WIDTH);
            let widest = double_width(card, inset, 1000.);
            assert!(widest <= room / 2.);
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
    fn g10_follows_the_button_outlines_including_the_dpad_gaps() {
        for height in [411., 459., 468.] {
            let l = Layout::new(G10_ARTWORK, 971., height);
            for &(key, x, y) in l.markers {
                assert_eq!(l.input_at(x * l.width, y * l.image_h), Some(key));
            }
            let at = |x: f32, y: f32| l.input_at(x * l.width / 320., y * l.image_h / 1024.);
            assert_eq!(at(160., 243.), None);
            assert_eq!(at(220., 229.), None);
            assert_eq!(at(204., 213.), Some("dpadUp"));
            assert_eq!(at(160., 622.), Some("options"));
            assert_eq!(at(160., 429.), None);
        }
    }

    #[test]
    fn live_and_editor_outlines_follow_each_remote_at_both_sizes() {
        for remote in remotes() {
            let aspect = layout(&remote.artwork).0;
            for height in [400., 356_f32.min(90. / aspect)] {
                let l = Layout::photo(&remote.artwork, height * aspect, height);
                for &(key, x, y) in l.markers {
                    assert_eq!(
                        l.input_at(x * l.width, y * l.image_h),
                        Some(key),
                        "{}",
                        remote.id
                    );
                }
                let (x, y) = l.location("buttonA");
                let (x, y) = (x * l.width, y * l.image_h);
                // The outer edge is still part of the key far beyond its marker.
                let offset = l.width * 0.30;
                assert_eq!(l.input_at(x + offset, y), Some("dpadRight"));
                assert_eq!(l.input_at(x, y - offset), Some("dpadUp"));
                assert_eq!(l.input_at(0., 0.), None);
                assert_eq!(l.input_at(x, l.image_h * 0.94), None);
                if !l.cast {
                    assert_eq!(l.input_at(x + offset * 0.75, y - offset * 0.75), None);
                }
            }
        }
    }

    #[test]
    fn every_key_has_a_unique_card_and_hit_target_at_each_window_size() {
        for r in remotes() {
            for (width, height) in [(871., 411.), (971., 459.), (1120., 468.)] {
                let l = Layout::new(&r.artwork, width, height);
                assert_eq!(l.markers.len(), r.physical_inputs().count());
                let cards: Vec<_> = l
                    .left
                    .iter()
                    .chain(l.right)
                    .chain(&DIRECTIONS)
                    .copied()
                    .collect();
                assert_eq!(cards.len(), r.physical_inputs().count());
                for k in r.physical_inputs() {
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
