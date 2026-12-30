//! Resolve the selected render device without using a default output. The
//! default recording device is informational and is never opened for a test.
#[cfg(any(windows, test))]
use rcharness_core::language::tr;
#[cfg(windows)]
use rcharness_core::tr_format;
#[cfg(windows)]
mod native;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CableStatus {
    #[default]
    Missing,
    Disabled,
    Incomplete,
    Ambiguous,
    Ready,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Endpoint {
    pub key: String,
    pub name: String,
    pub is_cable: bool,
    pub capture: Option<String>,
    pub(super) capture_key: Option<String>,
    primary: bool,
}

impl Endpoint {
    pub fn available(&self) -> bool {
        !self.is_cable || self.capture_key.is_some()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Devices {
    pub outputs: Vec<Endpoint>,
    pub default_input: Option<String>,
    default_input_key: Option<String>,
    pub cable_status: CableStatus,
}

impl Devices {
    pub fn matches_default_input(&self, output: &Endpoint) -> Option<bool> {
        Some(self.default_input_key.as_ref()? == output.capture_key.as_ref()?)
    }

    pub fn selected(&self, key: &str) -> Option<&Endpoint> {
        if key.trim().is_empty() {
            return None;
        }
        if let Some(device) = self.outputs.iter().find(|d| d.key == key) {
            return Some(device);
        }
        // WinMM stored at most 31 UTF-16 code units in WAVEOUTCAPSW::szPname.
        // A shorter prefix cannot be a truncated name. Even a full name may
        // collide with the truncated name of a different output.
        let truncated = key.encode_utf16().count() == 31;
        let mut matches = self
            .outputs
            .iter()
            .filter(|d| d.name == key || (truncated && d.name.starts_with(key)));
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    }

    pub fn recommended(&self) -> Option<&Endpoint> {
        if self.cable_status != CableStatus::Ready {
            return None;
        }
        self.outputs
            .iter()
            .filter(|d| d.capture_key.is_some())
            .max_by_key(|d| d.primary)
    }
}

#[cfg(windows)]
pub fn scan() -> Result<Devices, String> {
    native::scan().map_err(|error| {
        tr_format!(
            "无法枚举 Windows 音频设备 · {error}",
            "Could not list Windows audio devices · {error}"
        )
    })
}

#[cfg(not(windows))]
pub fn scan() -> Result<Devices, String> {
    Ok(Devices::default())
}

#[cfg(windows)]
pub(super) fn render_id(key: &str) -> Result<String, String> {
    let devices = scan()?;
    let output = devices.selected(key).ok_or(tr(
        "接收设备不可用或名称重复，请重新选择",
        "Receiver unavailable or name duplicated. Select it again.",
    ))?;
    if !output.available() {
        return Err(tr(
            "无法确认配对的 CABLE Output，请检查虚拟声卡",
            "Could not verify paired CABLE Output. Check the virtual audio device.",
        )
        .into());
    }
    Ok(output.key.clone())
}

impl Devices {
    #[cfg(any(windows, test))]
    pub(super) fn verify_pair(&self, render: &str, capture: &str) -> Result<(), String> {
        if self
            .outputs
            .iter()
            .any(|d| d.key == render && d.is_cable && d.capture_key.as_deref() == Some(capture))
        {
            Ok(())
        } else {
            Err(tr(
                "虚拟声卡配对已更改，已取消回读。请刷新设备后重试。",
                "Audio pairing changed. Test canceled. Refresh devices and retry.",
            )
            .into())
        }
    }
}

#[cfg(any(windows, test))]
use detection::{Device, Port, resolve};

#[cfg(any(windows, test))]
mod detection {
    use super::{CableStatus, Devices, Endpoint};

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(super) enum Port {
        Primary,
        Auxiliary,
        Capture,
        Other,
    }

    impl Port {
        // Check the adapter and driver-supplied description independently of
        // the friendly name, which users can change in Sound settings.
        pub(super) fn detect(adapter: &str, description: &str) -> Option<Self> {
            let adapter = adapter
                .split_once("- ")
                .and_then(|(index, rest)| index.parse::<u32>().ok().map(|_| rest))
                .unwrap_or(adapter);
            if !adapter.eq_ignore_ascii_case("VB-Audio Virtual Cable") {
                return None;
            }
            Some(match description.to_ascii_lowercase().as_str() {
                "cable input" => Self::Primary,
                "cable in 16ch" | "cable in 16 ch" => Self::Auxiliary,
                "cable output" => Self::Capture,
                _ => Self::Other,
            })
        }
    }

    pub(super) struct Device {
        pub key: String,
        pub name: String,
        pub port: Option<Port>,
        pub container: Option<u128>,
        pub active: bool,
        pub disabled: bool,
    }

    pub(super) fn resolve(renders: &[Device], captures: &[Device]) -> Devices {
        let mut devices = Devices::default();
        let mut ambiguous = false;
        let mut paired = None;
        for render in renders.iter().filter(|d| d.active) {
            let mut capture = None;
            if let Some(container) = render.container.filter(|id| *id != 0)
                && matches!(render.port, Some(Port::Primary | Port::Auxiliary))
            {
                let mut peers = captures.iter().filter(|d| {
                    d.active && d.container == Some(container) && d.port == Some(Port::Capture)
                });
                let candidate = peers.next();
                let duplicate = renders.iter().any(|d| {
                    d.active
                        && d.key != render.key
                        && d.container == Some(container)
                        && d.port == render.port
                });
                if duplicate || peers.next().is_some() {
                    ambiguous = true;
                } else if let Some(peer) = candidate {
                    // Distinct cables can each be selected by ID. There is no
                    // safe automatic choice between different containers.
                    ambiguous |= paired.is_some_and(|id| id != container);
                    paired = Some(container);
                    capture = Some(peer);
                }
            }
            devices.outputs.push(Endpoint {
                key: render.key.clone(),
                name: render.name.clone(),
                is_cable: render.port.is_some(),
                capture: capture.map(|d| d.name.clone()),
                capture_key: capture.map(|d| d.key.clone()),
                primary: render.port == Some(Port::Primary),
            });
        }
        let mut cables = renders.iter().chain(captures).filter(|d| d.port.is_some());
        devices.cable_status = if ambiguous {
            CableStatus::Ambiguous
        } else if paired.is_some() {
            CableStatus::Ready
        } else if cables.clone().any(|d| d.disabled) {
            CableStatus::Disabled
        } else if cables.next().is_some() {
            CableStatus::Incomplete
        } else {
            CableStatus::Missing
        };
        devices
            .outputs
            .sort_by_cached_key(|d| (!d.is_cable, !d.primary, d.name.to_lowercase()));
        devices
    }
}
