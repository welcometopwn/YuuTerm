#[cfg(feature = "capture")]
use super::startup_timing;
use super::{
    Backend, Poll, Session, SessionMeta, credentials, file_ui, lock, main_only, output_log, popout,
    ssh_gateways,
};
use std::sync::{Arc, Mutex};
use tauri::Manager;
use tauri::{State, WebviewWindow};
use yuuterm_core::Profile;
use yuuterm_ssh::{Command, FileEntry, Snapshot};

#[tauri::command]
pub(super) fn session_nano(
    window: WebviewWindow,
    state: State<Backend>,
    id: u64,
    path: String,
) -> Result<(), String> {
    main_only(&window)?;
    let bytes = yuuterm_ssh::files::nano_command(&path).map_err(|e| e.to_string())?;
    #[cfg(feature = "capture")]
    let fixture = lock(&state.config)?.fixture;
    let mut sessions = lock(&state.sessions)?;
    let session = sessions
        .get_mut(&id)
        .ok_or("Original connection no longer exists")?;
    let meta = session.live.snapshot();
    if meta.protocol != yuuterm_core::Protocol::Ssh || !meta.connected || meta.finished {
        return Err("An active SSH session is required".into());
    }
    session.live.send(Command::Input(bytes.clone()))?;
    #[cfg(feature = "capture")]
    if fixture && session.input_trace.len() < 100 {
        session.input_trace.push(bytes);
    }
    Ok(())
}
#[tauri::command]
pub(super) async fn session_break(
    window: WebviewWindow,
    state: State<'_, Backend>,
    id: u64,
) -> Result<(), String> {
    main_only(&window)?;
    let (reply, received) = tokio::sync::oneshot::channel();
    {
        let sessions = lock(&state.sessions)?;
        let session = sessions.get(&id).ok_or("Connection no longer exists")?;
        let snapshot = session.live.snapshot();
        if snapshot.protocol != yuuterm_core::Protocol::Serial
            || !snapshot.connected
            || snapshot.finished
        {
            return Err("Break requires an open SERIAL session".into());
        }
        session.live.send(Command::Break(reply))?;
    }
    tokio::time::timeout(std::time::Duration::from_secs(5), received)
        .await
        .map_err(|_| "Break timed out".to_string())?
        .map_err(|_| "Serial connection closed".to_string())?
}
#[tauri::command]
pub(super) async fn session_statistics(
    window: WebviewWindow,
    state: State<'_, Backend>,
    id: u64,
    extras: Option<yuuterm_ssh::statistics::Extras>,
) -> Result<yuuterm_ssh::statistics::Sample, String> {
    main_only(&window)?;
    let (reply, received) = tokio::sync::oneshot::channel();
    {
        let sessions = lock(&state.sessions)?;
        let session = sessions.get(&id).ok_or("Connection no longer exists")?;
        let snapshot = session.live.snapshot();
        if snapshot.protocol != yuuterm_core::Protocol::Ssh
            || !snapshot.connected
            || snapshot.finished
        {
            return Err("Statistics require an active SSH session".into());
        }
        session
            .live
            .send(Command::Statistics(extras.unwrap_or_default(), reply))?;
    }
    tokio::time::timeout(std::time::Duration::from_secs(8), received)
        .await
        .map_err(|_| "Statistics timed out".to_string())?
        .map_err(|_| "Statistics connection closed".to_string())?
}
#[tauri::command]
pub(super) async fn session_processes(
    window: WebviewWindow,
    state: State<'_, Backend>,
    id: u64,
) -> Result<Vec<yuuterm_ssh::statistics::Process>, String> {
    main_only(&window)?;
    let (reply, received) = tokio::sync::oneshot::channel();
    {
        let sessions = lock(&state.sessions)?;
        let session = sessions.get(&id).ok_or("Connection no longer exists")?;
        let snapshot = session.live.snapshot();
        if snapshot.protocol != yuuterm_core::Protocol::Ssh
            || !snapshot.connected
            || snapshot.finished
        {
            return Err("Statistics require an active SSH session".into());
        }
        session.live.send(Command::Processes(reply))?;
    }
    tokio::time::timeout(std::time::Duration::from_secs(8), received)
        .await
        .map_err(|_| "Statistics timed out".to_string())?
        .map_err(|_| "Statistics connection closed".to_string())?
}
fn ssh_tools_send(state: &Backend, id: u64, command: Command) -> Result<(), String> {
    let sessions = lock(&state.sessions)?;
    let session = sessions.get(&id).ok_or("Connection no longer exists")?;
    let snapshot = session.live.snapshot();
    if snapshot.protocol != yuuterm_core::Protocol::Ssh || !snapshot.connected || snapshot.finished
    {
        return Err("Remote tools require an active SSH session".into());
    }
    session.live.send(command).map_err(String::from)
}
#[tauri::command]
pub(super) async fn ssh_tools_probe(
    window: WebviewWindow,
    state: State<'_, Backend>,
    id: u64,
) -> Result<yuuterm_ssh::tools::Probe, String> {
    main_only(&window)?;
    let (reply, received) = tokio::sync::oneshot::channel();
    ssh_tools_send(&state, id, Command::ToolsProbe(reply))?;
    tokio::time::timeout(std::time::Duration::from_secs(10), received)
        .await
        .map_err(|_| "Tools probe timed out".to_string())?
        .map_err(|_| "Tools connection closed".to_string())?
}
#[tauri::command]
pub(super) async fn ssh_folder_sizes(
    window: WebviewWindow,
    state: State<'_, Backend>,
    id: u64,
    path: String,
) -> Result<yuuterm_ssh::tools::FolderSizes, String> {
    main_only(&window)?;
    let (reply, received) = tokio::sync::oneshot::channel();
    ssh_tools_send(&state, id, Command::FolderSizes { path, reply })?;
    tokio::time::timeout(
        yuuterm_ssh::tools::SIZES_DEADLINE + std::time::Duration::from_secs(10),
        received,
    )
    .await
    .map_err(|_| "Folder sizes timed out".to_string())?
    .map_err(|_| "Tools connection closed".to_string())?
}
#[tauri::command]
pub(super) fn ssh_folder_sizes_cancel(
    window: WebviewWindow,
    state: State<Backend>,
    id: u64,
) -> Result<(), String> {
    main_only(&window)?;
    ssh_tools_send(&state, id, Command::CancelFolderSizes)
}

#[tauri::command]
pub(super) fn session_start(
    window: WebviewWindow,
    state: State<Backend>,
    profile_id: u64,
) -> Result<serde_json::Value, String> {
    main_only(&window)?;
    let profile = lock(&state.config)?
        .prefs
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .cloned()
        .ok_or("Session no longer exists")?;
    start_session(&window, &state, profile_id, profile, None)
}

/// Internal session key of an RDP bookmark's remote-tools SSH session. Below
/// 2^53 so the WebView can hold it as a number; never a bookmark ID.
pub(super) const RDP_TOOLS_KEY: u64 = 1 << 50;

#[tauri::command]
pub(super) fn rdp_tools_start(
    window: WebviewWindow,
    state: State<Backend>,
    profile_id: u64,
    automatic: Option<bool>,
) -> Result<serde_json::Value, String> {
    main_only(&window)?;
    let rdp = lock(&state.config)?
        .prefs
        .profiles
        .iter()
        .find(|p| p.id == profile_id && p.protocol == yuuterm_core::Protocol::Rdp)
        .cloned()
        .ok_or("RDP session no longer exists")?;
    let (key, ssh, owner) = tools_session(rdp);
    if automatic == Some(true) && tools_need_prompt(&state, &ssh, &owner)? {
        return Ok(serde_json::Value::Null);
    }
    let mut started = start_session(&window, &state, key, ssh, Some(owner))?;
    started["profileId"] = key.into();
    Ok(started)
}

fn tools_session(rdp: Profile) -> (u64, Profile, Profile) {
    let key = RDP_TOOLS_KEY | rdp.id;
    let ssh = tools_profile(&rdp, key);
    let owner = ssh_gateways::tools_credential_owner(&rdp).unwrap_or(rdp);
    (key, ssh, owner)
}

#[tauri::command]
pub(super) async fn key_passphrase(
    window: WebviewWindow,
    state: State<'_, Backend>,
    profile_id: u64,
    tools: bool,
) -> Result<bool, String> {
    main_only(&window)?;
    let (key, session, route, mut steps) = key_route(&state, profile_id, tools)?;
    lock(&state.passphrases)?.remove(&key);
    let mut unlocked = ssh_gateways::Passphrases::new();
    let mut retry = false;
    loop {
        let accepted = unlocked.keys().cloned().collect();
        let (checked, locked) = blocking(move || {
            let locked = ssh_gateways::locked_key(&steps, &accepted)?;
            Ok((steps, locked))
        })
        .await?;
        steps = checked;
        let Some(locked) = locked else {
            if !unlocked.is_empty() {
                lock(&state.passphrases)?.insert(key, unlocked);
            }
            return Ok(true);
        };
        let step = &steps[locked];
        let caption = match &step.gateway {
            None => session.clone(),
            Some(hop) => format!(
                "{session} · Gateway {}: {}",
                hop.index + 1,
                if hop.source_profile_id.is_some() {
                    &step.account.name
                } else {
                    &hop.hop.host
                }
            ),
        };
        let file = std::path::Path::new(&step.file)
            .file_name()
            .map_or_else(|| step.file.clone(), |n| n.to_string_lossy().into_owned());
        let remember = steps
            .iter()
            .any(|s| s.file == step.file && !s.account.temporary);
        let refused = credentials::take_refused(step.account.id);
        let Some(answer) = credentials::ask(
            &window,
            caption,
            format!("Passphrase for {file}"),
            credentials::dialog::Kind::Key,
            remember,
            if retry || refused {
                "Wrong passphrase. Try again.".into()
            } else {
                String::new()
            },
        )
        .await?
        else {
            return Ok(false);
        };
        let passphrase =
            zeroize::Zeroizing::new(answer.secret.expose_for_authentication().to_owned());
        let remember = answer.save;
        let (checked, accepted, identities) = blocking(move || {
            let file = &steps[locked].file;
            let mut identities = Vec::new();
            if !yuuterm_ssh::key_file::unlocks(file, &passphrase).map_err(|e| format!("{e:#}"))? {
                return Ok((steps, None, identities));
            }
            if remember {
                let secret = credentials::Secret::new(passphrase.as_bytes().to_vec())?;
                let mut saved = std::collections::BTreeSet::new();
                for (index, step) in steps.iter().enumerate() {
                    if step.file == *file
                        && !step.account.temporary
                        && saved.insert(step.account.id)
                        && let Some(identity) = credentials::remember(&step.account, "", &secret)?.1
                    {
                        identities.push((index, identity));
                    }
                }
            }
            Ok((steps, Some(passphrase), identities))
        })
        .await?;
        steps = checked;
        let Some(accepted) = accepted else {
            retry = true;
            continue;
        };
        retry = false;
        for (index, identity) in identities {
            if let Err(e) =
                ssh_gateways::persist_key_identity(&state, &route, &steps[index], &identity)
            {
                eprintln!("ssh: saved-passphrase identity not persisted: {e}");
            }
        }
        unlocked.insert(steps[locked].file.clone(), accepted);
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
}

fn key_route(
    state: &Backend,
    profile_id: u64,
    tools: bool,
) -> Result<(u64, String, Profile, Vec<ssh_gateways::KeyStep>), String> {
    let profiles = lock(&state.config)?.prefs.profiles.clone();
    let profile = profiles
        .iter()
        .find(|p| p.id == profile_id)
        .cloned()
        .ok_or("Session no longer exists")?;
    let session = profile.name.clone();
    let (key, route, owner) = if tools {
        tools_session(profile)
    } else {
        (profile_id, profile.clone(), profile)
    };
    let target = (route.protocol == yuuterm_core::Protocol::Ssh
        && route.ssh.auth == yuuterm_core::SshAuth::KeyFile)
        .then(|| key_passphrase_owner(&route, &owner));
    let steps = ssh_gateways::key_steps(&route, target, &profiles)?;
    Ok((key, session, route, steps))
}

fn tools_need_prompt(state: &Backend, ssh: &Profile, owner: &Profile) -> Result<bool, String> {
    let profiles = lock(&state.config)?.prefs.profiles.clone();
    if ssh_gateways::route_needs_prompt(ssh, &profiles)? {
        return Ok(true);
    }
    Ok(match ssh.ssh.auth {
        yuuterm_core::SshAuth::Password => !credentials::has_saved(owner)?,
        yuuterm_core::SshAuth::KeyFile => {
            yuuterm_ssh::key_file::encrypted(&ssh.ssh.key_file)
                && !credentials::has_saved(&key_passphrase_owner(ssh, owner))?
        }
        yuuterm_core::SshAuth::WindowsAgent => false,
    })
}

fn key_passphrase_owner(ssh: &Profile, owner: &Profile) -> Profile {
    Profile {
        protocol: yuuterm_core::Protocol::Ssh,
        ssh: ssh.ssh.clone(),
        ..owner.clone()
    }
}

fn tools_profile(rdp: &Profile, key: u64) -> Profile {
    Profile {
        id: key,
        name: format!("{} tools", rdp.name),
        protocol: yuuterm_core::Protocol::Ssh,
        host: rdp.host.clone(),
        proxy: rdp.proxy.clone(),
        gateways: rdp.gateways.clone(),
        port: rdp.rdp.tools_port,
        username: if rdp.rdp.tools_username.is_empty() {
            rdp.username.clone()
        } else {
            rdp.rdp.tools_username.clone()
        },
        ssh: yuuterm_core::SshSettings {
            auth: match rdp.rdp.tools_sign_in {
                yuuterm_core::RdpToolsSignIn::Password => yuuterm_core::SshAuth::Password,
                yuuterm_core::RdpToolsSignIn::Agent => yuuterm_core::SshAuth::WindowsAgent,
                yuuterm_core::RdpToolsSignIn::KeyFile => yuuterm_core::SshAuth::KeyFile,
            },
            key_file: rdp.rdp.tools_key_file.clone(),
            remote_command: Some("powershell.exe -NoLogo"),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Starts an SSH/TELNET/SERIAL session under `key`. Password sign-in uses the
/// saved password of `owner` (the bookmark the password belongs to; the session
/// profile itself when None) or the native prompt.
fn start_session(
    window: &WebviewWindow,
    state: &Backend,
    profile_id: u64,
    mut profile: Profile,
    owner: Option<Profile>,
) -> Result<serde_json::Value, String> {
    crate::wireguard::require(owner.as_ref().unwrap_or(&profile))?;
    let accepted = lock(&state.passphrases)?
        .remove(&profile_id)
        .unwrap_or_default();
    if lock(&state.sessions)?
        .values()
        .any(|s| s.profile_id == profile_id && !s.live.snapshot().finished)
    {
        return Err("This bookmark already has a connection".into());
    }
    // Password sign-in: saved password or the native YuuTerm prompt. The prompt
    // is modal and runs other IPC inside it, so no application lock is held.
    // SSH gateways sign in first, in connection order, before any network I/O.
    let (hops, saved_gateway_passwords) = if matches!(
        profile.protocol,
        yuuterm_core::Protocol::Ssh | yuuterm_core::Protocol::Telnet
    ) {
        ssh_gateways::sign_in(
            window.hwnd().map_err(|e| e.to_string())?,
            state,
            &profile,
            &accepted,
        )?
    } else {
        Default::default()
    };
    let mut password = None;
    let mut saved_password = None;
    let owner = owner.unwrap_or_else(|| profile.clone());
    if profile.protocol == yuuterm_core::Protocol::Ssh
        && profile.ssh.auth == yuuterm_core::SshAuth::Password
    {
        let parent = window.hwnd().map_err(|e| e.to_string())?;
        let caption = format!("{} · SSH", profile.name);
        let default_port = owner.protocol.default_port();
        let resolved = credentials::resolve(parent, &owner, &caption, default_port)?
            .ok_or("Sign-in cancelled; nothing was sent")?;
        if let Some(identity) = &resolved.new_identity
            && let Err(e) = ssh_gateways::persist_login_id(state, &owner, identity)
        {
            eprintln!("ssh: saved-password identity not persisted: {e}");
        }
        // Sign in as the account entered in (or saved from) the prompt, like
        // RDP; the bookmark's user name is only the prefill.
        profile.username = resolved.username.clone();
        password = Some(zeroize::Zeroizing::new(
            resolved.secret.expose_for_authentication().to_owned(),
        ));
        saved_password = resolved.saved.map(|target| ssh_gateways::SavedPassword {
            target,
            owner: owner.id,
        });
    } else if profile.protocol == yuuterm_core::Protocol::Ssh
        && profile.ssh.auth == yuuterm_core::SshAuth::KeyFile
        && yuuterm_ssh::key_file::encrypted(&profile.ssh.key_file)
    {
        let keyed = key_passphrase_owner(&profile, &owner);
        let (passphrase, saved) =
            ssh_gateways::key_passphrase(&keyed, &profile.ssh.key_file, &accepted)?;
        password = Some(passphrase);
        saved_password = saved;
    }
    let mut sessions = lock(&state.sessions)?;
    if sessions
        .values()
        .any(|s| s.profile_id == profile_id && !s.live.snapshot().finished)
    {
        return Err("This bookmark already has a connection".into());
    }
    sessions.retain(|_, s| s.profile_id != profile_id);
    let file_origin = file_ui::Origin::from_profile(&profile);
    let logging = profile.logging.clone();
    let telnet_line_editing =
        profile.protocol == yuuterm_core::Protocol::Telnet && profile.telnet.local_line_editing;
    let log_name = profile.name.clone();
    let documents_override = if cfg!(feature = "capture") && lock(&state.config)?.fixture {
        std::env::var_os("YUUTERM_CAPTURE_PROFILE")
            .map(std::path::PathBuf::from)
            .and_then(|p| p.parent().map(|parent| parent.join("Documents")))
    } else {
        None
    };
    let wake = Arc::new(tokio::sync::Notify::new());
    let popout = popout::Popout::default();
    let (signal, popout_signal) = (wake.clone(), popout.wake.clone());
    let (live, output) = state
        .engine
        .connect_streaming_via(
            profile,
            hops,
            Arc::new(move || {
                signal.notify_one();
                popout_signal.notify_one();
            }),
            password,
        )
        .map_err(|e| e.to_string())?;
    let id = live.id;
    let protocol = live.snapshot().protocol;
    #[cfg(feature = "capture")]
    if std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() == Ok("performance")
        && lock(&state.config)?.fixture
    {
        startup_timing::observe(
            state.startup_origin,
            profile_id,
            live.subscribe_snapshot(),
            state.startup_timings.clone(),
        );
    }
    sessions.insert(
        id,
        Session {
            profile_id,
            file_origin,
            live,
            output,
            wake,
            first: true,
            last_files: None,
            file_busy: Arc::new(Mutex::new(None)),
            delete_busy: Arc::new(Mutex::new(None)),
            output_log: logging.enabled.then(|| {
                output_log::OutputLog::automatic(log_name, logging, documents_override, id)
            }),
            saved_password,
            saved_gateway_passwords,
            popout,
            #[cfg(feature = "capture")]
            input_trace: Vec::new(),
        },
    );
    Ok(
        serde_json::json!({"id": id, "protocol": protocol, "telnetLineEditing": telnet_line_editing}),
    )
}
#[tauri::command]
pub(super) async fn session_poll(
    window: WebviewWindow,
    state: State<'_, Backend>,
    id: u64,
    wait_ms: Option<u64>,
) -> Result<Poll, String> {
    main_only(&window)?;
    let wait = wait_ms.unwrap_or(0);
    if wait > 250 {
        return Err("Terminal poll wait must be 0–250 ms".into());
    }
    let wake = lock(&state.sessions)?
        .get(&id)
        .ok_or("Connection no longer exists")?
        .wake
        .clone();
    // Register before inspecting state/output. notify_one retains a permit if
    // data arrives before this future is polled; no empty-check/wait race.
    let notified = wake.notified();
    let first = drain_poll(&state, id)?;
    if wait == 0 || first.meta.is_some() || first.reports.is_some() || !first.chunks.is_empty() {
        return Ok(first);
    }
    // Never hold a session/config mutex while waiting. The deadline also bounds
    // shutdown and status latency if an auxiliary worker misses a notification.
    let _ = tokio::time::timeout(std::time::Duration::from_millis(wait), notified).await;
    drain_poll(&state, id)
}
fn drain_poll(state: &Backend, id: u64) -> Result<Poll, String> {
    let mut sessions = lock(&state.sessions)?;
    let s = sessions.get_mut(&id).ok_or("Connection no longer exists")?;
    let meta = if s.first || s.live.has_changes() {
        s.first = false;
        let snapshot = s.live.changed_snapshot();
        let files_changed = s
            .last_files
            .as_ref()
            .is_none_or(|f| !Arc::ptr_eq(f, &snapshot.files));
        let files = files_changed.then(|| snapshot.files.as_ref().clone());
        s.last_files = Some(snapshot.files.clone());
        Some(meta(snapshot, files))
    } else {
        None
    };
    let popped = s.popout.window.is_some();
    let chunks = if popped { Vec::new() } else { take_output(s) };
    if s.live.snapshot().finished
        && s.output.is_empty()
        && let Some(log) = &mut s.output_log
    {
        log.stop();
    }
    let snapshot = s.live.snapshot();
    if snapshot.password_rejected
        && let Some(saved) = ssh_gateways::take_refused(
            snapshot.rejected_gateway,
            &mut s.saved_password,
            &mut s.saved_gateway_passwords,
        )
    {
        // Never retry a refused password: forget it; the next prompt says why.
        let _ = credentials::forget(&saved.target);
        credentials::mark_refused(saved.owner);
    }
    Ok(Poll {
        meta,
        chunks,
        more: !popped && !s.output.is_empty(),
        logging: s.output_log.as_ref().map(|l| l.status()),
        popped,
        reports: s.popout.reports.take(),
    })
}
/// Up to two output chunks for whichever window shows the terminal; every
/// chunk is logged exactly once.
pub(super) fn take_output(s: &mut Session) -> Vec<Vec<u8>> {
    let mut chunks = Vec::new();
    for _ in 0..2 {
        match s.output.try_recv() {
            Ok(bytes) => {
                if let Some(log) = &mut s.output_log {
                    log.record(&bytes);
                }
                chunks.push(bytes);
            }
            Err(_) => break,
        }
    }
    chunks
}
pub(super) fn meta(s: Snapshot, files: Option<Vec<FileEntry>>) -> SessionMeta {
    SessionMeta {
        protocol: s.protocol,
        endpoint: s.endpoint,
        status: s.status,
        connected: s.connected,
        finished: s.finished,
        password_rejected: s.password_rejected,
        trust: s.trust,
        path: s.path,
        files_status: s.files_status,
        sftp_waiting: s.sftp_waiting,
        files_admin: s.files_admin,
        connection_lost: s.connection_lost,
        files,
    }
}
#[tauri::command]
pub(super) fn session_input(
    window: WebviewWindow,
    state: State<Backend>,
    id: u64,
    bytes: Vec<u8>,
) -> Result<(), String> {
    main_only(&window)?;
    send_input(&state, id, bytes)
}
pub(super) fn send_input(state: &Backend, id: u64, bytes: Vec<u8>) -> Result<(), String> {
    let mut sessions = lock(&state.sessions)?;
    let s = sessions.get_mut(&id).ok_or("Connection no longer exists")?;
    if !s.live.snapshot().connected {
        return Err("Connection is not active; input discarded".into());
    }
    s.live
        .send(Command::Input(bytes.clone()))
        .map_err(String::from)?;
    #[cfg(feature = "capture")]
    if lock(&state.config)?.fixture && s.input_trace.len() < 100 {
        s.input_trace.push(bytes);
    }
    Ok(())
}

#[tauri::command]
pub(super) fn session_resize(
    window: WebviewWindow,
    state: State<Backend>,
    id: u64,
    rows: u16,
    cols: u16,
) -> Result<(), String> {
    main_only(&window)?;
    lock(&state.sessions)?
        .get(&id)
        .ok_or("Connection no longer exists")?
        .live
        .send(Command::Resize { rows, cols })
        .map_err(String::from)
}
#[tauri::command]
pub(super) async fn session_browse(
    window: WebviewWindow,
    state: State<'_, Backend>,
    id: u64,
    path: String,
) -> Result<String, String> {
    main_only(&window)?;
    let files = {
        let sessions = lock(&state.sessions)?;
        let s = sessions.get(&id).ok_or("Connection no longer exists")?;
        if !s.live.snapshot().connected {
            return Err("Connection is not active".into());
        }
        s.live.files()
    };
    files.browse(path).await
}
#[tauri::command]
pub(super) fn session_trust(
    window: WebviewWindow,
    state: State<Backend>,
    id: u64,
    accept: bool,
) -> Result<(), String> {
    main_only(&window)?;
    lock(&state.sessions)?
        .get(&id)
        .ok_or("Connection no longer exists")?
        .live
        .trust(accept);
    Ok(())
}
#[tauri::command]
pub(super) fn session_disconnect(
    window: WebviewWindow,
    state: State<Backend>,
    id: u64,
) -> Result<(), String> {
    main_only(&window)?;
    lock(&state.sessions)?
        .get(&id)
        .ok_or("Connection no longer exists")?
        .live
        .disconnect();
    Ok(())
}
#[tauri::command]
pub(super) fn session_close(
    window: WebviewWindow,
    state: State<Backend>,
    id: u64,
) -> Result<(), String> {
    main_only(&window)?;
    let removed = lock(&state.sessions)?.remove(&id);
    file_ui::transfers::discard_session(id);
    popout::close_for(window.app_handle(), removed.and_then(|s| s.popout.window));
    Ok(())
}

#[test]
fn remote_tools_use_the_saved_ssh_port_and_route() {
    let mut rdp = Profile {
        host: "desktop.invalid".into(),
        protocol: yuuterm_core::Protocol::Rdp,
        port: 3389,
        ..Default::default()
    };
    rdp.rdp.tools_port = 2222;
    rdp.gateways
        .push(yuuterm_core::Gateway::Saved { profile_id: 17 });
    let tools = tools_profile(&rdp, RDP_TOOLS_KEY);
    assert_eq!(tools.port, 2222);
    assert_eq!(tools.host, rdp.host);
    assert_eq!(tools.gateways.len(), 1);
}

#[test]
fn remote_tools_use_their_own_account_when_set() {
    let mut rdp = Profile {
        host: "desktop.invalid".into(),
        protocol: yuuterm_core::Protocol::Rdp,
        username: "LAB\\user".into(),
        ..Default::default()
    };
    assert_eq!(tools_profile(&rdp, RDP_TOOLS_KEY).username, "LAB\\user");
    rdp.rdp.tools_username = "admin".into();
    assert_eq!(tools_profile(&rdp, RDP_TOOLS_KEY).username, "admin");
    rdp.rdp.tools_sign_in = yuuterm_core::RdpToolsSignIn::Agent;
    assert_eq!(tools_profile(&rdp, RDP_TOOLS_KEY).username, "admin");
    assert!(ssh_gateways::tools_credential_owner(&rdp).is_none());
}
