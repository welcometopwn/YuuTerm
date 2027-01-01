//! SSH gateway sign-in for a connection: resolve references, ask
//! for gateway passwords with the native prompt and remember which saved
//! password belongs to which hop.
use crate::{Backend, credentials, lock, persist_credential_id};
use windows::Win32::Foundation::HWND;
use yuuterm_core::{ManualGateway, Profile, Protocol, SshAuth};
use yuuterm_ssh::{Hop, Zeroizing};

/// A saved password used for one sign-in, and the bookmark whose next prompt
/// says it was refused.
pub(crate) struct SavedPassword {
    pub target: credentials::Target,
    pub owner: u64,
}

pub(crate) type Passphrases = std::collections::BTreeMap<String, Zeroizing<String>>;

pub(crate) struct KeyStep {
    pub account: Profile,
    pub file: String,
    pub gateway: Option<yuuterm_core::ResolvedGateway>,
}

pub(crate) fn key_steps(
    route: &Profile,
    target: Option<Profile>,
    profiles: &[Profile],
) -> Result<Vec<KeyStep>, String> {
    let mut steps = Vec::new();
    for hop in yuuterm_core::resolve_gateways(route, profiles)? {
        if hop.hop.auth == SshAuth::KeyFile {
            steps.push(KeyStep {
                account: hop_account(route, profiles, &hop)?,
                file: hop.hop.key_file.clone(),
                gateway: Some(hop),
            });
        }
    }
    if let Some(account) = target {
        steps.push(KeyStep {
            file: account.ssh.key_file.clone(),
            account,
            gateway: None,
        });
    }
    Ok(steps)
}

pub(crate) fn locked_key(
    steps: &[KeyStep],
    accepted: &std::collections::BTreeSet<String>,
) -> Result<Option<usize>, String> {
    for (index, step) in steps.iter().enumerate() {
        if !accepted.contains(&step.file)
            && yuuterm_ssh::key_file::encrypted(&step.file)
            && credentials::saved_credential(&step.account, false)?.is_none()
        {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

pub(crate) fn key_passphrase(
    account: &Profile,
    file: &str,
    accepted: &Passphrases,
) -> Result<(Zeroizing<String>, Option<SavedPassword>), String> {
    if let Some(passphrase) = accepted.get(file) {
        return Ok((passphrase.clone(), None));
    }
    let saved = credentials::saved_credential(account, false)?
        .ok_or("Enter the key passphrase to connect")?;
    Ok((
        Zeroizing::new(saved.secret.expose_for_authentication().to_owned()),
        saved.saved.map(|target| SavedPassword {
            target,
            owner: account.id,
        }),
    ))
}

pub(crate) fn persist_key_identity(
    state: &Backend,
    route: &Profile,
    step: &KeyStep,
    identity: &str,
) -> Result<(), String> {
    match &step.gateway {
        None => persist_login_id(state, &step.account, identity),
        Some(hop) => persist_hop_identity(state, route, hop, identity),
    }
}

fn persist_hop_identity(
    state: &Backend,
    route: &Profile,
    hop: &yuuterm_core::ResolvedGateway,
    identity: &str,
) -> Result<(), String> {
    match hop.source_profile_id {
        Some(id) => persist_credential_id(state, id, identity),
        None => persist_gateway_credential_id(
            state,
            route.id & !crate::session_commands::RDP_TOOLS_KEY,
            hop.index,
            identity,
        ),
    }
}

/// Credential-store view of a manual hop. The ID stays stable per bookmark
/// and position, is never a bookmark ID and never crosses IPC.
pub(crate) fn gateway_credential_owner(
    owner: &Profile,
    index: usize,
    hop: &ManualGateway,
) -> Profile {
    let mut p = Profile {
        id: (1 << 56)
            | ((index as u64) << 48)
            | (owner.id & !crate::session_commands::RDP_TOOLS_KEY),
        // Fixed and short: names are not part of the credential binding, and a
        // long bookmark name must not push this view past validation.
        name: format!("SSH gateway {}", index + 1),
        temporary: owner.temporary,
        protocol: Protocol::Ssh,
        host: hop.host.clone(),
        port: hop.port,
        username: hop.username.clone(),
        credential_id: hop.credential_id.clone(),
        ..Default::default()
    };
    if hop.auth == SshAuth::KeyFile {
        p.ssh.auth = SshAuth::KeyFile;
        p.ssh.key_file = hop.key_file.clone();
    } else {
        p.ssh.auth = SshAuth::Password;
    }
    p
}

const TOOLS_LOGIN: u64 = 1 << 57;

pub(crate) fn tools_credential_owner(rdp: &Profile) -> Option<Profile> {
    if rdp.protocol != Protocol::Rdp || !rdp.rdp.separate_tools_login() {
        return None;
    }
    let mut p = Profile {
        id: TOOLS_LOGIN | rdp.id,
        name: "Remote tools".into(),
        temporary: rdp.temporary,
        protocol: Protocol::Ssh,
        host: rdp.host.clone(),
        port: rdp.rdp.tools_port,
        username: rdp.rdp.tools_username.clone(),
        credential_id: rdp.rdp.tools_credential_id.clone(),
        ..Default::default()
    };
    p.ssh.auth = SshAuth::Password;
    Some(p)
}

pub(crate) fn carry_tools_credential(old: &Profile, new: &mut Profile) -> Option<Profile> {
    new.rdp.tools_credential_id.clear();
    let before = tools_credential_owner(old).filter(|p| !p.credential_id.is_empty())?;
    if credentials::same_vpn(old, new)
        && tools_credential_owner(new).is_some_and(|p| credentials::same_destination(&before, &p))
    {
        new.rdp.tools_credential_id = before.credential_id;
        return None;
    }
    Some(before)
}

pub(crate) fn persist_login_id(
    state: &Backend,
    owner: &Profile,
    identity: &str,
) -> Result<(), String> {
    if owner.protocol != Protocol::Ssh || owner.id & TOOLS_LOGIN == 0 {
        return persist_credential_id(state, owner.id, identity);
    }
    let mut c = lock(&state.config)?;
    let mut candidate = c.prefs.clone();
    let profile = candidate
        .profiles
        .iter_mut()
        .find(|p| {
            tools_credential_owner(p)
                .is_some_and(|p| p.id == owner.id && credentials::same_destination(&p, owner))
        })
        .ok_or("Session changed during sign-in; reconnect to sign in")?;
    profile.rdp.tools_credential_id = identity.to_owned();
    candidate.validate()?;
    if c.can_save {
        crate::config::save(&candidate)?;
    }
    c.prefs = candidate;
    Ok(())
}

fn hop_account(
    owner: &Profile,
    profiles: &[Profile],
    hop: &yuuterm_core::ResolvedGateway,
) -> Result<Profile, String> {
    match hop.source_profile_id {
        Some(id) => profiles
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .ok_or("Gateway session no longer exists".into()),
        None => Ok(gateway_credential_owner(owner, hop.index, &hop.hop)),
    }
}

pub(crate) fn route_needs_prompt(owner: &Profile, profiles: &[Profile]) -> Result<bool, String> {
    if owner.proxy.as_ref().is_some_and(|p| p.authenticate) {
        return Ok(true);
    }
    for hop in yuuterm_core::resolve_gateways(owner, profiles)? {
        let secret = match hop.hop.auth {
            SshAuth::Password => true,
            SshAuth::KeyFile => yuuterm_ssh::key_file::encrypted(&hop.hop.key_file),
            SshAuth::WindowsAgent => false,
        };
        if secret && !credentials::has_saved(&hop_account(owner, profiles, &hop)?)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The saved password of the hop that was refused (`None` = the target).
pub(crate) fn take_refused<T>(
    rejected_gateway: Option<usize>,
    target: &mut Option<T>,
    gateways: &mut [Option<T>],
) -> Option<T> {
    match rejected_gateway {
        None => target.take(),
        Some(index) => gateways.get_mut(index).and_then(Option::take),
    }
}

/// Resolve the chain and sign in to every password gateway, in order, before
/// any network I/O. No application lock is held across the modal prompts.
pub(crate) fn sign_in(
    parent: HWND,
    state: &Backend,
    owner: &Profile,
    accepted: &Passphrases,
) -> Result<(yuuterm_ssh::Route, Vec<Option<SavedPassword>>), String> {
    if !owner.uses_route() {
        return Ok(Default::default());
    }
    let proxy_credentials = if let Some(proxy) = owner.proxy.as_ref().filter(|p| p.authenticate) {
        let prompt = credentials::prompt_once(
            parent,
            "Proxy sign-in",
            &format!("Sign in to the proxy at {}:{}.", proxy.host, proxy.port),
            "",
            true,
        )?
        .ok_or("Proxy sign-in cancelled")?;
        Some(yuuterm_ssh::ProxyCredentials {
            username: Zeroizing::new(prompt.username),
            password: Zeroizing::new(prompt.secret.expose_for_authentication().to_owned()),
        })
    } else {
        None
    };
    let profiles = lock(&state.config)?.prefs.profiles.clone();
    let resolved = yuuterm_core::resolve_gateways(owner, &profiles)?;
    let total = resolved.len();
    let mut hops = Vec::with_capacity(total);
    let mut saved = Vec::with_capacity(total);
    for r in resolved {
        let account = hop_account(owner, &profiles, &r)?;
        let mut gateway = r.hop.clone();
        let mut password = None;
        let mut used = None;
        if gateway.auth == SshAuth::Password {
            let caption = format!("Gateway {} of {total} · {}", r.index + 1, gateway.host);
            let signed = credentials::resolve(parent, &account, &caption, 22)?
                .ok_or("Sign-in cancelled; nothing was sent")?;
            if let Some(identity) = &signed.new_identity
                && let Err(e) = persist_hop_identity(state, owner, &r, identity)
            {
                eprintln!("ssh: gateway saved-password identity not persisted: {e}");
            }
            gateway.username = signed.username.clone();
            password = Some(Zeroizing::new(
                signed.secret.expose_for_authentication().to_owned(),
            ));
            used = signed.saved.map(|target| SavedPassword {
                target,
                owner: account.id,
            });
        } else if gateway.auth == SshAuth::KeyFile
            && yuuterm_ssh::key_file::encrypted(&gateway.key_file)
        {
            let (passphrase, saved) = key_passphrase(&account, &gateway.key_file, accepted)?;
            password = Some(passphrase);
            used = saved;
        }
        hops.push(Hop { gateway, password });
        saved.push(used);
    }
    Ok((
        yuuterm_ssh::Route {
            hops,
            proxy_credentials,
            vpn: crate::vpn::load(owner)?,
        },
        saved,
    ))
}

/// Hop identities are backend-owned: keep an old one only for the same
/// position, host, port and user; clear the rest. Returns the credential views
/// of old hop passwords that are no longer used, to forget them.
pub(crate) fn carry_gateway_credentials(old: &Profile, new: &mut Profile) -> Vec<Profile> {
    let same_vpn = credentials::same_vpn(old, new);
    let mut kept = vec![false; old.gateways.len()];
    for (index, gateway) in new.gateways.iter_mut().enumerate() {
        let yuuterm_core::Gateway::Manual(hop) = gateway else {
            continue;
        };
        hop.credential_id.clear();
        if let Some(yuuterm_core::Gateway::Manual(before)) = old.gateways.get(index)
            && same_vpn
            && !before.credential_id.is_empty()
            && before.host.eq_ignore_ascii_case(&hop.host)
            && before.port == hop.port
            && before.username == hop.username
            && before.auth == hop.auth
        {
            hop.credential_id = before.credential_id.clone();
            kept[index] = true;
        }
    }
    old.gateways
        .iter()
        .enumerate()
        .filter_map(|(index, gateway)| match gateway {
            yuuterm_core::Gateway::Manual(hop) if !hop.credential_id.is_empty() && !kept[index] => {
                Some(gateway_credential_owner(old, index, hop))
            }
            _ => None,
        })
        .collect()
}

/// A deleted bookmark's own and manual-gateway saved passwords.
pub(crate) fn forget_passwords(profile: &Profile) {
    if let Err(e) = crate::rdp::forget_password(profile) {
        eprintln!("delete: saved password not removed: {e}");
    }
    if let Some(tools) = tools_credential_owner(profile)
        && let Err(e) = crate::rdp::forget_password(&tools)
    {
        eprintln!("delete: remote-tools saved password not removed: {e}");
    }
    for (index, gateway) in profile.gateways.iter().enumerate() {
        if let yuuterm_core::Gateway::Manual(hop) = gateway
            && !hop.credential_id.is_empty()
            && let Err(e) =
                crate::rdp::forget_password(&gateway_credential_owner(profile, index, hop))
        {
            eprintln!("delete: gateway saved password not removed: {e}");
        }
    }
}

fn persist_gateway_credential_id(
    state: &Backend,
    profile_id: u64,
    index: usize,
    identity: &str,
) -> Result<(), String> {
    let mut c = lock(&state.config)?;
    let mut candidate = c.prefs.clone();
    let hop = candidate
        .profiles
        .iter_mut()
        .find(|p| p.id == profile_id)
        .and_then(|p| p.gateways.get_mut(index))
        .ok_or("Session changed during sign-in; reconnect to sign in")?;
    let yuuterm_core::Gateway::Manual(hop) = hop else {
        return Err("Session changed during sign-in; reconnect to sign in".into());
    };
    hop.credential_id = identity.to_owned();
    candidate.validate()?;
    if c.can_save {
        crate::config::save(&candidate)?;
    }
    c.prefs = candidate;
    Ok(())
}

/// Transport owner: never persisted or copied into a bookmark.
pub(crate) struct Forward {
    pub live: yuuterm_ssh::LiveSession,
    pub address: std::net::SocketAddr,
}

static PENDING: std::sync::Mutex<
    std::collections::BTreeMap<u64, tokio_util::sync::CancellationToken>,
> = std::sync::Mutex::new(std::collections::BTreeMap::new());
struct Admission(u64);
impl Drop for Admission {
    fn drop(&mut self) {
        if let Ok(mut pending) = PENDING.lock() {
            pending.remove(&self.0);
        }
    }
}

#[tauri::command]
pub(crate) fn gateway_cancel(window: tauri::WebviewWindow, profile_id: u64) -> Result<(), String> {
    crate::main_only(&window)?;
    if let Some(cancel) = lock(&PENDING)?.get(&profile_id) {
        cancel.cancel();
    }
    Ok(())
}

pub(crate) fn cancel_all() {
    if let Ok(pending) = PENDING.lock() {
        for cancel in pending.values() {
            cancel.cancel();
        }
    }
}

/// Prepare graphical transport off the render thread. Password dialogs retain
/// the native main-thread flow; host trust is explicit and cancellable.
pub(crate) async fn prepare(
    window: &tauri::WebviewWindow,
    state: &Backend,
    profile: &Profile,
) -> Result<Option<Forward>, String> {
    use tauri::Manager;
    let accepted = lock(&state.passphrases)?
        .remove(&profile.id)
        .unwrap_or_default();
    if !profile.uses_route() {
        return Ok(None);
    }
    profile.validate()?;
    let cancel = tokio_util::sync::CancellationToken::new();
    {
        let mut pending = lock(&PENDING)?;
        if pending.contains_key(&profile.id) {
            return Err("This gateway is already connecting".into());
        }
        pending.insert(profile.id, cancel.clone());
    }
    let _admission = Admission(profile.id);
    let app = window.app_handle().clone();
    let parent = window.hwnd().map_err(|e| e.to_string())?.0 as usize;
    let owner = profile.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            let state = app.state::<Backend>();
            let _ = tx.send(sign_in(
                windows::Win32::Foundation::HWND(parent as *mut _),
                &state,
                &owner,
                &accepted,
            ));
        })
        .map_err(|e| e.to_string())?;
    let (hops, mut saved) = rx
        .await
        .map_err(|_| "Gateway sign-in dispatcher closed")??;
    if cancel.is_cancelled() {
        return Err("Gateway connection cancelled".into());
    }
    let (live, address) = state
        .engine
        .forward_via(profile.clone(), hops, std::sync::Arc::new(|| {}))
        .map_err(|e| e.to_string())?;
    let mut changes = live.subscribe_snapshot();
    let ready = async {
        loop {
            let snapshot = changes.borrow_and_update().clone();
            if snapshot.finished {
                if snapshot.password_rejected
                    && let Some(saved) =
                        take_refused(snapshot.rejected_gateway, &mut None, &mut saved)
                {
                    let _ = credentials::forget(&saved.target);
                    credentials::mark_refused(saved.owner);
                }
                return Err(snapshot.status);
            }
            if snapshot.connected {
                return Ok(());
            }
            if let Some(trust) = snapshot.trust {
                let accepted = rfd::AsyncMessageDialog::new()
                    .set_title("Verify SSH gateway host key")
                    .set_description(format!("{}\n{}\n{}\n{}\nCompare this fingerprint with a trusted source before approving.",
                        trust.role, trust.host, trust.algorithm, trust.fingerprint))
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show().await == rfd::MessageDialogResult::Yes;
                live.trust(accepted);
            }
            changes
                .changed()
                .await
                .map_err(|_| "Gateway connection closed".to_owned())?;
        }
    };
    tokio::select! {
        _ = cancel.cancelled() => Err("Gateway connection cancelled".into()),
        result = ready => { result?; Ok(Some(Forward { live, address })) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yuuterm_core::{ManualGateway, Profile, SshAuth};

    #[test]
    fn gateway_credential_owner_uses_hop_identity() {
        let owner = Profile {
            id: 7,
            name: "Target".into(),
            host: "target.example".into(),
            temporary: true,
            ..Default::default()
        };
        let hop = ManualGateway {
            host: "bastion.example".into(),
            port: 2222,
            username: "jump".into(),
            auth: SshAuth::Password,
            credential_id: "a3bb189e-8bf9-3888-9912-ace4e6543002".into(),
            ..Default::default()
        };
        let p = gateway_credential_owner(&owner, 1, &hop);
        assert_eq!(p.id, (1 << 56) | (1 << 48) | 7);
        assert_ne!(p.id, gateway_credential_owner(&owner, 0, &hop).id);
        assert_eq!(p.name, "SSH gateway 2");
        assert_eq!((p.host.as_str(), p.port), ("bastion.example", 2222));
        assert_eq!(p.username, "jump");
        assert_eq!(p.credential_id, hop.credential_id);
        assert_eq!(p.ssh.auth, SshAuth::Password);
        assert!(p.temporary, "quick-connect hops never save passwords");
        assert!(p.validate().is_ok());
        // The owner's name is not part of the credential binding; a 128-byte
        // bookmark name must not make the hop's credential view invalid.
        let long = Profile {
            name: "é".repeat(64),
            ..owner
        };
        assert!(gateway_credential_owner(&long, 3, &hop).validate().is_ok());
    }

    #[test]
    fn hop_identities_are_backend_owned_on_save() {
        let id = |n: u8| format!("a3bb189e-8bf9-3888-9912-ace4e65430{n:02}");
        let hop = |host: &str, credential: String| {
            yuuterm_core::Gateway::Manual(ManualGateway {
                host: host.into(),
                username: "jump".into(),
                credential_id: credential,
                ..Default::default()
            })
        };
        let mut old = Profile {
            id: 3,
            name: "T".into(),
            host: "t".into(),
            ..Default::default()
        };
        old.gateways = vec![hop("a", id(1)), hop("b", id(2))];
        let mut new = old.clone();
        // The WebView sends a foreign identity, keeps hop a, moves b to c.
        new.gateways = vec![hop("a", id(9)), hop("c", id(2))];
        let dropped = carry_gateway_credentials(&old, &mut new);
        let ids: Vec<_> = new
            .gateways
            .iter()
            .map(|g| match g {
                yuuterm_core::Gateway::Manual(h) => h.credential_id.clone(),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(ids, [id(1), String::new()]);
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].host, "b");
        let mut fresh = new.clone();
        assert_eq!(
            carry_gateway_credentials(&Profile::default(), &mut fresh).len(),
            0
        );
        assert!(
            matches!(&fresh.gateways[0], yuuterm_core::Gateway::Manual(h) if h.credential_id.is_empty())
        );
    }

    #[test]
    fn every_locked_key_of_a_route_is_asked_for_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, content: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, content).unwrap();
            path.to_string_lossy().into_owned()
        };
        let locked =
            "-----BEGIN ENCRYPTED PRIVATE KEY-----\nAAAA\n-----END ENCRYPTED PRIVATE KEY-----\n";
        let (first, second) = (file("first", locked), file("second", locked));
        let hop = |key: &str| ManualGateway {
            host: "jump.example".into(),
            username: "user".into(),
            auth: SshAuth::KeyFile,
            key_file: key.into(),
            ..Default::default()
        };
        let mut source = Profile {
            id: 2,
            host: "bastion.example".into(),
            ..Default::default()
        };
        source.ssh.auth = SshAuth::KeyFile;
        source.ssh.key_file = first.clone();
        let mut target = Profile {
            id: 7,
            host: "target.example".into(),
            ..Default::default()
        };
        target.ssh.auth = SshAuth::KeyFile;
        target.ssh.key_file = first.clone();
        target.gateways = vec![
            yuuterm_core::Gateway::Saved { profile_id: 2 },
            yuuterm_core::Gateway::Manual(hop(&second)),
        ];
        let profiles = [target.clone(), source];
        assert!(route_needs_prompt(&target, &profiles).unwrap());
        let steps = key_steps(&target, Some(target.clone()), &profiles).unwrap();
        assert_eq!(
            steps.iter().map(|s| s.account.id).collect::<Vec<_>>(),
            [2, (1 << 56) | (1 << 48) | 7, 7]
        );
        let mut accepted = std::collections::BTreeSet::new();
        assert_eq!(locked_key(&steps, &accepted).unwrap(), Some(0));
        accepted.insert(first);
        assert_eq!(locked_key(&steps, &accepted).unwrap(), Some(1));
        accepted.insert(second);
        assert_eq!(locked_key(&steps, &accepted).unwrap(), None);
    }

    #[test]
    fn a_gateway_passphrase_is_separate_from_its_password_and_the_tools_key() {
        let mut hop = ManualGateway {
            host: "jump.example".into(),
            username: "user".into(),
            auth: SshAuth::Password,
            credential_id: "a3bb189e-8bf9-3888-9912-ace4e6543002".into(),
            ..Default::default()
        };
        let mut old = Profile {
            id: 7,
            ..Default::default()
        };
        old.gateways = vec![yuuterm_core::Gateway::Manual(hop.clone())];
        hop.auth = SshAuth::KeyFile;
        hop.key_file = "key".into();
        let mut new = old.clone();
        new.gateways = vec![yuuterm_core::Gateway::Manual(hop.clone())];
        assert_eq!(carry_gateway_credentials(&old, &mut new).len(), 1);
        let view = gateway_credential_owner(&old, 0, &hop);
        assert_eq!(view.ssh.auth, SshAuth::KeyFile);
        view.validate().unwrap();
        let tools = Profile {
            id: crate::session_commands::RDP_TOOLS_KEY | 7,
            ..Default::default()
        };
        assert_eq!(gateway_credential_owner(&tools, 0, &hop).id, view.id);
    }

    #[test]
    fn refused_gateway_password_forgets_only_that_hop() {
        let mut target = Some("target");
        let mut gateways = [Some("gw1"), Some("gw2")];
        assert_eq!(
            take_refused(Some(1), &mut target, &mut gateways),
            Some("gw2")
        );
        assert_eq!(target, Some("target"));
        assert_eq!(gateways, [Some("gw1"), None]);
        assert_eq!(
            take_refused(None, &mut target, &mut gateways),
            Some("target")
        );
        assert_eq!(target, None);
        assert_eq!(gateways[0], Some("gw1"));
        assert_eq!(take_refused(Some(9), &mut target, &mut gateways), None);
    }

    #[test]
    fn the_tools_login_follows_only_its_own_account_and_endpoint() {
        let id = "a3bb189e-8bf9-3888-9912-ace4e6543002";
        let mut old = Profile {
            id: 7,
            name: "Desktop".into(),
            protocol: Protocol::Rdp,
            host: "desktop.example".into(),
            port: 3389,
            username: "user".into(),
            credential_id: "b3bb189e-8bf9-3888-9912-ace4e6543002".into(),
            ..Default::default()
        };
        assert!(tools_credential_owner(&old).is_none());
        old.rdp.tools_username = "admin".into();
        old.rdp.tools_credential_id = id.into();
        let view = tools_credential_owner(&old).unwrap();
        assert_ne!(view.id, old.id);
        assert_eq!((view.username.as_str(), view.port), ("admin", 22));
        assert_eq!(view.credential_id, id);
        view.validate().unwrap();

        let mut same = old.clone();
        same.rdp.tools_credential_id = "forged".into();
        same.username = "other-desktop-user".into();
        assert!(carry_tools_credential(&old, &mut same).is_none());
        assert_eq!(same.rdp.tools_credential_id, id);

        type Edit = fn(&mut Profile);
        let edits: [Edit; 6] = [
            |p| p.rdp.tools_username = "root".into(),
            |p| p.rdp.tools_username.clear(),
            |p| p.rdp.tools_port = 2222,
            |p| p.rdp.tools_sign_in = yuuterm_core::RdpToolsSignIn::Agent,
            |p| p.host = "elsewhere.example".into(),
            |p| p.protocol = Protocol::Ssh,
        ];
        for edit in edits {
            let mut changed = old.clone();
            edit(&mut changed);
            let forgotten = carry_tools_credential(&old, &mut changed).unwrap();
            assert_eq!(forgotten.credential_id, id);
            assert!(changed.rdp.tools_credential_id.is_empty());
        }
    }

    #[test]
    fn automatic_sign_in_stops_where_a_route_would_prompt() {
        let mut p = Profile {
            id: 7,
            protocol: Protocol::Rdp,
            host: "desktop.example".into(),
            port: 3389,
            ..Default::default()
        };
        assert!(!route_needs_prompt(&p, &[]).unwrap());
        p.gateways = vec![yuuterm_core::Gateway::Manual(ManualGateway {
            host: "jump.example".into(),
            username: "user".into(),
            auth: SshAuth::Password,
            ..Default::default()
        })];
        assert!(route_needs_prompt(&p, &[]).unwrap());
        p.gateways.clear();
        p.proxy = Some(yuuterm_core::Proxy {
            kind: yuuterm_core::ProxyKind::Socks5,
            host: "proxy.example".into(),
            port: 1080,
            authenticate: true,
        });
        assert!(route_needs_prompt(&p, &[]).unwrap());
    }
}
