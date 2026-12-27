//! The public submission action only sends the fields shown in the sheet.
use super::*;
use gpui_kit::Focusable;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::{Disableable, checkbox::Checkbox, input::InputEvent};
use platform::feedback::{SubmissionError, service_host, submit};
use std::fmt::Write;

pub(super) const ISSUE_URL: &str = "https://github.com/tokenzz-vip/RcHarness/issues/new";
const ISSUES: &str = "https://github.com/tokenzz-vip/RcHarness/issues";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Submission {
    Ready,
    Sending,
    Failed(SubmissionError),
    Published(u64),
}

struct Draft {
    title: String,
    body: String,
    url: String,
    paste_body: bool,
}

// Encode UTF-8 bytes as a single query value, including literal '+' and '&'.
fn query_value(value: &str) -> String {
    let mut encoded = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(b));
        } else {
            write!(&mut encoded, "%{b:02X}").unwrap();
        }
    }
    encoded
}

impl Draft {
    fn new(title: &str, body: &str, diagnostics: Option<&str>) -> Result<Self, &'static str> {
        let (title, body) = (title.trim(), body.trim());
        if title.is_empty() || body.is_empty() {
            return Err("请填写标题和问题描述");
        }
        if title.len() > 240 || title.chars().any(char::is_control) {
            return Err("请将标题缩短至 240 字节以内，并移除换行");
        }
        let context = diagnostics.map_or_else(
            || format!("RcHarness {} · Windows", preferences::version()),
            str::to_owned,
        );
        let body = format!("{body}\n\n---\n{context}");
        if body.len() > 12_000 || body.contains('\0') {
            return Err("请缩短描述或取消附上诊断信息，正文最多 12,000 字节");
        }
        let mut url = format!("{ISSUE_URL}?title={}", query_value(title));
        let encoded = query_value(&body);
        let paste_body = url.len() + "&body=".len() + encoded.len() > 7_000;
        if !paste_body {
            url.push_str("&body=");
            url.push_str(&encoded);
        }
        Ok(Self {
            title: title.into(),
            body,
            url,
            paste_body,
        })
    }
}

pub(super) struct Feedback {
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    diagnostics: bool,
    message: Option<String>,
    submission: Submission,
}

impl Feedback {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Dashboard>) -> Self {
        let title = cx.new(|cx| InputState::new(w, cx).placeholder("简要概括问题或建议"));
        let body = cx.new(|cx| TextareaState::new(w, cx).rows(4));
        cx.subscribe(&title, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        cx.subscribe(&body, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        title.focus_handle(cx).focus(w, cx);
        Self {
            title,
            body,
            diagnostics: false,
            message: None,
            submission: Submission::Ready,
        }
    }

    pub(super) fn is_submitting(&self) -> bool {
        self.submission == Submission::Sending
    }

    fn confirm(this: &mut Dashboard, draft: &Draft, cx: &mut Context<Dashboard>) {
        let Some(form) = &mut this.feedback else {
            return;
        };
        if form.is_submitting() || matches!(form.submission, Submission::Published(_)) {
            return;
        }
        if service_host().is_none() {
            if draft.paste_body {
                cx.write_to_clipboard(ClipboardItem::new_string(draft.body.clone()));
            }
            cx.open_url(&draft.url);
            form.message = Some(
                if draft.paste_body {
                    "已复制正文，请在 GitHub 粘贴并手动发布"
                } else {
                    "请在 GitHub 核对并手动发布"
                }
                .into(),
            );
            cx.notify();
            return;
        }
        let (title, body) = (draft.title.clone(), draft.body.clone());
        let form_id = form.title.entity_id();
        form.submission = Submission::Sending;
        form.message = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { submit(&title, &body) })
                .await;
            let _ = view.update(cx, |this, cx| {
                let Some(form) = &mut this.feedback else {
                    return;
                };
                if form.title.entity_id() != form_id || !form.is_submitting() {
                    return;
                }
                form.submission = match result {
                    Ok(number) => Submission::Published(number),
                    Err(error) => Submission::Failed(error),
                };
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render(&self, dashboard: &Dashboard, cx: &Context<Dashboard>) -> Div {
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0).opacity(0.18))
            .child(
                div()
                    .id("feedback-form")
                    .w(px(540.))
                    .max_h(relative(0.95))
                    .overflow_y_scroll()
                    .rounded(px(16.))
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(panel_bg(cx))
                    .shadow_lg()
                    .p(px(PAGE_PADDING - 1.))
                    .child(self.form(dashboard, cx)),
            )
    }

    fn form(&self, dashboard: &Dashboard, cx: &Context<Dashboard>) -> Div {
        let page = column().gap(px(16.)).child(
            div()
                .text_size(px(18.))
                .line_height(px(22.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("提交反馈"),
        );
        if let Submission::Published(number) = self.submission {
            return page.child(format!("已创建 Issue #{number}")).child(
                row()
                    .justify_between()
                    .child(
                        Button::new("open-created-issue")
                            .body_label("查看 GitHub Issue")
                            .on_click(move |_, _, cx| cx.open_url(&format!("{ISSUES}/{number}"))),
                    )
                    .child(
                        Button::new("finish-feedback")
                            .primary()
                            .body_label("完成")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.feedback = None;
                                cx.notify()
                            })),
                    ),
            );
        }
        let diagnostics = self.diagnostics.then(|| {
            preferences::diagnostic(
                &dashboard.settings,
                &dashboard.runtime.input_status,
                &dashboard.runtime.voice_status,
                dashboard.runtime.battery,
            )
        });
        let title = self.title.read(cx).value();
        let body = self.body.read(cx).value();
        let draft = Draft::new(&title, &body, diagnostics.as_deref());
        let disabled = self.is_submitting();
        let submit = if service_host().is_some() {
            "提交到 GitHub"
        } else if draft.as_ref().is_ok_and(|d| d.paste_body) {
            "复制正文并前往 GitHub"
        } else {
            "前往 GitHub"
        };
        let warning = if let Some(host) = service_host() {
            format!("通过 {host} 提交的内容会公开显示在 GitHub Issues。")
        } else {
            "内容会在你到 GitHub 确认发布后公开。".into()
        };
        let error = match self.submission {
            Submission::Failed(SubmissionError::RateLimited) => Some("提交过于频繁，请稍后重试。"),
            Submission::Failed(SubmissionError::Unconfirmed) => {
                Some("未能确认提交结果，请先查看 GitHub Issues。")
            }
            _ if !title.trim().is_empty() && !body.trim().is_empty() => {
                draft.as_ref().err().copied()
            }
            _ => None,
        };
        let field = |label: &'static str| {
            column().gap(px(8.)).child(
                div()
                    .text_size(px(12.))
                    .line_height(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(label),
            )
        };
        let mut fields = column()
            .gap(px(12.))
            .child(
                field("标题").child(
                    Input::new(&self.title)
                        .small()
                        .h(px(24.))
                        .text_size(px(13.))
                        .aria_label("标题")
                        .disabled(disabled),
                ),
            )
            .child(
                field("描述")
                    .child(
                        Textarea::new(&self.body)
                            .aria_label("描述")
                            .h(px(110.))
                            .text_size(px(13.))
                            .disabled(disabled),
                    )
                    .child(caption("报告问题时，请尽量附上复现步骤。", cx)),
            )
            .child(caption(
                format!("RcHarness {} · Windows", preferences::version()),
                cx,
            ))
            .child(
                Checkbox::new("attach-diagnostics")
                    .checked(self.diagnostics)
                    .text_size(px(BODY_SIZE))
                    .label("附上诊断信息")
                    .disabled(disabled)
                    .on_change(cx.listener(|this, checked, _, cx| {
                        if let Some(form) = &mut this.feedback {
                            form.diagnostics = *checked;
                        }
                        cx.notify();
                    })),
            );
        if let Some(details) = diagnostics {
            fields = fields.child(
                div()
                    .p(px(12.))
                    .font_family("Consolas")
                    .bg(cx.theme().muted)
                    .rounded(px(6.))
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .child(details),
            );
        }
        page.child(fields)
            .child(caption(warning, cx))
            .when_some(error, |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e))
            })
            .when_some(self.message.clone(), |d, msg| d.child(caption(msg, cx)))
            .child(
                row()
                    .when(disabled, |d| d.child("正在提交"))
                    .when(
                        matches!(
                            self.submission,
                            Submission::Failed(SubmissionError::Unconfirmed)
                        ),
                        |d| {
                            d.child(
                                Button::new("issues")
                                    .small()
                                    .body_label("查看 GitHub Issues")
                                    .on_click(|_, _, cx| cx.open_url(ISSUES)),
                            )
                        },
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("cancel-feedback")
                            .small()
                            .disabled(disabled)
                            .body_label("取消")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.feedback = None;
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new("send-feedback")
                            .small()
                            .primary()
                            .body_label(submit)
                            .loading(disabled)
                            .disabled(disabled || draft.is_err())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Ok(data) = &draft {
                                    Self::confirm(this, data, cx)
                                }
                            })),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Draft, ISSUE_URL};

    #[test]
    fn draft_encodes_each_query_value_without_injecting_github_options() {
        let draft = Draft::new("中 +?", "a&labels=bug#1%\nxyz", None).unwrap();
        assert!(draft.url.starts_with(&format!(
            "{ISSUE_URL}?title=%E4%B8%AD%20%2B%3F&body=a%26labels%3Dbug%231%25%0Axyz"
        )));
        assert_eq!(draft.url.matches('&').count(), 1);
        assert!(!draft.paste_body);
        assert!(!draft.body.contains("电量"));
    }

    #[test]
    fn long_feedback_keeps_the_complete_preview_for_manual_paste() {
        let description = "中".repeat(900);
        let draft = Draft::new("issue", &description, Some("电量 70%")).unwrap();
        assert_eq!(draft.url, format!("{ISSUE_URL}?title=issue"));
        assert!(draft.paste_body);
        assert_eq!(draft.body, format!("{description}\n\n---\n电量 70%"));
    }

    #[test]
    fn validates_utf8_byte_limits_before_building_a_draft() {
        assert!(Draft::new(" ", "hello", None).is_err());
        assert!(Draft::new("x", "\n", None).is_err());
        assert!(Draft::new(&"中".repeat(81), "hello", None).is_err());
        assert!(Draft::new("x", &"中".repeat(4000), None).is_err());
    }
}
