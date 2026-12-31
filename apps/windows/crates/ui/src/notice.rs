//! Dashboard banners have independent lifetimes, including repeated messages.
use super::*;
use gpui_kit::{assets::IconName as Symbol, component::Icon};
use rcharness_core::settings::LoadError;
use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Success,
    Information,
    Warning,
    Error,
}

impl Level {
    fn style(self, cx: &App) -> (&'static str, Symbol, gpui_kit::Hsla) {
        match self {
            Self::Success => (
                tr("操作完成", "Done"),
                Symbol::CircleCheck,
                rgb(0x35c759).into(),
            ),
            Self::Information => (tr("提示", "Info"), Symbol::Info, cx.theme().ring),
            Self::Warning => (
                tr("需要处理", "Action needed"),
                Symbol::TriangleAlert,
                dashboard::warning(cx),
            ),
            Self::Error => (
                tr("操作失败", "Failed"),
                Symbol::CircleAlert,
                dashboard::error_color(cx),
            ),
        }
    }
}

#[derive(PartialEq, Eq)]
enum Message {
    Text(String),
    Load(LoadError),
}

struct Notice {
    message: Message,
    in_english: bool,
    level: Level,
    source: Option<NoticeSource>,
    expires: Option<Instant>,
    expanded: bool,
    copied: bool,
}

impl Notice {
    fn text(&self, details: bool) -> String {
        let original = match &self.message {
            Message::Load(LoadError::Validation(text)) if self.in_english != english() => text,
            Message::Load(error) => return error.message(english()),
            Message::Text(text) if self.in_english == english() => return text.clone(),
            Message::Text(text) => text,
        };
        // Opaque errors can contain user text, paths or native diagnostics.
        // Keep the original intact for expansion and copying.
        if details {
            return original.clone();
        }
        match self.source {
            Some(NoticeSource::Import) => tr("无法导入配置", "Could not import settings"),
            Some(NoticeSource::Restore) => tr("无法恢复备份", "Could not restore the backup"),
            Some(NoticeSource::Export) => tr("无法导出配置", "Could not export settings"),
            Some(NoticeSource::MappingSave) => {
                tr("无法保存按键映射", "Could not save button mappings")
            }
            Some(NoticeSource::Receiver) => tr("请检查接收设备", "Check the receiver"),
            Some(NoticeSource::Voice) => tr("请检查语音连接", "Check the voice connection"),
            Some(NoticeSource::Update) => tr("检查更新失败", "Update check failed"),
            None => tr(
                "展开详情可查看原始提示",
                "Show more to read the original message.",
            ),
        }
        .to_owned()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum NoticeSource {
    Update,
    MappingSave,
    Import,
    Restore,
    Export,
    Receiver,
    Voice,
}

impl NoticeSource {
    fn recovery(self) -> Option<(&'static str, Page)> {
        match self {
            Self::Import | Self::Restore | Self::Export => Some((
                tr("打开配置导入与导出", "Open import & export"),
                Page::Settings,
            )),
            Self::Receiver | Self::Voice => Some((
                tr(
                    "检查接收设备与麦克风组件",
                    "Check the receiver and microphone",
                ),
                Page::Connection,
            )),
            Self::MappingSave | Self::Update => None,
        }
    }
}

#[derive(Default)]
pub(super) struct Notices(VecDeque<Notice>);

impl Notices {
    pub(super) fn needs_attention(&self) -> bool {
        self.0.front().is_some_and(|item| {
            matches!(item.level, Level::Warning | Level::Error)
                || item.source == Some(NoticeSource::Update)
        })
    }
    fn post(&mut self, level: Level, message: String, now: Instant) {
        self.insert(level, Message::Text(message), None, now);
    }
    pub(super) fn load_failed(&mut self, source: NoticeSource, error: LoadError) {
        self.insert(
            Level::Error,
            Message::Load(error),
            Some(source),
            Instant::now(),
        );
    }
    pub(super) fn fault(&mut self, source: NoticeSource, message: impl Into<String>) {
        let level = match source {
            NoticeSource::Receiver | NoticeSource::Voice => Level::Warning,
            _ => Level::Error,
        };
        self.insert(
            level,
            Message::Text(message.into()),
            Some(source),
            Instant::now(),
        );
    }
    pub(super) fn resolve(&mut self, source: NoticeSource) {
        self.0.retain(|item| item.source != Some(source));
    }
    fn insert(
        &mut self,
        level: Level,
        message: Message,
        source: Option<NoticeSource>,
        now: Instant,
    ) {
        let expires = match level {
            Level::Success => Some(now + Duration::from_secs(3)),
            Level::Information => Some(now + Duration::from_secs(5)),
            Level::Warning | Level::Error => None,
        };
        if let Some(source) = source {
            self.resolve(source);
        } else {
            self.0.retain(|item| {
                item.source.is_some() || item.message != message || item.level != level
            });
        }
        self.0.push_front(Notice {
            message,
            in_english: english(),
            level,
            source,
            expires,
            expanded: false,
            copied: false,
        });
    }

    pub(super) fn language_changed(&mut self) {
        self.0.retain(|item| item.expires.is_none());
        for item in &mut self.0 {
            item.copied = false;
            item.expanded = false;
        }
    }

    pub(super) fn success(&mut self, message: impl Into<String>) {
        self.post(Level::Success, message.into(), Instant::now());
    }
    pub(super) fn manual_update(&mut self, message: String, failed: bool) {
        self.insert(
            if failed { Level::Error } else { Level::Success },
            Message::Text(message),
            Some(NoticeSource::Update),
            Instant::now(),
        );
    }
    pub(super) fn info(&mut self, message: impl Into<String>) {
        self.post(Level::Information, message.into(), Instant::now());
    }
    pub(super) fn warn(&mut self, message: impl Into<String>) {
        self.post(Level::Warning, message.into(), Instant::now());
    }
    pub(super) fn error(&mut self, message: impl Into<String>) {
        self.post(Level::Error, message.into(), Instant::now());
    }
    pub(super) fn expire(&mut self, now: Instant) -> bool {
        let count = self.0.len();
        self.0
            .retain(|item| item.expires.is_none_or(|deadline| deadline > now));
        count != self.0.len()
    }

    fn next(&mut self) {
        if self.0.len() > 1 {
            self.0.rotate_left(1);
        }
    }
}

impl Dashboard {
    pub(super) fn notice(&self, cx: &Context<Self>) -> Option<Div> {
        let queue = &self.notices.0;
        let current = queue.front()?;
        let (title, icon, color) = current.level.style(cx);
        let heading = row()
            .text_color(color)
            .child(Icon::new(icon).size(px(16.)))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().flex_1())
            .when(queue.len() > 1, |d| {
                d.child(
                    Button::new("notice-next")
                        .link()
                        .xsmall()
                        .sized_label(
                            tr_format!("另有 {} 条提示", "{} more", queue.len() - 1),
                            CAPTION_SIZE,
                        )
                        .tooltip(tr(
                            "切换提示，未关闭的失败仍会保留",
                            "Next message. Errors remain until dismissed.",
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.notices.next();
                            cx.notify();
                        })),
                )
            })
            .child(
                Button::new("notice-dismiss")
                    .ghost()
                    .xsmall()
                    .icon(Symbol::X)
                    .tooltip(tr("关闭提示", "Dismiss"))
                    .accessibility_label(tr("关闭提示", "Dismiss"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.notices.0.pop_front();
                        cx.notify();
                    })),
            );
        let message = div()
            .id("notice-text")
            .w_full()
            .line_height(px(18.))
            .when(current.expanded, |d| d.h(px(180.)).overflow_y_scroll())
            .when(!current.expanded, |d| d.max_h(px(54.)).overflow_hidden())
            .child(current.text(current.expanded));
        let controls = row()
            .gap(px(12.))
            .child(
                Button::new("notice-expand")
                    .link()
                    .xsmall()
                    .body_label(if current.expanded {
                        tr("收起详情", "Show less")
                    } else {
                        tr("展开详情", "Show more")
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(item) = this.notices.0.front_mut() {
                            item.expanded = !item.expanded;
                            cx.notify();
                        }
                    })),
            )
            .child(
                Button::new("notice-copy")
                    .link()
                    .xsmall()
                    .body_label(if current.copied {
                        tr("已复制", "Copied")
                    } else {
                        tr("复制详情", "Copy details")
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(item) = this.notices.0.front_mut() {
                            cx.write_to_clipboard(ClipboardItem::new_string(item.text(true)));
                            item.copied = true;
                            cx.notify();
                        }
                    })),
            );
        // A recovery shortcut must never discard an editor or a pending dialog.
        let recovery = current
            .source
            .and_then(NoticeSource::recovery)
            .filter(|(_, target)| {
                self.page != *target
                    && self.guide.is_none()
                    && self.edit.is_none()
                    && self.pending.is_none()
                    && self.confirm_reset.is_none()
                    && !self.confirm_clear
                    && self.feedback.is_none()
                    && matches!(
                        self.page,
                        Page::Mapping | Page::Connection | Page::Settings | Page::Statistics
                    )
            });
        Some(
            column()
                .absolute()
                .occlude()
                .top(px(HEADER_HEIGHT - 1.))
                .right(px(PAGE_PADDING))
                .w(px(420.))
                .p(px(11.))
                .gap(px(8.))
                .rounded(px(10.))
                .bg(panel_bg(cx))
                .border_1()
                .border_color(color.opacity(0.3))
                .shadow_lg()
                .text_size(px(BODY_SIZE))
                .child(heading)
                .child(message)
                .child(controls)
                .when_some(recovery, |d, (title, target)| {
                    d.child(
                        row().child(
                            Button::new("notice-recover")
                                .small()
                                .body_label(title)
                                .on_click(
                                    cx.listener(move |this, _, w, cx| this.navigate(target, w, cx)),
                                ),
                        ),
                    )
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_update_result_appears_above_a_sheet_and_replaces_only_its_own_failure() {
        let mut queue = Notices::default();
        queue.fault(NoticeSource::Export, "export");
        queue.manual_update("network".into(), true);
        queue.manual_update("up to date".into(), false);
        assert_eq!(queue.0.len(), 2);
        assert!(queue.needs_attention());
        assert_eq!(queue.0[0].text(false), "up to date");
        assert!(queue.expire(Instant::now() + Duration::from_secs(4)));
        assert_eq!(queue.0[0].text(false), "export");
    }

    #[test]
    fn language_change_keeps_failures_and_original_diagnostics_for_recovery() {
        let mut queue = Notices::default();
        let original = "无法保存 · D:\\用户\\settings.json";
        queue.fault(NoticeSource::Export, original);
        queue.load_failed(NoticeSource::Restore, LoadError::InvalidJson("EOF".into()));
        // Simulate notices from the other language without changing the
        // process-wide language used by concurrent tests.
        for notice in &mut queue.0 {
            notice.in_english = !english();
            notice.copied = true;
            notice.expanded = true;
        }
        queue.info("old notification");
        queue.success("old confirmation");
        queue.language_changed();

        assert_eq!(queue.0.len(), 2);
        let restored = &queue.0[0];
        assert!(restored.source == Some(NoticeSource::Restore));
        assert!(!restored.copied && !restored.expanded);
        assert_eq!(
            restored.text(false),
            tr(
                "无法读取 Windows 配置：EOF",
                "Could not read Windows configuration · EOF"
            )
        );
        assert_eq!(restored.text(true), restored.text(false));
        queue.resolve(NoticeSource::Restore);
        let export = &queue.0[0];
        assert_eq!(
            export.text(false),
            tr("无法导出配置", "Could not export settings")
        );
        assert_eq!(export.text(true), original);
        assert!(export.source.and_then(NoticeSource::recovery).is_some());
    }

    #[test]
    fn a_successful_retry_clears_only_the_matching_failure() {
        let mut queue = Notices::default();
        queue.fault(NoticeSource::Export, "文件被占用");
        queue.fault(NoticeSource::MappingSave, "文件被占用");
        queue.fault(NoticeSource::MappingSave, "无法保存");
        assert_eq!(queue.0.len(), 2);
        assert_eq!(queue.0[0].text(false), "无法保存");
        queue.resolve(NoticeSource::MappingSave);
        assert_eq!(queue.0.len(), 1);
        assert_eq!(queue.0[0].text(false), "文件被占用");
    }
    #[test]
    fn duplicate_notice_renews_only_its_own_deadline_and_failures_stay_available() {
        let now = Instant::now();
        let mut notices = Notices::default();
        notices.post(Level::Error, "保存失败".into(), now);
        assert!(notices.needs_attention());
        notices.post(Level::Information, "提示".into(), now);
        assert!(!notices.needs_attention());
        notices.post(Level::Success, "已复制".into(), now);
        notices.post(
            Level::Success,
            "已复制".into(),
            now + Duration::from_secs(1),
        );
        assert_eq!(notices.0.len(), 3);
        assert!(!notices.expire(now + Duration::from_secs(3)));
        assert!(notices.expire(now + Duration::from_secs(4)));
        assert_eq!(notices.0[0].text(false), "提示");
        notices.next();
        assert_eq!(notices.0[0].text(false), "保存失败");
        notices.post(Level::Warning, "需要检查".into(), now);
        assert!(notices.expire(now + Duration::from_secs(5)));
        assert!(!notices.expire(now + Duration::from_secs(100)));
        assert_eq!(notices.0.len(), 2);
    }
}
