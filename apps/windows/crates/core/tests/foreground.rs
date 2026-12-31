//! Drive input, process changes and deadlines without touching the desktop.
use rcharness_core::{
    engine::{Effect, Engine},
    gestures::Input::{Down, Up},
    model::{Action, Binding, G10_ID, Macro, Settings, Step},
};

fn single(single: Action) -> Binding {
    Binding {
        single,
        ..Binding::default()
    }
}

fn shortcut(name: &str, down: bool) -> Effect {
    Effect::Shortcut(name.to_owned(), down)
}

#[test]
fn transition_releases_only_old_profile_outputs_and_ignores_late_reports() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    engine.foreground_changed(Some("A.exe"), 0);
    let keys = &mut s.profile_mut().bindings;
    keys.insert("dpadUp".into(), single(Action::Shortcut("Ctrl+X".into())));
    keys.insert("dpadDown".into(), single(Action::LeftClick));
    keys.insert("buttonA".into(), single(Action::Shortcut("Enter".into())));
    assert_eq!(
        engine.handle(&mut s, 1, "dpadUp", Down),
        [shortcut("Ctrl+X", true)]
    );
    assert_eq!(
        engine.handle(&mut s, 2, "dpadDown", Down),
        [Effect::Click(false, true)]
    );
    assert!(
        engine
            .handle_with_native(&mut s, 3, "buttonA", Down, |_| true)
            .is_empty()
    );
    s.activate_app("Claude.exe");
    s.profile_mut()
        .bindings
        .insert("dpadUp".into(), single(Action::Shortcut("Z".into())));
    assert_eq!(
        engine.foreground_changed(Some("Claude.exe"), 4),
        [Effect::Click(false, false), shortcut("Ctrl+X", false)]
    );
    assert!(engine.handle(&mut s, 5, "dpadUp", Down).is_empty());
    for key in ["dpadUp", "dpadDown", "buttonA"] {
        assert!(engine.handle(&mut s, 6, key, Up).is_empty());
    }
    assert_eq!(
        engine.handle(&mut s, 7, "dpadUp", Down),
        [shortcut("Z", true)]
    );
    assert_eq!(
        engine.handle(&mut s, 8, "dpadUp", Up),
        [shortcut("Z", false)]
    );
}

#[test]
fn same_profile_in_two_processes_does_not_share_taps_holds_or_repeat() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    engine.foreground_changed(Some("A.exe"), 0);
    let keys = &mut s.profile_mut().bindings;
    keys.insert(
        "buttonA".into(),
        Binding {
            single: Action::Text("single".into()),
            double: Action::Text("double".into()),
            long: Action::Disabled,
        },
    );
    keys.insert(
        "dpadRight".into(),
        Binding {
            long: Action::Text("hold".into()),
            ..Binding::default()
        },
    );
    keys.insert("dpadUp".into(), single(Action::RapidDelete));
    assert!(engine.handle(&mut s, 0, "buttonA", Down).is_empty());
    assert!(engine.handle(&mut s, 5, "buttonA", Up).is_empty());
    assert!(engine.handle(&mut s, 10, "dpadRight", Down).is_empty());
    assert_eq!(
        engine.handle(&mut s, 20, "dpadUp", Down),
        [shortcut("Backspace", true), shortcut("Backspace", false)]
    );
    assert!(engine.foreground_changed(Some("B.exe"), 50).is_empty());
    assert_eq!(engine.next_deadline_ms(), None);
    assert!(engine.handle(&mut s, 60, "buttonA", Down).is_empty());
    assert!(engine.handle(&mut s, 65, "buttonA", Up).is_empty());
    assert_eq!(engine.advance(&mut s, 900), [Effect::Text("single".into())]);
    for key in ["dpadRight", "dpadUp"] {
        assert!(engine.handle(&mut s, 910, key, Up).is_empty());
    }
}

#[test]
fn unknown_focus_blocks_new_profile_presses_across_reconnect_but_keeps_voice_and_globals() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    s.current_mut().remote_mic = false;
    s.current_mut().voice_toggle = false;
    s.profile_mut()
        .bindings
        .insert("buttonA".into(), single(Action::Text("test".into())));
    s.current_mut()
        .globals
        .insert("power".into(), single(Action::Shortcut("F8".into())));
    engine.foreground_changed(None, 0);
    engine.disconnect(&mut s, 1);
    assert!(engine.handle(&mut s, 2, "buttonA", Down).is_empty());
    assert_eq!(
        engine.handle(&mut s, 3, "power", Down),
        [shortcut("F8", true)]
    );
    let voice = s.current().voice_shortcut_for(false).to_owned();
    assert_eq!(
        engine.handle(&mut s, 4, "options", Down),
        [Effect::Voice(true), shortcut(&voice, true)]
    );
    s.current_mut().globals.remove("power");
    assert!(engine.foreground_changed(Some("A.exe"), 5).is_empty());
    assert!(engine.voice_active());
    assert_eq!(
        engine.handle(&mut s, 6, "power", Up),
        [shortcut("F8", false)]
    );
    assert_eq!(
        engine.handle(&mut s, 7, "options", Up),
        [
            Effect::Voice(false),
            shortcut(&voice, false),
            Effect::VoiceStopped(None)
        ]
    );
    assert!(engine.handle(&mut s, 8, "buttonA", Up).is_empty());
    assert_eq!(
        engine.handle(&mut s, 9, "buttonA", Down),
        [Effect::Text("test".into())]
    );
}

#[test]
fn g10_home_uses_physical_global_scope_and_mouse_drag_is_independent() {
    let mut s = Settings {
        selected_remote: G10_ID.into(),
        ..Settings::default()
    };
    let mut engine = Engine::default();
    engine.foreground_changed(None, 0);
    s.current_mut().globals.get_mut("buttonB").unwrap().long = Action::Shortcut("F8".into());
    assert_eq!(
        engine.handle(&mut s, 0, "home", Down),
        [shortcut("F8", true)]
    );
    assert!(engine.foreground_changed(Some("A.exe"), 1).is_empty());
    assert_eq!(
        engine.handle(&mut s, 2, "home", Up),
        [shortcut("F8", false)]
    );
    engine.set_mouse_mode(&mut s, 3, true);
    assert_eq!(
        engine.handle(&mut s, 4, "buttonA", Down),
        [Effect::Click(false, true)]
    );
    assert!(engine.foreground_changed(None, 5).is_empty());
    assert_eq!(
        engine.handle(&mut s, 6, "buttonA", Up),
        [Effect::Click(false, false)]
    );
    assert!(engine.handle(&mut s, 7, "buttonA", Down).is_empty());
    assert!(engine.handle(&mut s, 8, "dpadUp", Down).is_empty());
    assert!(engine.foreground_changed(Some("B.exe"), 9).is_empty());
    assert!(engine.handle(&mut s, 10, "buttonA", Up).is_empty());
    assert!(engine.handle(&mut s, 11, "dpadUp", Up).is_empty());
}

fn macro_settings(first: Action, delay_ms: u64) -> Settings {
    let mut s = Settings::default();
    s.macros.push(Macro {
        id: "foreground".into(),
        name: "Foreground".into(),
        tags: vec![],
        steps: vec![
            Step {
                action: first,
                delay_ms,
            },
            Step {
                action: Action::Text("next".into()),
                delay_ms: 50,
            },
            Step {
                action: Action::Text("last".into()),
                delay_ms: 0,
            },
        ],
    });
    let binding = single(Action::Macro("foreground".into()));
    s.profile_mut()
        .bindings
        .insert("buttonA".into(), binding.clone());
    s.current_mut().globals.insert("power".into(), binding);
    s
}

#[test]
fn only_global_macros_survive_an_unexpected_transition() {
    let mut s = macro_settings(Action::Text("first".into()), 100);
    for key in ["buttonA", "power"] {
        let mut engine = Engine::default();
        engine.foreground_changed(Some("A.exe"), 0);
        assert_eq!(
            engine.handle(&mut s, 1, key, Down),
            [Effect::Text("first".into())]
        );
        engine.handle(&mut s, 2, key, Up);
        engine.foreground_changed(Some("B.exe"), 50);
        let later = engine.advance(&mut s, 200);
        if key == "power" {
            assert_eq!(
                later,
                [Effect::Text("next".into()), Effect::Text("last".into())]
            );
        } else {
            assert!(later.is_empty());
        }
    }
}

#[test]
fn explicit_switch_waits_for_the_named_target_and_preserves_subsequent_delays() {
    let mut s = macro_settings(Action::OpenApp("Claude.exe".into()), 0);
    let mut engine = Engine::default();
    engine.foreground_changed(Some("A.exe"), 0);
    assert_eq!(
        engine.handle(&mut s, 0, "buttonA", Down),
        [Effect::OpenApp("Claude.exe".into())]
    );
    engine.handle(&mut s, 1, "buttonA", Up);
    engine.foreground_changed(None, 5);
    assert!(engine.advance(&mut s, 500).is_empty());
    engine.foreground_changed(Some("CLAUDE.EXE"), 510);
    assert_eq!(engine.advance(&mut s, 510), [Effect::Text("next".into())]);
    assert_eq!(engine.next_deadline_ms(), Some(560));
    engine.foreground_changed(Some("other.exe"), 540);
    assert!(engine.advance(&mut s, 560).is_empty());
}

#[test]
fn rejected_misdirected_and_late_switches_discard_follow_up_steps() {
    let mut s = macro_settings(Action::OpenApp("Claude.exe".into()), 100);
    for scenario in ["failed", "different", "timeout", "late"] {
        let mut engine = Engine::default();
        engine.foreground_changed(Some("A.exe"), 0);
        assert_eq!(
            engine.handle(&mut s, 0, "buttonA", Down),
            [Effect::OpenApp("Claude.exe".into())]
        );
        assert_eq!(engine.next_deadline_ms(), Some(2_000));
        match scenario {
            "failed" => engine.app_switch_failed("Claude.exe"),
            "different" => {
                engine.foreground_changed(Some("B.exe"), 10);
            }
            "timeout" => assert!(engine.advance(&mut s, 2_000).is_empty()),
            _ => {
                engine.foreground_changed(Some("Claude.exe"), 2_001);
            }
        }
        assert_eq!(engine.next_deadline_ms(), None);
        assert!(engine.advance(&mut s, 3_000).is_empty());
    }
}

#[test]
fn global_macro_also_verifies_open_app_then_regains_its_global_scope() {
    let mut s = macro_settings(Action::OpenApp("Claude.exe".into()), 0);
    let mut engine = Engine::default();
    engine.foreground_changed(Some("A.exe"), 0);
    assert_eq!(
        engine.handle(&mut s, 0, "power", Down),
        [Effect::OpenApp("Claude.exe".into())]
    );
    engine.handle(&mut s, 1, "power", Up);
    assert!(engine.advance(&mut s, 15).is_empty());
    engine.foreground_changed(Some("Claude.exe"), 20);
    assert_eq!(engine.advance(&mut s, 20), [Effect::Text("next".into())]);
    engine.foreground_changed(Some("other.exe"), 30);
    assert_eq!(engine.advance(&mut s, 70), [Effect::Text("last".into())]);

    assert_eq!(
        engine.handle(&mut s, 80, "power", Down),
        [Effect::OpenApp("Claude.exe".into())]
    );
    engine.foreground_changed(Some("A.exe"), 90);
    assert!(engine.advance(&mut s, 2_100).is_empty());
}
