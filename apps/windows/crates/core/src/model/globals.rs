//! The map remains the only source of active global gestures. A slot stores
//! either a pointer into that map or the gestures of an unassigned input.
use super::*;

pub const REQUIRED_GLOBAL_SLOTS: usize = 3;

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum GlobalSlot {
    Key(String),
    Vacant(Binding),
}

impl GlobalSlot {
    fn key(&self) -> Option<&str> {
        match self {
            Self::Key(name) => Some(name),
            Self::Vacant(_) => None,
        }
    }
}

impl Settings {
    /// Legacy settings only have the keyed map. Keep any standard keys in
    /// their original slots and fill gaps with other assigned keys. Reading
    /// never adds a binding or writes a migration back to the user's file.
    pub fn global_inputs(&self) -> Vec<Option<&str>> {
        let r = self.current();
        if !r.global_slots.is_empty() {
            return r.global_slots.iter().map(GlobalSlot::key).collect();
        }
        let third = if self.remote().supports("inputSource") {
            "inputSource"
        } else {
            "buttonY"
        };
        let defaults = ["power", "home", third];
        let mut slots = defaults
            .map(|key| r.globals.contains_key(key).then_some(key))
            .to_vec();
        for key in r.globals.keys().filter(|k| !defaults.contains(&k.as_str())) {
            if let Some(slot) = slots.iter_mut().find(|s| s.is_none()) {
                *slot = Some(key.as_str());
            } else {
                slots.push(Some(key.as_str()));
            }
        }
        if slots[0].is_none()
            && let Some(index) = slots.iter().position(Option::is_some)
        {
            slots.swap(0, index);
        }
        slots
    }

    fn ensure_global_slots(&mut self) {
        if self.current().global_slots.is_empty() {
            let slots = self
                .global_inputs()
                .into_iter()
                .map(|key| match key {
                    Some(key) => GlobalSlot::Key(key.into()),
                    None => GlobalSlot::Vacant(Binding::default()),
                })
                .collect();
            self.current_mut().global_slots = slots;
        }
    }

    pub fn set_global_input(&mut self, index: usize, key: Option<&str>) -> bool {
        let inputs = self.global_inputs();
        let Some(&from) = inputs.get(index) else {
            return false;
        };
        if from == key
            || (index == 0 && key.is_none())
            || (index > 0 && inputs[0].is_none())
            || key.is_some_and(|name| {
                name == "options"
                    || !self.remote().supports(name)
                    || self.current().globals.contains_key(name)
            })
        {
            return false;
        }
        self.ensure_global_slots();
        let current = self.current_mut();
        let slot = &mut current.global_slots[index];
        let binding = match slot {
            GlobalSlot::Key(previous) => {
                let Some(binding) = current.globals.remove(previous) else {
                    return false;
                };
                binding
            }
            GlobalSlot::Vacant(saved) => std::mem::take(saved),
        };
        *slot = match key {
            Some(name) => {
                current.globals.insert(name.into(), binding);
                GlobalSlot::Key(name.into())
            }
            None => GlobalSlot::Vacant(binding),
        };
        current.clear_mouse_conflicts();
        true
    }

    pub fn add_global_slot(&mut self) -> bool {
        if self.current().globals.is_empty() {
            return false;
        }
        self.ensure_global_slots();
        self.current_mut()
            .global_slots
            .push(GlobalSlot::Vacant(Binding::default()));
        true
    }

    pub fn remove_global_slot(&mut self, index: usize) -> bool {
        if index < REQUIRED_GLOBAL_SLOTS || index >= self.global_inputs().len() {
            return false;
        }
        self.ensure_global_slots();
        let current = self.current_mut();
        if let GlobalSlot::Key(key) = current.global_slots.remove(index) {
            current.globals.remove(&key);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_defaults_need_no_extra_field_and_missing_keys_are_not_restored() {
        for remote in remotes() {
            let mut s = Settings {
                selected_remote: remote.id.clone(),
                ..Settings::default()
            };
            s.current_mut().globals.remove("home");
            let json = s.to_json().unwrap();
            assert!(!json.contains("global_slots"));
            let mut s = Settings::from_json(&json).unwrap();
            let third = if remote.supports("inputSource") {
                "inputSource"
            } else {
                "buttonY"
            };
            assert_eq!(s.global_inputs(), [Some("power"), None, Some(third)]);
            assert!(s.move_global("power", "buttonB"));
            assert_eq!(s.global_inputs(), [Some("buttonB"), None, Some(third)]);
            assert!(s.current().mouse_right.is_empty());
            s.validate().unwrap();
        }
    }

    #[test]
    fn permanent_slots_and_dormant_gestures_survive_export() {
        let mut s = Settings::default();
        let home = s.effective_binding("home");
        assert!(!s.set_global_input(0, None));
        assert!(!s.set_global_input(2, Some("options")));
        assert!(!s.set_global_input(1, Some("power")));
        assert!(!s.remove_global_slot(2));
        assert!(s.set_global_input(1, None));
        assert!(!s.current().globals.contains_key("home"));
        assert!(s.add_global_slot());
        assert!(s.set_global_input(3, Some("home")));
        assert_eq!(s.effective_binding("home"), Binding::default());
        let mut s = Settings::from_json(&s.to_json().unwrap()).unwrap();
        assert_eq!(s.global_inputs()[1], None);
        assert!(s.set_global_input(1, Some("buttonA")));
        assert_eq!(s.effective_binding("buttonA"), home);
        assert!(s.current().mouse_left.is_empty());
        assert!(s.remove_global_slot(3));
        assert!(!s.current().globals.contains_key("home"));
        assert_eq!(s.global_inputs().len(), REQUIRED_GLOBAL_SLOTS);
        s.validate().unwrap();
    }

    #[test]
    fn an_empty_legacy_map_does_not_activate_keys_during_migration() {
        let mut s = Settings::default();
        s.current_mut().globals.clear();
        let mut s = Settings::from_json(&s.to_json().unwrap()).unwrap();
        assert_eq!(s.global_inputs(), [None, None, None]);
        assert!(!s.add_global_slot());
        assert!(!s.set_global_input(1, Some("power")));
        assert!(s.set_global_input(0, Some("power")));
        assert_eq!(s.global_inputs(), [Some("power"), None, None]);
        assert_eq!(s.effective_binding("power"), Binding::default());
        s.validate().unwrap();
    }

    #[test]
    fn unassigned_gestures_remain_validated_and_visible_to_library_checks() {
        let mut s = Settings::default();
        let action = Action::Phrase(s.phrases[0].id.clone());
        s.current_mut().globals.get_mut("home").unwrap().long = action.clone();
        assert!(s.set_global_input(1, None));
        assert!(s.library_impact(&action).requires_unbinding());
        s.validate().unwrap();
        s.current_mut()
            .global_slots
            .push(GlobalSlot::Key("power".into()));
        assert!(s.validate().is_err());
        s.current_mut().global_slots.pop();
        s.current_mut().global_slots[1] = GlobalSlot::Vacant(Binding {
            long: Action::Phrase("unknown".into()),
            ..Default::default()
        });
        assert!(s.validate().is_err());
    }
}
