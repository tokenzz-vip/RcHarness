use super::{Device, Devices, Port, resolve};
use windows::{
    Win32::{
        Devices::FunctionDiscovery::{
            PKEY_Device_ContainerId, PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName,
            PKEY_DeviceInterface_FriendlyName,
        },
        Foundation::PROPERTYKEY,
        Media::Audio::{
            DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, DEVICE_STATE_UNPLUGGED,
            EDataFlow, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole,
            eRender,
        },
        System::Com::{
            CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ,
            StructuredStorage::PropVariantToGUID,
        },
        UI::Shell::PropertiesSystem::IPropertyStore,
    },
    core::Result,
};

fn endpoint_id(device: &IMMDevice) -> Result<String> {
    // IMMDevice::GetId allocates a null-terminated string with CoTaskMemAlloc.
    unsafe {
        let id = device.GetId()?;
        let key = id.to_string();
        CoTaskMemFree(Some(id.as_ptr().cast()));
        Ok(key?)
    }
}

fn property(store: &IPropertyStore, key: &PROPERTYKEY) -> Result<String> {
    Ok(unsafe { store.GetValue(key)? }.to_string())
}

fn endpoints(enumerator: &IMMDeviceEnumerator, flow: EDataFlow) -> Result<Vec<Device>> {
    // Exclude stale, not-present entries left by removed drivers.
    let mask =
        DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0 | DEVICE_STATE_UNPLUGGED.0);
    let collection = unsafe { enumerator.EnumAudioEndpoints(flow, mask)? };
    let mut endpoints = Vec::new();
    for index in 0..unsafe { collection.GetCount()? } {
        let endpoint = unsafe { collection.Item(index)? };
        let state = unsafe { endpoint.GetState()? };
        let store = unsafe { endpoint.OpenPropertyStore(STGM_READ)? };
        let name = property(&store, &PKEY_Device_FriendlyName)?;
        if name.is_empty() {
            continue;
        }
        let adapter = property(&store, &PKEY_DeviceInterface_FriendlyName).unwrap_or_default();
        let description = property(&store, &PKEY_Device_DeviceDesc).unwrap_or_default();
        let container = unsafe {
            store
                .GetValue(&PKEY_Device_ContainerId)
                .and_then(|value| PropVariantToGUID(&value))
        }
        .ok()
        .map(|id| id.to_u128());
        endpoints.push(Device {
            key: endpoint_id(&endpoint)?,
            name,
            port: Port::detect(&adapter, &description),
            container,
            active: state == DEVICE_STATE_ACTIVE,
            disabled: state == DEVICE_STATE_DISABLED,
        });
    }
    Ok(endpoints)
}

// The caller owns the COM apartment. Return only copied metadata to the UI.
pub(super) fn scan() -> Result<Devices> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    let renders = endpoints(&enumerator, eRender)?;
    let captures = endpoints(&enumerator, eCapture)?;
    let mut devices = resolve(&renders, &captures);
    if let Ok(key) = unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) }
        .and_then(|device| endpoint_id(&device))
    {
        devices.default_input = captures.into_iter().find(|d| d.key == key).map(|d| d.name);
        devices.default_input_key = Some(key);
    }
    Ok(devices)
}
