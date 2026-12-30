//! Gate the beginning of a G10 utterance until the selected receiver has
//! changed from idle to recording, or 350 ms have passed since the shortcut.
//! Every probe has its own reply channel and stays off the Bluetooth thread.
use super::{RecorderProbe, audio::Output};
use rcharness_core::language::tr;
use std::sync::mpsc::{Receiver, TryRecvError};

pub(super) struct Gate {
    probe: Option<RecorderProbe>,
    deadline: Option<u64>,
    pending: Option<Receiver<Option<bool>>>,
    idle: bool,
    next: u64,
    buffered: Vec<i16>,
}

impl Gate {
    pub(super) fn new(probe: Option<&RecorderProbe>) -> Self {
        Self {
            probe: probe.cloned(),
            deadline: None,
            pending: probe.and_then(RecorderProbe::request),
            idle: false,
            next: 0,
            buffered: vec![],
        }
    }

    pub(super) fn started(&mut self, now: u64) {
        self.deadline.get_or_insert(now + 350);
    }

    fn ready(&mut self, now: u64) -> bool {
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            return true;
        }
        if let Some(reply) = &self.pending {
            let value = match reply.try_recv() {
                Err(TryRecvError::Empty) => return false,
                Ok(value) => value,
                Err(_) => None,
            };
            self.pending = None;
            if self.idle {
                if value == Some(true) && self.deadline.is_some() {
                    return true;
                }
                self.next = now + 40;
            } else {
                self.idle = value == Some(false);
            }
        }
        if self.idle && self.deadline.is_some() && now >= self.next {
            self.pending = self.probe.as_ref().and_then(RecorderProbe::request);
        }
        false
    }

    pub(super) fn route(
        gate: &mut Option<Self>,
        output: &mut Output,
        pcm: Vec<i16>,
    ) -> Result<(), String> {
        if let Some(waiting) = gate {
            if waiting.buffered.len() + pcm.len() > 16_000 {
                return Err(tr(
                    "音频输出积压，请检查接收设备",
                    "Audio output backed up. Check the receiver.",
                )
                .into());
            }
            waiting.buffered.extend(pcm);
            return Ok(());
        }
        output.play(pcm)
    }

    pub(super) fn pump(
        gate: &mut Option<Self>,
        output: &mut Output,
        now: u64,
    ) -> Result<bool, String> {
        if let Some(waiting) = gate {
            if !waiting.ready(now) {
                return Ok(false);
            }
            output.play(std::mem::take(&mut waiting.buffered))?;
            *gate = None;
        }
        output.is_drained()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn sample(gate: &mut Gate, value: Option<bool>, now: u64) -> bool {
        let (tx, rx) = mpsc::channel();
        gate.pending = Some(rx);
        tx.send(value).unwrap();
        gate.ready(now)
    }

    #[test]
    fn g10_shortcut_releases_buffered_audio_on_a_new_exclusive_recording_only() {
        for baseline in [Some(false), Some(true), None] {
            let mut gate = Gate::new(None);
            gate.started(100);
            assert!(!sample(&mut gate, baseline, 101));
            if baseline == Some(false) {
                assert!(sample(&mut gate, Some(true), 140));
            } else {
                assert!(!gate.idle);
                assert!(!gate.ready(449));
                assert!(gate.ready(450));
            }
        }
    }

    #[test]
    fn g10_hanging_or_late_probe_does_not_block_playback_or_open_the_next_session() {
        let mut gate = Gate::new(None);
        let (tx, rx) = mpsc::channel();
        gate.pending = Some(rx);
        gate.started(0);
        gate.started(100);
        assert!(!gate.ready(349));
        assert!(gate.ready(350));
        drop(gate);
        assert!(tx.send(Some(true)).is_err());
        assert!(!Gate::new(None).ready(400));
    }
}
