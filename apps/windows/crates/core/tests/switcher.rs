use rcharness_core::{
    engine::{Effect, Engine},
    gestures::Input::*,
    model::*,
};

fn shortcut(key: &str, pressed: bool) -> Effect {
    Effect::Shortcut(key.into(), pressed)
}
fn tab() -> [Effect; 2] {
    [shortcut("Tab", true), shortcut("Tab", false)]
}

#[test]
fn alt_tab_repeats_then_commits_after_idle() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    let key = "buttonY";
    s.current_mut().globals.insert(
        key.into(),
        Binding {
            single: Action::SwitchApp,
            ..Binding::default()
        },
    );
    assert_eq!(
        engine.handle(&mut s, 0, key, Down),
        [
            shortcut("Alt", true),
            shortcut("Tab", true),
            shortcut("Tab", false)
        ]
    );
    assert!(engine.advance(&mut s, 349).is_empty());
    assert_eq!(engine.advance(&mut s, 350), tab());
    assert_eq!(engine.advance(&mut s, 470), tab());
    assert!(engine.handle(&mut s, 500, key, Up).is_empty());
    assert_eq!(engine.handle(&mut s, 800, key, Down), tab());
    assert!(engine.handle(&mut s, 850, key, Up).is_empty());
    assert!(engine.advance(&mut s, 2849).is_empty());
    assert_eq!(engine.advance(&mut s, 2850), [shortcut("Alt", false)]);
    assert!(!engine.switching());
}

#[test]
fn switcher_consumes_voice_and_cancels_on_disconnect() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    engine.handle(&mut s, 0, "buttonY", Down);
    engine.handle(&mut s, 50, "buttonY", Up);
    engine.advance(&mut s, 350);
    assert!(engine.switching());
    assert!(engine.handle(&mut s, 400, "options", Down).is_empty());
    assert!(!engine.voice_active());
    assert_eq!(
        engine.cancel(&mut s, 450),
        [
            shortcut("Esc", true),
            shortcut("Esc", false),
            shortcut("Alt", false)
        ]
    );
    assert!(engine.advance(&mut s, 3000).is_empty());
}

#[test]
fn incoming_press_at_switch_deadline_navigates_instead_of_starting_a_second_gesture() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    engine.handle(&mut s, 0, "buttonY", Down);
    engine.handle(&mut s, 20, "buttonY", Up);
    let effects = engine.handle(&mut s, 320, "dpadLeft", Down);
    assert!(effects.contains(&shortcut("Shift+Tab", true)));
    assert_eq!(
        engine.handle(&mut s, 355, "buttonA", Down),
        [shortcut("Alt", false)]
    );
    assert!(engine.advance(&mut s, 1000).is_empty());
}
