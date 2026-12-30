use rcharness_core::{
    language::{AppLanguage, tr},
    model::{Action, MacroTag, Settings, gesture_titles},
    tr_format,
};

#[test]
fn shared_preferences_fallback_and_system_language() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../shared/fixtures/app-language.json"
    ))
    .unwrap();
    assert_eq!(fixture["version"], 1);
    for case in fixture["cases"].as_array().unwrap() {
        let choice = AppLanguage::parse(case["preference"].as_str().unwrap_or_default());
        let system = case["system"].as_str().unwrap();
        assert_eq!(choice.resolve(system).value(), case["resolved"], "{case}");
    }
}

#[test]
fn selecting_a_language_is_local_and_does_not_change_the_configuration() {
    let dir = std::env::temp_dir().join(format!("rcharness-language-{}", std::process::id()));
    let path = dir.join("settings.json");
    assert_eq!(AppLanguage::load(&path), AppLanguage::System);
    let settings = Settings::default();
    let before = settings.to_json().unwrap();
    for language in [
        AppLanguage::English,
        AppLanguage::Chinese,
        AppLanguage::System,
    ] {
        language.save(&path).unwrap();
        let saved = AppLanguage::load(&path);
        assert_eq!(saved, language);
        saved.apply("en-US");
        let chinese = language == AppLanguage::Chinese;
        assert_eq!(
            tr("设置", "Settings"),
            if chinese { "设置" } else { "Settings" }
        );
        assert_eq!(gesture_titles()[0], if chinese { "单击" } else { "Tap" });
        assert_eq!(
            Action::ShowDesktop.label(),
            if chinese {
                "显示桌面"
            } else {
                "Show desktop"
            }
        );
        let name = "用户输入";
        let output = tr_format!("输入 {name}", "Type {name}");
        assert!(output.ends_with(name));
        let mut profile = settings.current().profiles[0].clone();
        let original = profile.name.clone();
        let displayed = profile.display_name().to_owned();
        assert_eq!(displayed, if chinese { "默认方案" } else { "Default" });
        profile.rename(&displayed);
        assert_eq!(profile.name, original);
        profile.rename("我的方案");
        assert_eq!(profile.display_name(), "我的方案");
        let mut preset = settings.macros[0].clone();
        let label = settings.action_label(&Action::Macro(preset.id.clone()));
        assert_eq!(
            label,
            if chinese {
                "全选并复制"
            } else {
                "Select all and copy"
            }
        );
        preset.name = "我的组合".to_owned();
        assert_eq!(preset.display_name(), "我的组合");
        assert_eq!(settings.to_json().unwrap(), before);
        assert_eq!(Settings::default().to_json().unwrap(), before);
        assert!(!path.exists());
    }
    let mut collision = settings.clone();
    let mut profile = settings.current().profiles[0].clone();
    profile.id = "custom".into();
    profile.name = "Default".into();
    collision.current_mut().profiles.push(profile.clone());
    assert_ne!(
        collision.profile_label(&collision.current().profiles[0]),
        collision.profile_label(&profile)
    );
    let mut item = settings.macros[0].clone();
    item.id = "custom".into();
    item.name = "Select all and copy".into();
    collision.macros.push(item.clone());
    assert_ne!(
        collision.macro_name(&collision.macros[0]),
        collision.macro_name(&item)
    );
    let tag = MacroTag {
        id: "custom".into(),
        name: "General".into(),
    };
    collision.macro_tags.push(tag.clone());
    let general = collision.tags().find(|tag| tag.id == "general").unwrap();
    assert_ne!(collision.tag_name(general), collision.tag_name(&tag));
    std::fs::write(AppLanguage::path(&path), "unknown").unwrap();
    assert_eq!(AppLanguage::load(&path), AppLanguage::System);
    std::fs::remove_dir_all(dir).unwrap();
}
