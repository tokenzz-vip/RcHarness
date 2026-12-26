//! Tags describe the library only. They never select an application or profile.
use super::{AppBinding, BUILTINS, Macro, Map, Phrase, Profile, Settings, Step, is_builtin_app};
use serde::{Deserialize, Deserializer, Serialize};
use std::sync::LazyLock;

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct MacroTag {
    pub id: String,
    pub name: String,
}

pub static BUILTIN_TAGS: LazyLock<Vec<MacroTag>> = LazyLock::new(|| {
    std::iter::once(MacroTag {
        id: "general".into(),
        name: "通用".into(),
    })
    .chain(BUILTINS.iter().map(|(_, name)| MacroTag {
        id: name.to_ascii_lowercase(),
        name: (*name).into(),
    }))
    .collect()
});

pub fn general_tags() -> Vec<String> {
    vec!["general".into()]
}

// Old exports have no tag field. Resolve only by exact built-in ID so that
// renamed presets retain their application while deliberately empty tags stay empty.
impl<'de> Deserialize<'de> for Macro {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        static PRESET_TAGS: LazyLock<Map<Vec<String>>> = LazyLock::new(|| {
            crate::presets::macros()
                .into_iter()
                .map(|m| (m.id, m.tags))
                .collect()
        });

        fn present_tags<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<String>>, D::Error> {
            Vec::<String>::deserialize(d).map(Some)
        }
        #[derive(Deserialize)]
        struct Stored {
            id: String,
            name: String,
            #[serde(default, deserialize_with = "present_tags")]
            tags: Option<Vec<String>>,
            steps: Vec<Step>,
        }
        let Stored {
            id,
            name,
            tags,
            steps,
        } = Stored::deserialize(d)?;
        let tags =
            tags.unwrap_or_else(|| PRESET_TAGS.get(&id).cloned().unwrap_or_else(general_tags));
        Ok(Self {
            id,
            name,
            tags,
            steps,
        })
    }
}

impl MacroTag {
    // Fold the full-width ASCII range before comparing custom and built-in names.
    pub(crate) fn normalized_name(&self) -> String {
        self.name
            .trim()
            .chars()
            .map(|c| match c {
                '！'..='～' => char::from((c as u32 - 0xfee0) as u8),
                _ => c,
            })
            .flat_map(char::to_lowercase)
            .collect()
    }
}

impl Settings {
    pub fn tags(&self) -> impl Iterator<Item = &MacroTag> {
        BUILTIN_TAGS.iter().chain(&self.macro_tags)
    }
}

impl Macro {
    pub fn matches_tags(&self, filter: &[String]) -> bool {
        filter.is_empty() || self.tags.iter().any(|id| filter.contains(id))
    }
}

#[derive(Clone, Copy, Debug)]
pub enum LibraryItem {
    Profile(usize),
    App(usize),
    Phrase(usize),
    Macro(usize),
    Tag(usize),
}

enum Deleted {
    Profile {
        index: usize,
        remote: String,
        item: Profile,
        fallback: Option<String>,
    },
    App {
        index: usize,
        item: AppBinding,
    },
    Phrase {
        index: usize,
        item: Phrase,
        slots: Vec<String>,
    },
    Macro {
        index: usize,
        item: Macro,
    },
    Tag {
        index: usize,
        item: MacroTag,
        positions: Vec<(String, usize)>,
    },
}

#[derive(Default)]
pub struct UndoHistory(Vec<Deleted>);

fn remove<T>(items: &mut Vec<T>, index: usize) -> Result<T, String> {
    if index >= items.len() {
        return Err("条目已更改，请重新选择".into());
    }
    Ok(items.remove(index))
}

impl UndoHistory {
    pub fn last_name(&self) -> Option<&str> {
        Some(match self.0.last()? {
            Deleted::Profile { item, .. } => &item.name,
            Deleted::App { item, .. } => &item.name,
            Deleted::Phrase { item, .. } => &item.title,
            Deleted::Macro { item, .. } => &item.name,
            Deleted::Tag { item, .. } => &item.name,
        })
    }

    // The editor must not recycle an ID still held by a deleted item.
    pub fn reserves(&self, id: &str) -> bool {
        self.0.iter().any(|deleted| match deleted {
            Deleted::Profile { item, .. } => item.id == id,
            Deleted::App { .. } => false,
            Deleted::Phrase { item, .. } => item.id == id,
            Deleted::Macro { item, .. } => item.id == id,
            Deleted::Tag { item, .. } => item.id == id,
        })
    }

    // Persist the validated draft before publishing it or modifying undo history.
    pub fn delete(
        &mut self,
        settings: &mut Settings,
        target: LibraryItem,
        front: &str,
        persist: impl FnOnce(&Settings) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut next = settings.clone();
        let deleted = match target {
            LibraryItem::Profile(index) => {
                let current = next.current_mut();
                let item = remove(&mut current.profiles, index)?;
                if item.id == "default" || item.id == current.default_profile {
                    return Err("初始方案和默认方案不能删除".into());
                }
                let fallback =
                    (item.id == current.active_profile).then(|| current.default_profile.clone());
                if let Some(id) = &fallback {
                    current.active_profile = id.clone();
                }
                Deleted::Profile {
                    index,
                    remote: next.selected_remote.clone(),
                    item,
                    fallback,
                }
            }
            LibraryItem::App(index) => {
                let item = remove(&mut next.apps, index)?;
                if is_builtin_app(&item.exe) {
                    return Err("不能删除内置应用".into());
                }
                if !front.is_empty() {
                    next.activate_app(front);
                }
                Deleted::App { index, item }
            }
            LibraryItem::Phrase(index) => {
                let item = remove(&mut next.phrases, index)?;
                let mut slots = Vec::new();
                next.phrase_pad.retain(|key, id| {
                    if *id == item.id {
                        slots.push(key.clone());
                        false
                    } else {
                        true
                    }
                });
                Deleted::Phrase { index, item, slots }
            }
            LibraryItem::Macro(index) => Deleted::Macro {
                index,
                item: remove(&mut next.macros, index)?,
            },
            LibraryItem::Tag(index) => {
                let item = remove(&mut next.macro_tags, index)?;
                let mut positions = Vec::new();
                for action in &mut next.macros {
                    if let Some(position) = action.tags.iter().position(|tag| tag == &item.id) {
                        action.tags.remove(position);
                        positions.push((action.id.clone(), position));
                    }
                }
                Deleted::Tag {
                    index,
                    item,
                    positions,
                }
            }
        };
        next.validate()?;
        persist(&next)?;
        *settings = next;
        self.0.push(deleted);
        Ok(())
    }

    pub fn undo(
        &mut self,
        settings: &mut Settings,
        front: &str,
        persist: impl FnOnce(&Settings) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut next = settings.clone();
        match self.0.last().ok_or("暂无可撤销的删除")? {
            Deleted::Profile {
                index,
                remote,
                item,
                fallback,
            } => {
                let current = next.remotes.get_mut(remote).ok_or("遥控器型号已变更")?;
                if fallback.as_ref() == Some(&current.active_profile)
                    && current.active_profile == current.default_profile
                {
                    current.active_profile = item.id.clone();
                }
                current
                    .profiles
                    .insert((*index).min(current.profiles.len()), item.clone());
            }
            Deleted::App { index, item } => {
                next.apps
                    .insert((*index).min(next.apps.len()), item.clone());
                if !front.is_empty() {
                    next.activate_app(front);
                }
            }
            Deleted::Phrase { index, item, slots } => {
                if slots.iter().any(|key| next.phrase_pad.contains_key(key)) {
                    return Err("原五向位置已重新分配，请先解除分配再撤销".into());
                }
                next.phrases
                    .insert((*index).min(next.phrases.len()), item.clone());
                for key in slots {
                    next.phrase_pad.insert(key.clone(), item.id.clone());
                }
            }
            Deleted::Macro { index, item } => {
                if next
                    .macros
                    .iter()
                    .any(|m| m.name.trim().to_lowercase() == item.name.trim().to_lowercase())
                {
                    return Err("已有同名组合动作，请先改名再撤销".into());
                }
                let mut item = item.clone();
                item.tags.retain(|id| next.tags().any(|tag| tag.id == *id));
                next.macros.insert((*index).min(next.macros.len()), item);
            }
            Deleted::Tag {
                index,
                item,
                positions,
            } => {
                next.macro_tags
                    .insert((*index).min(next.macro_tags.len()), item.clone());
                for (id, position) in positions {
                    if let Some(action) = next.macros.iter_mut().find(|m| &m.id == id) {
                        action
                            .tags
                            .insert((*position).min(action.tags.len()), item.id.clone());
                    }
                }
            }
        }
        next.validate()?;
        persist(&next)?;
        *settings = next;
        self.0.pop();
        Ok(())
    }
}
