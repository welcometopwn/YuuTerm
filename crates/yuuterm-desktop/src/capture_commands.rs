use super::{Backend, lock, main_only};
#[cfg(feature = "capture")]
use super::{CAPTURE_EXIT, capture, file_ui};
#[cfg(feature = "capture")]
use tauri::Emitter;
use tauri::Manager;
use tauri::{State, WebviewWindow};
use yuuterm_core::config::Preferences;

#[tauri::command]
pub(super) fn capture_trace(
    window: WebviewWindow,
    state: State<Backend>,
    id: u64,
) -> Result<Vec<Vec<u8>>, String> {
    main_only(&window)?;
    #[cfg(feature = "capture")]
    {
        if !lock(&state.config)?.fixture {
            return Err("Fixture only".into());
        }
        Ok(lock(&state.sessions)?
            .get(&id)
            .ok_or("Missing fixture connection")?
            .input_trace
            .clone())
    }
    #[cfg(not(feature = "capture"))]
    {
        let _ = (state, id);
        Err("Fixture only".into())
    }
}
#[tauri::command]
pub(super) fn capture_scope(
    window: WebviewWindow,
    state: State<Backend>,
) -> Result<String, String> {
    main_only(&window)?;
    if !cfg!(feature = "capture") || !lock(&state.config)?.fixture {
        return Err("Fixture only".into());
    }
    let scope = std::env::var("YUUTERM_CAPTURE_SCOPE").unwrap_or_else(|_| "all".into());
    if !matches!(
        scope.as_str(),
        "all"
            | "session"
            | "files"
            | "file-navigation"
            | "editor"
            | "recovery"
            | "restart-prepare"
            | "restart-restore"
            | "filemenus"
            | "history"
            | "search-flood"
            | "highlight-wrap"
            | "highlight-import"
            | "log-rotation"
            | "serial-import"
            | "bookmark-groups"
            | "session-actions"
            | "telnet-line"
            | "telnet-refused"
            | "telnet-external"
            | "logging"
            | "transfer"
            | "splits"
            | "workspaces"
            | "workspaces-restart"
            | "performance"
            | "pollwait"
            | "icons"
            | "about"
            | "commands"
            | "changelog"
            | "settings-layout"
            | "popout"
            | "session-layout"
            | "qol"
            | "vnc"
            | "rdp"
            | "rdp-splits"
            | "gateway-rdp"
            | "rdp-hold"
            | "rdp-refused"
            | "rdp-power"
            | "rdp-network"
            | "quick-connect"
            | "local-terminal"
            | "local-readme"
            | "local-hold"
            | "local-flood"
            | "ssh-password"
            | "ssh-two"
            | "windows-openssh"
            | "linux-openssh"
            | "linux-ssh-tools"
            | "vnc-real"
            | "vnc-saved"
            | "zsh-input"
            | "clipboard"
            | "layout-prepare"
            | "layout-restore"
    ) {
        return Err("Unknown fixture scope".into());
    }
    Ok(scope)
}
#[tauri::command]
pub(super) fn capture_report(
    window: WebviewWindow,
    state: State<Backend>,
    checks: Vec<String>,
    passed: bool,
) -> Result<(), String> {
    main_only(&window)?;
    #[cfg(feature = "capture")]
    {
        if !lock(&state.config)?.fixture
            || checks.len() > 128
            || checks.iter().any(|c| c.len() > 400)
        {
            return Err("Fixture only".into());
        }
        let path =
            std::env::var("YUUTERM_CAPTURE_REPORT").map_err(|_| "Capture report output missing")?;
        std::fs::write(
            path,
            serde_json::to_vec_pretty(&serde_json::json!({"passed":passed,"checks":checks}))
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let rdp = matches!(
            std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref(),
            Ok("rdp"
                | "rdp-splits"
                | "gateway-rdp"
                | "rdp-refused"
                | "rdp-power"
                | "rdp-network"
                | "quick-connect"
                | "local-terminal"
                | "local-readme"
                | "ssh-password"
                | "ssh-two")
        );
        if !passed || rdp {
            // The RDP fixture has no WebView screenshot step; finish here after
            // its sessions disconnected.
            // Leave like a user does: close the window (RDP disconnect-first, then
            // control teardown while the window still exists). Every capture run
            // that called exit() directly with a live control hung in a kernel
            // wait at process exit, with xrdp and with Windows 11.
            CAPTURE_EXIT.store(
                if passed { 0 } else { 2 },
                std::sync::atomic::Ordering::Relaxed,
            );
            let _ = window.close();
        }
        Ok(())
    }
    #[cfg(not(feature = "capture"))]
    {
        let _ = (state, checks, passed);
        Err("Fixture only".into())
    }
}

#[tauri::command]
pub(super) fn capture_metrics(
    window: WebviewWindow,
    state: State<Backend>,
    report: serde_json::Value,
) -> Result<(), String> {
    main_only(&window)?;
    if !cfg!(feature = "capture")
        || !lock(&state.config)?.fixture
        || std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() != Ok("performance")
    {
        return Err("Performance fixture only".into());
    }
    if !report.is_object() || !matches!(report["phase"].as_str(), Some("idle" | "complete")) {
        return Err("Invalid performance report phase".into());
    }
    #[cfg(feature = "capture")]
    let report = {
        let mut report = report;
        report["backend_elapsed_ms"] =
            serde_json::json!(state.startup_origin.elapsed().as_secs_f64() * 1000.0);
        report["backend_startup"] = serde_json::to_value(
            lock(&state.startup_timings)?
                .values()
                .cloned()
                .collect::<Vec<_>>(),
        )
        .map_err(|_| "Cannot encode startup timings")?;
        report
    };
    let data = serde_json::to_vec_pretty(&report).map_err(|_| "Invalid performance report")?;
    if data.len() > 16384 {
        return Err("Performance report too large".into());
    }
    let path =
        std::env::var("YUUTERM_CAPTURE_REPORT").map_err(|_| "Performance report path missing")?;
    std::fs::write(path, data).map_err(|_| "Cannot write performance report")?;
    if report["phase"] == "complete" {
        window
            .app_handle()
            .exit(if report["passed"] == true { 0 } else { 2 });
    }
    Ok(())
}

#[tauri::command]
pub(super) fn capture_bookmark_protocol(
    window: WebviewWindow,
    state: State<Backend>,
    profile_id: u64,
    protocol: yuuterm_core::Protocol,
) -> Result<Preferences, String> {
    main_only(&window)?;
    #[cfg(feature = "capture")]
    {
        let mut config = lock(&state.config)?;
        if !config.fixture
            || !matches!(
                protocol,
                yuuterm_core::Protocol::Ssh | yuuterm_core::Protocol::Telnet
            )
        {
            return Err("Isolated fixture only".into());
        }
        let profile = config
            .prefs
            .profiles
            .iter_mut()
            .find(|p| p.id == profile_id)
            .ok_or("Fixture bookmark missing")?;
        profile.protocol = protocol;
        // In-memory fixture metadata only; never persist real user settings.
        Ok(config.prefs.clone())
    }
    #[cfg(not(feature = "capture"))]
    {
        let _ = (state, profile_id, protocol);
        Err("Fixture only".into())
    }
}
#[tauri::command]
pub(super) fn capture_ready(
    window: WebviewWindow,
    state: State<Backend>,
    terminal_ready: bool,
) -> Result<(), String> {
    main_only(&window)?;
    #[cfg(feature = "capture")]
    {
        if !lock(&state.config)?.fixture || !terminal_ready {
            return Err("Capture requires the isolated fixture".into());
        }
        let telnet = lock(&state.config)?
            .prefs
            .profiles
            .first()
            .is_some_and(|p| p.protocol == yuuterm_core::Protocol::Telnet);
        let vnc_ready = state.vnc.capture_ready();
        if !vnc_ready
            && !lock(&state.sessions)?.values().any(|s| {
                let v = s.live.snapshot();
                (v.connected && (telnet || v.files.len() >= 2))
                    || (telnet
                        && v.finished
                        && std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref()
                            == Ok("telnet-refused"))
            })
        {
            return Err("Fixture is not ready".into());
        }
        capture::save(window)
    }
    #[cfg(not(feature = "capture"))]
    {
        let _ = (state, terminal_ready);
        Err("Capture is not part of this build".into())
    }
}

/// Capture builds only: a WebView still in the middle of the quick-connect
/// fixture, which keeps running afterwards.
#[tauri::command]
pub(super) fn capture_still(
    window: WebviewWindow,
    state: State<Backend>,
    name: String,
) -> Result<(), String> {
    main_only(&window)?;
    #[cfg(feature = "capture")]
    {
        if !lock(&state.config)?.fixture
            || !matches!(
                std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref(),
                Ok("quick-connect"
                    | "transfer"
                    | "splits"
                    | "workspaces"
                    | "workspaces-restart"
                    | "changelog"
                    | "settings-layout"
                    | "session-layout"
                    | "gateway-rdp"
                    | "local-terminal"
                    | "local-readme"
                    | "qol"
                    | "files"
                    | "file-navigation"
                    | "vnc-saved"
                    | "linux-ssh-tools")
            )
            || name.is_empty()
            || name.len() > 40
            || !name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        {
            return Err("Fixture only".into());
        }
        // Named stills go beside the run's capture path.
        let base = std::env::var("YUUTERM_CAPTURE").map_err(|_| "Capture output path missing")?;
        let path = std::path::Path::new(&base).with_file_name(format!("{name}.png"));
        capture::save_to(window, path.to_string_lossy().into_owned(), false)
    }
    #[cfg(not(feature = "capture"))]
    {
        let _ = (state, name);
        Err("Capture is not part of this build".into())
    }
}

/// Capture builds only: simulates a native file drop of one fixture file at a
/// physical position (the same record/emit path as WindowEvent::DragDrop).
#[tauri::command]
pub(super) fn capture_simulate_drop(
    window: WebviewWindow,
    state: State<Backend>,
    x: f64,
    y: f64,
) -> Result<String, String> {
    main_only(&window)?;
    #[cfg(feature = "capture")]
    {
        if !lock(&state.config)?.fixture {
            return Err("Fixture only".into());
        }
        let dir = std::path::PathBuf::from(
            std::env::var_os("LOCALAPPDATA").ok_or("Fixture profile missing")?,
        );
        let name = format!("yt-drop-{}.txt", std::process::id());
        let file = dir.join(&name);
        std::fs::write(
            &file,
            b"dropped by the YuuTerm fixture
",
        )
        .map_err(|e| e.to_string())?;
        let token = file_ui::record_drop(vec![file]).ok_or("Drop not recorded")?;
        window
            .emit(
                "files-dropped",
                serde_json::json!({"token": token, "x": x, "y": y, "count": 1}),
            )
            .map_err(|e| e.to_string())?;
        Ok(name)
    }
    #[cfg(not(feature = "capture"))]
    {
        let _ = (state, x, y);
        Err("Fixture only".into())
    }
}
