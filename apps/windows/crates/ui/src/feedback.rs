//! A local draft. Only the confirmation button can pass the preview to GitHub.
use super::*;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use std::fmt::Write;

pub(super) const ISSUE_URL: &str = "https://github.com/tokenzz-vip/RcHarness/issues/new";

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
    preview: Option<Draft>,
}

impl Feedback {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Dashboard>) -> Self {
        Self {
            title: cx.new(|cx| InputState::new(w, cx).placeholder("简述问题或建议")),
            body: cx.new(|cx| TextareaState::new(w, cx).rows(6)),
            diagnostics: false,
            preview: None,
        }
    }

    pub(super) fn render(&self, cx: &Context<Dashboard>) -> Div {
        let heading = if self.preview.is_some() {
            "预览公开反馈"
        } else {
            "撰写反馈"
        };
        let cancel = Button::new("cancel-feedback")
            .label("取消")
            .on_click(cx.listener(|this, _, _, cx| {
                this.feedback = None;
                this.status = "已关闭反馈草稿".into();
                cx.notify();
            }));
        let page = column()
            .child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(heading),
                    )
                    .child(cancel),
            )
            .child(caption(
                "反馈会发布在公开的 GitHub Issues。请勿填写账号、密钥或私人信息。",
                cx,
            ));
        if let Some(draft) = &self.preview {
            let (hint, confirm) = if draft.paste_body {
                (
                    "正文较长，确认后会复制到剪贴板，仅发送标题给 GitHub。请在浏览器中粘贴正文并手动发布。",
                    "复制正文并前往 GitHub",
                )
            } else {
                (
                    "确认后，标题和正文将通过浏览器网址发送给 GitHub，可能保留在浏览历史中。仍需在 GitHub 手动发布。",
                    "确认并前往 GitHub",
                )
            };
            return page
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(draft.title.clone()),
                )
                .child(
                    div()
                        .id("feedback-content")
                        .max_h(px(300.))
                        .overflow_y_scroll()
                        .p_3()
                        .bg(cx.theme().muted)
                        .rounded_md()
                        .child(draft.body.clone()),
                )
                .child(caption(hint, cx))
                .child(
                    row()
                        .justify_end()
                        .child(Button::new("feedback-back").label("继续编辑").on_click(
                            cx.listener(|this, _, _, cx| {
                                if let Some(form) = &mut this.feedback {
                                    form.preview = None;
                                }
                                cx.notify();
                            }),
                        ))
                        .child(
                            Button::new("confirm-feedback")
                                .primary()
                                .label(confirm)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let Some(draft) =
                                        this.feedback.as_ref().and_then(|f| f.preview.as_ref())
                                    else {
                                        return;
                                    };
                                    if draft.paste_body {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            draft.body.clone(),
                                        ));
                                    }
                                    cx.open_url(&draft.url);
                                    this.status = if draft.paste_body {
                                        "已复制正文，请在 GitHub 粘贴并手动发布"
                                    } else {
                                        "请在 GitHub 核对并手动发布"
                                    }
                                    .into();
                                    cx.notify();
                                })),
                        ),
                );
        }
        page.child(caption("标题", cx))
            .child(Input::new(&self.title).aria_label("反馈标题"))
            .child(caption("问题描述 · 请说明复现步骤、预期和实际结果", cx))
            .child(Textarea::new(&self.body).aria_label("问题描述").h(px(155.)))
            .child(
                row()
                    .justify_between()
                    .child(
                        Button::new("attach-diagnostics")
                            .label(if self.diagnostics {
                                "取消附上诊断信息"
                            } else {
                                "附上诊断信息"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(form) = &mut this.feedback {
                                    form.diagnostics = !form.diagnostics;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("preview-feedback")
                            .primary()
                            .label("预览反馈")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let Some(form) = &mut this.feedback else {
                                    return;
                                };
                                let details = form.diagnostics.then(|| {
                                    preferences::diagnostic(
                                        &this.settings,
                                        &this.runtime.input_status,
                                        &this.runtime.voice_status,
                                        this.runtime.battery,
                                    )
                                });
                                match Draft::new(
                                    &form.title.read(cx).value(),
                                    &form.body.read(cx).value(),
                                    details.as_deref(),
                                ) {
                                    Ok(draft) => {
                                        form.preview = Some(draft);
                                        this.status = "请核对公开内容，尚未发送".into();
                                    }
                                    Err(e) => this.status = e.into(),
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(caption(
                "预览在本地生成。默认仅在描述末尾标注应用版本和 Windows 平台。",
                cx,
            ))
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
