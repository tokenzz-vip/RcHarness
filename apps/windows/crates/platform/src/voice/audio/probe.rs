//! Explicit VB-CABLE through-test. Read only the partner recording endpoint,
//! never desktop loopback, a physical microphone, or a default endpoint.
use super::*;
use windows::Win32::Foundation::E_ACCESSDENIED;

const WINDOW: usize = RATE; // Cap temporary PCM at one second.

fn capture_error(error: Error) -> String {
    if error.code() == E_ACCESSDENIED {
        tr("无法读取虚拟麦克风，请在 Windows 麦克风隐私设置中允许桌面应用访问", "Virtual microphone unavailable. Allow desktop apps in Windows microphone privacy settings.").into()
    } else {
        tr_format!(
            "读取虚拟麦克风失败 · {}",
            "Could not read virtual microphone · {}",
            audio_error(error)
        )
    }
}

/// Stop capture on every early return, including cancellation by a voice key.
struct Capture {
    packets: IAudioCaptureClient,
    client: IAudioClient,
}

impl Capture {
    fn start(id: &str) -> WinResult<Self> {
        let client = open_client(id, 80)?;
        unsafe {
            let packets = client.GetService()?;
            client.Start()?;
            Ok(Self { packets, client })
        }
    }

    fn read(&self, samples: &mut Vec<i16>) -> WinResult<()> {
        // Bound work per poll even when the driver always has another packet.
        for _ in 0..16 {
            if samples.len() == WINDOW || unsafe { self.packets.GetNextPacketSize()? } == 0 {
                break;
            }
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
            unsafe {
                self.packets
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if frames == 0 {
                    break;
                }
                let start = samples.len();
                let count = (frames as usize).min(WINDOW - start);
                samples.resize(start + count, 0);
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !data.is_null() {
                    // Copy only the in-window portion, then release the full
                    // packet. GetBuffer owns the data until ReleaseBuffer.
                    std::ptr::copy_nonoverlapping(
                        data,
                        samples[start..].as_mut_ptr().cast::<u8>(),
                        count * size_of::<i16>(),
                    );
                }
                self.packets.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

// A brief sweep has a narrow correlation peak even after rate conversion.
// A steady tone or an unrelated active microphone must not count as success.
fn sweep() -> Vec<i16> {
    const LEN: usize = RATE * 12 / 100;
    const RAMP: usize = RATE / 100;
    (0..LEN)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let phase = std::f32::consts::TAU * t * (400.0 + 700.0 * i as f32 / LEN as f32);
            let envelope = i.min(LEN - 1 - i).min(RAMP) as f32 / RAMP as f32;
            (phase.sin() * envelope * 3000.0) as i16
        })
        .collect()
}

// Normalized correlation removes cable gain. Check sparse samples first,
// then verify the whole waveform at the same offset. Require a signal above
// the quantization floor and leave no capture data outside this worker.
fn contains_sweep(samples: &[i16], reference: &[i16], cancel: &AtomicBool) -> Result<bool, String> {
    fn matches(candidate: &[i16], reference: &[i16], stride: usize, ref_energy: f64) -> bool {
        let mut dot = 0.0;
        let mut energy = 0.0;
        for i in (0..candidate.len()).step_by(stride) {
            let sample = f64::from(candidate[i]);
            dot += sample * f64::from(reference[i]);
            energy += sample * sample;
        }
        energy > (candidate.len() / stride) as f64 * 16.0_f64.powi(2)
            && dot * dot > 0.65_f64.powi(2) * ref_energy * energy
    }
    let energy = |stride| {
        reference
            .iter()
            .step_by(stride)
            .map(|&s| f64::from(s).powi(2))
            .sum()
    };
    let coarse = energy(8);
    let full = energy(1);
    for (offset, candidate) in samples.windows(reference.len()).enumerate() {
        if offset % 128 == 0 {
            cancelled(cancel)?;
        }
        if matches(candidate, reference, 8, coarse) && matches(candidate, reference, 1, full) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn test_cable(render: &str, capture: &str, cancel: &AtomicBool) -> Result<(), String> {
    cancelled(cancel)?;
    endpoints::scan()?.verify_pair(render, capture)?;
    let mut output = Output::from_id(render)?;
    cancelled(cancel)?;
    let reference = sweep();
    let mut signal = vec![0; RATE / 12]; // Let the capture engine settle.
    signal.extend_from_slice(&reference);
    let mut samples = Vec::with_capacity(WINDOW);
    let input = Capture::start(capture).map_err(capture_error)?;
    cancelled(cancel)?;
    let start = Instant::now();
    output.play(signal)?;
    loop {
        cancelled(cancel)?;
        let drained = output.is_drained()?;
        input.read(&mut samples).map_err(capture_error)?;
        if drained && (samples.len() == WINDOW || start.elapsed() >= Duration::from_millis(1250)) {
            break;
        }
        if start.elapsed() >= Duration::from_secs(2) {
            return Err(tr(
                "虚拟麦克风测试超时，请检查播放和录音设备",
                "Virtual microphone test timed out. Check playback and recording devices.",
            )
            .into());
        }
        std::thread::sleep(TICK);
    }
    drop(input);
    drop(output);
    cancelled(cancel)?;
    if contains_sweep(&samples, &reference, cancel)? {
        Ok(())
    } else {
        Err(tr("虚拟麦克风未收到匹配的测试音，请检查 VB-CABLE 两端是否启用、静音或被占用", "No matching test tone received. Make sure both VB-CABLE endpoints are enabled, unmuted and available.").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn through_test_tolerates_unknown_delay_attenuation_and_noise() {
        let reference = sweep();
        let mut samples = vec![0; 1743];
        samples.extend(
            reference
                .iter()
                .enumerate()
                .map(|(i, s)| s / 10 + (i % 83) as i16 - 41),
        );
        samples.extend_from_slice(&[0; 300]);
        assert!(contains_sweep(&samples, &reference, &AtomicBool::new(false)).unwrap());
    }

    #[test]
    fn through_test_rejects_silence_unrelated_tone_and_incomplete_signal() {
        let reference = sweep();
        let cancel = AtomicBool::new(false);
        let mut samples = vec![0; reference.len() * 2];
        assert!(!contains_sweep(&samples, &reference, &cancel).unwrap());
        samples[..reference.len() / 4].copy_from_slice(&reference[..reference.len() / 4]);
        assert!(!contains_sweep(&samples, &reference, &cancel).unwrap());
        assert!(!contains_sweep(&tone(), &reference, &cancel).unwrap());
    }
}
