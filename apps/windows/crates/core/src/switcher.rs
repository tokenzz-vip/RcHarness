//! Timed Windows application switching. All key effects go through the
//! same sender as mappings, so a cancellation cannot leave Alt pressed.
use crate::{engine::Effect, gestures::Input};

pub(crate) struct Switcher {
    trigger: String,
    repeating: Option<(String, u64)>,
    idle_until: u64,
}
impl Switcher {
    pub fn begin(key: &str, held: bool, now: u64, out: &mut Vec<Effect>) -> Self {
        out.push(Effect::Shortcut("Alt".into(), true));
        tap("Tab", out);
        Self {
            trigger: key.into(),
            repeating: held.then(|| (key.into(), now.saturating_add(350))),
            idle_until: now.saturating_add(2000),
        }
    }
    pub fn deadline(&self) -> u64 {
        self.repeating
            .as_ref()
            .map_or(self.idle_until, |(_, due)| *due)
    }
    pub fn end(cancel: bool, out: &mut Vec<Effect>) {
        if cancel {
            tap("Esc", out);
        }
        out.push(Effect::Shortcut("Alt".into(), false));
    }
    pub fn advance(&mut self, now: u64, out: &mut Vec<Effect>) -> bool {
        if now < self.deadline() {
            return true;
        }
        let Some((key, at)) = &mut self.repeating else {
            Self::end(false, out);
            return false;
        };
        tap(
            if key == "dpadLeft" && *key != self.trigger {
                "Shift+Tab"
            } else {
                "Tab"
            },
            out,
        );
        if let Some(next) = now.checked_add(120) {
            *at = next;
            true
        } else {
            Self::end(true, out);
            false
        }
    }
    pub fn handle(&mut self, key: &str, input: Input, now: u64, out: &mut Vec<Effect>) -> bool {
        if input == Input::Cancel {
            Self::end(true, out);
            return false;
        }
        if input == Input::Up {
            if self.repeating.as_ref().is_some_and(|(k, _)| k == key) {
                self.repeating = None;
                self.idle_until = now.saturating_add(2000);
            }
            return true;
        }
        if key == self.trigger || matches!(key, "dpadRight" | "dpadLeft") {
            if !self.repeating.as_ref().is_some_and(|(k, _)| k == key) {
                tap(
                    if key == "dpadLeft" && key != self.trigger {
                        "Shift+Tab"
                    } else {
                        "Tab"
                    },
                    out,
                );
                self.repeating = Some((key.into(), now.saturating_add(350)));
            }
        } else if matches!(key, "buttonA" | "buttonB" | "home" | "menu") {
            Self::end(key != "buttonA", out);
            return false;
        }
        true
    }
}

fn tap(key: &str, out: &mut Vec<Effect>) {
    out.extend([
        Effect::Shortcut(key.into(), true),
        Effect::Shortcut(key.into(), false),
    ]);
}
