//! Non-activating overlays keep the foreground editor as the input target.
//! Each phrase pad freezes just its five assignments at the moment it opens.
use super::*;
use rcharness_core::gestures::{Gesture, GestureRecognizer, Output};

pub(super) enum Panel {
    Overview,
    Switcher {
        apps: Vec<(String, String)>,
        selected: usize,
    },
    Phrases {
        items: Map<Phrase>,
        gestures: Map<GestureRecognizer>,
        hint: String,
    },
}

pub(super) enum Response {
    Stay,
    Redraw,
    Close,
    Execute(Action),
}

fn short(value: &str) -> String {
    if value.chars().count() <= 18 {
        value.to_owned()
    } else {
        format!("{}…", value.chars().take(17).collect::<String>())
    }
}
impl Panel {
    pub(super) fn phrases(s: &Settings) -> Self {
        let items = s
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
            hint: "单击输入内容 1，双击输入内容 2".into(),
        }
    }
    pub(super) fn switcher(s: &Settings, running: &[String], front: &str) -> Option<Self> {
        let apps = s
            .apps
            .iter()
            .filter(|a| a.enabled && running.iter().any(|e| e.eq_ignore_ascii_case(&a.exe)))
            .map(|a| (a.exe.clone(), a.name.clone()))
            .collect::<Vec<_>>();
        if apps.is_empty() {
            return None;
        }
        let selected = apps
            .iter()
            .position(|(exe, _)| exe.eq_ignore_ascii_case(front))
            .map_or(0, |i| (i + 1) % apps.len());
        Some(Self::Switcher { apps, selected })
    }

    pub(super) fn label(&self, s: &Settings) -> String {
        let mut text = Vec::new();
        match self {
            Self::Overview => {
                text.push(format!(
                    "{}    ·    {}",
                    s.remote().short_name,
                    short(&s.profile().name)
                ));
                text.push("按键                 单击   /   双击   /   长按".into());
                for key in &s.remote().inputs {
                    let b = s.effective_binding(key);
                    let bindings = if key == "options" {
                        s.current().voice_shortcut.clone()
                    } else {
                        [b.single, b.double, b.long]
                            .iter()
                            .map(|a| {
                                if a == &Action::Disabled {
                                    "—".into()
                                } else {
                                    short(&s.action_label(a))
                                }
                            })
                            .collect::<Vec<_>>()
                            .join("   /   ")
                    };
                    let mark = if s.current().globals.contains_key(key) {
                        " · 全局"
                    } else {
                        ""
                    };
                    text.push(format!("{}{mark}          {bindings}", key_name(key)));
                }
                text.push("按任意遥控器按键关闭".into());
            }
            Self::Switcher { apps, selected } => {
                text.push("切换应用     ·     方向键选择，OK 确认，返回退出".into());
                let start = selected / 10 * 10;
                for (i, (_, name)) in apps.iter().enumerate().skip(start).take(10) {
                    text.push(format!(
                        "{}   {}",
                        if i == *selected { "▶" } else { "   " },
                        short(name)
                    ));
                }
            }
            Self::Phrases { items, hint, .. } => {
                text.push("常用语     ·     按返回或主页关闭".into());
                for key in PAD_KEYS {
                    let value = items.get(key).map_or_else(
                        || "未分配".into(),
                        |p| format!("{}   /   {}", short(&p.title), short(&p.english_title)),
                    );
                    text.push(format!("{}         {value}", key_name(key)));
                }
                text.push(hint.clone());
            }
        }
        text.into_iter()
            .map(|line| format!("    {}", line.replace(['\n', '\r'], " ")))
            .collect::<Vec<_>>()
            .join("\r\n")
    }

    fn select(&mut self, key: &str, outputs: Vec<Output>) -> Response {
        let Self::Phrases { items, hint, .. } = self else {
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
            *hint = "此内容为空，请选择其他常用语".into();
            return Response::Redraw;
        }
        Response::Execute(Action::Text(value.clone()))
    }
    pub(super) fn advance(&mut self, at: u64) -> Response {
        if let Self::Phrases { gestures, .. } = self
            && let Some((key, events)) = gestures.iter_mut().find_map(|(key, g)| {
                let events = g.advance(at);
                (!events.is_empty()).then(|| (key.clone(), events))
            })
        {
            return self.select(&key, events);
        }
        Response::Stay
    }

    pub(super) fn handle(&mut self, key: &str, input: Input, at: u64) -> Response {
        if input == Input::Down && matches!(key, "buttonB" | "home") {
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
            _ if input != Input::Down => Response::Stay,
            Self::Switcher { apps, selected } => {
                match key {
                    "dpadLeft" | "dpadUp" => *selected = (*selected + apps.len() - 1) % apps.len(),
                    "dpadRight" | "dpadDown" => *selected = (*selected + 1) % apps.len(),
                    "buttonA" => {
                        return Response::Execute(Action::OpenApp(apps[*selected].0.clone()));
                    }
                    _ => return Response::Close,
                }
                Response::Redraw
            }
            _ => Response::Close,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let mut panel = Panel::switcher(&s, &names, &names[0]).unwrap();
        assert!(
            matches!(panel.handle("buttonA",Input::Down,0),Response::Execute(Action::OpenApp(e)) if e==names[2])
        );
        panel.handle("dpadLeft", Input::Down, 1);
        assert!(
            matches!(panel.handle("buttonA",Input::Down,2),Response::Execute(Action::OpenApp(e)) if e==names[0])
        );
    }
}
