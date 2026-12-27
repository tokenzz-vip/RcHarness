//! Optional POST to the repository's feedback Worker. A backup or runtime
//! environment variable cannot change the destination chosen at build time.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmissionError {
    RateLimited,
    Unconfirmed,
}

#[cfg(any(windows, test))]
fn host(url: &str) -> Option<&str> {
    let domain = url
        .strip_prefix("https://")?
        .strip_suffix("/api/feedback")?;
    let valid = domain.len() <= 253
        && domain.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        });
    valid.then_some(domain)
}

/// Display this destination in the preview before enabling direct publication.
pub fn service_host() -> Option<&'static str> {
    #[cfg(windows)]
    return option_env!("RC_HARNESS_FEEDBACK_URL").and_then(host);
    #[cfg(not(windows))]
    None
}

#[cfg(any(windows, test))]
fn issue_number(status: u32, response: &[u8]) -> Result<u64, SubmissionError> {
    #[derive(serde::Deserialize)]
    struct CreatedIssue {
        number: u64,
    }
    match status {
        429 => Err(SubmissionError::RateLimited),
        // Ignore html_url. The client constructs the link in its own repository.
        201 => serde_json::from_slice::<CreatedIssue>(response)
            .ok()
            .map(|issue| issue.number)
            .filter(|number| (1..=9_007_199_254_740_991).contains(number))
            .ok_or(SubmissionError::Unconfirmed),
        _ => Err(SubmissionError::Unconfirmed),
    }
}

#[cfg(any(windows, test))]
fn request_body(title: &str, body: &str) -> Result<Vec<u8>, SubmissionError> {
    if title.trim().is_empty() || title.len() > 240 || body.trim().is_empty() || body.len() > 12_000
    {
        return Err(SubmissionError::Unconfirmed);
    }
    serde_json::to_vec(&serde_json::json!({ "title": title, "body": body }))
        .map_err(|_| SubmissionError::Unconfirmed)
}

/// Blocking, one attempt only. A failed response may still have created an issue.
pub fn submit(title: &str, body: &str) -> Result<u64, SubmissionError> {
    #[cfg(windows)]
    {
        let host = service_host().ok_or(SubmissionError::Unconfirmed)?;
        let payload = request_body(title, body)?;
        let (status, result) =
            http::post(host, &payload).map_err(|_| SubmissionError::Unconfirmed)?;
        issue_number(status, &result)
    }
    #[cfg(not(windows))]
    {
        let _ = (title, body);
        Err(SubmissionError::Unconfirmed)
    }
}

#[cfg(windows)]
mod http {
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
    };
    use windows::{
        Win32::Networking::WinHttp::*,
        core::{Error, HSTRING, PCWSTR, Result, w},
    };

    struct Handle(*mut c_void);

    impl Handle {
        fn new(handle: *mut c_void) -> Result<Self> {
            if handle.is_null() {
                Err(Error::from_thread())
            } else {
                Ok(Self(handle))
            }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }

    pub(super) fn post(host: &str, payload: &[u8]) -> Result<(u32, Vec<u8>)> {
        let headers: Vec<u16> = "Content-Type: application/json\r\nAccept: application/json\r\n"
            .encode_utf16()
            .collect();
        let disabled =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        // Synchronous handles drop in reverse order. The header and payload
        // buffers remain valid through WinHttpReceiveResponse.
        unsafe {
            let session = Handle::new(WinHttpOpen(
                w!("RcHarness-Windows"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ))?;
            WinHttpSetTimeouts(session.0, 5_000, 5_000, 20_000, 20_000)?;
            let connection = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
            let request = Handle::new(WinHttpOpenRequest(
                connection.0,
                w!("POST"),
                w!("/api/feedback"),
                PCWSTR::null(),
                PCWSTR::null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            // Never forward the report or credentials to a redirected origin.
            WinHttpSetOption(
                Some(request.0),
                WINHTTP_OPTION_DISABLE_FEATURE,
                Some(&disabled.to_ne_bytes()),
            )?;
            WinHttpSendRequest(
                request.0,
                Some(&headers),
                Some(payload.as_ptr().cast()),
                payload.len() as u32,
                payload.len() as u32,
                0,
            )?;
            WinHttpReceiveResponse(request.0, null_mut())?;
            let mut status = 0u32;
            let mut size = size_of::<u32>() as u32;
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_FLAG_NUMBER | WINHTTP_QUERY_STATUS_CODE,
                PCWSTR::null(),
                Some((&raw mut status).cast()),
                &mut size,
                null_mut(),
            )?;
            if status != 201 {
                return Ok((status, Vec::new()));
            }
            let mut data = [0u8; 4096];
            let mut offset = 0;
            while offset < data.len() {
                let mut read = 0u32;
                let remaining = &mut data[offset..];
                WinHttpReadData(
                    request.0,
                    remaining.as_mut_ptr().cast(),
                    remaining.len() as u32,
                    &mut read,
                )?;
                if read == 0 {
                    return Ok((status, data[..offset].to_vec()));
                }
                offset += read as usize;
            }
            // The Worker returns only a number and a short URL.
            Ok((status, Vec::new()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn restricts_destinations_to_the_https_worker_path() {
        assert_eq!(
            host("https://rc-test.example.org/api/feedback"),
            Some("rc-test.example.org")
        );
        for url in [
            "http://example.org/api/feedback",
            "https:///api/feedback",
            "https://user@example.org/api/feedback",
            "https://example.org:443/api/feedback",
            "https://example.org/api/feedback?query",
            "https://example.org/api/feedback#fragment",
            "https://example.org./api/feedback",
            "https://example.org/other",
            "https://example.org\\evil.org/api/feedback",
        ] {
            assert_eq!(host(url), None, "{url}");
        }
    }

    #[test]
    fn encodes_only_the_preview_fields_and_applies_worker_byte_limits() {
        let title = "题".repeat(80);
        let body = "文".repeat(4000);
        let data = request_body(&title, &body).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&data).unwrap(),
            json!({ "title": title, "body": body })
        );
        assert!(request_body(&"题".repeat(81), &body).is_err());
        assert!(request_body(&title, &"文".repeat(4001)).is_err());
        assert!(request_body(" ", &body).is_err());
        assert!(request_body(&title, "\n").is_err());
    }

    #[test]
    fn accepts_only_created_issues_and_never_trusts_a_returned_url() {
        use SubmissionError::*;
        let valid = br#"{"number":42,"html_url":"https://example.org"}"#;
        assert_eq!(issue_number(201, valid), Ok(42));
        assert_eq!(issue_number(429, valid), Err(RateLimited));
        for status in [200, 302, 403, 502] {
            assert_eq!(issue_number(status, valid), Err(Unconfirmed));
        }
        for invalid in [
            "",
            "{}",
            r#"{"number":0}"#,
            r#"{"number":-1}"#,
            r#"{"number":"1"}"#,
            r#"{"number":9007199254740992}"#,
        ] {
            assert_eq!(issue_number(201, invalid.as_bytes()), Err(Unconfirmed));
        }
    }
}
