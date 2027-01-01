//! Tags describe the library only. They never select an application or profile.
use super::{
    Action, AppBinding, BUILTINS, Macro, Map, PAD_KEYS, Phrase, Profile, Settings, Step,
    is_builtin_app, remotes,
};
use crate::language::tr;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{HashMap, HashSet};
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
    pub fn display_name(&self) -> &str {
        if self.id == "general" {
            tr(&self.name, "General")
        } else {
            &self.name
        }
    }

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

    // As with profile and macro names, keep a translated preset distinct
    // from a custom item without changing either stored name.
    pub fn tag_name<'a>(&self, tag: &'a MacroTag) -> &'a str {
        let name = tag.display_name();
        if name != tag.name
            && self
                .macro_tags
                .iter()
                .any(|other| other.name.trim().eq_ignore_ascii_case(name))
        {
            &tag.name
        } else {
            name
        }
    }
}

impl Macro {
    pub fn matches_tags(&self, filter: &[String]) -> bool {
        filter.is_empty() || self.tags.iter().any(|id| filter.contains(id))
    }
}

/// The editor must account for stored bindings, even when a global button
/// shadows a profile or a single-press key temporarily masks a gesture.
#[derive(Debug, Default)]
pub struct LibraryImpact<'a> {
    pub slots: Vec<&'static str>,
    pub macros: Vec<MacroUse<'a>>,
    pub mappings: Vec<MappingUse<'a>>,
}

#[derive(Debug)]
pub struct MacroUse<'a> {
    pub item: &'a Macro,
    pub direct: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reference {
    Direct,
    Indirect,
}

#[derive(Debug)]
pub struct MappingUse<'a> {
    pub remote: &'static str,
    pub profile: Option<&'a str>,
    pub key: &'a str,
    pub gestures: [Option<Reference>; 3],
}

impl LibraryImpact<'_> {
    pub fn requires_unbinding(&self) -> bool {
        !self.macros.is_empty() || !self.mappings.is_empty()
    }
}

impl Settings {
    /// Traverse the reverse call graph once. A step using either half of a
    /// phrase depends on the same item. Multiple paths count a caller once.
    pub fn macro_callers(&self, target: &Action) -> HashSet<&str> {
        let mut parents = HashMap::<&str, Vec<&str>>::new();
        let mut pending = vec![];
        for item in &self.macros {
            for step in &item.steps {
                if let Action::Macro(id) = &step.action {
                    parents.entry(id).or_default().push(&item.id);
                }
                if refers_to(&step.action, target) {
                    pending.push(item.id.as_str());
                }
            }
        }
        let mut callers = HashSet::new();
        while let Some(id) = pending.pop() {
            if callers.insert(id)
                && let Some(next) = parents.get(id)
            {
                pending.extend(next);
            }
        }
        callers
    }

    pub fn library_impact(&self, target: &Action) -> LibraryImpact<'_> {
        let callers = self.macro_callers(target);
        let mut impact = LibraryImpact {
            macros: self
                .macros
                .iter()
                .filter(|m| callers.contains(m.id.as_str()))
                .map(|item| MacroUse {
                    item,
                    direct: item
                        .steps
                        .iter()
                        .any(|step| refers_to(&step.action, target)),
                })
                .collect(),
            ..Default::default()
        };
        if let Action::Phrase(id) | Action::PhraseEnglish(id) = target {
            impact.slots.extend(
                PAD_KEYS
                    .into_iter()
                    .filter(|key| self.phrase_pad.get(*key) == Some(id)),
            );
        }
        let reference = |action: &Action| {
            if refers_to(action, target) {
                Some(Reference::Direct)
            } else if matches!(action, Action::Macro(id) if callers.contains(id.as_str())) {
                Some(Reference::Indirect)
            } else {
                None
            }
        };
        for remote in remotes() {
            let Some(config) = self.remotes.get(&remote.id) else {
                continue;
            };
            for slot in &config.global_slots {
                let super::GlobalSlot::Vacant(binding) = slot else {
                    continue;
                };
                let gestures = [&binding.single, &binding.double, &binding.long].map(reference);
                if gestures.iter().any(Option::is_some) {
                    impact.mappings.push(MappingUse {
                        remote: &remote.short_name,
                        profile: None,
                        key: tr("未设置按键", "No button"),
                        gestures,
                    });
                }
            }
            let sources = std::iter::once((None, &config.globals)).chain(
                config
                    .profiles
                    .iter()
                    .map(|p| (Some(p.display_name()), &p.bindings)),
            );
            for (profile, bindings) in sources {
                for (key, binding) in bindings {
                    let gestures = [&binding.single, &binding.double, &binding.long].map(reference);
                    if gestures.iter().any(Option::is_some) {
                        impact.mappings.push(MappingUse {
                            remote: &remote.short_name,
                            profile,
                            key,
                            gestures,
                        });
                    }
                }
            }
        }
        impact
    }
}

fn refers_to(action: &Action, target: &Action) -> bool {
    match (action, target) {
        (
            Action::Phrase(a) | Action::PhraseEnglish(a),
            Action::Phrase(b) | Action::PhraseEnglish(b),
        ) => a == b,
        _ => action == target,
    }
}

impl Profile {
    pub fn is_builtin(&self) -> bool {
        self.id == "default" || is_builtin_app(&self.id)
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
        edit_fallback: Option<String>,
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
        return Err(tr(
            "条目已更改，请重新选择",
            "The item has changed. Select it again.",
        )
        .into());
    }
    Ok(items.remove(index))
}

impl UndoHistory {
    pub fn last_name(&self) -> Option<&str> {
        Some(match self.0.last()? {
            Deleted::Profile { item, .. } => &item.name,
            Deleted::App { item, .. } => &item.name,
            Deleted::Phrase { item, .. } => item.display_title(),
            Deleted::Macro { item, .. } => item.display_name(),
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
                if item.is_builtin() || item.id == current.default_profile {
                    return Err(tr(
                        "内置方案和默认方案不能删除",
                        "Built-in and default profiles cannot be deleted.",
                    )
                    .into());
                }
                let fallback =
                    (item.id == current.active_profile).then(|| current.default_profile.clone());
                if let Some(id) = &fallback {
                    current.active_profile = id.clone();
                }
                let edit_fallback =
                    (item.id == current.edited_profile).then(|| current.default_profile.clone());
                if let Some(id) = &edit_fallback {
                    current.edited_profile.clone_from(id);
                }
                Deleted::Profile {
                    index,
                    remote: next.selected_remote.clone(),
                    item,
                    fallback,
                    edit_fallback,
                }
            }
            LibraryItem::App(index) => {
                let item = remove(&mut next.apps, index)?;
                if is_builtin_app(&item.exe) {
                    return Err(tr("不能删除内置应用", "Built-in apps cannot be deleted.").into());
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
        match self
            .0
            .last()
            .ok_or(tr("暂无可撤销的删除", "No deletions to undo."))?
        {
            Deleted::Profile {
                index,
                remote,
                item,
                fallback,
                edit_fallback,
            } => {
                let current = next
                    .remotes
                    .get_mut(remote)
                    .ok_or(tr("遥控器型号已变更", "The remote model has changed."))?;
                if fallback.as_ref() == Some(&current.active_profile)
                    && current.active_profile == current.default_profile
                {
                    current.active_profile = item.id.clone();
                }
                if edit_fallback.as_ref() == Some(&current.edited_profile) {
                    current.edited_profile.clone_from(&item.id);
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
                    return Err(tr(
                        "原五向位置已重新分配，请先解除分配再撤销",
                        "Unassign the original phrase slot before undoing this deletion.",
                    )
                    .into());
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
                    return Err(tr(
                        "已有同名组合动作，请先改名再撤销",
                        "Rename the existing macro with the same name first.",
                    )
                    .into());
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
