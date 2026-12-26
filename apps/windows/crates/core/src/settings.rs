//! Validate every reference before replacing live settings.
use crate::model::*;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

const MAX_BYTES: usize = 8 * 1024 * 1024;

fn name_ok(name: &str) -> bool {
    !name.trim().is_empty() && !name.chars().any(char::is_control) && name.chars().count() <= 128
}

fn text_ok(text: &str) -> bool {
    !text.is_empty() && !text.contains('\0') && text.chars().count() <= 16_384
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err("仅支持 Windows 版格式 1 的配置文件".into());
        }
        if !matches!(self.theme.as_str(), "system" | "light" | "dark") {
            return Err("主题无效".into());
        }
        if self.remotes.len() != remotes().len()
            || !self.remotes.contains_key(&self.selected_remote)
        {
            return Err("配置中的遥控器型号无效".into());
        }
        if !self
            .stats
            .by_key
            .keys()
            .all(|key| remotes().iter().any(|r| r.supports(key)))
        {
            return Err("统计数据包含未知按键".into());
        }
        for day in self.stats.days.values() {
            if day.longest.len() > 15
                || day
                    .by_key
                    .keys()
                    .any(|k| !remotes().iter().any(|r| r.supports(k)))
            {
                return Err("每日统计格式无效".into());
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
                return Err("常用语标识重复、标题无效或正文超出 16384 字".into());
            }
        }
        if self
            .phrase_pad
            .iter()
            .any(|(key, id)| !PAD_KEYS.contains(&key.as_str()) || !phrases.contains(id))
        {
            return Err("五向分配包含未知按键或常用语，请先解除分配".into());
        }
        let mut tag_ids = HashSet::new();
        let mut tag_names = HashSet::new();
        for tag in self.tags() {
            if !name_ok(&tag.id)
                || !name_ok(&tag.name)
                || !tag_ids.insert(&tag.id)
                || !tag_names.insert(tag.normalized_name())
            {
                return Err("标签名称和标识不能为空、重复或超过 128 字".into());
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
                return Err("组合动作中存在重复或未知标签".into());
            }
            if !name_ok(&item.id)
                || !macros.insert(&item.id)
                || !name_ok(&item.name)
                || !(1..=MAX_MACRO_STEPS).contains(&item.steps.len())
            {
                return Err("组合动作标识、名称无效或步骤数超出 1 至 100 的范围".into());
            }
            for step in &item.steps {
                self.validate_action(&step.action)?;
            }
            self.validate_plan(&item.id)?;
        }

        for remote in remotes() {
            let Some(config) = self.remotes.get(&remote.id) else {
                return Err(format!("缺少 {} 的配置", remote.short_name));
            };
            if !(1..=40).contains(&config.mouse_speed)
                || !config.mouse_left.is_empty() && config.mouse_left == config.mouse_right
                || [&config.mouse_left, &config.mouse_right].iter().any(|key| {
                    !key.is_empty()
                        && (!remote.supports(key)
                            || key.starts_with("dpad")
                            || key.as_str() == "options"
                            || config.globals.contains_key(*key))
                })
            {
                return Err(format!(
                    "请检查 {} 的鼠标速度、左右键绑定与全局按键冲突",
                    remote.short_name
                ));
            }
            if !valid_shortcut(&config.voice_shortcut)
                || config.gain_db > 24
                || config.audio_device.contains('\0')
                || config.remote_mic
                    && (!remote.has_voice() || config.audio_device.trim().is_empty())
                || config.voice_toggle
                    && (!remote.has_voice() || (config.remote_mic && !remote.supports_mic_toggle()))
            {
                return Err(format!(
                    "请检查 {} 的语音快捷键、触发方式与音频接收设备",
                    remote.short_name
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
                    return Err("同一遥控器的方案标识和名称不能为空或重复".into());
                }
                self.validate_bindings(remote, &profile.bindings)?;
            }
            for required in [
                "default",
                config.active_profile.as_str(),
                config.default_profile.as_str(),
            ] {
                if !ids.contains(required) {
                    return Err(format!(
                        "{} 的初始、默认或当前方案不存在",
                        remote.short_name
                    ));
                }
            }
            self.validate_bindings(remote, &config.globals)?;
        }
        let mut apps = HashSet::new();
        for app in &self.apps {
            if !name_ok(&app.name)
                || !valid_exe(&app.exe)
                || !apps.insert(app.exe.to_ascii_lowercase())
            {
                return Err("应用名称无效或进程名重复，请使用如 Code.exe 的文件名".into());
            }
            for (remote, id) in &app.profiles {
                if !self
                    .remotes
                    .get(remote)
                    .is_some_and(|r| r.profiles.iter().any(|p| p.id == *id))
                {
                    return Err(format!("「{}」绑定的方案不存在，请先解绑", app.name));
                }
            }
        }
        for (exe, name) in BUILTINS {
            if !apps.contains(&exe.to_ascii_lowercase()) {
                return Err(format!("缺少内置应用 {name}"));
            }
        }
        Ok(())
    }

    fn validate_bindings(&self, remote: &Remote, bindings: &Map<Binding>) -> Result<(), String> {
        for (key, binding) in bindings {
            if !remote.supports(key) || key == "options" {
                return Err(format!("{} 不允许映射此按键 {key}", remote.short_name));
            }
            for action in [&binding.single, &binding.double, &binding.long] {
                self.validate_action(action)?;
            }
        }
        Ok(())
    }

    pub(crate) fn validate_action(&self, action: &Action) -> Result<(), String> {
        match action {
            Action::Shortcut(keys) if !valid_shortcut(keys) => Err(format!("无效快捷键 {keys}")),
            Action::Text(text) if !text_ok(text) => Err("输入文字不能为空或超过 16384 字".into()),
            Action::OpenApp(exe) if !valid_exe(exe) => Err("仅支持使用进程名激活应用".into()),
            Action::Phrase(id) | Action::PhraseEnglish(id)
                if !self.phrases.iter().any(|p| {
                    p.id == *id
                        && (!matches!(action, Action::PhraseEnglish(_))
                            || !p.english_text.is_empty())
                }) =>
            {
                Err("仍有按键或组合动作引用这条常用语，请先更改绑定".into())
            }
            Action::Macro(id) if !self.macros.iter().any(|item| item.id == *id) => {
                Err("仍有按键引用这个组合动作，请先更改绑定".into())
            }
            _ => Ok(()),
        }
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        if json.len() > MAX_BYTES {
            return Err("配置文件超过 8 MiB".into());
        }
        let settings: Self =
            serde_json::from_str(json).map_err(|err| format!("无法读取 Windows 配置：{err}"))?;
        settings.validate()?;
        Ok(settings)
    }

    pub fn to_json(&self) -> Result<String, String> {
        self.validate()?;
        let json = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        if json.len() > MAX_BYTES {
            return Err("配置文件超过 8 MiB".into());
        }
        Ok(json)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let mut json = String::new();
        File::open(path)
            .and_then(|file| file.take((MAX_BYTES + 1) as u64).read_to_string(&mut json))
            .map_err(|err| format!("无法读取 {}：{err}", path.display()))?;
        Self::from_json(&json)
    }

    pub fn save_export(&self, path: &Path) -> Result<(), String> {
        replace_file(path, &self.to_json()?)
    }

    /// Keep the last valid distinct settings file. An invalid source file
    /// must never replace a valid recovery copy.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = self.to_json()?;
        if let Ok(previous) = Self::load(path) {
            if previous == *self {
                return Ok(());
            }
            previous.save_export(&path.with_extension("bak"))?;
        }
        replace_file(path, &json)
    }

    pub fn restore(path: &Path) -> Result<Self, String> {
        Self::load(&path.with_extension("bak"))
    }
}

/// Stage alongside the destination so the rename cannot cross filesystems.
fn replace_file(path: &Path, json: &str) -> Result<(), String> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let id = SERIAL.fetch_add(1, Ordering::Relaxed);
    let temporary = path.with_file_name(format!(".rcharness-{}-{id}.tmp", std::process::id()));
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("无法创建 {}：{err}", parent.display()))?;
    }
    let mut file =
        File::create_new(&temporary).map_err(|err| format!("无法创建配置临时文件：{err}"))?;
    let outcome = file
        .write_all(json.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    if let Err(err) = outcome.and_then(|_| fs::rename(&temporary, path)) {
        let _ = fs::remove_file(temporary);
        return Err(format!("无法保存 {}：{err}", path.display()));
    }
    Ok(())
}
