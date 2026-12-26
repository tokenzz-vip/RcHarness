use rcharness_core::{
    engine::{Effect, Engine},
    gestures::Input::{Down, Up},
    model::*,
};
use std::collections::BTreeSet;

#[test]
fn every_remote_has_six_distinct_profiles_with_tagged_desktop_shortcuts() {
    let mut s = Settings::default();
    let mut referenced = BTreeSet::new();
    for remote in remotes() {
        s.selected_remote = remote.id.clone();
        let chromecast = remote.supports("youtube");
        for (app, up) in [
            ("chatgpt", "Ctrl+Alt+1"),
            ("claude", if chromecast { "Ctrl+O" } else { "Alt+1" }),
            ("cursor", "Ctrl+I"),
            ("deepseek", if chromecast { "Ctrl+O" } else { "Ctrl+K" }),
            ("workbuddy", "Ctrl+Shift+E"),
            ("opencode", "Ctrl+1"),
        ] {
            assert!(s.activate_app(&format!("{app}.exe")));
            let mut engine = Engine::default();
            for (t, input) in [(0, Down), (20, Up), (50, Down)] {
                assert!(engine.handle(&mut s, t, "dpadUp", input).is_empty());
            }
            assert_eq!(
                engine.handle(&mut s, 70, "dpadUp", Up),
                [
                    Effect::Shortcut(up.into(), true),
                    Effect::Shortcut(up.into(), false),
                ]
            );
            assert!(engine.advance(&mut s, 1000).is_empty());
            assert_eq!(s.effective_binding("buttonA").long, Action::PhrasePad);
            assert_eq!(
                s.effective_binding("buttonA").double == Action::Disabled,
                app == "workbuddy"
            );
            for (key, binding) in &s.profile().bindings {
                assert_ne!(key, "options");
                if remote.single_only(key) {
                    assert_eq!(binding.double, Action::Disabled);
                    assert_eq!(binding.long, Action::Disabled);
                }
                for action in [&binding.single, &binding.double, &binding.long] {
                    if let Action::Macro(id) = action {
                        let item = s.macros.iter().find(|item| &item.id == id).unwrap();
                        assert_eq!(item.tags, [app]);
                        referenced.insert(id.clone());
                    }
                }
            }
        }
    }
    for item in s.macros.iter().filter(|item| item.tags != ["general"]) {
        assert!(referenced.contains(&item.id), "{}", item.name);
    }
    s.validate().unwrap();
}

#[test]
fn reset_uses_stable_ids_and_preserves_unrelated_settings_and_deletions() {
    let mut s = Settings::default();
    s.activate_app("Cursor.exe");
    s.profile_mut().name = "我的编辑器".into();
    s.current_mut().voice_shortcut = "Ctrl+J".into();
    s.current_mut().globals.remove("home");
    let id = "win-cursor-new";
    let index = s.macros.iter().position(|m| m.id == id).unwrap();
    let mut replacement = s.macros[index].clone();
    replacement.id = "mine".into();
    s.macros[index].name = "新窗口".into();
    s.macros.insert(0, replacement);
    let expected = s.clone();
    s.profile_mut().bindings.clear();
    let mut s = Settings::from_json(&s.to_json().unwrap()).unwrap();
    assert!(s.profile().bindings.is_empty());
    s.reset_active_profile();
    assert_eq!(s, expected);

    for config in s.remotes.values_mut() {
        for profile in &mut config.profiles {
            if profile.id == "cursor.exe" {
                profile.bindings.remove("buttonA");
            }
        }
    }
    s.macros.retain(|item| item.id != id);
    s.reset_active_profile();
    assert_eq!(
        s.effective_binding("buttonA").double,
        Action::Macro("mine".into())
    );
    s.profile_mut().bindings.clear();
    s.macros.remove(0);
    s.reset_active_profile();
    assert_eq!(s.effective_binding("buttonA").double, Action::Disabled);
    assert!(!s.macros.iter().any(|m| m.id == id));
    s.validate().unwrap();
}

#[test]
fn initial_profile_and_chatgpt_share_presets_but_remain_independently_editable() {
    let mut settings = Settings::default();
    for remote in remotes() {
        settings.selected_remote = remote.id.clone();
        let original = settings.profile().clone();
        settings.profile_mut().bindings.clear();
        settings.activate_app("ChatGPT.exe");
        assert_eq!(settings.profile().bindings, original.bindings);
        settings.activate_app("other.exe");
        assert!(settings.profile().bindings.is_empty());
        settings.reset_active_profile();
        assert_eq!(settings.profile(), &original);
    }
}
