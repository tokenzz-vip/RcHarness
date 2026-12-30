//! Manual and opt-in daily checks share the Windows release filter. Only a
//! manual action is allowed to open the browser.
use super::*;
use gpui_kit::component::{Disableable, checkbox::Checkbox};
use platform::updates::{Preferences, check, installed, local_now, release_url};
use std::path::Path;

pub(super) const REPOSITORY: &str = "https://github.com/tokenzz-vip/RcHarness";
pub(super) const WEBSITE: &str = "https://rcharness.tokenzz.vip";
const HISTORY: &str = "https://github.com/tokenzz-vip/RcHarness/releases";

pub(super) struct Updater {
    prefs: Preferences,
    pending: bool,
    next_poll: Instant,
    error: Option<String>,
}

impl Updater {
    pub(super) fn load(path: &Path) -> Self {
        Self {
            prefs: Preferences::load(path),
            pending: false,
            next_poll: Instant::now(),
            error: None,
        }
    }

    fn should_poll(&mut self, now: Instant) -> bool {
        if !self.prefs.automatic || self.pending || now < self.next_poll {
            return false;
        }
        self.next_poll = now + Duration::from_secs(60);
        true
    }

    fn last_check(&self) -> String {
        match self.prefs.last {
            None => "尚未检查更新".into(),
            Some(stamp) => format!(
                "上次检查：{} {:02}:{:02}",
                charts::date(stamp.day),
                stamp.minute / 60,
                stamp.minute % 60,
            ),
        }
    }
}

impl Dashboard {
    pub(super) fn poll_updates(&mut self, cx: &mut Context<Self>) {
        if self.updates.should_poll(Instant::now()) {
            self.check_updates(false, cx);
        }
    }

    fn set_prereleases(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let mut prefs = self.updates.prefs.clone();
        prefs.set_include_prereleases(enabled);
        match prefs.save(&self.path) {
            Ok(()) => self.updates.prefs = prefs,
            Err(error) => {
                // A failed opt-in must never allow previews. A failed opt-out
                // still excludes them for this session, including pending checks.
                self.updates.prefs.set_include_prereleases(false);
                self.notices
                    .error(format!("未能保存预发布版设置，本次运行已关闭 · {error}"));
            }
        }
        cx.notify();
    }

    fn set_automatic_updates(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let mut prefs = self.updates.prefs.clone();
        prefs.automatic = enabled;
        if let Err(error) = prefs.save(&self.path) {
            // Never enable requests after a failed opt-in. On a failed opt-out
            // stop this instance immediately and disclose the persistence error.
            self.updates.prefs.automatic = false;
            self.notices
                .error(format!("未能保存自动检查设置，本次运行已关闭 · {error}"));
        } else {
            self.updates.prefs = prefs;
            self.updates.next_poll = Instant::now();
        }
        cx.notify();
    }

    fn check_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.updates.pending {
            return;
        }
        let stamp = local_now();
        let mut prefs = self.updates.prefs.clone();
        if !manual && !prefs.due(stamp.day) {
            return;
        }
        // Reserve today's attempt before starting a request. Restarting after
        // a connection failure must not result in another background request.
        prefs.last = Some(stamp);
        prefs.failed = true;
        if let Err(error) = prefs.save(&self.path)
            && !manual
        {
            self.updates.prefs.automatic = false;
            self.updates.error = Some(format!(
                "无法保存检查时间，本次运行已关闭自动检查 · {error}"
            ));
            cx.notify();
            return;
        }
        self.updates.prefs = prefs;
        self.updates.error = None;
        self.updates.pending = true;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async { check() }).await;
            let _ = view.update(cx, |this, cx| {
                let updates = &mut this.updates;
                updates.pending = false;
                updates.prefs.failed = result.is_err();
                let status = match result {
                    Ok(candidates) => {
                        let include_prereleases = updates.prefs.include_prereleases;
                        updates.prefs.available = candidates.select(include_prereleases);
                        if let Some(tag) = &updates.prefs.available {
                            if manual && let Some(url) = release_url(tag, include_prereleases) {
                                cx.open_url(&url);
                                format!("发现 {tag}，已打开下载页")
                            } else {
                                format!("发现 {tag}，可在设置中查看下载页")
                            }
                        } else {
                            "未发现可用的 Windows 更新".into()
                        }
                    }
                    Err(e) => {
                        let message = format!("检查更新失败 · {e}");
                        updates.error = Some(message.clone());
                        message
                    }
                };
                if let Err(error) = updates.prefs.save(&this.path) {
                    updates.error = Some(format!("无法保存检查结果 · {error}"));
                }
                if manual {
                    if updates.prefs.failed {
                        this.notices.error(status);
                    } else {
                        this.notices.success(status);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn about(&self, cx: &Context<Self>) -> Div {
        let state = &self.updates;
        let prefs = &state.prefs;
        let links = [("项目主页", REPOSITORY), ("项目官网", WEBSITE)];
        // Let the description break at the comma on narrow windows.
        let description = row()
            .gap_0()
            .flex_wrap()
            .text_size(px(13.))
            .line_height(px(16.))
            .text_color(cx.theme().muted_foreground)
            .child("用遥控器操作 ChatGPT、Claude、Cursor 等应用，")
            .child("支持按键映射、鼠标和语音输入。");
        let project_links = row()
            .gap(px(16.))
            .children(links.into_iter().enumerate().map(|(i, (label, url))| {
                div()
                    .id(("project-link", i))
                    .cursor_pointer()
                    .text_color(cx.theme().ring)
                    .hover(|d| d.underline())
                    .child(label)
                    .on_click(move |_, _, cx| cx.open_url(url))
            }));
        let product = row()
            .gap(px(16.))
            .items_start()
            .min_w(px(0.))
            .flex_1()
            .child(
                row()
                    .size(px(72.))
                    .justify_center()
                    .flex_shrink_0()
                    .child(img(self.logo.clone()).size(px(66.))),
            )
            .child(
                column()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .line_height(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(product_name()),
                    )
                    .child(description)
                    .child(project_links),
            );
        let update = column()
            .w(px(300.))
            .line_height(px(16.))
            .gap(px(8.))
            .child(
                row()
                    .child(
                        caption("当前版本", cx)
                            .text_size(px(13.))
                            .line_height(px(16.)),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(installed()),
                    ),
            )
            .child(caption("Windows x64 · 开发预览", cx))
            .child(
                row()
                    .child(
                        Button::new("check-updates")
                            .small()
                            .h(px(20.))
                            .loading(state.pending)
                            .disabled(state.pending)
                            .sized_label("检查更新", CAPTION_SIZE)
                            .on_click(cx.listener(|this, _, _, cx| this.check_updates(true, cx))),
                    )
                    .child(
                        Button::new("history")
                            .small()
                            .h(px(20.))
                            .sized_label("版本历史", CAPTION_SIZE)
                            .on_click(|_, _, cx| cx.open_url(HISTORY)),
                    )
                    .child(div().flex_1())
                    .child(
                        Checkbox::new("include-prereleases")
                            .flex_shrink_0()
                            .w(px(95.))
                            .gap(px(5.))
                            .text_size(px(CAPTION_SIZE))
                            .label("包含预发布版")
                            .tooltip("检查更新时包含预发布版，可能存在尚未解决的问题")
                            .checked(prefs.include_prereleases)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.set_prereleases(*checked, cx)
                            })),
                    ),
            )
            .child(
                row()
                    .child(
                        Checkbox::new("auto-update")
                            .flex_shrink_0()
                            .w(px(95.))
                            .gap(px(5.))
                            .text_size(px(CAPTION_SIZE))
                            .label("自动检查更新")
                            .checked(prefs.automatic)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.set_automatic_updates(*checked, cx)
                            })),
                    )
                    .child(caption(state.last_check(), cx)),
            );
        let mut card = panel(cx).child(
            row()
                .gap(px(24.))
                .items_start()
                .child(product)
                .child(
                    div()
                        .w(px(1.))
                        .flex_shrink_0()
                        .self_stretch()
                        .bg(cx.theme().border),
                )
                .child(update),
        );
        if state.pending {
            return card;
        }
        if let Some(message) = &state.error {
            card = card.child(caption(message.clone(), cx));
        } else if prefs.failed {
            card = card.child(caption("上次检查未成功，请手动重试。", cx));
        }
        if let Some(tag) = &prefs.available
            && let Some(url) = release_url(tag, prefs.include_prereleases)
        {
            card = card.child(
                row()
                    .justify_between()
                    .child(format!("可用版本 {tag}"))
                    .child(
                        Button::new("download-preview")
                            .primary()
                            .body_label("打开下载页")
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    ),
            );
        }
        card
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polling_is_opt_in_throttled_and_never_concurrent() {
        let now = Instant::now();
        let mut updater = Updater {
            prefs: Preferences::default(),
            pending: false,
            next_poll: now,
            error: None,
        };
        assert!(!updater.should_poll(now));
        updater.prefs.automatic = true;
        assert!(updater.should_poll(now));
        assert!(!updater.should_poll(now + Duration::from_secs(59)));
        updater.pending = true;
        assert!(!updater.should_poll(now + Duration::from_secs(60)));
        updater.pending = false;
        assert!(updater.should_poll(now + Duration::from_secs(60)));
    }
}
