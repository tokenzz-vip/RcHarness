//! GoogleVoiceTapTests and RemoteVoiceConnectionTests G10 sequences.
//! All times are virtual milliseconds. Signals are collected in memory.
use super::*;

const FRAME: &[u8] = &[0x17; 128];

fn connected() -> Capture {
    let mut c = Capture::g10();
    c.negotiate(&[11, 1, 0, 2, 3, 0, 128]).unwrap();
    c
}

fn streaming() -> Capture {
    let mut c = connected();
    assert_eq!(c.open(0, false).unwrap(), [Write([12, 0]), Opened]);
    assert!(c.open(20, false).unwrap().is_empty());
    assert!(c.control(44, &[4, 3, 2, 1]).unwrap().is_empty());
    assert_eq!(c.pcm(75, FRAME, 0).len(), 256);
    c
}

#[test]
fn handshake_is_tap_only_and_no_error_suggests_hold() {
    let mut c = Capture::g10();
    assert_eq!(c.capabilities(), [10, 1, 0, 0, 3, 3]);
    assert_eq!(c.control(0, &[4, 3, 2, 8]).unwrap(), [Write([13, 8])]);
    assert!(c.open(1, false).is_err());
    for packet in [
        &[11, 1, 0, 2, 4, 0, 128][..],
        &[11, 1, 0, 0, 3, 0, 128, 0, 0],
    ] {
        assert!(!c.negotiate(packet).unwrap_err().contains("长按"));
    }
    for model in 0..=3 {
        let mut c = Capture::g10();
        c.negotiate(&[11, 1, 0, 2, model, 0, 128]).unwrap();
        assert_eq!(c.control(1, &[8]).unwrap(), [Button(true), Button(false)]);
        assert_eq!(c.open(2, false).unwrap(), [Write([12, 0]), Opened]);
        let signals = c.control(3, &[12, 15, 1]).unwrap();
        assert!(matches!(signals.as_slice(), [Status(e), End] if !e.contains("长按")));
    }
}

#[test]
fn reason_three_ack_never_toggles_again_or_sends_google_keepalive() {
    let mut c = streaming();
    assert!(c.control(110, &[4, 3, 2, 1]).unwrap().is_empty());
    assert_eq!(c.control(120, &[4, 2, 2, 2]).unwrap(), [Write([13, 2])]);
    for now in (200..13_000).step_by(16) {
        assert_eq!(c.pcm(now, FRAME, 0).len(), 256);
        assert!(c.poll(now).unwrap().is_empty());
    }
    assert_eq!(c.finish(13_000, 8), Some([13, 1]));
    assert_eq!(c.pcm(13_020, FRAME, 0).len(), 256);
    assert!(c.control(13_030, &[0, 2]).unwrap().is_empty());
    assert!(c.pcm(13_040, FRAME, 0).is_empty());
    assert_eq!(c.drained(13_050, false), None);
    assert_eq!(c.drained(13_100, true), Some(8));
}

#[test]
fn native_start_preserves_early_audio_and_replacement_closes_without_mixing() {
    let mut c = connected();
    assert_eq!(c.control(0, &[4, 0, 2, 1]).unwrap(), [Write([13, 1])]);
    assert_eq!(
        c.control(5, &[4, 3, 2, 2]).unwrap(),
        [Button(true), Button(false)]
    );
    assert!(c.control(10, &[8]).unwrap().is_empty());
    assert!(c.control(12, &[4, 3, 2, 2]).unwrap().is_empty());
    assert!(c.pcm(20, FRAME, 0).is_empty());
    assert!(c.pcm(30, &FRAME[..64], 0).is_empty());
    assert_eq!(c.open(35, false).unwrap(), [Opened]);
    assert!(c.open(36, false).unwrap().is_empty());
    assert_eq!(c.take_early().len(), 256);
    assert_eq!(c.pcm(40, &FRAME[64..], 0).len(), 256);
    assert_eq!(
        c.control(600, &[4, 3, 2, 3]).unwrap(),
        [Write([13, 3]), End]
    );
    assert!(c.pcm(601, FRAME, 0).is_empty());
    assert_eq!(c.finish(605, 9), None);
    assert_eq!(c.drained(610, true), Some(9));
    assert!(c.control(1034, &[0, 2]).unwrap().is_empty());
    // The late acknowledgement must not restart the suppression interval.
    assert_eq!(
        c.control(1830, &[4, 3, 2, 4]).unwrap(),
        [Button(true), Button(false)]
    );
}

#[test]
fn delayed_ui_merges_search_and_native_start_and_cancel_discards_all_audio() {
    let mut c = connected();
    assert_eq!(c.control(0, &[8]).unwrap(), [Button(true), Button(false)]);
    assert!(c.control(60, &[4, 3, 2, 8]).unwrap().is_empty());
    assert!(c.pcm(90, FRAME, 0).is_empty());
    assert_eq!(c.close(100), Some([13, 8]));
    assert!(c.take_early().is_empty());
    assert_eq!(c.control(110, &[4, 3, 2, 8]).unwrap(), [Write([13, 8])]);
    assert!(c.pcm(150, FRAME, 0).is_empty());
    assert!(c.poll(1100).unwrap().is_empty());
    assert_eq!(c.open(1200, false).unwrap(), [Write([12, 0]), Opened]);
    assert!(c.take_early().is_empty());
}

#[test]
fn early_stop_before_ui_authorization_keeps_one_short_utterance() {
    let mut c = connected();
    c.control(0, &[4, 3, 2, 1]).unwrap();
    assert!(c.pcm(4, FRAME, 0).is_empty());
    assert!(c.control(8, &[0, 2]).unwrap().is_empty());
    assert_eq!(c.open(16, false).unwrap(), [Opened, End]);
    assert_eq!(c.take_early().len(), 256);
    assert_eq!(c.finish(20, 31), None);
    assert_eq!(c.drained(30, false), None);
    assert_eq!(c.drained(410, true), Some(31));
}

#[test]
fn stop_waits_for_partial_frame_then_128_ms_quiet_or_500_ms_maximum() {
    let mut c = streaming();
    assert_eq!(c.finish(600, 9), Some([13, 1]));
    assert!(c.pcm(700, &FRAME[..64], 0).is_empty());
    assert_eq!(c.drained(860, true), None);
    assert_eq!(c.pcm(861, &FRAME[64..], 0).len(), 256);
    assert_eq!(c.drained(988, true), None);
    assert_eq!(c.drained(989, true), Some(9));
    assert!(c.pcm(990, FRAME, 0).is_empty());

    let mut c = streaming();
    c.finish(600, 4);
    for now in (616..1100).step_by(16) {
        assert_eq!(c.pcm(now, FRAME, 0).len(), 256);
        assert_eq!(c.drained(now, true), None);
    }
    assert_eq!(c.drained(1100, false), None);
    assert!(c.pcm(1101, FRAME, 0).is_empty());
    assert_eq!(c.drained(1200, true), Some(4));
}

#[test]
fn hid_stop_then_native_replacement_rejects_all_replacement_audio() {
    let mut c = streaming();
    assert_eq!(c.finish(600, 3), Some([13, 1]));
    assert_eq!(c.pcm(610, FRAME, 0).len(), 256);
    assert_eq!(c.control(640, &[4, 3, 2, 2]).unwrap(), [Write([13, 2])]);
    assert!(c.pcm(650, FRAME, 0).is_empty());
    assert_eq!(c.drained(655, true), Some(3));
    assert!(c.control(1080, &[0, 2]).unwrap().is_empty());
    assert_eq!(c.drained(1080, true), None);
}

#[test]
fn earlier_close_cannot_stop_next_open_and_disconnect_discards_deferred_press() {
    for reply in [Some(1034), None] {
        for cancelled in [true, false] {
            let mut c = streaming();
            c.control(600, &[4, 3, 2, 2]).unwrap();
            c.finish(605, 1);
            assert_eq!(c.drained(660, true), Some(1));
            assert!(c.open(900, false).unwrap().is_empty());
            assert!(c.poll(1000).unwrap().is_empty());
            if cancelled {
                assert_eq!(c.close(1001), None);
            }
            let signals = if let Some(now) = reply {
                c.control(now, &[0, 2]).unwrap()
            } else {
                assert!(c.poll(1099).unwrap().is_empty());
                c.poll(1100).unwrap()
            };
            if cancelled {
                assert!(signals.is_empty());
                assert!(c.poll(1300).unwrap().is_empty());
            } else {
                assert_eq!(signals, [Write([12, 0]), Opened]);
                assert!(c.poll(1110).unwrap().is_empty());
                assert!(c.control(1150, &[4, 3, 2, 3]).unwrap().is_empty());
                assert_eq!(c.pcm(1170, FRAME, 0).len(), 256);
            }
        }
    }
}

#[test]
fn late_watchdog_close_ack_cannot_end_a_new_hid_tap() {
    for reply in [true, false] {
        let mut c = streaming();
        assert!(matches!(
            c.poll(2075).unwrap().as_slice(),
            [Write([13, 1]), Status(_), End]
        ));
        assert_eq!(c.finish(2080, 4), None);
        assert_eq!(c.drained(2090, true), Some(4));
        assert!(c.open(2300, false).unwrap().is_empty());
        assert!(c.pcm(2320, FRAME, 0).is_empty());
        let resumed = if reply {
            c.control(2400, &[0, 2]).unwrap()
        } else {
            assert!(c.poll(2574).unwrap().is_empty());
            c.poll(2575).unwrap()
        };
        assert_eq!(resumed, [Write([12, 0]), Opened]);
        assert!(c.control(2600, &[4, 3, 2, 2]).unwrap().is_empty());
        assert_eq!(c.pcm(2616, FRAME, 0).len(), 256);
    }
}

#[test]
fn missing_frame_idle_and_hard_limit_stop_capture_and_reject_late_packets() {
    let mut c = connected();
    c.open(0, false).unwrap();
    c.control(80, &[4, 3, 2, 9]).unwrap();
    c.pcm(90, &FRAME[..64], 0);
    assert!(c.poll(999).unwrap().is_empty());
    assert!(
        matches!(c.poll(1000).unwrap().as_slice(), [Write([13, 9]), Status(e), End] if !e.contains("长按"))
    );
    assert_eq!(c.control(1600, &[4, 3, 2, 10]).unwrap(), [Write([13, 10])]);
    assert!(c.pcm(1601, FRAME, 0).is_empty());

    let mut c = streaming();
    assert!(c.poll(2074).unwrap().is_empty());
    assert!(matches!(
        c.poll(2075).unwrap().as_slice(),
        [Write([13, 1]), Status(_), End]
    ));
    let mut c = streaming();
    for now in (1000..120_000).step_by(1000) {
        c.pcm(now, FRAME, 0);
        assert!(c.poll(now).unwrap().is_empty());
    }
    assert!(matches!(
        c.poll(120_000).unwrap().as_slice(),
        [Write([13, 1]), Status(_), End]
    ));
}

#[test]
fn codec_and_enhancer_are_continuous_across_packets_and_reset_on_sync() {
    let mut split = streaming();
    let mut whole = streaming();
    let mut output = split.pcm(100, FRAME, 12);
    output.extend(split.pcm(116, FRAME, 12));
    assert_eq!(output, whole.pcm(116, &[0x17; 256], 12));
    assert!(output.iter().all(|&s| s.unsigned_abs() <= 32735));
    split.pcm(130, &FRAME[..4], 12);
    split.control(140, &[10, 0, 0, 0, 0, 0, 0]).unwrap();
    whole.control(140, &[10, 0, 0, 0, 0, 0, 0]).unwrap();
    assert_eq!(split.pcm(150, FRAME, 12), whole.pcm(150, FRAME, 12));
    assert!(split.control(160, &[10, 0, 0, 0, 0, 0, 89]).is_err());
}
