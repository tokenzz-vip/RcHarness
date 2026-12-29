//! Read the recording state on the selected cable. A microphone permission,
//! a live process, and activity by another recorder are not a WeType stream.
//! All COM objects stay on the caller's MTA. No capture client is opened.
use super::endpoints;
use std::path::Path;
use windows::{
    Win32::{
        Foundation::{CloseHandle, S_OK},
        Media::Audio::{
            AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionControl2,
            IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
        },
        Security::EqualSid,
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance},
            Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
            RemoteDesktop::{WTS_PROCESS_INFOW, WTSEnumerateProcessesW, WTSFreeMemory},
            Threading::{
                OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
    },
    core::{HRESULT, HSTRING, Interface, PWSTR, w},
};

pub struct WechatRecorder {
    render: IMMDevice,
    capture: IMMDevice,
    manager: IAudioSessionManager2,
    install: String,
}

impl WechatRecorder {
    pub fn new(render_key: &str) -> Option<Self> {
        let install = install_path()?;
        let devices = endpoints::scan().ok()?;
        let output = devices.selected(render_key).filter(|d| d.is_cable)?;
        let capture_key = output.capture_key.as_ref()?;
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let render = enumerator.GetDevice(&HSTRING::from(&output.key)).ok()?;
            let capture = enumerator.GetDevice(&HSTRING::from(capture_key)).ok()?;
            let manager = capture.Activate(CLSCTX_ALL, None).ok()?;
            Some(Self {
                render,
                capture,
                manager,
                install,
            })
        }
    }

    /// Unknown on device loss, missing WeType, or an inconclusive snapshot.
    /// Refresh both lists because either process can restart during dictation.
    pub fn active(&self) -> Option<bool> {
        self.snapshot(false)
    }

    pub fn exclusive(&self) -> Option<bool> {
        self.snapshot(true)
    }

    fn snapshot(&self, exclusive: bool) -> Option<bool> {
        unsafe {
            if self.render.GetState().ok()? != DEVICE_STATE_ACTIVE
                || self.capture.GetState().ok()? != DEVICE_STATE_ACTIVE
            {
                return None;
            }
            let owners = owners(&self.install)?;
            let sessions = self.manager.GetSessionEnumerator().ok()?;
            let mut active = false;
            let mut reader = None;
            for index in 0..sessions.GetCount().ok()? {
                let session = sessions.GetSession(index).ok()?;
                if session.GetState().ok()? != AudioSessionStateActive {
                    continue;
                }
                let control = session.cast::<IAudioSessionControl2>().ok()?;
                let mut pid = 0;
                let status = (control.vtable().GetProcessId)(control.as_raw(), &mut pid);
                let trusted = matches_owner(&owners, status, pid)?;
                if exclusive && (!trusted || reader.is_some_and(|previous| pid != previous)) {
                    return None;
                }
                reader = Some(pid);
                active |= trusted;
            }
            Some(active)
        }
    }
}

fn matches_owner(owners: &[u32], status: HRESULT, pid: u32) -> Option<bool> {
    // GetProcessId also has a *successful* multi-process status. In that
    // case the PID only identifies the session creator, not its current user.
    (status == S_OK && pid != 0).then(|| owners.contains(&pid))
}

fn install_path() -> Option<String> {
    let mut buffer = [0u16; 4096];
    let mut bytes = size_of_val(&buffer) as u32;
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Tencent\\WeType"),
            w!("InstallPath"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
        .ok()
        .ok()?;
    }
    let end = buffer.iter().position(|unit| *unit == 0)?;
    let path = String::from_utf16(&buffer[..end]).ok()?;
    Path::new(&path).is_absolute().then_some(path)
}

fn image_path(pid: u32) -> Option<String> {
    let mut buffer = [0u16; 4096];
    let mut length = buffer.len() as u32;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
    }
    String::from_utf16(&buffer[..length as usize]).ok()
}

fn recorder(name: &str) -> bool {
    // In WeType 3.0.4 the recording session belongs to wetype_update.exe.
    name.eq_ignore_ascii_case("wetype_update.exe") || name.eq_ignore_ascii_case("wetype_server.exe")
}

fn installed(install: &str, name: &str, image: &str) -> bool {
    image.rsplit_once('\\').is_some_and(|(folder, file)| {
        file.eq_ignore_ascii_case(name)
            && folder.eq_ignore_ascii_case(install.trim_end_matches('\\'))
    })
}

fn owners(install: &str) -> Option<Vec<u32>> {
    let mut entries = std::ptr::null_mut();
    let mut count = 0;
    unsafe {
        WTSEnumerateProcessesW(None, 0, 1, &mut entries, &mut count).ok()?;
        if entries.is_null() {
            return None;
        }
        // WTS owns the user SIDs and names for the duration of this snapshot.
        let result = collect(std::slice::from_raw_parts(entries, count as usize), install);
        WTSFreeMemory(entries.cast());
        result
    }
}

fn collect(processes: &[WTS_PROCESS_INFOW], install: &str) -> Option<Vec<u32>> {
    let me = processes
        .iter()
        .find(|p| p.ProcessId == std::process::id())?;
    if me.pUserSid.is_invalid() {
        return None;
    }
    let mut pids = Vec::new();
    for p in processes {
        if p.SessionId != me.SessionId || p.pProcessName.is_null() {
            continue;
        }
        let Ok(name) = (unsafe { p.pProcessName.to_string() }) else {
            continue;
        };
        if !recorder(&name) {
            continue;
        }
        if p.pUserSid.is_invalid() {
            return None;
        }
        if unsafe { EqualSid(me.pUserSid, p.pUserSid) }.is_err() {
            continue;
        }
        if !installed(install, &name, &image_path(p.ProcessId)?) {
            return None;
        }
        pids.push(p.ProcessId);
    }
    (!pids.is_empty()).then_some(pids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrelated_and_ambiguous_sessions_do_not_count_as_recording() {
        let owners = [21, 22];
        assert_eq!(matches_owner(&owners, S_OK, 21), Some(true));
        assert_eq!(matches_owner(&owners, S_OK, 22), Some(true));
        assert_eq!(matches_owner(&owners, S_OK, 33), Some(false));
        assert_eq!(matches_owner(&owners, S_OK, 0), None);
        assert_eq!(matches_owner(&owners, HRESULT(0x0889000d), 21), None);
        assert_eq!(matches_owner(&owners, HRESULT(-1), 21), None);
    }

    #[test]
    fn only_trusted_recorder_images_can_match() {
        assert!(recorder("WeType_Update.exe"));
        assert!(recorder("wetype_server.exe"));
        for other in [
            "wetype_service.exe",
            "wetype_renderer.exe",
            "Weixin.exe",
            "SystemSettings.exe",
            "other_wetype_update.exe",
        ] {
            assert!(!recorder(other));
        }
        let install = r"C:\Tencent\WeType\3\";
        let name = "wetype_update.exe";
        assert!(installed(
            install,
            name,
            r"c:\tencent\wetype\3\WeType_Update.exe"
        ));
        assert!(!installed(
            install,
            name,
            r"C:\Tencent\WeType\32\wetype_update.exe"
        ));
        assert!(!installed(
            install,
            name,
            r"C:\Tencent\WeType\3\wetype_renderer.exe"
        ));
    }

    #[test]
    #[ignore = "requires a paired VB-CABLE and WeType running for the current user"]
    fn inspect_wechat_recorder() {
        super::super::with_mta(|| {
            let devices = endpoints::scan()?;
            let output = devices.recommended().expect("unique VB-CABLE pair");
            let init = std::time::Instant::now();
            let recorder = WechatRecorder::new(&output.key).expect("recorder");
            eprintln!("WeType session manager initialized in {:?}", init.elapsed());
            eprintln!("Verified owners: {:?}", owners(&recorder.install));
            let start = std::time::Instant::now();
            for _ in 0..3 {
                let active = recorder.active().expect("WeType recording state");
                eprintln!("WeType active on {}: {active}", output.name);
            }
            eprintln!("Three read-only session checks in {:?}", start.elapsed());
            Ok(())
        })
        .unwrap();
    }
}
