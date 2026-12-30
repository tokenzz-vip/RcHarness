//! Launch targets are local, explicit choices. Imported profiles never supply
//! paths or arguments and cannot cause a search of the current directory.
use rcharness_core::{language::tr, tr_format};
use std::path::{Path, PathBuf};

#[cfg(windows)]
mod local {
    use super::*;
    use windows::{
        Win32::System::Registry::*,
        core::{HSTRING, w},
    };
    pub(super) fn selected(exe: &str) -> Option<PathBuf> {
        if !rcharness_core::model::valid_exe(exe) {
            return None;
        }
        let mut buffer = vec![0u16; 32768];
        let mut len = (buffer.len() * 2) as u32;
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!("Software\\Tokenzz\\RcHarness\\Programs"),
                &HSTRING::from(exe),
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut len),
            )
            .ok()
            .ok()?;
        }
        let end = buffer.iter().position(|v| *v == 0)?;
        Some(PathBuf::from(String::from_utf16(&buffer[..end]).ok()?))
    }

    pub(super) fn set(exe: &str, path: Option<&Path>) -> Result<(), String> {
        let key = w!("Software\\Tokenzz\\RcHarness\\Programs");
        let name = HSTRING::from(exe);
        let status = if let Some(path) = path {
            let path = path
                .to_str()
                .ok_or(tr("无法保存程序路径", "Could not save app path"))?;
            let bytes = path.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key,
                    &name,
                    REG_SZ.0,
                    Some(bytes.as_ptr().cast()),
                    (bytes.len() * 2) as u32,
                )
            }
        } else {
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, &name) }
        };
        status.ok().map_err(|e| e.to_string())
    }
}

#[cfg(not(windows))]
mod local {
    use super::*;
    pub(super) fn selected(_: &str) -> Option<PathBuf> {
        None
    }
    pub(super) fn set(_: &str, _: Option<&Path>) -> Result<(), String> {
        Err(tr("请选择 Windows 本机程序", "Choose a local Windows app").into())
    }
}

fn matches(exe: &str, path: &Path) -> bool {
    rcharness_core::model::valid_exe(exe)
        && path.is_absolute()
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case(exe))
}

pub fn selected(exe: &str) -> Option<PathBuf> {
    local::selected(exe).filter(|p| matches(exe, p))
}

pub fn set(exe: &str, path: Option<&Path>) -> Result<(), String> {
    if !rcharness_core::model::valid_exe(exe)
        || path.is_some_and(|p| !matches(exe, p) || !p.is_file())
    {
        return Err(tr_format!(
            "请选择本机安装的 {exe}",
            "Choose the installed copy of {exe}"
        ));
    }
    local::set(exe, path)
}

#[cfg(windows)]
pub fn launch(exe: &str) -> Result<(), String> {
    let path = selected(exe).filter(|p| p.is_file()).ok_or_else(|| {
        tr_format!(
            "{exe} 未运行，请在应用绑定中选择启动文件",
            "{exe} is not running. Choose a launch file in Apps."
        )
    })?;
    std::process::Command::new(path)
        .spawn()
        .map(drop)
        .map_err(|e| tr_format!("无法打开 {exe} · {e}", "Could not open {exe} · {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_uses_a_relative_path_or_substitutes_another_executable() {
        let path = std::env::temp_dir().join("Editor.exe");
        assert!(matches("editor.exe", &path));
        assert!(!matches("app.exe", &path));
        assert!(!matches("Editor.exe", Path::new("Editor.exe")));
        assert!(!matches("Editor.cmd", &path.with_extension("cmd")));
    }
}
