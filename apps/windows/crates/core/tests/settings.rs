use rcharness_core::model::*;
use std::fs;

#[test]
fn invalid_foreign_and_oversized_imports_do_not_reach_current_profile() {
    let mut s = Settings::default();
    let mut data = serde_json::to_value(&s).unwrap();
    data["version"] = 42.into();
    assert!(Settings::from_json(&data.to_string()).is_err());
    assert!(Settings::from_json(&" ".repeat(8 * 1024 * 1024 + 1)).is_err());

    s.selected_remote = "apple-siri-remote-2".into();
    assert!(s.validate().is_err());
    s.selected_remote = remotes()[0].id.clone();
    s.current_mut().active_profile = "unknown".into();
    assert!(s.validate().is_err());
}

#[test]
fn references_cannot_outlive_their_targets_even_in_disabled_apps_and_macros() {
    let mut s = Settings::default();
    s.apps[0].enabled = false;
    s.apps[0]
        .profiles
        .insert(s.selected_remote.clone(), "deleted".into());
    assert!(s.validate().is_err());
    s.apps[0].profiles.clear();
    s.macros.insert(
        0,
        Macro {
            tags: vec![],
            id: "first".into(),
            name: "发送".into(),
            steps: vec![Step {
                action: Action::Phrase(s.phrases[0].id.clone()),
                delay_ms: 25,
            }],
        },
    );
    s.validate().unwrap();
    s.phrase_pad.clear();
    s.phrases.remove(0);
    assert!(s.validate().is_err());
    s.macros[0].steps[0].action = Action::Macro("first".into());
    assert!(s.validate().is_err());
    s.macros[0].steps[0].action = Action::Text("one".into());
    s.macros[0].steps[0].delay_ms = 60_001;
    assert!(s.validate().is_err());
    s.macros[0].steps[0].delay_ms = 60_000;
    s.validate().unwrap();
}

#[test]
fn remote_mic_requires_a_target_and_respects_device_capabilities() {
    let mut s = Settings::default();
    s.current_mut().remote_mic = true;
    assert!(s.validate().is_err());
    s.current_mut().audio_device = "Test virtual cable".into();
    s.validate().unwrap();
    s.current_mut().voice_toggle = true;
    assert!(s.validate().is_err());
    s.current_mut().voice_toggle = false;

    s.selected_remote = "google-g9n9n".into();
    let google = s.current_mut();
    google.remote_mic = true;
    google.voice_toggle = true;
    google.audio_device = "Test virtual cable".into();
    s.validate().unwrap();
    s.current_mut()
        .globals
        .insert("options".into(), Binding::default());
    assert!(s.validate().is_err());
    s.current_mut().globals.remove("options");
    s.selected_remote = "g10s-pro-bt".into();
    s.current_mut().remote_mic = true;
    s.current_mut().audio_device = "Test virtual cable".into();
    assert!(s.validate().is_err());
}

#[test]
fn shortcuts_and_application_names_are_validated_before_dispatch() {
    for keys in ["Ctrl+Alt+V", "Ctrl", "win+shift+s", "F24", "PageUp", "Esc"] {
        assert!(valid_shortcut(keys), "{keys}");
    }
    for keys in [
        "Ctrl+Ctrl+A",
        "Ctrl+",
        "A+B",
        "A+Ctrl",
        "Delete+X",
        "F25",
        "Unknown",
    ] {
        assert!(!valid_shortcut(keys), "{keys}");
    }
    assert!(valid_exe("My Editor.EXE"));
    for exe in [
        "exe",
        ".exe",
        "../bad.exe",
        r"C:\Editor.exe",
        "foo:bar.exe",
        "app.exe --arg",
        "setup.cmd",
    ] {
        assert!(!valid_exe(exe), "{exe}");
    }
}

#[test]
fn atomic_save_keeps_recovery_copy_through_invalid_and_repeated_writes() {
    let dir = std::env::temp_dir().join(format!("rcharness-core-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("state.json");
    let before = Settings::default();
    before.save(&path).unwrap();
    let mut next = before.clone();
    next.theme = "dark".into();
    next.save(&path).unwrap();
    next.save(&path).unwrap();
    assert_eq!(Settings::restore(&path).unwrap(), before);
    let mut invalid = next.clone();
    invalid.current_mut().profiles.clear();
    assert!(invalid.save(&path).is_err());
    assert_eq!(Settings::load(&path).unwrap(), next);
    fs::write(&path, "{").unwrap();
    assert!(Settings::load(&path).is_err());
    next.save(&path).unwrap();
    assert_eq!(Settings::restore(&path).unwrap(), before);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pad_can_share_one_phrase_but_cannot_use_unrelated_inputs_or_deleted_ids() {
    let mut s = Settings::default();
    assert_eq!(s.phrase_pad.len(), 5);
    let id = s.phrases[0].id.clone();
    s.phrase_pad.insert("buttonA".into(), id.clone());
    s.validate().unwrap();
    s.phrase_pad.insert("home".into(), id);
    assert!(s.validate().is_err());
    s.phrase_pad.remove("home");
    s.phrases.remove(0);
    assert!(s.validate().is_err());
}
