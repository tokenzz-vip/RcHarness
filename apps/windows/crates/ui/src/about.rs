//! Like the Mac About panel, this window does not replace a draft or a setup step.
use super::*;
use gpui_kit::{TitlebarOptions, WindowBounds, WindowOptions, component::text::TextView, size};

struct About(Arc<Image>);

pub(super) enum AboutWindow {
    Closed,
    Opening,
    Open(gpui_kit::AnyWindowHandle),
}

fn title() -> &'static str {
    tr("关于逍遥控", "About RcHarness")
}

impl Render for About {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let version = tr_format!("版本 {}", "Version {}", platform::updates::installed());
        column()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .bg(panel_bg(cx))
            .text_color(cx.theme().foreground)
            .text_size(px(BODY_SIZE))
            .child(img(self.0.clone()).size(px(64.)))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(platform::display_name()),
            )
            .child(tr(
                "小小遥控器，大大生产力",
                "A small remote for everyday tasks",
            ))
            .child(
                div()
                    .mt(px(6.))
                    .text_size(px(11.))
                    .text_color(cx.theme().muted_foreground)
                    .child(TextView::markdown("about-version", version).selectable(true)),
            )
    }
}

impl Dashboard {
    pub(super) fn show_about(&mut self, cx: &mut Context<Self>) {
        match self.about_window {
            AboutWindow::Opening => return,
            AboutWindow::Open(handle)
                if handle.update(cx, |_, w, _| w.activate_window()).is_ok() =>
            {
                return;
            }
            _ => {}
        }
        let initial_title = title();
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(initial_title.into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::centered(None, size(px(284.), px(208.)), cx)),
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        let logo = self.logo.clone();
        let opening = gpui_kit::open_window(options, cx, move |_, cx| cx.new(|_| About(logo)));
        self.about_window = AboutWindow::Opening;
        cx.spawn(async move |view, cx| {
            let result = opening.await;
            let _ = view.update(cx, |this, cx| match result {
                Ok((handle, _)) => {
                    this.about_window = AboutWindow::Open(handle);
                    if title() != initial_title {
                        this.refresh_about(cx);
                    }
                }
                Err(error) => {
                    this.about_window = AboutWindow::Closed;
                    this.notices.error(tr_format!(
                        "无法打开关于窗口 · {error}",
                        "Could not open About · {error}"
                    ));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn refresh_about(&self, cx: &mut Context<Self>) {
        if let AboutWindow::Open(handle) = self.about_window {
            let _ = handle.update(cx, |_, w, _| {
                w.set_window_title(title());
                w.refresh();
            });
        }
    }
}
