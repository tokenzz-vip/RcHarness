//! The UI supplies monotonic timestamps and sends the returned effects to a
//! desktop adapter. No timer, device, or foreground process is accessed here.
use crate::gestures::{Gesture, GestureRecognizer, Input, Output};
use crate::model::*;
pub use crate::switcher::{Navigation, Selection};
use std::collections::{BTreeSet, VecDeque};

/// The same toggle shortcut has opposite effects at the two boundaries.
/// Keep its pulses distinct from unrelated shortcuts with identical keys.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TapEdge {
    Start,
    Stop,
    Release,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Effect {
    Shortcut(String, bool),
    VoiceTap(String, TapEdge),
    Text(String),
    Move(i32, i32),
    Click(bool, bool), // right button, pressed
    Scroll(i32),
    Switcher {
        trigger: String,
        held: bool,
        at_ms: u64,
    },
    Overview,
    Voice(bool),
    DrainVoice(u64),
    /// The last shortcut release succeeded if the adapter reaches this
    /// marker. A start tap and an aborted drain must never finish the trial.
    VoiceStopped(Option<u64>),
    OpenApp(String),
    PhrasePad,
}

impl Effect {
    // The read-only overview leaves pending gestures and key releases live.
    fn captures_input(&self) -> bool {
        matches!(self, Self::Switcher { .. } | Self::PhrasePad)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseBinding {
    Move,
    Left,
    Right,
}

/// The shortcut overview and input dispatch must agree on which keys are
/// captured by mouse mode. Preserve access to a gesture that can exit it.
pub fn mouse_binding(settings: &Settings, key: &str, binding: &Binding) -> Option<MouseBinding> {
    let current = settings.current();
    let remote = settings.remote();
    // A global assignment owns both G10 reports. Once unbound, a mouse
    // click on Back and a mode switch on Home are independent inputs.
    if current.globals.contains_key(remote.physical_input(key))
        || binding.single == Action::MouseMode
        || binding.double == Action::MouseMode
        || binding.long == Action::MouseMode && remote.supports_software_hold(key)
    {
        return None;
    }
    if direction(key).is_some() {
        Some(MouseBinding::Move)
    } else if key == current.mouse_left {
        Some(MouseBinding::Left)
    } else if key == current.mouse_right {
        Some(MouseBinding::Right)
    } else {
        None
    }
}

struct Session {
    binding: Binding,
    profile_bound: bool,
    gestures: GestureRecognizer,
    repeat_at: Option<u64>,
}

impl Session {
    fn new(mut binding: Binding, software_hold: bool, profile_bound: bool) -> Self {
        let double = binding.double != Action::Disabled;
        if !software_hold {
            // G10 emits Home instead of holding Back, and switches the
            // backlight in firmware. Neither starts a long-press timer.
            binding.long = Action::Disabled;
        } else if double
            && binding.single == Action::RapidDelete
            && binding.long == Action::Disabled
        {
            binding.long = Action::RapidDelete;
        }
        let gestures = GestureRecognizer::new(double, binding.long != Action::Disabled);
        Self {
            binding,
            profile_bound,
            gestures,
            repeat_at: None,
        }
    }

    fn immediate(&self) -> bool {
        self.binding.double == Action::Disabled && self.binding.long == Action::Disabled
    }

    fn resolve(&mut self, output: Output, held: bool, now: u64) -> Action {
        let action = match output.gesture {
            Gesture::Single => &self.binding.single,
            Gesture::Double => &self.binding.double,
            Gesture::Long => &self.binding.long,
        };
        if held && output.pressed && *action == Action::RapidDelete {
            let delay = if self.immediate() { 350 } else { 60 };
            self.repeat_at = now.checked_add(delay);
        }
        action.clone()
    }
}

struct Voice {
    // The G10 can defer MIC_OPEN while the previous stream shuts down.
    // A pending request has neither latched the IME nor started the timer.
    started: Option<u64>,
    toggle: bool,
    remote_mic: bool,
    shortcut: String,
}

struct Drain {
    id: u64,
    deadline: u64,
    shortcut: String,
    toggle: bool,
}

const VOICE_TAP_MS: u64 = 120;

enum TapPhase {
    Start,
    // A stop arrived before the start shortcut was released.
    StopQueued(Option<u64>),
    Stop(Option<u64>),
}

struct VoiceTap {
    shortcut: String,
    release_at: u64,
    phase: TapPhase,
}

#[derive(Default)]
enum Foreground {
    // Standalone input replay has no desktop. The UI supplies the initial
    // snapshot before routing input, including an explicit unknown result.
    #[default]
    Untracked,
    Unknown,
    App(String),
}

struct AppLaunch {
    exe: String,
    timeout_ms: u64,
}

#[derive(Default)]
struct PendingMacro {
    steps: VecDeque<(u64, Action)>,
    profile_bound: bool,
    opening: Option<AppLaunch>,
}

impl PendingMacro {
    fn deadline(&self) -> Option<u64> {
        let &(at, _) = self.steps.front()?;
        Some(
            self.opening
                .as_ref()
                .map_or(at, |launch| at.max(launch.timeout_ms)),
        )
    }

    fn foreground_changed(&mut self, front: Option<&str>, now: u64) {
        if let Some(launch) = &self.opening {
            // Focus can temporarily disappear during a launch. Even a global
            // macro must confirm the requested app before sending it anything.
            let Some(name) = front else { return };
            if launch.exe.eq_ignore_ascii_case(name)
                && let Some(&(next, _)) = self.steps.front()
                && now <= next.max(launch.timeout_ms)
            {
                // Preserve intervals between follow-up steps after a slow launch.
                let lateness = now.saturating_sub(next);
                for (at, _) in &mut self.steps {
                    *at = at.saturating_add(lateness);
                }
                self.opening = None;
                return;
            }
        } else if !self.profile_bound {
            return;
        }
        *self = Self::default();
    }
}

#[derive(Default)]
pub struct Engine {
    day: u32,
    remote: String,
    foreground: Foreground,
    held: BTreeSet<String>,
    sessions: Map<Session>,
    voice: Option<Voice>,
    switcher: Option<crate::switcher::Switcher>,
    drain: Option<Drain>,
    voice_tap: Option<VoiceTap>,
    voice_id: u64,
    mouse: bool,
    moving: BTreeSet<String>,
    move_at: Option<u64>,
    pending: PendingMacro,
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

    pub fn voice_busy(&self) -> bool {
        self.voice_active() || self.drain.is_some() || self.voice_tap.is_some()
    }

    pub fn waiting_for_drain(&self, id: u64) -> bool {
        self.drain.as_ref().is_some_and(|d| d.id == id)
    }

    /// Called on process transitions, even between apps sharing a profile.
    /// Keep physical holds debounced until their actual break reports arrive.
    pub fn foreground_changed(&mut self, front: Option<&str>, now: u64) -> Vec<Effect> {
        self.foreground = match front {
            Some(exe) => Foreground::App(exe.to_owned()),
            None => Foreground::Unknown,
        };
        let mut out = Vec::new();
        self.sessions.retain(|_, session| {
            if session.profile_bound && session.immediate() {
                release(&session.binding.single, &mut out);
            }
            !session.profile_bound
        });
        self.pending.foreground_changed(front, now);
        out
    }

    /// A fresh snapshot can confirm a launch even when the target already
    /// owned focus. Do not cancel ongoing gestures or a launch still in transit.
    pub fn foreground_unchanged(&mut self, now: u64) {
        if let Some(launch) = &self.pending.opening
            && let Foreground::App(name) = &self.foreground
            && launch.exe.eq_ignore_ascii_case(name)
        {
            self.pending.foreground_changed(Some(name), now);
        }
    }

    pub fn app_switch_failed(&mut self, target: &str) {
        if let Some(launch) = &self.pending.opening
            && launch.exe.eq_ignore_ascii_case(target)
        {
            self.pending = PendingMacro::default();
        }
    }

    pub fn next_deadline_ms(&self) -> Option<u64> {
        self.sessions
            .values()
            .flat_map(|s| [s.gestures.next_deadline_ms(), s.repeat_at])
            .chain([self.switcher.as_ref().map(|s| s.deadline())])
            .chain([self.drain.as_ref().map(|drain| drain.deadline)])
            .chain([self.voice_tap.as_ref().map(|tap| tap.release_at)])
            .chain([self.move_at, self.pending.deadline()])
            .flatten()
            .min()
    }

    pub fn set_mouse_mode(
        &mut self,
        settings: &mut Settings,
        at_ms: u64,
        enabled: bool,
    ) -> Vec<Effect> {
        if !settings.mapping_enabled || self.remote != settings.selected_remote {
            let out = self.cancel(settings, at_ms);
            self.mouse = enabled && settings.mapping_enabled;
            return out;
        }

        // Switching pointer routing releases gestures and drag buttons only.
        // Keep the physical key debounced and let dictation and macros finish.
        let mut out = Vec::new();
        if self.mouse != enabled {
            self.release_gestures(&mut out);
            self.mouse = enabled;
        }
        out
    }

    fn release_gestures(&mut self, out: &mut Vec<Effect>) {
        for session in self.sessions.values().filter(|s| s.immediate()) {
            release(&session.binding.single, out);
        }
        self.sessions.clear();
        self.moving.clear();
        self.move_at = None;
    }

    /// Stop a drag on connection loss, rescan or sleep, but keep the chosen
    /// mode when the same remote comes back. Motion needs a fresh press.
    pub fn disconnect(&mut self, settings: &mut Settings, at_ms: u64) -> Vec<Effect> {
        let mouse =
            self.mouse && settings.mapping_enabled && self.remote == settings.selected_remote;
        let out = self.cancel(settings, at_ms);
        self.mouse = mouse;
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
        self.release_gestures(&mut out);
        *self = Self {
            day: self.day,
            remote: settings.selected_remote.clone(),
            foreground: std::mem::take(&mut self.foreground),
            voice_id: self.voice_id,
            ..Self::default()
        };
        out
    }

    /// Only the short key pulses are held. Dictation itself stays latched
    /// between them without altering the user's other keyboard input.
    fn advance_voice_tap(&mut self, now: u64, out: &mut Vec<Effect>) {
        let Some(tap) = self.voice_tap.take_if(|tap| tap.release_at <= now) else {
            return;
        };
        out.push(Effect::VoiceTap(tap.shortcut.clone(), TapEdge::Release));
        match tap.phase {
            TapPhase::Start => {}
            TapPhase::StopQueued(ack) => self.stop_tap(tap.shortcut, now, ack, out),
            TapPhase::Stop(ack) => out.push(Effect::VoiceStopped(ack)),
        }
    }

    fn stop_tap(&mut self, shortcut: String, now: u64, ack: Option<u64>, out: &mut Vec<Effect>) {
        if let Some(mut start) = self.voice_tap.take() {
            if start.release_at > now {
                start.phase = TapPhase::StopQueued(ack);
                self.voice_tap = Some(start);
                return;
            }
            out.push(Effect::VoiceTap(start.shortcut, TapEdge::Release));
        }
        out.push(Effect::VoiceTap(shortcut.clone(), TapEdge::Stop));
        let duration = if self.remote == G10_ID && ack.is_some() {
            50
        } else {
            VOICE_TAP_MS
        };
        self.voice_tap = Some(VoiceTap {
            shortcut,
            release_at: now.saturating_add(duration),
            phase: TapPhase::Stop(ack),
        });
    }

    // On teardown no timer can be relied on. Finish the current pulse,
    // then close a latched target exactly once, without a success marker.
    fn cancel_target(&mut self, shortcut: String, toggle: bool, out: &mut Vec<Effect>) {
        if toggle {
            if let Some(tap) = self.voice_tap.take() {
                out.push(Effect::VoiceTap(tap.shortcut, TapEdge::Release));
            }
            Self::cancel_tap(shortcut, out);
        } else {
            out.push(Effect::Shortcut(shortcut, false));
        }
    }

    fn cancel_tap(shortcut: String, out: &mut Vec<Effect>) {
        out.push(Effect::VoiceTap(shortcut.clone(), TapEdge::Stop));
        out.push(Effect::VoiceTap(shortcut, TapEdge::Release));
    }

    fn abort_drain(&mut self, out: &mut Vec<Effect>) {
        if let Some(drain) = self.drain.take() {
            out.push(Effect::Voice(false));
            self.cancel_target(drain.shortcut, drain.toggle, out);
        }
    }

    /// A late acknowledgement cannot release a newer shortcut.
    pub fn drained(&mut self, id: u64, now: u64) -> Vec<Effect> {
        let mut out = vec![];
        if let Some(drain) = self.drain.take_if(|drain| drain.id == id) {
            // A stalled event loop may deliver the ACK before the timer
            // callback even though the drain already expired.
            if now >= drain.deadline {
                out.push(Effect::Voice(false));
                self.cancel_target(drain.shortcut, drain.toggle, &mut out);
            } else if drain.toggle {
                self.stop_tap(drain.shortcut, now, Some(id), &mut out);
            } else {
                out.push(Effect::Shortcut(drain.shortcut, false));
                out.push(Effect::VoiceStopped(Some(id)));
            }
        }
        out
    }

    pub fn finish_voice(&mut self, settings: &mut Settings, now: u64) -> Vec<Effect> {
        let Some(voice) = self.voice.take() else {
            return vec![];
        };
        let Some(started) = voice.started else {
            return vec![Effect::Voice(false)];
        };
        settings.stats.voice(self.day, now.saturating_sub(started));
        if !voice.remote_mic {
            let mut out = vec![Effect::Voice(false)];
            if voice.toggle {
                self.stop_tap(voice.shortcut, now, None, &mut out);
            } else {
                out.push(Effect::Shortcut(voice.shortcut, false));
                out.push(Effect::VoiceStopped(None));
            }
            return out;
        }
        self.voice_id = self.voice_id.wrapping_add(1);
        self.drain = Some(Drain {
            id: self.voice_id,
            deadline: now.saturating_add(1200),
            shortcut: voice.shortcut,
            toggle: voice.toggle,
        });
        vec![Effect::DrainVoice(self.voice_id)]
    }

    fn cancel_voice(&mut self, settings: &mut Settings, now: u64, out: &mut Vec<Effect>) {
        self.abort_drain(out);
        if let Some(voice) = self.voice.take() {
            out.push(Effect::Voice(false));
            if let Some(started) = voice.started {
                settings.stats.voice(self.day, now.saturating_sub(started));
                self.cancel_target(voice.shortcut, voice.toggle, out);
            }
        } else if let Some(tap) = self.voice_tap.take() {
            out.push(Effect::VoiceTap(tap.shortcut.clone(), TapEdge::Release));
            if matches!(tap.phase, TapPhase::StopQueued(_)) {
                Self::cancel_tap(tap.shortcut, out);
            }
        }
    }

    /// Called once the adapter has validated the source and opened the
    /// selected receiver. The caller rejects stale session IDs.
    pub fn voice_opened(&mut self, now: u64) -> Option<Effect> {
        let voice = self.voice.as_mut()?;
        if voice.started.is_some() {
            return None;
        }
        voice.started = Some(now);
        let shortcut = voice.shortcut.clone();
        if voice.toggle {
            self.voice_tap = Some(VoiceTap {
                shortcut: shortcut.clone(),
                release_at: now.saturating_add(VOICE_TAP_MS),
                phase: TapPhase::Start,
            });
            Some(Effect::VoiceTap(shortcut, TapEdge::Start))
        } else {
            Some(Effect::Shortcut(shortcut, true))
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
            if self.voice_tap.is_some() || self.drain.as_ref().is_some_and(|drain| drain.toggle) {
                return;
            }
            self.abort_drain(out);
            let toggle = settings.voice_tap_enabled();
            self.voice = Some(Voice {
                started: None,
                remote_mic: current.remote_mic,
                toggle,
                shortcut: current.voice_shortcut_for(toggle).to_owned(),
            });
            out.push(Effect::Voice(true));
            if !current.remote_mic || !settings.remote().is_g10() {
                out.extend(self.voice_opened(now));
            }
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
        self.handle_with_native(settings, at_ms, key, input, |_| false)
    }

    /// A verified remote keyboard can also deliver its key directly to
    /// Windows. Decide once, alongside the binding, whether its single tap
    /// has already been sent. Delayed taps and cancellation share that choice.
    pub fn handle_with_native(
        &mut self,
        settings: &mut Settings,
        at_ms: u64,
        key: &str,
        input: Input,
        already_sent: impl FnOnce(&Action) -> bool,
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
            if out.last().is_some_and(Effect::captures_input) {
                return out;
            }
        }
        if let Some(switcher) = &mut self.switcher {
            if input == Input::Down && !switcher.is_held(key) {
                settings.stats.press(self.day, key);
            }
            if !switcher.handle(key, input, at_ms, &mut out) {
                self.held = self.switcher.take().unwrap().into_held();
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
            self.release_direction(key);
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
        } else if input == Input::Down || !self.release_direction(key) {
            if input == Input::Down && !self.sessions.contains_key(key) {
                let mut profile_bound = !settings
                    .current()
                    .globals
                    .contains_key(settings.remote().physical_input(key));
                if profile_bound && matches!(self.foreground, Foreground::Unknown) {
                    return out;
                }
                let mut binding = settings.effective_binding(key);
                if self.mouse
                    && let Some(button) = mouse_binding(settings, key, &binding)
                {
                    if button == MouseBinding::Move {
                        self.moving.insert(key.to_owned());
                        if self.move_at.is_none() {
                            self.update_motion(settings, at_ms, &mut out);
                        }
                        return out;
                    }
                    // An independent mouse drag can itself change the foreground.
                    profile_bound = false;
                    binding = Binding {
                        single: if button == MouseBinding::Left {
                            Action::LeftClick
                        } else {
                            Action::RightClick
                        },
                        ..Binding::default()
                    };
                }
                if already_sent(&binding.single) {
                    binding.single = Action::Disabled;
                }
                let software_hold = settings.remote().supports_software_hold(key);
                self.sessions.insert(
                    key.to_string(),
                    Session::new(binding, software_hold, profile_bound),
                );
            }
            if let Some(session) = self.sessions.get_mut(key) {
                let outputs = session.gestures.handle(at_ms, input);
                self.dispatch(settings, key, at_ms, outputs, &mut out);
            }
        }
        out
    }

    fn dispatch(
        &mut self,
        settings: &mut Settings,
        key: &str,
        now: u64,
        outputs: Vec<Output>,
        out: &mut Vec<Effect>,
    ) {
        let held = self.held.contains(key);
        for output in outputs {
            let Some(session) = self.sessions.get_mut(key) else {
                break;
            };
            let action = session.resolve(output, held, now);
            let profile_bound = session.profile_bound;
            if output.pressed {
                if matches!(
                    action,
                    Action::SwitchApp | Action::Switcher | Action::PhrasePad
                ) {
                    // Clear all timers *before* producing the panel effect. A
                    // stalled poll must not replay later actions into the panel.
                    let held_keys = std::mem::take(&mut self.held);
                    let mouse = self.mouse;
                    out.extend(self.cancel(settings, output.at_ms));
                    self.mouse = mouse;
                    match action {
                        Action::SwitchApp => {
                            self.switcher = Some(crate::switcher::Switcher::begin(
                                settings.remote(),
                                key,
                                held_keys,
                                output.at_ms,
                                out,
                            ));
                        }
                        Action::Switcher => out.push(Effect::Switcher {
                            trigger: key.into(),
                            held,
                            at_ms: output.at_ms,
                        }),
                        _ => out.push(Effect::PhrasePad),
                    }
                    return;
                }
                self.press(settings, output.at_ms, action, profile_bound, out);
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
                self.held = self.switcher.take().unwrap().into_held();
            }
            if self.drain.as_ref().is_some_and(|d| d.deadline == deadline) {
                self.abort_drain(&mut out);
            }
            if self
                .voice_tap
                .as_ref()
                .is_some_and(|tap| tap.release_at == deadline)
            {
                self.advance_voice_tap(now, &mut out);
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
                    self.dispatch(settings, &key, now, outputs, &mut out);
                }
            }
            if self.move_at == Some(deadline) {
                self.update_motion(settings, now, &mut out);
            }
            self.advance_macro(settings, deadline, now, &mut out);
        }
        out
    }

    fn release_direction(&mut self, key: &str) -> bool {
        let released = self.moving.remove(key);
        if self.moving.is_empty() {
            self.move_at = None;
        }
        released
    }

    fn update_motion(&mut self, settings: &Settings, now: u64, out: &mut Vec<Effect>) {
        let (dx, dy) = self
            .moving
            .iter()
            .filter_map(|key| direction(key))
            .fold((0, 0), |(x, y), (a, b)| (x + a, y + b));
        if dx != 0 || dy != 0 {
            let speed = settings.current().mouse_speed;
            let step = if dx != 0 && dy != 0 {
                (f64::from(speed) / std::f64::consts::SQRT_2).round() as i32
            } else {
                speed
            };
            out.push(Effect::Move(dx * step, dy * step));
        }
        // Opposing directions can cancel each other. Resume on the next
        // regular tick when one is released, without an extra movement.
        self.move_at = now.checked_add(16);
    }

    /// Tap an action from a palette or editor without fabricating a hardware event.
    pub fn run(&mut self, settings: &mut Settings, now: u64, action: Action) -> Vec<Effect> {
        let mut out = self.advance(settings, now);
        if settings.mapping_enabled
            && !self.switching()
            && !out.last().is_some_and(Effect::captures_input)
        {
            self.tap(settings, now, action, &mut out);
        }
        out
    }

    fn tap(&mut self, settings: &mut Settings, now: u64, action: Action, out: &mut Vec<Effect>) {
        self.press(settings, now, action.clone(), true, out);
        release(&action, out);
    }

    fn advance_macro(
        &mut self,
        settings: &mut Settings,
        deadline: u64,
        now: u64,
        out: &mut Vec<Effect>,
    ) {
        if self.pending.deadline() != Some(deadline) {
            return;
        }
        if self.pending.opening.is_some() {
            // The requested app never became the confirmed foreground.
            self.pending = PendingMacro::default();
            return;
        }
        while let Some((_, step)) = self.pending.steps.pop_front_if(|(at, _)| *at == deadline) {
            if let Action::OpenApp(exe) = &step
                && !self.pending.steps.is_empty()
            {
                // The adapter must accept the command and recheck focus before
                // any follow-up, even for a zero delay or the current app.
                self.pending.opening = Some(AppLaunch {
                    exe: exe.clone(),
                    timeout_ms: now.saturating_add(2_000),
                });
            }
            self.tap(settings, deadline, step, out);
            if self.pending.opening.is_some() {
                break;
            }
        }
    }

    fn press(
        &mut self,
        settings: &mut Settings,
        now: u64,
        action: Action,
        profile_bound: bool,
        out: &mut Vec<Effect>,
    ) {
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
                self.pending = PendingMacro {
                    steps: settings.macro_plan(&id, now).unwrap_or_default().into(),
                    profile_bound,
                    opening: None,
                };
                self.advance_macro(settings, now, now, out);
            }
            Action::OpenApp(exe) => out.push(Effect::OpenApp(exe)),
            // A running-app list needs a physical trigger for navigation.
            Action::Switcher => {}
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
