//! Align a toggle hotkey with the actual WeType recording session. All
//! decisions are per utterance. A sample can suppress a pulse, never add one.
use super::{Duration, Effect, voice};
use rcharness_core::engine::TapEdge;
use std::sync::mpsc::{Receiver, TryRecvError};

const POLL_MS: u64 = 150;
const CLOSED_MS: u64 = 300;
const START_MS: u64 = 1_600;
// The engine still owns its 1200 ms drain deadline. For an unusually short
// tap, give a cold IME time to open before deciding whether to send Stop.
const EARLY_DRAIN_MS: u64 = 1_050;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Action {
    Closed,
    NoResponse,
    Drained(u64),
}

struct Session {
    started: u64,
    seen: bool,
    inactive: Option<u64>,
    finished: bool,
    drained: Option<u64>,
}

impl Session {
    fn new(now: u64, active: bool) -> Self {
        Self {
            started: now,
            seen: active,
            inactive: None,
            finished: false,
            drained: None,
        }
    }

    fn waiting(&self, now: u64) -> bool {
        !self.seen && !self.finished && now.saturating_sub(self.started) < EARLY_DRAIN_MS
    }

    fn observe(&mut self, now: u64, active: Option<bool>) -> Option<Action> {
        if self.finished {
            return None;
        }
        match active {
            Some(true) => {
                self.seen = true;
                self.inactive = None;
            }
            Some(false) => {
                let elapsed = now.saturating_sub(*self.inactive.get_or_insert(now));
                if elapsed >= CLOSED_MS
                    && (self.seen || now.saturating_sub(self.started) >= START_MS)
                {
                    self.finished = true;
                    return Some(if self.seen {
                        Action::Closed
                    } else {
                        Action::NoResponse
                    });
                }
            }
            None => self.inactive = None,
        }
        None
    }
}

#[derive(Default)]
pub(super) struct TapSync {
    probe: Option<voice::RecorderProbe>,
    session: Option<Session>,
    pending: Option<(u64, Receiver<Option<bool>>)>,
    next: u64,
    pressed: bool,
}

impl TapSync {
    pub(super) fn reset(&mut self) {
        self.session = None;
        self.pending = None;
        self.pressed = false;
    }

    pub(super) fn new(render: &str) -> Self {
        Self {
            probe: voice::RecorderProbe::new(render.to_owned()),
            ..Default::default()
        }
    }

    // Only the two physical boundaries need a fresh answer before dispatch.
    // The probe normally replies in a few ms. Never stall on a dead device.
    fn snapshot(&self) -> Option<bool> {
        self.probe
            .as_ref()?
            .request()?
            .recv_timeout(Duration::from_millis(40))
            .ok()?
    }

    pub(super) fn edge(&mut self, now: u64, keys: String, edge: TapEdge) -> Option<Effect> {
        let state = match edge {
            TapEdge::Start => self.snapshot(),
            TapEdge::Stop if self.session.as_ref().is_some_and(|s| !s.finished) => self.snapshot(),
            _ => None,
        };
        self.resolve(now, keys, edge, state)
    }

    fn resolve(
        &mut self,
        now: u64,
        keys: String,
        edge: TapEdge,
        state: Option<bool>,
    ) -> Option<Effect> {
        if edge == TapEdge::Release {
            // A suppressed Down must not release another action's modifiers.
            return std::mem::take(&mut self.pressed).then_some(Effect::Shortcut(keys, false));
        }
        self.pending = None;
        self.pressed = match edge {
            TapEdge::Start => {
                self.session = state.map(|active| Session::new(now, active));
                self.next = now.saturating_add(POLL_MS);
                state != Some(true)
            }
            TapEdge::Stop => {
                // If no verified WeType target was present at Start, preserve
                // the original paired hotkeys even if it appeared later.
                match self.session.take() {
                    Some(s) => !s.finished && state != Some(false),
                    None => true,
                }
            }
            TapEdge::Release => unreachable!(),
        };
        self.pressed.then_some(Effect::Shortcut(keys, true))
    }

    pub(super) fn defer_drain(&mut self, now: u64, id: u64) -> bool {
        if let Some(session) = &mut self.session
            && session.waiting(now)
        {
            session.drained = Some(id);
            return true;
        }
        false
    }

    pub(super) fn poll(&mut self, now: u64) -> Option<Action> {
        let session = self.session.as_mut()?;
        if session.finished {
            return None;
        }
        if let Some((requested, rx)) = &self.pending {
            let value = match rx.try_recv() {
                Ok(value) if now.saturating_sub(*requested) < POLL_MS => value,
                // Once the cold-start grace elapses, the Stop edge takes a
                // fresh snapshot. Do not wait another poll for this one.
                Err(TryRecvError::Empty)
                    if now.saturating_sub(*requested) < POLL_MS
                        && (session.drained.is_none() || session.waiting(now)) =>
                {
                    return None;
                }
                _ => None,
            };
            self.pending = None;
            if let Some(action) = session.observe(now, value) {
                return Some(
                    session
                        .drained
                        .take()
                        .map(Action::Drained)
                        .unwrap_or(action),
                );
            }
        }
        if !session.waiting(now)
            && let Some(id) = session.drained.take()
        {
            return Some(Action::Drained(id));
        }
        if now >= self.next {
            self.next = now.saturating_add(POLL_MS);
            self.pending = self.probe.as_ref()?.request().map(|rx| (now, rx));
            if self.pending.is_none() {
                session.inactive = None;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcharness_core::{engine::Engine, gestures::Input, model::Settings};
    use std::sync::mpsc;

    const KEYS: &str = "Ctrl+Alt";

    // Feed the actual engine's actions into a memory sink, never SendInput.
    fn collect(
        sync: &mut TapSync,
        now: u64,
        effects: Vec<Effect>,
        active: Option<bool>,
    ) -> Vec<bool> {
        effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::VoiceTap(keys, edge) => match sync.resolve(now, keys, edge, active) {
                    Some(Effect::Shortcut(keys, down)) => {
                        assert_eq!(keys, KEYS);
                        Some(down)
                    }
                    None => None,
                    other => panic!("{other:?}"),
                },
                Effect::Shortcut(..) => panic!("unmarked key reached the sink"),
                _ => None,
            })
            .collect()
    }

    fn start(active: Option<bool>) -> (Settings, Engine, TapSync, Vec<bool>) {
        let mut s = Settings {
            selected_remote: "google-g9n9n".into(),
            ..Settings::default()
        };
        let r = s.current_mut();
        r.remote_mic = true;
        r.voice_shortcut = KEYS.into();
        let mut engine = Engine::default();
        let mut sync = TapSync::default();
        let mut keys = collect(
            &mut sync,
            0,
            engine.handle(&mut s, 0, "options", Input::Down),
            active,
        );
        assert!(engine.handle(&mut s, 20, "options", Input::Up).is_empty());
        keys.extend(collect(&mut sync, 120, engine.advance(&mut s, 120), None));
        (s, engine, sync, keys)
    }

    fn sample(sync: &mut TapSync, now: u64, value: Option<bool>) -> Option<Action> {
        let (tx, rx) = mpsc::channel();
        tx.send(value).unwrap();
        sync.pending = Some((now, rx));
        sync.next = now + POLL_MS;
        sync.poll(now)
    }

    #[test]
    fn taps_only_toggle_an_observed_mismatch_and_always_balance_edges() {
        for (before, end, start_count, stop_count) in [
            (Some(true), Some(true), 0, 2),
            (Some(true), Some(false), 0, 0),
            (Some(false), Some(false), 2, 0),
            (Some(false), Some(true), 2, 2),
            (None, None, 2, 2),
            (None, Some(false), 2, 2),
        ] {
            let (mut s, mut engine, mut sync, keys) = start(before);
            assert_eq!(keys, [true, false][..start_count]);
            let stop = engine.handle(&mut s, 2000, "dpadLeft", Input::Down);
            let [Effect::DrainVoice(id)] = stop.as_slice() else {
                panic!()
            };
            assert!(engine.waiting_for_drain(*id));
            assert!(!engine.waiting_for_drain(id + 1));
            assert!(!sync.defer_drain(2200, *id));
            let mut stop = collect(&mut sync, 2200, engine.drained(*id, 2200), end);
            stop.extend(collect(&mut sync, 2320, engine.advance(&mut s, 2320), None));
            assert_eq!(stop, [true, false][..stop_count]);
            assert!(!engine.voice_busy() && !sync.pressed && sync.session.is_none());
        }
    }

    #[test]
    fn manual_close_stops_remote_once_and_never_reopens_ime_after_drain() {
        let (mut s, mut engine, mut sync, keys) = start(Some(false));
        assert_eq!(keys, [true, false]);
        for (t, state) in [
            (200, Some(true)),
            (400, Some(false)),
            (550, None),
            (700, Some(false)),
            (850, Some(true)),
            (1000, Some(false)),
            (1150, Some(false)),
        ] {
            assert_eq!(sample(&mut sync, t, state), None);
        }
        assert_eq!(sample(&mut sync, 1300, Some(false)), Some(Action::Closed));
        let stop = engine.finish_voice(&mut s, 1300);
        let [Effect::DrainVoice(id)] = stop.as_slice() else {
            panic!()
        };
        assert!(sync.poll(1350).is_none());
        // A new manual session during the tail belongs to the user.
        assert!(collect(&mut sync, 1500, engine.drained(*id, 1500), Some(true)).is_empty());
        assert!(collect(&mut sync, 1620, engine.advance(&mut s, 1620), None).is_empty());
        assert!(!engine.voice_busy());
    }

    #[test]
    fn early_stop_waits_for_cold_start_without_extra_taps() {
        let (mut s, mut engine, mut sync, _) = start(Some(false));
        let stop = engine.finish_voice(&mut s, 160);
        let [Effect::DrainVoice(id)] = stop.as_slice() else {
            panic!()
        };
        assert!(sync.defer_drain(280, *id));
        assert_eq!(sample(&mut sync, 400, Some(false)), None);
        assert_eq!(
            sample(&mut sync, 850, Some(true)),
            Some(Action::Drained(*id))
        );
        assert_eq!(
            collect(&mut sync, 850, engine.drained(*id, 850), Some(true)),
            [true]
        );
        assert_eq!(
            collect(&mut sync, 970, engine.advance(&mut s, 970), None),
            [false]
        );
        assert!(sync.poll(1700).is_none());
    }

    #[test]
    fn cold_start_grace_and_no_response_do_not_retrigger_an_idle_ime() {
        let (mut s, mut engine, mut sync, _) = start(Some(false));
        for t in (150..START_MS).step_by(150) {
            assert_eq!(sample(&mut sync, t, Some(false)), None);
        }
        assert_eq!(
            sample(&mut sync, 1650, Some(false)),
            Some(Action::NoResponse)
        );
        assert!(collect(&mut sync, 1650, engine.cancel(&mut s, 1650), None).is_empty());
        assert!(!sync.pressed);
    }

    #[test]
    fn pending_probe_cannot_consume_the_cold_start_drain_deadline() {
        let (mut settings, mut engine, mut sync, _) = start(Some(false));
        let stop = engine.finish_voice(&mut settings, 130);
        let [Effect::DrainVoice(id)] = stop.as_slice() else {
            panic!()
        };
        assert!(sync.defer_drain(140, *id));
        let (tx, rx) = mpsc::channel();
        sync.pending = Some((EARLY_DRAIN_MS - 1, rx));
        assert_eq!(sync.poll(EARLY_DRAIN_MS - 1), None);
        assert_eq!(sync.poll(EARLY_DRAIN_MS), Some(Action::Drained(*id)));
        assert!(tx.send(Some(true)).is_err());
        assert!(
            collect(
                &mut sync,
                EARLY_DRAIN_MS,
                engine.drained(*id, EARLY_DRAIN_MS),
                Some(false)
            )
            .is_empty()
        );
        assert!(
            collect(
                &mut sync,
                EARLY_DRAIN_MS + 120,
                engine.advance(&mut settings, EARLY_DRAIN_MS + 120),
                None
            )
            .is_empty()
        );
        assert!(!engine.voice_busy());
    }

    #[test]
    fn cancelled_drain_drops_pending_answers_and_fallback_has_a_deadline() {
        let (mut s, mut engine, mut sync, _) = start(Some(false));
        let stop = engine.finish_voice(&mut s, 200);
        let [Effect::DrainVoice(id)] = stop.as_slice() else {
            panic!()
        };
        assert!(sync.defer_drain(300, *id));
        assert_eq!(
            sample(&mut sync, EARLY_DRAIN_MS, Some(false)),
            Some(Action::Drained(*id))
        );
        let (tx, rx) = mpsc::channel();
        sync.pending = Some((1060, rx));
        assert!(collect(&mut sync, 1070, engine.cancel(&mut s, 1070), Some(false)).is_empty());
        assert!(tx.send(Some(true)).is_err());
        assert!(!engine.waiting_for_drain(*id));
        assert!(sync.poll(1400).is_none());
    }
}
