#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
use tauri::{Emitter, Manager, State, WebviewWindow};
use yuuterm_core::{
    Profile,
    config::{self, Preferences},
};
use yuuterm_ssh::{Command, Engine, FileEntry, LiveSession, TrustPrompt};
mod ai_access;
mod capture_commands;
#[cfg(feature = "capture")]
mod capture_profiles;
mod vpn;
mod wireguard;
#[cfg(feature = "capture")]
use capture_profiles::{RDP_FIXTURE, local_fixture, rdp_fixture};
pub mod credentials;
mod profile_commands;
mod rdp_commands;
mod session_commands;
#[cfg(test)]
use profile_commands::plan_profile_save;
use profile_commands::{persist_credential_id, persist_credential_id_checked};
#[cfg(test)]
use rdp_commands::ConnectAdmission;
use session_commands::{meta, send_input, take_output};
mod file_ui;
mod highlight_import;
mod http;
mod installer_update;
mod ipc_origin;
mod log_rotation;
mod moba_icons;
mod open_with;
mod output_log;
mod popout;
mod project_page;
mod rdp;
mod rdp_cert;
mod rdp_events;
mod rdp_keys;
#[cfg(feature = "rdp-live")]
mod rdp_live;
#[cfg(feature = "rdp-probe")]
mod rdp_probe;
mod rdp_relay;
mod session_actions;
mod session_backup;
mod session_sync;
mod session_transfer;
mod single_instance;
mod telnet_external_capture;
mod update_check;
mod vnc;
mod vnc_real_capture;
mod webdav;
mod window_state;
mod windows_openssh_capture;
mod workspaces;
mod x11_desktop;

fn rdp_live_enabled() -> bool {
    #[cfg(feature = "rdp-live")]
    return rdp_probe_enabled() && rdp_live::enabled();
    #[cfg(not(feature = "rdp-live"))]
    false
}
fn rdp_probe_enabled() -> bool {
    cfg!(feature = "rdp-probe") && std::env::var("YUUTERM_RDP_PROBE").as_deref() == Ok("1")
}

#[cfg(feature = "capture")]
mod capture;
mod gateway_capture;
mod ssh_gateways;
#[cfg(feature = "capture")]
mod startup_timing;

struct Session {
    profile_id: u64,
    file_origin: file_ui::Origin,
    live: LiveSession,
    output: tokio::sync::mpsc::Receiver<Vec<u8>>,
    wake: Arc<tokio::sync::Notify>,
    first: bool,
    last_files: Option<Arc<Vec<FileEntry>>>,
    file_busy: Arc<Mutex<Option<file_ui::ActiveFile>>>,
    delete_busy: Arc<Mutex<Option<file_ui::ActiveFile>>>,
    output_log: Option<output_log::OutputLog>,
    /// Saved SSH password used for this connection and the bookmark that owns
    /// it (an RDP bookmark for remote tools); forgotten if refused.
    saved_password: Option<ssh_gateways::SavedPassword>,
    /// Saved passwords of the SSH gateways, by hop.
    saved_gateway_passwords: Vec<Option<ssh_gateways::SavedPassword>>,
    popout: popout::Popout,
    #[cfg(feature = "capture")]
    input_trace: Vec<Vec<u8>>,
}
struct Config {
    prefs: Preferences,
    can_save: bool,
    notice: String,
    fixture: bool,
}
struct Backend {
    ai: ai_access::Access,
    vnc: vnc::DesktopVnc,
    engine: Engine,
    config: Mutex<Config>,
    sessions: Mutex<BTreeMap<u64, Session>>,
    passphrases: Mutex<BTreeMap<u64, ssh_gateways::Passphrases>>,
    edits: Mutex<BTreeMap<u64, file_ui::Edit>>,
    edit_polling: tokio::sync::Mutex<()>,
    next_edit: std::sync::atomic::AtomicU64,
    pending_import: Mutex<Option<session_transfer::Draft>>,
    pending_sync: Mutex<Option<session_sync::Draft>>,
    log_close_waiting: std::sync::atomic::AtomicBool,
    next_popout: std::sync::atomic::AtomicU64,
    /// Set once the application runs; used to notify the main window.
    app: std::sync::OnceLock<tauri::AppHandle>,
    #[cfg(feature = "capture")]
    startup_origin: std::time::Instant,
    #[cfg(feature = "capture")]
    startup_timings: startup_timing::Records,
}

/// Runs `then` once no RDP control is connected any more (at most 5 s), so no
/// control is destroyed mid-connection. Call on the UI thread after
/// `rdp::disconnect_all()`; waits on a worker and polls the UI thread.
fn after_rdp_disconnected(window: WebviewWindow, then: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let (sender, receiver) = std::sync::mpsc::channel();
            if window
                .run_on_main_thread(move || {
                    let _ = sender.send(rdp::any_connected());
                })
                .is_err()
                || receiver
                    .recv_timeout(std::time::Duration::from_secs(1))
                    .is_ok_and(|connected| !connected)
            {
                break;
            }
        }
        then();
    });
}

/// exit() with a live RDP control left the process in an unkillable kernel
/// wait at exit (measured with xrdp and Windows 11). Destroy the controls on
/// their UI thread first, then exit.
fn exit_without_rdp(app: &tauri::AppHandle, code: i32) {
    let (sender, receiver) = std::sync::mpsc::channel();
    if app
        .run_on_main_thread(move || {
            rdp::disconnect_all();
            rdp::close_all();
            let _ = sender.send(());
        })
        .is_ok()
    {
        let _ = receiver.recv_timeout(std::time::Duration::from_secs(5));
    }
    app.exit(code);
}

fn finish_logs_on_close(app: tauri::AppHandle) {
    // Filesystem calls can stall. Wait off the UI thread and keep the window
    // open on timeout rather than silently discarding pending log chunks.
    tauri::async_runtime::spawn_blocking(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let state = app.state::<Backend>();
            let statuses = state.sessions.lock().ok().map(|sessions| {
                sessions
                    .iter()
                    .filter_map(|(id, s)| s.output_log.as_ref().map(|log| (*id, log.status())))
                    .collect::<Vec<_>>()
            });
            if let Some(statuses) = statuses
                && statuses.iter().all(|(_, log)| log.finished)
            {
                #[cfg(feature = "capture")]
                if state.config.lock().is_ok_and(|c| c.fixture)
                    && let Ok(path) = std::env::var("YUUTERM_CAPTURE_REPORT")
                {
                    let path = std::path::PathBuf::from(path).with_file_name("log-shutdown.json");
                    if let Ok(bytes) = serde_json::to_vec_pretty(&statuses) {
                        let _ = std::fs::write(path, bytes);
                    }
                }
                exit_without_rdp(&app, 0);
                return;
            }
            if std::time::Instant::now() >= deadline {
                state
                    .log_close_waiting
                    .store(false, std::sync::atomic::Ordering::Release);
                let _ = app.emit("output-log-close-blocked", "An output log has not finished writing. YuuTerm stayed open to protect pending output; try closing again after storage responds.");
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    });
}

#[derive(Serialize)]
struct Bootstrap {
    #[cfg(feature = "capture")]
    measure_webgl: bool,
    prefs: Preferences,
    can_save: bool,
    notice: String,
    fixture: bool,
    first_run_version: Option<&'static str>,
    rdp_probe: bool,
    rdp_live: bool,
}
#[derive(Serialize)]
struct SessionMeta {
    protocol: yuuterm_core::Protocol,
    endpoint: String,
    status: String,
    connected: bool,
    finished: bool,
    password_rejected: bool,
    trust: Option<TrustPrompt>,
    path: String,
    files_status: String,
    sftp_waiting: bool,
    files_admin: bool,
    connection_lost: bool,
    files: Option<Vec<FileEntry>>,
}
#[derive(Serialize)]
struct Poll {
    meta: Option<SessionMeta>,
    chunks: Vec<Vec<u8>>,
    more: bool,
    logging: Option<output_log::Status>,
    /// The terminal output currently goes to an own window.
    popped: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reports: Option<popout::Reports>,
}

#[derive(Serialize)]
struct BroadcastResult {
    id: u64,
    queued: bool,
}

#[tauri::command]
fn terminal_dispatch(
    window: WebviewWindow,
    state: State<Backend>,
    ids: Vec<u64>,
    text: String,
    append_enter: bool,
) -> Result<Vec<BroadcastResult>, String> {
    main_only(&window)?;
    let bytes = yuuterm_core::broadcast::prepare(&ids, &text, append_enter)?;
    #[cfg(feature = "capture")]
    let fixture = lock(&state.config)?.fixture;
    let mut sessions = lock(&state.sessions)?;
    // Validate the whole selection before queuing any input. Never resolve a
    // missing live ID to its bookmark's replacement connection.
    for id in &ids {
        let live = sessions
            .get(id)
            .ok_or("A selected connection no longer exists; review the targets again")?;
        let snapshot = live.live.snapshot();
        if !snapshot.connected
            || snapshot.finished
            || !matches!(
                snapshot.protocol,
                yuuterm_core::Protocol::Ssh
                    | yuuterm_core::Protocol::Telnet
                    | yuuterm_core::Protocol::Serial
                    | yuuterm_core::Protocol::Local
            )
        {
            return Err(
                "A selected terminal disconnected; nothing was queued by this dispatch".into(),
            );
        }
    }
    let mut results = Vec::with_capacity(ids.len());
    for id in ids {
        let session = sessions.get_mut(&id).unwrap();
        let queued = session.live.send(Command::Input(bytes.clone())).is_ok();
        #[cfg(feature = "capture")]
        if queued && fixture && session.input_trace.len() < 100 {
            session.input_trace.push(bytes.clone());
        }
        results.push(BroadcastResult { id, queued });
    }
    Ok(results)
}

fn main_only(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == "main" && window.url().is_ok_and(|url| ipc_origin::allowed(&url)) {
        Ok(())
    } else {
        Err("This command is restricted to the main local window".into())
    }
}
fn lock<T>(mutex: &Mutex<T>) -> Result<std::sync::MutexGuard<'_, T>, String> {
    mutex
        .lock()
        .map_err(|_| "Application state unavailable".into())
}

#[tauri::command]
async fn serial_ports(window: WebviewWindow) -> Result<Vec<yuuterm_ssh::SerialDevice>, String> {
    main_only(&window)?;
    tauri::async_runtime::spawn_blocking(|| yuuterm_ssh::serial_ports().map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn local_shells(window: WebviewWindow) -> Result<Vec<yuuterm_core::LocalShell>, String> {
    main_only(&window)?;
    Ok(yuuterm_ssh::local::available_shells())
}
#[tauri::command]
fn bootstrap(window: WebviewWindow, state: State<Backend>) -> Result<Bootstrap, String> {
    main_only(&window)?;
    let c = lock(&state.config)?;
    Ok(Bootstrap {
        #[cfg(feature = "capture")]
        measure_webgl: std::env::var("YUUTERM_MEASURE_WEBGL").as_deref() == Ok("1"),
        prefs: c.prefs.clone(),
        can_save: c.can_save,
        notice: c.notice.clone(),
        fixture: c.fixture,
        first_run_version: config::path()
            .and_then(|p| p.try_exists())
            .is_ok_and(|exists| !exists)
            .then_some(env!("CARGO_PKG_VERSION")),
        rdp_probe: rdp_probe_enabled(),
        rdp_live: rdp_live_enabled(),
    })
}
fn ssh_options(behavior: &config::Behavior) -> yuuterm_ssh::SshOptions {
    yuuterm_ssh::SshOptions {
        keepalive_secs: behavior.keepalive_secs,
        sftp_on_demand: behavior.sftp_on_demand,
    }
}
/// Exit code a capture run reports after its window closed.
#[cfg(feature = "capture")]
static CAPTURE_EXIT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

fn backend() -> Result<Backend, Box<dyn std::error::Error>> {
    let (prefs, can_save, notice) = match config::load() {
        Ok(p) => (p, true, "Ready".into()),
        Err(e) => (
            Preferences::fresh(),
            false,
            format!("Settings not loaded: {e} — original preserved"),
        ),
    };
    let mut config = Config {
        prefs,
        can_save,
        notice,
        fixture: false,
    };
    if rdp_probe_enabled() {
        config.prefs = Preferences::fresh();
        config.can_save = false;
        config.notice = "Disconnected native RDP composition probe".into();
    }
    let mut trust = config::path()?.with_file_name("host-keys.json");
    if cfg!(feature = "capture")
        && (std::env::var_os("YUUTERM_CAPTURE_PROFILE").is_some()
            || std::env::var_os("YUUTERM_CAPTURE_PROFILE_JSON").is_some())
    {
        use std::io::Read;
        let path = std::env::var("YUUTERM_CAPTURE_PROFILE").ok();
        let mut bytes = Vec::new();
        if let Some(path) = &path {
            std::fs::File::open(path)?
                .take(1024 * 1024 + 1)
                .read_to_end(&mut bytes)?;
        } else {
            bytes = std::env::var("YUUTERM_CAPTURE_PROFILE_JSON")?.into_bytes();
        }
        if bytes.len() > 1024 * 1024 {
            return Err("Capture profile oversized".into());
        }
        let profile: Profile = serde_json::from_slice(&bytes)?;
        let windows_fixture = windows_openssh_capture::external_profile(&profile);
        let vnc_real = vnc_real_capture::external_profile(&profile);
        let zsh_fixture = std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() == Ok("zsh-input")
            && std::env::var("YUUTERM_ZSH_HOST").ok().as_deref() == Some(&profile.host)
            && std::env::var("YUUTERM_ZSH_USER").ok().as_deref() == Some(&profile.username)
            && profile.protocol == yuuterm_core::Protocol::Ssh
            && profile.ssh.auth == yuuterm_core::SshAuth::WindowsAgent
            && profile.id == 1
            && !profile.logging.enabled
            && !profile.ssh.x11_forward
            && profile.credential_id.is_empty();
        let gateway_fixture = gateway_capture::admitted(&profile) && (windows_fixture || vnc_real);
        if !capture_gateways_allowed(
            (windows_fixture && profile.protocol == yuuterm_core::Protocol::Ssh) || gateway_fixture,
            &profile,
        ) {
            return Err("SSH gateways need the explicit external capture admission".into());
        }
        if !windows_fixture
            && !zsh_fixture
            && !vnc_real
            && (profile.host != "127.0.0.1"
                || profile.username != "fixture"
                || profile.id != 1
                || !matches!(
                    profile.protocol,
                    yuuterm_core::Protocol::Ssh
                        | yuuterm_core::Protocol::Telnet
                        | yuuterm_core::Protocol::Vnc
                ))
        {
            return Err(
                "Only an explicitly configured protocol capture fixture is accepted".into(),
            );
        }
        if let Some(path) = &path {
            trust = std::path::Path::new(path).with_file_name("host-keys.json");
        }
        let count = if windows_fixture || zsh_fixture || vnc_real {
            1
        } else if std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() == Ok("performance") {
            let count = std::env::var("YUUTERM_CAPTURE_COUNT")?.parse::<u64>()?;
            if ![1, 10, 20].contains(&count) {
                return Err("Performance count must be 1, 10 or 20".into());
            }
            count
        } else {
            4
        };
        config = Config {
            prefs: Preferences {
                highlighting: config::Highlighting {
                    enabled: true,
                    ..Default::default()
                },
                profiles: (1..=count)
                    .map(|id| {
                        let mut p = profile.clone();
                        p.id = id;
                        p.name = format!(
                            "{} fixture {id}",
                            if p.protocol == yuuterm_core::Protocol::Vnc {
                                "VNC"
                            } else if p.protocol == yuuterm_core::Protocol::Telnet {
                                "TELNET"
                            } else {
                                "SSH"
                            }
                        );
                        p
                    })
                    .collect(),
                ..Preferences::fresh()
            },
            can_save: false,
            notice: if std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() == Ok("telnet-external") {
                "External TELNET server qualification · Capture only"
            } else if windows_fixture {
                "External Windows OpenSSH qualification · Capture only"
            } else if vnc_real {
                "External VNC server qualification · Capture only"
            } else {
                "Local protocol fixture · Capture only"
            }
            .into(),
            fixture: true,
        };
    }
    #[cfg(feature = "capture")]
    if std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() == Ok("vnc-saved") {
        // Only generated loopback bookmarks; never enumerate existing entries.
        for profile in &mut config.prefs.profiles {
            if !config.fixture
                || profile.protocol != yuuterm_core::Protocol::Vnc
                || profile.host != "127.0.0.1"
                || profile.username != "fixture"
                || !profile.credential_id.is_empty()
                || profile.temporary
            {
                return Err("Saved VNC capture requires fresh loopback fixtures".into());
            }
            let identity = credentials::StorageIdentity::fresh()?;
            let target = credentials::Target::for_profile(profile, &identity)?;
            credentials::store(
                &target,
                if profile.vnc.auth == yuuterm_core::vnc::VncAuth::Plain {
                    "fixture"
                } else {
                    ""
                },
                &credentials::Secret::new(b"password".to_vec())?,
            )?;
            profile.credential_id = identity.as_local_metadata().into();
            lock(&RDP_FIXTURE)?.push(profile.clone());
        }
    }
    #[cfg(feature = "capture")]
    // "rdp-hold" connects the same fixture and leaves the session to an
    // external script (scripts/Test-RdpClipboard.ps1), which closes the window.
    if matches!(
        std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref(),
        Ok("rdp"
            | "rdp-splits"
            | "gateway-rdp"
            | "rdp-hold"
            | "rdp-refused"
            | "rdp-power"
            | "rdp-extras"
            | "rdp-network"
            | "quick-connect"
            | "ssh-password"
            | "ssh-two")
    ) {
        config = rdp_fixture()?;
    }
    #[cfg(feature = "capture")]
    if matches!(
        std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref(),
        Ok("local-terminal" | "local-readme" | "local-hold" | "local-flood")
    ) {
        config = local_fixture()?;
    }
    credentials::dialog::apply_theme(&config.prefs);
    let engine = Engine::new(trust.clone())?;
    engine.set_options(ssh_options(&config.prefs.behavior));
    Ok(Backend {
        ai: Default::default(),
        vnc: vnc::DesktopVnc::new(trust.with_file_name("vnc-pins.json")),
        engine,
        config: Mutex::new(config),
        sessions: Mutex::new(BTreeMap::new()),
        passphrases: Mutex::new(BTreeMap::new()),
        edits: Mutex::new(BTreeMap::new()),
        edit_polling: tokio::sync::Mutex::new(()),
        next_edit: std::sync::atomic::AtomicU64::new(1),
        pending_import: Mutex::new(None),
        pending_sync: Mutex::new(None),
        log_close_waiting: std::sync::atomic::AtomicBool::new(false),
        next_popout: std::sync::atomic::AtomicU64::new(1),
        app: std::sync::OnceLock::new(),
        #[cfg(feature = "capture")]
        startup_origin: std::time::Instant::now(),
        #[cfg(feature = "capture")]
        startup_timings: Arc::new(Mutex::new(BTreeMap::new())),
    })
}

/// Marks every build not made by GitHub Actions, so local executables are
/// never mistaken for published releases in the taskbar.
fn window_title() -> &'static str {
    match option_env!("GITHUB_ACTIONS") {
        Some("true") => "YuuTerm",
        _ => "YuuTerm (Dev)",
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == rdp_keys::HELPER_ARG {
        rdp_keys::run_helper(&args[2]);
        return;
    }
    if ai_access::mcp::requested(&args) {
        ai_access::mcp::run();
        return;
    }
    let workspace = workspaces::argument(&args);
    let mut lease =
        match config::path().and_then(|path| single_instance::enter(&path, workspace.as_deref())) {
            Ok(Some(lease)) => lease,
            Ok(None) => return,
            Err(error) => {
                single_instance::report(error);
                std::process::exit(1);
            }
        };
    tauri::Builder::default()
        .manage(workspaces::Requests::new(workspace))
        .setup(move |app| {
            app.manage(backend()?);
            let _ = app.state::<Backend>().app.set(app.handle().clone());
            let builder = tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            );
            // Portable mode keeps the WebView profile beside the executable too.
            let builder = match config::portable_dir() {
                Some(dir) if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none() => {
                    builder.data_directory(dir.join("WebView2"))
                }
                _ => builder,
            };
            let geometry = window_state::load();
            let window = builder
                .title(window_title())
                .decorations(false)
                .shadow(true)
                // The strip at the top edge shows the window background, not the
                // page: match the title bar so it does not flash light.
                .background_color(tauri::window::Color(0x20, 0x21, 0x25, 0xFF))
                .visible(geometry.is_none())
                .inner_size(1280.0, 820.0)
                .min_inner_size(900.0, 600.0)
                .on_navigation(ipc_origin::allowed)
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .build()?;
            if let Some(geometry) = &geometry {
                window_state::restore(&window, geometry);
                window.show()?;
                window_state::restore_normal_position(&window, geometry);
            }
            app.manage(window_state::Tracker::new(&window, geometry));
            workspaces::attach(&window)?;
            single_instance::publish(&mut lease, &window)?;
            app.manage(lease);
            let enabled = lock(&app.state::<Backend>().config)?
                .prefs
                .behavior
                .ai_access;
            ai_access::apply(app.handle(), enabled);
            Ok(())
        })
        .on_window_event(|window, event| {
            // Pop-out terminal windows only release their session.
            if window.label().starts_with(popout::PREFIX) {
                if matches!(event, tauri::WindowEvent::Destroyed)
                    && let Some(state) = window.try_state::<Backend>()
                {
                    popout::release(&state, window.label(), None);
                }
                return;
            }
            if matches!(
                event,
                tauri::WindowEvent::Resized(_)
                    | tauri::WindowEvent::Moved(_)
                    | tauri::WindowEvent::CloseRequested { .. }
            ) && let Some(webview) = window.app_handle().get_webview_window(window.label())
                && let Some(tracker) = window.try_state::<window_state::Tracker>()
            {
                tracker.update(
                    &webview,
                    matches!(event, tauri::WindowEvent::CloseRequested { .. }),
                );
            }
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, position }) =
                event
                && let Some(token) = file_ui::record_drop(paths.clone())
            {
                let _ = window.emit(
                    "files-dropped",
                    serde_json::json!({
                        "token": token,
                        "x": position.x,
                        "y": position.y,
                        "count": paths.len(),
                    }),
                );
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && let Some(webview) = window.app_handle().get_webview_window(window.label())
                && rdp::disconnect_all()
            {
                // Close again once the remote sessions ended; the second request
                // finds nothing to disconnect and continues normally.
                api.prevent_close();
                let again = webview.clone();
                after_rdp_disconnected(webview, move || {
                    let _ = again.close();
                });
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && let Some(state) = window.try_state::<Backend>()
                && let Ok(mut sessions) = state.sessions.lock()
                && sessions.values().any(|s| s.output_log.is_some())
            {
                api.prevent_close();
                if !state
                    .log_close_waiting
                    .swap(true, std::sync::atomic::Ordering::AcqRel)
                {
                    for s in sessions.values_mut() {
                        if let Some(log) = &mut s.output_log {
                            log.stop();
                        }
                    }
                    finish_logs_on_close(window.app_handle().clone());
                }
            }
            if matches!(event, tauri::WindowEvent::Destroyed) {
                popout::close_all(window.app_handle());
                #[cfg(feature = "rdp-probe")]
                rdp_probe::destroy();
                rdp::close_all();
                #[cfg(feature = "capture")]
                for profile in RDP_FIXTURE
                    .lock()
                    .map(|mut p| std::mem::take(&mut *p))
                    .unwrap_or_default()
                {
                    ssh_gateways::forget_passwords(&profile);
                }
                if let Some(state) = window.try_state::<Backend>() {
                    ssh_gateways::cancel_all();
                    state.vnc.close_all();
                }
                #[cfg(feature = "capture")]
                {
                    let code = CAPTURE_EXIT.load(std::sync::atomic::Ordering::Relaxed);
                    if code != 0 {
                        window.app_handle().exit(code);
                    }
                }
            }
            if matches!(event, tauri::WindowEvent::Destroyed)
                && let Some(state) = window.try_state::<Backend>()
                && let Ok(mut sessions) = state.sessions.lock()
            {
                sessions.clear();
            }
        })
        .invoke_handler(tauri::generate_handler![
            ai_access::chat::chat_send,
            ai_access::chat::chat_key,
            ai_access::chat::chat_models,
            wireguard::wireguard_tunnel,
            wireguard::wireguard_names,
            vpn::vpn_names,
            vpn::vpn_import,
            vpn::vpn_remove,
            ai_access::chat::chat_stop,
            ai_access::ai_status,
            ai_access::ai_share,
            ai_access::ai_decide,
            ai_access::ai_terminal_text,
            ai_access::ai_helper,
            popout::popout_open,
            popout::popout_attach,
            popout::popout_poll,
            popout::popout_input,
            popout::popout_resize,
            popout::popout_report,
            popout::popout_return,
            popout::popout_recall,
            popout::popout_take_returned,
            popout::capture_popout_report,
            popout::capture_popout_result,
            popout::capture_popout_taskbar_ids,
            project_page::open_project_page,
            project_page::open_release_page,
            update_check::check_for_update,
            installer_update::prepare_update,
            installer_update::cancel_update,
            installer_update::quit_for_update,
            profile_commands::change_group,
            profile_commands::set_tab_style,
            bootstrap,
            vnc::vnc_open,
            vnc::vnc_poll,
            vnc::vnc_decide,
            vnc::vnc_authenticate,
            vnc::vnc_input,
            vnc::vnc_close,
            session_transfer::profiles_export,
            workspaces::workspace_shortcut,
            workspaces::take_workspace_request,
            session_transfer::profiles_backup_export,
            session_transfer::capture_backup_import,
            session_transfer::profiles_import_preview,
            highlight_import::highlight_import_preview,
            session_transfer::profiles_import_cancel,
            session_transfer::profiles_import_apply,
            session_sync::sync_status,
            session_sync::sync_set_automatic,
            session_sync::sync_setup,
            session_sync::sync_sign_in,
            session_sync::sync_preview,
            session_sync::sync_apply,
            session_sync::sync_disconnect,
            serial_ports,
            x11_desktop::x11_probe,
            rdp_commands::rdp_probe_surface,
            rdp_commands::rdp_probe_report,
            rdp_commands::rdp_open,
            ssh_gateways::gateway_cancel,
            rdp_commands::rdp_session,
            rdp_commands::rdp_snapshot,
            profile_commands::forget_saved_password,
            profile_commands::pick_key_file,
            rdp_commands::rdp_ssh_available,
            rdp_commands::local_drives,
            rdp_commands::rdp_certificate_remembered,
            rdp_commands::rdp_forget_certificate,
            session_commands::rdp_tools_start,
            session_commands::key_passphrase,
            capture_commands::capture_key_file,
            profile_commands::save_profile,
            profile_commands::duplicate_profile,
            profile_commands::delete_profile,
            session_actions::delete_profiles,
            session_actions::move_profiles,
            session_actions::wake_profiles,
            profile_commands::save_appearance,
            local_shells,
            session_commands::session_start,
            session_commands::session_poll,
            session_commands::session_input,
            session_commands::session_break,
            session_commands::session_statistics,
            session_commands::session_nano,
            session_commands::session_processes,
            session_commands::ssh_tools_probe,
            session_commands::ssh_folder_sizes,
            session_commands::ssh_folder_sizes_cancel,
            terminal_dispatch,
            session_commands::session_resize,
            session_commands::session_browse,
            session_commands::session_trust,
            session_commands::session_disconnect,
            session_commands::session_close,
            capture_commands::capture_bookmark_protocol,
            file_ui::file_action,
            file_ui::transfers::transfer_save_as,
            capture_commands::capture_simulate_drop,
            windows_openssh_capture::capture_external_path,
            telnet_external_capture::capture_telnet_password,
            file_ui::files_download,
            file_ui::file_cancel,
            file_ui::files_admin,
            file_ui::transfers::transfer_pick_uploads,
            file_ui::transfers::transfer_take_drop,
            file_ui::transfers::transfer_pick_folder,
            file_ui::transfers::transfer_run,
            file_ui::transfers::transfer_progress,
            file_ui::transfers::transfer_forget,
            file_ui::drag_out::drag_out,
            file_ui::drag_out::drag_out_ready,
            file_ui::edit_open,
            file_ui::edit_list,
            file_ui::edit_recoverable,
            file_ui::recovery::edit_restore_list,
            file_ui::recovery::edit_restore_decide,
            file_ui::recovery::capture_restore_probe,
            file_ui::edit_resume,
            file_ui::edit_reopen,
            file_ui::edit_upload,
            file_ui::edit_changes,
            file_ui::edit_remote_changes,
            file_ui::edit_remote_decide,
            file_ui::capture_edit_probe,
            file_ui::capture_editor_bridge,
            file_ui::edit_decline,
            file_ui::edit_stop,
            capture_commands::capture_ready,
            capture_commands::capture_trace,
            capture_commands::capture_scope,
            capture_commands::capture_report,
            capture_commands::capture_still,
            capture_commands::capture_chat_port,
            capture_commands::capture_metrics
        ])
        .build(tauri::generate_context!())
        .expect("YuuTerm desktop runtime failed")
        .run(|_, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                installer_update::on_exit();
            }
        });
}

/// Capture profiles may name SSH gateways only through the env-matched
/// external admission; loopback and zsh fixtures stay direct.
fn capture_gateways_allowed(external: bool, profile: &Profile) -> bool {
    external || !profile.uses_route()
}

#[cfg(test)]
mod tests {
    use super::ConnectAdmission;
    #[test]
    fn refused_save_forgets_no_password() {
        let id = "a3bb189e-8bf9-3888-9912-ace4e6543002";
        let mut prefs = yuuterm_core::config::Preferences::fresh();
        let mut a = yuuterm_core::Profile {
            id: 1,
            name: "A".into(),
            host: "a.test".into(),
            ..Default::default()
        };
        a.gateways = vec![yuuterm_core::Gateway::Saved { profile_id: 2 }];
        let b = yuuterm_core::Profile {
            id: 2,
            name: "B".into(),
            host: "b.test".into(),
            credential_id: id.into(),
            ..Default::default()
        };
        prefs.profiles = vec![a, b.clone()];
        // B is A's gateway: switching it to TELNET is refused and forgets nothing.
        let mut telnet = b.clone();
        telnet.protocol = yuuterm_core::Protocol::Telnet;
        telnet.port = 23;
        assert!(super::plan_profile_save(&prefs, telnet).is_err());
        // A real destination change saves and only then lists the old password.
        let mut moved = b.clone();
        moved.host = "moved.test".into();
        let (saved, forget) = super::plan_profile_save(&prefs, moved).unwrap();
        assert_eq!(saved.profiles[1].host, "moved.test");
        assert!(saved.profiles[1].credential_id.is_empty());
        assert_eq!(forget.len(), 1);
        assert_eq!(forget[0].credential_id, id);
        assert_eq!(forget[0].host, "b.test");
    }
    #[test]
    fn capture_gateways_only_with_the_explicit_external_admission() {
        let mut p = yuuterm_core::Profile {
            host: "127.0.0.1".into(),
            username: "fixture".into(),
            ..Default::default()
        };
        assert!(super::capture_gateways_allowed(false, &p));
        p.gateways = vec![yuuterm_core::Gateway::Manual(yuuterm_core::ManualGateway {
            host: "198.51.100.7".into(),
            username: "u".into(),
            ..Default::default()
        })];
        assert!(!super::capture_gateways_allowed(false, &p));
        assert!(super::capture_gateways_allowed(true, &p));
    }
    #[test]
    fn one_connect_per_rdp_session_at_a_time() {
        let first = ConnectAdmission::enter(u64::MAX - 1).unwrap();
        assert!(ConnectAdmission::enter(u64::MAX - 1).is_err());
        let other = ConnectAdmission::enter(u64::MAX - 2).unwrap();
        drop(first);
        let again = ConnectAdmission::enter(u64::MAX - 1).unwrap();
        drop((other, again));
    }
}
