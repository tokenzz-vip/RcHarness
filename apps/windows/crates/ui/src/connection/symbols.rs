use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Symbol {
    Remote,
    Radio,
    Wave,
    Keyboard,
    Mouse,
    List,
    Hand,
    Microphone,
    Global,
    Check,
    Info,
    Shield,
    Plus,
    Remove,
    Unknown,
}

impl Symbol {
    pub(crate) fn icon(self, cx: &App) -> Icon {
        let outline = match self {
            Self::Check => {
                return Icon::new(IconName::CircleCheck)
                    .size(px(16.))
                    .text_color(cx.theme().muted_foreground);
            }
            Self::Microphone => {
                return Icon::new(IconName::Mic)
                    .size(px(16.))
                    .text_color(cx.theme().muted_foreground);
            }
            Self::Info => {
                return Icon::new(IconName::Info)
                    .size(px(16.))
                    .text_color(cx.theme().muted_foreground);
            }
            Self::Global => {
                return Icon::new(IconName::Globe)
                    .size(px(16.))
                    .text_color(cx.theme().muted_foreground);
            }
            Self::Keyboard => {
                r#"<rect x="2" y="5" width="20" height="14" rx="2"/><path d="M5 9h.1M8.5 9h.1M12 9h.1M15.5 9h.1M19 9h.1M5 12h.1M8.5 12h.1M12 12h.1M15.5 12h.1M19 12h.1M8 15.5h8"/>"#
            }
            Self::Wave => r#"<path d="M2 10v4M6 6v12M10 2v20M14 7v10M18 4v16M22 10v4"/>"#,
            Self::Radio => {
                r#"<path d="M12 13v9M6 5a9 9 0 0 0 0 13M18 5a9 9 0 0 1 0 13M9 8a5 5 0 0 0 0 7M15 8a5 5 0 0 1 0 7"/><circle cx="12" cy="11.5" r="1"/>"#
            }
            Self::Remote => {
                r#"<rect x="7" y="1" width="10" height="22" rx="3"/><circle cx="12" cy="7" r="3"/><path d="M10 13h.1M14 13h.1M10 17h.1M14 17h.1"/>"#
            }
            Self::Mouse => {
                r#"<rect x="5" y="1" width="14" height="22" rx="7"/><path d="M12 5v4"/>"#
            }
            Self::List => {
                r#"<path d="M10 6h12M10 12h12M10 18h12M2 5l2 2 3-4M2 11l2 2 3-4"/><circle cx="4" cy="18" r="2"/>"#
            }
            Self::Hand => {
                r#"<path d="M7 14V6a2 2 0 0 1 4 0v5l7 1a3 3 0 0 1 3 3l-2 7H9l-6-8a2 2 0 0 1 3-2l1 2M4 9a5 5 0 1 1 10-2"/>"#
            }
            Self::Shield => r#"<path d="M12 2l9 4v5c0 6-5 9-9 11-4-2-9-5-9-11V6zM8 12l3 3 5-6"/>"#,
            Self::Plus => r#"<path d="M12 4v16M4 12h16"/>"#,
            Self::Unknown => {
                r#"<circle cx="12" cy="12" r="10"/><path d="M9 9a3 3 0 1 1 4 3l-1 2M12 17h.1"/>"#
            }
            Self::Remove => r#"<path d="M3 6h18M8 6V3h8v3M5 6l1 15h12l1-15M10 10v7M14 10v7"/>"#,
        };
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">{outline}</svg>"#
        );
        Icon::default()
            .data(svg.as_bytes())
            .size(px(16.))
            .text_color(cx.theme().muted_foreground)
    }
}
