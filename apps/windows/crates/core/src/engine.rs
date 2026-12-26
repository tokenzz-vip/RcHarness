//! The UI supplies monotonic timestamps and sends the returned effects to a
//! desktop adapter. No timer, device, or foreground process is accessed here.
use crate::gestures::{Gesture, GestureRecognizer, Input, Output};
use crate::model::*;
use std::collections::{BTreeSet, VecDeque};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Effect {
    Shortcut(String, bool),
    Text(String),
    Move(i32, i32),
    Click(bool, bool), // right button, pressed
    Scroll(i32),
    Switcher,
    Overview,
    Voice(bool),
    DrainVoice(u64),
    OpenApp(String),
    PhrasePad,
}

struct Session {
    binding: Binding,
    gestures: GestureRecognizer,
    repeat_at: Option<u64>,
}

impl Session {
    fn new(mut binding: Binding) -> Self {
        let double = binding.double != Action::Disabled;
        if double && binding.single == Action::RapidDelete && binding.long == Action::Disabled {
            binding.long = Action::RapidDelete;
        }
        let gestures = GestureRecognizer::new(double, binding.long != Action::Disabled);
        Self {
            binding,
            gestures,
            repeat_at: None,
        }
    }

    fn immediate(&self) -> bool {
        self.binding.double == Action::Disabled && self.binding.long == Action::Disabled
    }

    fn resolve(&mut self, output: Output, held: bool) -> Action {
        let action = match output.gesture {
            Gesture::Single => &self.binding.single,
            Gesture::Double => &self.binding.double,
            Gesture::Long => &self.binding.long,
        };
        if held && output.pressed && *action == Action::RapidDelete {
            let delay = if self.immediate() { 350 } else { 60 };
            self.repeat_at = output.at_ms.checked_add(delay);
        }
        action.clone()
    }
}

struct Voice {
    started: u64,
    toggle: bool,
    remote_mic: bool,
    shortcut: String,
}

struct Drain {
    id: u64,
    deadline: u64,
    shortcut: String,
}

#[derive(Default)]
pub struct Engine {
    day: u32,
    remote: String,
    held: BTreeSet<String>,
    sessions: Map<Session>,
    voice: Option<Voice>,
    switcher: Option<crate::switcher::Switcher>,
    drain: Option<Drain>,
    voice_id: u64,
    mouse: bool,
    moving: BTreeSet<String>,
    move_at: Option<u64>,
    pending: VecDeque<(u64, Action)>,
}

impl Engine {
    pub fn set_day(&mut self, day: u32) {
        self.day = day;
    }
    pub fn mouse_mode(&self) -> bool {
        self.mouse
    }
    pub fn switching(&self) -> bool {
        self.switcher.is_some()
    }
    pub fn voice_active(&self) -> bool {
        self.voice.is_some()
    }

    pub fn next_deadline_ms(&self) -> Option<u64> {
        self.sessions
            .values()
            .flat_map(|s| [s.gestures.next_deadline_ms(), s.repeat_at])
            .chain([self.switcher.as_ref().map(|s| s.deadline())])
            .chain([self.drain.as_ref().map(|drain| drain.deadline)])
            .chain([self.move_at, self.pending.front().map(|(at, _)| *at)])
            .flatten()
            .min()
    }

    pub fn set_mouse_mode(
        &mut self,
        settings: &mut Settings,
        at_ms: u64,
        enabled: bool,
    ) -> Vec<Effect> {
        // A held switch key can report more down events before its release.
        // Keep it debounced across the mode change after releasing its action.
        let held = std::mem::take(&mut self.held);
        let out = self.cancel(settings, at_ms);
        self.held = held;
        self.mouse = enabled && settings.mapping_enabled;
        out
    }

    /// Device loss, disabling mapping, or changing mode must release held
    /// actions without firing pending gestures or delayed macro steps.
    pub fn cancel(&mut self, settings: &mut Settings, at_ms: u64) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.switcher.take().is_some() {
            crate::switcher::Switcher::end(true, &mut out);
        }
        self.cancel_voice(settings, at_ms, &mut out);
        for session in self.sessions.values().filter(|s| s.immediate()) {
            release(&session.binding.single, &mut out);
        }
        *self = Self {
            day: self.day,
            remote: settings.selected_remote.clone(),
            voice_id: self.voice_id,
            ..Self::default()
        };
        out
    }

    fn abort_drain(&mut self, out: &mut Vec<Effect>) {
        if let Some(drain) = self.drain.take() {
            out.extend([
                Effect::Voice(false),
                Effect::Shortcut(drain.shortcut, false),
            ]);
        }
    }

    /// A late acknowledgement cannot release a newer shortcut.
    pub fn drained(&mut self, id: u64) -> Vec<Effect> {
        match self.drain.take_if(|drain| drain.id == id) {
            Some(drain) => vec![Effect::Shortcut(drain.shortcut, false)],
            None => vec![],
        }
    }

    pub fn finish_voice(&mut self, settings: &mut Settings, now: u64) -> Vec<Effect> {
        let Some(voice) = self.voice.take() else {
            return vec![];
        };
        settings
            .stats
            .voice(self.day, now.saturating_sub(voice.started));
        if !voice.remote_mic {
            return vec![
                Effect::Voice(false),
                Effect::Shortcut(voice.shortcut, false),
            ];
        }
        self.voice_id = self.voice_id.wrapping_add(1);
        self.drain = Some(Drain {
            id: self.voice_id,
            deadline: now.saturating_add(1200),
            shortcut: voice.shortcut,
        });
        vec![Effect::DrainVoice(self.voice_id)]
    }

    fn cancel_voice(&mut self, settings: &mut Settings, now: u64, out: &mut Vec<Effect>) {
        self.abort_drain(out);
        if let Some(voice) = self.voice.take() {
            settings
                .stats
                .voice(self.day, now.saturating_sub(voice.started));
            out.extend([
                Effect::Voice(false),
                Effect::Shortcut(voice.shortcut, false),
            ]);
        }
    }

    fn voice_event(
        &mut self,
        settings: &mut Settings,
        now: u64,
        input: Input,
        out: &mut Vec<Effect>,
    ) {
        let current = settings.current();
        if input == Input::Down && self.voice.is_none() {
            self.abort_drain(out);
            self.voice = Some(Voice {
                started: now,
                remote_mic: current.remote_mic,
                toggle: current.voice_toggle,
                shortcut: current.voice_shortcut.clone(),
            });
            out.extend([
                Effect::Voice(true),
                Effect::Shortcut(current.voice_shortcut.clone(), true),
            ]);
        } else if self.voice.as_ref().is_some_and(|v| !v.toggle) {
            out.extend(self.finish_voice(settings, now));
        }
    }

    pub fn handle(
        &mut self,
        settings: &mut Settings,
        at_ms: u64,
        key: &str,
        input: Input,
    ) -> Vec<Effect> {
        if !settings.mapping_enabled {
            return self.cancel(settings, at_ms);
        }
        let mut out = if settings.selected_remote != self.remote {
            self.cancel(settings, at_ms)
        } else {
            Vec::new()
        };
        if !settings.remote().supports(key) {
            return out;
        }
        // A deadline can start Alt+Tab on the very same report that
        // should select the next window. Resolve it before routing the key.
        if input != Input::Cancel {
            out.extend(self.advance(settings, at_ms));
        }
        if let Some(switcher) = &mut self.switcher {
            if !switcher.handle(key, input, at_ms, &mut out) {
                self.switcher = None;
            }
            return out;
        }
        if input == Input::Cancel {
            self.held.remove(key);
            if key == "options" {
                self.cancel_voice(settings, at_ms, &mut out);
            }
            if let Some(session) = self.sessions.remove(key)
                && session.immediate()
            {
                release(&session.binding.single, &mut out);
            }
            if self.moving.remove(key) {
                self.update_motion(settings, at_ms, &mut out);
            }
            return out;
        }

        if !settings.mapping_enabled {
            return out;
        }
        if input == Input::Down {
            if !self.held.insert(key.to_string()) {
                return out;
            }
            settings.stats.press(self.day, key);
            if self.voice.as_ref().is_some_and(|v| v.toggle) {
                out.extend(self.finish_voice(settings, at_ms));
                return out;
            }
        } else if !self.held.remove(key) {
            return out;
        }

        if key == "options" {
            self.voice_event(settings, at_ms, input, &mut out);
        } else if self.moving.remove(key) {
            self.update_motion(settings, at_ms, &mut out);
        } else {
            if input == Input::Down && !self.sessions.contains_key(key) {
                let mut binding = settings.effective_binding(key);
                let current = settings.current();
                // An existing switch gesture must be able to exit mouse mode.
                let switches_mode = binding.single == Action::MouseMode
                    || binding.double == Action::MouseMode
                    || binding.long == Action::MouseMode;
                if self.mouse && !current.globals.contains_key(key) && !switches_mode {
                    if direction(key).is_some() {
                        self.moving.insert(key.to_owned());
                        self.update_motion(settings, at_ms, &mut out);
                        return out;
                    }
                    if key == current.mouse_left || key == current.mouse_right {
                        binding = Binding {
                            single: if key == current.mouse_left {
                                Action::LeftClick
                            } else {
                                Action::RightClick
                            },
                            ..Binding::default()
                        };
                    }
                }
                self.sessions.insert(key.to_string(), Session::new(binding));
            }
            if let Some(session) = self.sessions.get_mut(key) {
                let outputs = session.gestures.handle(at_ms, input);
                self.dispatch(settings, key, outputs, &mut out);
            }
        }
        out
    }

    fn dispatch(
        &mut self,
        settings: &mut Settings,
        key: &str,
        outputs: Vec<Output>,
        out: &mut Vec<Effect>,
    ) {
        let held = self.held.contains(key);
        for output in outputs {
            let Some(session) = self.sessions.get_mut(key) else {
                break;
            };
            let action = session.resolve(output, held);
            if output.pressed {
                if action == Action::SwitchApp {
                    out.extend(self.cancel(settings, output.at_ms));
                    self.switcher = Some(crate::switcher::Switcher::begin(
                        key,
                        held,
                        output.at_ms,
                        out,
                    ));
                    return;
                }
                self.press(settings, output.at_ms, action, out);
            } else {
                release(&action, out);
            }
        }
        if !held
            && self
                .sessions
                .get(key)
                .is_some_and(|s| s.gestures.next_deadline_ms().is_none())
        {
            self.sessions.remove(key);
        }
    }

    pub fn advance(&mut self, settings: &mut Settings, now: u64) -> Vec<Effect> {
        if self.remote != settings.selected_remote || !settings.mapping_enabled {
            return self.cancel(settings, now);
        }
        let mut out = Vec::new();
        while let Some(deadline) = self.next_deadline_ms().filter(|t| *t <= now) {
            if let Some(switcher) = &mut self.switcher
                && !switcher.advance(now, &mut out)
            {
                self.switcher = None;
            }
            if self.drain.as_ref().is_some_and(|d| d.deadline == deadline) {
                self.abort_drain(&mut out);
            }
            let due: Vec<_> = self
                .sessions
                .iter()
                .filter(|(_, s)| {
                    s.gestures.next_deadline_ms() == Some(deadline) || s.repeat_at == Some(deadline)
                })
                .map(|(key, _)| key.clone())
                .collect();
            for key in due {
                if let Some(session) = self.sessions.get_mut(&key) {
                    // Coalesce missed repeats after a stall or sleep.
                    if session.repeat_at == Some(deadline) {
                        tap_keys("Backspace", &mut out);
                        session.repeat_at = now.checked_add(60);
                    }
                    let outputs = session.gestures.advance(deadline);
                    self.dispatch(settings, &key, outputs, &mut out);
                }
            }
            if self.move_at == Some(deadline) {
                self.update_motion(settings, now, &mut out);
            }
            while self.pending.front().is_some_and(|(at, _)| *at == deadline) {
                let (_, action) = self.pending.pop_front().unwrap();
                self.tap(settings, deadline, action, &mut out);
            }
        }
        out
    }

    fn update_motion(&mut self, settings: &Settings, now: u64, out: &mut Vec<Effect>) {
        let (dx, dy) = self
            .moving
            .iter()
            .filter_map(|key| direction(key))
            .fold((0, 0), |(x, y), (a, b)| (x + a, y + b));
        if dx == 0 && dy == 0 {
            self.move_at = None;
        } else {
            out.push(Effect::Move(
                dx * settings.current().mouse_speed,
                dy * settings.current().mouse_speed,
            ));
            self.move_at = now.checked_add(16);
        }
    }

    /// Tap an action from a palette or editor without fabricating a hardware event.
    pub fn run(&mut self, settings: &mut Settings, now: u64, action: Action) -> Vec<Effect> {
        let mut out = self.advance(settings, now);
        self.tap(settings, now, action, &mut out);
        out
    }

    fn tap(&mut self, settings: &mut Settings, now: u64, action: Action, out: &mut Vec<Effect>) {
        self.press(settings, now, action.clone(), out);
        release(&action, out);
    }

    fn press(&mut self, settings: &mut Settings, now: u64, action: Action, out: &mut Vec<Effect>) {
        match action {
            Action::Disabled => {}
            Action::Shortcut(keys) => out.push(Effect::Shortcut(keys, true)),
            Action::Text(text) => out.push(Effect::Text(text)),
            Action::Phrase(ref id) | Action::PhraseEnglish(ref id) => {
                if let Some(phrase) = settings.phrases.iter().find(|p| p.id == *id) {
                    let text = if matches!(action, Action::PhraseEnglish(_)) {
                        &phrase.english_text
                    } else {
                        &phrase.text
                    };
                    if !text.is_empty() {
                        out.push(Effect::Text(text.clone()));
                    }
                }
            }
            Action::Macro(id) => {
                if let Ok(plan) = settings.macro_plan(&id, now) {
                    self.pending = plan.into();
                    while self.pending.front().is_some_and(|(at, _)| *at == now) {
                        let (_, step) = self.pending.pop_front().unwrap();
                        self.tap(settings, now, step, out);
                    }
                }
            }
            Action::OpenApp(exe) => out.push(Effect::OpenApp(exe)),
            Action::Switcher => out.push(Effect::Switcher),
            Action::Overview => out.push(Effect::Overview),
            Action::PhrasePad => out.push(Effect::PhrasePad),
            Action::SwitchApp => tap_keys("Alt+Tab", out),
            Action::ShowDesktop => tap_keys("Win+D", out),
            Action::TaskView => tap_keys("Win+Tab", out),
            Action::VolumeUp => tap_keys("VolumeUp", out),
            Action::VolumeDown => tap_keys("VolumeDown", out),
            Action::Mute => tap_keys("Mute", out),
            Action::PlayPause => tap_keys("PlayPause", out),
            Action::RapidDelete => tap_keys("Backspace", out),
            Action::MouseMode => out.extend(self.set_mouse_mode(settings, now, !self.mouse)),
            Action::LeftClick => out.push(Effect::Click(false, true)),
            Action::RightClick => out.push(Effect::Click(true, true)),
            Action::ScrollUp => out.push(Effect::Scroll(1)),
            Action::ScrollDown => out.push(Effect::Scroll(-1)),
            Action::StopMapping => {
                settings.mapping_enabled = false;
                out.extend(self.cancel(settings, now));
            }
        }
    }
}

fn release(action: &Action, out: &mut Vec<Effect>) {
    match action {
        Action::Shortcut(keys) => out.push(Effect::Shortcut(keys.clone(), false)),
        Action::LeftClick => out.push(Effect::Click(false, false)),
        Action::RightClick => out.push(Effect::Click(true, false)),
        _ => {}
    }
}

fn tap_keys(keys: &str, out: &mut Vec<Effect>) {
    out.extend([
        Effect::Shortcut(keys.into(), true),
        Effect::Shortcut(keys.into(), false),
    ]);
}

fn direction(key: &str) -> Option<(i32, i32)> {
    match key {
        "dpadUp" => Some((0, -1)),
        "dpadDown" => Some((0, 1)),
        "dpadLeft" => Some((-1, 0)),
        "dpadRight" => Some((1, 0)),
        _ => None,
    }
}
