//! Shared-mode WASAPI, owned by the calling MTA. Only explicit endpoint IDs
//! are activated. An unplug or a format change must never reroute voice.
use super::endpoints;
use rcharness_core::{language::tr, tr_format};
use std::{
    collections::VecDeque,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Media::Audio::*,
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::{Error, HSTRING, Result as WinResult},
};

mod probe;
mod startup;
pub use probe::test_cable;

const RATE: usize = 16_000;
const MAX_SAMPLES: usize = RATE / 2;
const PREROLL: usize = RATE * 3 / 100;
const TICK: Duration = Duration::from_millis(6);
static ACTIVE_OUTPUT: Mutex<()> = Mutex::new(());

fn audio_error(error: Error) -> String {
    match error.code() {
        AUDCLNT_E_DEVICE_INVALIDATED | AUDCLNT_E_RESOURCES_INVALIDATED => tr(
            "音频设备已断开或配置已更改，请重新检查设备",
            "Audio device disconnected or reconfigured. Check the device.",
        )
        .into(),
        AUDCLNT_E_DEVICE_IN_USE => tr(
            "音频设备被独占，请关闭占用它的应用后重试",
            "Audio device in exclusive use. Close the other app and retry.",
        )
        .into(),
        _ => tr_format!(
            "Windows 音频错误（WASAPI）· {error}",
            "Windows audio error (WASAPI) · {error}"
        ),
    }
}

fn open_client(id: &str, buffer_ms: i64) -> WinResult<IAudioClient> {
    // One frame is one signed 16-bit sample on both sides. The shared audio
    // engine handles channel mapping and sample-rate conversion for the cable.
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: RATE as u32,
        nAvgBytesPerSec: (RATE * 2) as u32,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDevice(&HSTRING::from(id))?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            buffer_ms * 10_000, // WASAPI uses 100 ns units.
            0,
            &format,
            None,
        )?;
        Ok(client)
    }
}

pub struct Output {
    // WASAPI service interfaces are released before their parent client.
    startup: Option<startup::Watch>,
    render_id: String,
    render: IAudioRenderClient,
    client: IAudioClient,
    capacity: usize,
    pending: VecDeque<i16>,
    started: bool,
    buffered_speech: bool,
    timing: Timing,
    // Keep a cancelled test and a new voice session from sharing the line.
    // Drop the lease last, after both WASAPI interfaces have been released.
    _lease: MutexGuard<'static, ()>,
}

/// Prepare G10 playback without reserving the line against the user's audio
/// test or starting a stream while idle.
pub struct WarmOutput(IAudioClient);

impl WarmOutput {
    pub fn prepare(key: &str) -> Result<Self, String> {
        open_client(&endpoints::render_id(key)?, 320)
            .map(Self)
            .map_err(audio_error)
    }

    pub fn activate(&self) -> Result<Output, String> {
        let mut output = Output::with_client(self.0.clone())?;
        output.timing.tail = Duration::from_millis(50);
        output.buffered_speech = true;
        Ok(output)
    }
}

struct Timing {
    padding: usize,
    progress: Option<Instant>,
    tail: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            padding: 0,
            progress: None,
            tail: Duration::from_millis(100),
        }
    }
}

impl Timing {
    /// Padding is measured before the next refill. Keep the key held for a
    /// final 100 ms (50 ms on G10) after Windows consumes the last frame, allowing the cable
    /// and IME to pull that frame. Brief BLE gaps do not restart the stream.
    fn drained(&mut self, now: Instant, padding: usize, refill: usize) -> Result<bool, String> {
        if padding < self.padding || (self.padding == 0 && refill > 0) {
            self.progress = Some(now);
        }
        self.padding = padding + refill;
        let idle = now.duration_since(*self.progress.get_or_insert(now));
        if self.padding > 0 && idle >= Duration::from_millis(750) {
            return Err(tr(
                "音频设备没有继续播放，请检查接收设备",
                "Audio playback stopped. Check the receiver.",
            )
            .into());
        }
        Ok(self.padding == 0 && idle >= self.tail)
    }
}

impl Output {
    pub fn open(key: &str) -> Result<Self, String> {
        Self::from_id(&endpoints::render_id(key)?)
    }

    fn from_id(id: &str) -> Result<Self, String> {
        let mut output = Self::with_client(open_client(id, 80).map_err(audio_error)?)?;
        output.render_id = id.to_owned();
        Ok(output)
    }

    pub(super) fn watch_wechat_start(&mut self) {
        self.startup = startup::Watch::new(&self.client);
    }

    pub(super) fn stop_watching(&mut self) {
        self.startup = None;
    }

    fn with_client(client: IAudioClient) -> Result<Self, String> {
        // The UI signals cancellation before opening the voice stream. Give
        // the test a few poll cycles to stop, without blocking BLE indefinitely.
        let deadline = Instant::now() + Duration::from_millis(80);
        let lease = loop {
            match ACTIVE_OUTPUT.try_lock() {
                Ok(lease) => break lease,
                Err(std::sync::TryLockError::Poisoned(e)) => break e.into_inner(),
                Err(_) if Instant::now() >= deadline => {
                    return Err(tr(
                        "上一段音频仍在停止，请稍后重试",
                        "Previous audio is still stopping. Try again shortly.",
                    )
                    .into());
                }
                Err(_) => std::thread::sleep(TICK),
            }
        };
        let capacity = unsafe { client.GetBufferSize() }.map_err(audio_error)? as usize;
        if capacity == 0 {
            return Err(tr("音频设备缓冲区不可用", "Audio buffer unavailable").into());
        }
        Ok(Self {
            startup: None,
            render_id: String::new(),
            render: unsafe { client.GetService() }.map_err(audio_error)?,
            client,
            capacity,
            pending: VecDeque::with_capacity(MAX_SAMPLES),
            started: false,
            buffered_speech: false,
            timing: Timing::default(),
            _lease: lease,
        })
    }

    pub fn play(&mut self, pcm: Vec<i16>) -> Result<(), String> {
        // A G10 can already have 350 ms of audio plus the packets received
        // before UI authorization. Match the Mac catch-up queue (one second).
        let limit = if self.buffered_speech {
            RATE
        } else {
            MAX_SAMPLES
        };
        self.pump(pcm, limit).map(|_| ())
    }

    pub fn is_drained(&mut self) -> Result<bool, String> {
        self.pump(Vec::new(), MAX_SAMPLES)
    }

    /// Called on every audio packet and each poll, including after ATVV STOP.
    /// Both the local queue and frames still held by WASAPI count towards the
    /// limit. A frozen device must not keep the dictation key held forever.
    fn pump(&mut self, pcm: Vec<i16>, limit: usize) -> Result<bool, String> {
        if self.started
            && let Some(watch) = &mut self.startup
            && !watch.poll(&self.render_id)
        {
            self.startup = None;
        }
        if !self.started && self.pending.is_empty() && pcm.is_empty() {
            return Ok(true);
        }
        let padding = unsafe { self.client.GetCurrentPadding() }.map_err(audio_error)? as usize;
        if padding > self.capacity {
            return Err(tr("音频设备报告的缓冲区长度无效", "Invalid audio buffer size").into());
        }
        if !pcm.is_empty() {
            if !self.started && !self.buffered_speech {
                // Give the next BLE notification time to arrive even when
                // the first packet contains only a few milliseconds of PCM.
                self.pending.resize(PREROLL.saturating_sub(pcm.len()), 0);
            }
            enqueue(&mut self.pending, pcm, padding, limit)?;
        }
        let count = self.pending.len().min(self.capacity - padding);
        let drained = self.timing.drained(Instant::now(), padding, count)?;
        if count > 0 {
            let data = self.pending.make_contiguous();
            // GetBuffer grants precisely 'count' frames until ReleaseBuffer.
            // Copy bytes to avoid assumptions about the native pointer alignment.
            unsafe {
                let dest = self.render.GetBuffer(count as u32).map_err(audio_error)?;
                if dest.is_null() {
                    let _ = self.render.ReleaseBuffer(0, 0);
                    return Err(tr(
                        "音频设备的写入缓冲区不可用",
                        "Audio write buffer unavailable",
                    )
                    .into());
                }
                std::ptr::copy_nonoverlapping(
                    data.as_ptr().cast::<u8>(),
                    dest,
                    count * size_of::<i16>(),
                );
                self.render
                    .ReleaseBuffer(count as u32, 0)
                    .map_err(audio_error)?;
            }
            self.pending.drain(..count);
            if !self.started {
                unsafe { self.client.Start() }.map_err(audio_error)?;
                self.started = true;
            }
        }
        if drained {
            self.flush()?;
        }
        Ok(drained)
    }

    pub fn flush(&mut self) -> Result<(), String> {
        self.startup = None;
        self.pending.clear();
        if self.started {
            unsafe {
                self.client.Stop().map_err(audio_error)?;
                self.client.Reset().map_err(audio_error)?;
            }
            self.started = false;
        }
        self.timing = Timing {
            tail: self.timing.tail,
            ..Timing::default()
        };
        Ok(())
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if self.started {
            let _ = self.flush();
        }
    }
}

fn enqueue(
    pending: &mut VecDeque<i16>,
    pcm: Vec<i16>,
    padding: usize,
    limit: usize,
) -> Result<(), String> {
    if pcm.len() > limit.saturating_sub(padding).saturating_sub(pending.len()) {
        return Err(tr(
            "音频输出积压，请检查接收设备",
            "Audio output backed up. Check the receiver.",
        )
        .into());
    }
    pending.extend(pcm);
    Ok(())
}

fn cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err(tr("音频测试已停止", "Audio test stopped").into())
    } else {
        Ok(())
    }
}

fn tone() -> Vec<i16> {
    const LENGTH: usize = RATE;
    const RAMP: usize = RATE / 100;
    (0..LENGTH)
        .map(|i| {
            let slope = i.min(LENGTH - 1 - i).min(RAMP) as f32 / RAMP as f32;
            let phase = std::f32::consts::TAU * 440.0 * i as f32 / RATE as f32;
            (phase.sin() * slope * 3000.0) as i16
        })
        .collect()
}

/// Invoked only by an explicit one-way test request, on a separate worker.
pub fn test_tone(key: &str, cancel: &AtomicBool) -> Result<(), String> {
    cancelled(cancel)?;
    let mut output = Output::open(key)?;
    cancelled(cancel)?;
    // Only this isolated output may queue a full second.
    output.pump(tone(), RATE)?;
    let start = Instant::now();
    loop {
        cancelled(cancel)?;
        if output.is_drained()? {
            return Ok(());
        }
        if start.elapsed() >= Duration::from_secs(2) {
            return Err(tr(
                "测试音播放超时，请检查接收设备",
                "Test tone timed out. Check the receiver.",
            )
            .into());
        }
        std::thread::sleep(TICK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g10_grace_starts_when_the_last_frame_is_consumed() {
        let mut timing = Timing {
            tail: Duration::from_millis(50),
            ..Timing::default()
        };
        let origin = Instant::now();
        let at = |ms| origin + Duration::from_millis(ms);
        assert!(!timing.drained(at(0), 0, 5120).unwrap());
        assert!(!timing.drained(at(320), 0, 0).unwrap());
        assert!(!timing.drained(at(369), 0, 0).unwrap());
        assert!(timing.drained(at(370), 0, 0).unwrap());
    }

    #[test]
    fn last_refill_and_late_packet_extend_the_tail() {
        let mut timing = Timing::default();
        let origin = Instant::now();
        let at = |ms| origin + Duration::from_millis(ms);
        assert!(!timing.drained(at(0), 0, 480).unwrap());
        assert!(!timing.drained(at(30), 0, 160).unwrap());
        assert!(!timing.drained(at(40), 0, 0).unwrap());
        assert!(!timing.drained(at(120), 0, 160).unwrap());
        assert!(!timing.drained(at(130), 0, 0).unwrap());
        assert!(!timing.drained(at(229), 0, 0).unwrap());
        assert!(timing.drained(at(230), 0, 0).unwrap());
    }

    #[test]
    fn frozen_playback_times_out_even_with_more_packets() {
        let mut timing = Timing::default();
        let start = Instant::now();
        assert!(!timing.drained(start, 0, 320).unwrap());
        assert!(
            !timing
                .drained(start + Duration::from_millis(700), 320, 160)
                .unwrap()
        );
        assert!(
            timing
                .drained(start + Duration::from_millis(750), 480, 0)
                .is_err()
        );
    }

    #[test]
    fn limit_counts_native_and_local_samples_without_discarding_tail() {
        let mut pending = VecDeque::from([3, 4]);
        enqueue(&mut pending, vec![5, 6], 2, 6).unwrap();
        assert!(enqueue(&mut pending, vec![7], 2, 6).is_err());
        assert_eq!(pending, [3, 4, 5, 6]);
        enqueue(&mut pending, vec![7], 1, 6).unwrap();
        assert_eq!(pending, [3, 4, 5, 6, 7]);
    }

    #[test]
    fn cancelled_tests_never_resolve_or_activate_a_device() {
        let cancel = AtomicBool::new(true);
        assert_eq!(test_tone("", &cancel), cancelled(&cancel));
        assert_eq!(test_cable("", "", &cancel), cancelled(&cancel));
    }

    #[test]
    fn test_signal_is_one_second_with_a_soft_start_and_stop() {
        let samples = tone();
        assert_eq!(samples.len(), RATE);
        assert_eq!(samples[0], 0);
        assert_eq!(samples.last(), Some(&0));
        assert!(samples.iter().all(|s| s.abs() <= 3000));
        assert!(samples.iter().any(|s| s.abs() > 2900));
    }
}
