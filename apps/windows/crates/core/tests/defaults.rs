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
        assert!(s.profile_label(s.profile()).starts_with(prefix));
        assert_eq!(s.profile().name, "默认方案");
    }
}

#[test]
fn back_key_preserves_the_family_specific_default() {
    let mut s = Settings::default();
    for remote in remotes() {
        s.selected_remote = remote.id.clone();
        let key = if remote.id == "g10s-pro-bt" {
            "Esc"
        } else {
            "Backspace"
        };
        assert_eq!(
            s.effective_binding("buttonB").single,
            Action::Shortcut(key.into())
        );
    }
}

#[test]
fn moving_global_to_a_single_button_and_back_preserves_dormant_gestures() {
    let mut s = Settings {
        selected_remote: "g10s-pro-bt".into(),
        ..Settings::default()
    };
    let old = s.effective_binding("power");
    assert!(!s.move_global("power", "home"));
    assert!(s.move_global("power", "buttonB"));
    assert_eq!(s.effective_binding("buttonB").long, Action::Disabled);
    assert!(s.current().mouse_right.is_empty());
    assert!(s.move_global("buttonB", "power"));
    assert_eq!(s.effective_binding("power"), old);
    s.validate().unwrap();
}
