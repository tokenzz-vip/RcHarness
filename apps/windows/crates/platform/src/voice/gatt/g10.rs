//! A G10 and a T1 air mouse can have identical VID/PID and model strings.
//! Windows exposes the same Bluetooth address for HID and GATT, so require
//! that exact physical link as well as the name and the SIG-sourced PnP ID.
use super::{
    BluetoothConnectionStatus, BluetoothLEDevice, DeviceInformation, Remote, WinResult,
    characteristic, read, sig,
};
use crate::input::Readers;
use rcharness_core::tr_format;

fn matches_pnp(remote: &Remote, value: &[u8]) -> bool {
    matches!(*value, [1, vl, vh, pl, ph, _, _]
        if u16::from_le_bytes([vl, vh]) == remote.vendor_id
            && u16::from_le_bytes([pl, ph]) == remote.product_id)
}

fn candidates(remote: &Remote) -> WinResult<Vec<BluetoothLEDevice>> {
    let selector = BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(
        BluetoothConnectionStatus::Connected,
    )?;
    let list = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()?;
    let mut found = vec![];
    for i in 0..list.Size()? {
        let info = list.GetAt(i)?;
        if !remote.matches_bluetooth_name(&info.Name()?.to_string_lossy()) {
            continue;
        }
        let device = BluetoothLEDevice::FromIdAsync(&info.Id()?)?.join()?;
        let address = device.BluetoothAddress()?;
        if !found
            .iter()
            .any(|d: &BluetoothLEDevice| d.BluetoothAddress().ok() == Some(address))
        {
            found.push(device);
        }
    }
    Ok(found)
}

fn same_source(expected: u64, hid: Option<u64>, connected: &[u64]) -> bool {
    expected != 0 && hid == Some(expected) && connected == [expected]
}

fn unique(remote: &Remote, readers: &Readers, expected: u64) -> Result<BluetoothLEDevice, String> {
    let found = candidates(remote).map_err(|e| {
        tr_format!(
            "无法确认蓝牙语音来源 · {e}",
            "Could not verify Bluetooth voice source · {e}"
        )
    })?;
    let addresses = found
        .iter()
        .map(|d| d.BluetoothAddress().unwrap_or_default())
        .collect::<Vec<_>>();
    if !same_source(expected, readers.g10_address(), &addresses) {
        return Err("无法确定唯一的遥控器语音来源，请只连接一只 G10S PRO BT".into());
    }
    let device = found.into_iter().next().unwrap();
    if device
        .DeviceInformation()
        .and_then(|d| d.Pairing())
        .and_then(|p| p.IsPaired())
        .ok()
        != Some(true)
        || device.ConnectionStatus().ok() != Some(BluetoothConnectionStatus::Connected)
        || !device
            .Name()
            .is_ok_and(|name| remote.matches_bluetooth_name(&name.to_string_lossy()))
    {
        return Err("等待已配对的遥控器连接".into());
    }
    Ok(device)
}

pub(super) fn find(remote: &Remote, readers: &Readers) -> Result<(BluetoothLEDevice, u64), String> {
    let expected = readers.g10_address().ok_or("正在等待遥控器按键连接")?;
    let device = unique(remote, readers, expected)?;
    let pnp = characteristic(&device, sig(0x180a), sig(0x2a50))
        .and_then(|c| read(&c))
        .map_err(|e| {
            tr_format!(
                "无法确认遥控器 PnP 身份 · {e}",
                "Could not verify remote PnP identity · {e}"
            )
        })?;
    if !matches_pnp(remote, &pnp) || readers.g10_address() != Some(expected) {
        return Err("遥控器型号与当前选择不符".into());
    }
    Ok((device, expected))
}

pub(super) fn validate(remote: &Remote, readers: &Readers, expected: u64) -> Result<(), String> {
    unique(remote, readers, expected).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_connected_hid_device_can_start_or_resume_audio() {
        assert!(same_source(41, Some(41), &[41]));
        assert!(!same_source(41, None, &[41]));
        assert!(!same_source(41, Some(42), &[41]));
        assert!(!same_source(41, Some(41), &[42]));
        assert!(!same_source(41, Some(41), &[41, 42]));
        assert!(!same_source(41, Some(41), &[]));
        assert!(!same_source(0, Some(0), &[0]));
    }

    #[test]
    fn voice_requires_the_advertised_name_and_sig_vendor_source() {
        let r = rcharness_core::model::remotes()
            .iter()
            .find(|r| r.is_g10())
            .unwrap();
        let [vl, vh] = r.vendor_id.to_le_bytes();
        let [pl, ph] = r.product_id.to_le_bytes();
        let pnp = [1, vl, vh, pl, ph, 0, 0];
        assert!(r.matches_bluetooth_name(" G10_REMOTE "));
        assert!(matches_pnp(r, &pnp));
        for name in ["T1-Remote", "hid_mouse", "G10_REMOTE Keyboard", ""] {
            assert!(!r.matches_bluetooth_name(name));
        }
        assert!(!matches_pnp(r, &pnp[..6]));
        for index in 0..5 {
            let mut invalid = pnp;
            invalid[index] = invalid[index].wrapping_add(1);
            assert!(!matches_pnp(r, &invalid));
        }
    }
}
