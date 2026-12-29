//! Windows desktop shortcuts and their sources are listed in docs/features/windows-presets.md.
use crate::model::{Action, BUILTINS, Macro, Profile, Remote, Settings};

// Stable command ID suffix, editable label, Windows shortcut.
fn commands(app: &str) -> &'static [(&'static str, &'static str, &'static str)] {
    match app {
        "chatgpt" => &[
            ("new", "新建会话", "Ctrl+N"),
            ("recent1", "转到最近聊天1", "Ctrl+Alt+1"),
            ("recent2", "转到最近聊天2", "Ctrl+Alt+2"),
            ("recent3", "转到最近聊天3", "Ctrl+Alt+3"),
            ("recent4", "转到最近聊天4", "Ctrl+Alt+4"),
            ("recent5", "转到最近聊天5", "Ctrl+Alt+5"),
            ("recent6", "转到最近聊天6", "Ctrl+Alt+6"),
            ("commands", "打开命令菜单", "Ctrl+Shift+P"),
            ("temporary", "新建临时聊天", "Ctrl+Shift+N"),
            ("previous", "上一个会话或标签页", "Ctrl+Shift+Tab"),
            ("next", "下一个会话或标签页", "Ctrl+Tab"),
        ],
        "claude" => &[
            ("new", "新建会话", "Ctrl+N"),
            ("env1", "选择环境1", "Alt+1"),
            ("env2", "选择环境2", "Alt+2"),
            ("env3", "选择环境3", "Alt+3"),
            ("env4", "选择环境4", "Alt+4"),
            ("env5", "选择环境5", "Alt+5"),
            ("env6", "选择环境6", "Alt+6"),
            ("environment", "新建环境", "Alt+0"),
            ("previous", "上一个会话", "Ctrl+Shift+Tab"),
            ("next", "下一个会话", "Ctrl+Tab"),
            ("view", "循环视图模式", "Ctrl+O"),
            ("browser", "切换浏览器面板", "Ctrl+Shift+B"),
            ("terminal", "切换终端面板", "Ctrl+`"),
            ("diff", "切换差异面板", "Ctrl+Shift+D"),
            ("model", "打开模型菜单", "Ctrl+Shift+I"),
            ("effort", "打开努力程度菜单", "Ctrl+Shift+E"),
            ("side", "打开侧边聊天", "Ctrl+;"),
        ],
        "cursor" => &[
            ("new", "新建会话", "Ctrl+N"),
            ("side", "切换侧边面板", "Ctrl+I"),
            ("previous", "上一个会话", "Ctrl+["),
            ("next", "下一个会话", "Ctrl+]"),
            ("commands", "打开命令面板", "Ctrl+Shift+P"),
            ("model", "循环切换 AI 模型", "Ctrl+/"),
            ("mode", "循环切换 Agent 模式", "Shift+Tab"),
            ("layout", "切换 Agent 布局", "Ctrl+E"),
            ("tab", "新建会话标签页", "Ctrl+T"),
            ("message", "切换到下一条消息", "Tab"),
            ("modes", "打开模式菜单", "Ctrl+."),
        ],
        "deepseek" => &[
            ("new", "新建会话", "Ctrl+N"),
            ("search", "搜索会话", "Ctrl+K"),
            ("workspace", "添加工作区", "Ctrl+O"),
            ("fork", "分叉会话", "Ctrl+Alt+F"),
            ("right", "切换右侧面板", "Ctrl+Alt+B"),
            ("left", "切换左侧栏", "Ctrl+B"),
            ("files", "浏览工作区文件", "Ctrl+P"),
            ("increase", "放大内容字号", "Ctrl+="),
            ("decrease", "缩小内容字号", "Ctrl+-"),
            ("split", "分割面板", "Ctrl+\\"),
            ("fullscreen", "切换面板全屏", "Ctrl+Alt+Enter"),
        ],
        "workbuddy" => &[
            ("locate", "定位当前任务", "Ctrl+Shift+E"),
            ("previous", "上一个任务", "Ctrl+["),
            ("next", "下一个任务", "Ctrl+]"),
            ("search", "全局搜索", "Ctrl+K"),
        ],
        "opencode" => &[
            ("new", "新建会话", "Ctrl+N"),
            ("tab1", "转到会话标签页1", "Ctrl+1"),
            ("tab2", "转到会话标签页2", "Ctrl+2"),
            ("tab3", "转到会话标签页3", "Ctrl+3"),
            ("tab4", "转到会话标签页4", "Ctrl+4"),
            ("tab5", "转到会话标签页5", "Ctrl+5"),
            ("tab6", "转到会话标签页6", "Ctrl+6"),
            ("sidebar", "切换侧边栏", "Ctrl+Shift+B"),
            ("window", "新建窗口", "Ctrl+Shift+N"),
            ("previous", "上一个会话", "Alt+Up"),
            ("next", "下一个会话", "Alt+Down"),
        ],
        _ => &[],
    }
}

pub(crate) fn macros() -> Vec<Macro> {
    let mut macros = vec![
        Macro::shortcuts("select-copy", "全选并复制", &["Ctrl+A", "Ctrl+C"]),
        Macro::shortcuts("select-paste", "全选并粘贴", &["Ctrl+A", "Ctrl+V"]),
    ];
    for (_, name) in BUILTINS {
        let app = name.to_ascii_lowercase();
        for (command, title, keys) in commands(&app) {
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
        let Some((_, title, _)) = commands(&app).iter().find(|(key, _, _)| *key == command) else {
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
    pub fn reset_active_profile(&mut self) {
        let current = self.profile();
        *self.profile_mut() = profile(
            current.id.clone(),
            current.name.clone(),
            self.remote(),
            &self.macros,
        );
    }
}
