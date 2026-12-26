//! WinMM output owned by the voice worker. Never open the default mapper.
use std::{
    cell::UnsafeCell,
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};
use windows::{
    Win32::Media::{Audio::*, MMSYSERR_NOERROR},
    core::PSTR,
};

const RATE: usize = 16_000;
const MAX_SAMPLES: usize = RATE / 2;
const MAX_BUFFERS: usize = 128;
const HEADER_SIZE: u32 = size_of::<WAVEHDR>() as u32;

fn device_name(id: usize) -> Option<String> {
    let mut caps = WAVEOUTCAPSW::default();
    let status = unsafe { waveOutGetDevCapsW(id, &mut caps, size_of::<WAVEOUTCAPSW>() as u32) };
    if status != MMSYSERR_NOERROR {
        return None;
    }
    // The Windows struct is packed. Copy the UTF-16 array before borrowing it.
    let chars = caps.szPname;
    let end = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
    let name = String::from_utf16(&chars[..end]).ok()?;
    (!name.trim().is_empty()).then_some(name)
}

// WinMM truncates product names. An ambiguous name must never resolve to the
// first speakers in a list or to an index persisted before a USB hot-plug.
fn unique_names(names: impl Iterator<Item = (u32, String)>) -> Vec<(u32, String)> {
    let mut groups = BTreeMap::new();
    for (id, name) in names {
        groups
            .entry(name.trim().to_lowercase())
            .and_modify(|entry| *entry = None)
            .or_insert(Some((id, name)));
    }
    groups.into_values().flatten().collect()
}

fn outputs() -> Vec<(u32, String)> {
    let count = unsafe { waveOutGetNumDevs() };
    unique_names((0..count).filter_map(|id| device_name(id as usize).map(|name| (id, name))))
}

pub fn devices() -> Vec<String> {
    outputs().into_iter().map(|(_, name)| name).collect()
}

fn check(status: u32, operation: &str) -> Result<(), String> {
    if status == MMSYSERR_NOERROR {
        return Ok(());
    }
    let mut message = [0; 256];
    unsafe { waveOutGetErrorTextW(status, &mut message) };
    let end = message
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(message.len());
    Err(format!(
        "{operation}失败（WinMM {status}）{}",
        String::from_utf16_lossy(&message[..end])
    ))
}

struct Pending {
    // WinMM can update the flags asynchronously. Never inspect the contents
    // through a Rust reference while the header belongs to the driver.
    header: Box<UnsafeCell<WAVEHDR>>,
    pcm: Vec<i16>,
}

pub struct Output {
    handle: HWAVEOUT,
    pending: VecDeque<Pending>,
    samples: usize,
}

impl Output {
    pub fn open(name: &str) -> Result<Self, String> {
        let (id, _) = outputs()
            .into_iter()
            .find(|(_, candidate)| candidate == name)
            .ok_or("请重新选择可用且名称唯一的音频接收设备")?;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: (RATE * 2) as u32,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut handle = HWAVEOUT::default();
        check(
            unsafe { waveOutOpen(Some(&mut handle), id, &format, None, None, CALLBACK_NULL) },
            "打开音频设备",
        )?;
        let output = Self {
            handle,
            pending: VecDeque::with_capacity(MAX_BUFFERS),
            samples: 0,
        };
        // Device indexes may change between enumeration and waveOutOpen.
        if device_name(handle.0 as usize).as_deref() != Some(name)
            || !outputs()
                .iter()
                .any(|(i, candidate)| *i == id && candidate == name)
        {
            return Err("音频接收设备发生变化，请重新选择".into());
        }
        Ok(output)
    }

    pub fn play(&mut self, mut pcm: Vec<i16>) -> Result<(), String> {
        if pcm.is_empty() {
            return Ok(());
        }
        self.collect_finished()?;
        if self.pending.len() >= MAX_BUFFERS || pcm.len() > MAX_SAMPLES - self.samples {
            return Err("音频输出积压，请检查接收设备".into());
        }
        let header = Box::new(UnsafeCell::new(WAVEHDR {
            lpData: PSTR(pcm.as_mut_ptr().cast()),
            dwBufferLength: (pcm.len() * size_of::<i16>()) as u32,
            ..Default::default()
        }));
        let ptr = header.get();
        // Both allocations stay at the same addresses until unprepare succeeds,
        // including the case where prepare succeeds but write fails.
        check(
            unsafe { waveOutPrepareHeader(self.handle, ptr, HEADER_SIZE) },
            "准备音频缓冲区",
        )?;
        self.samples += pcm.len();
        self.pending.push_back(Pending { header, pcm });
        let status = unsafe { waveOutWrite(self.handle, ptr, HEADER_SIZE) };
        if status != MMSYSERR_NOERROR {
            let _ = self.collect_finished();
        }
        check(status, "写入音频")
    }

    fn collect_finished(&mut self) -> Result<(), String> {
        while let Some(buffer) = self.pending.front() {
            let status =
                unsafe { waveOutUnprepareHeader(self.handle, buffer.header.get(), HEADER_SIZE) };
            if status == WAVERR_STILLPLAYING {
                break;
            }
            check(status, "释放音频缓冲区")?;
            self.samples -= buffer.pcm.len();
            self.pending.pop_front();
        }
        Ok(())
    }

    pub fn is_drained(&mut self) -> Result<bool, String> {
        self.collect_finished()?;
        Ok(self.pending.is_empty())
    }

    pub fn flush(&mut self) {
        unsafe { waveOutReset(self.handle) };
        let _ = self.collect_finished();
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.flush();
        unsafe { waveOutClose(self.handle) };
        // A broken or hot-unplugged driver can fail to return its buffers.
        // Retain only the outstanding allocations in that exceptional case.
        if !self.pending.is_empty() {
            std::mem::forget(std::mem::take(&mut self.pending));
        }
    }
}

fn tone() -> Vec<i16> {
    const LENGTH: usize = RATE / 4;
    const RAMP: usize = RATE / 100;
    (0..LENGTH)
        .map(|i| {
            let slope = i.min(LENGTH - 1 - i).min(RAMP) as f32 / RAMP as f32;
            let phase = std::f32::consts::TAU * 440.0 * i as f32 / RATE as f32;
            (phase.sin() * slope * 3000.0) as i16
        })
        .collect()
}

/// Only invoked by an explicit test request, on a separate worker.
pub fn test_tone(name: &str) -> Result<(), String> {
    let mut output = Output::open(name)?;
    output.play(tone())?;
    let start = Instant::now();
    loop {
        output.collect_finished()?;
        if output.pending.is_empty() {
            return Ok(());
        }
        if start.elapsed() >= Duration::from_secs(2) {
            return Err("测试音播放超时，请检查接收设备".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ambiguous_device_is_excluded() {
        let names = [
            "Cable Input",
            "Speakers",
            "Cable Input",
            "CABLE INPUT",
            "Desktop",
        ];
        assert_eq!(
            unique_names(
                names
                    .into_iter()
                    .enumerate()
                    .map(|(i, s)| (i as u32, s.to_owned()))
            ),
            vec![(4, "Desktop".to_owned()), (1, "Speakers".to_owned())]
        );
    }

    #[test]
    fn test_signal_is_short_and_has_a_soft_start_and_stop() {
        let samples = tone();
        assert_eq!(samples.len(), RATE / 4);
        assert_eq!(samples[0], 0);
        assert_eq!(samples.last(), Some(&0));
        assert!(samples.iter().all(|s| s.abs() <= 3000));
        assert!(samples.iter().any(|s| s.abs() > 2900));
    }
}
