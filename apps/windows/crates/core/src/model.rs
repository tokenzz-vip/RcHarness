//! User configuration and the read-only hardware catalog. Configurations refer
//! to hardware and other records by stable IDs, never by display order.
use crate::language::{english, tr};
use crate::tr_format;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::LazyLock;

pub type Map<T> = BTreeMap<String, T>;
mod globals;
pub use globals::*;
mod library;
pub use library::*;
pub const MAX_MACRO_STEPS: usize = 100;
pub const PAD_KEYS: [&str; 5] = ["dpadUp", "dpadDown", "dpadLeft", "dpadRight", "buttonA"];
pub const G10_ID: &str = "g10s-pro-bt";
pub const VOICE_MODIFIER_KEYS: [&str; 6] = ["LWin", "RWin", "LAlt", "RAlt", "LCtrl", "RCtrl"];

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Remote {
    pub id: String,
    pub short_name: String,
    pub model: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub inputs: Vec<String>,
    pub pairing_buttons: [String; 2],
    pub artwork: String,
    pub bluetooth_names: Vec<String>,
    pub bluetooth_name_fragments: Vec<String>,
    pub voice_model_numbers: Vec<String>,
}

pub fn gesture_titles() -> [&'static str; 3] {
    [tr("单击", "Tap"), tr("双击", "Double"), tr("长按", "Hold")]
}

impl Remote {
    /// Only localize the display label. Hardware matching uses the catalog.
    pub fn display_name(&self) -> &str {
        if english() {
            match self.id.as_str() {
                "xiaomi-rc001" => "Xiaomi Remote 2",
                "xiaomi-rc003-ms" => "Xiaomi Remote 2 Pro",
                "google-g9n9n" => "Chromecast Remote",
                _ => &self.short_name,
            }
        } else {
            &self.short_name
        }
    }

    pub fn is_g10(&self) -> bool {
        self.id == G10_ID
    }

    pub fn matches_bluetooth_name(&self, name: &str) -> bool {
        let name = name.trim().to_lowercase();
        self.bluetooth_names.contains(&name)
            || self
                .bluetooth_name_fragments
                .iter()
                .any(|part| name.contains(part))
    }

    /// The firmware reports a held Back key as a separate Home input.
    pub fn physical_input<'a>(&self, key: &'a str) -> &'a str {
        if self.is_g10() && key == "home" {
            "buttonB"
        } else {
            key
        }
    }

    pub fn physical_inputs(&self) -> impl Iterator<Item = &String> {
        self.inputs
            .iter()
            .filter(|key| self.physical_input(key) == key.as_str())
    }

    pub fn input_label<'a>(&self, key: &'a str) -> &'a str {
        if self.is_g10() && key == "home" {
            tr("主页（长按返回）", "Home (hold Back)")
        } else {
            key_name(key)
        }
    }

    pub fn key_name<'a>(&self, key: &'a str) -> &'a str {
        match key {
            "buttonB" if self.is_g10() => tr("返回 / 主页", "Back / Home"),
            "menu" if self.is_g10() => tr("菜单 / 背光", "Menu / Backlight"),
            _ => self.input_label(key),
        }
    }

    pub fn gesture_titles(&self, key: &str) -> [&'static str; 3] {
        match self.physical_input(key) {
            "buttonB" if self.is_g10() => [
                tr("短按（返回）", "Tap (Back)"),
                tr("双击", "Double"),
                tr("长按（主页）", "Hold (Home)"),
            ],
            "menu" if self.is_g10() => [
                tr("短按（菜单）", "Tap (Menu)"),
                tr("双击", "Double"),
                tr("长按（背光）", "Hold (Light)"),
            ],
            _ => gesture_titles(),
        }
    }

    pub fn has_voice(&self) -> bool {
        self.inputs.iter().any(|key| key == "options")
    }

    pub fn supports(&self, key: &str) -> bool {
        self.inputs.iter().any(|input| input == key)
    }

    /// Whether the remote itself can keep streaming after the key is released.
    pub fn supports_mic_toggle(&self) -> bool {
        self.id == "google-g9n9n" || self.is_g10()
    }

    pub fn voice_tap_available(&self, using_remote_microphone: bool) -> bool {
        self.has_voice() && (!using_remote_microphone || self.supports_mic_toggle())
    }

    pub fn supports_voice_hold(&self) -> bool {
        !self.is_g10()
    }

    pub(crate) fn supports_software_hold(&self, key: &str) -> bool {
        !(self.is_g10() && matches!(key, "buttonB" | "menu" | "home"))
    }
}

pub fn remotes() -> &'static [Remote] {
    #[derive(Deserialize)]
    struct Catalog {
        version: u32,
        remotes: Vec<Remote>,
    }
    static REMOTES: LazyLock<Vec<Remote>> = LazyLock::new(|| {
        let data = include_str!("../../../../../shared/devices/remotes.json");
        let catalog: Catalog = serde_json::from_str(data).expect("设备目录格式错误");
        assert_eq!(catalog.version, 1);
        // New catalog entries require a Windows adapter before becoming selectable.
        ["xiaomi-rc001", "xiaomi-rc003-ms", "google-g9n9n", G10_ID]
            .into_iter()
            .map(|id| {
                let mut remote = catalog
                    .remotes
                    .iter()
                    .find(|r| r.id == id)
                    .expect("设备目录缺少型号")
                    .clone();
                // As on macOS, AC Search is handled as the dedicated voice
                // input in addition to the base keys exported by Swift.
                if remote.is_g10() && !remote.has_voice() {
                    remote.inputs.push("options".into());
                }
                remote
            })
            .collect()
    });
    &REMOTES
}

pub fn key_name(key: &str) -> &str {
    match key {
        "buttonA" => tr("确认 OK", "OK"),
        "buttonB" => tr("返回", "Back"),
        "buttonY" => tr("自定义键", "Custom"),
        "options" => tr("语音键", "Voice"),
        "menu" => tr("菜单", "Menu"),
        "home" => tr("主页", "Home"),
        "power" => tr("电源键", "Power"),
        "dpadUp" => tr("上", "Up"),
        "dpadDown" => tr("下", "Down"),
        "dpadLeft" => tr("左", "Left"),
        "dpadRight" => tr("右", "Right"),
        "leftShoulder" => tr("音量 −", "Volume −"),
        "rightShoulder" => tr("音量 +", "Volume +"),
        "playPause" => tr("播放 / 暂停", "Play / Pause"),
        "inputSource" => tr("输入源", "Input"),
        "mute" => tr("静音", "Mute"),
        "youtube" => "YouTube",
        "netflix" => "Netflix",
        "pageUp" => tr("上一页", "Page Up"),
        "pageDown" => tr("下一页", "Page Down"),
        "delete" => tr("删除", "Delete"),
        _ => key,
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    #[default]
    Disabled,
    Shortcut(String),
    Text(String),
    Phrase(String),
    PhraseEnglish(String),
    Macro(String),
    OpenApp(String),
    SwitchApp,
    Switcher,
    ShowDesktop,
    TaskView,
    VolumeUp,
    VolumeDown,
    Mute,
    PlayPause,
    MouseMode,
    LeftClick,
    RightClick,
    ScrollUp,
    ScrollDown,
    StopMapping,
    Overview,
    PhrasePad,
    RapidDelete,
}

impl Action {
    pub fn label(&self) -> String {
        match self {
            Self::Disabled => tr("未设置", "Unassigned"),
            Self::Shortcut(keys) => return keys.clone(),
            Self::Text(text) => {
                return tr_format!(
                    "输入 {}",
                    "Type {}",
                    text.chars().take(24).collect::<String>()
                );
            }
            Self::Phrase(_) => tr("常用语", "Phrase"),
            Self::PhraseEnglish(_) => tr("英文常用语", "English phrase"),
            Self::Macro(_) => tr("组合动作", "Macro"),
            Self::OpenApp(exe) => return tr_format!("切换到 {exe}", "Switch to {exe}"),
            Self::SwitchApp => tr("切换应用 (Alt+Tab)", "Switch apps (Alt+Tab)"),
            Self::Switcher => tr("打开运行中的应用列表", "Show running apps"),
            Self::ShowDesktop => tr("显示桌面", "Show desktop"),
            Self::TaskView => tr("查看所有窗口 (Win+Tab)", "Task View (Win+Tab)"),
            Self::VolumeUp => tr("系统音量 +", "Volume +"),
            Self::VolumeDown => tr("系统音量 −", "Volume −"),
            Self::Mute => tr("系统静音", "Mute audio"),
            Self::PlayPause => tr("播放 / 暂停", "Play / Pause"),
            Self::MouseMode => tr("切换鼠标模式", "Toggle mouse mode"),
            Self::LeftClick => tr("鼠标左键", "Left click"),
            Self::RightClick => tr("鼠标右键", "Right click"),
            Self::ScrollUp => tr("向上滚动", "Scroll up"),
            Self::ScrollDown => tr("向下滚动", "Scroll down"),
            Self::StopMapping => tr("停止遥控器映射", "Pause mapping"),
            Self::Overview => tr("查看快捷键", "Show shortcuts"),
            Self::PhrasePad => tr("唤出常用语", "Show phrases"),
            Self::RapidDelete => tr("快速删除（按住连续退格）", "Hold to delete"),
        }
        .to_owned()
    }

    pub fn can_be_step(&self) -> bool {
        !matches!(
            self,
            Self::Disabled
                | Self::MouseMode
                | Self::StopMapping
                | Self::SwitchApp
                | Self::Switcher
                | Self::Overview
                | Self::PhrasePad
        )
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Eq, PartialEq)]
pub struct Binding {
    pub single: Action,
    pub double: Action,
    pub long: Action,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub bindings: Map<Binding>,
}

impl Profile {
    pub fn display_name(&self) -> &str {
        if english() {
            if self.id == "default" && self.name == "默认方案" {
                return "Default";
            }
            if let Some(name) = self.name.strip_suffix(" 按键方案")
                && BUILTINS
                    .iter()
                    .any(|(exe, app)| *app == name && self.id.eq_ignore_ascii_case(exe))
            {
                return name;
            }
        }
        &self.name
    }

    /// Saving an unchanged translated preset must preserve the stored name.
    pub fn rename(&mut self, name: &str) {
        if self.display_name() != name {
            name.clone_into(&mut self.name);
        }
    }

    pub fn new(id: String, name: String, remote: &Remote) -> Self {
        use Action::*;
        let mut bindings = Map::new();
        for key in &remote.inputs {
            let single = match key.as_str() {
                "options" => continue,
                "buttonA" => Shortcut("Enter".into()),
                "buttonB" if remote.is_g10() => Shortcut("Esc".into()),
                "buttonB" => Shortcut("Backspace".into()),
                "dpadUp" => Shortcut("Up".into()),
                "dpadDown" => Shortcut("Down".into()),
                "dpadLeft" => Shortcut("Left".into()),
                "dpadRight" => Shortcut("Right".into()),
                "menu" | "youtube" => Overview,
                "netflix" => PhrasePad,
                "power" if !remote.is_g10() => Switcher,
                "home" => ShowDesktop,
                "buttonY" | "inputSource" => SwitchApp,
                "rightShoulder" => VolumeUp,
                "leftShoulder" => VolumeDown,
                "mute" => Mute,
                "playPause" => PlayPause,
                "pageUp" => Shortcut("PageUp".into()),
                "pageDown" => Shortcut("PageDown".into()),
                "delete" => Shortcut("Backspace".into()),
                _ => Disabled,
            };
            let mut binding = Binding {
                single,
                ..Binding::default()
            };
            match key.as_str() {
                "buttonA" => binding.long = PhrasePad,
                "buttonB" if !remote.is_g10() => binding.long = RapidDelete,
                "delete" => binding.long = RapidDelete,
                "menu" | "youtube" if !remote.is_g10() => binding.double = MouseMode,
                _ => {}
            }
            bindings.insert(key.clone(), binding);
        }
        Self { id, name, bindings }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct RemoteSettings {
    pub profiles: Vec<Profile>,
    // Recomputed from the foreground on startup, even for imported v1 files.
    pub active_profile: String,
    #[serde(default)]
    pub edited_profile: String,
    pub default_profile: String,
    pub globals: Map<Binding>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) global_slots: Vec<GlobalSlot>,
    pub mouse_speed: i32,
    pub mouse_left: String,
    pub mouse_right: String,
    pub voice_shortcut: String,
    pub voice_toggle: bool,
    // Previously both modes shared voice_shortcut. Preserve that value for
    // both until the user explicitly edits one of the modes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternate_voice_shortcut: Option<String>,
    /// None lets existing Ctrl+Alt configurations use WeType detection.
    /// An explicit preference also supports custom shortcuts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wechat_tap_sync: Option<bool>,
    pub remote_mic: bool,
    pub audio_device: String,
    pub gain_db: u8,
}

impl RemoteSettings {
    pub fn voice_shortcut_for(&self, toggle: bool) -> &str {
        if toggle != self.voice_toggle
            && let Some(other) = &self.alternate_voice_shortcut
        {
            return other;
        }
        &self.voice_shortcut
    }

    pub fn is_left_ctrl_alt(shortcut: &str) -> bool {
        let keys = shortcut.to_ascii_lowercase();
        let mut parts = keys.split('+').map(str::trim);
        matches!(
            (parts.next(), parts.next(), parts.next()),
            (Some("ctrl" | "control"), Some("alt"), None)
                | (Some("alt"), Some("ctrl" | "control"), None)
                | (Some("lctrl"), Some("lalt"), None)
                | (Some("lalt"), Some("lctrl"), None)
        )
    }

    pub fn sync_wechat(&self) -> bool {
        self.remote_mic
            && self.voice_toggle
            && self
                .wechat_tap_sync
                .unwrap_or_else(|| Self::is_left_ctrl_alt(&self.voice_shortcut))
    }

    pub fn set_voice_toggle(&mut self, toggle: bool) {
        if self.voice_toggle != toggle {
            if let Some(other) = &mut self.alternate_voice_shortcut {
                std::mem::swap(&mut self.voice_shortcut, other);
            }
            self.voice_toggle = toggle;
        }
    }

    pub fn set_voice_shortcut(&mut self, value: String) {
        if self.voice_shortcut != value {
            self.alternate_voice_shortcut
                .get_or_insert_with(|| self.voice_shortcut.clone());
            self.voice_shortcut = value;
        }
    }

    pub fn clear_mouse_conflicts(&mut self, remote: &Remote) -> bool {
        let mut changed = false;
        for key in [&mut self.mouse_left, &mut self.mouse_right] {
            if self.globals.contains_key(remote.physical_input(key)) {
                key.clear();
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn new(remote: &Remote, macros: &[Macro]) -> Self {
        use Action::*;
        let globals = remote
            .default_global_keys()
            .into_iter()
            .map(|key| {
                let (single, double, long) = match key {
                    "power" => (Switcher, Disabled, StopMapping),
                    "buttonB" => (Shortcut("Esc".into()), Disabled, ShowDesktop),
                    "menu" => (PlayPause, SwitchApp, TaskView),
                    "home" => (ShowDesktop, Shortcut("Esc".into()), Disabled),
                    _ => (SwitchApp, TaskView, ShowDesktop),
                };
                (
                    key.to_owned(),
                    Binding {
                        single,
                        double,
                        long,
                    },
                )
            })
            .collect();
        let mut profiles = vec![crate::presets::profile(
            "default".into(),
            "默认方案".into(),
            remote,
            macros,
        )];
        profiles.extend(BUILTINS.iter().map(|(exe, name)| {
            crate::presets::profile(
                exe.to_ascii_lowercase(),
                format!("{name} 按键方案"),
                remote,
                macros,
            )
        }));
        Self {
            profiles,
            mouse_speed: 21,
            mouse_left: "buttonA".into(),
            mouse_right: if remote.is_g10() {
                String::new()
            } else {
                "buttonB".into()
            },
            active_profile: "default".into(),
            edited_profile: "default".into(),
            default_profile: "default".into(),
            globals,
            global_slots: Vec::new(),
            voice_shortcut: "Ctrl+Alt+V".into(),
            voice_toggle: remote.supports_mic_toggle(),
            alternate_voice_shortcut: None,
            wechat_tap_sync: None,
            remote_mic: false,
            audio_device: String::new(),
            gain_db: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct AppBinding {
    pub exe: String,
    pub name: String,
    pub enabled: bool,
    pub profiles: Map<String>,
}

pub(crate) const BUILTINS: &[(&str, &str)] = &[
    ("ChatGPT.exe", "ChatGPT"),
    ("Claude.exe", "Claude"),
    ("Cursor.exe", "Cursor"),
    ("DeepSeek.exe", "DeepSeek"),
    ("WorkBuddy.exe", "WorkBuddy"),
    ("OpenCode.exe", "OpenCode"),
];

pub fn is_builtin_app(exe: &str) -> bool {
    BUILTINS
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case(exe))
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Phrase {
    pub id: String,
    pub title: String,
    pub text: String,
    pub english_title: String,
    pub english_text: String,
}

static DEFAULT_PHRASES: LazyLock<Vec<Phrase>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct Presets {
        version: u32,
        phrases: Vec<Phrase>,
    }
    let data = include_str!("../../../../../shared/presets/phrases.json");
    let presets: Presets = serde_json::from_str(data).expect("常用语目录格式错误");
    assert_eq!(presets.version, 1);
    presets.phrases
});

impl Phrase {
    // The second field is a translation only for untouched catalog entries.
    // Custom phrases can store any two messages, in any language.
    fn show_english_preset(&self) -> bool {
        english() && !self.english_title.is_empty() && DEFAULT_PHRASES.contains(self)
    }

    pub fn display_title(&self) -> &str {
        if self.show_english_preset() {
            &self.english_title
        } else if !self.title.trim().is_empty() {
            &self.title
        } else if !self.english_title.trim().is_empty() {
            &self.english_title
        } else {
            tr("未命名常用语", "Untitled phrase")
        }
    }

    pub fn preview_text(&self) -> &str {
        if self.show_english_preset() || self.text.trim().is_empty() {
            &self.english_text
        } else {
            &self.text
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Step {
    pub action: Action,
    pub delay_ms: u64,
}

#[derive(Clone, Debug, Serialize, Eq, PartialEq)]
pub struct Macro {
    pub id: String,
    pub name: String,
    pub tags: Vec<String>,
    pub steps: Vec<Step>,
}

impl Macro {
    pub(crate) fn shortcuts(id: &str, name: &str, keys: &[&str]) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            tags: general_tags(),
            steps: keys
                .iter()
                .map(|key| Step {
                    action: Action::Shortcut((*key).into()),
                    delay_ms: 50,
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Eq, PartialEq)]
pub struct Stats {
    pub presses: u64,
    pub voice_ms: u64,
    pub by_key: Map<u64>,
    #[serde(default)]
    pub days: BTreeMap<u32, crate::statistics::Daily>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub version: u32,
    pub selected_remote: String,
    pub mapping_enabled: bool,
    pub theme: String,
    #[serde(default)]
    pub accent: Accent,
    #[serde(default)]
    pub show_prefix: bool,
    #[serde(default)]
    pub start_hidden: bool,
    #[serde(default)]
    pub macro_tags: Vec<MacroTag>,
    pub setup_done: bool,
    pub remotes: Map<RemoteSettings>,
    pub apps: Vec<AppBinding>,
    pub phrases: Vec<Phrase>,
    pub phrase_pad: Map<String>,
    pub macros: Vec<Macro>,
    pub stats: Stats,
}

impl Default for Settings {
    fn default() -> Self {
        let macros = crate::presets::macros();
        let apps = BUILTINS
            .iter()
            .map(|(exe, name)| AppBinding {
                exe: (*exe).into(),
                name: (*name).into(),
                enabled: true,
                profiles: remotes()
                    .iter()
                    .map(|remote| (remote.id.clone(), exe.to_ascii_lowercase()))
                    .collect(),
            })
            .collect();
        Self {
            version: 1,
            selected_remote: remotes()[0].id.clone(),
            mapping_enabled: true,
            theme: "system".into(),
            accent: Accent::default(),
            show_prefix: false,
            start_hidden: false,
            macro_tags: vec![],
            setup_done: false,
            remotes: remotes()
                .iter()
                .map(|remote| (remote.id.clone(), RemoteSettings::new(remote, &macros)))
                .collect(),
            apps,
            phrase_pad: PAD_KEYS
                .into_iter()
                .zip([1, 12, 5, 10, 2])
                .map(|(key, number)| {
                    (
                        key.to_string(),
                        format!("A1F00000-0000-4000-8000-{number:012}"),
                    )
                })
                .collect(),
            phrases: DEFAULT_PHRASES.clone(),
            macros,
            stats: Stats::default(),
        }
    }
}

#[derive(Default, Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Accent {
    #[default]
    Graphite,
    Cobalt,
    Teal,
    Iris,
}

impl Settings {
    pub fn profile_prefix(&self) -> &'static str {
        if !self.show_prefix {
            return "";
        }
        match self.selected_remote.as_str() {
            "xiaomi-rc001" => "RC1-",
            "xiaomi-rc003-ms" => "RC3-",
            "google-g9n9n" => "G9N-",
            G10_ID => "G10-",
            _ => "",
        }
    }

    // If an existing custom name matches a translated preset, keep that preset's
    // original name. Pickers can then distinguish it without renaming user data.
    pub fn profile_name<'a>(&self, profile: &'a Profile) -> &'a str {
        let name = profile.display_name();
        if name != profile.name
            && self
                .current()
                .profiles
                .iter()
                .any(|other| other.name.trim().eq_ignore_ascii_case(name))
        {
            &profile.name
        } else {
            name
        }
    }

    pub fn profile_label(&self, profile: &Profile) -> String {
        format!("{}{}", self.profile_prefix(), self.profile_name(profile))
    }

    pub fn macro_name<'a>(&self, item: &'a Macro) -> &'a str {
        let name = item.display_name();
        if name != item.name
            && self
                .macros
                .iter()
                .any(|other| other.name.trim().eq_ignore_ascii_case(name))
        {
            &item.name
        } else {
            name
        }
    }

    pub fn remote(&self) -> &'static Remote {
        remotes()
            .iter()
            .find(|r| r.id == self.selected_remote)
            .expect("未配置的遥控器型号")
    }

    pub fn current(&self) -> &RemoteSettings {
        &self.remotes[&self.selected_remote]
    }

    pub fn current_mut(&mut self) -> &mut RemoteSettings {
        self.remotes
            .get_mut(&self.selected_remote)
            .expect("未配置的遥控器型号")
    }

    pub fn voice_tap_enabled(&self) -> bool {
        self.current().voice_toggle && self.remote().voice_tap_available(self.current().remote_mic)
    }

    pub fn set_remote_microphone(&mut self, enabled: bool) {
        let tap_available = self.remote().voice_tap_available(enabled);
        let current = self.current_mut();
        current.remote_mic = enabled;
        if !tap_available {
            current.set_voice_toggle(false);
        }
    }

    pub fn profile(&self) -> &Profile {
        let remote = self.current();
        remote
            .profiles
            .iter()
            .find(|profile| profile.id == remote.active_profile)
            .expect("方案不存在")
    }

    pub fn profile_mut(&mut self) -> &mut Profile {
        let remote = self.current_mut();
        remote
            .profiles
            .iter_mut()
            .find(|profile| profile.id == remote.active_profile)
            .expect("方案不存在")
    }

    pub fn edited_profile(&self) -> &Profile {
        let remote = self.current();
        remote
            .profiles
            .iter()
            .find(|profile| profile.id == remote.edited_profile)
            .expect("编辑方案不存在")
    }

    pub fn edited_profile_mut(&mut self) -> &mut Profile {
        let remote = self.current_mut();
        remote
            .profiles
            .iter_mut()
            .find(|profile| profile.id == remote.edited_profile)
            .expect("编辑方案不存在")
    }

    pub fn editing_binding(&self, key: &str) -> Binding {
        self.profile_binding(self.edited_profile(), key)
    }

    pub fn activate_app(&mut self, exe: &str) -> bool {
        let profile = self
            .apps
            .iter()
            .find(|app| app.enabled && app.exe.eq_ignore_ascii_case(exe))
            .and_then(|app| app.profiles.get(&self.selected_remote))
            .unwrap_or(&self.current().default_profile);
        if profile == &self.current().active_profile {
            return false;
        }
        self.current_mut().active_profile = profile.clone();
        true
    }

    /// Move all gestures together and clear any displaced mouse assignment.
    pub fn move_global(&mut self, source: &str, target: &str) -> bool {
        let Some(index) = self
            .global_inputs()
            .iter()
            .position(|key| *key == Some(source))
        else {
            return false;
        };
        self.set_global_input(index, Some(target))
    }

    pub fn effective_binding(&self, key: &str) -> Binding {
        self.profile_binding(self.profile(), key)
    }

    /// One row per physical key. A G10 profile stores Home separately,
    /// while a global assignment stores it in Back's long-press slot.
    pub fn profile_binding(&self, profile: &Profile, key: &str) -> Binding {
        let remote = self.remote();
        if !remote.supports(key) || key == "options" {
            return Binding::default();
        }
        let physical = remote.physical_input(key);
        let global = self.current().globals.get(physical);
        let mut binding = global
            .or_else(|| profile.bindings.get(physical))
            .cloned()
            .unwrap_or_default();
        if remote.is_g10() {
            if physical == "buttonB" && global.is_none() {
                binding.long = profile
                    .bindings
                    .get("home")
                    .map(|b| b.single.clone())
                    .unwrap_or_default();
            }
            if key == "home" {
                return Binding {
                    single: binding.long,
                    ..Binding::default()
                };
            }
            if key == "menu" {
                binding.long = Action::Disabled;
            }
        }
        binding
    }

    /// Edit a single visible cell without overwriting dormant gestures, even
    /// if the foreground application has changed since the editor opened.
    pub fn set_binding_action(
        &mut self,
        profile: &str,
        key: &str,
        slot: usize,
        action: Action,
    ) -> Result<(), &'static str> {
        let remote = self.remote();
        if !remote.supports(key)
            || key == "options"
            || slot > 2
            || remote.is_g10() && ((key == "menu" && slot == 2) || (key == "home" && slot != 0))
        {
            return Err(tr(
                "此按键不支持所选手势",
                "This button does not support that gesture.",
            ));
        }
        let config = self.current_mut();
        let physical = remote.physical_input(key);
        let (binding, slot) = if let Some(global) = config.globals.get_mut(physical) {
            (global, if key != physical { 2 } else { slot })
        } else {
            let profile = config
                .profiles
                .iter_mut()
                .find(|p| p.id == profile)
                .ok_or(tr(
                    "方案已变更，请重新选择",
                    "The profile has changed. Select it again.",
                ))?;
            let (key, slot) = if remote.is_g10() && key == "buttonB" && slot == 2 {
                ("home", 0)
            } else {
                (key, slot)
            };
            (profile.bindings.entry(key.into()).or_default(), slot)
        };
        match slot {
            0 => binding.single = action,
            1 => binding.double = action,
            _ => binding.long = action,
        }
        Ok(())
    }

    pub fn action_label(&self, action: &Action) -> String {
        match action {
            Action::Phrase(id) | Action::PhraseEnglish(id) => {
                self.phrases.iter().find(|p| &p.id == id).map(|p| {
                    if matches!(action, Action::PhraseEnglish(_)) && !p.english_title.is_empty() {
                        p.english_title.clone()
                    } else {
                        p.display_title().to_owned()
                    }
                })
            }
            Action::Macro(id) => self
                .macros
                .iter()
                .find(|m| &m.id == id)
                .map(|m| self.macro_name(m).to_owned()),
            _ => None,
        }
        .unwrap_or_else(|| action.label())
    }
}

pub fn valid_exe(exe: &str) -> bool {
    exe.len() > 4
        && exe.len() <= 255
        && exe.trim() == exe
        && exe.to_ascii_lowercase().ends_with(".exe")
        && !exe.starts_with('.')
        && !exe.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !exe.chars().any(char::is_control)
}

fn is_voice_modifier(key: &str) -> bool {
    VOICE_MODIFIER_KEYS
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(key))
}

pub fn valid_shortcut(shortcut: &str) -> bool {
    let mut modifiers = Vec::new();
    let mut keys = shortcut.split('+').peekable();
    while let Some(part) = keys.next() {
        let key = part.trim().to_ascii_lowercase();
        let modifier = match key.as_str() {
            "ctrl" | "control" => "ctrl",
            "win" | "windows" | "meta" => "win",
            "alt" => "alt",
            "shift" => "shift",
            // The voice picker can pair distinct physical modifiers,
            // including opposite sides of the same modifier family.
            _ if is_voice_modifier(&key) => {
                if !modifiers.is_empty() {
                    return false;
                }
                let Some(second) = keys.next().map(str::trim) else {
                    return true;
                };
                return keys.next().is_none()
                    && is_voice_modifier(second)
                    && !key.eq_ignore_ascii_case(second);
            }
            _ if keys.peek().is_some() => return false,
            "lshift" | "rshift" => return modifiers.is_empty(),
            _ => {
                let named = [
                    "esc",
                    "escape",
                    "enter",
                    "return",
                    "tab",
                    "space",
                    "capslock",
                    "help",
                    "numclear",
                    "numequals",
                    "numdivide",
                    "nummultiply",
                    "numsubtract",
                    "numadd",
                    "numdecimal",
                    "numenter",
                    "backspace",
                    "delete",
                    "del",
                    "insert",
                    "home",
                    "end",
                    "pageup",
                    "pagedown",
                    "up",
                    "down",
                    "left",
                    "right",
                    "volumeup",
                    "volumedown",
                    "mute",
                    "playpause",
                    "browserback",
                    "browserforward",
                    ",",
                    ".",
                    "-",
                    "=",
                    "/",
                    "[",
                    "]",
                    ";",
                    "'",
                    "\\",
                    "\u{60}",
                ];
                return (key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric())
                    || matches!(key.as_bytes(), [b'n', b'u', b'm', b'0'..=b'9'])
                    || key
                        .strip_prefix('f')
                        .and_then(|n| n.parse::<u8>().ok())
                        .is_some_and(|n| (1..=24).contains(&n))
                    || named.contains(&key.as_str());
            }
        };
        if modifiers.contains(&modifier) {
            return false;
        }
        modifiers.push(modifier);
    }
    !modifiers.is_empty()
}

/// A macro can use the same child repeatedly. The path only contains active
/// calls, while the step budget spans the entire expansion.
#[derive(Default)]
struct MacroPlan<'a> {
    stack: Vec<&'a str>,
    count: usize,
    at_ms: u64,
    events: Vec<(u64, &'a Action)>,
}

impl<'a> MacroPlan<'a> {
    fn expand(&mut self, settings: &'a Settings, id: &str) -> Result<(), String> {
        let item = settings.macros.iter().find(|item| item.id == id).ok_or(tr(
            "组合动作不存在，请重新选择",
            "The macro is missing. Select another.",
        ))?;
        if self.stack.contains(&item.id.as_str()) {
            return Err(tr_format!(
                "组合动作「{}」包含循环引用",
                "Macro “{}” contains a circular reference.",
                item.name
            ));
        }
        self.stack.push(&item.id);
        for step in &item.steps {
            self.count += 1;
            if self.count > MAX_MACRO_STEPS {
                return Err(tr("组合动作展开后超过 100 个步骤，请减少步骤或嵌套", "This macro contains over 100 steps. Reduce the number of steps or nested macros.").into());
            }
            if !step.action.can_be_step() || step.delay_ms > 60_000 {
                return Err(tr_format!(
                    "组合动作「{}」含有不支持的步骤或等待超过 60 秒",
                    "Macro “{}” contains an unsupported step or a delay over 60 seconds.",
                    item.name
                ));
            }
            if let Action::Macro(child) = &step.action {
                self.expand(settings, child)?;
            } else {
                self.events.push((self.at_ms, &step.action));
            }
            self.at_ms = self.at_ms.saturating_add(step.delay_ms);
        }
        self.stack.pop();
        Ok(())
    }
}

impl Settings {
    pub(crate) fn validate_plan(&self, id: &str) -> Result<(), String> {
        MacroPlan::default().expand(self, id)
    }

    /// Resolve phrase contents and nested calls before the first output so
    /// edits while the timer is running only affect subsequent invocations.
    pub fn macro_plan(&self, id: &str, start_ms: u64) -> Result<Vec<(u64, Action)>, String> {
        let mut plan = MacroPlan {
            at_ms: start_ms,
            ..MacroPlan::default()
        };
        plan.expand(self, id)?;
        plan.events
            .into_iter()
            .map(|(offset, action)| {
                self.validate_action(action)?;
                let resolved = match action {
                    Action::Phrase(id) | Action::PhraseEnglish(id) => {
                        let phrase = self
                            .phrases
                            .iter()
                            .find(|p| p.id == *id)
                            .ok_or(tr("常用语不存在", "Phrase not found"))?;
                        Action::Text(if matches!(action, Action::PhraseEnglish(_)) {
                            phrase.english_text.clone()
                        } else {
                            phrase.text.clone()
                        })
                    }
                    _ => action.clone(),
                };
                Ok((offset, resolved))
            })
            .collect()
    }
}

#[cfg(test)]
mod foreground_tests {
    use super::*;

    #[derive(Deserialize)]
    struct Fixture {
        version: u32,
        steps: Vec<Step>,
    }

    #[derive(Deserialize)]
    struct Step {
        front: String,
        edit: Option<String>,
        enabled: Option<bool>,
        bound: Option<bool>,
        expected: String,
    }

    #[test]
    fn shared_foreground_replay_keeps_edits_separate_for_every_remote() {
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../../../../shared/fixtures/application-binding.json"
        ))
        .unwrap();
        assert_eq!(fixture.version, 1);
        assert!(!fixture.steps.is_empty());
        for remote in remotes() {
            let mut s = Settings {
                selected_remote: remote.id.clone(),
                ..Settings::default()
            };
            let mut edited = s.current().edited_profile.clone();
            for step in &fixture.steps {
                let exe = format!("{}.exe", step.front);
                if let Some(edit) = &step.edit {
                    edited = format!("{edit}.exe");
                    s.current_mut().edited_profile.clone_from(&edited);
                }
                if step.enabled.is_some() || step.bound.is_some() {
                    let app = s
                        .apps
                        .iter_mut()
                        .find(|a| a.exe.eq_ignore_ascii_case(&exe))
                        .unwrap();
                    if let Some(enabled) = step.enabled {
                        app.enabled = enabled;
                    }
                    match step.bound {
                        Some(false) => {
                            app.profiles.remove(&remote.id);
                        }
                        Some(true) => {
                            app.profiles.insert(remote.id.clone(), exe.clone());
                        }
                        None => {}
                    }
                }
                s.activate_app(&exe);
                let expected = if step.expected == "default" {
                    "default".to_owned()
                } else {
                    format!("{}.exe", step.expected)
                };
                assert_eq!(s.profile().id, expected, "{} {exe}", remote.id);
                assert_eq!(s.edited_profile().id, edited);
            }
            let restored = Settings::from_json(&s.to_json().unwrap()).unwrap();
            assert_eq!(restored.edited_profile().id, edited);
        }
    }

    #[test]
    fn legacy_selection_becomes_edit_target_and_reset_does_not_follow_focus() {
        let mut s = Settings::default();
        s.activate_app("Cursor.exe");
        let mut legacy = serde_json::to_value(&s).unwrap();
        for remote in legacy["remotes"].as_object_mut().unwrap().values_mut() {
            remote.as_object_mut().unwrap().remove("edited_profile");
        }
        let mut s = Settings::from_json(&legacy.to_string()).unwrap();
        let cursor = s.edited_profile().clone();
        assert_eq!(cursor.id, "cursor.exe");
        s.activate_app("Claude.exe");
        let active = s.profile().clone();
        s.edited_profile_mut().bindings.clear();
        s.reset_edited_profile();
        assert_eq!(s.edited_profile(), &cursor);
        assert_eq!(s.profile(), &active);
    }

    #[test]
    fn deleting_and_undoing_the_edit_target_never_selects_it_for_dispatch() {
        let mut s = Settings::default();
        s.activate_app("Cursor.exe");
        let mut copy = s.profile().clone();
        copy.id = "copy".into();
        copy.name = "Copy".into();
        s.current_mut().edited_profile.clone_from(&copy.id);
        let i = s.current().profiles.len();
        s.current_mut().profiles.push(copy);
        let mut history = UndoHistory::default();
        history
            .delete(&mut s, LibraryItem::Profile(i), "Cursor.exe", |_| Ok(()))
            .unwrap();
        assert_eq!(s.edited_profile().id, "default");
        assert_eq!(s.profile().id, "cursor.exe");
        history.undo(&mut s, "Cursor.exe", |_| Ok(())).unwrap();
        assert_eq!(s.edited_profile().id, "copy");
        assert_eq!(s.profile().id, "cursor.exe");
    }
}
