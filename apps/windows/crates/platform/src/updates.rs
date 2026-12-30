//! Read-only check for Windows releases. The UI opens a fixed repository's
//! release page using the validated tag. No asset URLs are followed here.

#[cfg(not(windows))]
use rcharness_core::language::tr;
#[cfg(windows)]
use rcharness_core::tr_format;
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
    // Older versions always checked previews. That was not a user opt-in.
    #[serde(default)]
    pub include_prereleases: bool,
    pub last: Option<LocalTime>,
    pub failed: bool,
    pub available: Option<String>,
}

pub fn preferences_path(settings: &Path) -> PathBuf {
    settings.with_extension("updates.json")
}

impl Preferences {
    pub fn set_include_prereleases(&mut self, enabled: bool) {
        self.include_prereleases = enabled;
        if let Some(tag) = &self.available
            && release_url(tag, enabled).is_none()
        {
            self.available = None;
        }
    }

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
        prefs.set_include_prereleases(prefs.include_prereleases);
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
pub fn release_url(tag: &str, include_prereleases: bool) -> Option<String> {
    let candidate = version(tag, false)?;
    ((include_prereleases || candidate.3 == Stage::Stable)
        && candidate > version(installed(), true)?)
    .then(|| format!("https://github.com/tokenzz-vip/RcHarness/releases/tag/{tag}"))
}

// Keep both choices until the UI handles the response. The checkbox remains
// interactive while a manual or background request is in flight.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Candidates {
    stable: Option<String>,
    latest: Option<String>,
}

impl Candidates {
    pub fn select(self, include_prereleases: bool) -> Option<String> {
        if include_prereleases {
            self.latest
        } else {
            self.stable
        }
    }
}

#[cfg(windows)]
pub fn check() -> Result<Candidates, String> {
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
            fetch(&client, page).map_err(|e| {
                tr_format!(
                    "无法访问 GitHub 发布列表（{e}）",
                    "Could not access GitHub releases ({e})"
                )
            })
        })
    });
    unsafe { RoUninitialize() };
    result
}

#[cfg(not(windows))]
pub fn check() -> Result<Candidates, String> {
    Err(tr(
        "请在 Windows 客户端中检查更新",
        "Check for updates on Windows",
    )
    .into())
}

// A stable release follows every preview with the same numeric version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Preview(u32),
    Stable,
}

type Version = (u32, u32, u32, Stage);

fn version(value: &str, local: bool) -> Option<Version> {
    let (value, source_build) = match value.strip_prefix("windows-v") {
        Some(value) => (value, false),
        None if local => (value, true),
        _ => return None,
    };
    let number = |n: &str| {
        if n.bytes().all(|b| b.is_ascii_digit()) {
            n.parse::<u32>().ok()
        } else {
            None
        }
    };
    let (base, stage) = match value.split_once("-preview.") {
        Some((base, n)) if !n.starts_with('0') => (base, Stage::Preview(number(n)?)),
        None if source_build => (value, Stage::Preview(0)),
        None => (value, Stage::Stable),
        _ => return None,
    };
    let mut parts = base.split('.');
    let result = (
        number(parts.next()?)?,
        number(parts.next()?)?,
        number(parts.next()?)?,
        stage,
    );
    parts.next().is_none().then_some(result)
}

#[cfg(any(windows, test))]
mod releases {
    use super::{Candidates, Deserialize, Stage, version};
    use rcharness_core::{language::tr, tr_format};

    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        draft: bool,
        prerelease: bool,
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
    ) -> Result<Candidates, String> {
        let current = version(installed, true).ok_or(tr(
            "无法识别当前 Windows 版本",
            "Unrecognized Windows app version",
        ))?;
        let mut newest = current;
        let mut stable = current;
        let mut candidates = Candidates::default();
        let mut page = 1;
        loop {
            let releases: Vec<Release> = serde_json::from_str(&fetch(page)?).map_err(|e| {
                tr_format!(
                    "GitHub 发布列表格式错误（{e}）",
                    "Invalid GitHub release data ({e})"
                )
            })?;
            let last = releases.len() < 100;
            for release in releases {
                if !release.draft
                    && let Some(candidate) = version(&release.tag_name, false)
                    && candidate > current
                    && release.prerelease == matches!(candidate.3, Stage::Preview(_))
                    && release.assets.iter().any(|asset| {
                        asset.name == "RcHarness-windows-x86_64.zip"
                            && asset.state == "uploaded"
                            && asset.size > 0
                    })
                {
                    if !release.prerelease && candidate > stable {
                        stable = candidate;
                        candidates.stable = Some(release.tag_name.clone());
                    }
                    if candidate > newest {
                        newest = candidate;
                        candidates.latest = Some(release.tag_name);
                    }
                }
            }
            if last {
                return Ok(candidates);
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
                "draft": false, "tag_name": tag, "prerelease": tag.contains("-preview."),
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
            assert_eq!(
                available("0.1.0", |_| Ok(list.to_string())).unwrap(),
                Candidates::default()
            );
        }

        #[test]
        fn only_opted_in_checks_select_a_newer_preview() {
            let list = json!([
                release("windows-v1.1.0-preview.9"),
                release("windows-v1.0.0"),
                release("windows-v1.0.0-preview.15")
            ]);
            let query = |installed, enabled| {
                available(installed, |_| Ok(list.to_string()))
                    .unwrap()
                    .select(enabled)
            };
            assert_eq!(
                query("windows-v1.0.0-preview.15", false).as_deref(),
                Some("windows-v1.0.0")
            );
            assert_eq!(query("windows-v1.0.0", false), None);
            assert_eq!(
                query("windows-v1.0.0", true).as_deref(),
                Some("windows-v1.1.0-preview.9")
            );
            assert_eq!(query("windows-v1.1.0-preview.8", false), None);
            let stable = json!([
                release("windows-v1.1.0-preview.10"),
                release("windows-v1.1.0")
            ]);
            assert_eq!(
                available("windows-v1.1.0-preview.9", |_| Ok(stable.to_string()))
                    .unwrap()
                    .select(true)
                    .as_deref(),
                Some("windows-v1.1.0")
            );
        }

        #[test]
        fn turning_off_previews_while_checking_keeps_only_stable_results() {
            let mut prefs = super::super::Preferences::default();
            prefs.set_include_prereleases(true);
            let result = available("windows-v1.0.0", |page| match page {
                1 => Ok(json!(vec![release("windows-v2.0.0-preview.2"); 100]).to_string()),
                2 => {
                    prefs.set_include_prereleases(false);
                    Ok(json!([release("windows-v1.1.0")]).to_string())
                }
                _ => panic!("unexpected page"),
            })
            .unwrap();
            assert_eq!(
                result.select(prefs.include_prereleases).as_deref(),
                Some("windows-v1.1.0")
            );
            let previews = json!([release("windows-v2.0.0-preview.2")]);
            assert_eq!(
                available("windows-v1.0.0", |_| Ok(previews.to_string()))
                    .unwrap()
                    .select(prefs.include_prereleases),
                None
            );
        }

        #[test]
        fn conflicting_github_flags_never_bypass_the_channel_filter() {
            let mut preview = release("windows-v4.0.0-preview.1");
            preview["prerelease"] = json!(false);
            let mut stable = release("windows-v3.0.0");
            stable["prerelease"] = json!(true);
            let list = json!([preview, stable]);
            assert_eq!(
                available("0.1.0", |_| Ok(list.to_string())).unwrap(),
                Candidates::default()
            );
        }

        #[test]
        fn compares_numeric_components_and_treats_source_builds_as_preview_zero() {
            let list = json!([
                release("windows-v0.1.0-preview.10"),
                release("windows-v0.1.0-preview.9"),
                release("windows-v0.0.9-preview.90")
            ]);
            let query = |v| available(v, |_| Ok(list.to_string())).unwrap().select(true);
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
            assert_eq!(result.unwrap().select(true).as_deref(), Some(newest));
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
    fn legacy_preferences_preserve_auto_checks_and_ignore_unrequested_previews() {
        let path =
            std::env::temp_dir().join(format!("rch-legacy-update-{}.json", std::process::id()));
        let sidecar = preferences_path(&path);
        let preview = "windows-v999.0.0-preview.1";
        fs::write(
            &sidecar,
            serde_json::json!({
                "automatic": true, "last": {"day": 18, "minute": 25},
                "failed": false, "available": preview
            })
            .to_string(),
        )
        .unwrap();
        let mut prefs = Preferences::load(&path);
        assert!(!prefs.include_prereleases);
        assert!(prefs.automatic);
        assert!(prefs.available.is_none());
        assert_eq!(
            prefs.last,
            Some(LocalTime {
                day: 18,
                minute: 25
            })
        );
        prefs.set_include_prereleases(true);
        assert!(!prefs.due(18));
        prefs.available = Some(preview.into());
        prefs.save(&path).unwrap();
        let mut reopened = Preferences::load(&path);
        assert_eq!(reopened, prefs);
        reopened.set_include_prereleases(false);
        assert!(reopened.automatic);
        assert_eq!(reopened.last, prefs.last);
        assert!(reopened.available.is_none());
        reopened.save(&path).unwrap();
        assert_eq!(Preferences::load(&path), reopened);
        fs::remove_file(sidecar).unwrap();
    }

    #[test]
    fn including_previews_does_not_schedule_checks_or_remove_stable_results() {
        let mut prefs = Preferences::default();
        assert!(!prefs.include_prereleases);
        prefs.set_include_prereleases(true);
        assert!(!prefs.automatic && !prefs.due(1) && prefs.last.is_none());
        let tag = "windows-v999.0.0";
        prefs.available = Some(tag.into());
        prefs.set_include_prereleases(false);
        assert_eq!(prefs.available.as_deref(), Some(tag));
        assert!(release_url("windows-v999.0.0-preview.1", false).is_none());
        assert!(release_url("windows-v999.0.0-preview.1", true).is_some());
    }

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
        assert!(release_url(installed(), true).is_none());
        for invalid in [
            "https://example.org",
            "windows-v999.0.0-preview.1/other",
            "windows-v999.0.0-preview.1#fragment",
            "windows-v999.0.0-preview.1?query",
            "v999.0.0",
        ] {
            assert!(release_url(invalid, true).is_none());
        }
    }
}
