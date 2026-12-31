//! Validate every reference before replacing live settings.
use crate::language::{AppLanguage, english, tr};
use crate::model::*;
use crate::tr_format;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const MAX_BYTES: usize = 8 * 1024 * 1024;

fn name_ok(name: &str) -> bool {
    !name.trim().is_empty() && !name.chars().any(char::is_control) && name.chars().count() <= 128
}

fn text_ok(text: &str) -> bool {
    !text.is_empty() && !text.contains('\0') && text.chars().count() <= 16_384
}

fn historical_key(key: &str) -> bool {
    remotes().iter().any(|r| r.supports(key))
}

/// A failed import can stay on screen across language changes. Keep the
/// original diagnostic separate from the translated text without rereading it.
#[derive(Debug, PartialEq, Eq)]
pub enum LoadError {
    Read(PathBuf, String),
    TooLarge,
    InvalidJson(String),
    Validation(String),
}

impl LoadError {
    pub fn message(&self, in_english: bool) -> String {
        match (self, in_english) {
            (Self::Read(path, err), false) => format!("无法读取 {}：{err}", path.display()),
            (Self::Read(path, err), true) => format!("Could not read {} · {err}", path.display()),
            (Self::TooLarge, false) => "配置文件超过 8 MiB".into(),
            (Self::TooLarge, true) => "Configuration exceeds 8 MiB.".into(),
            (Self::InvalidJson(err), false) => format!("无法读取 Windows 配置：{err}"),
            (Self::InvalidJson(err), true) => {
                format!("Could not read Windows configuration · {err}")
            }
            (Self::Validation(err), _) => err.clone(),
        }
    }
}

fn read_json(path: &Path) -> Result<String, LoadError> {
    let mut json = String::new();
    File::open(path)
        .and_then(|file| file.take((MAX_BYTES + 1) as u64).read_to_string(&mut json))
        .map_err(|err| LoadError::Read(path.to_owned(), err.to_string()))?;
    Ok(json)
}

// Keep the complete original outside the rolling recovery slot. Never change
// the selected import file and never overwrite an earlier migration backup.
fn archive_original(path: &Path, raw: &str, migration: &str) -> Result<(), String> {
    for index in 0..100 {
        let extension = if index == 0 {
            format!("before-{migration}.json")
        } else {
            format!("before-{migration}-{index}.json")
        };
        let archive = path.with_extension(extension);
        match File::create_new(&archive) {
            Ok(mut file) => {
                return file
                    .write_all(raw.as_bytes())
                    .and_then(|_| file.sync_all())
                    .map_err(|e| {
                        tr_format!(
                            "保存旧版配置副本失败 · {e}",
                            "Could not save the previous configuration · {e}"
                        )
                    });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if read_json(&archive).is_ok_and(|saved| saved == raw) {
                    return Ok(());
                }
            }
            Err(e) => {
                return Err(tr_format!(
                    "创建旧版配置副本失败 · {e}",
                    "Could not back up the previous configuration · {e}"
                ));
            }
        }
    }
    Err(tr(
        "无法为旧版配置创建独立副本",
        "Could not back up the previous configuration.",
    )
    .into())
}

// Language is a local UI preference. Importing a backup must never switch it.
impl AppLanguage {
    pub fn path(settings: &Path) -> PathBuf {
        settings.with_extension("language")
    }

    pub fn load(settings: &Path) -> Self {
        fs::read_to_string(Self::path(settings))
            .map(|s| Self::parse(s.trim()))
            .unwrap_or_default()
    }

    pub fn save(self, settings: &Path) -> Result<(), String> {
        replace_file(&Self::path(settings), self.value())
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err(tr(
                "仅支持 Windows 版格式 1 的配置文件",
                "Only Windows configuration files in format 1 are supported.",
            )
            .into());
        }
        if !matches!(self.theme.as_str(), "system" | "light" | "dark") {
            return Err(tr("主题无效", "Invalid theme").into());
        }
        if self.remotes.len() != remotes().len()
            || !self.remotes.contains_key(&self.selected_remote)
        {
            return Err(tr(
                "配置中的遥控器型号无效",
                "Invalid remote model in configuration",
            )
            .into());
        }
        if !self.stats.by_key.keys().all(|key| historical_key(key)) {
            return Err(tr(
                "统计数据包含未知按键",
                "Statistics contain an unknown button.",
            )
            .into());
        }
        for day in self.stats.days.values() {
            if day.longest.len() > 15 || day.by_key.keys().any(|k| !historical_key(k)) {
                return Err(tr("每日统计格式无效", "Invalid daily statistics format").into());
            }
        }
        let mut phrases = HashSet::new();
        for phrase in &self.phrases {
            if !name_ok(&phrase.id)
                || !phrases.insert(&phrase.id)
                || !name_ok(&phrase.title)
                || !text_ok(&phrase.text)
                || (!phrase.english_title.is_empty() && !name_ok(&phrase.english_title))
                || (!phrase.english_text.is_empty() && !text_ok(&phrase.english_text))
            {
                return Err(tr(
                    "常用语标识重复、标题无效或正文超出 16384 字",
                    "Duplicate phrase ID, invalid title or text longer than 16,384 characters.",
                )
                .into());
            }
        }
        if self
            .phrase_pad
            .iter()
            .any(|(key, id)| !PAD_KEYS.contains(&key.as_str()) || !phrases.contains(id))
        {
            return Err(tr(
                "五向分配包含未知按键或常用语，请先解除分配",
                "Remove assignments to missing buttons or phrases first.",
            )
            .into());
        }
        let mut tag_ids = HashSet::new();
        let mut tag_names = HashSet::new();
        for tag in self.tags() {
            if !name_ok(&tag.id)
                || !name_ok(&tag.name)
                || !tag_ids.insert(&tag.id)
                || !tag_names.insert(tag.normalized_name())
            {
                return Err(tr(
                    "标签名称和标识不能为空、重复或超过 128 字",
                    "Tag names and IDs must be unique and contain 1–128 characters.",
                )
                .into());
            }
        }
        let mut macros = HashSet::new();
        for item in &self.macros {
            let mut seen = HashSet::new();
            if item
                .tags
                .iter()
                .any(|id| !tag_ids.contains(id) || !seen.insert(id))
            {
                return Err(tr(
                    "组合动作中存在重复或未知标签",
                    "A macro contains duplicate or unknown tags.",
                )
                .into());
            }
            if !name_ok(&item.id)
                || !macros.insert(&item.id)
                || !name_ok(&item.name)
                || !(1..=MAX_MACRO_STEPS).contains(&item.steps.len())
            {
                return Err(tr(
                    "组合动作标识、名称无效或步骤数超出 1 至 100 的范围",
                    "Invalid macro ID or name, or step count outside 1–100.",
                )
                .into());
            }
            for step in &item.steps {
                self.validate_action(&step.action)?;
            }
            self.validate_plan(&item.id)?;
        }

        for remote in remotes() {
            let Some(config) = self.remotes.get(&remote.id) else {
                return Err(tr_format!(
                    "缺少 {} 的配置",
                    "Missing configuration for {}",
                    remote.display_name()
                ));
            };
            if !(1..=40).contains(&config.mouse_speed)
                || !config.mouse_left.is_empty() && config.mouse_left == config.mouse_right
                || [&config.mouse_left, &config.mouse_right].iter().any(|key| {
                    !key.is_empty()
                        && (!remote.supports(key)
                            || key.starts_with("dpad")
                            || key.as_str() == "options"
                            || config.globals.contains_key(remote.physical_input(key)))
                })
            {
                return Err(tr_format!(
                    "请检查 {} 的鼠标速度、左右键绑定与全局按键冲突",
                    "Check the mouse speed and button assignments for {} for conflicts with global buttons.",
                    remote.display_name()
                ));
            }
            if !valid_shortcut(&config.voice_shortcut)
                || config
                    .alternate_voice_shortcut
                    .as_ref()
                    .is_some_and(|keys| !remote.has_voice() || !valid_shortcut(keys))
                || config.gain_db > 24
                || config.audio_device.contains('\0')
                || config.remote_mic
                    && (!remote.has_voice() || config.audio_device.trim().is_empty())
                || !config.voice_toggle && !remote.supports_voice_hold()
                || config.voice_toggle && !remote.voice_tap_available(config.remote_mic)
            {
                return Err(tr_format!(
                    "请检查 {} 的语音快捷键、触发方式与音频接收设备",
                    "Check voice shortcuts, trigger mode and audio receiver for {}.",
                    remote.display_name()
                ));
            }
            let mut ids = HashSet::new();
            let mut names = HashSet::new();
            for profile in &config.profiles {
                if !name_ok(&profile.id)
                    || !ids.insert(profile.id.as_str())
                    || !name_ok(&profile.name)
                    || !names.insert(profile.name.trim().to_lowercase())
                {
                    return Err(tr(
                        "同一遥控器的方案标识和名称不能为空或重复",
                        "Profile IDs and names must be unique and nonempty for each remote.",
                    )
                    .into());
                }
                self.validate_bindings(remote, &profile.bindings)?;
            }
            for required in [
                "default",
                config.active_profile.as_str(),
                config.edited_profile.as_str(),
                config.default_profile.as_str(),
            ] {
                if !ids.contains(required) {
                    return Err(tr_format!(
                        "{} 的初始、默认、编辑或当前方案不存在",
                        "Initial, default, edited or current profile missing for {}.",
                        remote.display_name()
                    ));
                }
            }
            self.validate_bindings(remote, &config.globals)?;
            if config
                .globals
                .keys()
                .any(|key| remote.physical_input(key) != key)
            {
                return Err(tr_format!(
                    "{} 的全局按键必须按实体键设置",
                    "Global buttons on {} must use physical buttons.",
                    remote.display_name()
                ));
            }
            if !config.global_slots.is_empty() {
                let mut assigned = HashSet::new();
                let invalid = || {
                    tr_format!(
                        "{} 的全局按键位置与绑定不一致",
                        "Global button slots and bindings do not match on {}.",
                        remote.display_name()
                    )
                };
                if config.global_slots.len() < REQUIRED_GLOBAL_SLOTS
                    || !matches!(config.global_slots.first(), Some(GlobalSlot::Key(_)))
                {
                    return Err(invalid());
                }
                for slot in &config.global_slots {
                    match slot {
                        GlobalSlot::Key(key) => {
                            if !config.globals.contains_key(key) || !assigned.insert(key) {
                                return Err(invalid());
                            }
                        }
                        GlobalSlot::Vacant(binding) => {
                            for action in [&binding.single, &binding.double, &binding.long] {
                                self.validate_action(action)?;
                            }
                        }
                    }
                }
                if assigned.len() != config.globals.len() {
                    return Err(invalid());
                }
            }
        }
        let mut apps = HashSet::new();
        for app in &self.apps {
            if !name_ok(&app.name)
                || !valid_exe(&app.exe)
                || !apps.insert(app.exe.to_ascii_lowercase())
            {
                return Err(tr(
                    "应用名称无效或进程名重复，请使用如 Code.exe 的文件名",
                    "Invalid app name or duplicate process. Use a filename such as Code.exe.",
                )
                .into());
            }
            for (remote, id) in &app.profiles {
                if !self
                    .remotes
                    .get(remote)
                    .is_some_and(|r| r.profiles.iter().any(|p| p.id == *id))
                {
                    return Err(tr_format!(
                        "「{}」绑定的方案不存在，请先解绑",
                        "Remove the binding to the missing profile for “{}” first.",
                        app.name
                    ));
                }
            }
        }
        for (exe, name) in BUILTINS {
            if !apps.contains(&exe.to_ascii_lowercase()) {
                return Err(tr_format!(
                    "缺少内置应用 {name}",
                    "Missing built-in app {name}"
                ));
            }
        }
        Ok(())
    }

    fn validate_bindings(&self, remote: &Remote, bindings: &Map<Binding>) -> Result<(), String> {
        for (key, binding) in bindings {
            if !remote.supports(key) || key == "options" {
                return Err(tr_format!(
                    "{} 不允许映射此按键 {key}",
                    "{} does not support mapping {key}.",
                    remote.display_name()
                ));
            }
            for action in [&binding.single, &binding.double, &binding.long] {
                self.validate_action(action)?;
            }
        }
        Ok(())
    }

    pub(crate) fn validate_action(&self, action: &Action) -> Result<(), String> {
        match action {
            Action::Shortcut(keys) if !valid_shortcut(keys) => {
                Err(tr_format!("无效快捷键 {keys}", "Invalid shortcut {keys}"))
            }
            Action::Text(text) if !text_ok(text) => Err(tr(
                "输入文字不能为空或超过 16384 字",
                "Text must contain 1–16,384 characters.",
            )
            .into()),
            Action::OpenApp(exe) if !valid_exe(exe) => Err(tr(
                "仅支持使用进程名激活应用",
                "Use a process name to activate the app.",
            )
            .into()),
            Action::Phrase(id) | Action::PhraseEnglish(id)
                if !self.phrases.iter().any(|p| {
                    p.id == *id
                        && (!matches!(action, Action::PhraseEnglish(_))
                            || !p.english_text.is_empty())
                }) =>
            {
                Err(tr(
                    "仍有按键或组合动作引用这条常用语，请先更改绑定",
                    "Remove this phrase from buttons and macros first.",
                )
                .into())
            }
            Action::Macro(id) if !self.macros.iter().any(|item| item.id == *id) => Err(tr(
                "仍有按键引用这个组合动作，请先更改绑定",
                "Unbind this macro from all buttons first.",
            )
            .into()),
            _ => Ok(()),
        }
    }

    fn decode(json: &str) -> Result<(Self, Option<&'static str>), LoadError> {
        if json.len() > MAX_BYTES {
            return Err(LoadError::TooLarge);
        }
        let mut settings: Self =
            serde_json::from_str(json).map_err(|err| LoadError::InvalidJson(err.to_string()))?;

        // Older v1 files shared one profile ID for editing and dispatch.
        for config in settings.remotes.values_mut() {
            if config.edited_profile.is_empty() {
                config.edited_profile.clone_from(&config.active_profile);
            }
        }

        // Three-model v1 files need a new G10 configuration, built only
        // from still-existing macros. Earlier four-model files keep edits.
        let g10 = remotes().iter().find(|remote| remote.is_g10()).unwrap();
        let migrated_g10 = if let Some(config) = settings.remotes.get_mut(G10_ID) {
            config.migrate_g10(g10)
        } else {
            settings
                .remotes
                .insert(g10.id.clone(), RemoteSettings::new(g10, &settings.macros));
            for app in settings
                .apps
                .iter_mut()
                .filter(|app| is_builtin_app(&app.exe))
            {
                app.profiles
                    .entry(g10.id.clone())
                    .or_insert_with(|| app.exe.to_ascii_lowercase());
            }
            true
        };
        // Only a remote microphone that cannot stay open needs the saved
        // hold binding. Leave PC mic tap shortcuts intact on inactive models too.
        let mut migration = migrated_g10.then_some("g10s");
        for remote in remotes() {
            if let Some(config) = settings.remotes.get_mut(&remote.id)
                && config.voice_toggle
                && !remote.voice_tap_available(config.remote_mic)
            {
                config.set_voice_toggle(false);
                migration.get_or_insert("voice");
            }
        }
        settings.validate().map_err(LoadError::Validation)?;
        Ok((settings, migration))
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        Self::decode(json)
            .map(|(settings, _)| settings)
            .map_err(|err| err.message(english()))
    }

    pub fn to_json(&self) -> Result<String, String> {
        self.validate()?;
        let json = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        if json.len() > MAX_BYTES {
            return Err(LoadError::TooLarge.message(english()));
        }
        Ok(json)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        Self::load_for_preview(path).map_err(|err| err.message(english()))
    }

    pub fn load_for_preview(path: &Path) -> Result<Self, LoadError> {
        Self::decode(&read_json(path)?).map(|(settings, _)| settings)
    }

    pub fn save_export(&self, path: &Path) -> Result<(), String> {
        replace_file(path, &self.to_json()?)
    }

    /// Both import and restore commit the settings that were reviewed in the preview.
    pub fn commit_import(&self, path: &Path, preview: &Self) -> Result<Self, String> {
        let mut next = preview.clone();
        next.setup_done = self.setup_done;
        next.mapping_enabled = false;
        for remote in next.remotes.values_mut() {
            remote.remote_mic = false;
        }
        // Prepare both snapshots and the rolling backup before touching the
        // restore point. Only a rename remains once the new restore point is live.
        let recovery = path.with_extension("before-import.json");
        let snapshot = self.to_json()?;
        let incoming = StagedFile::new(path, next.to_json()?.as_bytes())?;
        let previous = match File::open(&recovery) {
            Ok(file) => Some(StagedFile::new(&recovery, file)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                return Err(tr_format!(
                    "无法读取原恢复副本：{e}",
                    "Could not read the previous restore point · {e}"
                ));
            }
        };
        let changed = next.backup_previous(path)?;
        replace_file(&recovery, &snapshot)?;
        if changed && let Err(error) = incoming.commit(path) {
            // A shared Windows file handle can still deny the final rename.
            // Roll back from staged bytes without requiring additional space.
            let rollback = match previous {
                Some(file) => file.restore(&recovery),
                None => fs::remove_file(&recovery).map_err(|e| e.to_string()),
            };
            rollback.map_err(|e| {
                tr_format!(
                    "{error}；恢复原副本失败：{e}",
                    "{error}. Rollback failed · {e}"
                )
            })?;
            return Err(error);
        }
        Ok(next)
    }

    /// Keep the last valid distinct settings file. An invalid source file
    /// must never replace a valid recovery copy.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = self.to_json()?;
        if self.backup_previous(path)? {
            replace_file(path, &json)?;
        }
        Ok(())
    }

    /// Returns false when the current file already matches the new settings.
    fn backup_previous(&self, path: &Path) -> Result<bool, String> {
        if let Ok(raw) = read_json(path)
            && let Ok((previous, migrated)) = Self::decode(&raw)
        {
            if let Some(migration) = migrated {
                archive_original(path, &raw, migration)?;
            } else if previous == *self {
                return Ok(false);
            }
            previous.save_export(&path.with_extension("bak"))?;
        }
        Ok(true)
    }

    pub fn restore(path: &Path) -> Result<Self, String> {
        Self::load(&path.with_extension("bak"))
    }
}

/// Stage alongside the destination so the rename cannot cross filesystems.
fn replace_file(path: &Path, json: &str) -> Result<(), String> {
    StagedFile::new(path, json.as_bytes())?.commit(path)
}

struct StagedFile(PathBuf);

impl StagedFile {
    fn new(path: &Path, mut source: impl Read) -> Result<Self, String> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let id = SERIAL.fetch_add(1, Ordering::Relaxed);
        let temporary = path.with_file_name(format!(".rcharness-{}-{id}.tmp", std::process::id()));
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                tr_format!(
                    "无法创建 {}：{err}",
                    "Could not create {} · {err}",
                    parent.display()
                )
            })?;
        }
        let mut file = File::create_new(&temporary).map_err(|err| {
            tr_format!(
                "无法创建配置临时文件：{err}",
                "Could not create temporary file · {err}"
            )
        })?;
        let staged = Self(temporary);
        let result = std::io::copy(&mut source, &mut file).and_then(|_| file.sync_all());
        drop(file);
        result.map_err(|e| {
            tr_format!(
                "无法写入配置临时文件：{e}",
                "Could not write temporary file · {e}"
            )
        })?;
        Ok(staged)
    }

    fn commit(mut self, path: &Path) -> Result<(), String> {
        fs::rename(&self.0, path).map_err(|err| {
            tr_format!(
                "无法保存 {}：{err}",
                "Could not save {} · {err}",
                path.display()
            )
        })?;
        self.0.clear();
        Ok(())
    }

    fn restore(mut self, path: &Path) -> Result<(), String> {
        let saved = std::mem::take(&mut self.0);
        fs::rename(&saved, path).map_err(|e| {
            tr_format!(
                "{e}，原副本保留在 {}",
                "{e}. Original backup retained in {}",
                saved.display()
            )
        })
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_json_can_be_reported_in_either_language_after_a_single_decode() {
        let error = Settings::decode("{").unwrap_err();
        let LoadError::InvalidJson(detail) = &error else {
            panic!("expected a JSON error");
        };
        assert!(!detail.is_empty());
        assert_eq!(
            error.message(false),
            format!("无法读取 Windows 配置：{detail}")
        );
        assert_eq!(
            error.message(true),
            format!("Could not read Windows configuration · {detail}")
        );
    }
}
