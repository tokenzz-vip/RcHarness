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
    assert_eq!(s.stats.presses, 2);
    assert_eq!(s.stats.by_key[key], 2);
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
    assert_eq!(s.stats.presses, 3);
    assert_eq!(s.stats.by_key["dpadLeft"], 1);
    assert_eq!(s.stats.by_key["buttonA"], 1);
}

#[test]
fn opening_list_carries_physical_key_and_original_deadline() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    let key = "power";
    assert!(engine.handle(&mut s, 0, key, Down).is_empty());
    assert_eq!(
        engine.handle(&mut s, 20, key, Up),
        [Effect::Switcher {
            trigger: key.into(),
            held: false,
            at_ms: 20,
        }]
    );
    s.current_mut().globals.get_mut(key).unwrap().long = Action::Switcher;
    engine.handle(&mut s, 100, key, Down);
    assert_eq!(
        engine.advance(&mut s, 800),
        [Effect::Switcher {
            trigger: key.into(),
            held: true,
            at_ms: 650,
        }]
    );
}

#[test]
fn unrelated_directions_cannot_take_over_trigger_repeat_or_leak_after_confirm() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    let key = "buttonB";
    s.current_mut().globals.insert(
        key.into(),
        Binding {
            single: Action::SwitchApp,
            ..Binding::default()
        },
    );
    engine.handle(&mut s, 0, key, Down);
    let previous = [shortcut("Shift+Tab", true), shortcut("Shift+Tab", false)];
    assert_eq!(engine.handle(&mut s, 20, "dpadLeft", Down), previous);
    assert!(engine.handle(&mut s, 45, key, Down).is_empty());
    assert_eq!(engine.advance(&mut s, 350), tab());
    assert!(engine.handle(&mut s, 390, "dpadLeft", Up).is_empty());
    assert_eq!(engine.advance(&mut s, 470), tab());
    assert_eq!(
        engine.handle(&mut s, 490, "buttonA", Down),
        [shortcut("Alt", false)]
    );
    for name in [key, "buttonA"] {
        assert!(engine.handle(&mut s, 500, name, Down).is_empty());
        assert!(engine.handle(&mut s, 560, name, Up).is_empty());
    }
    assert_eq!(engine.next_deadline_ms(), None);
    assert!(!engine.switching());
    assert_eq!(s.stats.presses, 3);
}
