//! Both the Windows task switcher and RcHarness's running-app list give
//! temporary ownership of a hardware key to the switcher.
use crate::{engine::Effect, gestures::Input, model::Remote};
use std::collections::BTreeSet;

const REPEAT_DELAY: u64 = 350;
const REPEAT_INTERVAL: u64 = 120;
const IDLE_TIMEOUT: u64 = 2_000;

pub enum Selection {
    Stay,
    Previous,
    Next,
    Confirm,
    Cancel,
}

/// The original trigger (even OK, Back or a direction) always advances.
/// Only the trigger repeats. Releasing an unrelated key must not disarm it.
pub struct Navigation {
    trigger: String,
    shared_back: bool,
    held: BTreeSet<String>,
    deadline: u64,
    vertical: bool,
}

impl Navigation {
    pub fn new(trigger: String, held: bool, now: u64) -> Self {
        let mut keys = BTreeSet::new();
        if held {
            keys.insert(trigger.clone());
        }
        Self {
            trigger,
            shared_back: false,
            held: keys,
            deadline: now.saturating_add(if held { REPEAT_DELAY } else { IDLE_TIMEOUT }),
            vertical: true,
        }
    }

    pub fn for_remote(remote: &Remote, trigger: String, held: bool, now: u64) -> Self {
        let mut navigation = Self::new(trigger, held, now);
        navigation.shared_back =
            remote.is_g10() && remote.physical_input(&navigation.trigger) == "buttonB";
        navigation
    }

    fn is_trigger(&self, key: &str) -> bool {
        self.trigger == key || self.shared_back && matches!(key, "buttonB" | "home")
    }

    fn trigger_held(&self) -> bool {
        self.held.iter().any(|key| self.is_trigger(key))
    }

    pub fn trigger(&self) -> &str {
        &self.trigger
    }

    pub fn advance(&mut self, now: u64) -> Selection {
        if now < self.deadline {
            return Selection::Stay;
        }
        if !self.trigger_held() {
            return Selection::Confirm;
        }
        // Never play back every missed tick after a stalled UI thread.
        let Some(next) = now.checked_add(REPEAT_INTERVAL) else {
            return Selection::Cancel;
        };
        self.deadline = next;
        Selection::Next
    }

    pub fn handle(&mut self, key: &str, input: Input, now: u64) -> Selection {
        if input != Input::Down {
            if self.held.remove(key) && self.is_trigger(key) && !self.trigger_held() {
                self.deadline = now.saturating_add(IDLE_TIMEOUT);
            }
            return if input == Input::Cancel {
                Selection::Cancel
            } else {
                Selection::Stay
            };
        }
        if !self.held.insert(key.into()) {
            return Selection::Stay;
        }
        if self.is_trigger(key) {
            self.deadline = now.saturating_add(REPEAT_DELAY);
            return Selection::Next;
        }
        match key {
            "dpadLeft" | "dpadRight" | "dpadUp" | "dpadDown"
                if self.vertical || matches!(key, "dpadLeft" | "dpadRight") =>
            {
                if !self.trigger_held() {
                    self.deadline = now.saturating_add(IDLE_TIMEOUT);
                }
                if matches!(key, "dpadLeft" | "dpadUp") {
                    Selection::Previous
                } else {
                    Selection::Next
                }
            }
            "buttonA" => Selection::Confirm,
            "buttonB" | "home" | "menu" => Selection::Cancel,
            _ => Selection::Stay,
        }
    }
}

// Native Alt+Tab effects always use the same sender as other mappings.
pub(crate) struct Switcher(Navigation);

impl Switcher {
    pub fn begin(
        remote: &Remote,
        key: &str,
        held: BTreeSet<String>,
        now: u64,
        out: &mut Vec<Effect>,
    ) -> Self {
        out.push(Effect::Shortcut("Alt".into(), true));
        tap("Tab", out);
        let mut navigation = Navigation::for_remote(remote, key.into(), held.contains(key), now);
        navigation.held = held;
        navigation.vertical = false;
        Self(navigation)
    }

    pub fn deadline(&self) -> u64 {
        self.0.deadline
    }

    pub fn is_held(&self, key: &str) -> bool {
        self.0.held.contains(key)
    }

    pub fn into_held(self) -> BTreeSet<String> {
        self.0.held
    }

    pub fn end(cancel: bool, out: &mut Vec<Effect>) {
        if cancel {
            tap("Esc", out);
        }
        out.push(Effect::Shortcut("Alt".into(), false));
    }

    pub fn advance(&mut self, now: u64, out: &mut Vec<Effect>) -> bool {
        Self::apply(self.0.advance(now), out)
    }

    pub fn handle(&mut self, key: &str, input: Input, now: u64, out: &mut Vec<Effect>) -> bool {
        Self::apply(self.0.handle(key, input, now), out)
    }

    fn apply(selection: Selection, out: &mut Vec<Effect>) -> bool {
        match selection {
            Selection::Stay => {}
            Selection::Previous => tap("Shift+Tab", out),
            Selection::Next => tap("Tab", out),
            Selection::Confirm | Selection::Cancel => {
                Self::end(matches!(selection, Selection::Cancel), out);
                return false;
            }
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
