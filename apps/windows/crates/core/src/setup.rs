//! A saved step is a navigation hint. Only live input can satisfy the checks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    #[default]
    Welcome,
    Access,
    Remote,
    Audio,
    Shortcut,
    Trial,
    Finish,
}

impl Step {
    pub fn steps() -> &'static [Self] {
        use Step::*;
        &[Welcome, Access, Remote, Audio, Shortcut, Trial, Finish]
    }

    pub fn bookmark(self) -> &'static str {
        match self {
            Self::Welcome => "welcome",
            Self::Access => "access",
            _ => "remote",
        }
    }
}

#[derive(Default)]
pub struct Setup {
    pub step: Step,
    pub tested: std::collections::BTreeSet<&'static str>,
    pub configured: bool,
    pub confirmed: bool,
    /// The user requested remote audio before choosing the receiving endpoint.
    /// A connection check alone never authorizes playback or a trial.
    pub awaiting_receiver: bool,
    started: bool,
    audio: bool,
    ended: bool,
    drain: Option<u64>,
}

#[derive(Clone, Copy, Default)]
pub struct Readiness {
    pub listening: bool,
    pub connected: bool,
    pub needs_audio: bool,
    pub voice_ready: bool,
    pub output_ready: bool,
}

impl Setup {
    pub fn resume(bookmark: &str) -> Self {
        let step = match bookmark {
            "access" => Step::Access,
            "remote" => Step::Remote,
            _ => Step::Welcome,
        };
        Self {
            step,
            ..Self::default()
        }
    }

    pub fn go_back(&mut self, to: Step) {
        if to < self.step {
            self.step = to;
            self.reset_trial();
            if to <= Step::Remote {
                self.tested.clear();
            }
            if to <= Step::Shortcut {
                self.configured = false;
            }
        }
    }

    pub fn reset_trial(&mut self) {
        self.started = false;
        self.audio = false;
        self.ended = false;
        self.confirmed = false;
        self.drain = None;
    }

    pub fn input_lost(&mut self) {
        self.tested.clear();
        self.configured = false;
        self.reset_trial();
        self.step = self.step.min(Step::Remote);
    }

    pub fn observe_key(&mut self, key: &'static str, down: bool, live: Readiness) -> bool {
        if self.step == Step::Remote && key != "options" && down && live.connected && live.listening
        {
            self.tested.insert(key);
        }
        key == "options" && self.step == Step::Trial && self.configured && self.hardware_ready(live)
    }

    pub fn started(&mut self) {
        self.reset_trial();
        self.started = self.step == Step::Trial;
    }

    pub fn samples(&mut self) {
        if self.started {
            self.audio = true;
        }
    }

    pub fn draining(&mut self, id: u64) {
        self.drain = Some(id);
    }

    pub fn ended(&mut self, ack: Option<u64>, mic: bool) {
        if self.started && self.drain == ack && mic == ack.is_some() {
            self.ended = !mic || self.audio;
            self.started = false;
            self.drain = None;
        }
    }

    pub fn passed(&self) -> bool {
        self.ended
    }

    pub fn voice_started(&self) -> bool {
        self.started || self.ended
    }

    pub fn received_samples(&self) -> bool {
        self.audio
    }

    fn remote_ready(&self, live: Readiness) -> bool {
        live.listening
            && live.connected
            && !self.tested.is_empty()
            && (!live.needs_audio || live.voice_ready)
    }

    fn hardware_ready(&self, live: Readiness) -> bool {
        self.remote_ready(live)
            && !self.awaiting_receiver
            && (!live.needs_audio || live.output_ready)
    }

    pub fn can_continue(&self, live: Readiness) -> bool {
        match self.step {
            Step::Welcome => true,
            Step::Access => live.listening,
            Step::Remote => self.remote_ready(live),
            Step::Audio => self.hardware_ready(live),
            Step::Shortcut => self.hardware_ready(live) && self.configured,
            Step::Trial | Step::Finish => {
                self.hardware_ready(live) && self.configured && self.passed() && self.confirmed
            }
        }
    }

    /// Return true only on explicit confirmation of the final step.
    pub fn advance(&mut self, live: Readiness) -> bool {
        if !self.can_continue(live) {
            return false;
        }
        if let Some(&next) = Step::steps().iter().find(|&&s| s > self.step) {
            self.step = next;
            false
        } else {
            self.step == Step::Finish
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_check_requires_a_new_ordinary_key_after_loss_and_resume() {
        let live = Readiness {
            listening: true,
            connected: true,
            ..Default::default()
        };
        let mut s = Setup::default();
        assert_eq!(Step::steps().len(), 7);
        assert!(!s.advance(live));
        assert_eq!(s.step, Step::Access);
        assert!(!s.advance(live));
        assert_eq!(s.step, Step::Remote);
        assert!(!s.observe_key("options", true, live));
        assert!(!s.observe_key("buttonA", false, live));
        assert!(!s.can_continue(live));
        assert!(!s.observe_key("buttonA", true, live));
        assert!(!s.advance(live));
        assert_eq!(s.step, Step::Audio);
        assert!(!Setup::resume(s.step.bookmark()).can_continue(live));
        s.input_lost();
        assert_eq!(s.step, Step::Remote);
        assert!(!s.can_continue(live));
    }

    #[test]
    fn remote_check_tracks_unique_buttons_and_requires_the_selected_voice_path() {
        let mut live = Readiness {
            listening: true,
            connected: true,
            needs_audio: true,
            ..Default::default()
        };
        let mut setup = Setup::resume("remote");
        for key in ["options", "buttonA", "buttonA", "dpadUp"] {
            assert!(!setup.observe_key(key, true, live));
        }
        assert_eq!(setup.tested.len(), 2);
        assert!(!setup.can_continue(live));
        live.voice_ready = true;
        assert!(setup.can_continue(live));
        setup.advance(live);
        assert!(!setup.can_continue(live));
        setup.go_back(Step::Remote);
        assert!(setup.tested.is_empty());
        assert!(!setup.can_continue(live));
    }

    #[test]
    fn trial_requires_current_samples_matching_ack_and_confirmation() {
        for mic in [false, true] {
            let mut live = Readiness {
                listening: true,
                connected: true,
                needs_audio: mic,
                voice_ready: true,
                output_ready: true,
            };
            let mut s = Setup::resume("remote");
            s.observe_key("buttonB", true, live);
            s.advance(live);
            s.advance(live);
            assert_eq!(s.step, Step::Shortcut);
            assert!(!s.can_continue(live));
            s.configured = true;
            assert!(!s.observe_key("options", true, live));
            s.advance(live);
            assert!(s.observe_key("options", true, live));
            assert!(!s.observe_key("power", true, live));
            s.samples();
            s.started();
            if mic {
                s.draining(1);
                s.ended(Some(1), true);
                assert!(!s.passed());
                s.started();
                s.samples();
                s.draining(2);
                s.ended(Some(1), true);
                assert!(!s.passed());
            }
            s.ended(mic.then_some(2), mic);
            assert!(s.passed());
            assert!(!s.can_continue(live));
            s.confirmed = true;
            s.advance(live);
            assert_eq!(s.step, Step::Finish);
            assert!(s.can_continue(live));
            live.output_ready = false;
            assert_eq!(s.can_continue(live), !mic);
            s.go_back(Step::Trial);
            assert!(!s.passed());
            assert!(!s.confirmed);
        }
    }
}
