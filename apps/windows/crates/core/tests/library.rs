use rcharness_core::model::*;

fn example() -> Settings {
    let mut s = Settings::default();
    s.macro_tags.push(MacroTag {
        id: "custom".into(),
        name: "审阅".into(),
    });
    s.macros.push(Macro {
        id: "test".into(),
        name: "示例动作".into(),
        tags: vec!["custom".into(), "cursor".into()],
        steps: vec![Step {
            action: Action::Text("示例".into()),
            delay_ms: 0,
        }],
    });
    s
}

#[test]
fn tags_are_explicit_and_match_any_selected_tag_even_for_disabled_apps() {
    let mut s = example();
    assert_eq!(BUILTIN_TAGS.len(), 7);
    for app in &mut s.apps {
        app.enabled = false;
    }
    let item = s.macros.last().unwrap();
    assert!(item.matches_tags(&[]));
    assert!(item.matches_tags(&["general".into(), "cursor".into()]));
    assert!(!item.matches_tags(&general_tags()));
    s.macro_tags[0].name = "校对".into();
    assert_eq!(Settings::from_json(&s.to_json().unwrap()).unwrap(), s);
    s.macros.last_mut().unwrap().tags.clear();
    let mut legacy = serde_json::to_value(&s).unwrap();
    assert_eq!(Settings::from_json(&legacy.to_string()).unwrap(), s);
    legacy["macros"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("tags");
    let initial = Settings::from_json(&legacy.to_string()).unwrap();
    assert_eq!(initial.macros.last().unwrap().tags, general_tags());
}

#[test]
fn validation_rejects_duplicate_names_ids_and_unknown_tag_assignments() {
    let mut s = example();
    for name in ["", " 通用 ", "ＣＵＲＳＯＲ", "cLaUdE"] {
        s.macro_tags[0].name = name.into();
        assert!(s.validate().is_err());
    }
    s.macro_tags[0].name = "分析".into();
    s.macro_tags.push(MacroTag {
        id: "general".into(),
        name: "内置冲突".into(),
    });
    assert!(s.validate().is_err());
    s.macro_tags.pop();
    s.macros[0].tags = vec!["custom".into(), "custom".into()];
    assert!(s.validate().is_err());
    s.macros[0].tags = vec!["missing".into()];
    assert!(s.validate().is_err());
}

#[test]
fn deleting_a_tag_keeps_macros_and_bindings_and_undo_preserves_later_edits() {
    let mut s = example();
    let mut history = UndoHistory::default();
    let before = s.clone();
    history
        .delete(&mut s, LibraryItem::Tag(0), "", |_| Ok(()))
        .unwrap();
    assert_eq!(s.remotes, before.remotes);
    let item = s.macros.last_mut().unwrap();
    assert_eq!(item.tags, ["cursor"]);
    item.name = "调整后".into();
    item.tags.push("general".into());
    history.undo(&mut s, "", |_| Ok(())).unwrap();
    let item = s.macros.last().unwrap();
    assert_eq!(item.tags, ["custom", "cursor", "general"]);
    assert_eq!(item.name, "调整后");
}

#[test]
fn delete_and_undo_only_publish_changes_after_a_successful_save() {
    let mut s = example();
    let index = s.macros.len() - 1;
    let mut history = UndoHistory::default();
    let before = s.clone();
    assert!(
        history
            .delete(&mut s, LibraryItem::Macro(index), "", |_| Err(
                "磁盘已满".into()
            ))
            .is_err()
    );
    assert_eq!(s, before);
    assert!(history.last_name().is_none());
    history
        .delete(&mut s, LibraryItem::Macro(index), "", |_| Ok(()))
        .unwrap();
    assert!(history.reserves("test"));
    let deleted = s.clone();
    assert!(history.undo(&mut s, "", |_| Err("只读".into())).is_err());
    assert_eq!(s, deleted);
    assert_eq!(history.last_name(), Some("示例动作"));
    history.undo(&mut s, "", |_| Ok(())).unwrap();
    assert_eq!(s, before);
    assert!(!history.reserves("test"));
}

#[test]
fn reassigned_pad_positions_block_undo_without_overwriting_new_content() {
    let mut s = example();
    let mut history = UndoHistory::default();
    let mut item = s.phrases[0].clone();
    item.id = "local-phrase".into();
    s.phrases.insert(1, item.clone());
    for key in &PAD_KEYS[..2] {
        s.phrase_pad.insert((*key).into(), item.id.clone());
    }
    history
        .delete(&mut s, LibraryItem::Phrase(1), "", |_| Ok(()))
        .unwrap();
    assert!(!s.phrase_pad.values().any(|id| id == &item.id));
    s.phrases[0].title = "之后编辑".into();
    s.phrase_pad
        .insert(PAD_KEYS[0].into(), s.phrases[0].id.clone());
    let blocked = s.clone();
    assert!(
        history
            .undo(&mut s, "", |_| panic!("不能覆盖分配"))
            .is_err()
    );
    assert_eq!(s, blocked);
    s.phrase_pad.remove(PAD_KEYS[0]);
    history.undo(&mut s, "", |_| Ok(())).unwrap();
    assert_eq!(s.phrases[0].title, "之后编辑");
    assert_eq!(s.phrases[1], item);
    for key in &PAD_KEYS[..2] {
        assert_eq!(s.phrase_pad[*key], item.id);
    }
}

#[test]
fn undo_is_lifo_and_restores_the_original_model_after_switching_remotes() {
    let mut s = example();
    let remote = s.selected_remote.clone();
    let profile = Profile::new("custom-profile".into(), "自定义方案".into(), s.remote());
    let index = s.current().profiles.len();
    s.current_mut().active_profile = profile.id.clone();
    s.current_mut().profiles.push(profile.clone());
    s.apps.push(AppBinding {
        exe: "Local.exe".into(),
        name: "本地应用".into(),
        enabled: false,
        profiles: Map::from([(remote.clone(), profile.id.clone())]),
    });
    let mut history = UndoHistory::default();
    let last = s.apps.len() - 1;
    assert!(
        history
            .delete(&mut s, LibraryItem::Profile(index), "", |_| panic!())
            .is_err()
    );
    history
        .delete(&mut s, LibraryItem::App(last), "", |_| Ok(()))
        .unwrap();
    history
        .delete(&mut s, LibraryItem::Profile(index), "", |_| Ok(()))
        .unwrap();
    let other = remotes()
        .iter()
        .find(|r| r.id != remote)
        .unwrap()
        .id
        .clone();
    s.selected_remote = other.clone();
    history.undo(&mut s, "", |_| Ok(())).unwrap();
    assert_eq!(s.selected_remote, other);
    assert_eq!(s.remotes[&remote].active_profile, profile.id);
    assert_eq!(history.last_name(), Some("本地应用"));
    history.undo(&mut s, "", |_| Ok(())).unwrap();
    assert_eq!(s.apps[last].profiles[&remote], profile.id);
    assert!(history.last_name().is_none());
}

#[test]
fn legacy_preset_tags_use_stable_ids_and_never_reapply_after_explicit_removal() {
    let mut action = Settings::default()
        .macros
        .into_iter()
        .find(|item| item.tags == ["chatgpt"])
        .unwrap();
    action.name = "自定义名称".into();
    let mut json = serde_json::to_value(&action).unwrap();
    json.as_object_mut().unwrap().remove("tags");
    assert_eq!(
        serde_json::from_value::<Macro>(json.clone()).unwrap(),
        action
    );
    json["tags"] = serde_json::json!([]);
    assert!(
        serde_json::from_value::<Macro>(json.clone())
            .unwrap()
            .tags
            .is_empty()
    );
    json["tags"] = serde_json::Value::Null;
    assert!(serde_json::from_value::<Macro>(json).is_err());
}

#[test]
fn restoring_a_deleted_profile_respects_a_later_selection_of_a_new_default() {
    let mut s = example();
    let doomed = Profile::new("new-profile".into(), "示例方案".into(), s.remote());
    let index = s.current().profiles.len();
    s.current_mut().active_profile = doomed.id.clone();
    s.current_mut().profiles.push(doomed);
    let mut undo = UndoHistory::default();
    undo.delete(&mut s, LibraryItem::Profile(index), "", |_| Ok(()))
        .unwrap();
    let new_default = s.current().profiles[1].id.clone();
    s.current_mut().default_profile = new_default.clone();
    s.current_mut().active_profile = new_default.clone();
    undo.undo(&mut s, "", |_| Ok(())).unwrap();
    assert_eq!(s.current().active_profile, new_default);
}

#[test]
fn deletion_traces_both_phrase_contents_nested_callers_and_inactive_mappings() {
    let mut s = example();
    let phrase = s.phrases[0].id.clone();
    let target = Action::Phrase(phrase.clone());
    s.phrase_pad.clear();
    for key in &PAD_KEYS[0..2] {
        s.phrase_pad.insert((*key).into(), phrase.clone());
    }
    let leaf = s.macros.last_mut().unwrap();
    leaf.steps[0].action = Action::PhraseEnglish(phrase.clone());
    let call = Action::Macro(leaf.id.clone());
    s.macros.push(Macro {
        id: "parent".into(),
        name: "外层".into(),
        tags: vec![],
        steps: vec![
            Step {
                action: call.clone(),
                delay_ms: 0
            };
            2
        ],
    });
    let remote = remotes().iter().find(|r| r.id == "google-g9n9n").unwrap();
    let config = s.remotes.get_mut(&remote.id).unwrap();
    config.globals.get_mut("home").unwrap().long = Action::Macro("parent".into());
    let hidden = config
        .profiles
        .last_mut()
        .unwrap()
        .bindings
        .get_mut("home")
        .unwrap();
    hidden.single = target.clone();
    hidden.double = call.clone();
    s.validate().unwrap();
    let impact = s.library_impact(&target);
    assert!(impact.requires_unbinding());
    assert_eq!(impact.slots, &PAD_KEYS[0..2]);
    assert_eq!(
        impact
            .macros
            .iter()
            .map(|m| (m.item.id.as_str(), m.direct))
            .collect::<Vec<_>>(),
        [("test", true), ("parent", false)]
    );
    assert_eq!(impact.mappings.len(), 2);
    assert_eq!(impact.mappings[0].remote, remote.short_name);
    assert_eq!(impact.mappings[0].profile, None);
    assert_eq!(
        impact.mappings[0].gestures,
        [None, None, Some(Reference::Indirect)]
    );
    assert!(impact.mappings[1].profile.is_some());
    assert_eq!(impact.mappings[1].key, "home");
    assert_eq!(
        impact.mappings[1].gestures,
        [Some(Reference::Direct), Some(Reference::Indirect), None]
    );
    assert_eq!(s.library_impact(&call).macros.len(), 1);
    let before = s.clone();
    let mut undo = UndoHistory::default();
    assert!(
        undo.delete(&mut s, LibraryItem::Phrase(0), "", |_| panic!())
            .is_err()
    );
    assert_eq!(s, before);
    assert!(undo.last_name().is_none());
}

#[test]
fn renamed_and_unbound_builtin_profile_is_still_protected() {
    let mut s = example();
    s.apps[0].profiles.remove(&s.selected_remote);
    s.current_mut().profiles[1].name = "已改名".into();
    assert!(s.current().profiles[1].is_builtin());
    let before = s.clone();
    let mut undo = UndoHistory::default();
    assert!(
        undo.delete(&mut s, LibraryItem::Profile(1), "", |_| panic!())
            .is_err()
    );
    assert_eq!(s, before);
}
