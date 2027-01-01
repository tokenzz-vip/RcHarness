//! Read-only microphone access for the WeType engine. The renderer may have
//! different permissions, and checking RcHarness itself tells us nothing here.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicPermission {
    Allowed,
    DeniedByUser,
    DeniedBySystem,
    Prompt,
    NotRunning,
    Unknown,
}

#[cfg(any(windows, test))]
fn is_engine(name: &str) -> bool {
    name.eq_ignore_ascii_case("wetype_server.exe")
}

#[cfg(any(windows, test))]
fn summarize(mut engines: impl Iterator<Item = MicPermission>) -> MicPermission {
    let Some(first) = engines.next() else {
        return MicPermission::NotRunning;
    };
    if engines.all(|status| status == first) {
        first
    } else {
        // Two versions may coexist during an update. Avoid attributing an
        // access decision to the wrong process.
        MicPermission::Unknown
    }
}

#[cfg(windows)]
fn check(pid: u32) -> MicPermission {
    use windows::Security::Authorization::AppCapabilityAccess::{
        AppCapability, AppCapabilityAccessStatus as Status, IAppCapabilityStatics,
    };
    use windows::core::{Interface, factory, h};

    // A background scan may be the last user of the MTA. The generated
    // static method caches its factory across RoUninitialize, which can
    // leave a stale pointer on the next scan. Scope it to this query instead.
    fn access(pid: u32) -> windows::core::Result<Status> {
        let api = factory::<AppCapability, IAppCapabilityStatics>()?;
        let mut result = std::ptr::null_mut();
        // Same ABI as CreateWithProcessIdForUser(None, ...). The static
        // HSTRING is borrowed and from_raw takes ownership of the non-null result.
        let capability = unsafe {
            (api.vtable().CreateWithProcessIdForUser)(
                api.as_raw(),
                std::ptr::null_mut(),
                std::mem::transmute_copy(h!("microphone")),
                pid,
                &mut result,
            )
            .ok()?;
            if result.is_null() {
                return Err(windows::core::Error::empty());
            }
            AppCapability::from_raw(result)
        };
        capability.CheckAccess()
    }

    match access(pid) {
        Ok(Status::Allowed) => MicPermission::Allowed,
        Ok(Status::DeniedByUser) => MicPermission::DeniedByUser,
        Ok(Status::DeniedBySystem) => MicPermission::DeniedBySystem,
        Ok(Status::UserPromptRequired) => MicPermission::Prompt,
        _ => MicPermission::Unknown,
    }
}

/// Called on a WinRT worker. CheckAccess never requests access or opens audio.
#[cfg(windows)]
pub fn wechat_permission() -> MicPermission {
    use windows::Win32::{
        Security::EqualSid,
        System::RemoteDesktop::{WTSEnumerateProcessesW, WTSFreeMemory},
    };
    let mut entries = std::ptr::null_mut();
    let mut count = 0;
    // WTS owns the process names and user SIDs in a single snapshot. Compare
    // with our own entry before querying any engine, including on shared PCs.
    unsafe {
        if WTSEnumerateProcessesW(None, 0, 1, &mut entries, &mut count).is_err()
            || entries.is_null()
        {
            return MicPermission::Unknown;
        }
        let processes = std::slice::from_raw_parts(entries, count as usize);
        let current = processes.iter().find(|p| p.ProcessId == std::process::id());
        let result = match current {
            Some(me) if !me.pUserSid.is_invalid() => summarize(processes.iter().filter_map(|p| {
                if p.SessionId != me.SessionId
                    || p.pProcessName.is_null()
                    || !is_engine(&p.pProcessName.to_string().ok()?)
                {
                    return None;
                }
                if p.pUserSid.is_invalid() {
                    return Some(MicPermission::Unknown);
                }
                EqualSid(me.pUserSid, p.pUserSid).ok()?;
                Some(check(p.ProcessId))
            })),
            _ => MicPermission::Unknown,
        };
        WTSFreeMemory(entries.cast());
        result
    }
}

#[cfg(not(windows))]
pub fn wechat_permission() -> MicPermission {
    MicPermission::Unknown
}

#[cfg(test)]
mod tests {
    use super::{MicPermission::*, *};

    #[test]
    fn only_the_engine_represents_wechat_input() {
        assert!(is_engine("WeType_Server.EXE"));
        assert!(!is_engine("wetype_renderer.exe"));
        assert!(!is_engine("wetype_service.exe"));
        assert!(!is_engine("fake_wetype_server.exe"));
    }

    #[test]
    fn missing_and_conflicting_access_are_not_denials() {
        assert_eq!(summarize(std::iter::empty()), NotRunning);
        assert_eq!(summarize([DeniedByUser].into_iter()), DeniedByUser);
        assert_eq!(summarize([Prompt, Prompt].into_iter()), Prompt);
        assert_eq!(summarize([Allowed, DeniedBySystem].into_iter()), Unknown);
        assert_eq!(summarize([Allowed, Unknown].into_iter()), Unknown);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a running WeType engine for the current user"]
    fn inspect_running_wechat_engine() {
        // Exercise teardown between consecutive visits to the settings page.
        for _ in 0..3 {
            let result = super::super::with_mta(|| Ok(wechat_permission())).unwrap();
            eprintln!("WeType microphone: {result:?}");
            assert!(!matches!(result, Unknown | NotRunning));
        }
    }
}
