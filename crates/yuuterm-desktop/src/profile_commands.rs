use super::{Backend, credentials, lock, main_only, rdp, ssh_gateways, ssh_options};
use tauri::{State, WebviewWindow};
use yuuterm_core::{
    Profile,
    config::{self, Preferences},
};

pub(super) fn persist_credential_id(
    state: &Backend,
    profile_id: u64,
    identity: &str,
) -> Result<(), String> {
    persist_credential_id_checked(state, profile_id, identity, None)
}

pub(super) fn persist_credential_id_checked(
    state: &Backend,
    profile_id: u64,
    identity: &str,
    expected: Option<&Profile>,
) -> Result<(), String> {
    let mut c = lock(&state.config)?;
    let mut candidate = c.prefs.clone();
    let profile = candidate
        .profiles
        .iter_mut()
        .find(|p| p.id == profile_id)
        .ok_or("Session no longer exists")?;
    if let Some(expected) = expected
        && (!credentials::same_destination(profile, expected)
            || profile.credential_id != expected.credential_id
            || profile.temporary != expected.temporary)
    {
        return Err("Session changed during sign-in; reconnect to sign in".into());
    }
    profile.credential_id = identity.to_owned();
    candidate.validate()?;
    if c.can_save {
        config::save(&candidate)?;
    }
    c.prefs = candidate;
    Ok(())
}

#[tauri::command]
pub(super) async fn pick_key_file(window: WebviewWindow) -> Result<Option<String>, String> {
    main_only(&window)?;
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_title("Choose a private-key file");
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let ssh = std::path::Path::new(&home).join(".ssh");
        if ssh.is_dir() {
            dialog = dialog.set_directory(ssh);
        }
    }
    Ok(dialog
        .pick_file()
        .await
        .map(|f| f.path().to_string_lossy().into_owned()))
}

#[tauri::command]
pub(super) async fn forget_saved_password(
    window: WebviewWindow,
    state: State<'_, Backend>,
    profile_id: u64,
) -> Result<Preferences, String> {
    main_only(&window)?;
    let profile = lock(&state.config)?
        .prefs
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .cloned()
        .ok_or("Session no longer exists")?;
    let previous = profile.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(tools) = ssh_gateways::tools_credential_owner(&profile) {
            rdp::forget_password(&tools)?;
        }
        rdp::forget_password(&profile)
    })
    .await
    .map_err(|e| e.to_string())??;
    let mut c = lock(&state.config)?;
    let mut candidate = c.prefs.clone();
    if let Some(p) = candidate.profiles.iter_mut().find(|p| p.id == profile_id)
        && credentials::same_destination(p, &previous)
        && p.credential_id == previous.credential_id
    {
        p.credential_id.clear();
    }
    if let Some(p) = candidate.profiles.iter_mut().find(|p| p.id == profile_id)
        && p.rdp.tools_credential_id == previous.rdp.tools_credential_id
    {
        p.rdp.tools_credential_id.clear();
    }
    if c.can_save {
        config::save(&candidate)?;
    }
    c.prefs = candidate.clone();
    Ok(candidate)
}

#[tauri::command]
pub(super) fn delete_profile(
    window: WebviewWindow,
    state: State<Backend>,
    profile_id: u64,
    detach: Option<bool>,
) -> Result<Preferences, String> {
    main_only(&window)?;
    if lock(&state.sessions)?
        .values()
        .any(|s| s.profile_id == profile_id && !s.live.snapshot().finished)
    {
        return Err("Disconnect the session before deleting it".into());
    }
    let mut c = lock(&state.config)?;
    let capture_only = cfg!(feature = "capture") && c.fixture;
    let profile = c
        .prefs
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .cloned()
        .ok_or("Session no longer exists")?;
    if !c.can_save && !capture_only && !profile.temporary {
        return Err("Settings saving is disabled".into());
    }
    let candidate = yuuterm_core::session_actions::remove_detaching(
        &c.prefs,
        &[profile_id],
        detach.unwrap_or(false),
    )?;
    if !capture_only && c.can_save {
        config::save(&candidate)?;
    }
    c.prefs = candidate.clone();
    drop(c);
    // The bookmark is gone; its saved passwords must not outlive it.
    ssh_gateways::forget_passwords(&profile);
    Ok(candidate)
}
#[tauri::command]
pub(super) fn duplicate_profile(
    window: WebviewWindow,
    state: State<Backend>,
    profile_id: u64,
) -> Result<Preferences, String> {
    main_only(&window)?;
    let mut c = lock(&state.config)?;
    // Capture fixtures are isolated in-memory profiles, never the user's store.
    let capture_only = cfg!(feature = "capture") && c.fixture;
    if !c.can_save && !capture_only {
        return Err("Settings saving is disabled".into());
    }
    let candidate = c.prefs.with_duplicate(profile_id)?;
    if !capture_only {
        config::save(&candidate)?;
    }
    c.prefs = candidate.clone();
    Ok(candidate)
}
pub(super) fn carry_credentials(old: &Profile, new: &mut Profile) -> Vec<Profile> {
    let mut forget = Vec::new();
    new.credential_id = old.credential_id.clone();
    if !credentials::same_destination(old, new) {
        // A changed destination or account never reuses the old password.
        forget.push(old.clone());
        new.credential_id.clear();
    }
    forget.extend(ssh_gateways::carry_gateway_credentials(old, new));
    forget.extend(ssh_gateways::carry_tools_credential(old, new));
    forget
}
/// The validated settings after saving `profile`, and the credential views of
/// saved passwords that the new settings no longer use (forget them only after
/// the save succeeded). Saved-password identities stay backend-owned.
pub(super) fn plan_profile_save(
    prefs: &Preferences,
    mut profile: Profile,
) -> Result<(Preferences, Vec<Profile>), String> {
    profile.validate()?;
    let mut candidate = prefs.clone();
    let mut forget = Vec::new();
    if profile.id == 0 {
        profile.credential_id.clear();
        ssh_gateways::carry_gateway_credentials(&Profile::default(), &mut profile);
        ssh_gateways::carry_tools_credential(&Profile::default(), &mut profile);
        profile.id = candidate
            .profiles
            .iter()
            .map(|p| p.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("Session ID limit reached")?;
        candidate.profiles.push(profile);
    } else {
        let old = candidate
            .profiles
            .iter_mut()
            .find(|p| p.id == profile.id)
            .ok_or("Session no longer exists")?;
        forget.extend(carry_credentials(old, &mut profile));
        *old = profile;
    }
    candidate.validate()?;
    Ok((candidate, forget))
}
#[tauri::command]
pub(super) fn save_profile(
    window: WebviewWindow,
    state: State<Backend>,
    profile: Profile,
) -> Result<Preferences, String> {
    main_only(&window)?;
    let mut c = lock(&state.config)?;
    let capture_only = cfg!(feature = "capture") && c.fixture;
    // Quick-connect sessions live in memory only, so they work without saving.
    if !c.can_save && !capture_only && !profile.temporary {
        return Err("Settings saving is disabled; the original file is preserved".into());
    }
    let (candidate, forget) = plan_profile_save(&c.prefs, profile)?;
    if !capture_only && c.can_save {
        config::save(&candidate)?;
    }
    c.prefs = candidate.clone();
    drop(c);
    // Only after the new settings are in place: a refused save keeps every
    // saved password (target and gateway hops).
    for old in forget {
        let _ = rdp::forget_password(&old);
    }
    Ok(candidate)
}
#[tauri::command]
pub(super) fn set_tab_style(
    window: WebviewWindow,
    state: State<Backend>,
    profile_id: u64,
    style: yuuterm_core::TabStyle,
) -> Result<Preferences, String> {
    main_only(&window)?;
    let mut c = lock(&state.config)?;
    let mut candidate = c.prefs.clone();
    let p = candidate
        .profiles
        .iter_mut()
        .find(|p| p.id == profile_id)
        .ok_or("Session no longer exists")?;
    p.tab = (style != Default::default()).then_some(style);
    if !p.temporary && !(cfg!(feature = "capture") && c.fixture) {
        if !c.can_save {
            return Err("Settings saving is disabled".into());
        }
        config::save(&candidate)?;
    }
    c.prefs = candidate.clone();
    Ok(candidate)
}
#[tauri::command]
pub(super) fn change_group(
    window: WebviewWindow,
    state: State<Backend>,
    group: String,
    new_name: Option<String>,
) -> Result<Preferences, String> {
    main_only(&window)?;
    let mut c = lock(&state.config)?;
    let capture_only = cfg!(feature = "capture") && c.fixture;
    if !c.can_save && !capture_only {
        return Err("Settings saving is disabled".into());
    }
    let candidate = c.prefs.with_group_change(&group, new_name.as_deref())?;
    if !capture_only {
        config::save(&candidate)?;
    }
    c.prefs = candidate.clone();
    Ok(candidate)
}
#[tauri::command]
#[allow(clippy::too_many_arguments)] // Preserve named IPC fields used by existing clients.
pub(super) fn save_appearance(
    window: WebviewWindow,
    state: State<Backend>,
    mocha: bool,
    theme: Option<String>,
    font_size: f32,
    font_family: String,
    scrollback_lines: Option<u32>,
    cursor_style: Option<config::CursorStyle>,
    steady_cursor: Option<bool>,
    highlighting: config::Highlighting,
    statistics: config::StatisticsSettings,
    local_shell: Option<yuuterm_core::LocalShell>,
    update_check: Option<bool>,
    ssh_commands: Option<Vec<config::CommandCategory>>,
    rdp_commands: Option<Vec<config::CommandCategory>>,
    behavior: Option<config::Behavior>,
) -> Result<Preferences, String> {
    main_only(&window)?;
    let mut c = lock(&state.config)?;
    let capture_only = cfg!(feature = "capture") && c.fixture;
    if !c.can_save && !capture_only {
        return Err("Settings saving is disabled".into());
    }
    let mut candidate = c.prefs.clone();
    candidate.mocha = mocha;
    if let Some(theme) = theme {
        candidate.theme = theme;
    }
    candidate.font_size = font_size;
    candidate.font_family = font_family;
    if let Some(lines) = scrollback_lines {
        candidate.scrollback_lines = lines;
    }
    if let Some(style) = cursor_style {
        candidate.cursor_style = style;
    }
    if let Some(steady) = steady_cursor {
        candidate.steady_cursor = steady;
    }
    candidate.highlighting = highlighting;
    candidate.statistics = statistics;
    if let Some(shell) = local_shell {
        candidate.local_shell = shell;
    }
    if let Some(enabled) = update_check {
        candidate.update_check = enabled;
    }
    if let Some(layout) = ssh_commands {
        candidate.ssh_commands = layout;
    }
    if let Some(layout) = rdp_commands {
        candidate.rdp_commands = layout;
    }
    if let Some(behavior) = behavior {
        candidate.behavior = behavior;
    }
    candidate.validate()?;
    if !capture_only {
        config::save(&candidate)?;
    }
    credentials::dialog::apply_theme(&candidate);
    state.engine.set_options(ssh_options(&candidate.behavior));
    c.prefs = candidate.clone();
    drop(c);
    super::ai_access::apply(
        tauri::Manager::app_handle(&window),
        candidate.behavior.ai_access,
    );
    Ok(candidate)
}
