use rcharness_core::{
    engine::{Effect, Engine, TapEdge},
    gestures::Input::{Cancel, Down, Up},
    model::*,
};

fn shortcut(key: &str, pressed: bool) -> Effect {
    Effect::Shortcut(key.to_owned(), pressed)
}

fn tap(key: &str) -> [Effect; 2] {
    [shortcut(key, true), shortcut(key, false)]
}

fn single(action: Action) -> Binding {
    Binding {
        single: action,
        ..Binding::default()
    }
}

#[test]
fn windows_models_and_presets_come_from_catalogs() {
    let mut settings = Settings::default();
    assert_eq!(settings.phrases.len(), 16);
    assert_eq!(remotes().len(), 4);
    assert_eq!(settings.remotes.len(), 4);
    for remote in remotes() {
        assert!(!remote.id.starts_with("apple"));
        settings.selected_remote = remote.id.clone();
        for key in &remote.inputs {
            assert_ne!(key_name(key), key, "missing key label for {key}");
            assert_eq!(
                settings.profile().bindings.contains_key(key),
                key != "options"
            );
        }
    }
    let json = settings.to_json().unwrap();
    assert_eq!(Settings::from_json(&json).unwrap(), settings);
}

#[test]
fn active_profile_tracks_foreground_without_losing_bindings() {
    let mut settings = Settings::default();
    let first = settings.selected_remote.clone();
    let mut custom = settings.profile().clone();
    custom.id = "editor".into();
    custom.name = "文本编辑".into();
    settings.current_mut().profiles.push(custom);
    for app in &mut settings.apps[..2] {
        app.profiles.insert(first.clone(), "editor".into());
    }
    assert!(settings.activate_app("CHATGPT.EXE"));
    settings
        .profile_mut()
        .bindings
        .insert("buttonA".into(), single(Action::Text("Hi".into())));
    assert!(!settings.activate_app("claude.exe"));
    assert_eq!(
        settings.effective_binding("buttonA").single,
        Action::Text("Hi".into())
    );
    settings.apps[1].enabled = false;
    assert!(settings.activate_app("Claude.exe"));
    assert_eq!(settings.profile().id, "default");
    settings.apps[1].enabled = true;
    assert!(settings.activate_app("Claude.exe"));
    settings.selected_remote = remotes()[1].id.clone();
    assert!(settings.activate_app("Claude.exe"));
    assert_eq!(settings.profile().id, "claude.exe");
    settings.selected_remote = first.clone();
    settings.apps[1].profiles.remove(&first);
    assert!(settings.activate_app("Claude.exe"));
    let restored = Settings::from_json(&settings.to_json().unwrap()).unwrap();
    assert!(!restored.apps[1].profiles.contains_key(&first));
}

#[test]
fn global_overrides_whole_binding_without_changing_original_gestures() {
    let mut settings = Settings::default();
    let mut engine = Engine::default();
    settings
        .current_mut()
        .globals
        .insert("buttonA".into(), single(Action::Shortcut("Ctrl+C".into())));
    assert_eq!(
        engine.handle(&mut settings, 0, "buttonA", Down),
        [shortcut("Ctrl+C", true)]
    );
    settings.current_mut().globals.remove("buttonA");
    assert_eq!(
        engine.handle(&mut settings, 800, "buttonA", Up),
        [shortcut("Ctrl+C", false)]
    );
    assert_eq!(
        settings.effective_binding("buttonA").long,
        Action::PhrasePad
    );
    assert!(settings.move_global("power", "menu"));
    assert_eq!(settings.effective_binding("menu").long, Action::StopMapping);
    for unsupported in ["playPause", "delete", "pageUp", "pageDown"] {
        assert!(
            engine
                .handle(&mut settings, 900, unsupported, Down)
                .is_empty()
        );
    }
}

#[test]
fn delayed_second_press_uses_first_mapping_even_when_profile_changes() {
    let mut settings = Settings::default();
    let mut engine = Engine::default();
    let binding = Binding {
        single: Action::Text("first".into()),
        double: Action::OpenApp("Code.exe".into()),
        long: Action::ShowDesktop,
    };
    settings
        .profile_mut()
        .bindings
        .insert("buttonA".into(), binding);
    assert!(engine.handle(&mut settings, 0, "buttonA", Down).is_empty());
    assert!(engine.handle(&mut settings, 50, "buttonA", Up).is_empty());
    settings.profile_mut().bindings.remove("buttonA");
    assert!(
        engine
            .handle(&mut settings, 160, "buttonA", Down)
            .is_empty()
    );
    assert_eq!(
        engine.handle(&mut settings, 300, "buttonA", Up),
        [Effect::OpenApp("Code.exe".into())]
    );
    assert_eq!(engine.next_deadline_ms(), None);
}

#[test]
fn stop_mapping_releases_held_keys_and_disarms_all_timers() {
    let mut s = Settings::default();
    s.profile_mut()
        .bindings
        .insert("dpadUp".into(), single(Action::Shortcut("Up".into())));
    let mut engine = Engine::default();
    assert_eq!(
        engine.handle(&mut s, 0, "dpadUp", Down),
        [shortcut("Up", true)]
    );
    assert!(engine.handle(&mut s, 5, "power", Down).is_empty());
    assert!(engine.handle(&mut s, 10, "buttonA", Down).is_empty());
    assert_eq!(engine.advance(&mut s, 555), [shortcut("Up", false)]);
    assert!(!s.mapping_enabled);
    assert!(engine.handle(&mut s, 600, "buttonA", Up).is_empty());
    assert!(engine.handle(&mut s, 700, "dpadDown", Down).is_empty());
    assert_eq!(engine.next_deadline_ms(), None);
}

#[test]
fn voice_toggle_consumes_stopping_key_and_releases_original_shortcut() {
    let mut s = Settings {
        selected_remote: "google-g9n9n".into(),
        ..Settings::default()
    };
    let mut engine = Engine::default();
    let pulse = |edge| Effect::VoiceTap("Ctrl+Alt+V".into(), edge);
    assert_eq!(
        engine.handle(&mut s, 10, "options", Down),
        [Effect::Voice(true), pulse(TapEdge::Start)]
    );
    assert!(engine.handle(&mut s, 20, "options", Down).is_empty());
    assert!(engine.handle(&mut s, 30, "options", Up).is_empty());
    s.current_mut().voice_shortcut = "Alt+V".into();
    assert_eq!(engine.next_deadline_ms(), Some(130));
    assert_eq!(engine.advance(&mut s, 130), [pulse(TapEdge::Release)]);
    assert!(engine.voice_active());
    assert_eq!(
        engine.handle(&mut s, 600, "dpadLeft", Down),
        [Effect::Voice(false), pulse(TapEdge::Stop)]
    );
    assert!(engine.handle(&mut s, 650, "dpadLeft", Up).is_empty());
    assert_eq!(
        engine.advance(&mut s, 720),
        [pulse(TapEdge::Release), Effect::VoiceStopped(None)]
    );
    assert!(!engine.voice_active());
    assert_eq!(s.stats.voice_ms, 590);
    assert_eq!(s.stats.presses, 2);
    assert_eq!(s.stats.by_key["options"], 1);
    assert_eq!(engine.next_deadline_ms(), None);
}

#[test]
fn mouse_moves_drag_and_cancel_are_driven_by_the_virtual_clock() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    engine.set_mouse_mode(&mut s, 0, true);
    assert!(engine.mouse_mode());
    assert_eq!(
        engine.handle(&mut s, 1, "buttonA", Down),
        [Effect::Click(false, true)]
    );
    assert_eq!(
        engine.handle(&mut s, 2, "dpadLeft", Down),
        [Effect::Move(-21, 0)]
    );
    assert_eq!(engine.next_deadline_ms(), Some(18));
    assert_eq!(engine.advance(&mut s, 18), [Effect::Move(-21, 0)]);
    assert!(engine.handle(&mut s, 20, "dpadLeft", Up).is_empty());
    assert_eq!(engine.cancel(&mut s, 25), [Effect::Click(false, false)]);
    assert_eq!(engine.next_deadline_ms(), None);
    assert!(!engine.mouse_mode());
}

#[test]
fn rapid_delete_has_an_initial_delay_and_does_not_replay_missed_ticks() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    s.profile_mut()
        .bindings
        .insert("buttonB".into(), single(Action::RapidDelete));
    assert_eq!(engine.handle(&mut s, 0, "buttonB", Down), tap("Backspace"));
    assert!(engine.advance(&mut s, 349).is_empty());
    assert_eq!(engine.advance(&mut s, 350), tap("Backspace"));
    assert_eq!(engine.next_deadline_ms(), Some(410));
    assert_eq!(engine.advance(&mut s, 60_000), tap("Backspace"));
    assert!(engine.handle(&mut s, 60_001, "buttonB", Cancel).is_empty());
    assert!(engine.advance(&mut s, 61_000).is_empty());
}

#[test]
fn macro_uses_post_step_delays_and_cancel_discards_remaining_work() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    let phrase = s.phrases[0].clone();
    s.macros.push(Macro {
        tags: vec![],
        id: "demo".into(),
        name: "示例".into(),
        steps: vec![
            Step {
                action: Action::PhraseEnglish(phrase.id),
                delay_ms: 100,
            },
            Step {
                action: Action::ShowDesktop,
                delay_ms: 0,
            },
            Step {
                action: Action::ScrollUp,
                delay_ms: 0,
            },
        ],
    });
    s.validate().unwrap();
    let action = Action::Macro("demo".into());
    assert_eq!(
        engine.run(&mut s, 0, action.clone()),
        [Effect::Text(phrase.english_text)]
    );
    assert!(engine.advance(&mut s, 99).is_empty());
    assert_eq!(
        engine.advance(&mut s, 100),
        [
            shortcut("Win+D", true),
            shortcut("Win+D", false),
            Effect::Scroll(1)
        ]
    );
    engine.run(&mut s, 200, action);
    engine.cancel(&mut s, 250);
    assert!(engine.advance(&mut s, 400).is_empty());
}

#[test]
fn overview_deadline_preserves_an_unrelated_release_across_profile_changes() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    s.profile_mut()
        .bindings
        .insert("buttonA".into(), single(Action::Shortcut("F8".into())));
    s.current_mut().globals.insert(
        "dpadUp".into(),
        Binding {
            single: Action::Overview,
            double: Action::ScrollUp,
            ..Binding::default()
        },
    );
    assert_eq!(
        engine.handle(&mut s, 0, "buttonA", Down),
        [shortcut("F8", true)]
    );
    assert!(engine.handle(&mut s, 1, "dpadUp", Down).is_empty());
    assert!(engine.handle(&mut s, 5, "dpadUp", Up).is_empty());
    assert_eq!(engine.next_deadline_ms(), Some(305));
    assert!(s.activate_app("ChatGPT.exe"));
    assert_eq!(
        engine.handle(&mut s, 305, "buttonA", Up),
        [Effect::Overview, shortcut("F8", false)]
    );
    assert!(engine.cancel(&mut s, 306).is_empty());
}

#[test]
fn toggling_overview_keeps_voice_motion_and_drag_until_physical_release() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    let r = s.current_mut();
    r.mouse_speed = 12;
    r.remote_mic = false;
    r.set_voice_toggle(false);
    let voice = r.voice_shortcut.clone();
    r.globals.insert("dpadUp".into(), single(Action::Overview));
    engine.set_mouse_mode(&mut s, 0, true);
    assert_eq!(
        engine.handle(&mut s, 1, "options", Down),
        [Effect::Voice(true), shortcut(&voice, true)]
    );
    assert_eq!(
        engine.handle(&mut s, 2, "buttonB", Down),
        [Effect::Click(true, true)]
    );
    assert_eq!(
        engine.handle(&mut s, 3, "dpadLeft", Down),
        [Effect::Move(-12, 0)]
    );
    for t in [4, 6] {
        assert_eq!(engine.handle(&mut s, t, "dpadUp", Down), [Effect::Overview]);
        assert!(engine.handle(&mut s, t + 1, "dpadUp", Up).is_empty());
        assert!(engine.voice_active() && engine.mouse_mode());
    }
    assert_eq!(engine.advance(&mut s, 19), [Effect::Move(-12, 0)]);
    assert!(engine.handle(&mut s, 20, "dpadLeft", Up).is_empty());
    assert_eq!(
        engine.handle(&mut s, 21, "buttonB", Cancel),
        [Effect::Click(true, false)]
    );
    assert_eq!(
        engine.handle(&mut s, 22, "options", Up),
        [
            Effect::Voice(false),
            shortcut(&voice, false),
            Effect::VoiceStopped(None)
        ]
    );
    assert_eq!(engine.next_deadline_ms(), None);
    assert!(engine.cancel(&mut s, 23).is_empty());
}

#[test]
fn global_and_mode_switch_actions_preempt_mouse_directions_and_clicks() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    s.current_mut().mouse_speed = 15;
    s.current_mut()
        .globals
        .insert("dpadUp".into(), single(Action::Overview));
    s.profile_mut()
        .bindings
        .insert("buttonA".into(), single(Action::MouseMode));
    engine.set_mouse_mode(&mut s, 0, true);
    assert_eq!(engine.handle(&mut s, 1, "dpadUp", Down), [Effect::Overview]);
    assert_eq!(
        engine.handle(&mut s, 2, "dpadLeft", Down),
        [Effect::Move(-15, 0)]
    );
    assert_eq!(
        engine.handle(&mut s, 3, "buttonB", Down),
        [Effect::Click(true, true)]
    );
    assert_eq!(
        engine.handle(&mut s, 4, "buttonA", Down),
        [Effect::Click(true, false)]
    );
    assert!(!engine.mouse_mode());
    assert_eq!(engine.next_deadline_ms(), None);
    s.selected_remote = remotes()[1].id.clone();
    assert_eq!(s.current().mouse_speed, 21);
    assert!(engine.handle(&mut s, 6, "buttonA", Up).is_empty());
}

#[test]
fn custom_mouse_mapping_survives_edits_until_release() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    s.current_mut().mouse_left = "rightShoulder".into();
    s.current_mut().mouse_right.clear();
    s.validate().unwrap();
    engine.set_mouse_mode(&mut s, 0, true);
    assert_eq!(
        engine.handle(&mut s, 10, "rightShoulder", Down),
        [Effect::Click(false, true)]
    );
    let remote = s.remote();
    let current = s.current_mut();
    current
        .globals
        .insert("rightShoulder".into(), single(Action::Mute));
    current.clear_mouse_conflicts(remote);
    assert!(current.mouse_left.is_empty());
    assert_eq!(
        engine.handle(&mut s, 12, "rightShoulder", Up),
        [Effect::Click(false, false)]
    );
    assert_eq!(
        engine.handle(&mut s, 14, "rightShoulder", Down),
        tap("Mute")
    );
}

#[test]
fn nested_macro_keeps_phrase_snapshot_and_child_final_delay() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    let phrase = s.phrases[0].clone();
    s.macros.splice(
        0..0,
        [
            Macro {
                tags: vec![],
                id: "child".into(),
                name: "子动作".into(),
                steps: vec![Step {
                    action: Action::Phrase(phrase.id),
                    delay_ms: 60,
                }],
            },
            Macro {
                tags: vec![],
                id: "parent".into(),
                name: "父动作".into(),
                steps: vec![
                    Step {
                        action: Action::Macro("child".into()),
                        delay_ms: 15,
                    },
                    Step {
                        action: Action::Macro("child".into()),
                        delay_ms: 10,
                    },
                    Step {
                        action: Action::Text("完成".into()),
                        delay_ms: 0,
                    },
                ],
            },
        ],
    );
    s.validate().unwrap();
    let action = Action::Macro("parent".into());
    assert_eq!(
        engine.run(&mut s, 25, action.clone()),
        [Effect::Text(phrase.text.clone())]
    );
    s.phrases[0].text = "已重新编辑".into();
    s.macros[0].steps.clear();
    assert_eq!(engine.next_deadline_ms(), Some(100));
    assert_eq!(engine.advance(&mut s, 100), [Effect::Text(phrase.text)]);
    assert_eq!(engine.advance(&mut s, 170), [Effect::Text("完成".into())]);
    s.macros[0].steps.push(Step {
        action: action.clone(),
        delay_ms: 0,
    });
    assert!(s.validate().unwrap_err().contains("循环"));
    assert!(engine.run(&mut s, 200, action).is_empty());
    assert_eq!(engine.next_deadline_ms(), None);
}

#[test]
fn expanded_macro_budget_counts_child_invocations() {
    let mut s = Settings::default();
    s.macros[0].steps = vec![
        Step {
            action: Action::ScrollDown,
            delay_ms: 0
        };
        49
    ];
    let child_id = s.macros[0].id.clone();
    s.macros[1].steps = vec![
        Step {
            action: Action::Macro(child_id),
            delay_ms: 1
        };
        2
    ];
    s.validate().unwrap();
    s.macros[0].steps.push(Step {
        action: Action::ScrollUp,
        delay_ms: 0,
    });
    assert!(s.validate().unwrap_err().contains("100"));
}

#[test]
fn switching_modes_keeps_dictation_and_delayed_steps_running() {
    let mut s = Settings::default();
    s.current_mut().set_voice_toggle(false);
    let mut engine = Engine::default();
    let hotkey = s.current().voice_shortcut.clone();
    assert_eq!(
        engine.handle(&mut s, 0, "options", Down),
        [Effect::Voice(true), shortcut(&hotkey, true)]
    );
    assert!(engine.set_mouse_mode(&mut s, 1, true).is_empty());
    assert!(engine.voice_active());
    assert_eq!(
        engine.handle(&mut s, 100, "options", Up),
        [
            Effect::Voice(false),
            shortcut(&hotkey, false),
            Effect::VoiceStopped(None)
        ]
    );
    let id = s.macros[0].id.clone();
    s.macros[0].steps = vec![
        Step {
            action: Action::ScrollUp,
            delay_ms: 80,
        },
        Step {
            action: Action::ScrollDown,
            delay_ms: 0,
        },
    ];
    assert_eq!(
        engine.run(&mut s, 150, Action::Macro(id)),
        [Effect::Scroll(1)]
    );
    assert!(engine.set_mouse_mode(&mut s, 160, false).is_empty());
    assert_eq!(engine.advance(&mut s, 230), [Effect::Scroll(-1)]);
}

#[test]
fn mode_button_and_reconnect_release_drag_without_resuming_movement() {
    for remote in remotes() {
        let mut s = Settings {
            selected_remote: remote.id.clone(),
            ..Settings::default()
        };
        let mut e = Engine::default();
        assert!(!e.mouse_mode());
        e.set_mouse_mode(&mut s, 0, true);
        assert_eq!(
            e.handle(&mut s, 1, "buttonA", Down),
            [Effect::Click(false, true)]
        );
        assert_eq!(
            e.handle(&mut s, 2, "dpadRight", Down),
            [Effect::Move(21, 0)]
        );
        assert_eq!(e.disconnect(&mut s, 3), [Effect::Click(false, false)]);
        assert!(e.mouse_mode());
        assert!(e.advance(&mut s, 100).is_empty());
        assert_eq!(
            e.handle(&mut s, 101, "buttonA", Down),
            [Effect::Click(false, true)]
        );
        assert_eq!(
            e.set_mouse_mode(&mut s, 102, false),
            [Effect::Click(false, false)]
        );
        assert!(e.handle(&mut s, 103, "buttonA", Up).is_empty());
        assert!(!e.mouse_mode());
        e.set_mouse_mode(&mut s, 110, true);
        s.mapping_enabled = false;
        assert!(e.advance(&mut s, 120).is_empty());
        assert!(!e.mouse_mode());
        s.mapping_enabled = true;
        // Use an immediate binding to isolate mode routing from the
        // built-in profiles' double-tap delay.
        s.profile_mut()
            .bindings
            .insert("dpadRight".into(), single(Action::Shortcut("Right".into())));
        assert_eq!(
            e.handle(&mut s, 130, "dpadRight", Down),
            [shortcut("Right", true)]
        );
    }
}

#[test]
fn repeated_switch_key_does_not_reenter_mouse_mode() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    s.profile_mut()
        .bindings
        .insert("dpadRight".into(), single(Action::MouseMode));
    engine.handle(&mut s, 0, "dpadRight", Down);
    assert!(engine.mouse_mode());
    assert!(engine.handle(&mut s, 10, "dpadRight", Down).is_empty());
    assert!(engine.mouse_mode());
    assert!(engine.handle(&mut s, 15, "dpadRight", Up).is_empty());
    engine.handle(&mut s, 25, "dpadRight", Down);
    assert!(!engine.mouse_mode());
    assert_eq!(s.stats.presses, 2);
}

#[test]
fn long_rapid_delete_coalesces_first_delayed_tick_and_respects_explicit_long() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    let key = "buttonB";
    s.profile_mut().bindings.insert(
        key.into(),
        Binding {
            single: Action::RapidDelete,
            double: Action::ScrollDown,
            long: Action::Disabled,
        },
    );
    assert!(engine.handle(&mut s, 0, key, Down).is_empty());
    assert!(engine.advance(&mut s, 549).is_empty());
    assert_eq!(engine.advance(&mut s, 3000), tap("Backspace"));
    assert_eq!(engine.next_deadline_ms(), Some(3060));
    assert_eq!(engine.advance(&mut s, 3060), tap("Backspace"));
    assert!(engine.handle(&mut s, 3090, key, Up).is_empty());
    assert_eq!(engine.next_deadline_ms(), None);
    s.profile_mut().bindings.get_mut(key).unwrap().long = Action::ScrollUp;
    engine.handle(&mut s, 3200, key, Down);
    assert_eq!(engine.advance(&mut s, 3750), [Effect::Scroll(1)]);
    assert!(engine.handle(&mut s, 4000, key, Up).is_empty());
    assert_eq!(engine.next_deadline_ms(), None);
}

#[test]
fn mouse_diagonals_share_one_clock_and_releases_never_move_the_pointer() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    engine.set_mouse_mode(&mut s, 0, true);
    assert_eq!(
        engine.handle(&mut s, 1, "dpadLeft", Down),
        [Effect::Move(-21, 0)]
    );
    assert!(engine.handle(&mut s, 2, "dpadUp", Down).is_empty());
    assert_eq!(engine.advance(&mut s, 17), [Effect::Move(-15, -15)]);
    assert!(engine.handle(&mut s, 18, "dpadUp", Up).is_empty());
    assert!(engine.handle(&mut s, 19, "dpadRight", Down).is_empty());
    assert!(engine.advance(&mut s, 33).is_empty());
    assert!(engine.handle(&mut s, 34, "dpadLeft", Cancel).is_empty());
    assert_eq!(engine.advance(&mut s, 49), [Effect::Move(21, 0)]);
    assert!(engine.handle(&mut s, 50, "dpadRight", Up).is_empty());
    assert_eq!(engine.next_deadline_ms(), None);
}

#[test]
fn interactive_panel_releases_drag_cancels_voice_and_stops_delayed_steps() {
    let mut s = Settings::default();
    let mut engine = Engine::default();
    engine.set_mouse_mode(&mut s, 0, true);
    s.macros[0].steps = vec![
        Step {
            action: Action::ScrollDown,
            delay_ms: 700,
        },
        Step {
            action: Action::ScrollUp,
            delay_ms: 0,
        },
    ];
    let id = s.macros[0].id.clone();
    assert_eq!(
        engine.run(&mut s, 0, Action::Macro(id)),
        [Effect::Scroll(-1)]
    );
    assert_eq!(
        engine.handle(&mut s, 1, "buttonA", Down),
        [Effect::Click(false, true)]
    );
    engine.handle(&mut s, 2, "options", Down);
    s.current_mut().globals.insert(
        "power".into(),
        Binding {
            long: Action::PhrasePad,
            ..Binding::default()
        },
    );
    assert!(engine.handle(&mut s, 3, "power", Down).is_empty());
    assert_eq!(
        engine.advance(&mut s, 5000),
        [
            Effect::Voice(false),
            shortcut("Ctrl+Alt+V", false),
            Effect::Click(false, false),
            Effect::PhrasePad,
        ]
    );
    assert!(engine.mouse_mode());
    assert!(!engine.voice_active());
    assert_eq!(engine.next_deadline_ms(), None);
    assert!(engine.handle(&mut s, 5001, "buttonA", Up).is_empty());
    assert!(engine.handle(&mut s, 5002, "power", Up).is_empty());
}

#[test]
fn native_mode_rejects_late_panel_results_and_macro_runs() {
    let mut s = Settings {
        mapping_enabled: false,
        ..Settings::default()
    };
    let mut engine = Engine::default();
    let id = s.macros[0].id.clone();
    assert!(
        engine
            .run(&mut s, 0, Action::Text("late".into()))
            .is_empty()
    );
    assert!(engine.run(&mut s, 1, Action::Macro(id)).is_empty());
    assert_eq!(engine.next_deadline_ms(), None);
}
