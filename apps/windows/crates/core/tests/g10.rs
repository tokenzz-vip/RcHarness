//! Replay the firmware reports used in G10SProBTTests, GlobalButtonTests
//! and the Mac switcher tests. All effects stay inside the virtual clock.
use rcharness_core::{
    engine::{Effect, Engine, Navigation, Selection, TapEdge},
    gestures::Input::{Down, Up},
    model::*,
};

fn g10() -> Settings {
    Settings {
        selected_remote: G10_ID.into(),
        ..Settings::default()
    }
}

fn keys(shortcut: &str) -> [Effect; 2] {
    [true, false].map(|pressed| Effect::Shortcut(shortcut.into(), pressed))
}

#[test]
fn catalog_requires_the_full_product_name_and_separates_logical_reports_from_physical_keys() {
    let remote = g10().remote();
    for name in ["G10_REMOTE", "  g10_remote\n", "G10S PRO BT", "G10S-Pro-BT"] {
        assert!(remote.matches_bluetooth_name(name));
    }
    for name in [
        "",
        "T1-Remote",
        "G10",
        "G10S",
        "G10_REMOTE Keyboard",
        "hid_mouse",
    ] {
        assert!(!remote.matches_bluetooth_name(name));
    }
    assert_eq!(remote.inputs.len(), 17);
    assert_eq!(remote.physical_inputs().count(), 16);
    assert!(remote.has_voice() && remote.supports_mic_toggle() && !remote.supports_voice_hold());
    assert!(remote.physical_inputs().all(|key| key != "home"));
    assert_eq!(remote.physical_input("home"), "buttonB");
    assert_eq!(remote.input_label("buttonB"), "返回");
    assert_eq!(remote.input_label("home"), "主页（长按返回）");
    assert_eq!(remote.input_label("menu"), "菜单");
    assert_eq!(remote.key_name("buttonB"), "返回 / 主页");
    assert_eq!(remote.key_name("menu"), "菜单 / 背光");
    assert_eq!(
        remote.gesture_titles("buttonB"),
        ["短按（返回）", "双击", "长按（主页）"]
    );
    assert_eq!(
        remote.gesture_titles("menu"),
        ["短按（菜单）", "双击", "长按（背光）"]
    );
}

#[test]
fn defaults_preserve_dedicated_keys_and_restore_each_app_menu_after_unbinding() {
    let mut s = g10();
    assert!(s.current().voice_toggle);
    assert!(s.current().mouse_right.is_empty());
    assert_eq!(s.effective_binding("power").single, Action::Switcher);
    assert!(s.set_global_input(0, Some("pageUp")));
    assert_eq!(s.effective_binding("power").single, Action::Disabled);
    assert!(s.set_global_input(0, Some("power")));
    assert!(s.set_global_input(2, None));
    for profile in &s.current().profiles {
        for (key, single) in [
            ("buttonB", Action::Shortcut("Esc".into())),
            ("home", Action::ShowDesktop),
            ("playPause", Action::PlayPause),
            ("delete", Action::Shortcut("Backspace".into())),
            ("pageUp", Action::Shortcut("PageUp".into())),
            ("pageDown", Action::Shortcut("PageDown".into())),
            ("mute", Action::Mute),
        ] {
            assert_eq!(profile.bindings[key].single, single);
        }
        assert_eq!(profile.bindings["delete"].long, Action::RapidDelete);
        assert_eq!(s.profile_binding(profile, "menu").double, Action::Disabled);
    }
    assert_eq!(
        s.effective_binding("menu").single,
        Action::Macro("win-chatgpt-commands".into())
    );
    s.activate_app("Cursor.exe");
    assert_eq!(
        s.effective_binding("menu").single,
        Action::Macro("win-cursor-layout".into())
    );
    let mut engine = Engine::default();
    assert_eq!(engine.handle(&mut s, 0, "menu", Down), keys("Ctrl+E"));
    assert!(engine.handle(&mut s, 10, "menu", Up).is_empty());
    assert!(engine.handle(&mut s, 11, "delete", Down).is_empty());
    assert_eq!(engine.advance(&mut s, 561), keys("Backspace"));
    assert_eq!(engine.advance(&mut s, 621), keys("Backspace"));
    assert!(engine.handle(&mut s, 622, "delete", Up).is_empty());
    assert!(engine.advance(&mut s, 999).is_empty());
}

#[test]
fn shared_back_edits_target_the_correct_profile_or_global_and_menu_never_loses_dormant_hold() {
    let mut s = g10();
    assert!(!s.set_global_input(1, Some("home")));
    assert!(
        s.set_binding_action("default", "menu", 2, Action::Disabled)
            .is_err()
    );
    s.set_binding_action("default", "buttonB", 2, Action::Overview)
        .unwrap();
    assert_eq!(s.effective_binding("home").single, Action::Overview);
    assert!(s.set_global_input(1, None));
    assert_eq!(s.effective_binding("buttonB").long, Action::ShowDesktop);
    assert!(s.activate_app("Cursor.exe"));
    s.set_binding_action("default", "buttonB", 2, Action::Mute)
        .unwrap();
    assert_eq!(s.effective_binding("buttonB").long, Action::ShowDesktop);
    assert!(s.activate_app("unbound.exe"));
    assert_eq!(s.effective_binding("home").single, Action::Mute);
    assert!(s.set_global_input(1, Some("buttonB")));
    assert_eq!(s.effective_binding("home").single, Action::Overview);
    assert_eq!(s.effective_binding("menu").long, Action::Disabled);
    s.set_binding_action("default", "menu", 1, Action::Mute)
        .unwrap();
    let mut s = Settings::from_json(&s.to_json().unwrap()).unwrap();
    assert!(s.move_global("menu", "playPause"));
    assert_eq!(s.effective_binding("playPause").long, Action::TaskView);
    assert_eq!(s.effective_binding("playPause").double, Action::Mute);
}

#[test]
fn back_and_menu_only_dispatch_short_or_double_and_home_fires_immediately() {
    for key in ["buttonB", "menu"] {
        let mut s = g10();
        let mut engine = Engine::default();
        s.set_binding_action("default", key, 0, Action::Shortcut("Esc".into()))
            .unwrap();
        s.set_binding_action("default", key, 1, Action::Disabled)
            .unwrap();
        assert_eq!(
            engine.handle(&mut s, 0, key, Down),
            [keys("Esc")[0].clone()]
        );
        assert!(engine.advance(&mut s, 900).is_empty());
        assert_eq!(
            engine.handle(&mut s, 901, key, Up),
            [keys("Esc")[1].clone()]
        );
        s.set_binding_action("default", key, 1, Action::Mute)
            .unwrap();
        assert!(engine.handle(&mut s, 1000, key, Down).is_empty());
        assert!(engine.handle(&mut s, 1010, key, Up).is_empty());
        assert!(engine.handle(&mut s, 1309, key, Down).is_empty());
        assert_eq!(engine.handle(&mut s, 1310, key, Up), keys("Mute"));
        assert!(engine.handle(&mut s, 1400, key, Down).is_empty());
        assert!(engine.handle(&mut s, 1401, key, Up).is_empty());
        assert_eq!(engine.handle(&mut s, 1500, "home", Down), keys("Win+D"));
        assert!(engine.handle(&mut s, 1501, "home", Up).is_empty());
        assert!(engine.advance(&mut s, 1700).is_empty());
        assert_eq!(engine.advance(&mut s, 1701), keys("Esc"));
        assert_eq!(engine.next_deadline_ms(), None);
    }
}

#[test]
fn either_report_advances_the_same_native_and_running_app_switcher() {
    for (first, next) in [("buttonB", "home"), ("home", "buttonB")] {
        let mut s = g10();
        let mut engine = Engine::default();
        s.set_binding_action("default", first, 0, Action::SwitchApp)
            .unwrap();
        assert_eq!(engine.handle(&mut s, 0, first, Down).len(), 3);
        assert!(engine.handle(&mut s, 1, first, Up).is_empty());
        assert_eq!(engine.handle(&mut s, 2, next, Down), keys("Tab"));
        assert_eq!(engine.advance(&mut s, 352), keys("Tab"));
        assert!(engine.handle(&mut s, 353, next, Up).is_empty());
        assert_eq!(
            engine.advance(&mut s, 2353),
            [Effect::Shortcut("Alt".into(), false)]
        );
        let mut nav = Navigation::for_remote(s.remote(), first.into(), false, 0);
        assert!(matches!(nav.handle(next, Down, 1), Selection::Next));
        assert!(matches!(nav.handle(next, Up, 2), Selection::Stay));
        assert!(matches!(nav.advance(2002), Selection::Confirm));
        let mut other = Navigation::for_remote(s.remote(), "power".into(), false, 0);
        assert!(matches!(other.handle(next, Down, 1), Selection::Cancel));
        let mut xiaomi =
            Navigation::for_remote(Settings::default().remote(), first.into(), false, 0);
        assert!(matches!(xiaomi.handle(next, Down, 1), Selection::Cancel));
    }
}

#[test]
fn a_deferred_open_never_toggles_dictation_on_cancel_or_failure() {
    let mut s = g10();
    s.current_mut().remote_mic = true;
    s.current_mut().audio_device = "Test cable".into();
    let mut engine = Engine::default();
    for base in [0, 1000] {
        assert_eq!(
            engine.handle(&mut s, base, "options", Down),
            [Effect::Voice(true)]
        );
        assert!(engine.handle(&mut s, base + 5, "options", Up).is_empty());
        assert!(engine.advance(&mut s, base + 200).is_empty());
        let stopped = if base == 0 {
            engine.finish_voice(&mut s, base + 250)
        } else {
            engine.cancel(&mut s, base + 250)
        };
        assert_eq!(stopped, [Effect::Voice(false)]);
        assert!(engine.voice_opened(base + 500).is_none());
        assert!(!engine.voice_busy());
    }
    assert_eq!(
        engine.handle(&mut s, 2000, "options", Down),
        [Effect::Voice(true)]
    );
    assert_eq!(
        engine.voice_opened(2250),
        Some(Effect::VoiceTap("Ctrl+Alt+V".into(), TapEdge::Start))
    );
    assert!(engine.voice_opened(2251).is_none());
    assert!(engine.advance(&mut s, 2369).is_empty());
    assert_eq!(
        engine.advance(&mut s, 2370),
        [Effect::VoiceTap("Ctrl+Alt+V".into(), TapEdge::Release)]
    );
}

#[test]
fn only_the_remote_mic_uses_a_shorter_stop_after_audio_drains() {
    for mic in [false, true] {
        let mut s = g10();
        s.current_mut().remote_mic = mic;
        s.current_mut().audio_device = "Test cable".into();
        s.validate().unwrap();
        let tap = |edge| Effect::VoiceTap("Ctrl+Alt+V".into(), edge);
        let mut engine = Engine::default();
        let mut start = engine.handle(&mut s, 0, "options", Down);
        if mic {
            assert_eq!(start, [Effect::Voice(true)]);
            start.extend(engine.voice_opened(0));
        }
        assert_eq!(start, [Effect::Voice(true), tap(TapEdge::Start)]);
        assert!(engine.handle(&mut s, 1, "options", Up).is_empty());
        assert_eq!(engine.advance(&mut s, 120), [tap(TapEdge::Release)]);
        let stop = engine.handle(&mut s, 200, "pageDown", Down);
        assert!(engine.handle(&mut s, 201, "pageDown", Up).is_empty());
        let (end, ack) = if mic {
            assert_eq!(stop, [Effect::DrainVoice(1)]);
            assert_eq!(engine.drained(1, 500), [tap(TapEdge::Stop)]);
            (550, Some(1))
        } else {
            assert_eq!(stop, [Effect::Voice(false), tap(TapEdge::Stop)]);
            (320, None)
        };
        assert!(engine.advance(&mut s, end - 1).is_empty());
        assert_eq!(
            engine.advance(&mut s, end),
            [tap(TapEdge::Release), Effect::VoiceStopped(ack)]
        );
        assert!(!engine.voice_busy());
    }
}

#[test]
fn unbound_back_click_and_home_mode_switch_are_independent_in_mouse_mode() {
    let mut s = g10();
    assert!(s.set_global_input(1, None));
    s.current_mut().mouse_right = "buttonB".into();
    s.set_binding_action("default", "buttonB", 2, Action::MouseMode)
        .unwrap();
    s.validate().unwrap();
    let mut engine = Engine::default();
    engine.set_mouse_mode(&mut s, 0, true);
    assert_eq!(
        engine.handle(&mut s, 1, "buttonB", Down),
        [Effect::Click(true, true)]
    );
    assert_eq!(
        engine.handle(&mut s, 2, "buttonB", Up),
        [Effect::Click(true, false)]
    );
    assert!(engine.mouse_mode());
    assert!(engine.handle(&mut s, 3, "home", Down).is_empty());
    assert!(!engine.mouse_mode());
    assert!(engine.handle(&mut s, 4, "home", Up).is_empty());
    assert_eq!(engine.next_deadline_ms(), None);
}

#[test]
fn old_global_back_clears_conflicting_home_mouse_assignment_even_without_a_home_global() {
    for left in [false, true] {
        let mut s = g10();
        let r = s.current_mut();
        r.globals.retain(|key, _| key == "buttonB");
        if left {
            r.mouse_left = "home".into();
            r.mouse_right = "pageUp".into();
        } else {
            r.mouse_right = "home".into();
        }
        s.selected_remote = "google-g9n9n".into();
        let restored = Settings::from_json(&serde_json::to_string(&s).unwrap()).unwrap();
        let r = &restored.remotes[G10_ID];
        assert_eq!(r.mouse_left, if left { "" } else { "buttonA" });
        assert_eq!(r.mouse_right, if left { "pageUp" } else { "" });
        assert_eq!(r.globals, s.remotes[G10_ID].globals);
        assert_eq!(restored.current(), s.current());
        assert_eq!(
            Settings::from_json(&restored.to_json().unwrap()).unwrap(),
            restored
        );
    }
}

#[test]
fn mouse_disconnect_stops_drag_and_motion_without_disabling_mouse_mode() {
    let mut s = g10();
    s.current_mut().mouse_right = "home".into();
    assert!(s.validate().is_err());
    assert!(s.set_global_input(1, None));
    s.current_mut().mouse_right = "home".into();
    s.validate().unwrap();
    let mut engine = Engine::default();
    engine.set_mouse_mode(&mut s, 0, true);
    assert_eq!(
        engine.handle(&mut s, 1, "home", Down),
        [Effect::Click(true, true)]
    );
    assert_eq!(
        engine.handle(&mut s, 2, "dpadLeft", Down),
        [Effect::Move(-21, 0)]
    );
    assert_eq!(engine.disconnect(&mut s, 3), [Effect::Click(true, false)]);
    assert!(engine.mouse_mode());
    assert!(engine.advance(&mut s, 1000).is_empty());
    assert!(engine.handle(&mut s, 1001, "home", Up).is_empty());
    assert_eq!(
        engine.handle(&mut s, 1002, "dpadRight", Down),
        [Effect::Move(21, 0)]
    );
    assert!(s.set_global_input(1, Some("buttonB")));
    assert!(s.current().mouse_right.is_empty());
}

#[test]
fn old_standalone_home_updates_only_unedited_profiles_once_even_when_inactive() {
    let mut s = g10();
    let config = s.current_mut();
    config.set_voice_toggle(false);
    config.globals.remove("buttonB");
    config.globals.remove("menu");
    config.globals.insert(
        "home".into(),
        Binding {
            single: Action::Mute,
            ..Default::default()
        },
    );
    config.globals.insert(
        "playPause".into(),
        Binding {
            single: Action::PlayPause,
            ..Default::default()
        },
    );
    config.profiles[1].bindings.get_mut("home").unwrap().single = Action::Overview;
    s.selected_remote = "google-g9n9n".into();
    let mut restored = Settings::from_json(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(restored.current(), s.current());
    restored.selected_remote = G10_ID.into();
    assert!(restored.current().voice_toggle);
    assert_eq!(
        restored.global_inputs(),
        [Some("power"), None, Some("playPause")]
    );
    assert_eq!(restored.effective_binding("home").single, Action::Mute);
    restored
        .set_binding_action("default", "buttonB", 2, Action::Disabled)
        .unwrap();
    let mut reloaded = Settings::from_json(&restored.to_json().unwrap()).unwrap();
    assert_eq!(reloaded.effective_binding("home").single, Action::Disabled);
    assert!(reloaded.activate_app("ChatGPT.exe"));
    assert_eq!(reloaded.effective_binding("home").single, Action::Overview);
    assert!(reloaded.set_global_input(1, Some("buttonB")));
    assert_eq!(reloaded.effective_binding("home").single, Action::Mute);
}

#[test]
fn old_home_in_first_slot_merges_with_back_without_replacing_power_or_editing_profiles() {
    let mut s = g10();
    let old = s.current_mut();
    old.globals.remove("menu");
    old.globals.insert(
        "home".into(),
        Binding {
            single: Action::Mute,
            ..Default::default()
        },
    );
    old.globals.get_mut("buttonB").unwrap().double = Action::Overview;
    let mut value = serde_json::to_value(&s).unwrap();
    value["remotes"][G10_ID]["global_slots"] = serde_json::json!([
        {"key":"home"}, {"key":"power"}, {"key":"buttonB"}
    ]);
    let restored = Settings::from_json(&value.to_string()).unwrap();
    assert_eq!(
        restored.global_inputs(),
        [Some("power"), None, Some("buttonB")]
    );
    assert_eq!(restored.effective_binding("power").single, Action::Switcher);
    assert_eq!(
        restored.effective_binding("buttonB").double,
        Action::Overview
    );
    assert_eq!(restored.effective_binding("home").single, Action::Mute);
    assert_eq!(
        restored.profile().bindings["home"].single,
        Action::ShowDesktop
    );
}

#[test]
fn lone_disabled_home_stays_disabled_and_restores_only_the_required_power_default() {
    let mut s = g10();
    s.current_mut().globals = Map::from([("home".into(), Binding::default())]);
    let mut restored = Settings::from_json(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(restored.global_inputs(), [Some("power"), None, None]);
    assert_eq!(
        restored.effective_binding("power"),
        g10().effective_binding("power")
    );
    assert_eq!(restored.effective_binding("home").single, Action::Disabled);
    assert!(restored.set_global_input(1, Some("buttonB")));
    assert_eq!(
        restored.effective_binding("buttonB").single,
        Action::Shortcut("Esc".into())
    );
    assert_eq!(restored.effective_binding("home").single, Action::Disabled);
}

#[test]
fn migrating_home_keeps_dormant_double_and_hold_in_the_vacant_slot() {
    let mut s = g10();
    let custom = Binding {
        single: Action::Overview,
        double: Action::Mute,
        long: Action::PlayPause,
    };
    let r = s.current_mut();
    r.globals.remove("buttonB");
    r.globals.insert("home".into(), custom.clone());
    r.profiles[0].bindings.remove("home");
    let mut restored = Settings::from_json(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(restored.effective_binding("home").single, custom.single);
    assert_eq!(
        restored.global_inputs(),
        [Some("power"), None, Some("menu")]
    );
    assert!(restored.set_global_input(1, Some("pageDown")));
    assert_eq!(restored.effective_binding("pageDown"), custom);
}
