//! Read-only check for Windows previews. The UI opens a fixed repository's
//! release page using the validated tag. No asset URLs are followed here.

use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub fn installed() -> &'static str {
    option_env!("RC_HARNESS_WINDOWS_VERSION")
        .filter(|s| !s.is_empty())
        .unwrap_or(env!("CARGO_PKG_VERSION"))
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct LocalTime {
    pub day: u32,
    pub minute: u16,
}

#[cfg(windows)]
pub fn local_now() -> LocalTime {
    let stamp = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    LocalTime {
        day: rcharness_core::statistics::ordinal(stamp.wYear, stamp.wMonth, stamp.wDay),
        minute: stamp.wHour * 60 + stamp.wMinute,
    }
}

#[cfg(not(windows))]
pub fn local_now() -> LocalTime {
    LocalTime { day: 0, minute: 0 }
}

// Separate from settings.json. Loading another machine's configuration must
// never opt this installation into background requests.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    pub automatic: bool,
    pub last: Option<LocalTime>,
    pub failed: bool,
    pub available: Option<String>,
}

pub fn preferences_path(settings: &Path) -> PathBuf {
    settings.with_extension("updates.json")
}

impl Preferences {
    pub fn due(&self, today: u32) -> bool {
        self.automatic && today > 0 && self.last.is_none_or(|last| last.day < today)
    }

    pub fn load(settings: &Path) -> Self {
        let Ok(file) = fs::File::open(preferences_path(settings)) else {
            return Self::default();
        };
        let Ok(mut prefs) = serde_json::from_reader::<_, Self>(file.take(4096)) else {
            return Self::default();
        };
        if let Some(stamp) = prefs.last
            && (stamp.day == 0
                || stamp.day > rcharness_core::statistics::ordinal(9999, 12, 31)
                || stamp.minute >= 1440)
        {
            return Self::default();
        }
        prefs.available = prefs.available.filter(|tag| release_url(tag).is_some());
        prefs
    }

    pub fn save(&self, settings: &Path) -> io::Result<()> {
        let path = preferences_path(settings);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let data = serde_json::to_vec(self)?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp)?;
        let result = file.write_all(&data).and_then(|_| file.sync_all());
        drop(file);
        let result = result.and_then(|_| fs::rename(&tmp, path));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

/// A cached result is local input and may be stale after installing a build.
/// Never open a URL read from a file or from a release's asset metadata.
pub fn release_url(tag: &str) -> Option<String> {
    (version(tag, false)? > version(installed(), true)?)
        .then(|| format!("https://github.com/tokenzz-vip/RcHarness/releases/tag/{tag}"))
}

#[cfg(windows)]
pub fn check() -> Result<Option<String>, String> {
    use windows::{
        Foundation::Uri,
        Web::Http::HttpClient,
        Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        core::{HSTRING, h},
    };

    fn fetch(client: &HttpClient, page: usize) -> windows::core::Result<String> {
        let url = format!(
            "https://api.github.com/repos/tokenzz-vip/RcHarness/releases?per_page=100&page={page}"
        );
        let uri = Uri::CreateUri(&HSTRING::from(url))?;
        let response = client.GetAsync(&uri)?.join()?.EnsureSuccessStatusCode()?;
        Ok(response
            .Content()?
            .ReadAsStringAsync()?
            .join()?
            .to_string_lossy())
    }

    fn client() -> windows::core::Result<HttpClient> {
        let client = HttpClient::new()?;
        let headers = client.DefaultRequestHeaders()?;
        headers.Append(h!("User-Agent"), h!("RcHarness-Windows"))?;
        headers.Append(h!("Accept"), h!("application/vnd.github+json"))?;
        Ok(client)
    }

    // The caller runs the synchronous check on its own background thread.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|e| e.to_string())?;
    let result = client().map_err(|e| e.to_string()).and_then(|client| {
        releases::available(installed(), |page| {
            fetch(&client, page).map_err(|e| format!("无法访问 GitHub 发布列表（{e}）"))
        })
    });
    unsafe { RoUninitialize() };
    result
}

#[cfg(not(windows))]
pub fn check() -> Result<Option<String>, String> {
    Err("请在 Windows 客户端中检查预览版更新".into())
}

// Compare numbers instead of tag strings so preview.10 follows preview.9.
type Version = (u32, u32, u32, u32);

fn version(value: &str, local: bool) -> Option<Version> {
    let value = match value.strip_prefix("windows-v") {
        Some(value) => value,
        None if local => value,
        _ => return None,
    };
    let (base, preview) = match value.split_once("-preview.") {
        Some((base, n)) if !n.starts_with('0') => (base, n),
        None if local => (value, "0"),
        _ => return None,
    };
    let number = |n: &str| {
        if n.bytes().all(|b| b.is_ascii_digit()) {
            n.parse::<u32>().ok()
        } else {
            None
        }
    };
    let mut parts = base.split('.');
    let result = (
        number(parts.next()?)?,
        number(parts.next()?)?,
        number(parts.next()?)?,
        number(preview)?,
    );
    parts.next().is_none().then_some(result)
}

#[cfg(any(windows, test))]
mod releases {
    use super::{Deserialize, version};

    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        draft: bool,
        assets: Vec<Asset>,
    }

    #[derive(Deserialize)]
    struct Asset {
        name: String,
        state: String,
        size: u64,
    }

    pub(super) fn available(
        installed: &str,
        mut fetch: impl FnMut(usize) -> Result<String, String>,
    ) -> Result<Option<String>, String> {
        let mut newest = version(installed, true).ok_or("无法识别当前 Windows 版本")?;
        let mut tag = None;
        let mut page = 1;
        loop {
            let releases: Vec<Release> = serde_json::from_str(&fetch(page)?)
                .map_err(|e| format!("GitHub 发布列表格式错误（{e}）"))?;
            let last = releases.len() < 100;
            for release in releases {
                if !release.draft
                    && let Some(candidate) = version(&release.tag_name, false)
                    && candidate > newest
                    && release.assets.iter().any(|asset| {
                        asset.name == "RcHarness-windows-x86_64.zip"
                            && asset.state == "uploaded"
                            && asset.size > 0
                    })
                {
                    newest = candidate;
                    tag = Some(release.tag_name);
                }
            }
            if last {
                return Ok(tag);
            }
            page += 1;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::{Value, json};

        fn release(tag: &str) -> Value {
            json!({
                "draft": false, "tag_name": tag,
                "assets": [{"name":"RcHarness-windows-x86_64.zip", "state":"uploaded", "size":4096}]
            })
        }

        #[test]
        fn ignores_drafts_other_platforms_malformed_tags_and_unfinished_assets() {
            let mut draft = release("windows-v5.0.0-preview.1");
            draft["draft"] = json!(true);
            let mut mac = release("windows-v6.0.0-preview.2");
            mac["assets"][0]["name"] = json!("RcHarness.dmg");
            let mut partial = release("windows-v7.0.0-preview.3");
            partial["assets"][0]["state"] = json!("starter");
            let list = json!([
                release("v9.0.0"),
                release("windows-v9.0.0-preview.3/other"),
                release("windows-v2.0.0-preview.0"),
                draft,
                mac,
                partial
            ]);
            assert_eq!(available("0.1.0", |_| Ok(list.to_string())).unwrap(), None);
        }

        #[test]
        fn compares_numeric_components_and_treats_source_builds_as_preview_zero() {
            let list = json!([
                release("windows-v0.1.0-preview.10"),
                release("windows-v0.1.0-preview.9"),
                release("windows-v0.0.9-preview.90")
            ]);
            let query = |v| available(v, |_| Ok(list.to_string())).unwrap();
            let latest = "windows-v0.1.0-preview.10";
            assert_eq!(query("0.1.0").as_deref(), Some(latest));
            assert_eq!(query("windows-v0.1.0-preview.9").as_deref(), Some(latest));
            assert_eq!(query(latest), None);
            assert_eq!(query("0.2.0"), None);
        }

        #[test]
        fn checks_later_pages_and_propagates_failure() {
            let newest = "windows-v1.0.0-preview.1";
            let result = available("0.1.0", |page| match page {
                1 => Ok(json!(vec![release("v2.0.0"); 100]).to_string()),
                2 => Ok(json!([release(newest)]).to_string()),
                _ => panic!("unexpected page"),
            });
            assert_eq!(result.unwrap().as_deref(), Some(newest));
            assert!(available("0.1.0", |_| Ok("{}".to_owned())).is_err());
            assert_eq!(
                available("0.1.0", |_| Err("offline".to_owned())),
                Err("offline".to_owned())
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduler_checks_only_after_opt_in_and_once_per_calendar_day() {
        let mut prefs = Preferences::default();
        assert!(!prefs.due(10));
        prefs.automatic = true;
        assert!(!prefs.due(0));
        assert!(prefs.due(10));
        prefs.last = Some(LocalTime {
            day: 10,
            minute: 1439,
        });
        assert!(!prefs.due(10));
        prefs.failed = true;
        assert!(!prefs.due(10));
        assert!(!prefs.due(9));
        assert!(prefs.due(11));
        prefs.automatic = false;
        assert!(!prefs.due(11));
    }

    #[test]
    fn sidecar_round_trips_without_modifying_backups_and_fails_closed() {
        let directory =
            std::env::temp_dir().join(format!("rch-updates-test-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("settings.json");
        fs::write(&path, r#"{"automatic":true}"#).unwrap();
        assert_eq!(Preferences::load(&path), Preferences::default());
        let mut prefs = Preferences {
            automatic: true,
            last: Some(LocalTime {
                day: 8,
                minute: 590,
            }),
            ..Default::default()
        };
        prefs.save(&path).unwrap();
        assert_eq!(Preferences::load(&path), prefs);
        prefs.available = Some("windows-v999.9.9-preview.9?other=1".into());
        prefs.save(&path).unwrap();
        assert_eq!(Preferences::load(&path).available, None);
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"automatic":true}"#);
        prefs.last = Some(LocalTime {
            day: 8,
            minute: 1440,
        });
        prefs.save(&path).unwrap();
        assert_eq!(Preferences::load(&path), Preferences::default());
        fs::write(
            preferences_path(&path),
            r#"{"automatic":true,"failed":"yes"}"#,
        )
        .unwrap();
        assert_eq!(Preferences::load(&path), Preferences::default());
        fs::remove_file(preferences_path(&path)).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn cached_tags_cannot_redirect_or_resurface_an_installed_version() {
        assert!(release_url(installed()).is_none());
        for invalid in [
            "https://example.org",
            "windows-v999.0.0-preview.1/other",
            "windows-v999.0.0-preview.1#fragment",
            "windows-v999.0.0-preview.1?query",
            "v999.0.0",
        ] {
            assert!(release_url(invalid).is_none());
        }
    }
}
