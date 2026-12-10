//! Optional check for a newer release on GitHub, once at startup (off by default).
//! It sends nothing but the request itself: no ids, no settings.

use crate::state::Shared;
use crate::system::wide;
use std::sync::Arc;
use windows_sys::Win32::Networking::WinHttp::*;

const HOST: &str = "api.github.com";
const PATH: &str = "/repos/Rezondes/OpenCrosshair/releases/latest";

/// A release newer than the running exe.
pub struct Release {
    pub version: String,
    pub url: String,
}

/// Looks for a newer release in the background; the settings window shows it.
pub fn check(shared: Arc<Shared>) {
    std::thread::spawn(move || {
        let Some(json) = get(HOST, PATH) else { return };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&json) else { return };
        let (Some(tag), Some(url)) = (v["tag_name"].as_str(), v["html_url"].as_str()) else { return };
        if newer(tag, env!("CARGO_PKG_VERSION")) {
            let _ = shared.update.set(Release { version: tag.trim_start_matches('v').to_string(), url: url.to_string() });
            if let Some(ctx) = shared.egui.get() {
                ctx.request_repaint();
            }
        }
    });
}

/// Whether release tag `tag` (`v1.2.3`) is a higher version than `current` (`1.2.0`).
fn newer(tag: &str, current: &str) -> bool {
    let parse = |s: &str| s.trim_start_matches('v').split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    parse(tag) > parse(current)
}

/// HTTPS GET with WinHTTP (system proxy settings, 5 s timeouts); the body, at most 1 MB.
fn get(host: &str, path: &str) -> Option<Vec<u8>> {
    unsafe {
        let session = WinHttpOpen(wide("OpenCrosshair").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0);
        if session.is_null() {
            return None;
        }
        WinHttpSetTimeouts(session, 5000, 5000, 5000, 5000);
        let connect = WinHttpConnect(session, wide(host).as_ptr(), INTERNET_DEFAULT_HTTPS_PORT as u16, 0);
        let request = if connect.is_null() {
            std::ptr::null_mut()
        } else {
            WinHttpOpenRequest(connect, wide("GET").as_ptr(), wide(path).as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE)
        };
        let mut body = Vec::new();
        let ok = !request.is_null() && WinHttpSendRequest(request, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) != 0 && WinHttpReceiveResponse(request, std::ptr::null_mut()) != 0;
        if ok {
            let mut buf = [0u8; 8192];
            let mut read = 0;
            while body.len() < 1 << 20 && WinHttpReadData(request, buf.as_mut_ptr() as _, buf.len() as u32, &mut read) != 0 && read > 0 {
                body.extend_from_slice(&buf[..read as usize]);
            }
        }
        for h in [request, connect, session] {
            if !h.is_null() {
                WinHttpCloseHandle(h);
            }
        }
        ok.then_some(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_version_counts() {
        assert!(newer("v0.2.0", "0.1.0"));
        assert!(newer("v0.1.10", "0.1.9"), "numeric, not text order");
        assert!(newer("1.0", "0.9.9"));
        assert!(!newer("v0.1.0", "0.1.0"));
        assert!(!newer("v0.0.9", "0.1.0"));
    }

    #[test]
    #[ignore = "talks to GitHub"]
    fn github_answers() {
        let body = get(HOST, PATH).expect("a response");
        let v: serde_json::Value = serde_json::from_slice(&body).expect("JSON");
        println!("{}", &v.to_string()[..v.to_string().len().min(200)]);
        assert!(v["tag_name"].is_string() || v["message"].is_string());
    }
}
