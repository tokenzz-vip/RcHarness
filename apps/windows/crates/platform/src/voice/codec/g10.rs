//! G10 firmware 0.0.1 uses reason 3 both for a native button press and
//! for the response to MIC_OPEN. A STOP carries no session identifier.
#[cfg(test)]
mod tests;
use super::{
    Capture, Decoder,
    Signal::{self, Button, End, Opened, Status, Write},
};

#[derive(Default)]
pub(super) struct State {
    pub(super) suppressed_until: u64,
    pub(super) deferred: bool,
    // A native press can end before the UI authorizes its buffered speech.
    ended_early: bool,
    received_frame: bool,
    enhancer: Enhancer,
}

impl State {
    pub(super) fn reset_stream(&mut self) {
        *self = Self {
            suppressed_until: self.suppressed_until,
            ..Self::default()
        };
    }
}

impl Capture {
    #[cfg(windows)]
    pub fn g10_ended_early(&self) -> bool {
        self.g10.as_ref().is_some_and(|state| state.ended_early)
    }

    pub fn g10() -> Self {
        Self {
            g10: Some(State::default()),
            audio: true,
            ..Self::default()
        }
    }

    pub(super) fn g10_open(&mut self, now: u64) -> Vec<Signal> {
        self.opened = Some(now);
        let state = self.g10.as_mut().unwrap();
        if state.ended_early {
            return vec![Opened, End];
        }
        if self.session.is_some() {
            // Keep the native stream and its predictor, including split frames.
            return vec![Opened];
        }
        // A STOP replying to an earlier CLOSE would cut off this new stream.
        if self.closing_until.is_some_and(|deadline| now < deadline) {
            state.deferred = true;
            return vec![];
        }
        self.g10_request(now)
    }

    fn g10_request(&mut self, now: u64) -> Vec<Signal> {
        let state = self.g10.as_mut().unwrap();
        state.reset_stream();
        state.suppressed_until = 0;
        self.closing_until = None;
        self.opened = Some(now);
        self.last_pcm = now;
        self.first_frame_due = Some(now + 1000);
        self.decoder = Decoder::default();
        // The transport dispatches signals in order and aborts on a failed
        // write. This also applies to opens resumed by STOP or by timeout.
        vec![Write([12, 0]), Opened]
    }

    pub(super) fn g10_finish(&mut self, now: u64) -> Option<[u8; 2]> {
        let state = self.g10.as_ref().unwrap();
        if state.deferred || state.ended_early {
            self.reset();
            return None;
        }
        self.opened?;
        self.closing_until = Some(now + 500);
        self.last_pcm = now;
        Some([13, self.session.unwrap_or(0)])
    }

    pub(super) fn g10_tail_quiet(&self, now: u64) -> bool {
        self.g10.as_ref().is_some_and(|state| state.received_frame)
            && self.decoder.pending.is_empty()
            && now.saturating_sub(self.last_pcm) >= 128
    }

    // End only the input side. Output already queued must play through
    // before the UI receives its matching Drained(id).
    fn g10_end(&mut self, now: u64, signals: &mut Vec<Signal>) {
        self.g10.as_mut().unwrap().suppressed_until = now + 1000;
        if self.early.is_some() {
            self.session = None;
            self.g10.as_mut().unwrap().ended_early = true;
            return;
        }
        if self.drain.is_none() && self.opened.is_some() {
            signals.push(End);
        }
        self.reset();
    }

    fn g10_start(&mut self, now: u64, reason: u8, id: u8) -> Vec<Signal> {
        let state = self.g10.as_ref().unwrap();
        let reject = || vec![Write([13, id])];
        if !self.ready()
            || !matches!(reason, 0 | 3)
            || now < state.suppressed_until
            || state.deferred
            || state.ended_early
        {
            return reject();
        }
        if let Some(previous) = self.session {
            if previous == id {
                return if self.drain.is_some() {
                    reject()
                } else {
                    vec![]
                };
            }
            if self.drain.is_some() && reason != 3 {
                return reject();
            }
            // A second native press replaced the first session. Its
            // headerless frames cannot be fed to the old decoder.
            self.last_native = Some(now);
            self.closing_until = Some(now + 500);
            let mut signals = reject();
            self.g10_end(now, &mut signals);
            return signals;
        }
        if self.drain.is_some() {
            return reject();
        }
        let mut signals = vec![];
        if self.opened.is_none() {
            if reason != 3 {
                return reject();
            }
            self.early = Some((now, Vec::new()));
            self.first_frame_due = Some(now + 1000);
            self.last_native = Some(now);
            // The UI may still be authorizing the preceding START_SEARCH.
            if self
                .last_search
                .is_none_or(|t| now.saturating_sub(t) >= 250)
            {
                signals.extend([Button(true), Button(false)]);
            }
        }
        self.session = Some(id);
        self.last_pcm = now;
        signals
    }

    pub(super) fn g10_control(
        &mut self,
        now: u64,
        data: &[u8],
    ) -> Result<Vec<Signal>, &'static str> {
        let mut signals = vec![];
        match data {
            [4, reason, 2, id, ..] => return Ok(self.g10_start(now, *reason, *id)),
            _ if !self.ready() => (),
            [4, ..] => return Err("遥控器返回了不支持的音频格式"),
            [8, ..]
                if self.drain.is_none()
                    && !self.g10.as_ref().unwrap().deferred
                    && self
                        .last_native
                        .is_none_or(|t| now.saturating_sub(t) >= 250)
                    && self.last_search.is_none_or(|t| now.saturating_sub(t) >= 50) =>
            {
                self.last_search = Some(now);
                signals.extend([Button(true), Button(false)]);
            }
            [0, ..] => {
                self.closing_until = None;
                if self.g10.as_ref().unwrap().deferred {
                    signals = self.g10_request(now);
                } else if self.session.is_some() || self.opened.is_some() {
                    self.g10_end(now, &mut signals);
                }
            }
            [10, ..] if self.session.is_some() => {
                if !self.decoder.sync(data) {
                    return Err("无效的语音同步帧");
                }
                self.g10.as_mut().unwrap().enhancer = Enhancer::default();
            }
            [12, ..] if self.opened.is_some() => {
                signals.push(Status("遥控器无法开启点按收音，请重新连接遥控器后重试"));
                self.g10_end(now, &mut signals);
            }
            _ => (),
        }
        Ok(signals)
    }

    pub(super) fn g10_pcm(&mut self, now: u64, data: &[u8], gain: u8) -> Vec<i16> {
        if data.is_empty() || self.session.is_none() {
            return vec![];
        }
        self.last_pcm = now;
        let mut pcm = self.decoder.append(data, self.frame, 0);
        let state = self.g10.as_mut().unwrap();
        if !pcm.is_empty() {
            state.received_frame = true;
            self.first_frame_due = None;
            state.enhancer.apply(&mut pcm, gain);
        }
        if let Some((_, early)) = &mut self.early {
            // Keep the beginning (bounded by the authorization deadline).
            early.extend(
                pcm.into_iter()
                    .take(16_000_usize.saturating_sub(early.len())),
            );
            return vec![];
        }
        pcm
    }

    pub(super) fn g10_poll(&mut self, now: u64) -> Vec<Signal> {
        if self.drain.is_some() {
            return vec![];
        }
        if let Some((started, _)) = &self.early {
            return if now.saturating_sub(*started) >= 1000 {
                self.close(now).into_iter().map(Write).collect()
            } else {
                vec![]
            };
        }
        let Some(started) = self.opened else {
            return vec![];
        };
        let state = self.g10.as_ref().unwrap();
        if state.ended_early {
            return vec![];
        }
        if state.deferred {
            return if self.closing_until.is_some_and(|deadline| now >= deadline) {
                self.g10_request(now)
            } else {
                vec![]
            };
        }
        let error = if self.first_frame_due.is_some_and(|t| now >= t) {
            "点按开麦后未收到音频，请重新连接遥控器后重试"
        } else if now.saturating_sub(self.last_pcm) >= 2000 {
            "遥控器语音数据超时，已结束收音，请重新点按语音键"
        } else if now.saturating_sub(started) >= 120_000 {
            "单次语音已达 120 秒，已结束收音，请重新点按语音键"
        } else {
            return vec![];
        };
        // A watchdog CLOSE has the same untagged STOP as a manual CLOSE.
        // Defer a new HID open until the reply or the existing 500 ms bound.
        self.closing_until = Some(now + 500);
        let mut signals = vec![Write([13, self.session.unwrap_or(0)]), Status(error)];
        self.g10_end(now, &mut signals);
        signals
    }
}

// Match RemoteVoiceEnhancer's 16 kHz high-pass, smoothing, noise gate
// and limiter. Preserve filter history across packets until a codec sync.
#[derive(Default)]
struct Enhancer {
    previous: f32,
    filtered: f32,
    smoothed: f32,
    envelope: f32,
}

impl Enhancer {
    fn apply(&mut self, pcm: &mut [i16], gain: u8) {
        let boost = 10f32.powf(gain.min(24) as f32 / 20.);
        let cutoff = 1. / (1. + std::f32::consts::TAU * 80. / 16_000.);
        let attack = (-1f32 / (16_000. * 0.005)).exp();
        let release = (-1f32 / (16_000. * 0.12)).exp();
        let floor = 10f32.powf(-12. / 20.);
        let threshold = 10f32.powf(-56. / 20.);
        for sample in pcm {
            let input = *sample as f32 / 32768.;
            self.filtered = cutoff * (self.filtered + input - self.previous);
            self.previous = input;
            self.smoothed = self.filtered * 0.75 + self.smoothed * 0.25;
            let amplitude = self.smoothed.abs();
            let coefficient = if amplitude > self.envelope {
                attack
            } else {
                release
            };
            self.envelope = coefficient * self.envelope + (1. - coefficient) * amplitude;
            let ratio = (self.envelope / threshold).min(1.);
            let value = self.smoothed * (floor + (1. - floor) * ratio * ratio) * boost;
            let limited = if value.abs() > 0.92 {
                value.signum() * (0.92 + (value.abs() - 0.92) * 0.18).min(0.999)
            } else {
                value
            };
            *sample = (limited * 32767.).round() as i16;
        }
    }
}
