#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui_kit::{assets::AllAssets, *};
use rcharness_platform::DISPLAY_NAME;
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
                title: Some(DISPLAY_NAME.into()),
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
        let opening = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Dashboard::new(window, cx))
        });
        cx.spawn(async move |cx| {
            opening
                .await
                .unwrap_or_else(|error| panic!("无法打开{DISPLAY_NAME}窗口：{error:?}"));
            if !std::env::args().any(|a| a == "--background") {
                cx.update(|cx| cx.activate(true));
            }
        })
        .detach();
    });
}
