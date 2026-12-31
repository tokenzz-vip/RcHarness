use rcharness_core::model::*;
use std::fs;

#[test]
fn wechat_sync_defaults_to_the_remote_ctrl_alt_toggle_and_preserves_overrides() {
    let mut s = Settings {
        selected_remote: "google-g9n9n".into(),
        ..Settings::default()
    };
    let r = s.current_mut();
    r.voice_shortcut = "Ctrl+Alt".into();
    assert!(!r.sync_wechat());
    r.remote_mic = true;
    r.audio_device = "Test cable".into();
    assert!(r.sync_wechat());
    r.voice_shortcut = " ALT + Control ".into();
    assert!(r.sync_wechat());
    r.voice_shortcut = "LAlt+LCtrl".into();
    assert!(r.sync_wechat());
    r.voice_shortcut = "RCtrl+RAlt".into();
    assert!(!r.sync_wechat());
    r.voice_shortcut = "LCtrl+LAlt".into();
    assert!(r.sync_wechat());
    r.wechat_tap_sync = Some(false);
    assert!(!r.sync_wechat());
    r.wechat_tap_sync = None;
    r.voice_shortcut = "Ctrl+Alt+V".into();
    assert!(!r.sync_wechat());
    r.wechat_tap_sync = Some(true);
    r.set_voice_toggle(false);
    assert!(!r.sync_wechat());
    r.set_voice_toggle(true);
    assert!(
        Settings::from_json(&serde_json::to_string(&s).unwrap())
            .unwrap()
            .current()
            .sync_wechat()
    );
}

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
    s.selected_remote = G10_ID.into();
    s.validate().unwrap();
    s.current_mut().set_voice_toggle(false);
    assert!(s.validate().is_err());
    s.current_mut().remote_mic = true;
    s.current_mut().audio_device = "Test virtual cable".into();
    assert!(s.validate().is_err());
    s.current_mut().set_voice_toggle(true);
    s.validate().unwrap();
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
fn voice_picker_accepts_only_distinct_sided_modifiers_for_sided_chords() {
    for first in VOICE_MODIFIER_KEYS {
        assert!(valid_shortcut(first));
        for second in VOICE_MODIFIER_KEYS {
            let chord = format!(" {first} + {} ", second.to_ascii_lowercase());
            assert_eq!(valid_shortcut(&chord), first != second, "{chord}");
        }
    }
    for invalid in [
        "LCtrl+RShift",
        "RShift+LCtrl",
        "LCtrl+Alt",
        "Ctrl+RAlt",
        "LWin+RWin+LAlt",
        "RAlt+LWin+Z",
        "Ctrl+LCtrl+RAlt",
        "LAlt+",
    ] {
        assert!(!valid_shortcut(invalid), "{invalid}");
    }
    let mut s = Settings {
        selected_remote: G10_ID.into(),
        ..Settings::default()
    };
    s.current_mut().set_voice_shortcut("LWin+RWin".into());
    let loaded = Settings::from_json(&s.to_json().unwrap()).unwrap();
    assert_eq!(loaded.current().voice_shortcut, "LWin+RWin");
    assert_eq!(
        loaded.current().alternate_voice_shortcut.as_deref(),
        Some("Ctrl+Alt+V")
    );
}

#[test]
fn keyboard_picker_accepts_keypad_chords_and_standalone_sided_modifiers() {
    for key in [
        "LCtrl", "RCtrl", "LShift", "RShift", "LAlt", "RAlt", "LWin", "RWin",
    ] {
        assert!(valid_shortcut(key));
        assert!(!valid_shortcut(&format!("Ctrl+{key}")));
        assert!(!valid_shortcut(&format!("{key}+V")));
    }
    for key in [
        "CapsLock",
        "Help",
        "NumClear",
        "NumEquals",
        "NumDivide",
        "NumMultiply",
        "NumSubtract",
        "NumAdd",
        "NumDecimal",
        "NumEnter",
    ] {
        assert!(valid_shortcut(key));
        assert!(valid_shortcut(&format!("Ctrl+Alt+{key}")));
    }
    for digit in 0..=9 {
        assert!(valid_shortcut(&format!("Shift+num{digit}")));
    }
    assert!(valid_shortcut("Control+Shift"));
    for key in [
        "Num",
        "Num10",
        "Num00",
        "NumA",
        "Num1+Z",
        "Num+",
        "Fn",
        "Fn+V",
        "Ctrl+Control",
    ] {
        assert!(!valid_shortcut(key), "{key}");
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

#[test]
fn xiaomi_tap_only_migrates_for_the_remote_mic_including_inactive_models() {
    for mic in [false, true] {
        let mut s = Settings::default();
        let expected = ["xiaomi-rc001", "xiaomi-rc003-ms"];
        for id in expected {
            s.selected_remote = id.into();
            assert!(!s.remote().supports_mic_toggle() && s.remote().supports_voice_hold());
            let r = s.current_mut();
            r.audio_device = "Test cable".into();
            r.remote_mic = mic;
            r.set_voice_toggle(true);
            r.voice_shortcut = "LAlt+LCtrl".into();
            r.alternate_voice_shortcut = (id == "xiaomi-rc003-ms").then(|| "RCtrl".into());
            assert_eq!(s.validate().is_err(), mic);
        }
        let raw = serde_json::to_string(&s).unwrap();
        let restored = Settings::from_json(&raw).unwrap();
        assert_eq!(
            restored.remotes["xiaomi-rc003-ms"].voice_shortcut,
            if mic { "RCtrl" } else { "LAlt+LCtrl" }
        );
        assert_eq!(
            restored.remotes["xiaomi-rc001"].voice_shortcut,
            "LAlt+LCtrl"
        );
        for id in expected {
            s.remotes.get_mut(id).unwrap().set_voice_toggle(!mic);
        }
        assert_eq!(restored, s);
        assert_eq!(
            Settings::from_json(&restored.to_json().unwrap()).unwrap(),
            s
        );
    }
}

#[test]
fn changing_microphones_preserves_per_mode_shortcuts_and_only_drops_unavailable_tap() {
    let mut settings = Settings::default();
    for id in ["xiaomi-rc001", "xiaomi-rc003-ms", "google-g9n9n", G10_ID] {
        settings.selected_remote = id.into();
        let remote = settings.remote();
        let tap_on_remote = remote.supports_mic_toggle();
        assert!(remote.voice_tap_available(false));
        assert_eq!(settings.voice_tap_enabled(), tap_on_remote);
        let r = settings.current_mut();
        r.audio_device = "Test cable".into();
        r.set_voice_toggle(false);
        r.set_voice_shortcut("RCtrl".into());
        r.set_voice_toggle(true);
        r.set_voice_shortcut("LCtrl+LAlt".into());
        assert!(settings.voice_tap_enabled());
        assert!(!settings.current().sync_wechat());
        settings.set_remote_microphone(true);
        assert_eq!(settings.voice_tap_enabled(), tap_on_remote);
        assert_eq!(settings.current().sync_wechat(), tap_on_remote);
        assert_eq!(settings.current().voice_shortcut_for(false), "RCtrl");
        assert_eq!(settings.current().voice_shortcut_for(true), "LCtrl+LAlt");
        settings = Settings::from_json(&settings.to_json().unwrap()).unwrap();
        settings.set_remote_microphone(false);
        assert_eq!(settings.voice_tap_enabled(), tap_on_remote);
        settings.current_mut().set_voice_toggle(true);
        assert_eq!(settings.current().voice_shortcut, "LCtrl+LAlt");
        settings.validate().unwrap();
    }
}

#[test]
fn xiaomi_migration_archives_original_settings_before_first_save() {
    let dir = std::env::temp_dir().join(format!("rcharness-voice-upgrade-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("settings.json");
    let mut legacy = Settings::default();
    legacy.current_mut().audio_device = "Test cable".into();
    legacy.current_mut().remote_mic = true;
    legacy.current_mut().set_voice_shortcut("RCtrl".into());
    legacy.current_mut().set_voice_toggle(true);
    let raw = serde_json::to_string(&legacy).unwrap();
    fs::write(&path, &raw).unwrap();
    let next = Settings::load(&path).unwrap();
    assert_eq!(next.current().voice_shortcut, "RCtrl");
    assert!(!next.current().voice_toggle);
    next.save(&path).unwrap();
    assert_eq!(
        fs::read_to_string(path.with_extension("before-voice.json")).unwrap(),
        raw
    );
    assert_eq!(Settings::load(&path).unwrap(), next);
    next.save(&path).unwrap();
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn voice_modes_keep_separate_shortcuts_and_upgrade_the_legacy_shared_value() {
    let mut s = Settings {
        selected_remote: "google-g9n9n".into(),
        ..Settings::default()
    };
    let r = s.current_mut();
    r.set_voice_toggle(false);
    r.voice_shortcut = "Ctrl+Q".into();
    let mut s = Settings::from_json(&s.to_json().unwrap()).unwrap();
    let r = s.current_mut();
    r.set_voice_toggle(true);
    assert_eq!(r.voice_shortcut, "Ctrl+Q");
    r.set_voice_shortcut("Alt+P".into());
    r.set_voice_toggle(false);
    assert_eq!(r.voice_shortcut, "Ctrl+Q");
    r.set_voice_shortcut("F14".into());
    let mut s = Settings::from_json(&s.to_json().unwrap()).unwrap();
    let r = s.current_mut();
    r.set_voice_toggle(true);
    assert_eq!(r.voice_shortcut, "Alt+P");
    r.set_voice_toggle(false);
    assert_eq!(r.voice_shortcut, "F14");
    r.alternate_voice_shortcut = Some("Ctrl+invalid".into());
    assert!(s.validate().is_err());
}

#[test]
fn only_the_four_supported_remotes_can_be_selected_or_imported() {
    let mut s = Settings::default();
    assert_eq!(s.remotes.len(), 4);
    for model in ["xiaomi-rc001", "xiaomi-rc003-ms", "google-g9n9n", G10_ID] {
        assert!(s.remotes.contains_key(model));
    }
    for generation in [2, 3, 4] {
        let id = format!("apple-siri-remote-{generation}");
        let mut imported = s.clone();
        imported.remotes.insert(id.clone(), s.current().clone());
        assert!(imported.validate().is_err());
        s.selected_remote = id;
        assert!(s.validate().is_err());
        s.selected_remote = "xiaomi-rc001".into();
    }
}

#[test]
fn three_model_files_gain_only_g10_defaults_and_keep_active_mapping_and_statistics() {
    let mut original = Settings {
        setup_done: true,
        selected_remote: "google-g9n9n".into(),
        ..Settings::default()
    };
    original.profile_mut().name = "我的映射".into();
    original.stats.by_key.insert("pageUp".into(), 1);
    original.stats.presses = 1;
    original
        .stats
        .days
        .entry(740000)
        .or_default()
        .by_key
        .insert("playPause".into(), 1);
    let mut legacy = original.clone();
    legacy.remotes.remove(G10_ID);
    for app in &mut legacy.apps {
        app.profiles.remove(G10_ID);
    }
    assert!(legacy.validate().is_err());
    let value = serde_json::to_string(&legacy).unwrap();
    let migrated = Settings::from_json(&value).unwrap();
    assert_eq!(migrated, original);
    assert!(migrated.to_json().unwrap().contains(G10_ID));
    legacy.selected_remote = "apple-siri-remote-3".into();
    assert!(Settings::from_json(&serde_json::to_string(&legacy).unwrap()).is_err());
    original.stats.by_key.insert("unknown".into(), 1);
    assert!(original.validate().is_err());
}

#[test]
fn upgrading_selected_g10_preserves_mapping_and_archives_original_before_rewrite() {
    let dir = std::env::temp_dir().join(format!("rcharness-legacy-import-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("settings.json");
    let mut legacy = Settings {
        selected_remote: G10_ID.into(),
        setup_done: true,
        ..Settings::default()
    };
    legacy.current_mut().set_voice_toggle(false);
    legacy.current_mut().voice_shortcut = "Alt+P".into();
    legacy.current_mut().alternate_voice_shortcut = Some("Ctrl+J".into());
    legacy.profile_mut().name = "旧版自定义方案".into();
    let raw = serde_json::to_string_pretty(&legacy).unwrap();
    fs::write(&path, &raw).unwrap();
    let next = Settings::load(&path).unwrap();
    assert_eq!(next.selected_remote, G10_ID);
    assert!(next.setup_done);
    assert!(next.mapping_enabled);
    assert_eq!(next.profile().name, "旧版自定义方案");
    assert!(next.current().voice_toggle);
    assert_eq!(next.current().voice_shortcut, "Ctrl+J");
    assert_eq!(
        next.current().alternate_voice_shortcut.as_deref(),
        Some("Alt+P")
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    let old = path.with_extension("before-g10s.json");
    fs::write(&old, "earlier snapshot").unwrap();
    next.save(&path).unwrap();
    assert_eq!(fs::read_to_string(&old).unwrap(), "earlier snapshot");
    assert_eq!(
        fs::read_to_string(path.with_extension("before-g10s-1.json")).unwrap(),
        raw
    );
    assert_eq!(Settings::load(&path).unwrap(), next);
    next.save(&path).unwrap();
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 4);
    fs::remove_dir_all(dir).unwrap();
}
