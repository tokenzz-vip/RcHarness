//! Counterparts of the macOS ConfigurationImportTests, on isolated Windows-format files.
use rcharness_core::model::{Action, Settings};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Files {
    current: PathBuf,
    recovery: PathBuf,
}

impl Files {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rcharness-import-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self {
            current: dir.join("settings.json"),
            recovery: dir.join("settings.before-import.json"),
        }
    }

    fn restore(&self) -> Settings {
        let active = Settings::load(&self.current).unwrap();
        let reviewed = Settings::load(&self.recovery).unwrap();
        active.commit_import(&self.current, &reviewed).unwrap()
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        fs::remove_dir_all(self.current.parent().unwrap()).unwrap();
    }
}

fn configuration(title: &str) -> Settings {
    let mut settings = Settings {
        mapping_enabled: false,
        setup_done: true,
        ..Settings::default()
    };
    settings.phrases[0].title = title.into();
    settings
}

#[test]
fn confirmation_uses_the_reviewed_snapshot_and_preserves_local_setup() {
    let files = Files::new();
    let before = configuration("当前内容");
    before.save(&files.current).unwrap();
    let source = files.current.with_file_name("import.json");
    let mut incoming = configuration("导入内容");
    incoming.mapping_enabled = true;
    incoming.setup_done = false;
    for remote in incoming.remotes.values_mut() {
        remote.remote_mic = true;
        remote.audio_device = "Virtual Cable".into();
    }
    incoming.save_export(&source).unwrap();
    let preview = Settings::load(&source).unwrap();
    configuration("未经审阅").save_export(&source).unwrap();
    assert_eq!(Settings::load(&files.current).unwrap(), before);
    assert!(!files.recovery.exists());

    let applied = before.commit_import(&files.current, &preview).unwrap();
    assert_eq!(applied.phrases[0].title, "导入内容");
    assert!(applied.setup_done);
    assert!(!applied.mapping_enabled);
    assert!(applied.remotes.values().all(|r| !r.remote_mic));
    assert_eq!(Settings::load(&files.current).unwrap(), applied);
    assert_eq!(Settings::load(&files.recovery).unwrap(), before);
    assert_eq!(Settings::load(&source).unwrap(), configuration("未经审阅"));
}

#[test]
fn xiaomi_pc_tap_survives_export_import_and_two_restores_without_enabling_audio() {
    let files = Files::new();
    let before = configuration("长按");
    before.save(&files.current).unwrap();
    let source = files.current.with_file_name("tap.json");
    let mut incoming = configuration("点按");
    for id in ["xiaomi-rc001", "xiaomi-rc003-ms"] {
        incoming.selected_remote = id.into();
        let r = incoming.current_mut();
        r.set_voice_shortcut("RCtrl".into());
        r.set_voice_toggle(true);
        r.set_voice_shortcut("LAlt+LCtrl".into());
    }
    incoming.save_export(&source).unwrap();
    let preview = Settings::load_for_preview(&source).unwrap();
    let applied = before.commit_import(&files.current, &preview).unwrap();
    assert_eq!(applied, incoming);
    assert_eq!(files.restore(), before);
    let restored = files.restore();
    assert_eq!(restored, incoming);
    for id in ["xiaomi-rc001", "xiaomi-rc003-ms"] {
        let r = &restored.remotes[id];
        assert!(r.voice_toggle && !r.remote_mic);
        assert_eq!(r.voice_shortcut_for(false), "RCtrl");
        assert_eq!(r.voice_shortcut_for(true), "LAlt+LCtrl");
    }
}

#[test]
fn ordinary_edits_and_repeated_restores_retain_every_remote_and_latest_edits() {
    let files = Files::new();
    let original = configuration("最初");
    original.save(&files.current).unwrap();
    let mut edited = original
        .commit_import(&files.current, &configuration("第一次"))
        .unwrap();
    for remote in edited.remotes.values_mut() {
        remote.active_profile = remote.profiles[1].id.clone();
        remote.profiles[1]
            .bindings
            .get_mut("buttonA")
            .unwrap()
            .single = Action::Shortcut("Ctrl+V".into());
        remote.globals.get_mut("power").unwrap().long = Action::Shortcut("F14".into());
    }
    edited.macros[0].steps[0].action = Action::Shortcut("Ctrl+Shift+C".into());
    edited.save(&files.current).unwrap();
    let mut edited = Settings::load(&files.current).unwrap();
    assert_eq!(Settings::load(&files.recovery).unwrap(), original);
    edited.phrases[0].text = "尚未自动保存的编辑".into();
    let second = configuration("第二次");
    edited.commit_import(&files.current, &second).unwrap();
    assert_eq!(Settings::load(&files.recovery).unwrap(), edited);
    assert_eq!(files.restore(), edited);
    assert_eq!(Settings::load(&files.recovery).unwrap(), second);
    assert_eq!(files.restore(), second);
    assert_eq!(Settings::load(&files.current).unwrap(), second);
    assert_eq!(Settings::load(&files.recovery).unwrap(), edited);
}

#[test]
fn failed_validation_never_replaces_an_existing_recovery_or_current_file() {
    let files = Files::new();
    let current = configuration("现有");
    let recovery = configuration("上次恢复点");
    current.save(&files.current).unwrap();
    recovery.save_export(&files.recovery).unwrap();
    let mut invalid = configuration("无效");
    invalid.current_mut().profiles.clear();
    for (before, preview) in [(&invalid, &current), (&current, &invalid)] {
        assert!(before.commit_import(&files.current, preview).is_err());
        assert_eq!(Settings::load(&files.current).unwrap(), current);
        assert_eq!(Settings::load(&files.recovery).unwrap(), recovery);
    }
}

#[test]
fn failed_save_preserves_the_previous_recovery_and_retry_restores_it() {
    let files = Files::new();
    let current = configuration("当前");
    let previous = configuration("上次恢复点");
    current.save(&files.current).unwrap();
    previous.save_export(&files.recovery).unwrap();
    let preview = Settings::load(&files.recovery).unwrap();
    let rolling = files.current.with_extension("bak");
    fs::create_dir(&rolling).unwrap();
    assert!(current.commit_import(&files.current, &preview).is_err());
    assert_eq!(Settings::load(&files.current).unwrap(), current);
    assert_eq!(Settings::load(&files.recovery).unwrap(), previous);
    fs::remove_dir(rolling).unwrap();
    assert_eq!(files.restore(), previous);
}

#[test]
fn missing_or_corrupt_current_file_preserves_the_last_valid_rolling_backup() {
    for exists in [false, true] {
        let files = Files::new();
        let fallback = configuration("之前的有效配置");
        fallback
            .save_export(&files.current.with_extension("bak"))
            .unwrap();
        if exists {
            fs::write(&files.current, "{").unwrap();
        }
        let active = configuration("当前内存中的配置");
        let incoming = configuration("导入内容");
        active.commit_import(&files.current, &incoming).unwrap();
        assert_eq!(Settings::load(&files.current).unwrap(), incoming);
        assert_eq!(Settings::load(&files.recovery).unwrap(), active);
        assert_eq!(Settings::restore(&files.current).unwrap(), fallback);
    }
}

#[test]
fn invalid_selections_after_successful_import_cannot_overwrite_the_restore_point() {
    let files = Files::new();
    let before = configuration("导入前");
    let incoming = configuration("导入后");
    before.commit_import(&files.current, &incoming).unwrap();
    let source = files.current.with_file_name("preview.json");
    assert!(Settings::load(&source).is_err());
    let mut duplicate_macro = incoming.clone();
    duplicate_macro
        .macros
        .push(duplicate_macro.macros[0].clone());
    let mut duplicate_phrase = incoming.clone();
    duplicate_phrase
        .phrases
        .push(duplicate_phrase.phrases[0].clone());
    let mut unsupported = incoming.clone();
    unsupported.version = 99;
    for raw in [
        "{}".into(),
        serde_json::to_string(&unsupported).unwrap(),
        serde_json::to_string(&duplicate_macro).unwrap(),
        serde_json::to_string(&duplicate_phrase).unwrap(),
    ] {
        fs::write(&source, raw).unwrap();
        assert!(Settings::load(&source).is_err());
        assert_eq!(Settings::load(&files.current).unwrap(), incoming);
        assert_eq!(Settings::load(&files.recovery).unwrap(), before);
    }
}

#[cfg(windows)]
#[test]
fn locked_destination_keeps_both_files_and_does_not_invent_a_recovery_point() {
    use std::os::windows::fs::OpenOptionsExt;

    let files = Files::new();
    let current = configuration("当前");
    let incoming = configuration("待导入");
    current.save(&files.current).unwrap();
    for (path, previous) in [
        (&files.current, None),
        (&files.current, Some("旧副本")),
        (&files.recovery, Some("恢复点")),
    ] {
        if let Some(title) = previous {
            configuration(title).save_export(&files.recovery).unwrap();
        }
        let before = fs::read(&files.current).unwrap();
        let recovery = fs::read(&files.recovery).ok();
        // Allow reads, deny replacement. This fails at the final rename on Windows.
        let locked = fs::File::options()
            .read(true)
            .share_mode(1)
            .open(path)
            .unwrap();
        assert!(current.commit_import(&files.current, &incoming).is_err());
        drop(locked);
        assert_eq!(fs::read(&files.current).unwrap(), before);
        assert!(fs::read(&files.recovery).ok() == recovery, "恢复点被改写");
        assert!(
            fs::read_dir(files.current.parent().unwrap())
                .unwrap()
                .all(|entry| {
                    !entry
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .ends_with(".tmp")
                })
        );
    }
}
