//! Resolve a Raw Input handle through its own PnP ancestry. Numeric IDs and
//! model numbers must describe the same peripheral, even with two remotes paired.
use super::decode::{Family, keyboard_identity};
use rcharness_core::model::Remote;
use windows::{
    Devices::Bluetooth::{
        BluetoothLEDevice,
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
    core::PCWSTR,
};

pub(super) enum Collection {
    Keyboard,
    Hid(Vec<u32>),
}

pub(super) struct Candidate {
    pub collection: Collection,
    pub check_address: Option<u64>,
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

pub(super) fn inspect(handle: HANDLE, remote: &Remote, family: Family) -> Option<Candidate> {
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
    let collection = if info.dwType == RIM_TYPEKEYBOARD {
        if family == Family::Google
            || !keyboard_identity(&property(current, &DEVPKEY_Device_HardwareIds)?, remote)
        {
            return None;
        }
        Collection::Keyboard
    } else {
        // RID_DEVICE_INFO uses a tagged union. This branch only handles RIM_TYPEHID.
        let hid = unsafe { info.Anonymous.hid };
        if hid.dwVendorId != remote.vendor_id as u32
            || hid.dwProductId != remote.product_id as u32
            || !family.classes().contains(&(hid.usUsagePage, hid.usUsage))
        {
            return None;
        }
        Collection::Hid(preparsed(handle)?)
    };

    let mut names = Vec::new();
    let mut bluetooth = false;
    let mut address = None;
    for _ in 0..8 {
        let id = property(current, &DEVPKEY_Device_InstanceId)?.to_ascii_uppercase();
        names.extend(property(current, &DEVPKEY_Device_FriendlyName));
        names.extend(property(current, &DEVPKEY_Device_BusReportedDeviceDesc));
        bluetooth |= id.starts_with("BTHLE\\") || id.starts_with("BTHLEDEVICE\\");
        if let Some(suffix) = id.strip_prefix("BTHLE\\DEV_") {
            let raw = suffix.split('\\').next()?;
            if raw.len() == 12 {
                address = u64::from_str_radix(raw, 16).ok();
            }
            break;
        }
        let mut parent = 0;
        if unsafe { CM_Get_Parent(&mut parent, current, 0) } != CR_SUCCESS {
            break;
        }
        current = parent;
    }

    let check_address = if family == Family::Xiaomi {
        // Do not fall back to a display name when the two Xiaomi models overlap.
        Some(address?)
    } else if family.matches(remote, bluetooth, &names, None) {
        None
    } else {
        return None;
    };
    Some(Candidate {
        collection,
        check_address,
    })
}

/// Called on a short-lived worker, never on the UI or Raw Input message pump.
pub(super) fn read_model(address: u64) -> windows::core::Result<String> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let result = (|| {
        let device = BluetoothLEDevice::FromBluetoothAddressAsync(address)?.join()?;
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
    })();
    unsafe { RoUninitialize() };
    result
}

impl Collection {
    pub fn decode(
        &self,
        family: Family,
        report: &[u8],
    ) -> Option<std::collections::BTreeSet<&'static str>> {
        let Self::Hid(data) = self else { return None };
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
}
