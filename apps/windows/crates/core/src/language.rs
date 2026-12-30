//! Presentation only. Stored names, identifiers and input actions stay unchanged.
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppLanguage {
    #[default]
    System,
    Chinese,
    English,
}

impl AppLanguage {
    pub fn parse(value: &str) -> Self {
        match value {
            "zh-Hans" => Self::Chinese,
            "en" => Self::English,
            _ => Self::System,
        }
    }

    pub fn value(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Chinese => "zh-Hans",
            Self::English => "en",
        }
    }

    pub fn resolve(self, system: &str) -> Self {
        if self != Self::System {
            return self;
        }
        let language = system.split(['-', '_']).next().unwrap_or_default();
        if language.eq_ignore_ascii_case("zh") {
            Self::Chinese
        } else {
            Self::English
        }
    }

    pub fn apply(self, system: &str) {
        ENGLISH.store(self.resolve(system) == Self::English, Ordering::Relaxed);
    }
}

// One display language for the GPUI window, native menus and background errors.
// The dashboard sets it before initializing the platform adapters.
static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn tr<'a>(chinese: &'a str, english_text: &'a str) -> &'a str {
    if english() { english_text } else { chinese }
}

/// Keep both translations checked by format! and evaluate arguments only once.
#[macro_export]
macro_rules! tr_format {
    ($zh:literal, $en:literal $($args:tt)*) => {
        if $crate::language::english() {
            format!($en $($args)*)
        } else {
            format!($zh $($args)*)
        }
    };
}
