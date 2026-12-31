//! Pure HID translation and ownership. No OS events or wall-clock dependencies.
use rcharness_core::{
    gestures::Input,
    model::{G10_ID, Remote},
};
use std::collections::{BTreeMap, BTreeSet};

type Key = &'static str;
pub(super) type Keys = BTreeSet<Key>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    Xiaomi,
    Google,
    G10,
}

impl Family {
    pub fn for_id(id: &str) -> Option<Self> {
        match id {
            "xiaomi-rc001" | "xiaomi-rc003-ms" => Some(Self::Xiaomi),
            "google-g9n9n" => Some(Self::Google),
            G10_ID => Some(Self::G10),
            _ => None,
        }
    }

    // Consumer Control, System Control, keyboard, joystick and game pad.
    // Never register a mouse collection. Windows applies the native air-mouse
    // button state to relative D-pad moves without sending a second click.
    pub fn classes(self) -> &'static [(u16, u16)] {
        match self {
            Self::Google => &[(12, 1)],
            Self::G10 => &[(12, 1), (1, 0x80), (1, 6)],
            Self::Xiaomi => &[(12, 1), (1, 0x80), (1, 6), (1, 4), (1, 5)],
        }
    }

    pub fn matches(self, remote: &Remote, bluetooth: bool, identity: Option<&str>) -> bool {
        if !bluetooth || Self::for_id(&remote.id) != Some(self) {
            return false;
        }
        match self {
            // Both Xiaomi models advertise the same VID/PID and overlapping names.
            Self::Xiaomi => identity.is_some_and(|value| {
                remote
                    .voice_model_numbers
                    .iter()
                    .any(|number| number.eq_ignore_ascii_case(value.trim()))
            }),
            Self::Google => true,
            // G10 and T1-Remote share VID/PID. Require the whole product name
            // of the BLE ancestor, never the generic "hid_mouse" model.
            Self::G10 => identity.is_some_and(|name| remote.matches_bluetooth_name(name)),
        }
    }

    // Same HID usages as the macOS parser. Their meanings vary between families.
    fn usage(self, page: u16, usage: u16) -> Option<Key> {
        use Family::*;
        Some(match (self, page, usage) {
            (Xiaomi | G10, 1, 0x81)
            | (Xiaomi, 12, 0x30)
            | (Xiaomi, 7, 0x66)
            | (Google, 12, 0x19e) => "power",
            (Xiaomi, 1, 0x84 | 0x86) | (Xiaomi, 12, 0x40) | (Xiaomi | G10, 7, 0x65) => "menu",
            (Xiaomi, 1, 0x89)
            | (Xiaomi, 9, 1)
            | (Xiaomi | Google, 12, 0x41)
            | (Xiaomi, 12, 0xcd)
            | (Xiaomi | G10, 7, 0x28) => "buttonA",
            (_, 12, 0x224)
            | (Xiaomi, 1, 0x88)
            | (Xiaomi, 12, 0x42)
            | (Xiaomi, 7, 0x29 | 0x2a | 0xf1)
            | (Xiaomi, 9, 2) => "buttonB",
            (Xiaomi, 12, 0x194 | 0x80 | 0x6f) | (Xiaomi, 7, 0x35) | (Xiaomi, 9, 4) => "buttonY",
            (_, 12, 0x223) | (Xiaomi, 1, 0x85) | (Xiaomi, 7, 0x4a) => "home",
            (Xiaomi | Google, 12, 0xcf) | (Xiaomi, 7, 0x3e) | (Xiaomi, 9, 3) => "options",
            // AC Search is the G10 voice pulse. Its keyboard alias (7:AA)
            // can follow the same tap and must not toggle dictation again.
            (G10, 12, 0x221) => "options",
            (G10, 12, 0xcd) => "playPause",
            (G10, 7, 0x4b) => "pageUp",
            (G10, 7, 0x4e) => "pageDown",
            (G10, 7, 0x2a) => "delete",
            (Xiaomi, 1, 0x90) | (Google, 12, 0x42) | (Xiaomi | G10, 7, 0x52) => "dpadUp",
            (Xiaomi, 1, 0x91) | (Google, 12, 0x43) | (Xiaomi | G10, 7, 0x51) => "dpadDown",
            (Xiaomi, 1, 0x92) | (Google, 12, 0x45) | (Xiaomi | G10, 7, 0x4f) => "dpadRight",
            (Xiaomi, 1, 0x93) | (Google, 12, 0x44) | (Xiaomi | G10, 7, 0x50) => "dpadLeft",
            (_, 12, 0xe9) | (Xiaomi, 7, 0x80) => "rightShoulder",
            (_, 12, 0xea) | (Xiaomi, 7, 0x81) => "leftShoulder",
            (Google | G10, 12, 0xe2) => "mute",
            (Google, 12, 0x89 | 0x189) => "inputSource",
            (Google, 12, 0x77) => "youtube",
            (Google, 12, 0x78) => "netflix",
            _ => return None,
        })
    }

    /// Only called for a confirmed remote's keyboard collection. Xiaomi's
    /// physical keys survive layout changes, and Keyboard Power (7:66)
    /// translates to E0 5E without a corresponding Windows virtual key.
    pub fn keyboard_key(self, vk: u16, make: u16, e0: bool) -> Option<Key> {
        if self != Self::Xiaomi {
            return self.virtual_key(vk);
        }
        let usage = match (e0, make) {
            (true, 0x5e) => 0x66,
            (true, 0x48) => 0x52,
            (true, 0x50) => 0x51,
            (true, 0x4b) => 0x50,
            (true, 0x4d) => 0x4f,
            (true, 0x47) => 0x4a,
            (true, 0x5d) => 0x65,
            (false, 0x1c) => 0x28,
            (false, 0x01) => 0x29,
            (false, 0x0e) => 0x2a,
            (false, 0x29) => 0x35,
            (true, 0x6a) => return self.usage(12, 0x224),
            (true, 0x32) => return self.usage(12, 0x223),
            (true, 0x30) => return self.usage(12, 0xe9),
            (true, 0x2e) => return self.usage(12, 0xea),
            // A conflicting scan code must never start dictation. Keep the
            // VK-only path for keyboards that provide no make code.
            _ if vk == 0x74 && (e0 || !matches!(make, 0 | 0x3f)) => return None,
            _ => return self.virtual_key(vk),
        };
        self.usage(7, usage)
    }

    /// Translate a fixed set of virtual keys to HID usages, never to text.
    pub fn virtual_key(self, vk: u16) -> Option<Key> {
        let usage = match vk {
            0x26 => 0x52,
            0x28 => 0x51,
            0x25 => 0x50,
            0x27 => 0x4f,
            0x0d => 0x28,
            0x1b => 0x29,
            0x08 => 0x2a,
            0x21 => 0x4b,
            0x22 => 0x4e,
            0x5d => 0x65,
            0x24 => 0x4a,
            0x74 => 0x3e,
            0xc0 => 0x35,
            0xa6 if self == Self::Xiaomi => return self.usage(12, 0x224),
            0xac if self == Self::Xiaomi => return self.usage(12, 0x223),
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
    if !matches!(
        Family::for_id(&remote.id),
        Some(Family::Xiaomi | Family::G10)
    ) {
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
    fn xiaomi_keyboard_replays_all_thirteen_inputs_and_windows_aliases() {
        // Windows scan codes for the keyboard usages in XiaomiRC001Tests,
        // plus Windows Browser Back/Home and Volume aliases if delivered.
        let cases = [
            (0x00, 0x5e, true, "power"),
            (0x26, 0x48, true, "dpadUp"),
            (0x28, 0x50, true, "dpadDown"),
            (0x25, 0x4b, true, "dpadLeft"),
            (0x27, 0x4d, true, "dpadRight"),
            (0x0d, 0x1c, false, "buttonA"),
            (0xa6, 0x6a, true, "buttonB"),
            (0x5d, 0x5d, true, "menu"),
            (0xaf, 0x30, true, "rightShoulder"),
            (0xae, 0x2e, true, "leftShoulder"),
            (0xc0, 0x29, false, "buttonY"),
            (0x24, 0x47, true, "home"),
            (0x74, 0x3f, false, "options"),
            (0xac, 0x32, true, "home"),
            (0x1b, 0x01, false, "buttonB"),
            (0x08, 0x0e, false, "buttonB"),
        ];
        let family = Family::Xiaomi;
        let mut seen = Keys::new();
        for (vk, make, e0, key) in cases {
            assert_eq!(family.keyboard_key(vk, make, e0), Some(key));
            if vk != 0 {
                assert_eq!(family.keyboard_key(vk, 0, false), Some(key));
            }
            seen.insert(key);
        }
        for id in ["xiaomi-rc001", "xiaomi-rc003-ms"] {
            assert_eq!(seen, remote(id).inputs.iter().map(String::as_str).collect());
        }
    }

    #[test]
    fn xiaomi_scan_codes_take_precedence_without_arming_spurious_f5() {
        let family = Family::Xiaomi;
        for (make, key) in [
            (0x48, "dpadUp"),
            (0x50, "dpadDown"),
            (0x4b, "dpadLeft"),
            (0x4d, "dpadRight"),
        ] {
            assert_eq!(family.keyboard_key(0x74, make, true), Some(key));
        }
        assert_eq!(family.keyboard_key(0x26, 0x3f, false), Some("dpadUp"));
        assert_eq!(family.keyboard_key(0x74, 0x3f, true), None);
        assert_eq!(family.keyboard_key(0x74, 0x48, false), None);
        assert_eq!(family.keyboard_key(0xff, 0x5e, true), Some("power"));
        assert_eq!(family.keyboard_key(0x00, 0x5e, false), None);
        assert_eq!(family.keyboard_key(0x00, 0x29, false), Some("buttonY"));
        // The Xiaomi HID usage 7:F1 isn't a Windows virtual key.
        assert_eq!(family.keyboard_key(0xf1, 0, false), None);
        for family in [Family::Google, Family::G10] {
            for (vk, make) in [(0, 0x5e), (0xa6, 0x6a), (0xac, 0x32), (0x74, 0x48)] {
                assert_eq!(family.keyboard_key(vk, make, true), None);
            }
        }
    }

    #[test]
    fn g10_requires_exact_bluetooth_name_and_verified_hardware_ids() {
        let g10 = remote(G10_ID);
        let (vid, pid) = (g10.vendor_id, g10.product_id);
        assert_eq!(Family::for_id(&g10.id), Some(Family::G10));
        assert!(keyboard_identity(
            &format!(r"HID\VID&02{vid:04X}_PID&{pid:04X}"),
            g10
        ));
        assert!(!keyboard_identity(
            &format!(r"HID\VID&02{vid:04X}_PID&0000"),
            g10
        ));
        assert!(!keyboard_identity(
            &format!(r"HID\VID&020000_PID&{pid:04X}"),
            g10
        ));
        assert!(!Family::G10.matches(g10, true, None));
        for name in ["G10_REMOTE", "  g10_remote\n", "G10S PRO BT", "G10S-Pro-BT"] {
            assert!(Family::G10.matches(g10, true, Some(name)));
            assert!(!Family::G10.matches(g10, false, Some(name)));
        }
        for name in [
            "T1-Remote",
            "G10",
            "G10S",
            "G10_REMOTE Keyboard",
            "hid_mouse",
        ] {
            assert!(!Family::G10.matches(g10, true, Some(name)));
        }
    }

    #[test]
    fn g10_keyboard_consumer_and_system_usages_keep_the_mouse_native() {
        let family = Family::G10;
        for (vk, usage, key) in [
            (0x0d, 0x28, "buttonA"),
            (0x26, 0x52, "dpadUp"),
            (0x28, 0x51, "dpadDown"),
            (0x25, 0x50, "dpadLeft"),
            (0x27, 0x4f, "dpadRight"),
            (0x5d, 0x65, "menu"),
            (0x21, 0x4b, "pageUp"),
            (0x22, 0x4e, "pageDown"),
            (0x08, 0x2a, "delete"),
        ] {
            assert_eq!(family.usage(7, usage), Some(key));
            assert_eq!(family.virtual_key(vk), Some(key));
        }
        for (usage, key) in [
            (0x224, "buttonB"),
            (0x223, "home"),
            (0xe2, "mute"),
            (0xe9, "rightShoulder"),
            (0xea, "leftShoulder"),
            (0xcd, "playPause"),
            (0x221, "options"),
        ] {
            assert_eq!(family.usage(12, usage), Some(key));
        }
        assert_eq!(family.usage(1, 0x81), Some("power"));
        for (page, usage) in [
            (1, 0x30),
            (1, 0x31),
            (1, 0x38),
            (9, 1),
            (9, 2),
            (7, 0xaa),
            (12, 0xcf),
            (12, 0x41),
            (7, 0x29),
            (7, 0x4a),
        ] {
            assert_eq!(family.usage(page, usage), None);
        }
        assert_eq!(family.virtual_key(0xaa), None);
    }

    #[test]
    fn g10_search_reports_one_tap_despite_repeats_and_keyboard_alias() {
        let mut buttons = Buttons::default();
        let mut report = |id, page, usage| {
            let keys = Family::G10.report([(page, usage)].into_iter(), None);
            buttons.report(id, 1, keys)
        };
        for _ in 0..2 {
            assert!(report(1, 12, 0).is_empty());
            assert_eq!(report(1, 12, 0x221), [("options", Input::Down)]);
            assert!(report(1, 12, 0x221).is_empty());
            assert!(report(2, 7, 0xaa).is_empty());
            assert_eq!(report(1, 12, 0), [("options", Input::Up)]);
            assert!(report(2, 7, 0).is_empty());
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
