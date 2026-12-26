use rcharness_core::{
    engine::{Effect, Engine},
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
    assert_eq!(engine.drained(id), [shortcut(false)]);
    assert!(engine.drained(id).is_empty());
    assert_eq!(engine.next_deadline_ms(), None);
}

#[test]
fn timeout_or_device_removal_stops_audio_and_releases_immediately() {
    for cause in ["timeout", "disconnect", "cancel", "native"] {
        let mut settings = remote_audio();
        let mut engine = Engine::default();
        let id = start_and_finish(&mut engine, &mut settings, 10);
        let effects = match cause {
            "timeout" => engine.advance(&mut settings, 1310),
            "disconnect" => engine.cancel(&mut settings, 112),
            "cancel" => engine.handle(&mut settings, 112, "options", Cancel),
            _ => {
                settings.mapping_enabled = false;
                engine.advance(&mut settings, 112)
            }
        };
        assert_eq!(effects, [Effect::Voice(false), shortcut(false)], "{cause}");
        assert!(engine.drained(id).is_empty());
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
    assert!(engine.drained(first).is_empty());
    engine.cancel(&mut settings, 145);
    let second = start_and_finish(&mut engine, &mut settings, 180);
    assert_ne!(second, first);
    assert!(engine.drained(first).is_empty());
    assert_eq!(engine.drained(second), [shortcut(false)]);
}

#[test]
fn remote_toggle_drains_once_on_remote_stop_or_another_button() {
    for natural in [false, true] {
        let mut settings = remote_audio();
        settings.selected_remote = "google-g9n9n".into();
        let current = settings.current_mut();
        current.voice_toggle = true;
        current.remote_mic = true;
        current.audio_device = "Test cable".into();
        let mut engine = Engine::default();
        engine.handle(&mut settings, 0, "options", Down);
        assert!(engine.handle(&mut settings, 10, "options", Up).is_empty());
        let effects = if natural {
            engine.finish_voice(&mut settings, 100)
        } else {
            engine.handle(&mut settings, 100, "buttonA", Down)
        };
        let [Effect::DrainVoice(id)] = effects.as_slice() else {
            panic!("missing audio drain");
        };
        assert!(engine.finish_voice(&mut settings, 110).is_empty());
        assert!(engine.handle(&mut settings, 150, "buttonA", Up).is_empty());
        assert_eq!(engine.drained(*id), [shortcut(false)]);
    }
}

#[test]
fn external_microphone_does_not_wait_for_bluetooth() {
    let mut settings = Settings::default();
    let mut engine = Engine::default();
    engine.handle(&mut settings, 0, "options", Down);
    assert_eq!(
        engine.handle(&mut settings, 100, "options", Up),
        [Effect::Voice(false), shortcut(false)]
    );
    assert_eq!(engine.next_deadline_ms(), None);
}
