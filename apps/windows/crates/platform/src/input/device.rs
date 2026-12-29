//! Resolve a Raw Input handle through its own PnP ancestry. Numeric IDs and
//! model numbers must describe the same peripheral, even with two remotes paired.
use super::decode::{Family, Keys, keyboard_identity};
use rcharness_core::model::{Remote, remotes};
use std::collections::BTreeSet;
use windows::{
    Devices::Bluetooth::{
        BluetoothConnectionStatus, BluetoothLEDevice,
        GenericAttributeProfile::{
            GattCharacteristicUuids, GattCommunicationStatus, GattServiceUuids,
        },
    },
    Storage::Streams::DataReader,
    Win32::{
        Devices::{DeviceAndDriverInstallation::*, HumanInterfaceDevice::*, Properties::*},
        Foundation::{DEVPROPKEY, HANDLE},
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        UI::Input::*,
    },
    core::{GUID, PCWSTR, Result as WinResult},
};

pub(super) enum Collection {
    Keyboard,
    Hid(Vec<u32>),
    GoogleIndexed(Vec<u32>),
}

pub(super) struct Candidate {
    pub collection: Collection,
    pub address: Option<u64>,
    pub google_reader: Option<(u64, Vec<u16>)>,
    pub g10: Option<G10Accessory>,
}

pub(super) fn handles() -> Option<Vec<HANDLE>> {
    let size = size_of::<RAWINPUTDEVICELIST>() as u32;
    // A hotplug can change the list between the two queries.
    for _ in 0..3 {
        let mut count = 0;
        if unsafe { GetRawInputDeviceList(None, &mut count, size) } == u32::MAX {
            break;
        }
        if count == 0 {
            return Some(Vec::new());
        }
        let mut list = vec![RAWINPUTDEVICELIST::default(); count as usize];
        let read = unsafe { GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut count, size) };
        if read != u32::MAX {
            return Some(
                list.into_iter()
                    .take(read as usize)
                    .filter(|item| matches!(item.dwType, RIM_TYPEHID | RIM_TYPEKEYBOARD))
                    .map(|item| item.hDevice)
                    .collect(),
            );
        }
    }
    None
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct G10Accessory {
    pub address: u64,
    pub node: u32,
}

impl G10Accessory {
    // Read the Windows Bluetooth accessory percentage from the same BTHLE
    // node as the verified button collection, even with voice turned off.
    pub fn battery(self) -> Option<u8> {
        const BATTERY: DEVPROPKEY = DEVPROPKEY {
            fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
            pid: 2,
        };
        let mut value = 0u8;
        let mut size = size_of_val(&value) as u32;
        let mut kind = DEVPROPTYPE::default();
        let status = unsafe {
            CM_Get_DevNode_PropertyW(
                self.node,
                &BATTERY,
                &mut kind,
                Some(&mut value),
                &mut size,
                0,
            )
        };
        if status != CR_SUCCESS || size != 1 || kind != DEVPROP_TYPE_BYTE {
            return None;
        }
        g10_percentage(value)
    }
}

// Firmware 0.0.1 can report 114–115. Match the Mac accessory display,
// reserving the invalid byte 255 for an unknown charge.
fn g10_percentage(value: u8) -> Option<u8> {
    (value < u8::MAX).then_some(value.min(100))
}

fn le_address(instance: &str) -> Option<u64> {
    let raw = instance.strip_prefix("BTHLE\\DEV_")?.split('\\').next()?;
    if raw.len() != 12 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(raw, 16).ok().filter(|&n| n != 0)
}

fn node(path: PCWSTR) -> Option<u32> {
    // The size query intentionally returns ERROR_INSUFFICIENT_BUFFER and
    // supplies SP_DEVINFO_DATA without needing a second copy of the path.
    unsafe {
        let list = SetupDiCreateDeviceInfoList(None, None).ok()?;
        let mut interface = SP_DEVICE_INTERFACE_DATA {
            cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        let mut device = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        if SetupDiOpenDeviceInterfaceW(list, path, 0, Some(&mut interface)).is_ok() {
            let mut bytes = 0;
            let _ = SetupDiGetDeviceInterfaceDetailW(
                list,
                &interface,
                None,
                0,
                Some(&mut bytes),
                Some(&mut device),
            );
        }
        let _ = SetupDiDestroyDeviceInfoList(list);
        (device.DevInst != 0).then_some(device.DevInst)
    }
}

fn property(node: u32, key: &DEVPROPKEY) -> Option<String> {
    let mut value = [0u16; 2048];
    let mut size = size_of_val(&value) as u32;
    let mut kind = DEVPROPTYPE::default();
    // The only requested properties are strings or MULTI_SZ hardware IDs.
    let result = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            key,
            &mut kind,
            Some(value.as_mut_ptr().cast()),
            &mut size,
            0,
        )
    };
    if result != CR_SUCCESS || !matches!(kind, DEVPROP_TYPE_STRING | DEVPROP_TYPE_STRING_LIST) {
        return None;
    }
    Some(
        String::from_utf16_lossy(&value[..size as usize / 2])
            .trim_end_matches('\0')
            .to_owned(),
    )
}

fn preparsed(handle: HANDLE) -> Option<Vec<u32>> {
    let mut bytes = 0;
    unsafe {
        if GetRawInputDeviceInfoW(Some(handle), RIDI_PREPARSEDDATA, None, &mut bytes) != 0
            || !(1..=1_048_576).contains(&bytes)
        {
            return None;
        }
        let mut data = vec![0u32; (bytes as usize).div_ceil(4)];
        let size = GetRawInputDeviceInfoW(
            Some(handle),
            RIDI_PREPARSEDDATA,
            Some(data.as_mut_ptr().cast()),
            &mut bytes,
        );
        (size == bytes).then_some(data)
    }
}

pub(super) fn inspect(handle: HANDLE, profiles: &[Remote]) -> Option<(&Remote, Candidate)> {
    let mut info = RID_DEVICE_INFO {
        cbSize: size_of::<RID_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    let mut bytes = info.cbSize;
    let mut path = [0u32; 1024]; // RIDI_DEVICENAME takes WCHAR counts and DWORD alignment.
    let mut length = (size_of_val(&path) / 2 - 1) as u32;
    unsafe {
        if GetRawInputDeviceInfoW(
            Some(handle),
            RIDI_DEVICEINFO,
            Some((&raw mut info).cast()),
            &mut bytes,
        ) == u32::MAX
            || !matches!(info.dwType, RIM_TYPEHID | RIM_TYPEKEYBOARD)
            || GetRawInputDeviceInfoW(
                Some(handle),
                RIDI_DEVICENAME,
                Some(path.as_mut_ptr().cast()),
                &mut length,
            ) == u32::MAX
        {
            return None;
        }
    }
    let mut current = node(PCWSTR(path.as_ptr().cast()))?;
    let (remote, collection) = if info.dwType == RIM_TYPEKEYBOARD {
        let ids = property(current, &DEVPKEY_Device_HardwareIds)?;
        let remote = profiles
            .iter()
            .find(|remote| keyboard_identity(&ids, remote))?;
        (remote, Collection::Keyboard)
    } else {
        // RID_DEVICE_INFO uses a tagged union. This branch only handles RIM_TYPEHID.
        let hid = unsafe { info.Anonymous.hid };
        let remote = profiles.iter().find(|remote| {
            hid.dwVendorId == remote.vendor_id as u32
                && hid.dwProductId == remote.product_id as u32
                && Family::for_id(&remote.id).is_some_and(|family| {
                    family.classes().contains(&(hid.usUsagePage, hid.usUsage))
                })
        })?;
        (remote, Collection::Hid(preparsed(handle)?))
    };
    let family = Family::for_id(&remote.id)?;

    let mut bluetooth = false;
    let mut address = None;
    for _ in 0..8 {
        let id = property(current, &DEVPKEY_Device_InstanceId)?.to_ascii_uppercase();
        bluetooth |= id.starts_with("BTHLE\\") || id.starts_with("BTHLEDEVICE\\");
        if id.starts_with("BTHLE\\DEV_") {
            address = le_address(&id);
            break;
        }
        let mut parent = 0;
        if unsafe { CM_Get_Parent(&mut parent, current, 0) } != CR_SUCCESS {
            break;
        }
        current = parent;
    }

    let g10 = match family {
        // Do not fall back to a display name when the two Xiaomi models overlap.
        Family::Xiaomi if address.is_some() => None,
        Family::Google if family.matches(remote, bluetooth, None) => None,
        Family::Xiaomi | Family::Google => return None,
        Family::G10 => {
            // Only the LE device itself carries the full product name. Generic
            // collection names and a VID/PID match cannot distinguish a T1.
            let name = property(current, &DEVPKEY_Device_FriendlyName)?;
            if !family.matches(remote, bluetooth, Some(&name)) {
                return None;
            }
            Some(G10Accessory {
                address: address?,
                node: current,
            })
        }
    };
    // Other batches use direct Consumer usages. Check this interface's
    // descriptor before interpreting any byte as an index.
    let collection = match collection {
        Collection::Hid(data) if family == Family::Google && indexed_buttons(&data) => {
            Collection::GoogleIndexed(data)
        }
        other => other,
    };
    // Match the BLE voice hint to this verified Consumer Control collection,
    // never to a second paired remote with the same VID/PID.
    let google_reader = address
        .filter(|_| matches!(collection, Collection::GoogleIndexed(_)))
        .map(|address| {
            let name = PCWSTR(path.as_ptr().cast());
            let path = unsafe { name.as_wide() };
            (address, path.iter().copied().chain([0]).collect())
        });
    Some((
        remote,
        Candidate {
            collection,
            address,
            google_reader,
            g10,
        },
    ))
}

/// Called on a background worker, never on the UI or Raw Input message pump.
fn with_peripheral<T>(
    address: u64,
    read: impl FnOnce(&BluetoothLEDevice) -> WinResult<T>,
) -> WinResult<T> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let result = (|| {
        let device = BluetoothLEDevice::FromBluetoothAddressAsync(address)?.join()?;
        read(&device)
    })();
    unsafe { RoUninitialize() };
    result
}

pub(super) fn read_model(address: u64) -> WinResult<String> {
    with_peripheral(address, model_number)
}

fn model_number(device: &BluetoothLEDevice) -> WinResult<String> {
    let service = device
        .GetGattServicesForUuidAsync(GattServiceUuids::DeviceInformation()?)?
        .join()?
        .Services()?
        .GetAt(0)?;
    let characteristic = service
        .GetCharacteristicsForUuidAsync(GattCharacteristicUuids::ModelNumberString()?)?
        .join()?
        .Characteristics()?
        .GetAt(0)?;
    let result = characteristic.ReadValueAsync()?.join()?;
    if result.Status()? != GattCommunicationStatus::Success {
        return Ok(String::new());
    }
    let value = result.Value()?;
    let reader = DataReader::FromBuffer(&value)?;
    let mut bytes = vec![0; reader.UnconsumedBufferLength()?.min(128) as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes)
        .trim_matches(|c: char| c.is_whitespace() || c.is_control())
        .to_owned())
}

pub(super) fn connected_remotes() -> BTreeSet<String> {
    let candidates = handles()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|handle| {
            let (remote, candidate) = inspect(handle, remotes())?;
            Some((remote, candidate.address?))
        });
    connected_ids(candidates, |family, address| {
        with_peripheral(address, |device| {
            if device.ConnectionStatus()? != BluetoothConnectionStatus::Connected {
                return Ok(None);
            }
            let id = match family {
                Family::Xiaomi => model_number(device)?,
                Family::G10 | Family::Google => device.Name()?.to_string_lossy(),
            };
            Ok((device.ConnectionStatus()? == BluetoothConnectionStatus::Connected).then_some(id))
        })
        .ok()
        .flatten()
    })
}

fn connected_ids(
    candidates: impl IntoIterator<Item = (&'static Remote, u64)>,
    mut live_identity: impl FnMut(Family, u64) -> Option<String>,
) -> BTreeSet<String> {
    let mut connected = BTreeSet::new();
    let mut checked = BTreeSet::new();
    for (remote, address) in candidates {
        // Several collections can belong to one physical remote.
        if !checked.insert(address) {
            continue;
        }
        let Some(family) = Family::for_id(&remote.id) else {
            continue;
        };
        let Some(id) = live_identity(family, address) else {
            continue;
        };
        // Both Xiaomi profiles can pass the same hardware ID check. Only
        // mark the exact model reported by this BLE address.
        for candidate in remotes() {
            if candidate.vendor_id == remote.vendor_id
                && candidate.product_id == remote.product_id
                && family.matches(candidate, true, Some(&id))
            {
                connected.insert(candidate.id.clone());
            }
        }
    }
    connected
}

fn indexed_buttons(data: &[u32]) -> bool {
    let mut caps = HIDP_CAPS::default();
    let descriptor = PHIDP_PREPARSED_DATA(data.as_ptr() as isize);
    if unsafe { HidP_GetCaps(descriptor, &mut caps) } != HIDP_STATUS_SUCCESS
        || caps.InputReportByteLength != 3
    {
        return false;
    }
    // Parse known slots locally. No reports are sent to the device or desktop.
    [(7, "buttonA"), (3, "dpadUp")]
        .into_iter()
        .all(|(index, key)| decode_hid(data, Family::Google, &[1, index, 0]) == Some([key].into()))
}

pub(super) struct Decoded {
    pub keys: Keys,
    pub partial: bool,
}

impl Collection {
    pub fn decode(&self, family: Family, report: &[u8]) -> Option<Decoded> {
        match self {
            Self::Keyboard => None,
            Self::GoogleIndexed(data) if report.first() == Some(&1) => {
                let slots @ [_, a, b] = super::google::indexed(report)?;
                let keys = decode_hid(data, family, &slots)?;
                // Count distinct occupied slots. Unmapped Consumer usages
                // (e.g. play/pause) must never look like an all-zero release.
                let occupied = usize::from(a != 0) + usize::from(b != 0 && b != a);
                Some(Decoded {
                    partial: keys.len() < occupied,
                    keys,
                })
            }
            Self::Hid(data) | Self::GoogleIndexed(data) => Some(Decoded {
                keys: decode_hid(data, family, report)?,
                partial: false,
            }),
        }
    }
}

fn decode_hid(data: &[u32], family: Family, report: &[u8]) -> Option<Keys> {
    let descriptor = PHIDP_PREPARSED_DATA(data.as_ptr() as isize);
    // Both the preparsed data and the report come from this exact interface.
    unsafe {
        let mut usages = [USAGE_AND_PAGE::default(); 64];
        let mut count = usages.len() as u32;
        let status = HidP_GetUsagesEx(
            HidP_Input,
            None,
            usages.as_mut_ptr(),
            &mut count,
            descriptor,
            report,
        );
        let mut value = 0u32;
        let hat = (family == Family::Xiaomi
            && HidP_GetUsageValue(HidP_Input, 1, None, 0x39, &mut value, descriptor, report)
                == HIDP_STATUS_SUCCESS)
            .then_some(value);
        if status != HIDP_STATUS_SUCCESS {
            hat?;
            count = 0;
        }
        let pressed = usages
            .get(..count as usize)?
            .iter()
            .map(|entry| (entry.UsagePage, entry.Usage));
        Some(family.report(pressed, hat))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_requires_live_identity_and_groups_collections_by_address() {
        let xiaomi = remotes().iter().find(|r| r.id == "xiaomi-rc001").unwrap();
        let pro = remotes()
            .iter()
            .find(|r| r.id == "xiaomi-rc003-ms")
            .unwrap();
        let google = remotes().iter().find(|r| r.id == "google-g9n9n").unwrap();
        let g10 = remotes().iter().find(|r| r.is_g10()).unwrap();
        let mut checked = Vec::new();
        let ids = connected_ids(
            [(xiaomi, 1), (xiaomi, 1), (google, 2), (g10, 3), (xiaomi, 4)],
            |_, address| {
                checked.push(address);
                match address {
                    1 => Some(pro.model.clone()),
                    2 => None, // Paired, no live LE connection.
                    3 => Some("T1-Remote".into()),
                    _ => Some(String::new()),
                }
            },
        );
        assert_eq!(checked, [1, 2, 3, 4]);
        assert_eq!(ids, BTreeSet::from([pro.id.clone()]));
        let ids = connected_ids([(google, 2), (g10, 3)], |_, addr| {
            Some(
                if addr == 2 {
                    "Chromecast Remote"
                } else {
                    "G10_REMOTE"
                }
                .into(),
            )
        });
        assert_eq!(ids, BTreeSet::from([google.id.clone(), g10.id.clone()]));
    }

    #[test]
    fn only_ble_device_ancestors_with_known_addresses_are_used() {
        assert_eq!(
            le_address(r"BTHLE\DEV_102030A0B0C0\1"),
            Some(0x102030a0b0c0)
        );
        for id in [
            r"BTHENUM\DEV_102030A0B0C0\1",
            r"BTHLEDEVICE\DEV_102030A0B0C0\1",
            r"USB\DEV_102030A0B0C0\1",
            r"BTHLE\DEV_000000000000\1",
            r"BTHLE\DEV_102030A0B0C00\1",
            r"BTHLE\DEV_102030A0B0CZ\1",
        ] {
            assert_eq!(le_address(id), None);
        }
    }

    #[test]
    fn g10_firmware_overreports_are_clamped_but_invalid_charge_stays_unknown() {
        for level in [0, 47, 100, 114, 115, 254] {
            assert_eq!(g10_percentage(level), Some(level.min(100)));
        }
        assert_eq!(g10_percentage(255), None);
    }
}
