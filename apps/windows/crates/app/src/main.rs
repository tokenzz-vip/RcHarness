#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui_kit::{assets::AllAssets, *};
use rcharness_ui::Dashboard;

fn main() {
    if rcharness_platform::single_instance().is_err() {
        return;
    }
    gpui_kit::application().with_assets(AllAssets).run(|cx| {
        gpui_kit::init(cx);
        // Thin CJK strokes at 11–13 px need full pixels, including on scaled screens.
        cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("RcHarness".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::centered(None, size(px(1120.), px(820.)), cx)),
            window_min_size: Some(size(px(1020.), px(772.))),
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
