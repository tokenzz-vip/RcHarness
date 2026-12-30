use rcharness_core::model::*;

#[test]
fn initial_assignments_follow_the_recommended_pad_instead_of_library_order() {
    let settings = Settings::default();
    let names = PAD_KEYS.map(|k| {
        settings
            .phrases
            .iter()
            .find(|p| p.id == settings.phrase_pad[k])
            .unwrap()
            .title
            .as_str()
    });
    assert_eq!(
        names,
        ["继续执行", "检查结果", "解释一下", "修复问题", "确认方案"]
    );
}

#[test]
fn prefixes_change_labels_without_renaming_the_profile() {
    let mut s = Settings {
        show_prefix: true,
        ..Settings::default()
    };
    for (remote, prefix) in remotes().iter().zip(["RC1-", "RC3-", "G9N-", "G10-"]) {
        s.selected_remote = remote.id.clone();
        assert_eq!(s.profile_prefix(), prefix);
        assert_eq!(s.profile_label(s.profile()), format!("{prefix}默认方案"));
        s.show_prefix = false;
        assert_eq!(s.profile_prefix(), "");
        assert_eq!(s.profile_label(s.profile()), "默认方案");
        s.show_prefix = true;
        assert_eq!(s.profile().name, "默认方案");
    }
}

#[test]
fn input_and_action_labels_distinguish_keys_from_their_assigned_actions() {
    assert_eq!(key_name("buttonY"), "自定义键");
    assert_eq!(key_name("power"), "电源键");
    assert_eq!(key_name("options"), "语音键");
    assert_eq!(key_name("mute"), "静音");
    assert_eq!(Action::Mute.label(), "系统静音");
    assert_eq!(Action::SwitchApp.label(), "切换应用 (Alt+Tab)");
    assert_eq!(Action::Switcher.label(), "打开运行中的应用列表");
}

#[test]
fn back_key_sends_escape_on_g10_with_a_dedicated_delete_key() {
    let mut s = Settings::default();
    for remote in remotes() {
        s.selected_remote = remote.id.clone();
        assert_eq!(
            s.effective_binding("buttonB").single,
            Action::Shortcut(if remote.is_g10() { "Esc" } else { "Backspace" }.into())
        );
    }
}

#[test]
fn moving_global_keeps_gestures_and_clears_mouse_conflicts() {
    let mut s = Settings::default();
    let old = s.effective_binding("power");
    assert!(!s.move_global("power", "home"));
    assert!(s.move_global("power", "buttonB"));
    assert_eq!(s.effective_binding("buttonB"), old);
    assert!(s.current().mouse_right.is_empty());
    assert!(s.move_global("buttonB", "power"));
    assert_eq!(s.effective_binding("power"), old);
    s.validate().unwrap();
}
