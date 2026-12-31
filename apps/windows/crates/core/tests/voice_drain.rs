use rcharness_core::{
    engine::{Effect, Engine, TapEdge},
    gestures::Input::{Cancel, Down, Up},
    model::Settings,
};

fn remote_audio() -> Settings {
    let mut settings = Settings::default();
    settings.current_mut().remote_mic = true;
    settings.current_mut().audio_device = "Test cable".into();
    settings.validate().unwrap();
    settings
}

fn shortcut(pressed: bool) -> Effect {
    Effect::Shortcut("Ctrl+Alt+V".into(), pressed)
}

fn pulse(edge: TapEdge) -> Effect {
    Effect::VoiceTap("Ctrl+Alt+V".into(), edge)
}

fn start_remote_tap() -> (Settings, Engine) {
    let mut settings = Settings {
        selected_remote: "google-g9n9n".into(),
        ..Settings::default()
    };
    settings.current_mut().remote_mic = true;
    settings.current_mut().audio_device = "Test cable".into();
    settings.validate().unwrap();
    let mut engine = Engine::default();
    assert_eq!(
        engine.handle(&mut settings, 0, "options", Down),
        [Effect::Voice(true), pulse(TapEdge::Start)]
    );
    assert!(engine.handle(&mut settings, 10, "options", Up).is_empty());
    (settings, engine)
}

fn start_and_finish(engine: &mut Engine, s: &mut Settings, now: u64) -> u64 {
    assert_eq!(
        engine.handle(s, now, "options", Down),
        [Effect::Voice(true), shortcut(true)]
    );
    let effects = engine.handle(s, now + 100, "options", Up);
    let [Effect::DrainVoice(id)] = effects.as_slice() else {
        panic!("expected an audio drain request, got {effects:?}");
    };
    *id
}

#[test]
fn physical_release_leaves_the_original_shortcut_down_until_the_sink_drains() {
    let mut settings = remote_audio();
    let mut engine = Engine::default();
    let id = start_and_finish(&mut engine, &mut settings, 0);
    settings.current_mut().voice_shortcut = "Shift+Q".into();
    assert!(!engine.voice_active());
    assert_eq!(engine.next_deadline_ms(), Some(1300));
    assert!(engine.advance(&mut settings, 1299).is_empty());
    assert_eq!(
        engine.drained(id, 1299),
        [shortcut(false), Effect::VoiceStopped(Some(id))]
    );
    assert!(engine.drained(id, 1300).is_empty());
    assert_eq!(engine.next_deadline_ms(), None);
}

#[test]
fn timeout_or_device_removal_stops_audio_and_releases_immediately() {
    for cause in ["timeout", "late ack", "disconnect", "cancel", "native"] {
        let mut settings = remote_audio();
        let mut engine = Engine::default();
        let id = start_and_finish(&mut engine, &mut settings, 10);
        let effects = match cause {
            "timeout" => engine.advance(&mut settings, 1310),
            "late ack" => engine.drained(id, 1310),
            "disconnect" => engine.cancel(&mut settings, 112),
            "cancel" => engine.handle(&mut settings, 112, "options", Cancel),
            _ => {
                settings.mapping_enabled = false;
                engine.advance(&mut settings, 112)
            }
        };
        assert_eq!(effects, [Effect::Voice(false), shortcut(false)], "{cause}");
        assert!(engine.drained(id, 1500).is_empty());
        assert_eq!(engine.next_deadline_ms(), None);
    }
}

#[test]
fn repeated_press_aborts_previous_drain_and_ignores_its_late_acknowledgement() {
    let mut settings = remote_audio();
    let mut engine = Engine::default();
    let first = start_and_finish(&mut engine, &mut settings, 0);
    assert_eq!(
        engine.handle(&mut settings, 120, "options", Down),
        [
            Effect::Voice(false),
            shortcut(false),
            Effect::Voice(true),
            shortcut(true)
        ]
    );
    assert!(engine.drained(first, 140).is_empty());
    engine.cancel(&mut settings, 145);
    let second = start_and_finish(&mut engine, &mut settings, 180);
    assert_ne!(second, first);
    assert!(engine.drained(first, 320).is_empty());
    assert_eq!(
        engine.drained(second, 330),
        [shortcut(false), Effect::VoiceStopped(Some(second))]
    );
}

#[test]
fn remote_toggle_drains_once_on_remote_stop_or_another_button() {
    for natural in [false, true] {
        let (mut settings, mut engine) = start_remote_tap();
        let effects = if natural {
            engine.finish_voice(&mut settings, 100)
        } else {
            engine.handle(&mut settings, 100, "buttonA", Down)
        };
        let [Effect::DrainVoice(id)] = effects.as_slice() else {
            panic!("missing audio drain");
        };
        assert!(engine.finish_voice(&mut settings, 110).is_empty());
        assert_eq!(
            engine.advance(&mut settings, 120),
            [pulse(TapEdge::Release)]
        );
        assert!(engine.handle(&mut settings, 150, "buttonA", Up).is_empty());
        assert!(
            engine
                .handle(&mut settings, 180, "options", Down)
                .is_empty()
        );
        assert!(engine.handle(&mut settings, 190, "options", Up).is_empty());
        assert_eq!(engine.drained(*id, 250), [pulse(TapEdge::Stop)]);
        assert!(engine.voice_busy());
        assert!(engine.drained(*id, 260).is_empty());
        assert!(engine.advance(&mut settings, 369).is_empty());
        assert_eq!(
            engine.advance(&mut settings, 370),
            [pulse(TapEdge::Release), Effect::VoiceStopped(Some(*id))]
        );
        assert!(!engine.voice_busy());
    }
}

#[test]
fn external_microphone_does_not_wait_for_bluetooth() {
    let mut settings = Settings::default();
    let mut engine = Engine::default();
    engine.handle(&mut settings, 0, "options", Down);
    assert_eq!(
        engine.handle(&mut settings, 100, "options", Up),
        [
            Effect::Voice(false),
            shortcut(false),
            Effect::VoiceStopped(None)
        ]
    );
    assert_eq!(engine.next_deadline_ms(), None);
}

#[test]
fn xiaomi_remote_mic_rejects_stale_tap_and_pc_mic_still_defaults_to_hold() {
    for id in ["xiaomi-rc001", "xiaomi-rc003-ms"] {
        for remote_mic in [false, true] {
            let mut settings = Settings {
                selected_remote: id.into(),
                ..Settings::default()
            };
            let r = settings.current_mut();
            r.remote_mic = remote_mic;
            r.audio_device = "Test cable".into();
            r.set_voice_shortcut("RCtrl".into());
            if remote_mic {
                r.set_voice_toggle(true);
            }
            let mut engine = Engine::default();
            let held = |down| Effect::Shortcut("RCtrl".into(), down);
            assert_eq!(
                engine.handle(&mut settings, 10, "options", Down),
                [Effect::Voice(true), held(true)]
            );
            assert!(engine.advance(&mut settings, 4100).is_empty());
            let end = engine.handle(&mut settings, 4200, "options", Up);
            if remote_mic {
                let [Effect::DrainVoice(session)] = end.as_slice() else {
                    panic!("expected audio drain");
                };
                assert_eq!(
                    engine.drained(*session, 4300),
                    [held(false), Effect::VoiceStopped(Some(*session))]
                );
            } else {
                assert_eq!(
                    end,
                    [
                        Effect::Voice(false),
                        held(false),
                        Effect::VoiceStopped(None)
                    ]
                );
            }
            assert!(!engine.voice_busy());
        }
    }
}

#[test]
fn xiaomi_pc_mic_uses_the_tap_shortcut_and_consumes_the_stop_key_without_audio_drain() {
    for id in ["xiaomi-rc001", "xiaomi-rc003-ms"] {
        for stop_key in ["options", "dpadDown", "power"] {
            let mut settings = Settings {
                selected_remote: id.into(),
                ..Settings::default()
            };
            let r = settings.current_mut();
            r.set_voice_shortcut("RCtrl".into());
            r.set_voice_toggle(true);
            r.set_voice_shortcut("LCtrl+LAlt".into());
            settings.validate().unwrap();
            let mut engine = Engine::default();
            let tap = |edge| Effect::VoiceTap("LCtrl+LAlt".into(), edge);
            assert_eq!(
                engine.handle(&mut settings, 0, "options", Down),
                [Effect::Voice(true), tap(TapEdge::Start)]
            );
            assert!(engine.handle(&mut settings, 10, "options", Up).is_empty());
            assert_eq!(engine.advance(&mut settings, 120), [tap(TapEdge::Release)]);
            assert!(engine.voice_active());
            assert_eq!(
                engine.handle(&mut settings, 500, stop_key, Down),
                [Effect::Voice(false), tap(TapEdge::Stop)]
            );
            assert!(engine.handle(&mut settings, 510, stop_key, Up).is_empty());
            assert_eq!(
                engine.advance(&mut settings, 620),
                [tap(TapEdge::Release), Effect::VoiceStopped(None)]
            );
            assert!(!engine.voice_busy());
            assert!(engine.advance(&mut settings, 2000).is_empty());
        }
    }
}

#[test]
fn second_tap_can_arrive_before_the_start_pulse_is_released() {
    let mut settings = Settings {
        selected_remote: "google-g9n9n".into(),
        ..Settings::default()
    };
    let mut engine = Engine::default();
    assert_eq!(
        engine.handle(&mut settings, 0, "options", Down),
        [Effect::Voice(true), pulse(TapEdge::Start)]
    );
    assert!(engine.handle(&mut settings, 10, "options", Up).is_empty());
    assert_eq!(
        engine.handle(&mut settings, 50, "options", Down),
        [Effect::Voice(false)]
    );
    assert!(engine.handle(&mut settings, 60, "options", Up).is_empty());
    assert!(engine.advance(&mut settings, 119).is_empty());
    assert_eq!(
        engine.advance(&mut settings, 120),
        [pulse(TapEdge::Release), pulse(TapEdge::Stop)]
    );
    assert!(
        engine
            .handle(&mut settings, 135, "options", Down)
            .is_empty()
    );
    assert!(engine.handle(&mut settings, 145, "options", Up).is_empty());
    assert!(!engine.voice_active());
    assert_eq!(
        engine.advance(&mut settings, 240),
        [pulse(TapEdge::Release), Effect::VoiceStopped(None)]
    );
    assert_eq!(engine.next_deadline_ms(), None);
}

#[test]
fn cancelling_each_toggle_phase_leaves_no_held_key_or_false_completion() {
    for phase in ["start", "dictating", "stop queued", "stop"] {
        let mut settings = Settings {
            selected_remote: "google-g9n9n".into(),
            ..Settings::default()
        };
        let mut engine = Engine::default();
        let mut effects = engine.handle(&mut settings, 0, "options", Down);
        effects.extend(engine.handle(&mut settings, 10, "options", Up));
        if matches!(phase, "dictating" | "stop") {
            effects.extend(engine.advance(&mut settings, 120));
        }
        if matches!(phase, "stop queued" | "stop") {
            effects.extend(engine.handle(
                &mut settings,
                if phase == "stop" { 150 } else { 50 },
                "buttonA",
                Down,
            ));
        }
        effects.extend(engine.cancel(
            &mut settings,
            if matches!(phase, "start" | "stop queued") {
                70
            } else {
                170
            },
        ));
        let mut expected = [
            Effect::Voice(true),
            pulse(TapEdge::Start),
            pulse(TapEdge::Release),
            Effect::Voice(false),
            pulse(TapEdge::Stop),
            pulse(TapEdge::Release),
        ];
        if matches!(phase, "start" | "stop queued") {
            expected.swap(2, 3);
        }
        assert_eq!(effects, expected, "{phase}");
        assert!(!engine.voice_active());
        assert_eq!(engine.next_deadline_ms(), None);
        assert!(engine.advance(&mut settings, 5000).is_empty());
    }
}

#[test]
fn disconnect_during_early_drain_releases_the_start_before_one_stop() {
    let (mut settings, mut engine) = start_remote_tap();
    let stopping = engine.finish_voice(&mut settings, 50);
    let [Effect::DrainVoice(id)] = stopping.as_slice() else {
        panic!("expected drain");
    };
    assert_eq!(
        engine.cancel(&mut settings, 70),
        [
            Effect::Voice(false),
            pulse(TapEdge::Release),
            pulse(TapEdge::Stop),
            pulse(TapEdge::Release),
        ]
    );
    assert!(engine.drained(*id, 100).is_empty());
    assert!(engine.advance(&mut settings, 120).is_empty());
    assert!(!engine.voice_busy());
}

#[test]
fn toggle_drain_timeout_or_disconnect_closes_dictation_without_acknowledging_audio() {
    for disconnect in [false, true] {
        let (mut settings, mut engine) = start_remote_tap();
        assert_eq!(
            engine.advance(&mut settings, 120),
            [pulse(TapEdge::Release)]
        );
        let stopping = engine.handle(&mut settings, 1000, "options", Down);
        let [Effect::DrainVoice(id)] = stopping.as_slice() else {
            panic!("expected drain")
        };
        let abort = if disconnect {
            engine.handle(&mut settings, 1100, "options", Cancel)
        } else {
            engine.advance(&mut settings, 2200)
        };
        assert_eq!(
            abort,
            [
                Effect::Voice(false),
                pulse(TapEdge::Stop),
                pulse(TapEdge::Release)
            ]
        );
        assert!(engine.drained(*id, 2300).is_empty());
        assert!(engine.cancel(&mut settings, 2400).is_empty());
        assert_eq!(engine.next_deadline_ms(), None);
    }
}
