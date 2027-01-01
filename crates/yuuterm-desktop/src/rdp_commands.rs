#[cfg(feature = "rdp-probe")]
use super::rdp_probe;
use super::{
    Backend, lock, main_only, persist_credential_id, rdp, rdp_cert, rdp_probe_enabled, ssh_gateways,
};
use std::sync::Mutex;
use tauri::Manager;
use tauri::{State, WebviewWindow};
use yuuterm_core::Profile;

#[tauri::command]
pub(super) async fn rdp_probe_surface(
    window: WebviewWindow,
    action: String,
    bounds: Option<[i32; 4]>,
    id: Option<u64>,
) -> Result<serde_json::Value, String> {
    main_only(&window)?;
    if !rdp_probe_enabled() {
        return Err("RDP composition probe is not enabled".into());
    }
    #[cfg(feature = "rdp-probe")]
    {
        if action.len() > 16 {
            return Err("Invalid probe action".into());
        }
        let action: rdp_probe::Action = serde_json::from_value(serde_json::Value::String(action))
            .map_err(|_| "Invalid probe action")?;
        let parent = window.hwnd().map_err(|e| e.to_string())?.0 as usize;
        let bounds = bounds.map(|[x, y, width, height]| rdp_probe::Bounds {
            x,
            y,
            width,
            height,
        });
        let (sender, receiver) = tokio::sync::oneshot::channel();
        window
            .run_on_main_thread(move || {
                let result = rdp_probe::perform(parent, action, bounds, id)
                    .and_then(|value| serde_json::to_value(value).map_err(|e| e.to_string()));
                let _ = sender.send(result);
            })
            .map_err(|e| e.to_string())?;
        receiver
            .await
            .map_err(|_| "Probe UI dispatcher closed".to_owned())?
    }
    #[cfg(not(feature = "rdp-probe"))]
    {
        let _ = (action, bounds, id);
        Err("RDP composition probe is not part of this build".into())
    }
}

/// Opens a native RDP control for a saved bookmark. Only the bookmark ID crosses
/// IPC; host, port, user and channel settings come from the stored profile.
#[tauri::command]
pub(super) async fn rdp_open(
    window: WebviewWindow,
    state: State<'_, Backend>,
    profile_id: u64,
) -> Result<u64, String> {
    main_only(&window)?;
    let profile = lock(&state.config)?
        .prefs
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .cloned()
        .ok_or("Session no longer exists")?;
    if profile.protocol != yuuterm_core::Protocol::Rdp {
        return Err("Not an RDP bookmark".into());
    }
    crate::wireguard::require(&profile)?;
    let forward = ssh_gateways::prepare(&window, &state, &profile).await?;
    let parent = window.hwnd().map_err(|e| e.to_string())?.0 as usize;
    let (sender, receiver) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            let _ = sender.send(rdp::open_via(parent, profile, forward));
        })
        .map_err(|e| e.to_string())?;
    receiver
        .await
        .map_err(|_| "RDP UI dispatcher closed".to_owned())?
}

/// Whether an RDP bookmark's host accepts TCP on the SSH port (OpenSSH for the
/// remote-tools panel). Only the bookmark ID crosses IPC; runs on a worker.
#[tauri::command]
pub(super) async fn rdp_ssh_available(
    window: WebviewWindow,
    state: State<'_, Backend>,
    profile_id: u64,
) -> Result<Option<bool>, String> {
    main_only(&window)?;
    let host = lock(&state.config)?
        .prefs
        .profiles
        .iter()
        .find(|p| p.id == profile_id && p.protocol == yuuterm_core::Protocol::Rdp)
        .map(direct_probe_endpoint)
        .ok_or("RDP session no longer exists")?;
    let Some((host, port)) = host else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        use std::net::ToSocketAddrs;
        let addresses = (host.as_str(), port)
            .to_socket_addrs()
            .map_err(|e| e.to_string())?;
        Ok(Some(addresses.take(4).any(|address| {
            std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_millis(1500))
                .is_ok()
        })))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(super) async fn local_drives(
    window: WebviewWindow,
) -> Result<Vec<(char, &'static str)>, String> {
    main_only(&window)?;
    tauri::async_runtime::spawn_blocking(rdp::local_drives)
        .await
        .map_err(|e| e.to_string())
}

/// One Connect (certificate read plus control Connect) per RDP session at a
/// time, so repeated requests cannot pile up blocking reads.
pub(super) struct ConnectAdmission(u64);
static CONNECTING: Mutex<Vec<u64>> = Mutex::new(Vec::new());
impl ConnectAdmission {
    pub(super) fn enter(id: u64) -> Result<Self, String> {
        let mut busy = CONNECTING.lock().map_err(|_| "RDP state unavailable")?;
        if busy.contains(&id) {
            return Err("This RDP session is already connecting".into());
        }
        busy.push(id);
        Ok(Self(id))
    }
}
impl Drop for ConnectAdmission {
    fn drop(&mut self) {
        if let Ok(mut busy) = CONNECTING.lock() {
            busy.retain(|id| *id != self.0);
        }
    }
}

fn rdp_endpoint(state: &Backend, profile_id: u64) -> Result<(String, u16), String> {
    lock(&state.config)?
        .prefs
        .profiles
        .iter()
        .find(|p| p.id == profile_id && p.protocol == yuuterm_core::Protocol::Rdp)
        .map(|p| (p.host.clone(), p.port))
        .ok_or_else(|| "RDP session no longer exists".to_owned())
}

#[tauri::command]
pub(super) async fn rdp_certificate_remembered(
    window: WebviewWindow,
    state: State<'_, Backend>,
    profile_id: u64,
) -> Result<bool, String> {
    main_only(&window)?;
    let (host, port) = rdp_endpoint(&state, profile_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        Ok(rdp_cert::any_remembered(
            &rdp_cert::store_path()?,
            &host,
            port,
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(super) async fn rdp_forget_certificate(
    window: WebviewWindow,
    state: State<'_, Backend>,
    profile_id: u64,
) -> Result<(), String> {
    main_only(&window)?;
    let (host, port) = rdp_endpoint(&state, profile_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        rdp_cert::forget_everywhere(&rdp_cert::store_path()?, &host, port)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(super) async fn rdp_session(
    window: WebviewWindow,
    state: State<'_, Backend>,
    id: u64,
    action: String,
    bounds: Option<[i32; 4]>,
    cutout: Option<[i32; 4]>,
    scale: Option<u32>,
) -> Result<serde_json::Value, String> {
    main_only(&window)?;
    if action.len() > 16 {
        return Err("Invalid RDP action".into());
    }
    let action: rdp::Action = serde_json::from_value(serde_json::Value::String(action))
        .map_err(|_| "Invalid RDP action")?;
    let bounds = bounds.map(|[x, y, width, height]| rdp::Bounds {
        x,
        y,
        width,
        height,
    });
    let parent = window.hwnd().map_err(|e| e.to_string())?.0 as usize;
    // Before connecting, read the server certificate on a worker (no
    // credentials) and compare it with a remembered one (rdp_cert).
    let mut certificate = None;
    let _connecting = if matches!(action, rdp::Action::Connect) {
        Some(ConnectAdmission::enter(id)?)
    } else {
        None
    };
    if matches!(action, rdp::Action::Connect) {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        window
            .run_on_main_thread(move || {
                let _ = sender.send(rdp::endpoint(id).zip(rdp::transport_endpoint(id)));
            })
            .map_err(|e| e.to_string())?;
        if let Ok(Some(((host, port), (connect_host, connect_port)))) = receiver.await {
            let gateway = (host.as_str(), port) != (connect_host.as_str(), connect_port);
            let original_host = host.clone();
            let probe = tauri::async_runtime::spawn_blocking(move || {
                let fingerprint = rdp_cert::fingerprint(
                    &connect_host,
                    connect_port,
                    std::time::Duration::from_secs(4),
                )?;
                let remembered = rdp_cert::store_path()
                    .is_ok_and(|path| rdp_cert::trusted(&path, &host, port, &fingerprint));
                Ok::<_, String>(rdp::Certificate {
                    fingerprint,
                    enforce: remembered,
                    remembered,
                })
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|result| result);
            let probe_error = probe.as_ref().err().cloned();
            certificate = probe.ok();
            if gateway {
                let review = certificate.as_mut().ok_or_else(|| {
                    format!(
                        "Cannot verify the RDP certificate through the configured route: {}",
                        probe_error.unwrap_or_default()
                    )
                })?;
                if !review.remembered {
                    let once = "Connect once";
                    let remember = "Remember and connect";
                    let choice = rfd::AsyncMessageDialog::new()
                        .set_title("Verify RDP server certificate")
                        .set_description(format!("{original_host}:{port}\nSHA-256: {}\nCompare this fingerprint with a trusted source before connecting.", review.fingerprint))
                        .set_buttons(rfd::MessageButtons::YesNoCancelCustom(once.into(), remember.into(), "Cancel".into()))
                        .show().await;
                    match choice {
                        rfd::MessageDialogResult::Custom(label) if label == once => {}
                        rfd::MessageDialogResult::Custom(label) if label == remember => {
                            let fingerprint = review.fingerprint.clone();
                            tauri::async_runtime::spawn_blocking(move || {
                                rdp_cert::remember(
                                    &rdp_cert::store_path()?,
                                    &original_host,
                                    port,
                                    &fingerprint,
                                )
                            })
                            .await
                            .map_err(|e| e.to_string())??;
                            review.remembered = true;
                        }
                        _ => {
                            return Err("RDP certificate was not approved; nothing was sent".into());
                        }
                    }
                }
                // Every gateway RDP connection is bound to the original target
                // certificate on the authenticating socket, including trust-once.
                review.enforce = true;
            }
        }
    }
    let (sender, receiver) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            let _ = sender.send(rdp::perform(
                parent,
                id,
                action,
                bounds,
                cutout,
                scale,
                certificate,
            ));
        })
        .map_err(|e| e.to_string())?;
    let status = receiver
        .await
        .map_err(|_| "RDP UI dispatcher closed".to_owned())??;
    if let Some(status) = &status
        && let Some(identity) = &status.new_credential_id
    {
        // The password is already stored; keep the connection even if this fails.
        if let Err(e) = persist_credential_id(&state, status.profile_id, identity) {
            eprintln!("rdp: saved-password identity not persisted: {e}");
        }
    }
    serde_json::to_value(status).map_err(|e| e.to_string())
}

#[tauri::command]
pub(super) async fn rdp_snapshot(
    window: WebviewWindow,
    id: u64,
) -> Result<tauri::ipc::Response, String> {
    main_only(&window)?;
    let (sender, receiver) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            let _ = sender.send(rdp::snapshot(id));
        })
        .map_err(|e| e.to_string())?;
    let jpeg = receiver
        .await
        .map_err(|_| "RDP UI dispatcher closed".to_owned())??;
    Ok(tauri::ipc::Response::new(jpeg))
}

#[tauri::command]
pub(super) async fn rdp_probe_report(
    window: WebviewWindow,
    report: serde_json::Value,
) -> Result<(), String> {
    main_only(&window)?;
    if !rdp_probe_enabled() {
        return Err("RDP composition probe is not enabled".into());
    }
    let data = serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?;
    if data.len() > 16384 {
        return Err("Probe report too large".into());
    }
    let path =
        std::env::var("YUUTERM_RDP_PROBE_REPORT").map_err(|_| "Probe report path missing")?;
    std::fs::write(path, data).map_err(|e| e.to_string())?;
    #[cfg(feature = "rdp-probe")]
    if let Ok(path) = std::env::var("YUUTERM_RDP_PROBE_CAPTURE") {
        let parent = window.hwnd().map_err(|e| e.to_string())?.0 as usize;
        let (sender, receiver) = tokio::sync::oneshot::channel();
        window
            .run_on_main_thread(move || {
                let _ = sender.send(rdp_probe::capture(parent, &path));
            })
            .map_err(|e| e.to_string())?;
        receiver
            .await
            .map_err(|_| "Probe capture dispatcher closed")??;
    }
    window
        .app_handle()
        .exit(if report["passed"] == true { 0 } else { 2 });
    Ok(())
}

// A direct probe would disclose the destination outside the configured route.
fn direct_probe_endpoint(profile: &Profile) -> Option<(String, u16)> {
    (!profile.uses_route()).then(|| (profile.host.clone(), profile.rdp.tools_port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use yuuterm_core::{Gateway, Proxy, ProxyKind};

    #[test]
    fn only_direct_bookmarks_allow_local_ssh_probes() {
        let mut profile = Profile {
            host: "desktop.invalid".into(),
            ..Default::default()
        };
        profile.rdp.tools_port = 2222;
        assert_eq!(
            direct_probe_endpoint(&profile),
            Some(("desktop.invalid".into(), 2222))
        );
        profile.proxy = Some(Proxy {
            kind: ProxyKind::Socks5,
            host: "proxy.invalid".into(),
            port: 1080,
            authenticate: false,
        });
        assert_eq!(direct_probe_endpoint(&profile), None);
        profile.proxy = None;
        profile.gateways.push(Gateway::Saved { profile_id: 17 });
        assert_eq!(direct_probe_endpoint(&profile), None);
    }
}
