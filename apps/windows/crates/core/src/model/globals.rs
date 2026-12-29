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

impl Remote {
    pub(super) fn default_global_keys(&self) -> [&'static str; REQUIRED_GLOBAL_SLOTS] {
        if self.is_g10() {
            ["power", "buttonB", "menu"]
        } else if self.supports("inputSource") {
            ["power", "home", "inputSource"]
        } else {
            ["power", "home", "buttonY"]
        }
    }
}

impl RemoteSettings {
    /// Legacy files only have the keyed map. Keep any standard keys in
    /// their original slots and fill gaps with other assigned keys.
    fn global_inputs(&self, defaults: [&'static str; REQUIRED_GLOBAL_SLOTS]) -> Vec<Option<&str>> {
        if !self.global_slots.is_empty() {
            return self.global_slots.iter().map(GlobalSlot::key).collect();
        }
        let mut slots = defaults
            .map(|key| self.globals.contains_key(key).then_some(key))
            .to_vec();
        for key in self
            .globals
            .keys()
            .filter(|k| !defaults.contains(&k.as_str()))
        {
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

    fn ensure_global_slots(&mut self, defaults: [&'static str; REQUIRED_GLOBAL_SLOTS]) {
        if self.global_slots.is_empty() {
            self.global_slots = self
                .global_inputs(defaults)
                .into_iter()
                .map(|key| match key {
                    Some(key) => GlobalSlot::Key(key.into()),
                    None => GlobalSlot::Vacant(Binding::default()),
                })
                .collect();
        }
    }

    /// Windows v1 originally kept the firmware Home report as a standalone
    /// global key. Match the Mac migration once, even on an inactive remote.
    pub(crate) fn migrate_g10(&mut self, remote: &Remote) -> bool {
        let changed = !self.voice_toggle || self.globals.contains_key("home");
        self.set_voice_toggle(true);
        if self.globals.contains_key("home") {
            self.migrate_g10_home();
        }
        // A legacy global Back could coexist with Home as a mouse button.
        // Normalize these assignments even when Home itself wasn't global.
        self.clear_mouse_conflicts(remote) || changed
    }

    fn migrate_g10_home(&mut self) {
        let inferred = self.global_slots.is_empty();
        self.ensure_global_slots(["power", "home", "playPause"]);
        let Some(index) = self
            .global_slots
            .iter()
            .position(|s| s.key() == Some("home"))
        else {
            return; // Validation rejects an inconsistent slot table.
        };
        let mut home = self.globals.remove("home").unwrap();
        if let Some(back) = self.globals.get_mut("buttonB") {
            back.long = home.single.clone();
        } else {
            for profile in &mut self.profiles {
                let existing = profile.bindings.get("home");
                if existing.is_none_or(|b| b.single == Action::ShowDesktop) {
                    profile.bindings.entry("home".into()).or_default().single = home.single.clone();
                }
            }
        }
        if home.double == Action::Disabled && home.long == Action::Disabled {
            home.long = home.single;
            home.single = Action::Shortcut("Esc".into());
        }
        if inferred && index == 0 {
            // The keyed map had no explicit empty slots. Insert Power
            // before padding the optional rows, as in the Mac migration.
            self.global_slots.retain(|slot| slot.key().is_some());
        }
        self.global_slots[index] = GlobalSlot::Vacant(home);
        if index == 0 {
            if let Some(power) = self
                .global_slots
                .iter()
                .position(|s| s.key() == Some("power"))
            {
                self.global_slots.swap(0, power);
            } else {
                self.global_slots.insert(0, GlobalSlot::Key("power".into()));
                self.globals.insert(
                    "power".into(),
                    Binding {
                        single: Action::Switcher,
                        long: Action::StopMapping,
                        ..Binding::default()
                    },
                );
            }
        }
        while self.global_slots.len() < REQUIRED_GLOBAL_SLOTS {
            self.global_slots
                .push(GlobalSlot::Vacant(Binding::default()));
        }
    }
}

impl Settings {
    pub fn global_inputs(&self) -> Vec<Option<&str>> {
        self.current()
            .global_inputs(self.remote().default_global_keys())
    }

    fn ensure_global_slots(&mut self) {
        let defaults = self.remote().default_global_keys();
        self.current_mut().ensure_global_slots(defaults);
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
                    || self.remote().physical_input(name) != name
                    || self.current().globals.contains_key(name)
            })
        {
            return false;
        }
        self.ensure_global_slots();
        let remote = self.remote();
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
        current.clear_mouse_conflicts(remote);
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
            let [_, second, third] = remote.default_global_keys();
            s.current_mut().globals.remove(second);
            let json = s.to_json().unwrap();
            assert!(!json.contains("global_slots"));
            let mut s = Settings::from_json(&json).unwrap();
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
