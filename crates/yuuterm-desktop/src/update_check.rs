use serde::Serialize;
use std::ffi::c_void;
use windows::{
    Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    },
    core::{HSTRING, PCWSTR, w},
};

const HOST: &str = "api.github.com";
// Not /releases/latest: it skips pre-releases, and every public release so far is one.
const PATH: &str = "/repos/welcometopwn/yuuterm/releases?per_page=10";
const MAX_BODY: usize = 512 * 1024;
const TIMEOUT_MS: i32 = 10_000;

#[derive(Serialize)]
pub struct UpdateStatus {
    current: String,
    latest: String,
    available: bool,
    installable: bool,
    notes: String,
    current_notes: String,
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn version(text: &str) -> Option<[u64; 3]> {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    let mut out = [0; 3];
    for slot in &mut out {
        *slot = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

fn release_status(current: &str, body: &[u8]) -> Result<UpdateStatus, String> {
    let json: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| "The update server sent an invalid answer")?;
    let releases = json
        .as_array()
        .ok_or("The update server sent an invalid answer")?;
    if releases.is_empty() {
        return Err("No public release exists yet".into());
    }
    let mut valid = releases
        .iter()
        .filter(|r| r["draft"].as_bool() != Some(true))
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            Some((version(tag)?, tag, r))
        });
    let (_, tag, latest) = valid
        .clone()
        .max_by_key(|r| r.0)
        .ok_or("The update server sent no valid version")?;
    let mut status = compare(current, tag)?;
    let notes = |r: &serde_json::Value| {
        r["body"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(24000)
            .collect()
    };
    status.notes = notes(latest);
    if let Some((_, _, r)) = valid.find(|(_, t, _)| t.trim_start_matches('v') == current) {
        status.current_notes = notes(r);
    }
    let name = super::installer_update::filename(&status.latest);
    let has = |file: &str| {
        latest["assets"]
            .as_array()
            .is_some_and(|a| a.iter().any(|f| f["name"].as_str() == Some(file)))
    };
    status.installable = status.available
        && tag == format!("v{}", status.latest)
        && has(&name)
        && has(&format!("{name}.sig"))
        && super::installer_update::installed();
    Ok(status)
}

fn fetch() -> Result<Vec<u8>, String> {
    request(HOST, PATH, MAX_BODY, || false)
}

pub(super) fn request(
    host: &str,
    path: &str,
    limit: usize,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<u8>, String> {
    let started = std::time::Instant::now();
    let fail = |step: &str| format!("Update check failed ({step})");
    unsafe {
        let session = Handle(WinHttpOpen(
            w!("YuuTerm update check"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(fail("start"));
        }
        WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS)
            .map_err(|_| fail("timeouts"))?;
        let connection = Handle(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0));
        if connection.0.is_null() {
            return Err(fail("connect"));
        }
        let request = Handle(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err(fail("request"));
        }
        let headers: Vec<u16> = "Accept: application/vnd.github+json"
            .encode_utf16()
            .collect();
        WinHttpSendRequest(request.0, Some(&headers), None, 0, 0, 0)
            .map_err(|_| "No connection to the update server")?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|_| "No answer from the update server")?;
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut size,
            std::ptr::null_mut(),
        )
        .map_err(|_| fail("status"))?;
        match status {
            200 => {}
            404 => return Err("No public release exists yet".into()),
            403 | 429 => return Err("The update server is rate limiting; try again later".into()),
            other => return Err(format!("The update server answered {other}")),
        }
        let mut body = Vec::new();
        loop {
            if cancelled() {
                return Err("Download cancelled".into());
            }
            if started.elapsed().as_secs() > 180 {
                return Err("Update request timed out".into());
            }
            let mut available = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut available).map_err(|_| fail("read"))?;
            if available == 0 {
                return Ok(body);
            }
            if body.len() + available as usize > limit {
                return Err("The update server answer is too large".into());
            }
            let start = body.len();
            body.resize(start + available as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                body[start..].as_mut_ptr().cast(),
                available,
                &mut read,
            )
            .map_err(|_| fail("read"))?;
            if read == 0 {
                return Err(fail("incomplete response"));
            }
            body.truncate(start + read as usize);
        }
    }
}

fn compare(current: &str, tag: &str) -> Result<UpdateStatus, String> {
    let latest = version(tag).ok_or("The update server sent no valid version")?;
    let running = version(current).ok_or("This build has no valid version")?;
    Ok(UpdateStatus {
        current: current.into(),
        latest: tag.trim_start_matches('v').into(),
        available: latest > running,
        installable: false,
        notes: String::new(),
        current_notes: String::new(),
    })
}

#[tauri::command]
pub async fn check_for_update(window: tauri::WebviewWindow) -> Result<UpdateStatus, String> {
    super::main_only(&window)?;
    tauri::async_runtime::spawn_blocking(|| release_status(env!("CARGO_PKG_VERSION"), &fetch()?))
        .await
        .map_err(|e| e.to_string())?
}

pub(super) fn is_upgrade(candidate: &str) -> bool {
    candidate.len() <= 32
        && candidate.bytes().all(|c| c.is_ascii_digit() || c == b'.')
        && compare(env!("CARGO_PKG_VERSION"), candidate).is_ok_and(|s| s.available)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tag_name(body: &[u8]) -> Result<String, String> {
        release_status("0.0.0", body).map(|s| format!("v{}", s.latest))
    }
    #[test]
    fn separates_installed_and_available_notes() {
        let s = release_status(
            "0.3.5",
            br#"[{"tag_name":"v0.3.6","body":"next"},{"tag_name":"v0.3.5","body":"running"}]"#,
        )
        .unwrap();
        assert_eq!(s.notes, "next");
        assert_eq!(s.current_notes, "running");
        assert!(!s.installable);
    }

    #[test]
    fn versions_compare_numerically_and_reject_noise() {
        assert!(compare("0.3.1", "v0.3.2").unwrap().available);
        assert!(compare("0.3.9", "v0.3.10").unwrap().available);
        assert!(!compare("0.3.1", "v0.3.1").unwrap().available);
        assert!(!compare("0.4.0", "v0.3.9").unwrap().available);
        assert_eq!(compare("0.3.1", "v0.3.2").unwrap().latest, "0.3.2");
        for bad in ["", "latest", "v1.2", "1.2.3.4", "v1.2.x", "1.2.3-rc1"] {
            assert!(version(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_newest_valid_release_wins_including_pre_releases() {
        assert_eq!(
            tag_name(
                br#"[{"tag_name":"v0.3.1","prerelease":true},{"tag_name":"v0.3.3","prerelease":true},{"tag_name":"v0.3.10","draft":true},{"tag_name":"nightly"}]"#
            )
            .unwrap(),
            "v0.3.3"
        );
        assert!(tag_name(b"[]").unwrap_err().contains("No public release"));
        assert!(tag_name(br#"[{"tag_name":"nightly"}]"#).is_err());
        assert!(tag_name(br#"{"tag_name":"v1.2.3"}"#).is_err());
        assert!(tag_name(b"<html>").is_err());
    }

    #[test]
    fn download_versions_cannot_supply_a_path_or_downgrade() {
        for v in [
            env!("CARGO_PKG_VERSION"),
            "0.0.0",
            "999.1.1/other",
            "v999.1.1",
            "999.1.1?x",
        ] {
            assert!(!is_upgrade(v));
        }
        assert!(is_upgrade("999.1.1"));
    }

    #[test]
    #[ignore]
    fn live_asset_redirect_and_cancellation() {
        let path = "/welcometopwn/yuuterm/releases/download/v0.3.6/SHA256SUMS.txt";
        let bytes = request("github.com", path, 4096, || false).unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains("YuuTerm-0.3.6-x64-setup.exe"));
        assert_eq!(
            request("github.com", path, 4096, || true).unwrap_err(),
            "Download cancelled"
        );
        assert!(
            request("github.com", path, 64, || false)
                .unwrap_err()
                .contains("too large")
        );
    }

    #[test]
    #[ignore]
    fn live_request_reaches_the_release_api() {
        let result = fetch().and_then(|body| tag_name(&body));
        eprintln!("live result: {result:?}");
        assert!(result.is_ok() || result.as_ref().unwrap_err().contains("No public release"));
    }
}
