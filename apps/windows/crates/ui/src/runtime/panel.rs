//! Non-activating overlays keep the foreground editor as the input target.
//! Each phrase pad freezes just its five assignments at the moment it opens.
use super::*;
use platform::{PopupBody, PopupContent, desktop::FocusTarget};
use rcharness_core::{
    engine::{MouseBinding, Navigation, Selection, mouse_binding},
    gestures::{Gesture, GestureRecognizer, Input, Output},
};

pub(super) enum Panel {
    Overview {
        mouse: bool,
    },
    Switcher {
        apps: Vec<(String, String)>,
        selected: usize,
        navigation: Navigation,
        target: Option<FocusTarget>,
    },
    Phrases {
        items: Map<Phrase>,
        gestures: Map<GestureRecognizer>,
        hint: String,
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
        let hint = if items.is_empty() {
            "尚未分配常用语，请先在「常用语」中分配。"
        } else {
            "单击输入内容1 · 双击输入内容2"
        };
        Self::Phrases {
            items,
            gestures: Map::new(),
            hint: hint.into(),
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
    ) -> Option<Self> {
        let apps = candidates(s, running);
        if apps.is_empty() {
            return None;
        }
        let selected = apps
            .iter()
            .position(|(exe, _)| exe.eq_ignore_ascii_case(front))
            .unwrap_or(0);
        Some(Self::Switcher {
            apps,
            selected,
            navigation: Navigation::for_remote(s.remote(), trigger, held, at_ms),
            target: target(),
        })
    }

    /// Refresh the process list without losing the selected executable.
    pub(super) fn refresh_apps(&mut self, s: &Settings, running: &[String]) -> Response {
        let Self::Switcher { apps, selected, .. } = self else {
            return Response::Stay;
        };
        let next = candidates(s, running);
        if next.is_empty() {
            return Response::Close;
        }
        if *apps == next {
            return Response::Stay;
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

    pub(super) fn content(&self, s: &Settings) -> PopupContent {
        match self {
            Self::Overview { mouse } => {
                let rows = s
                    .remote()
                    .physical_inputs()
                    .map(|key| {
                        let b = s.effective_binding(key);
                        let name = crate::mapping::mapping_name(s.remote(), key).to_owned();
                        if key == "options" {
                            let mut row = [name, "—".into(), "—".into(), "—".into()];
                            row[if s.current().voice_toggle { 1 } else { 3 }] =
                                s.current().voice_shortcut.clone();
                            return row;
                        }
                        let pointer = |key: &str, binding: &Binding| {
                            if !mouse {
                                return None;
                            }
                            let button = mouse_binding(s, key, binding)?;
                            let action = match button {
                                MouseBinding::Move => format!("向{}移动指针", key_name(key)),
                                MouseBinding::Left => "鼠标左键".into(),
                                MouseBinding::Right => "鼠标右键".into(),
                            };
                            Some(action)
                        };
                        let label = |action: &Action| {
                            if action == &Action::Disabled {
                                "—".to_owned()
                            } else if *mouse && action == &Action::MouseMode {
                                s.action_label(action)
                            } else {
                                crate::mapping::card_title(s, action)
                            }
                        };
                        let hold = if crate::mapping::backlight(s.remote(), key, 2) {
                            "切换背光".into()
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
                    title: "查看快捷键".into(),
                    subtitle: format!(
                        "{} · {}{}",
                        s.profile_label(s.profile()),
                        remote.short_name,
                        if *mouse { " · 鼠标模式" } else { "" }
                    ),
                    hint: String::new(),
                    accent: s.accent,
                    body: PopupBody::Shortcuts {
                        remote,
                        columns,
                        scopes: remote
                            .physical_inputs()
                            .map(|key| {
                                if key == "options" || s.current().globals.contains_key(key) {
                                    "全局"
                                } else if *mouse
                                    && !(remote.is_g10()
                                        && matches!(key.as_str(), "buttonB" | "menu"))
                                    && mouse_binding(s, key, &s.effective_binding(key)).is_some()
                                {
                                    "鼠标模式"
                                } else {
                                    ""
                                }
                            })
                            .collect(),
                        header: ["方向键", "单击", "双击", "长按"].map(str::to_owned),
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
                title: "运行中的应用".into(),
                subtitle: apps.len().to_string(),
                hint: match navigation.trigger() {
                    "buttonA" => "← → 选择     停留 2 秒切换     返回 / 主页 关闭",
                    "buttonB" | "home" if s.remote().is_g10() => {
                        "← → 选择     确认 OK 切换     菜单 关闭"
                    }
                    "buttonB" => "← → 选择     确认 OK 切换     主页 关闭",
                    "home" => "← → 选择     确认 OK 切换     返回 关闭",
                    "dpadLeft" | "dpadRight" => "↑ ↓ 选择     确认 OK 切换     返回 / 主页 关闭",
                    _ => "← → 选择     确认 OK 切换     返回 / 主页 关闭",
                }
                .into(),
                accent: s.accent,
                body: PopupBody::Apps {
                    apps: apps.clone(),
                    selected: *selected,
                },
            },
            Self::Phrases { items, hint, .. } => PopupContent {
                title: "常用语".into(),
                subtitle: "返回 / 主页 / Esc 关闭".into(),
                hint: hint.clone(),
                accent: s.accent,
                body: PopupBody::Phrases(Box::new(std::array::from_fn(|i| {
                    let label = ["↑", "↓", "←", "→", "OK"][i].to_owned();
                    match items.get(PAD_KEYS[i]) {
                        Some(phrase) => [label, phrase.title.clone(), phrase.english_title.clone()],
                        None => [label, "未分配".into(), String::new()],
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
            hint,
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
            *hint = "此按键未分配常用语".into();
            return Response::Redraw;
        };
        let value = if event.gesture == Gesture::Double {
            &phrase.english_text
        } else {
            &phrase.text
        };
        if value.is_empty() {
            gestures.clear();
            *hint = "此内容为空，请选择其他常用语".into();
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
                ..
            } => navigate(apps, selected, navigation.advance(at)),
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
            Self::Phrases { gestures, .. } if PAD_KEYS.contains(&key) => {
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
                ..
            } => navigate(apps, selected, navigation.handle(key, input, at)),
            Self::Phrases { .. }
                if input == Input::Down && matches!(key, "buttonB" | "home" | "menu") =>
            {
                Response::Close
            }
            Self::Overview { .. } if input == Input::Down => Response::Close,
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
    fn switcher_ignores_disabled_and_stopped_apps() {
        let mut s = Settings::default();
        s.apps[1].enabled = false;
        let names: Vec<_> = s.apps.iter().take(3).map(|a| a.exe.clone()).collect();
        let mut panel = Panel::switcher(&s, &names, &names[0], "power".into(), false, 0).unwrap();
        assert!(
            matches!(panel.handle("buttonA",Input::Down,0),Response::Execute(Action::OpenApp(e)) if e==names[0])
        );
        let mut panel = Panel::switcher(&s, &names, &names[0], "power".into(), false, 0).unwrap();
        panel.handle("dpadLeft", Input::Down, 1);
        assert!(
            matches!(panel.handle("buttonA",Input::Down,2),Response::Execute(Action::OpenApp(e)) if e==names[2])
        );
    }

    #[test]
    fn held_trigger_takes_priority_over_back_and_auto_activates_after_release() {
        let s = Settings::default();
        let names: Vec<_> = s.apps.iter().take(3).map(|a| a.exe.clone()).collect();
        let mut list = Panel::switcher(&s, &names, "other", "buttonB".into(), true, 0).unwrap();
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
        let mut list = Panel::switcher(&s, &names, &names[2], "power".into(), false, 0).unwrap();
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
        let PopupBody::Shortcuts { rows, .. } = (Panel::Overview { mouse: true }).content(&s).body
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
            } = (Panel::Overview { mouse: false }).content(&s).body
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
            let PopupBody::Shortcuts { rows, .. } = (Panel::Overview { mouse }).content(&s).body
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
        let overview = Panel::Overview { mouse: false };
        for (toggle, column) in [(true, 1), (false, 3)] {
            s.current_mut().set_voice_toggle(toggle);
            let PopupBody::Shortcuts { rows, .. } = overview.content(&s).body else {
                unreachable!()
            };
            assert_eq!(rows.len(), s.remote().physical_inputs().count());
            let voice = rows
                .iter()
                .find(|row| row[0] == crate::mapping::mapping_name(s.remote(), "options"))
                .unwrap();
            assert_eq!(voice[column], s.current().voice_shortcut);
            assert_eq!(voice[4 - column], "—");
        }
    }

    #[test]
    fn phrase_cards_match_remote_positions_and_preserve_both_titles() {
        let s = Settings::default();
        let PopupBody::Phrases(cards) = Panel::phrases(&s).content(&s).body else {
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
