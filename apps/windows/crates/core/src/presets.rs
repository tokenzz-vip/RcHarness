//! Windows desktop shortcuts and their sources are listed in docs/features/windows-presets.md.
use crate::language::english;
use crate::model::{Action, BUILTINS, Macro, Map, Profile, Remote, Settings};
use std::sync::LazyLock;

// Stable command ID suffix, original name, English label, Windows shortcut.
type Command = (&'static str, &'static str, &'static str, &'static str);

fn commands(app: &str) -> &'static [Command] {
    match app {
        "chatgpt" => &[
            ("new", "新建会话", "New chat", "Ctrl+N"),
            ("recent1", "转到最近聊天1", "Recent 1", "Ctrl+Alt+1"),
            ("recent2", "转到最近聊天2", "Recent 2", "Ctrl+Alt+2"),
            ("recent3", "转到最近聊天3", "Recent 3", "Ctrl+Alt+3"),
            ("recent4", "转到最近聊天4", "Recent 4", "Ctrl+Alt+4"),
            ("recent5", "转到最近聊天5", "Recent 5", "Ctrl+Alt+5"),
            ("recent6", "转到最近聊天6", "Recent 6", "Ctrl+Alt+6"),
            ("commands", "打开命令菜单", "Commands", "Ctrl+Shift+P"),
            ("temporary", "新建临时聊天", "Temp chat", "Ctrl+Shift+N"),
            (
                "previous",
                "上一个会话或标签页",
                "Prev chat",
                "Ctrl+Shift+Tab",
            ),
            ("next", "下一个会话或标签页", "Next chat", "Ctrl+Tab"),
        ],
        "claude" => &[
            ("new", "新建会话", "New chat", "Ctrl+N"),
            ("env1", "选择环境1", "Env 1", "Alt+1"),
            ("env2", "选择环境2", "Env 2", "Alt+2"),
            ("env3", "选择环境3", "Env 3", "Alt+3"),
            ("env4", "选择环境4", "Env 4", "Alt+4"),
            ("env5", "选择环境5", "Env 5", "Alt+5"),
            ("env6", "选择环境6", "Env 6", "Alt+6"),
            ("environment", "新建环境", "New env", "Alt+0"),
            ("previous", "上一个会话", "Prev chat", "Ctrl+Shift+Tab"),
            ("next", "下一个会话", "Next chat", "Ctrl+Tab"),
            ("view", "循环视图模式", "Cycle view", "Ctrl+O"),
            ("browser", "切换浏览器面板", "Browser", "Ctrl+Shift+B"),
            ("terminal", "切换终端面板", "Terminal", "Ctrl+`"),
            ("diff", "切换差异面板", "Diff panel", "Ctrl+Shift+D"),
            ("model", "打开模型菜单", "Models", "Ctrl+Shift+I"),
            ("effort", "打开努力程度菜单", "Effort", "Ctrl+Shift+E"),
            ("side", "打开侧边聊天", "Side chat", "Ctrl+;"),
        ],
        "cursor" => &[
            ("new", "新建会话", "New chat", "Ctrl+N"),
            ("side", "切换侧边面板", "Side panel", "Ctrl+I"),
            ("previous", "上一个会话", "Prev chat", "Ctrl+["),
            ("next", "下一个会话", "Next chat", "Ctrl+]"),
            ("commands", "打开命令面板", "Commands", "Ctrl+Shift+P"),
            ("model", "循环切换 AI 模型", "Next model", "Ctrl+/"),
            ("mode", "循环切换 Agent 模式", "Next mode", "Shift+Tab"),
            ("layout", "切换 Agent 布局", "Layout", "Ctrl+E"),
            ("tab", "新建会话标签页", "New tab", "Ctrl+T"),
            ("message", "切换到下一条消息", "Next msg", "Tab"),
            ("modes", "打开模式菜单", "Modes", "Ctrl+."),
        ],
        "deepseek" => &[
            ("new", "新建会话", "New chat", "Ctrl+N"),
            ("search", "搜索会话", "Find chat", "Ctrl+K"),
            ("workspace", "添加工作区", "Add workspace", "Ctrl+O"),
            ("fork", "分叉会话", "Fork chat", "Ctrl+Alt+F"),
            ("right", "切换右侧面板", "Right panel", "Ctrl+Alt+B"),
            ("left", "切换左侧栏", "Left sidebar", "Ctrl+B"),
            ("files", "浏览工作区文件", "Find files", "Ctrl+P"),
            ("increase", "放大内容字号", "Text size +", "Ctrl+="),
            ("decrease", "缩小内容字号", "Text size −", "Ctrl+-"),
            ("split", "分割面板", "Split panel", "Ctrl+\\"),
            (
                "fullscreen",
                "切换面板全屏",
                "Full screen",
                "Ctrl+Alt+Enter",
            ),
        ],
        "workbuddy" => &[
            ("locate", "定位当前任务", "Find task", "Ctrl+Shift+E"),
            ("previous", "上一个任务", "Prev task", "Ctrl+["),
            ("next", "下一个任务", "Next task", "Ctrl+]"),
            ("search", "全局搜索", "Search", "Ctrl+K"),
        ],
        "opencode" => &[
            ("new", "新建会话", "New chat", "Ctrl+N"),
            ("tab1", "转到会话标签页1", "Tab 1", "Ctrl+1"),
            ("tab2", "转到会话标签页2", "Tab 2", "Ctrl+2"),
            ("tab3", "转到会话标签页3", "Tab 3", "Ctrl+3"),
            ("tab4", "转到会话标签页4", "Tab 4", "Ctrl+4"),
            ("tab5", "转到会话标签页5", "Tab 5", "Ctrl+5"),
            ("tab6", "转到会话标签页6", "Tab 6", "Ctrl+6"),
            ("sidebar", "切换侧边栏", "Sidebar", "Ctrl+Shift+B"),
            ("window", "新建窗口", "New window", "Ctrl+Shift+N"),
            ("previous", "上一个会话", "Prev chat", "Alt+Up"),
            ("next", "下一个会话", "Next chat", "Alt+Down"),
        ],
        _ => &[],
    }
}

const GENERAL: &[(&str, &str, &str, &[&str])] = &[
    (
        "select-copy",
        "全选并复制",
        "Select all and copy",
        &["Ctrl+A", "Ctrl+C"],
    ),
    (
        "select-paste",
        "全选并粘贴",
        "Select all and paste",
        &["Ctrl+A", "Ctrl+V"],
    ),
];

impl Macro {
    /// A renamed preset is user content, even when its ID is still built in.
    pub fn display_name(&self) -> &str {
        if english() {
            self.english_name()
        } else {
            &self.name
        }
    }

    fn english_name(&self) -> &str {
        self.preset_labels()
            .map_or(self.name.as_str(), |(_, translated)| translated)
    }

    fn preset_labels(&self) -> Option<&'static (String, String)> {
        static LABELS: LazyLock<Map<(String, String)>> = LazyLock::new(|| {
            let mut labels = Map::new();
            for &(id, original, translated, _) in GENERAL {
                labels.insert(id.to_owned(), (original.to_owned(), translated.to_owned()));
            }
            for (_, name) in BUILTINS {
                let app = name.to_ascii_lowercase();
                for (command, original, translated, _) in commands(&app) {
                    labels.insert(
                        format!("win-{app}-{command}"),
                        (format!("{name}-{original}"), format!("{name}-{translated}")),
                    );
                }
            }
            labels
        });
        LABELS
            .get(&self.id)
            .filter(|(original, _)| *original == self.name)
    }
}

pub(crate) fn macros() -> Vec<Macro> {
    let mut macros: Vec<_> = GENERAL
        .iter()
        .map(|(id, name, _, keys)| Macro::shortcuts(id, name, keys))
        .collect();
    for (_, name) in BUILTINS {
        let app = name.to_ascii_lowercase();
        for (command, title, _, keys) in commands(&app) {
            let mut item = Macro::shortcuts(
                &format!("win-{app}-{command}"),
                &format!("{name}-{title}"),
                &[keys],
            );
            item.tags = vec![app.clone()];
            macros.push(item);
        }
    }
    macros
}

pub(crate) fn profile(id: String, name: String, remote: &Remote, macros: &[Macro]) -> Profile {
    let mut profile = Profile::new(id, name, remote);
    let preset = match profile.id.as_str() {
        "default" => "chatgpt.exe",
        id => id,
    };
    let Some((_, name)) = BUILTINS
        .iter()
        .find(|(exe, _)| exe.eq_ignore_ascii_case(preset))
    else {
        return profile;
    };
    let app = name.to_ascii_lowercase();
    let chrome = remote.supports("youtube");
    let (navigation, menu, menu_double) = match app.as_str() {
        "chatgpt" => (
            [
                "recent1", "recent2", "recent3", "recent4", "recent5", "recent6",
            ],
            "commands",
            "temporary",
        ),
        "claude" if chrome => (
            ["view", "browser", "terminal", "diff", "model", "effort"],
            "next",
            "side",
        ),
        "claude" => (
            ["env1", "env2", "env3", "env4", "env5", "env6"],
            "next",
            "environment",
        ),
        "cursor" if chrome => (
            ["side", "message", "commands", "modes", "model", "mode"],
            "layout",
            "tab",
        ),
        "cursor" => (
            ["side", "next", "commands", "previous", "model", "mode"],
            "layout",
            "tab",
        ),
        "deepseek" => (
            [
                if chrome { "workspace" } else { "search" },
                "right",
                "files",
                "left",
                "increase",
                "decrease",
            ],
            "search",
            "fork",
        ),
        "opencode" => (
            ["tab1", "tab2", "tab3", "tab4", "tab5", "tab6"],
            "sidebar",
            "window",
        ),
        "workbuddy" => (["locate", "next", "search", "previous", "", ""], "", ""),
        _ => return profile,
    };

    let action = |command: &str| {
        let Some((_, title, _, _)) = commands(&app).iter().find(|(key, _, _, _)| *key == command)
        else {
            return Action::Disabled;
        };
        let id = format!("win-{app}-{command}");
        macros
            .iter()
            .find(|item| item.id == id)
            .or_else(|| {
                let label = format!("{name}-{title}");
                macros
                    .iter()
                    .find(|item| item.name.trim().eq_ignore_ascii_case(&label))
            })
            .map_or(Action::Disabled, |item| Action::Macro(item.id.clone()))
    };
    for (key, command) in [
        "dpadUp",
        "dpadRight",
        "dpadDown",
        "dpadLeft",
        "rightShoulder",
        "leftShoulder",
    ]
    .into_iter()
    .zip(navigation)
    {
        if let Some(binding) = profile.bindings.get_mut(key) {
            binding.double = action(command);
        }
    }
    if let Some(binding) = profile.bindings.get_mut("buttonA") {
        binding.double = action("new");
    }
    let key = if chrome { "youtube" } else { "menu" };
    if let Some(binding) = profile.bindings.get_mut(key) {
        if !menu.is_empty() {
            binding.single = action(menu);
        }
        // The firmware owns G10's long Menu press. Leave the per-app
        // double tap unset so removing the global restores immediate Menu.
        if !menu_double.is_empty() && !remote.is_g10() {
            binding.double = action(menu_double);
        }
    }
    if chrome {
        let extras = if app == "deepseek" {
            ["split", "fullscreen"]
        } else {
            ["previous", "next"]
        };
        for (key, command) in ["mute", "netflix"].into_iter().zip(extras) {
            if let Some(binding) = profile.bindings.get_mut(key) {
                binding.single = Action::Disabled;
                binding.double = action(command);
            }
        }
    }
    if remote.id == "xiaomi-rc001" && app == "chatgpt" {
        for (key, long) in [
            ("dpadUp", action("previous")),
            ("dpadDown", action("next")),
            ("menu", Action::Overview),
        ] {
            if let Some(binding) = profile.bindings.get_mut(key) {
                binding.long = long;
            }
        }
    }
    profile
}

impl Settings {
    /// Only compact an unrenamed application preset. The editor, tooltips and
    /// accessibility labels keep the full, disambiguated name.
    pub fn macro_card_title(&self, id: &str) -> Option<&str> {
        let item = self.macros.iter().find(|m| m.id == id)?;
        let name = self.macro_name(item);
        if item.preset_labels().is_none() {
            return Some(name);
        }
        let Some((_, title)) = name.split_once('-') else {
            return Some(name);
        };
        let title = if title.starts_with("转到最近聊天") {
            title.trim_start_matches("转到")
        } else if title.starts_with("转到会话标签页") {
            title.trim_start_matches("转到会话")
        } else {
            title.strip_suffix("或标签页").unwrap_or(title)
        };
        Some(title)
    }

    pub fn reset_active_profile(&mut self) {
        *self.profile_mut() = self.restored_profile(self.profile());
    }

    pub fn reset_edited_profile(&mut self) {
        *self.edited_profile_mut() = self.restored_profile(self.edited_profile());
    }

    fn restored_profile(&self, current: &Profile) -> Profile {
        profile(
            current.id.clone(),
            current.name.clone(),
            self.remote(),
            &self.macros,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unchanged_builtin_names_get_english_labels() {
        for mut item in macros() {
            let original = item.name.clone();
            assert_ne!(item.english_name(), original);
            item.name = "我的组合动作".into();
            assert_eq!(item.english_name(), item.name);
            item.name = original;
            item.id = "custom".into();
            assert_eq!(item.english_name(), item.name);
        }
    }
}
