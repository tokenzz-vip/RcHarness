//! Read-only check for Windows previews. The UI opens a fixed repository's
//! release page using the validated tag. No asset URLs are followed here.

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
        let installed = option_env!("RC_HARNESS_WINDOWS_VERSION")
            .filter(|s| !s.is_empty())
            .unwrap_or(env!("CARGO_PKG_VERSION"));
        releases::available(installed, |page| {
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

#[cfg(any(windows, test))]
mod releases {
    use serde::Deserialize;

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
