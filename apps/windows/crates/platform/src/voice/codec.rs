//! ATVV v1, 16 kHz mono IMA ADPCM. Predictor state spans BLE packets.
mod g10;

const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

pub fn frame_size(data: &[u8]) -> Option<usize> {
    let [11, 1, 0, flags, mode, hi, lo, ..] = *data else {
        return None;
    };
    let codec = if flags == 0 && data.len() >= 9 {
        mode
    } else {
        flags
    };
    let bytes = u16::from_be_bytes([hi, lo]) as usize;
    (codec & 2 != 0 && (1..=512).contains(&bytes)).then_some(bytes)
}

#[derive(Default)]
pub struct Decoder {
    sample: i32,
    index: i32,
    pending: Vec<u8>,
}
impl Decoder {
    pub fn sync(&mut self, control: &[u8]) -> bool {
        let [10, _, _, _, hi, lo, index @ 0..=88, ..] = *control else {
            return false;
        };
        self.pending.clear();
        self.sample = i16::from_be_bytes([hi, lo]) as i32;
        self.index = index as i32;
        true
    }
    pub fn append(&mut self, data: &[u8], frame: usize, gain_db: u8) -> Vec<i16> {
        if frame == 0 {
            return vec![];
        }
        self.pending.extend_from_slice(data);
        let ready = self.pending.len() / frame * frame;
        let gain = 10f32.powf(gain_db.min(24) as f32 / 20.);
        let mut pcm = Vec::with_capacity(ready * 2);
        for byte in self.pending.drain(..ready) {
            for code in [byte >> 4, byte & 15] {
                let step = STEPS[self.index as usize];
                let mut delta = step / 8;
                for bit in 0..3 {
                    if code & (1 << bit) != 0 {
                        delta += step >> (2 - bit);
                    }
                }
                self.sample =
                    (self.sample + if code & 8 != 0 { -delta } else { delta }).clamp(-32768, 32767);
                self.index =
                    (self.index + [-1, -1, -1, -1, 2, 4, 6, 8][(code & 7) as usize]).clamp(0, 88);
                pcm.push((self.sample as f32 * gain).round() as i16);
            }
        }
        pcm
    }
}
// Keep the physical HTT press separate from the host's on-request stream.
// The UI must authorize capture before PCM is forwarded or MIC_OPEN is sent.
#[derive(Debug, PartialEq, Eq)]
pub enum Signal {
    Button(bool),
    Write([u8; 2]),
    Opened,
    End,
    Status(&'static str),
}

struct NativePress {
    started: u64,
    stopping: bool,
}

// RC001/RC003 report the physical hold through HID independently of ATVV.
// A native hold owns its own START/STOP. Only START_SEARCH needs a host open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum XiaomiHold {
    Waiting,
    Native,
    Requested,
}

#[derive(Default)]
pub struct Capture {
    google: bool,
    g10: Option<g10::State>,
    toggle: bool,
    host_tap: bool,
    audio: bool,
    frame: usize,
    decoder: Decoder,
    // Up to 250 ms of native audio can precede the UI's response. It stays
    // on this worker and cannot be played until the matching capture opens.
    early: Option<(u64, Vec<i16>)>,
    pressed_at: Option<u64>,
    native: Option<NativePress>,
    xiaomi_hold: Option<XiaomiHold>,
    last_search: Option<u64>,
    last_hid: Option<u64>,
    last_native: Option<u64>,
    session: Option<u8>,
    opened: Option<u64>,
    last_pcm: u64,
    first_frame_due: Option<u64>,
    extend_at: Option<u64>,
    closing_until: Option<u64>,
    // Capture ID and the latest time we may wait for the remote's STOP.
    drain: Option<(u64, u64)>,
}

impl Capture {
    pub fn new(google: bool, audio: bool, toggle: bool) -> Self {
        Self {
            google,
            audio,
            toggle: google && audio && toggle,
            host_tap: google && !audio && toggle,
            ..Self::default()
        }
    }

    pub fn capabilities(&self) -> [u8; 6] {
        if self.toggle {
            [10, 1, 0, 0, 2, 3]
        } else if self.google {
            [10, 1, 0, 0, 2, 2]
        } else {
            [10, 1, 0, 0, 3, 3]
        }
    }

    pub fn ready(&self) -> bool {
        self.frame > 0
    }

    pub fn is_xiaomi(&self) -> bool {
        !self.google && self.g10.is_none()
    }

    pub fn negotiate(&mut self, data: &[u8]) -> Result<(), &'static str> {
        if self.ready() {
            return Ok(());
        }
        let frame = frame_size(data).ok_or("此遥控器的语音格式不受支持")?;
        if self.g10.is_some() && (data[3] == 0 || data[4] > 3) {
            return Err("此遥控器固件未接受点按收音，请重新连接遥控器后重试");
        }
        if self.toggle && (data[3] == 0 || data[4] > 3) {
            return Err("此遥控器未接受点按收音，请改用长按模式");
        }
        self.frame = frame;
        Ok(())
    }

    fn request(&mut self, now: u64) -> Signal {
        self.decoder = Decoder::default();
        self.session = None;
        self.last_pcm = now;
        self.first_frame_due = self.toggle.then_some(now + 1000);
        self.extend_at = None;
        Signal::Write([0x0c, 0])
    }

    pub fn open(&mut self, now: u64, hid_tap: bool) -> Result<Vec<Signal>, &'static str> {
        if !self.ready() {
            return Err("语音设备尚未完成协商");
        }
        if !self.audio || self.opened.is_some() {
            return Ok(vec![]);
        }
        if self
            .early
            .as_ref()
            .is_some_and(|(at, _)| now.saturating_sub(*at) >= 1000)
        {
            return Err("语音按键响应超时");
        }
        if self.g10.is_some() {
            return Ok(self.g10_open(now));
        }
        self.closing_until = None;
        self.opened = Some(now);
        self.last_hid = (self.toggle && hid_tap).then_some(now);
        self.last_pcm = now;
        if self.session.is_some() {
            // The native stream is already delivering frames. Opening again
            // before its STOP can interrupt the physical press.
            if !self.google {
                self.xiaomi_hold = Some(XiaomiHold::Native);
            }
            return Ok(vec![]);
        }
        if !self.google {
            let search = self.last_search.take();
            if search.is_none_or(|at| now.saturating_sub(at) >= 1000) {
                self.xiaomi_hold = Some(XiaomiHold::Waiting);
                return Ok(vec![]);
            }
            self.xiaomi_hold = Some(XiaomiHold::Requested);
        }
        Ok(vec![self.request(now)])
    }

    pub fn take_early(&mut self) -> Vec<i16> {
        if self.opened.is_none() {
            return Vec::new();
        }
        self.early
            .take()
            .map(|(_, samples)| samples)
            .unwrap_or_default()
    }

    /// Ask the device to stop while retaining the decoder for its last packets.
    /// The UI has a separate timeout covering a lost device or stalled output.
    pub fn finish(&mut self, now: u64, id: u64) -> Option<[u8; 2]> {
        self.drain = Some((id, now + 500));
        self.extend_at = None;
        self.first_frame_due = None;
        if self.g10.is_some() {
            return self.g10_finish(now);
        }
        if matches!(
            self.xiaomi_hold,
            Some(XiaomiHold::Native | XiaomiHold::Waiting)
        ) {
            // The physical release sends STOP. A redundant CLOSE can generate
            // a second, untagged STOP during the following press.
            return None;
        }
        self.opened.map(|_| [0x0d, self.session.unwrap_or(0)])
    }

    pub fn drained(&mut self, now: u64, output_empty: bool) -> Option<u64> {
        let (id, deadline) = self.drain?;
        if self.opened.is_some() {
            if now < deadline && !self.g10_tail_quiet(now) {
                return None;
            }
            if let Some(g10) = &mut self.g10 {
                g10.suppressed_until = now + 1000;
            }
            self.reset();
        }
        if !output_empty {
            return None;
        }
        self.drain = None;
        Some(id)
    }

    pub fn close(&mut self, now: u64) -> Option<[u8; 2]> {
        let pending = self.drain.take().is_none()
            && self.audio
            && self.xiaomi_hold != Some(XiaomiHold::Waiting)
            && (self.opened.is_some() || self.session.is_some());
        let id = self.session.unwrap_or(0);
        let deferred = self.g10.as_ref().is_some_and(|state| state.deferred);
        if let Some(g10) = &mut self.g10
            && (self.opened.is_some() || self.session.is_some())
        {
            g10.suppressed_until = now + 1000;
        }
        self.reset();
        if !pending || deferred {
            return None;
        }
        self.closing_until = Some(now + 500);
        Some([0x0d, id])
    }

    fn reset(&mut self) {
        if self.is_xiaomi() {
            self.xiaomi_hold = None;
            self.last_search = None;
        }
        if let Some(state) = &mut self.g10 {
            state.reset_stream();
        }
        self.session = None;
        self.opened = None;
        self.last_hid = None;
        self.native = None;
        self.early = None;
        self.first_frame_due = None;
        self.extend_at = None;
        self.decoder = Decoder::default();
        self.pressed_at = None;
    }

    fn down(&mut self, now: u64) -> Vec<Signal> {
        // Xiaomi has a distinct HID button. Its audio packets cannot serve as
        // another source of keystrokes.
        if !self.google {
            return vec![];
        }
        if self.toggle {
            return vec![Signal::Button(true), Signal::Button(false)];
        }
        if self.pressed_at.is_some() {
            return vec![];
        }
        self.pressed_at = Some(now);
        vec![Signal::Button(true)]
    }

    fn recent_hid(&self, now: u64) -> bool {
        self.last_hid.is_some_and(|t| now.saturating_sub(t) < 250)
    }

    fn start(&mut self, now: u64, reason: u8, id: u8) -> Result<Vec<Signal>, &'static str> {
        if self.session == Some(id) && !(self.toggle && reason == 3 && self.native.is_none()) {
            return Ok(vec![]);
        }
        // The UI may already have accepted the HID fallback. A late native
        // START belongs to that click even if MIC_OPEN was acknowledged.
        let same_click = self.recent_hid(now)
            || self
                .last_search
                .is_some_and(|t| now.saturating_sub(t) < 250);
        let stopping = self.toggle
            && !same_click
            && self.opened.is_some()
            && (self.session.is_some() || self.first_frame_due.is_some());
        if reason == 0
            && self.audio
            && self.opened.is_none()
            && (self.toggle || self.closing_until.is_some_and(|end| now < end))
        {
            // A MIC_OPEN acknowledgement can race a short press and CLOSE.
            return Ok(vec![Signal::Write([0x0d, id])]);
        }
        if self.toggle && reason != 0 && reason != 3 {
            return Err("遥控器未进入点按收音，请改用长按模式");
        }
        if self.toggle && reason == 0 && self.native.is_some() {
            return Ok(vec![Signal::Write([0x0d, id])]);
        }
        if self.session.is_some() || self.toggle {
            self.decoder = Decoder::default();
        }
        self.session = Some(id);
        if self.xiaomi_hold == Some(XiaomiHold::Waiting) {
            self.xiaomi_hold = Some(XiaomiHold::Native);
        }
        if self.audio && self.opened.is_none() {
            self.early = Some((now, Vec::new()));
        }
        if self.toggle {
            self.extend_at = Some(now + 5000);
            if reason == 0 {
                // Host ACK, not a second button click. Keep the first-frame deadline.
                return Ok(vec![]);
            }
            self.native = Some(NativePress {
                started: now,
                stopping,
            });
            self.last_native = Some(now);
            self.first_frame_due = None;
            if same_click {
                return Ok(vec![]);
            }
        }
        Ok(self.down(now))
    }

    fn stop(&mut self, now: u64, reason: Option<u8>) -> Vec<Signal> {
        if self.drain.is_some() {
            self.reset();
            return vec![];
        }
        if self.xiaomi_hold == Some(XiaomiHold::Waiting) {
            // Discard any fragment from the preceding stream, but keep this
            // HID press authorized until START or the first complete frame.
            self.decoder = Decoder::default();
            return vec![];
        }
        if self.toggle && reason == Some(2) {
            let Some(press) = self.native.take() else {
                // Duplicate physical release cannot end or restart a host stream.
                return vec![];
            };
            self.last_native = Some(now);
            if !press.stopping && now.saturating_sub(press.started) < 550 {
                self.session = None;
                self.early = None;
                self.decoder = Decoder::default();
                self.extend_at = None;
                return if self.opened.is_some() {
                    vec![self.request(now)]
                } else {
                    vec![]
                };
            }
        }
        let mut signals = vec![];
        if self.pressed_at.is_some() {
            signals.push(Signal::Button(false));
        }
        if self.toggle && (self.opened.is_some() || self.native.is_some() || self.session.is_some())
        {
            signals.push(Signal::End);
        }
        self.reset();
        signals
    }

    pub fn control(&mut self, now: u64, data: &[u8]) -> Result<Vec<Signal>, &'static str> {
        if self.g10.is_some() {
            return self.g10_control(now, data);
        }
        if !self.ready() {
            return Ok(vec![]);
        }
        // With a host microphone there is no audio session to provide a
        // matching STOP. Only native button STARTs represent clicks.
        if self.host_tap {
            if matches!(data, [4, 3, 2, _, ..])
                && self.last_native.is_none_or(|t| now.saturating_sub(t) >= 50)
            {
                self.last_native = Some(now);
                return Ok(vec![Signal::Button(true), Signal::Button(false)]);
            }
            return Ok(vec![]);
        }
        match data {
            [8, ..] if self.drain.is_some() => Ok(vec![]),
            [8, ..] if !self.google => {
                if self.xiaomi_hold == Some(XiaomiHold::Waiting) && self.decoder.pending.is_empty()
                {
                    self.xiaomi_hold = Some(XiaomiHold::Requested);
                    return Ok(vec![self.request(now)]);
                }
                if self.audio && self.opened.is_none() && self.session.is_none() {
                    self.last_search = Some(now);
                }
                Ok(vec![])
            }
            [4, _, 2, id, ..] if self.drain.is_some() => {
                // A late ACK can carry the real session ID after CLOSE(0).
                if self.session == Some(*id) {
                    return Ok(vec![]);
                }
                if self.opened.is_some() && self.session.is_none() {
                    self.session = Some(*id);
                }
                Ok(vec![Signal::Write([0x0d, *id])])
            }
            [8, ..] => {
                if self.native.is_some()
                    || self.recent_hid(now)
                    || self
                        .last_native
                        .is_some_and(|t| now.saturating_sub(t) < 250)
                    || self.last_search.is_some_and(|t| now.saturating_sub(t) < 50)
                    || self.closing_until.is_some_and(|t| now < t)
                {
                    return Ok(vec![]);
                }
                self.last_search = Some(now);
                Ok(self.down(now))
            }
            [4, reason, 2, id, ..] => self.start(now, *reason, *id),
            [4, ..] => Err("遥控器返回了不支持的音频格式"),
            [0, ..] => Ok(self.stop(now, data.get(1).copied())),
            [10, ..]
                if (self.session.is_some() || (!self.toggle && self.opened.is_some()))
                    && !self.decoder.sync(data) =>
            {
                Err("无效的语音同步帧")
            }
            [12, ..] if self.toggle && self.opened.is_some() && self.drain.is_none() => {
                Ok(self.end_google_stream(now, "遥控器无法开始点按收音，请改用长按模式"))
            }
            _ => Ok(vec![]),
        }
    }

    pub fn pcm(&mut self, now: u64, data: &[u8], gain: u8) -> Vec<i16> {
        if self.g10.is_some() {
            return self.g10_pcm(now, data, gain);
        }
        if self.opened.is_none() {
            if let Some((_, early)) = &mut self.early {
                // Keep predictor continuity even if the UI is slow.
                let decoded = self.decoder.append(data, self.frame, gain);
                early.extend(decoded);
                if early.len() > 4000 {
                    early.drain(..early.len() - 4000);
                }
            }
            return vec![];
        }
        if self.toggle && self.session.is_none() {
            return vec![];
        }
        let pcm = self.decoder.append(data, self.frame, gain);
        if !pcm.is_empty() {
            if self.xiaomi_hold == Some(XiaomiHold::Waiting) {
                self.xiaomi_hold = Some(XiaomiHold::Native);
            }
            self.first_frame_due = None;
            self.last_pcm = now;
        }
        pcm
    }

    // A failed MIC_OPEN or a stream watchdog expiry ends this utterance,
    // not the GATT connection. End lets the UI drain audio and release the
    // original shortcut. A failed CLOSE write still tears down the transport.
    fn end_google_stream(&mut self, now: u64, message: &'static str) -> Vec<Signal> {
        let mut signals: Vec<_> = self.close(now).into_iter().map(Signal::Write).collect();
        signals.extend([Signal::Status(message), Signal::End]);
        signals
    }

    pub fn poll(&mut self, now: u64) -> Result<Vec<Signal>, &'static str> {
        if self.g10.is_some() {
            return Ok(self.g10_poll(now));
        }
        if self.drain.is_some() {
            return Ok(vec![]);
        }
        if self
            .early
            .as_ref()
            .is_some_and(|(at, _)| now.saturating_sub(*at) >= 1000)
        {
            return Ok(self.close(now).into_iter().map(Signal::Write).collect());
        }
        if self.first_frame_due.is_some_and(|t| now >= t) {
            return Ok(self.end_google_stream(now, "点按开麦后未收到完整音频，请改用长按模式"));
        }
        if self
            .pressed_at
            .is_some_and(|t| now.saturating_sub(t) >= 120_000)
            || self.opened.is_some_and(|t| {
                now.saturating_sub(t) >= 120_000 || now.saturating_sub(self.last_pcm) >= 2000
            })
        {
            let timeout = "语音超时，已停止收音";
            if self.google && self.opened.is_some() {
                return Ok(self.end_google_stream(now, timeout));
            }
            return Err(timeout);
        }
        if self.opened.is_some()
            && self.extend_at.is_some_and(|t| now >= t)
            && let Some(session) = self.session
        {
            self.extend_at = Some(now + 5000);
            return Ok(vec![Signal::Write([0x0e, session])]);
        }
        Ok(vec![])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_both_packet_layouts_and_rejects_unknowns() {
        assert_eq!(frame_size(&[11, 1, 0, 0, 3, 0, 64, 0, 0]), Some(64));
        assert_eq!(frame_size(&[11, 1, 0, 2, 3, 0, 42]), Some(42));
        assert_eq!(frame_size(&[11, 1, 0, 2, 3, 3, 0]), None);
        assert_eq!(frame_size(&[11, 1, 0, 1, 3, 0, 4]), None);
    }
    #[test]
    fn high_nibble_first_and_sync_discards_partial_frame() {
        let mut decoder = Decoder::default();
        assert!(decoder.append(&[0x71], 2, 0).is_empty());
        assert_eq!(decoder.append(&[0x80], 2, 0), [11, 17, 16, 17]);
        decoder.append(&[0xfe], 3, 0);
        assert!(decoder.sync(&[10, 0, 0, 0, 0xff, 0xff, 0]));
        assert_eq!(decoder.append(&[0x10], 1, 0), [0, 0]);
        assert!(!decoder.sync(&[10, 0, 0, 0, 0, 0, 89]));
    }

    use Signal::{Button, End, Status, Write};

    fn tap() -> Capture {
        let mut capture = Capture::new(true, true, true);
        capture.negotiate(&[11, 1, 0, 2, 3, 0, 2]).unwrap();
        capture
    }

    // GoogleVoiceTapTests uses two native STARTs without an intervening STOP
    // when the dictation tool is using the computer's own microphone.
    #[test]
    fn host_microphone_taps_pair_both_shortcuts_without_remote_audio_or_stop() {
        use rcharness_core::{
            engine::{Effect, Engine, TapEdge},
            gestures::Input,
            model::Settings,
        };
        let mut settings = Settings {
            selected_remote: "google-g9n9n".into(),
            ..Settings::default()
        };
        let mut engine = Engine::default();
        let mut c = Capture::new(true, false, true);
        assert_eq!(c.capabilities(), [10, 1, 0, 0, 2, 2]);
        c.negotiate(&[11, 1, 0, 0, 3, 0, 2, 0, 0]).unwrap();
        let mut keys = vec![];
        for (now, session) in [(0, 1), (300, 2)] {
            let edges = c.control(now, &[4, 3, 2, session]).unwrap();
            assert_eq!(edges, [Button(true), Button(false)]);
            let mut effects = vec![];
            for edge in edges {
                let input = if edge == Button(true) {
                    Input::Down
                } else {
                    Input::Up
                };
                effects.extend(engine.handle(&mut settings, now, "options", input));
            }
            assert_eq!(engine.voice_active(), session == 1);
            for packet in [&[4, 3, 2, session][..], &[8], &[4, 0, 2, session], &[12, 1]] {
                assert!(c.control(now + 20, packet).unwrap().is_empty());
            }
            assert!(c.open(now + 30, false).unwrap().is_empty());
            assert!(c.pcm(now + 40, &[0x71, 0x80], 0).is_empty());
            effects.extend(engine.advance(&mut settings, now + 120));
            for effect in effects {
                if let Effect::VoiceTap(_, edge) = effect {
                    keys.push(edge);
                }
            }
        }
        assert_eq!(
            keys,
            [
                TapEdge::Start,
                TapEdge::Release,
                TapEdge::Stop,
                TapEdge::Release
            ]
        );
        assert!(c.control(500, &[0, 2]).unwrap().is_empty());
        assert_eq!(c.close(510), None);
    }

    #[test]
    fn late_native_report_after_hid_fallback_does_not_end_the_first_tap() {
        for acknowledged in [false, true] {
            let mut c = tap();
            assert_eq!(c.open(50, true).unwrap(), [Write([12, 0])]);
            if acknowledged {
                assert!(c.control(60, &[4, 0, 2, 1]).unwrap().is_empty());
            }
            assert!(c.control(80, &[4, 3, 2, 2]).unwrap().is_empty());
            assert!(c.control(90, &[8]).unwrap().is_empty());
            assert_eq!(c.control(150, &[0, 2]).unwrap(), [Write([12, 0])]);
            assert!(c.control(160, &[4, 0, 2, 3]).unwrap().is_empty());
            assert_eq!(c.pcm(200, &[0x71, 0x80], 0), [11, 17, 16, 17]);
            assert_eq!(
                c.control(400, &[4, 3, 2, 4]).unwrap(),
                [Button(true), Button(false)]
            );
            assert_eq!(c.finish(410, 1), Some([13, 4]));
            assert!(c.control(450, &[0, 2]).unwrap().is_empty());
            assert_eq!(c.drained(460, true), Some(1));
        }
    }

    #[test]
    fn duplicate_search_is_ignored_but_a_quick_second_click_can_stop_startup() {
        let mut c = tap();
        assert_eq!(c.control(0, &[8]).unwrap(), [Button(true), Button(false)]);
        assert_eq!(c.open(1, false).unwrap(), [Write([12, 0])]);
        assert!(c.control(49, &[8]).unwrap().is_empty());
        assert_eq!(c.control(100, &[8]).unwrap(), [Button(true), Button(false)]);
        assert_eq!(c.finish(101, 7), Some([13, 0]));
        assert!(c.control(180, &[8]).unwrap().is_empty());
        assert_eq!(c.control(210, &[4, 3, 2, 6]).unwrap(), [Write([13, 6])]);
        assert!(c.control(250, &[0, 2]).unwrap().is_empty());
        assert_eq!(c.drained(260, false), None);
        assert_eq!(c.drained(280, true), Some(7));
        assert!(c.poll(1001).unwrap().is_empty());
    }

    #[test]
    fn repeated_native_start_preserves_the_550_ms_boundary() {
        for duration in [150, 549, 550, 900] {
            let mut c = tap();
            assert_eq!(
                c.control(0, &[4, 3, 2, 9]).unwrap(),
                [Button(true), Button(false)]
            );
            assert!(c.open(10, false).unwrap().is_empty());
            assert!(c.control(duration / 2, &[4, 3, 2, 9]).unwrap().is_empty());
            let expected = if duration < 550 { Write([12, 0]) } else { End };
            assert_eq!(c.control(duration, &[0, 2]).unwrap(), [expected]);
            assert!(c.control(duration + 1, &[0, 2]).unwrap().is_empty());
        }
    }

    #[test]
    fn unsolicited_audio_and_cancelled_native_press_cannot_start_capture() {
        let mut c = tap();
        assert!(c.pcm(0, &[0x71, 0x80], 0).is_empty());
        assert_eq!(c.control(10, &[4, 0, 2, 5]).unwrap(), [Write([13, 5])]);
        assert!(c.control(20, &[0, 2]).unwrap().is_empty());
        assert_eq!(
            c.control(100, &[4, 3, 2, 6]).unwrap(),
            [Button(true), Button(false)]
        );
        assert!(c.pcm(110, &[0x71, 0x80], 0).is_empty());
        assert_eq!(c.close(120), Some([13, 6]));
        assert!(c.control(150, &[0, 2]).unwrap().is_empty());
        assert_eq!(c.control(160, &[4, 0, 2, 7]).unwrap(), [Write([13, 7])]);
        assert!(c.take_early().is_empty());
        assert!(c.poll(5000).unwrap().is_empty());
    }

    #[test]
    fn capability_queries_and_responses_depend_on_interaction_mode() {
        let mut c = Capture::new(true, true, true);
        assert_eq!(c.capabilities(), [10, 1, 0, 0, 2, 3]);
        assert!(c.control(1, &[4, 3, 2, 1]).unwrap().is_empty());
        assert!(c.open(2, false).is_err());
        assert!(c.negotiate(&[11, 1, 0, 0, 3, 0, 2, 0, 0]).is_err());
        assert!(c.negotiate(&[11, 1, 0, 2, 4, 0, 2]).is_err());
        assert!(!c.ready());
        for model in 0..=3 {
            let mut c = Capture::new(true, true, true);
            c.negotiate(&[11, 1, 0, 2, model, 0, 2]).unwrap();
            assert!(c.ready());
            assert!(c.control(10, &[4, 1, 2, 0]).is_err());
        }
        assert_eq!(
            Capture::new(true, true, false).capabilities(),
            [10, 1, 0, 0, 2, 2]
        );
        assert_eq!(
            Capture::new(false, true, true).capabilities(),
            [10, 1, 0, 0, 3, 3]
        );
    }

    #[test]
    fn google_native_short_press_opens_after_stop_and_only_once() {
        let mut c = tap();
        assert_eq!(
            c.control(0, &[4, 3, 2, 26]).unwrap(),
            [Button(true), Button(false)]
        );
        assert!(c.control(1, &[8]).unwrap().is_empty());
        assert!(c.open(5, false).unwrap().is_empty());
        assert_eq!(c.pcm(10, &[0x71, 0x80], 0), [11, 17, 16, 17]);
        assert_eq!(c.control(150, &[0, 2]).unwrap(), [Write([12, 0])]);
        assert!(c.control(170, &[8]).unwrap().is_empty());
        assert!(c.control(180, &[0, 2]).unwrap().is_empty());
        assert!(c.control(200, &[4, 0, 2, 0]).unwrap().is_empty());
        assert!(c.control(230, &[0, 2]).unwrap().is_empty());
        assert_eq!(c.pcm(240, &[0x71, 0x80], 0), [11, 17, 16, 17]);
        assert_eq!(
            c.control(800, &[4, 3, 2, 27]).unwrap(),
            [Button(true), Button(false)]
        );
        assert!(c.control(825, &[8]).unwrap().is_empty());
        // STOP can race the dashboard's close command. Neither ordering
        // may issue a second MIC_OPEN.
        assert_eq!(c.control(870, &[0, 2]).unwrap(), [End]);
        assert_eq!(c.close(880), None);
        assert!(c.pcm(890, &[0x71, 0x80], 0).is_empty());
        assert!(c.poll(6000).unwrap().is_empty());
    }

    #[test]
    fn duplicate_start_does_not_restart_hold_clock_and_close_blocks_stale_ack() {
        let mut c = tap();
        c.control(0, &[4, 3, 2, 4]).unwrap();
        c.open(10, false).unwrap();
        assert!(c.control(300, &[4, 3, 2, 4]).unwrap().is_empty());
        assert_eq!(c.control(550, &[0, 2]).unwrap(), [End]);
        assert_eq!(c.control(610, &[4, 0, 2, 9]).unwrap(), [Write([13, 9])]);
        assert!(c.pcm(620, &[0, 0], 0).is_empty());
        c.control(700, &[4, 3, 2, 5]).unwrap();
        c.open(750, false).unwrap();
        assert_eq!(c.close(760), Some([13, 5]));
        assert!(c.control(790, &[0, 2]).unwrap().is_empty());
    }

    #[test]
    fn tap_requires_one_complete_frame_before_deadline() {
        let mut c = tap();
        assert_eq!(c.control(0, &[8]).unwrap(), [Button(true), Button(false)]);
        assert_eq!(c.open(10, false).unwrap(), [Write([12, 0])]);
        c.control(50, &[4, 0, 2, 0]).unwrap();
        assert!(c.pcm(75, &[0x71], 0).is_empty());
        c.control(500, &[0, 2]).unwrap();
        c.control(680, &[4, 0, 2, 0]).unwrap();
        assert!(c.poll(1009).unwrap().is_empty());
        assert!(matches!(
            c.poll(1010).unwrap().as_slice(),
            [Write([13, 0]), Status(_), End]
        ));
        assert_eq!(c.close(1010), None);
    }

    #[test]
    fn keepalive_uses_active_session_and_cannot_defeat_idle_or_duration_limit() {
        let mut c = tap();
        c.open(0, false).unwrap();
        c.control(10, &[4, 0, 2, 8]).unwrap();
        for now in (50..120_000).step_by(1000) {
            c.pcm(now, &[1, 2], 0);
            let extend = c.poll(now).unwrap();
            if now >= 5010 && (now - 50) % 5000 == 0 {
                assert_eq!(extend, [Write([14, 8])]);
            } else {
                assert!(extend.is_empty());
            }
        }
        assert!(matches!(
            c.poll(120_000).unwrap().as_slice(),
            [Write([13, 8]), Status(_), End]
        ));
        assert!(c.poll(125_050).unwrap().is_empty());
        c.open(126_000, false).unwrap();
        c.control(126_001, &[4, 0, 2, 5]).unwrap();
        c.pcm(126_010, &[1, 2], 0);
        assert!(matches!(
            c.poll(128_010).unwrap().as_slice(),
            [Write([13, 5]), Status(_), End]
        ));
    }

    #[test]
    fn xiaomi_host_taps_never_use_atvv_for_input_or_audio() {
        let mut c = Capture::new(false, false, true);
        assert_eq!(c.capabilities(), [10, 1, 0, 0, 3, 3]);
        c.negotiate(&[11, 1, 0, 0, 3, 0, 2, 0, 0]).unwrap();
        for now in [0, 500] {
            assert!(c.control(now, &[8]).unwrap().is_empty());
            assert!(c.control(now + 1, &[4, 3, 2, 8]).unwrap().is_empty());
            assert!(c.open(now + 2, true).unwrap().is_empty());
            assert!(c.pcm(now + 3, &[0x71, 0x80], 0).is_empty());
            assert!(c.control(now + 25, &[0, 2]).unwrap().is_empty());
            assert_eq!(c.close(now + 26), None);
        }
        assert!(c.poll(120_001).unwrap().is_empty());
    }

    #[test]
    fn xiaomi_native_hold_survives_a_late_stop_before_start() {
        for hid_first in [false, true] {
            let mut c = Capture::new(false, true, false);
            c.negotiate(&[11, 1, 0, 0, 3, 0, 120, 0, 0]).unwrap();
            if hid_first {
                assert!(c.open(0, false).unwrap().is_empty());
                // A previous release can arrive after the next HID down.
                assert!(c.control(4, &[0, 2]).unwrap().is_empty());
            }
            assert!(c.control(8, &[4, 3, 2, 69]).unwrap().is_empty());
            let frame = [0x71; 120];
            let first = c.pcm(23, &frame, 11);
            if hid_first {
                assert_eq!(first.len(), 240);
            } else {
                assert!(first.is_empty());
                assert!(c.open(25, false).unwrap().is_empty());
                assert_eq!(c.take_early().len(), 240);
            }
            assert!(c.control(26, &[8]).unwrap().is_empty());
            for n in 1..=115 {
                assert_eq!(c.pcm(23 + 15 * n, &frame, 11).len(), 240);
                assert!(c.poll(23 + 15 * n).unwrap().is_empty());
            }
            assert_eq!(c.finish(1755, 1), None);
            assert!(c.control(1760, &[0, 2]).unwrap().is_empty());
            assert!(c.pcm(1761, &frame, 11).is_empty());
            assert_eq!(c.drained(1762, false), None);
            assert_eq!(c.drained(1860, true), Some(1));
        }
    }

    #[test]
    fn xiaomi_split_frame_survives_search_but_not_a_previous_streams_stop() {
        for old_tail in [false, true] {
            let mut c = Capture::new(false, true, false);
            c.negotiate(&[11, 1, 0, 0, 3, 0, 2, 0, 0]).unwrap();
            assert!(c.open(0, false).unwrap().is_empty());
            if old_tail {
                assert!(c.pcm(2, &[0xff], 0).is_empty());
                assert!(c.control(3, &[0, 2]).unwrap().is_empty());
            }
            assert!(c.pcm(5, &[0x71], 0).is_empty());
            assert!(c.control(6, &[8]).unwrap().is_empty());
            assert_eq!(c.pcm(10, &[0x80], 0), [11, 17, 16, 17]);
            assert!(c.control(15, &[4, 3, 2, 70]).unwrap().is_empty());
            assert_eq!(c.close(30), Some([13, 70]));
            assert!(c.pcm(35, &[0x71, 0x80], 0).is_empty());
        }
    }

    #[test]
    fn xiaomi_search_needs_a_current_hid_hold_and_requests_only_once() {
        for hid_first in [false, true] {
            let mut c = Capture::new(false, true, false);
            c.negotiate(&[11, 1, 0, 0, 3, 0, 2, 0, 0]).unwrap();
            if hid_first {
                assert!(c.open(0, false).unwrap().is_empty());
                assert_eq!(c.control(10, &[8]).unwrap(), [Write([12, 0])]);
            } else {
                assert!(c.control(0, &[8]).unwrap().is_empty());
                assert_eq!(c.open(10, false).unwrap(), [Write([12, 0])]);
            }
            assert!(c.control(90, &[8]).unwrap().is_empty());
            assert!(c.control(100, &[4, 0, 2, 7]).unwrap().is_empty());
            assert_eq!(c.pcm(110, &[0x71, 0x80], 0), [11, 17, 16, 17]);
            assert_eq!(c.finish(300, 2), Some([13, 7]));
            assert!(c.control(320, &[0, 2]).unwrap().is_empty());
            assert_eq!(c.drained(330, true), Some(2));
            assert!(c.open(380, false).unwrap().is_empty());
            assert_eq!(c.close(390), None);
            assert!(c.control(1000, &[8]).unwrap().is_empty());
            assert!(c.open(2100, false).unwrap().is_empty());
        }
    }

    #[test]
    fn xiaomi_uses_hid_only_sync_discards_partial_frame_and_stop_resets_codec() {
        let mut c = Capture::new(false, true, false);
        c.negotiate(&[11, 1, 0, 0, 3, 0, 2, 0, 0]).unwrap();
        assert!(c.control(0, &[8]).unwrap().is_empty());
        assert!(c.control(5, &[4, 3, 2, 27]).unwrap().is_empty());
        assert!(c.open(6, false).unwrap().is_empty());
        assert!(c.pcm(7, &[0xf1], 0).is_empty());
        assert!(
            c.control(10, &[10, 0, 0, 0, 0xff, 0xff, 0])
                .unwrap()
                .is_empty()
        );
        assert_eq!(c.pcm(11, &[0x10, 0], 0), [0, 0, 0, 0]);
        assert!(c.control(15, &[10, 0, 0, 0, 0, 0, 89]).is_err());
        assert!(c.control(20, &[0, 2]).unwrap().is_empty());
        assert!(c.pcm(22, &[0x71, 0x80], 0).is_empty());
        assert_eq!(c.close(25), None);
    }

    #[test]
    fn google_button_only_never_requests_microphone() {
        let mut c = Capture::new(true, false, false);
        c.negotiate(&[11, 1, 0, 2, 3, 0, 2]).unwrap();
        assert_eq!(c.control(0, &[4, 3, 2, 7]).unwrap(), [Button(true)]);
        assert!(c.open(3, false).unwrap().is_empty());
        assert!(c.control(10, &[8]).unwrap().is_empty());
        assert!(c.pcm(100, &[1, 2], 0).is_empty());
        assert_eq!(c.control(200, &[0, 2]).unwrap(), [Button(false)]);
        assert!(c.control(210, &[0, 2]).unwrap().is_empty());
        assert_eq!(c.close(300), None);
    }

    #[test]
    fn native_audio_is_buffered_until_accepted_or_discarded_at_timeout() {
        let mut c = tap();
        c.control(0, &[4, 3, 2, 1]).unwrap();
        assert!(c.pcm(10, &[0x71, 0x80], 0).is_empty());
        assert!(c.pcm(11, &[0x71], 0).is_empty());
        assert!(c.take_early().is_empty());
        c.open(50, false).unwrap();
        assert_eq!(c.take_early(), [11, 17, 16, 17]);
        assert!(c.take_early().is_empty());
        assert_eq!(c.pcm(55, &[0x80], 0).len(), 4);
        c.close(60);
        c.control(700, &[4, 3, 2, 2]).unwrap();
        assert!(c.pcm(720, &[0x71, 0x80], 0).is_empty());
        assert_eq!(c.poll(1700).unwrap(), [Write([13, 2])]);
        assert!(c.take_early().is_empty());
    }

    #[test]
    fn hold_mode_ignores_late_open_ack_and_releases_the_confirmed_session() {
        let mut c = Capture::new(true, true, false);
        c.negotiate(&[11, 1, 0, 2, 3, 0, 2]).unwrap();
        assert_eq!(c.control(0, &[8]).unwrap(), [Button(true)]);
        assert_eq!(c.open(1, false).unwrap(), [Write([12, 0])]);
        assert_eq!(c.close(12), Some([13, 0]));
        assert_eq!(c.control(50, &[4, 0, 2, 3]).unwrap(), [Write([13, 3])]);
        assert!(c.control(60, &[0, 2]).unwrap().is_empty());
        assert_eq!(c.control(700, &[4, 3, 2, 20]).unwrap(), [Button(true)]);
        c.open(725, false).unwrap();
        assert_eq!(c.control(800, &[0, 2]).unwrap(), [Button(false)]);
        assert_eq!(c.close(810), None);
    }

    #[test]
    fn close_accepts_tail_until_stop_then_waits_for_output_completion() {
        let mut c = tap();
        c.open(10, false).unwrap();
        c.control(20, &[4, 0, 2, 7]).unwrap();
        assert_eq!(c.finish(200, 3), Some([13, 7]));
        assert_eq!(c.drained(201, true), None);
        assert_eq!(c.pcm(220, &[0x71, 0x80], 0), [11, 17, 16, 17]);
        assert!(c.control(230, &[0, 1]).unwrap().is_empty());
        assert!(c.pcm(240, &[0, 0], 0).is_empty());
        assert_eq!(c.drained(250, false), None);
        assert_eq!(c.drained(280, true), Some(3));
        assert_eq!(c.drained(290, true), None);
    }

    #[test]
    fn missing_stop_has_a_deadline_and_cancellation_suppresses_drain_reply() {
        let mut c = tap();
        c.open(0, false).unwrap();
        assert_eq!(c.finish(100, 4), Some([13, 0]));
        assert_eq!(c.control(125, &[4, 0, 2, 9]).unwrap(), [Write([13, 9])]);
        assert_eq!(c.drained(599, true), None);
        assert_eq!(c.drained(600, false), None);
        assert!(c.pcm(601, &[1, 2], 0).is_empty());
        assert_eq!(c.drained(610, true), Some(4));
        c.open(700, false).unwrap();
        c.finish(725, 5);
        c.close(730);
        assert_eq!(c.drained(2000, true), None);
    }

    #[test]
    fn physical_stop_before_release_only_waits_for_output() {
        let mut c = Capture::new(false, true, false);
        c.negotiate(&[11, 1, 0, 0, 3, 0, 2, 0, 0]).unwrap();
        c.control(5, &[4, 3, 2, 2]).unwrap();
        c.open(10, false).unwrap();
        c.control(300, &[0, 2]).unwrap();
        assert_eq!(c.finish(310, 6), None);
        assert_eq!(c.drained(311, false), None);
        assert_eq!(c.drained(320, true), Some(6));
    }
}
