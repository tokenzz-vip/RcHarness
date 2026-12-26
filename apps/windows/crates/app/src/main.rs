#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui_kit::{assets::Assets, *};
use rcharness_ui::Dashboard;

fn main() {
    if rcharness_platform::single_instance().is_err() {
        return;
    }
    gpui_kit::application().with_assets(Assets).run(|cx| {
        gpui_kit::init(cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("RcHarness".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::centered(None, size(px(1100.), px(780.)), cx)),
            window_min_size: Some(size(px(930.), px(610.))),
            ..Default::default()
        };
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Dashboard::new(window, cx))
        })
        .expect("无法打开 RcHarness 窗口");
        if !std::env::args().any(|a| a == "--background") {
            cx.activate(true);
        }
    });
}
