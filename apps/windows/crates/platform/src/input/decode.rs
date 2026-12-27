//! Pure HID translation and ownership. No OS events or wall-clock dependencies.
use rcharness_core::{gestures::Input, model::Remote};
use std::collections::{BTreeMap, BTreeSet};

type Key = &'static str;
pub(super) type Keys = BTreeSet<Key>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    Xiaomi,
    Google,
}

impl Family {
    pub fn for_id(id: &str) -> Option<Self> {
        match id {
            "xiaomi-rc001" | "xiaomi-rc003-ms" => Some(Self::Xiaomi),
            "google-g9n9n" => Some(Self::Google),
            _ => None,
        }
    }

    // Consumer Control, System Control, keyboard, joystick and game pad.
    // Never register a mouse collection.
    pub fn classes(self) -> &'static [(u16, u16)] {
        match self {
            Self::Google => &[(12, 1)],
            Self::Xiaomi => &[(12, 1), (1, 0x80), (1, 6), (1, 4), (1, 5)],
        }
    }

    pub fn matches(self, remote: &Remote, bluetooth: bool, model: Option<&str>) -> bool {
        if !bluetooth || Self::for_id(&remote.id) != Some(self) {
            return false;
        }
        match self {
            // Both Xiaomi models advertise the same VID/PID and overlapping names.
            Self::Xiaomi => model.is_some_and(|value| {
                remote
                    .voice_model_numbers
                    .iter()
                    .any(|number| number.eq_ignore_ascii_case(value.trim()))
            }),
            Self::Google => true,
        }
    }

    // Same HID usages as the macOS parser. Their meanings vary between families.
    fn usage(self, page: u16, usage: u16) -> Option<Key> {
        use Family::*;
        Some(match (self, page, usage) {
            (Xiaomi, 1, 0x81) | (Xiaomi, 12, 0x30) | (Xiaomi, 7, 0x66) | (Google, 12, 0x19e) => {
                "power"
            }
            (Xiaomi, 1, 0x84 | 0x86) | (Xiaomi, 12, 0x40) | (Xiaomi, 7, 0x65) => "menu",
            (Xiaomi, 1, 0x89)
            | (Xiaomi, 9, 1)
            | (_, 12, 0x41)
            | (Xiaomi, 12, 0xcd)
            | (Xiaomi, 7, 0x28) => "buttonA",
            (_, 12, 0x224)
            | (Xiaomi, 1, 0x88)
            | (Xiaomi, 12, 0x42)
            | (Xiaomi, 7, 0x29 | 0x2a | 0xf1)
            | (Xiaomi, 9, 2) => "buttonB",
            (Xiaomi, 12, 0x194 | 0x80 | 0x6f) | (Xiaomi, 7, 0x35) | (Xiaomi, 9, 4) => "buttonY",
            (_, 12, 0x223) | (Xiaomi, 1, 0x85) | (Xiaomi, 7, 0x4a) => "home",
            (_, 12, 0xcf) | (Xiaomi, 7, 0x3e) | (Xiaomi, 9, 3) => "options",
            (Xiaomi, 1, 0x90) | (Google, 12, 0x42) | (Xiaomi, 7, 0x52) => "dpadUp",
            (Xiaomi, 1, 0x91) | (Google, 12, 0x43) | (Xiaomi, 7, 0x51) => "dpadDown",
            (Xiaomi, 1, 0x92) | (Google, 12, 0x45) | (Xiaomi, 7, 0x4f) => "dpadRight",
            (Xiaomi, 1, 0x93) | (Google, 12, 0x44) | (Xiaomi, 7, 0x50) => "dpadLeft",
            (_, 12, 0xe9) | (Xiaomi, 7, 0x80) => "rightShoulder",
            (_, 12, 0xea) | (Xiaomi, 7, 0x81) => "leftShoulder",
            (Google, 12, 0xe2) => "mute",
            (Google, 12, 0x89 | 0x189) => "inputSource",
            (Google, 12, 0x77) => "youtube",
            (Google, 12, 0x78) => "netflix",
            _ => return None,
        })
    }

    /// Only called for a confirmed remote's keyboard collection. Translate a
    /// fixed set of virtual keys to HID usages, never to text.
    pub fn virtual_key(self, vk: u16) -> Option<Key> {
        let usage = match vk {
            0x26 => 0x52,
            0x28 => 0x51,
            0x25 => 0x50,
            0x27 => 0x4f,
            0x0d => 0x28,
            0x1b => 0x29,
            0x08 => 0x2a,
            0x5d => 0x65,
            0x24 => 0x4a,
            0x74 => 0x3e,
            0xc0 => 0x35,
            0xaf => 0x80,
            0xae => 0x81,
            _ => return None,
        };
        self.usage(7, usage)
    }

    pub fn report(self, usages: impl Iterator<Item = (u16, u16)>, hat: Option<u32>) -> Keys {
        let mut keys: Keys = usages.filter_map(|(p, u)| self.usage(p, u)).collect();
        if self == Self::Xiaomi
            && let Some(value @ 0..=7) = hat
        {
            let compass = ["dpadUp", "dpadRight", "dpadDown", "dpadLeft"];
            keys.insert(compass[value as usize / 2]);
            if value % 2 == 1 {
                keys.insert(compass[(value as usize / 2 + 1) % 4]);
            }
        }
        keys
    }
}

/// Keyboard class handles have no numeric HID attributes in RIDI_DEVICEINFO.
/// Match complete hardware ID tokens, including Bluetooth's vendor-ID source.
pub(super) fn keyboard_identity(ids: &str, remote: &Remote) -> bool {
    if Family::for_id(&remote.id) != Some(Family::Xiaomi) {
        return false;
    }
    let (vendor, product) = (remote.vendor_id, remote.product_id);
    let patterns = [
        format!("VID_{vendor:04X}&PID_{product:04X}"),
        // Windows exposes the Bluetooth vendor source as either two or four hex digits.
        format!("VID&01{vendor:04X}_PID&{product:04X}"),
        format!("VID&02{vendor:04X}_PID&{product:04X}"),
        format!("VID&0001{vendor:04X}_PID&{product:04X}"),
        format!("VID&0002{vendor:04X}_PID&{product:04X}"),
    ];
    ids.to_ascii_uppercase().split('\0').any(|id| {
        patterns.iter().any(|text| {
            id.split_once(text).is_some_and(|(prefix, rest)| {
                prefix.ends_with(['\\', '_', '&'])
                    && (rest.is_empty() || rest.starts_with(['&', '_']))
            })
        })
    })
}

/// A HID report replaces only its own report ID. Each remote keyboard key
/// reports independent edges. Multiple interfaces can own one logical input.
#[derive(Default)]
pub(super) struct Buttons {
    held: BTreeMap<(usize, u16), Keys>,
    // A key may be waiting for its double-tap timer even after release.
    last: BTreeMap<Key, usize>,
}

impl Buttons {
    fn active(&self) -> Keys {
        self.held.values().flatten().copied().collect()
    }

    pub fn report(&mut self, device: usize, report: u16, keys: Keys) -> Vec<(Key, Input)> {
        self.replace(device, report, keys, Input::Up)
    }

    /// A valid replacement with unmapped slots supersedes the previous state,
    /// but cannot prove a normal release. Preserve other slots and owners.
    pub fn partial_report(&mut self, device: usize, report: u16, keys: Keys) -> Vec<(Key, Input)> {
        self.replace(device, report, keys, Input::Cancel)
    }

    fn replace(
        &mut self,
        device: usize,
        report: u16,
        keys: Keys,
        release: Input,
    ) -> Vec<(Key, Input)> {
        let before = self.active();
        if keys.is_empty() {
            self.held.remove(&(device, report));
        } else {
            self.held.insert((device, report), keys);
        }
        let after = self.active();
        let mut changes = Vec::new();
        for &key in before.difference(&after) {
            changes.push((key, release));
        }
        for &key in after.difference(&before) {
            changes.push((key, Input::Down));
        }
        for &(key, input) in &changes {
            if input == Input::Cancel {
                self.last.remove(key);
            } else {
                self.last.insert(key, device);
            }
        }
        changes
    }

    pub fn remove(&mut self, device: usize) -> Vec<(Key, Input)> {
        let before = self.active();
        self.held.retain(|&(id, _), _| id != device);
        let after = self.active();
        let mut cancelled = Vec::new();
        self.last.retain(|&key, owner| {
            if !after.contains(key) && (*owner == device || before.contains(key)) {
                cancelled.push((key, Input::Cancel));
                return false;
            }
            true
        });
        cancelled
    }
}

/// RAWHID has a byte size, a report count and tightly packed reports.
pub(super) fn reports(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    fn parse(data: &[u8]) -> Option<(&[u8], usize)> {
        let width = u32::from_le_bytes(data.get(..4)?.try_into().ok()?) as usize;
        let count = u32::from_le_bytes(data.get(4..8)?.try_into().ok()?) as usize;
        if width == 0 {
            return None;
        }
        let bytes = data.get(8..)?.get(..width.checked_mul(count)?)?;
        Some((bytes, width))
    }
    let (bytes, width) = parse(data).unwrap_or((&[], 1));
    bytes.chunks_exact(width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcharness_core::model::remotes;

    fn remote(id: &str) -> &'static Remote {
        remotes().iter().find(|r| r.id == id).unwrap()
    }

    #[test]
    fn unknown_devices_and_mouse_collections_are_rejected() {
        assert_eq!(Family::for_id("keyboard"), None);
        for device in remotes() {
            let family = Family::for_id(&device.id)
                .unwrap_or_else(|| panic!("Missing Windows input adapter for {}", device.id));
            assert!(!family.classes().contains(&(1, 2)));
            assert!(!family.matches(device, false, Some(&device.model)));
            // Letter keys are neither mapped nor converted to text.
            assert_eq!(family.virtual_key(0x41), None);
        }
        let google = remote("google-g9n9n");
        assert!(!Family::Google.classes().contains(&(1, 6)));
        assert!(Family::Google.matches(google, true, None));
    }

    #[test]
    fn shared_xiaomi_ids_require_a_matching_model() {
        let first = remote("xiaomi-rc001");
        let second = remote("xiaomi-rc003-ms");
        assert_eq!(
            (first.vendor_id, first.product_id),
            (second.vendor_id, second.product_id)
        );
        assert!(!Family::Xiaomi.matches(first, true, None));
        assert!(!Family::Xiaomi.matches(first, true, Some(&second.model)));
        assert!(Family::Xiaomi.matches(first, true, Some(&first.model)));
        assert!(Family::Xiaomi.matches(second, true, Some(&second.model)));
    }

    #[test]
    fn unsupported_g10_is_ignored_even_with_a_matching_bluetooth_model() {
        let mut unsupported = remote("xiaomi-rc001").clone();
        unsupported.id = "g10s-pro-bt".into();
        assert_eq!(Family::for_id(&unsupported.id), None);
        let ids = format!(
            r"HID\VID_{:04X}&PID_{:04X}",
            unsupported.vendor_id, unsupported.product_id
        );
        assert!(!keyboard_identity(&ids, &unsupported));
        for family in [Family::Xiaomi, Family::Google] {
            assert!(!family.matches(&unsupported, true, Some(&unsupported.model)));
        }
    }

    #[test]
    fn remote_keyboard_requires_both_exact_hardware_id_tokens() {
        let xiaomi = remote("xiaomi-rc001");
        let (vid, pid) = (xiaomi.vendor_id, xiaomi.product_id);
        let exact = format!(r"HID\VID_{vid:04x}&PID_{pid:04x}");
        assert!(keyboard_identity(&exact, xiaomi));
        assert!(keyboard_identity(&format!("other\0{exact}&COL01"), xiaomi));
        assert!(keyboard_identity(
            &format!(r"HID\collection_VID&0002{vid:04X}_PID&{pid:04X}"),
            xiaomi
        ));
        assert!(!keyboard_identity(&format!("{exact}1"), xiaomi));
        assert!(!keyboard_identity(
            &format!(r"HID\VID_{vid:04X}&PID_{:04X}", pid ^ 1),
            xiaomi
        ));
        assert!(!keyboard_identity(&exact, remote("google-g9n9n")));
        assert!(!keyboard_identity(r"HID\Keyboard", xiaomi));
    }

    #[test]
    fn bluetooth_keyboard_ids_accept_short_and_padded_vendor_sources() {
        let xiaomi = remote("xiaomi-rc001");
        let (vid, pid) = (xiaomi.vendor_id, xiaomi.product_id);
        let prefix = r"HID\{00001812-0000-1000-8000-00805f9b34fb}_Dev_";
        for source in ["01", "02", "0001", "0002"] {
            let id = format!("{prefix}VID&{source}{vid:04x}_PID&{pid:04x}");
            assert!(keyboard_identity(&id, xiaomi), "{id}");
            let with_revision = format!("other\0{id}_REV&00a4\0");
            assert!(keyboard_identity(&with_revision, xiaomi));
        }
        for invalid in [
            format!("VID&03{vid:04x}_PID&{pid:04x}"),
            format!("VID&01{vid:04x}_PID&{pid:04x}0"),
            format!("VID&01{vid:04x}\0_PID&{pid:04x}"),
            format!("VID&01{:04x}_PID&{pid:04x}", vid ^ 1),
            format!("VID&01{vid:04x}_PID&{:04x}", pid ^ 1),
        ] {
            assert!(!keyboard_identity(&format!("{prefix}{invalid}"), xiaomi));
        }
    }

    #[test]
    fn scalar_usage_tables_cover_the_catalog_and_disambiguate_keys() {
        for device in remotes() {
            let family = Family::for_id(&device.id)
                .unwrap_or_else(|| panic!("Missing Windows input adapter for {}", device.id));
            let usages = [1, 7, 9, 12]
                .into_iter()
                .flat_map(|page| (1..=0x224).map(move |u| (page, u)));
            let actual = family.report(usages, None);
            let expected: Keys = device.inputs.iter().map(String::as_str).collect();
            assert_eq!(actual, expected, "{}", device.id);
        }
        assert_eq!(Family::Xiaomi.usage(12, 0x42), Some("buttonB"));
        assert_eq!(Family::Google.usage(12, 0x42), Some("dpadUp"));
        assert_eq!(Family::Xiaomi.virtual_key(0x08), Some("buttonB"));
        assert_eq!(Family::Google.virtual_key(0x08), None);
    }

    #[test]
    fn repeated_reports_aliases_and_interfaces_do_not_duplicate_edges() {
        let mut state = Buttons::default();
        let key = Keys::from(["buttonA"]);
        assert_eq!(state.report(1, 2, key.clone()), [("buttonA", Input::Down)]);
        assert!(state.report(1, 2, key.clone()).is_empty());
        assert!(state.report(1, 3, key.clone()).is_empty());
        assert!(state.report(2, 1, key).is_empty());
        assert!(state.report(1, 2, Keys::new()).is_empty());
        assert!(state.remove(1).is_empty());
        assert_eq!(state.report(2, 1, Keys::new()), [("buttonA", Input::Up)]);
        assert!(state.report(2, 1, Keys::new()).is_empty());
        // A released key may still have a pending single-tap deadline.
        assert_eq!(state.remove(2), [("buttonA", Input::Cancel)]);
        assert!(state.remove(2).is_empty());
    }

    #[test]
    fn partial_input_cancels_only_lost_keys_from_its_report() {
        let mut state = Buttons::default();
        state.report(1, 1, Keys::from(["buttonA", "dpadUp"]));
        state.report(1, 2, Keys::from(["home"]));
        state.report(2, 1, Keys::from(["dpadUp"]));
        assert_eq!(
            state.partial_report(1, 1, Keys::new()),
            [("buttonA", Input::Cancel)]
        );
        assert!(state.report(1, 1, Keys::new()).is_empty());
        assert_eq!(state.report(1, 2, Keys::new()), [("home", Input::Up)]);
        assert_eq!(state.report(2, 1, Keys::new()), [("dpadUp", Input::Up)]);
    }

    #[test]
    fn hat_transitions_release_before_press_and_removal_cancels_held_keys() {
        let mut state = Buttons::default();
        let hat = |n| Family::Xiaomi.report(std::iter::empty(), Some(n));
        assert_eq!(hat(7), Keys::from(["dpadLeft", "dpadUp"]));
        assert!(hat(8).is_empty());
        state.report(1, 0, hat(7));
        assert_eq!(
            state.report(1, 0, hat(1)),
            [("dpadLeft", Input::Up), ("dpadRight", Input::Down)]
        );
        let cancelled = state.remove(1);
        assert!(cancelled.contains(&("dpadRight", Input::Cancel)));
        assert!(cancelled.contains(&("dpadUp", Input::Cancel)));
        assert!(cancelled.iter().all(|(_, input)| *input == Input::Cancel));
    }

    #[test]
    fn splits_batched_reports_and_rejects_partial_or_zero_length_packets() {
        let packet = [2, 0, 0, 0, 2, 0, 0, 0, 2, 1, 2, 0];
        assert_eq!(reports(&packet).collect::<Vec<_>>(), [&[2, 1], &[2, 0]]);
        for n in 0..packet.len() {
            assert_eq!(reports(&packet[..n]).count(), 0);
        }
        assert_eq!(reports(&[0; 8]).count(), 0);
        assert_eq!(reports(&[255; 8]).count(), 0);
    }
}
