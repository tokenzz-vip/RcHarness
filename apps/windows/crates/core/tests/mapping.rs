//! Profile and global-key lifetimes across application changes and remote selection.
use rcharness_core::{
    engine::{Effect, Engine},
    gestures::Input::{Down, Up},
    model::{Action, Binding, LibraryItem, Profile, Settings, UndoHistory, remotes},
};

fn reload(s: &Settings) -> Settings {
    Settings::from_json(&s.to_json().unwrap()).unwrap()
}

#[test]
fn disabling_an_app_is_shared_but_unbinding_it_only_affects_one_remote() {
    let mut s = Settings::default();
    let first = s.selected_remote.clone();
    let app = s.apps.iter().position(|a| a.exe == "Claude.exe").unwrap();
    s.current_mut().default_profile = "cursor.exe".into();
    s.apps[app].profiles.remove(&first);
    s.apps[app].enabled = false;

    let mut s = reload(&s);
    for remote in remotes() {
        s.selected_remote = remote.id.clone();
        s.activate_app("ChatGPT.exe");
        assert!(s.activate_app("claude.exe"));
        assert_eq!(s.profile().id, s.current().default_profile);
    }
    s.apps[app].enabled = true;
    let mut s = reload(&s);
    for remote in remotes() {
        s.selected_remote = remote.id.clone();
        s.activate_app("CLAUDE.EXE");
        let expected = if remote.id == first {
            "cursor.exe"
        } else {
            "claude.exe"
        };
        assert_eq!(s.profile().id, expected, "{}", remote.id);
    }
}

#[test]
fn shared_profile_can_be_deleted_only_after_the_last_local_unbinding() {
    let mut s = Settings::default();
    for remote in remotes() {
        let mut profile = Profile::new("shared".into(), "编辑".into(), remote);
        profile.bindings.get_mut("buttonA").unwrap().single = Action::Text(remote.id.clone());
        s.remotes
            .get_mut(&remote.id)
            .unwrap()
            .profiles
            .push(profile);
        for app in &mut s.apps {
            app.profiles.insert(remote.id.clone(), "shared".into());
        }
    }
    let mut s = reload(&s);
    let first = s.selected_remote.clone();
    let index = s
        .current()
        .profiles
        .iter()
        .position(|p| p.id == "shared")
        .unwrap();
    let target = LibraryItem::Profile(index);
    let mut history = UndoHistory::default();
    for i in 0..s.apps.len() {
        let exe = s.apps[i].exe.clone();
        s.activate_app(&exe);
        assert_eq!(
            s.effective_binding("buttonA").single,
            Action::Text(first.clone())
        );
        assert!(
            history
                .delete(&mut s, target, &exe, |_| panic!("still bound"))
                .is_err()
        );
        assert!(history.last_name().is_none());
        s.apps[i].profiles.remove(&first);
    }
    history.delete(&mut s, target, "", |_| Ok(())).unwrap();
    let mut s = reload(&s);
    assert_eq!(s.profile().id, "default");
    assert!(!s.current().profiles.iter().any(|p| p.id == "shared"));
    for remote in remotes().iter().filter(|r| r.id != first) {
        s.selected_remote = remote.id.clone();
        assert!(s.activate_app("ChatGPT.exe"));
        assert_eq!(
            s.effective_binding("buttonA").single,
            Action::Text(remote.id.clone())
        );
    }
}

#[test]
fn global_defaults_are_ordered_and_disabled_gestures_stay_disabled_after_reload() {
    use Action::*;
    let mut s = Settings::default();
    for remote in remotes() {
        s.selected_remote = remote.id.clone();
        let (second, third) = if remote.is_g10() {
            ("buttonB", "menu")
        } else if remote.supports("inputSource") {
            ("home", "inputSource")
        } else {
            ("home", "buttonY")
        };
        assert_eq!(
            s.global_inputs(),
            [Some("power"), Some(second), Some(third)]
        );
        let expected = if remote.is_g10() {
            [
                ("power", Switcher, Disabled, StopMapping),
                ("buttonB", Shortcut("Esc".into()), Disabled, ShowDesktop),
                (third, PlayPause, SwitchApp, Disabled),
            ]
        } else {
            [
                ("power", Switcher, Disabled, StopMapping),
                ("home", ShowDesktop, Shortcut("Esc".into()), Disabled),
                (third, SwitchApp, TaskView, ShowDesktop),
            ]
        };
        for (key, single, double, long) in expected {
            assert_eq!(
                s.effective_binding(key),
                Binding {
                    single,
                    double,
                    long
                },
                "{} {key}",
                remote.id
            );
        }
        s.current_mut()
            .globals
            .insert("power".into(), Binding::default());
        s.current_mut().globals.get_mut(third).unwrap().double = Text(remote.id.clone());
    }
    let mut s = reload(&s);
    for remote in remotes() {
        s.selected_remote = remote.id.clone();
        assert!(s.activate_app("Cursor.exe"));
        assert_eq!(s.global_inputs()[0], Some("power"));
        assert_eq!(s.effective_binding("power"), Binding::default());
        let third = s.global_inputs()[2].unwrap();
        assert_eq!(s.effective_binding(third).double, Text(remote.id.clone()));
    }
}

#[test]
fn pending_single_uses_the_original_global_even_after_reassignment_and_app_switch() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    s.current_mut().globals.get_mut("home").unwrap().single = Action::Text("before".into());
    assert!(engine.handle(&mut s, 0, "home", Down).is_empty());
    assert!(engine.handle(&mut s, 20, "home", Up).is_empty());
    assert!(s.activate_app("Cursor.exe"));
    assert!(s.move_global("home", "dpadUp"));
    s.current_mut().globals.get_mut("dpadUp").unwrap().single = Action::Text("after".into());
    assert!(engine.handle(&mut s, 100, "dpadUp", Down).is_empty());
    assert!(engine.handle(&mut s, 120, "dpadUp", Up).is_empty());
    assert!(engine.advance(&mut s, 319).is_empty());
    assert_eq!(engine.advance(&mut s, 320), [Effect::Text("before".into())]);
    assert_eq!(engine.advance(&mut s, 420), [Effect::Text("after".into())]);
    assert_eq!(engine.next_deadline_ms(), None);
}

#[test]
fn resetting_a_custom_profile_preserves_hidden_global_actions_and_other_profiles() {
    let mut s = Settings::default();
    let original = Profile::new("work".into(), "工作".into(), s.remote());
    s.current_mut().profiles.push(original.clone());
    s.current_mut().active_profile = original.id.clone();
    s.current_mut().set_voice_shortcut("Ctrl+J".into());
    s.current_mut().globals.get_mut("home").unwrap().long = Action::Shortcut("Ctrl+V".into());
    let home = s.effective_binding("home");
    assert!(s.set_global_input(1, None));
    assert!(s.move_global("power", "buttonA"));
    let expected = s.clone();
    s.profile_mut().bindings.get_mut("buttonA").unwrap().single = Action::Shortcut("Ctrl+C".into());
    s.profile_mut().bindings.remove("dpadLeft");
    s.reset_active_profile();
    let mut s = reload(&s);
    assert_eq!(s, expected);
    assert!(!s.set_global_input(1, Some("buttonA")));
    assert!(!s.set_global_input(1, Some("options")));
    assert_eq!(s, expected);
    assert!(s.set_global_input(1, Some("home")));
    assert_eq!(s.effective_binding("home"), home);
    assert!(s.move_global("buttonA", "power"));
    assert_eq!(s.effective_binding("buttonA"), original.bindings["buttonA"]);
    assert_eq!(
        s.effective_binding("buttonA").single,
        Action::Shortcut("Enter".into())
    );
}

#[test]
fn changing_remote_releases_old_shortcuts_and_cancels_pending_global_clicks() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    s.profile_mut().bindings.insert(
        "buttonA".into(),
        Binding {
            single: Action::Shortcut("Ctrl+C".into()),
            ..Binding::default()
        },
    );
    assert_eq!(
        engine.handle(&mut s, 0, "buttonA", Down),
        [Effect::Shortcut("Ctrl+C".into(), true)]
    );
    assert!(engine.handle(&mut s, 10, "home", Down).is_empty());
    assert!(engine.handle(&mut s, 20, "home", Up).is_empty());
    s.selected_remote = remotes()[1].id.clone();
    assert_eq!(
        engine.advance(&mut s, 400),
        [Effect::Shortcut("Ctrl+C".into(), false)]
    );
    assert!(engine.handle(&mut s, 401, "buttonA", Up).is_empty());
    assert_eq!(engine.next_deadline_ms(), None);
}
