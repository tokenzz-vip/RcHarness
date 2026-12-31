//! Replay edge cases at the boundary between foreground tracking and input.
use rcharness_core::{
    engine::{Effect, Engine},
    gestures::Input::{Cancel, Down, Up},
    model::{Action, Binding, Macro, Settings, Step, remotes},
};

fn open_and_type(delay_ms: u64) -> Settings {
    let mut s = Settings::default();
    s.macros.push(Macro {
        id: "launch".into(),
        name: "Launch".into(),
        tags: vec![],
        steps: vec![
            Step {
                action: Action::OpenApp("Cursor.exe".into()),
                delay_ms,
            },
            Step {
                action: Action::Text("next".into()),
                delay_ms: 0,
            },
        ],
    });
    s
}

#[test]
fn opening_the_current_app_cannot_bypass_failure_even_at_zero_delay() {
    for delay in [0, 100] {
        let mut s = open_and_type(delay);
        let mut engine = Engine::default();
        engine.foreground_changed(Some("CURSOR.EXE"), 0);
        assert_eq!(
            engine.run(&mut s, 1, Action::Macro("launch".into())),
            [Effect::OpenApp("Cursor.exe".into())]
        );
        engine.app_switch_failed("cursor.exe");
        assert_eq!(engine.next_deadline_ms(), None);
        assert!(engine.advance(&mut s, 3_000).is_empty());
    }
}

#[test]
fn explicit_launch_uses_a_longer_user_delay_as_the_last_chance_to_confirm() {
    for confirmed in [3_000, 3_001] {
        let mut s = open_and_type(3_000);
        let mut engine = Engine::default();
        engine.foreground_changed(Some("Other.exe"), 0);
        assert_eq!(
            engine.run(&mut s, 0, Action::Macro("launch".into())),
            [Effect::OpenApp("Cursor.exe".into())]
        );
        assert_eq!(engine.next_deadline_ms(), Some(3_000));
        assert!(engine.advance(&mut s, 2_000).is_empty());
        engine.foreground_changed(Some("CURSOR.exe"), confirmed);
        let out = engine.advance(&mut s, confirmed);
        if confirmed == 3_000 {
            assert_eq!(out, [Effect::Text("next".into())]);
        } else {
            assert!(out.is_empty());
        }
        assert_eq!(engine.next_deadline_ms(), None);
    }
}

#[test]
fn native_single_never_masks_double_or_hold_and_only_globals_cross_focus_changes() {
    for remote in remotes() {
        for global in [false, true] {
            let mut s = Settings {
                selected_remote: remote.id.clone(),
                ..Settings::default()
            };
            let key = "dpadUp";
            let binding = Binding {
                single: Action::Shortcut("Up".into()),
                double: Action::Text("double".into()),
                long: Action::Text("hold".into()),
            };
            if global {
                assert!(s.move_global("power", key));
                s.current_mut().globals.insert(key.into(), binding);
            } else {
                s.profile_mut().bindings.insert(key.into(), binding);
            }
            let mut engine = Engine::default();
            engine.foreground_changed(Some("One.exe"), 0);
            let press = |e: &mut Engine, s: &mut Settings, at| {
                assert!(
                    e.handle_with_native(
                        s,
                        at,
                        key,
                        Down,
                        |a| matches!(a, Action::Shortcut(k) if k == "Up")
                    )
                    .is_empty()
                );
            };
            press(&mut engine, &mut s, 1);
            assert!(engine.handle(&mut s, 10, key, Up).is_empty());
            assert!(engine.advance(&mut s, 310).is_empty());
            press(&mut engine, &mut s, 400);
            assert!(engine.handle(&mut s, 410, key, Up).is_empty());
            assert!(engine.foreground_changed(Some("Two.exe"), 420).is_empty());
            press(&mut engine, &mut s, 430);
            let second = engine.handle(&mut s, 440, key, Up);
            if global {
                assert_eq!(second, [Effect::Text("double".into())]);
            } else {
                assert!(second.is_empty());
            }
            assert!(engine.advance(&mut s, 740).is_empty());
            press(&mut engine, &mut s, 750);
            assert_eq!(engine.advance(&mut s, 1300), [Effect::Text("hold".into())]);
            assert!(engine.handle(&mut s, 1310, key, Cancel).is_empty());
            assert!(engine.handle(&mut s, 1320, key, Up).is_empty());
            assert_eq!(engine.next_deadline_ms(), None);
        }
    }
}

#[test]
fn rapid_delete_stops_after_a_repeat_and_cannot_restart_from_a_held_report() {
    let mut s = Settings::default();
    let key = "dpadUp";
    s.profile_mut().bindings.insert(
        key.into(),
        Binding {
            single: Action::RapidDelete,
            ..Default::default()
        },
    );
    let mut engine = Engine::default();
    let pulse = [true, false].map(|down| Effect::Shortcut("Backspace".into(), down));
    engine.foreground_changed(Some("One.exe"), 0);
    assert_eq!(engine.handle(&mut s, 0, key, Down), pulse);
    assert_eq!(engine.advance(&mut s, 350), pulse);
    assert_eq!(engine.next_deadline_ms(), Some(410));
    assert!(engine.foreground_changed(None, 400).is_empty());
    assert!(engine.foreground_changed(Some("Two.exe"), 409).is_empty());
    assert!(engine.handle(&mut s, 410, key, Down).is_empty());
    assert_eq!(engine.next_deadline_ms(), None);
    assert!(engine.handle(&mut s, 700, key, Up).is_empty());
    assert_eq!(engine.handle(&mut s, 701, key, Down), pulse);
    assert!(engine.disconnect(&mut s, 702).is_empty());
    assert!(engine.advance(&mut s, 2000).is_empty());
}
