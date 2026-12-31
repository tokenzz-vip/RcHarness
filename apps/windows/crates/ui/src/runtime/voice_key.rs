use super::{Duration, Input, Instant};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    Hid,
    Ble,
    HidTap,
}

/// Hold mode pairs the first press with its matching release. Xiaomi host-mic
/// taps use a complete HID click. Google prefers BLE over the same HID click.
#[derive(Default)]
pub(super) struct VoiceKey {
    owner: Option<Source>,
    last_release: Option<(Source, Instant)>,
    last_g10_tap: Option<(Source, Instant)>,
    listening_via_ble: bool,
    hid_down: bool,
    hid_due: VecDeque<Instant>,
}

impl VoiceKey {
    // A tap can keep dictation active long after the physical release.
    pub(super) fn capture(&mut self, on: bool) {
        self.listening_via_ble = on && self.owner == Some(Source::Ble);
        if !on {
            self.cancel_hid();
        }
    }

    pub(super) fn depends_on_ble(&self) -> bool {
        self.owner == Some(Source::Ble) || self.listening_via_ble
    }

    pub(super) fn via_hid_tap(&self) -> bool {
        self.owner == Some(Source::HidTap)
    }

    pub(super) fn waiting_for_hid_release(&self) -> bool {
        self.hid_down
    }

    fn cancel_hid(&mut self) {
        self.hid_down = false;
        self.hid_due.clear();
    }

    pub(super) fn take_hid_tap(&mut self, now: Instant) -> bool {
        self.hid_due.pop_front_if(|due| *due <= now).is_some()
    }

    // G10 sends a short AC Search pulse even for a held key. Open on
    // the first edge, measuring duplicate windows from press to press.
    pub(super) fn accept_g10(
        &mut self,
        input: Input,
        source: Source,
        at: Instant,
        can_start: bool,
    ) -> bool {
        if input != Input::Down {
            if self.owner != Some(source) {
                return false;
            }
            self.owner = None;
            return true;
        }
        if !can_start || self.owner.is_some() || source == Source::HidTap {
            return false;
        }
        if let Some((previous, time)) = self.last_g10_tap {
            let window = if previous == source { 50 } else { 250 };
            if at.saturating_duration_since(time) < Duration::from_millis(window) {
                return false;
            }
        }
        self.owner = Some(source);
        self.last_g10_tap = Some((source, at));
        true
    }

    pub(super) fn g10_native_end(&mut self, at: Instant) {
        *self = Self {
            last_g10_tap: Some((Source::Ble, at)),
            ..Self::default()
        };
    }

    pub(super) fn accept(
        &mut self,
        input: Input,
        source: Source,
        at: Instant,
        can_start: bool,
        tap: bool,
    ) -> bool {
        let duplicate = self.last_release.is_some_and(|(last, when)| {
            let window = if tap { 250 } else { 150 };
            (last == Source::Ble) != (source == Source::Ble)
                && at.saturating_duration_since(when) < Duration::from_millis(window)
        });
        // A native START owns the stream until physical release. Let it
        // arrive before asking the remote to open a second stream via HID.
        if tap && source == Source::Hid && self.owner != Some(Source::Hid) {
            match input {
                Input::Down => self.hid_down = can_start && !duplicate,
                Input::Up if std::mem::take(&mut self.hid_down) => {
                    // Coalesce contact bounce, but keep distinct clicks if
                    // both releases were queued during a slow UI frame.
                    if self.hid_due.back().is_none_or(|due| *due <= at) {
                        self.hid_due.push_back(at + Duration::from_millis(50));
                    }
                }
                Input::Cancel => self.cancel_hid(),
                _ => {}
            }
            return false;
        }
        match input {
            Input::Down => {
                if source == Source::Ble {
                    self.cancel_hid();
                }
                if !can_start || self.owner.is_some() || duplicate {
                    return false;
                }
                self.owner = Some(source);
            }
            _ if self.owner != Some(source) => return false,
            _ => {
                self.owner = None;
                self.last_release = Some((source, at));
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Input::{Cancel, Down, Up};
    use Source::{Ble, Hid, HidTap};

    #[test]
    fn g10_opens_on_down_and_deduplicates_from_the_accepted_edge() {
        let origin = Instant::now();
        let at = |ms| origin + Duration::from_millis(ms);
        let mut key = VoiceKey::default();
        assert!(!key.accept_g10(Down, Hid, at(0), false));
        assert!(key.accept_g10(Down, Hid, at(0), true));
        assert!(!key.accept_g10(Down, Hid, at(30), true));
        assert!(!key.accept_g10(Up, Ble, at(32), true));
        assert!(key.accept_g10(Up, Hid, at(40), true));
        assert!(!key.accept_g10(Down, Hid, at(49), true));
        assert!(key.accept_g10(Down, Hid, at(50), true));
        assert!(key.accept_g10(Up, Hid, at(60), true));
        assert!(!key.accept_g10(Down, Ble, at(299), true));
        assert!(key.accept_g10(Down, Ble, at(300), true));
        key.g10_native_end(at(700));
        assert!(!key.accept_g10(Down, Hid, at(949), true));
        assert!(key.accept_g10(Down, Hid, at(950), true));
        assert!(!key.take_hid_tap(at(2000)));
    }

    #[test]
    fn dismissing_a_panel_with_hid_does_not_steal_the_next_voice_click() {
        for release in [Up, Cancel] {
            let mut key = VoiceKey::default();
            let start = Instant::now();
            assert!(key.accept(Down, Hid, start, true, false));
            // The panel closed on Down, so tap handling is back on by Up.
            assert!(key.accept(release, Hid, start, true, true));
            let next = start + Duration::from_millis(400);
            assert!(!key.take_hid_tap(next));
            assert!(key.accept(Down, Ble, next, true, true));
        }
    }

    #[test]
    fn xiaomi_host_taps_wait_for_release_and_pair_quick_clicks_without_ble() {
        use rcharness_core::{
            engine::{Effect, Engine, TapEdge},
            model::Settings,
        };
        for id in ["xiaomi-rc001", "xiaomi-rc003-ms"] {
            let mut settings = Settings {
                selected_remote: id.into(),
                ..Settings::default()
            };
            settings.current_mut().set_voice_toggle(true);
            settings.current_mut().set_voice_shortcut("Ctrl+Alt".into());
            let tap = settings.voice_tap_enabled();
            let mut engine = Engine::default();
            let mut key = VoiceKey::default();
            let origin = Instant::now();
            let at = |ms| origin + Duration::from_millis(ms);
            let mut effects = vec![];
            // Holding the key delays the tap. A second real click can arrive
            // while the IME's 120 ms Start pulse is still down.
            for (pressed, released) in [(0, 800), (870, 900)] {
                assert!(!key.accept(Down, Hid, at(pressed), true, tap));
                assert!(key.waiting_for_hid_release());
                assert!(!key.take_hid_tap(at(released)));
                assert!(!key.accept(Up, Hid, at(released), true, tap));
                assert!(!key.waiting_for_hid_release());
                assert!(!key.take_hid_tap(at(released + 49)));
                let due = released + 50;
                assert!(key.take_hid_tap(at(due)));
                for input in [Down, Up] {
                    assert!(key.accept(input, HidTap, at(due), true, tap));
                    for effect in engine.handle(&mut settings, due, "options", input) {
                        if let Effect::Voice(on) = effect {
                            assert!(key.via_hid_tap());
                            key.capture(on);
                        }
                        effects.push(effect);
                    }
                }
                assert!(!key.depends_on_ble());
            }
            effects.extend(engine.advance(&mut settings, 970));
            effects.extend(engine.advance(&mut settings, 1090));
            let pulse = |edge| Effect::VoiceTap("Ctrl+Alt".into(), edge);
            assert_eq!(
                effects,
                [
                    Effect::Voice(true),
                    pulse(TapEdge::Start),
                    Effect::Voice(false),
                    pulse(TapEdge::Release),
                    pulse(TapEdge::Stop),
                    pulse(TapEdge::Release),
                    Effect::VoiceStopped(None),
                ]
            );
            assert!(!key.take_hid_tap(at(2000)));
            assert!(!engine.voice_busy());
        }
    }

    #[test]
    fn a_slow_poll_keeps_two_distinct_hid_clicks() {
        let mut key = VoiceKey::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for base in [0, 200] {
            assert!(!key.accept(Down, Hid, at(base), true, true));
            assert!(!key.accept(Up, Hid, at(base + 40), true, true));
        }
        for _ in 0..2 {
            assert!(key.take_hid_tap(at(310)));
            assert!(key.accept(Down, HidTap, at(310), true, true));
            assert!(key.accept(Up, HidTap, at(310), true, true));
        }
        assert!(!key.take_hid_tap(at(310)));
    }

    #[test]
    fn native_and_hid_reports_for_both_clicks_toggle_only_once_in_either_order() {
        use rcharness_core::{
            engine::{Effect, Engine, TapEdge},
            model::Settings,
        };
        for (hid, ble, release) in [(0, 30, 150), (30, 0, 150), (0, 180, 150)] {
            let start = Instant::now();
            let mut key = VoiceKey::default();
            let mut settings = Settings {
                selected_remote: "google-g9n9n".into(),
                ..Settings::default()
            };
            settings.current_mut().remote_mic = true;
            let mut engine = Engine::default();
            let mut effects = vec![];
            for base in [0, 600] {
                let mut edges = [
                    (hid, Hid, Down),
                    (release, Hid, Up),
                    (ble, Ble, Down),
                    (ble, Ble, Up),
                ];
                edges.sort_by_key(|e| e.0);
                for (offset, source, input) in edges {
                    let ms = base + offset;
                    let accepted =
                        key.accept(input, source, start + Duration::from_millis(ms), true, true);
                    assert_eq!(accepted, source == Ble);
                    if accepted {
                        effects.extend(engine.handle(&mut settings, ms, "options", input));
                    }
                }
                assert!(!key.take_hid_tap(start + Duration::from_millis(base + 200)));
                effects.extend(engine.advance(&mut settings, base + 301));
                assert_eq!(engine.voice_active(), base == 0);
            }
            let Some(Effect::DrainVoice(id)) = effects.pop() else {
                panic!("expected a single audio drain");
            };
            let pulse = |edge| Effect::VoiceTap("Ctrl+Alt+V".into(), edge);
            assert_eq!(
                effects,
                [
                    Effect::Voice(true),
                    pulse(TapEdge::Start),
                    pulse(TapEdge::Release)
                ]
            );
            assert_eq!(engine.drained(id, 910), [pulse(TapEdge::Stop)]);
            assert_eq!(
                engine.advance(&mut settings, 1030),
                [pulse(TapEdge::Release), Effect::VoiceStopped(Some(id))]
            );
            assert!(!engine.voice_busy());
        }
    }

    #[test]
    fn hid_only_click_fires_once_50_ms_after_release_and_can_stop_a_later_stream() {
        let mut key = VoiceKey::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for base in [0, 500] {
            assert!(!key.accept(Down, Hid, at(base), true, true));
            assert!(!key.take_hid_tap(at(base + 100)));
            assert!(!key.accept(Up, Hid, at(base + 150), true, true));
            assert!(!key.take_hid_tap(at(base + 199)));
            assert!(key.take_hid_tap(at(base + 200)));
            assert!(key.accept(Down, HidTap, at(base + 200), true, true));
            assert!(key.via_hid_tap());
            key.capture(base == 0);
            assert!(key.accept(Up, HidTap, at(base + 200), true, true));
            assert!(!key.depends_on_ble());
            assert!(!key.take_hid_tap(at(base + 201)));
            assert!(!key.accept(Down, Ble, at(base + 449), true, true));
            assert!(!key.accept(Up, Ble, at(base + 449), true, true));
        }
        assert!(key.accept(Down, Ble, at(950), true, true));
    }

    #[test]
    fn cancelling_or_rejecting_a_tap_never_replays_it_after_recovery() {
        let now = Instant::now();
        for cause in ["unavailable", "cancel", "stopped"] {
            let mut key = VoiceKey::default();
            assert!(!key.accept(Down, Hid, now, cause != "unavailable", true));
            assert!(!key.accept(Up, Hid, now, true, true));
            match cause {
                "cancel" => assert!(!key.accept(Cancel, Hid, now, true, true)),
                "stopped" => key.capture(false),
                _ => {}
            }
            assert!(!key.take_hid_tap(now + Duration::from_secs(1)));
        }
    }

    #[test]
    fn long_hid_release_and_late_duplicate_do_not_hide_a_second_native_click() {
        let mut key = VoiceKey::default();
        let now = Instant::now();
        assert!(!key.accept(Down, Hid, now, true, true));
        for offset in [30, 130] {
            let at = now + Duration::from_millis(offset);
            assert!(key.accept(Down, Ble, at, true, true));
            assert!(key.accept(Up, Ble, at, true, true));
        }
        assert!(!key.accept(Up, Hid, now + Duration::from_millis(900), true, true));
        assert!(!key.take_hid_tap(now + Duration::from_secs(1)));
    }

    #[test]
    fn missing_capture_blocks_new_presses_but_not_releases() {
        let mut key = VoiceKey::default();
        let now = Instant::now();
        assert!(!key.accept(Input::Down, Hid, now, false, false));
        assert!(!key.accept(Input::Up, Hid, now, true, false));
        assert!(key.accept(Input::Down, Hid, now, true, false));
        assert!(key.accept(Input::Up, Hid, now, false, false));
        assert_eq!(key.owner, None);
    }

    #[test]
    fn ble_loss_cancels_dictation_even_after_the_tap_has_ended() {
        for source in [Hid, Ble] {
            let mut key = VoiceKey::default();
            let now = Instant::now();
            assert!(key.accept(Input::Down, source, now, true, false));
            key.capture(true);
            assert!(key.accept(Input::Up, source, now, true, false));
            assert_eq!(key.depends_on_ble(), source == Ble);
            key.capture(false);
            assert!(!key.depends_on_ble());
        }
    }

    #[test]
    fn duplicate_voice_edges_never_end_another_sources_press() {
        let mut key = VoiceKey::default();
        let now = Instant::now();
        assert!(key.accept(Input::Down, Ble, now, true, false));
        assert!(!key.accept(Input::Down, Hid, now, true, false));
        assert!(!key.accept(Input::Cancel, Hid, now, true, false));
        assert_eq!(key.owner, Some(Ble));
        assert!(key.accept(Input::Up, Ble, now, true, false));
        assert!(!key.accept(
            Input::Down,
            Hid,
            now + Duration::from_millis(149),
            true,
            false
        ));
        assert!(key.accept(
            Input::Down,
            Hid,
            now + Duration::from_millis(150),
            true,
            false
        ));
    }
}
