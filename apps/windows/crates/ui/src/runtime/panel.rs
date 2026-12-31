//! Non-activating overlays keep the foreground editor as the input target.
//! Each phrase pad freezes just its five assignments at the moment it opens.
use super::*;
use platform::{PopupBody, PopupContent, desktop::FocusTarget};
use rcharness_core::{
    engine::{MouseBinding, Navigation, Selection, mouse_binding},
    gestures::{Gesture, GestureRecognizer, Input, Output},
};
use std::collections::BTreeSet;

pub(super) enum Panel {
    Overview {
        mouse: bool,
        held: BTreeSet<&'static str>,
    },
    Switcher {
        apps: Vec<(String, String)>,
        selected: usize,
        // An app appearing in an initially empty switcher cannot inherit
        // the opening press's confirmation timer.
        auto_confirm: bool,
        navigation: Navigation,
        target: Option<FocusTarget>,
    },
    Phrases {
        items: Map<Phrase>,
        gestures: Map<GestureRecognizer>,
        empty_field: Option<Gesture>,
        target: Option<FocusTarget>,
    },
}

#[cfg(not(test))]
fn target() -> Option<FocusTarget> {
    platform::desktop::focus_target()
}

#[cfg(test)]
fn target() -> Option<FocusTarget> {
    Some(FocusTarget::default())
}

fn candidates(s: &Settings, running: &[String]) -> Vec<(String, String)> {
    s.apps
        .iter()
        .filter(|a| a.enabled && running.iter().any(|e| e.eq_ignore_ascii_case(&a.exe)))
        .map(|a| (a.exe.clone(), a.name.clone()))
        .collect()
}

fn navigate(apps: &[(String, String)], selected: &mut usize, selection: Selection) -> Response {
    if apps.is_empty() && !matches!(selection, Selection::Cancel) {
        return Response::Stay;
    }
    match selection {
        Selection::Previous => *selected = (*selected + apps.len() - 1) % apps.len(),
        Selection::Next => *selected = (*selected + 1) % apps.len(),
        Selection::Confirm => return Response::Execute(Action::OpenApp(apps[*selected].0.clone())),
        Selection::Cancel => return Response::Close,
        Selection::Stay => return Response::Stay,
    }
    Response::Redraw
}

pub(super) enum Response {
    Stay,
    Redraw,
    Close,
    Execute(Action),
}

impl Panel {
    pub(super) fn captures_input(&self) -> bool {
        matches!(self, Self::Phrases { .. } | Self::Switcher { .. })
    }

    pub(super) fn overview(mouse: bool, held: &BTreeSet<&'static str>) -> Self {
        Self::Overview {
            mouse,
            held: held.clone(),
        }
    }

    pub(super) fn phrases(s: &Settings) -> Self {
        let items: Map<_> = s
            .phrase_pad
            .iter()
            .filter_map(|(key, id)| {
                s.phrases
                    .iter()
                    .find(|p| &p.id == id)
                    .map(|p| (key.clone(), p.clone()))
            })
            .collect();
        Self::Phrases {
            items,
            gestures: Map::new(),
            empty_field: None,
            target: target(),
        }
    }
    pub(super) fn switcher(
        s: &Settings,
        running: &[String],
        front: &str,
        trigger: String,
        held: bool,
        at_ms: u64,
    ) -> Self {
        let apps = candidates(s, running);
        let selected = apps
            .iter()
            .position(|(exe, _)| exe.eq_ignore_ascii_case(front))
            .unwrap_or(0);
        Self::Switcher {
            auto_confirm: !apps.is_empty(),
            apps,
            selected,
            navigation: Navigation::for_remote(s.remote(), trigger, held, at_ms),
            target: target(),
        }
    }

    /// A click names the executable from the frame that was actually drawn.
    /// Never use its old index as a fallback after apps have changed.
    pub(super) fn click_app(&self, exe: &str, settings: &Settings, running: &[String]) -> Response {
        let Self::Switcher { apps, .. } = self else {
            return Response::Stay;
        };
        if !self.focused()
            || !apps.iter().any(|(name, _)| name.eq_ignore_ascii_case(exe))
            || !settings
                .apps
                .iter()
                .any(|a| a.enabled && a.exe.eq_ignore_ascii_case(exe))
            || !running.iter().any(|name| name.eq_ignore_ascii_case(exe))
        {
            return Response::Close;
        }
        Response::Execute(Action::OpenApp(exe.to_owned()))
    }

    /// Refresh the process list without losing the selected executable.
    pub(super) fn refresh_apps(&mut self, s: &Settings, running: &[String]) -> Response {
        let Self::Switcher { apps, selected, .. } = self else {
            return Response::Stay;
        };
        let next = candidates(s, running);
        if *apps == next {
            return Response::Stay;
        }
        if apps.is_empty() {
            *apps = next;
            *selected = 0;
            return Response::Redraw;
        }
        let Some(index) = next
            .iter()
            .position(|(candidate, _)| candidate.eq_ignore_ascii_case(&apps[*selected].0))
        else {
            // A disappearing target must not auto-confirm its neighbour.
            return Response::Close;
        };
        *selected = index;
        *apps = next;
        Response::Redraw
    }

    pub(super) fn content(&self, s: &Settings, foreground_known: bool) -> PopupContent {
        match self {
            Self::Overview { mouse, held } => {
                let rows = s
                    .remote()
                    .physical_inputs()
                    .map(|key| {
                        let b = s.effective_binding(key);
                        let name = crate::mapping::mapping_name(s.remote(), key).to_owned();
                        if key == "options" {
                            let mut row = [name, "—".into(), "—".into(), "—".into()];
                            let tap = s.voice_tap_enabled();
                            row[if tap { 1 } else { 3 }] =
                                crate::shortcut::display(s.current().voice_shortcut_for(tap));
                            return row;
                        }
                        let pointer = |key: &str, binding: &Binding| {
                            if !mouse || !foreground_known {
                                return None;
                            }
                            let button = mouse_binding(s, key, binding)?;
                            let action = match button {
                                MouseBinding::Move => {
                                    tr_format!("向{}移动指针", "Move pointer {}", key_name(key))
                                }
                                MouseBinding::Left => tr("鼠标左键", "Left click").into(),
                                MouseBinding::Right => tr("鼠标右键", "Right click").into(),
                            };
                            Some(action)
                        };
                        let label = |action: &Action| {
                            if action == &Action::Disabled
                                || !foreground_known && !s.current().globals.contains_key(key)
                            {
                                "—".to_owned()
                            } else if *mouse && action == &Action::MouseMode {
                                s.action_label(action)
                            } else {
                                crate::mapping::card_title(s, action)
                            }
                        };
                        let hold = if crate::mapping::backlight(s.remote(), key, 2) {
                            tr("切换背光", "Toggle backlight").into()
                        } else if s.remote().is_g10() && key == "buttonB" {
                            pointer("home", &s.effective_binding("home"))
                                .unwrap_or_else(|| label(&b.long))
                        } else {
                            label(&b.long)
                        };
                        if let Some(click) = pointer(key, &b) {
                            let hold = if s.remote().is_g10()
                                && matches!(key.as_str(), "buttonB" | "menu")
                            {
                                hold
                            } else {
                                String::new()
                            };
                            return [name, click, String::new(), hold];
                        }
                        [name, label(&b.single), label(&b.double), hold]
                    })
                    .collect();
                let remote = s.remote();
                let (left, right) = crate::mapping::overview_layout(&remote.artwork);
                let columns = [left, right].map(|column| {
                    column
                        .into_iter()
                        .filter_map(|(key, y)| {
                            let i = remote.physical_inputs().position(|input| input == key)?;
                            Some((i, (y * 1000.).round() as u16))
                        })
                        .collect()
                });
                PopupContent {
                    title: tr("查看快捷键", "Shortcuts").into(),
                    subtitle: format!(
                        "{} · {}",
                        if foreground_known {
                            s.profile_label(s.profile())
                        } else {
                            tr("无法确认前台应用", "No foreground app").to_owned()
                        },
                        remote.display_name()
                    ),
                    hint: String::new(),
                    accent: s.accent,
                    body: PopupBody::Shortcuts {
                        mouse: *mouse,
                        pressed: remote
                            .physical_inputs()
                            .map(|key| held.iter().any(|input| remote.physical_input(input) == key))
                            .collect(),
                        remote,
                        columns,
                        scopes: remote
                            .physical_inputs()
                            .map(|key| {
                                if key == "options" || s.current().globals.contains_key(key) {
                                    tr("全局", "Global")
                                } else if *mouse
                                    && !(remote.is_g10()
                                        && matches!(key.as_str(), "buttonB" | "menu"))
                                    && mouse_binding(s, key, &s.effective_binding(key)).is_some()
                                {
                                    tr("鼠标模式", "Mouse")
                                } else {
                                    ""
                                }
                            })
                            .collect(),
                        header: [
                            tr("方向键", "D-pad"),
                            tr("单击", "Tap"),
                            tr("双击", "Double"),
                            tr("长按", "Hold"),
                        ]
                        .map(str::to_owned),
                        rows,
                    },
                }
            }
            Self::Switcher {
                apps,
                selected,
                navigation,
                ..
            } => PopupContent {
                title: tr("运行中的应用", "Running apps").into(),
                subtitle: apps.len().to_string(),
                hint: match navigation.trigger() {
                    _ if apps.is_empty() => tr("Esc 关闭", "Esc to close"),
                    "buttonA" => tr(
                        "← → 选择     停留 2 秒切换     返回 / 主页 关闭",
                        "← → Select     Wait 2s to switch     Back / Home to close",
                    ),
                    "buttonB" | "home" if s.remote().is_g10() => tr(
                        "← → 选择     确认 OK 切换     菜单 关闭",
                        "← → Select     OK to switch     Menu to close",
                    ),
                    "buttonB" => tr(
                        "← → 选择     确认 OK 切换     主页 关闭",
                        "← → Select     OK to switch     Home to close",
                    ),
                    "home" => tr(
                        "← → 选择     确认 OK 切换     返回 关闭",
                        "← → Select     OK to switch     Back to close",
                    ),
                    "dpadLeft" | "dpadRight" => tr(
                        "↑ ↓ 选择     确认 OK 切换     返回 / 主页 关闭",
                        "↑ ↓ Select     OK to switch     Back / Home to close",
                    ),
                    _ => tr(
                        "← → 选择     确认 OK 切换     返回 / 主页 关闭",
                        "← → Select     OK to switch     Back / Home to close",
                    ),
                }
                .into(),
                accent: s.accent,
                body: PopupBody::Apps {
                    apps: apps.clone(),
                    selected: *selected,
                },
            },
            Self::Phrases {
                items, empty_field, ..
            } => PopupContent {
                title: tr("常用语", "Phrases").into(),
                subtitle: tr("返回 / 主页 / Esc 关闭", "Back / Home / Esc to close").into(),
                hint: match empty_field {
                    Some(Gesture::Double) => tr("这条常用语的内容2为空。", "Text 2 is empty."),
                    Some(_) => tr("这条常用语的内容1为空。", "Text 1 is empty."),
                    None if items.is_empty() => tr(
                        "先在常用语页分配常用语",
                        "Assign phrases on the Phrases page first.",
                    ),
                    None => tr(
                        "单击输入内容1 · 双击输入内容2",
                        "Tap for text 1 · Double-tap for text 2",
                    ),
                }
                .to_owned(),
                accent: s.accent,
                body: PopupBody::Phrases(Box::new(std::array::from_fn(|i| {
                    let label = ["↑", "↓", "←", "→", "OK"][i].to_owned();
                    match items.get(PAD_KEYS[i]) {
                        Some(phrase) => {
                            let title = [&phrase.title, &phrase.english_title]
                                .into_iter()
                                .find(|s| !s.trim().is_empty())
                                .cloned()
                                .unwrap_or_else(|| {
                                    tr("未命名常用语", "Untitled phrase").to_owned()
                                });
                            [label, title, phrase.english_title.clone()]
                        }
                        None => [label, String::new(), String::new()],
                    }
                }))),
            },
        }
    }

    // Check immediately before acting, including when the pending single
    // gesture expires between two foreground-process polls.
    fn focused(&self) -> bool {
        match self {
            Self::Overview { .. } => true,
            Self::Phrases { target: old, .. } | Self::Switcher { target: old, .. } => {
                old.is_some() && *old == target()
            }
        }
    }

    fn select(&mut self, key: &str, outputs: Vec<Output>) -> Response {
        let Self::Phrases {
            items,
            empty_field,
            gestures,
            ..
        } = self
        else {
            return Response::Stay;
        };
        let Some(event) = outputs.iter().find(|event| event.pressed) else {
            return Response::Stay;
        };
        let Some(phrase) = items.get(key) else {
            return Response::Stay;
        };
        let value = if event.gesture == Gesture::Double {
            &phrase.english_text
        } else {
            &phrase.text
        };
        if value.is_empty() {
            gestures.clear();
            *empty_field = Some(event.gesture);
            return Response::Redraw;
        }
        Response::Execute(Action::Text(value.clone()))
    }
    pub(super) fn advance(&mut self, at: u64) -> Response {
        if !self.focused() {
            return Response::Close;
        }
        match self {
            Self::Phrases { gestures, .. } => {
                let due = gestures
                    .iter()
                    .filter_map(|(key, g)| g.next_deadline_ms().map(|ms| (ms, key)))
                    .filter(|(ms, _)| *ms <= at)
                    .min()
                    .map(|(_, key)| key.clone());
                if let Some(key) = due {
                    let events = gestures.get_mut(&key).unwrap().advance(at);
                    return self.select(&key, events);
                }
                Response::Stay
            }
            Self::Switcher {
                apps,
                selected,
                navigation,
                auto_confirm,
                ..
            } => {
                if *auto_confirm {
                    navigate(apps, selected, navigation.advance(at))
                } else {
                    Response::Stay
                }
            }
            Self::Overview { .. } => Response::Stay,
        }
    }

    pub(super) fn click(&mut self, index: usize, at: u64) -> Response {
        let Some(&key) = PAD_KEYS.get(index) else {
            return Response::Stay;
        };
        if !matches!(self, Self::Phrases { .. }) {
            return Response::Stay;
        }
        match self.handle(key, Input::Down, at) {
            Response::Stay => self.handle(key, Input::Up, at),
            response => response,
        }
    }

    pub(super) fn handle(&mut self, key: &str, input: Input, at: u64) -> Response {
        if input == Input::Cancel || !self.focused() {
            return Response::Close;
        }
        match self {
            Self::Phrases {
                gestures, items, ..
            } if PAD_KEYS.contains(&key) => {
                if !items.contains_key(key) {
                    return Response::Stay;
                }
                let events = gestures
                    .entry(key.into())
                    .or_insert_with(|| GestureRecognizer::new(true, false))
                    .handle(at, input);
                self.select(key, events)
            }
            Self::Switcher {
                apps,
                selected,
                navigation,
                auto_confirm,
                ..
            } => {
                let selection = navigation.handle(key, input, at);
                if !apps.is_empty() && matches!(selection, Selection::Next | Selection::Previous) {
                    *auto_confirm = true;
                }
                navigate(apps, selected, selection)
            }
            Self::Phrases { .. }
                if input == Input::Down && matches!(key, "buttonB" | "home" | "menu") =>
            {
                Response::Close
            }
            _ => Response::Stay,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mouse_selection_uses_the_same_single_and_double_tap_window() {
        let s = Settings::default();
        let id = &s.phrase_pad["buttonA"];
        let phrase = s.phrases.iter().find(|p| &p.id == id).unwrap();
        let mut p = Panel::phrases(&s);
        assert!(matches!(p.click(4, 0), Response::Stay));
        assert!(matches!(p.advance(299), Response::Stay));
        assert!(
            matches!(p.click(4,299),Response::Execute(Action::Text(v)) if v==phrase.english_text)
        );
        assert!(matches!(p.click(4, 900), Response::Stay));
        assert!(matches!(p.advance(1200),Response::Execute(Action::Text(v)) if v==phrase.text));
    }

    #[test]
    fn five_way_selection_freezes_contents_and_waits_for_a_second_press() {
        let mut settings = Settings::default();
        let p = settings.phrases[0].clone();
        settings.phrase_pad.insert("buttonA".into(), p.id);
        let mut panel = Panel::phrases(&settings);
        settings.phrases.clear();
        panel.handle("buttonA", Input::Down, 0);
        panel.handle("buttonA", Input::Up, 20);
        assert!(matches!(panel.advance(319), Response::Stay));
        assert!(matches!(panel.advance(320),Response::Execute(Action::Text(v)) if v==p.text));
        panel.handle("buttonA", Input::Down, 400);
        panel.handle("buttonA", Input::Up, 450);
        panel.handle("buttonA", Input::Down, 500);
        assert!(
            matches!(panel.handle("buttonA",Input::Up,550),Response::Execute(Action::Text(v)) if v==p.english_text)
        );
        assert!(matches!(panel.advance(850), Response::Stay));
    }
    #[test]
    fn mouse_selection_rechecks_the_displayed_executable_focus_and_live_apps() {
        let mut s = Settings::default();
        let names: Vec<_> = s.apps.iter().take(3).map(|a| a.exe.clone()).collect();
        let mut panel = Panel::switcher(&s, &names[..2], &names[0], "power".into(), false, 0);
        assert!(
            matches!(panel.click_app(&names[1],&s,&names),Response::Execute(Action::OpenApp(exe)) if exe == names[1])
        );
        // Not displayed, no longer running, disabled or lost focus.
        assert!(matches!(
            panel.click_app(&names[2], &s, &names),
            Response::Close
        ));
        assert!(matches!(
            panel.click_app(&names[1], &s, &names[..1]),
            Response::Close
        ));
        s.apps[1].enabled = false;
        assert!(matches!(
            panel.click_app(&names[1], &s, &names),
            Response::Close
        ));
        let Panel::Switcher { target, .. } = &mut panel else {
            unreachable!()
        };
        *target = None;
        assert!(matches!(
            panel.click_app(&names[0], &s, &names),
            Response::Close
        ));
    }

    #[test]
    fn a_mouse_press_suspends_the_timeout_until_navigation_resumes() {
        let s = Settings::default();
        let names: Vec<_> = s.apps.iter().take(3).map(|a| a.exe.clone()).collect();
        let mut panel = Panel::switcher(&s, &names, &names[0], "power".into(), false, 0);
        let Panel::Switcher { auto_confirm, .. } = &mut panel else {
            unreachable!()
        };
        *auto_confirm = false;
        assert!(matches!(panel.advance(2000), Response::Stay));
        assert!(matches!(
            panel.handle("dpadRight", Input::Down, 2200),
            Response::Redraw
        ));
        assert!(
            matches!(panel.advance(4200),Response::Execute(Action::OpenApp(exe)) if exe == names[1])
        );
    }

    #[test]
    fn empty_switcher_cannot_confirm_a_late_arrival_without_user_input() {
        let s = Settings::default();
        let names: Vec<_> = s.apps.iter().take(2).map(|a| a.exe.clone()).collect();
        let mut panel = Panel::switcher(&s, &[], "other", "power".into(), false, 0);
        assert_eq!(panel.content(&s, true).subtitle, "0");
        assert!(matches!(panel.refresh_apps(&s, &[]), Response::Stay));
        assert!(matches!(
            panel.handle("dpadLeft", Input::Down, 1),
            Response::Stay
        ));
        assert!(matches!(
            panel.handle("buttonA", Input::Down, 2),
            Response::Stay
        ));
        assert!(matches!(panel.advance(3000), Response::Stay));
        assert!(matches!(panel.refresh_apps(&s, &names), Response::Redraw));
        assert!(matches!(panel.advance(3100), Response::Stay));
        assert!(matches!(
            panel.handle("dpadRight", Input::Down, 3150),
            Response::Redraw
        ));
        assert!(
            matches!(panel.advance(5150),Response::Execute(Action::OpenApp(exe)) if exe == names[1])
        );
        let mut panel = Panel::switcher(&s, &[], "other", "power".into(), false, 0);
        assert!(matches!(
            panel.handle("buttonB", Input::Down, 10),
            Response::Close
        ));
    }

    #[test]
    fn empty_phrase_feedback_identifies_the_requested_side_and_falls_back_to_second_title() {
        let mut s = Settings::default();
        let id = s.phrase_pad["buttonA"].clone();
        let phrase = s.phrases.iter_mut().find(|p| p.id == id).unwrap();
        phrase.title = "  ".into();
        phrase.english_title = "Second title".into();
        phrase.text.clear();
        phrase.english_text.clear();
        let mut panel = Panel::phrases(&s);
        let PopupBody::Phrases(cards) = panel.content(&s, true).body else {
            unreachable!()
        };
        assert_eq!(cards[4][1], "Second title");
        assert!(matches!(panel.click(4, 0), Response::Stay));
        assert!(matches!(panel.advance(300), Response::Redraw));
        assert_eq!(panel.content(&s, true).hint, "这条常用语的内容1为空。");
        assert!(matches!(panel.click(4, 600), Response::Stay));
        assert!(matches!(panel.click(4, 650), Response::Redraw));
        assert_eq!(panel.content(&s, true).hint, "这条常用语的内容2为空。");
        s.phrase_pad.clear();
        let mut panel = Panel::phrases(&s);
        assert!(matches!(panel.click(0, 0), Response::Stay));
        assert!(matches!(panel.advance(1000), Response::Stay));
        assert_eq!(panel.content(&s, true).hint, "先在常用语页分配常用语");
    }

    #[test]
    fn switcher_ignores_disabled_and_stopped_apps() {
        let mut s = Settings::default();
        s.apps[1].enabled = false;
        let names: Vec<_> = s.apps.iter().take(3).map(|a| a.exe.clone()).collect();
        let mut panel = Panel::switcher(&s, &names, &names[0], "power".into(), false, 0);
        assert!(
            matches!(panel.handle("buttonA",Input::Down,0),Response::Execute(Action::OpenApp(e)) if e==names[0])
        );
        let mut panel = Panel::switcher(&s, &names, &names[0], "power".into(), false, 0);
        panel.handle("dpadLeft", Input::Down, 1);
        assert!(
            matches!(panel.handle("buttonA",Input::Down,2),Response::Execute(Action::OpenApp(e)) if e==names[2])
        );
    }

    #[test]
    fn held_trigger_takes_priority_over_back_and_auto_activates_after_release() {
        let s = Settings::default();
        let names: Vec<_> = s.apps.iter().take(3).map(|a| a.exe.clone()).collect();
        let mut list = Panel::switcher(&s, &names, "other", "buttonB".into(), true, 0);
        assert!(matches!(list.advance(349), Response::Stay));
        assert!(matches!(list.advance(350), Response::Redraw));
        assert!(matches!(
            list.handle("buttonB", Input::Down, 400),
            Response::Stay
        ));
        assert!(matches!(list.advance(470), Response::Redraw));
        assert!(matches!(
            list.handle("buttonB", Input::Up, 500),
            Response::Stay
        ));
        assert!(matches!(list.advance(2499), Response::Stay));
        assert!(
            matches!(list.advance(2500), Response::Execute(Action::OpenApp(e)) if e == names[2])
        );
    }

    #[test]
    fn refreshing_running_apps_tracks_selected_app_and_closes_if_empty() {
        let mut s = Settings::default();
        let names: Vec<_> = s.apps.iter().take(4).map(|a| a.exe.clone()).collect();
        let mut list = Panel::switcher(&s, &names, &names[2], "power".into(), false, 0);
        s.apps[1].enabled = false;
        assert!(matches!(list.refresh_apps(&s, &names), Response::Redraw));
        assert!(matches!(list.refresh_apps(&s, &names), Response::Stay));
        assert!(
            matches!(list.handle("buttonA", Input::Down, 20), Response::Execute(Action::OpenApp(e)) if e == names[2])
        );
        assert!(matches!(list.refresh_apps(&s, &[]), Response::Close));
        assert!(matches!(
            list.refresh_apps(&s, &names[..2]),
            Response::Close
        ));
    }

    #[test]
    fn cancelled_or_unfocused_phrase_selection_never_produces_text() {
        let s = Settings::default();
        for reason in ["focus", "cancel", "menu"] {
            let mut panel = Panel::phrases(&s);
            panel.handle("buttonA", Input::Down, 1);
            panel.handle("buttonA", Input::Up, 2);
            assert!(matches!(
                panel.handle("options", Input::Down, 20),
                Response::Stay
            ));
            let result = match reason {
                "focus" => {
                    let Panel::Phrases { target, .. } = &mut panel else {
                        unreachable!()
                    };
                    *target = None;
                    panel.advance(302)
                }
                "cancel" => panel.handle("buttonA", Input::Cancel, 302),
                _ => panel.handle("menu", Input::Down, 302),
            };
            assert!(matches!(result, Response::Close), "{reason}");
        }
    }

    #[test]
    fn overdue_phrase_gestures_follow_time_instead_of_key_order() {
        let s = Settings::default();
        let mut panel = Panel::phrases(&s);
        panel.handle("dpadUp", Input::Down, 0);
        panel.handle("dpadUp", Input::Up, 1);
        panel.handle("buttonA", Input::Down, 2);
        panel.handle("buttonA", Input::Up, 3);
        let first = s
            .phrases
            .iter()
            .find(|p| p.id == s.phrase_pad["dpadUp"])
            .unwrap();
        assert!(
            matches!(panel.advance(900), Response::Execute(Action::Text(text)) if text == first.text)
        );
    }

    #[test]
    fn only_shortcuts_leave_input_and_timers_with_the_engine() {
        let s = Settings {
            selected_remote: G10_ID.into(),
            ..Settings::default()
        };
        assert!(Panel::phrases(&s).captures_input());
        assert!(Panel::switcher(&s, &[], "", "power".into(), false, 0).captures_input());
        let p = Panel::overview(false, &BTreeSet::from(["home", "dpadLeft"]));
        assert!(!p.captures_input());
        let PopupBody::Shortcuts {
            remote, pressed, ..
        } = p.content(&s, true).body
        else {
            unreachable!()
        };
        assert_eq!(pressed.len(), remote.physical_inputs().count());
        for (key, down) in remote.physical_inputs().zip(pressed) {
            assert_eq!(down, matches!(key.as_str(), "buttonB" | "dpadLeft"));
        }
    }

    #[test]
    fn shortcut_overview_tracks_the_running_profile_and_hides_unknown_targets() {
        let mut s = Settings::default();
        s.current_mut().edited_profile = "claude.exe".into();
        s.activate_app("Cursor.exe");
        s.profile_mut().bindings.get_mut("buttonA").unwrap().single =
            Action::Shortcut("Ctrl+H".into());
        let overview = Panel::overview(false, &BTreeSet::new());
        let content = overview.content(&s, true);
        assert!(content.subtitle.contains("Cursor"));
        let PopupBody::Shortcuts { rows, .. } = content.body else {
            unreachable!()
        };
        let ok = s
            .remote()
            .physical_inputs()
            .position(|key| key == "buttonA")
            .unwrap();
        assert_eq!(rows[ok][1], crate::shortcut::display("Ctrl+H"));
        let content = overview.content(&s, false);
        assert!(!content.subtitle.contains("Cursor"));
        let PopupBody::Shortcuts { rows, .. } = content.body else {
            unreachable!()
        };
        assert_eq!(&rows[ok][1..], ["—", "—", "—"]);
        let power = s
            .remote()
            .physical_inputs()
            .position(|key| key == "power")
            .unwrap();
        assert_ne!(rows[power][1], "—");
    }

    #[test]
    fn mouse_overview_keeps_global_and_mode_switch_gestures() {
        let mut s = Settings::default();
        s.profile_mut().bindings.get_mut("buttonB").unwrap().long = Action::MouseMode;
        s.current_mut().globals.insert(
            "dpadLeft".into(),
            Binding {
                single: Action::ScrollUp,
                ..Binding::default()
            },
        );
        let PopupBody::Shortcuts { rows, .. } = Panel::overview(true, &BTreeSet::new())
            .content(&s, true)
            .body
        else {
            unreachable!()
        };
        let overview = rows.into_iter().flatten().collect::<String>();
        assert!(overview.contains("鼠标左键"));
        assert!(overview.contains("切换鼠标模式"));
        assert!(!overview.contains("鼠标右键"));
        assert!(overview.contains("向右移动指针"));
        assert!(overview.contains("向上滚动"));
        assert!(!overview.contains("向左移动指针"));
    }

    #[test]
    fn overview_places_each_supported_input_exactly_once() {
        for remote in remotes() {
            let s = Settings {
                selected_remote: remote.id.clone(),
                ..Settings::default()
            };
            let PopupBody::Shortcuts {
                columns,
                rows,
                scopes,
                ..
            } = Panel::overview(false, &BTreeSet::new())
                .content(&s, true)
                .body
            else {
                unreachable!()
            };
            assert_eq!(rows.len(), remote.physical_inputs().count());
            assert_eq!(scopes.len(), rows.len());
            let mut placed = Vec::new();
            for (index, y) in columns.into_iter().flatten() {
                assert!((1..1000).contains(&y));
                placed.push(remote.physical_inputs().nth(index).unwrap().as_str());
            }
            placed.extend_from_slice(&PAD_KEYS[..4]);
            placed.sort_unstable();
            let mut keys = remote
                .physical_inputs()
                .map(String::as_str)
                .collect::<Vec<_>>();
            keys.sort_unstable();
            assert_eq!(placed, keys);
        }
    }

    #[test]
    fn g10_overview_has_one_shared_back_key_and_read_only_backlight() {
        let mut s = Settings {
            selected_remote: G10_ID.into(),
            ..Settings::default()
        };
        for mouse in [false, true] {
            if mouse {
                assert!(s.set_global_input(1, None));
                s.current_mut().mouse_right = "buttonB".into();
                assert!(s.set_global_input(2, None));
                s.current_mut().mouse_left = "menu".into();
            }
            let PopupBody::Shortcuts { rows, .. } = Panel::overview(mouse, &BTreeSet::new())
                .content(&s, true)
                .body
            else {
                unreachable!()
            };
            assert_eq!(rows.len(), 16);
            let back = rows.iter().find(|r| r[0] == "返回 / 主页").unwrap();
            assert_eq!(back[1], if mouse { "鼠标右键" } else { "Escape" });
            assert_eq!(back[2].is_empty(), mouse);
            assert_eq!(back[3], "显示桌面");
            let menu = rows.iter().find(|r| r[0] == "菜单 / 背光").unwrap();
            assert_eq!(menu[2].is_empty(), mouse);
            assert_eq!(menu[3], "切换背光");
        }
    }

    #[test]
    fn overview_puts_voice_shortcut_in_the_matching_gesture_column() {
        let mut s = Settings::default();
        let overview = Panel::overview(false, &BTreeSet::new());
        for (remote, remote_mic, toggle, column) in [
            ("google-g9n9n", true, true, 1),
            ("google-g9n9n", false, false, 3),
            (G10_ID, true, true, 1),
            ("xiaomi-rc001", false, true, 1),
            ("xiaomi-rc003-ms", false, true, 1),
            // If restored settings still request tap on a Xiaomi remote mic,
            // show the hold shortcut that the engine will actually send.
            ("xiaomi-rc001", true, true, 3),
            ("xiaomi-rc003-ms", true, true, 3),
        ] {
            s.selected_remote = remote.into();
            s.current_mut().remote_mic = remote_mic;
            s.current_mut().set_voice_toggle(toggle);
            s.current_mut().set_voice_shortcut("RCtrl".into());
            let PopupBody::Shortcuts { rows, .. } = overview.content(&s, true).body else {
                unreachable!()
            };
            assert_eq!(rows.len(), s.remote().physical_inputs().count());
            let voice = rows
                .iter()
                .find(|row| row[0] == crate::mapping::mapping_name(s.remote(), "options"))
                .unwrap();
            assert_eq!(
                voice[column],
                crate::shortcut::display(s.current().voice_shortcut_for(column == 1))
            );
            assert_eq!(voice[4 - column], "—");
        }
    }

    #[test]
    fn phrase_cards_match_remote_positions_and_preserve_both_titles() {
        let s = Settings::default();
        let PopupBody::Phrases(cards) = Panel::phrases(&s).content(&s, true).body else {
            unreachable!()
        };
        for (card, key) in cards.iter().zip(PAD_KEYS) {
            let phrase = s
                .phrases
                .iter()
                .find(|p| p.id == s.phrase_pad[key])
                .unwrap();
            assert_eq!(card[1], phrase.title);
            assert_eq!(card[2], phrase.english_title);
        }
        assert_eq!(cards[4][0], "OK");
    }
}
