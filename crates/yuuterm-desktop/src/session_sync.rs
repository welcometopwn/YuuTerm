use crate::{
    Backend,
    credentials::{self, Secret, StorageIdentity, Target},
    lock, main_only, profile_commands, rdp, session_actions, session_backup,
    session_transfer::{self, BACKUP, SYNC_PROMPTS},
    ssh_gateways, ssh_options, webdav,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::Read,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{Manager, WebviewWindow};
use yuuterm_core::{
    config::{self, Preferences},
    sync::{self, Change, Conflict, Document, State},
};

const EXTENSION: &str = "ytsync";
const MAX_FILES: usize = 64;
const MAX_TOTAL: usize = 64 * 1024 * 1024;
const REMOTE_CHANGED: &str =
    "The sync files changed during review. Sync again to see the latest changes.";
const KEEP_BACKUPS: usize = 10;
const CHANGED: &str = "Sessions or settings changed since this preview. Sync again.";
const FIXTURE_PASSPHRASE: &str = "synthetic sync phrase";

#[derive(Clone, Serialize, Deserialize)]
struct Local {
    folder: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    webdav: Option<String>,
    credential: String,
    #[serde(default)]
    automatic: bool,
    last_sync: Option<u64>,
    state: State,
}

pub struct Draft {
    automatic: bool,
    token: u64,
    snapshot: Vec<u8>,
    files: SyncFiles,
    local: Local,
}

#[derive(Debug, Default)]
struct SyncFiles {
    documents: Vec<Document>,
    versions: Vec<(String, [u8; 32], usize)>,
}

impl SyncFiles {
    fn contains_device(&self, device: &str) -> bool {
        self.documents.iter().any(|d| d.device == device)
    }

    fn published(&self, state: &State) -> bool {
        self.documents
            .iter()
            .any(|d| d.device == state.device && d.records == state.records)
    }

    fn check_capacity(&self, target: &str, bytes: usize) -> Result<(), String> {
        let mut count = 1;
        let mut total = bytes;
        for (name, _, size) in &self.versions {
            if name != target {
                count += 1;
                total += size;
            }
        }
        if count > MAX_FILES || total > MAX_TOTAL {
            return Err(
                "Sync storage would exceed 64 files or 64 MiB. Check the sync folder.".into(),
            );
        }
        Ok(())
    }

    fn verify(&self, store: &Store) -> Result<(), String> {
        let names = store.list()?;
        if names.iter().ne(self.versions.iter().map(|(name, ..)| name)) {
            return Err(REMOTE_CHANGED.into());
        }
        for (name, expected, _) in &self.versions {
            let actual: [u8; 32] = Sha256::digest(store.read(name)?).into();
            if actual != *expected {
                return Err(REMOTE_CHANGED.into());
            }
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub struct Status {
    automatic: bool,
    folder: String,
    webdav: bool,
    last_sync: Option<u64>,
}
#[derive(Serialize)]
pub struct Preview {
    review_required: bool,
    missing_local: bool,
    token: u64,
    devices: Vec<String>,
    incoming: Vec<Change>,
    outgoing: Vec<Change>,
    conflicts: Vec<Conflict>,
}
#[derive(Serialize)]
pub struct Applied {
    warning: Option<String>,
    prefs: Preferences,
    status: Status,
}

struct Place {
    settings: PathBuf,
    fixture: bool,
}
impl Place {
    fn find(state: &Backend) -> Result<Self, String> {
        let c = lock(&state.config)?;
        if cfg!(feature = "capture") && c.fixture {
            let profile =
                std::env::var_os("YUUTERM_CAPTURE_PROFILE").ok_or("Fixture path missing")?;
            return Ok(Self {
                settings: PathBuf::from(profile).with_file_name("sync-settings.json"),
                fixture: true,
            });
        }
        if !c.can_save {
            return Err("Settings saving is disabled".into());
        }
        Ok(Self {
            settings: config::path().map_err(|e| e.to_string())?,
            fixture: false,
        })
    }
    fn file(&self) -> PathBuf {
        self.settings.with_file_name("sync.json")
    }
    fn load(&self) -> Result<Option<Local>, String> {
        match std::fs::read(self.file()) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|_| {
                "The local sync state is damaged. Stop syncing and set it up again.".into()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err("Cannot read the local sync state".into()),
        }
    }
    fn save(&self, local: &Local) -> Result<(), String> {
        let bytes = serde_json::to_vec(local).map_err(|_| "Cannot encode the sync state")?;
        let file = self.file();
        std::fs::create_dir_all(file.parent().ok_or("Cannot save the sync state")?)
            .map_err(|_| "Cannot save the sync state")?;
        session_transfer::write_export(&file, &bytes)
            .map_err(|_| "Cannot save the sync state".into())
    }
    fn secret(&self, local: &Local) -> Result<Secret, String> {
        if self.fixture {
            return Secret::new(FIXTURE_PASSPHRASE.into());
        }
        let identity = StorageIdentity::from_local_metadata(&local.credential)?;
        credentials::load(&Target::for_sync(&identity))?
            .map(|(_, secret)| secret)
            .ok_or_else(|| {
                "The sync passphrase is no longer saved. Stop syncing and set it up again.".into()
            })
    }
    fn back_up(&self) -> Result<(), String> {
        const FAILED: &str = "Cannot back up the settings; nothing was changed";
        if !self.settings.exists() {
            return Ok(());
        }
        let dir = self.settings.with_file_name("sync-backups");
        std::fs::create_dir_all(&dir).map_err(|_| FAILED)?;
        std::fs::copy(&self.settings, dir.join(format!("settings-{}.json", now())))
            .map_err(|_| FAILED)?;
        let mut old: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map_err(|_| FAILED)?
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| {
                p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    n.strip_prefix("settings-")
                        .and_then(|n| n.strip_suffix(".json"))
                        .is_some_and(|n| n.len() == 13 && n.bytes().all(|b| b.is_ascii_digit()))
                })
            })
            .collect();
        old.sort();
        for file in old.iter().rev().skip(KEEP_BACKUPS) {
            let _ = std::fs::remove_file(file);
        }
        Ok(())
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
fn random() -> Result<u64, String> {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).map_err(|_| "Cannot generate a sync identity")?;
    Ok(u64::from_le_bytes(bytes))
}
fn status(local: &Local) -> Status {
    Status {
        automatic: local.automatic && local.last_sync.is_some(),
        folder: local
            .webdav
            .clone()
            .unwrap_or_else(|| local.folder.to_string_lossy().into_owned()),
        webdav: local.webdav.is_some(),
        last_sync: local.last_sync,
    }
}
fn snapshot(prefs: &Preferences) -> Result<Vec<u8>, String> {
    serde_json::to_vec(prefs).map_err(|_| "Cannot encode settings".into())
}

fn sync_files(folder: &Path) -> Result<Vec<String>, String> {
    let entries = std::fs::read_dir(folder)
        .map_err(|_| "Cannot open the sync folder. Check that it is available.")?;
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.map_err(|_| "Cannot read the sync folder")?.path();
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
        {
            files.push(name.to_owned());
            if files.len() > MAX_FILES {
                return Err("The sync folder contains too many sync files".into());
            }
        }
    }
    files.sort();
    Ok(files)
}

enum Store {
    Folder(PathBuf),
    Webdav(webdav::Client),
}
impl Store {
    fn open(local: &Local) -> Result<Self, String> {
        let Some(address) = &local.webdav else {
            return Ok(Self::Folder(local.folder.clone()));
        };
        let identity = StorageIdentity::from_local_metadata(&local.credential)?;
        let (username, secret) = credentials::load(&Target::for_webdav(&identity, address))?
            .ok_or("The WebDAV sign-in is no longer saved. Sign in again.")?;
        webdav::Client::new(webdav::address(address)?, &username, &secret).map(Self::Webdav)
    }
    fn list(&self) -> Result<Vec<String>, String> {
        let names = match self {
            Self::Folder(folder) => sync_files(folder)?,
            Self::Webdav(client) => client
                .list()?
                .ok_or("The sync folder is missing on the WebDAV server")?,
        };
        if names.len() > MAX_FILES {
            return Err("The sync folder contains too many sync files".into());
        }
        Ok(names)
    }
    fn read(&self, name: &str) -> Result<Vec<u8>, String> {
        match self {
            Self::Folder(folder) => {
                let mut bytes = Vec::new();
                std::fs::File::open(folder.join(name))
                    .and_then(|f| {
                        f.take(session_backup::MAX_FILE as u64 + 1)
                            .read_to_end(&mut bytes)
                    })
                    .map_err(|_| format!("Cannot read “{name}” in the sync folder"))?;
                Ok(bytes)
            }
            Self::Webdav(client) => client.read(name, session_backup::MAX_FILE),
        }
    }
    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        match self {
            Self::Folder(folder) => session_transfer::write_export(&folder.join(name), bytes)
                .map_err(|_| "The sync folder could not be written".into()),
            Self::Webdav(client) => client.write(name, bytes),
        }
    }
    fn documents(&self, secret: &Secret) -> Result<SyncFiles, String> {
        let mut versions = Vec::new();
        let mut documents = Vec::new();
        let mut total = 0;
        for name in self.list()? {
            let bytes = self.read(&name)?;
            total += bytes.len();
            if total > MAX_TOTAL {
                return Err("The combined sync files exceed 64 MiB.".into());
            }
            let data = session_backup::open_sync(&bytes, secret).map_err(|_| {
                format!("Cannot open “{name}”. The passphrase is wrong, or the file is damaged or still downloading.")
            })?;
            let document = sync::parse(&data)?;
            if !name.eq_ignore_ascii_case(&format!("yuuterm-{}.{EXTENSION}", document.device)) {
                return Err(format!(
                    "Unexpected sync file “{name}”. Check for renamed files or conflicting copies."
                ));
            }
            versions.push((name, Sha256::digest(&bytes).into(), bytes.len()));
            documents.push(document);
        }
        Ok(SyncFiles {
            documents,
            versions,
        })
    }
}

fn publish(
    store: &Store,
    state: &State,
    files: &SyncFiles,
    secret: &Secret,
    name: &str,
) -> Result<(), String> {
    if files.published(state) {
        return Ok(());
    }
    let document = Document {
        version: sync::VERSION,
        device: state.device.clone(),
        name: name.into(),
        records: state.records.clone(),
    };
    let data = serde_json::to_vec(&document).map_err(|_| "Cannot encode sync data")?;
    let bytes = session_backup::seal_sync(data, secret)?;
    let target = format!("yuuterm-{}.{EXTENSION}", state.device);
    files.check_capacity(&target, bytes.len())?;
    store.write(&target, &bytes).map_err(|e| {
        format!(
            "Changes were applied on this PC but not sent to the others. Sync again later. ({e})"
        )
    })
}

fn busy() -> Result<tokio::sync::MutexGuard<'static, ()>, String> {
    BACKUP
        .try_lock()
        .map_err(|_| "Another sync or backup operation is running".into())
}

#[tauri::command]
pub async fn sync_status(window: WebviewWindow) -> Result<Option<Status>, String> {
    main_only(&window)?;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let place = Place::find(&app.state::<Backend>())?;
        Ok(place.load()?.as_ref().map(status))
    })
    .await
    .map_err(|_| "Sync worker stopped")?
}

#[tauri::command]
pub async fn sync_set_automatic(window: WebviewWindow, enabled: bool) -> Result<Status, String> {
    main_only(&window)?;
    let _guard = busy()?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = window.state::<Backend>();
        let place = Place::find(&state)?;
        let mut local = place.load()?.ok_or("Sync is not set up")?;
        if enabled && local.last_sync.is_none() {
            return Err("Finish the first sync manually before enabling automatic sync.".into());
        }
        local.automatic = enabled;
        place.save(&local)?;
        *lock(&state.pending_sync)? = None;
        Ok(status(&local))
    })
    .await
    .map_err(|_| "Sync worker stopped")?
}

async fn webdav_login(
    window: &WebviewWindow,
    address: &tauri::Url,
    username: &str,
) -> Result<Option<(String, Secret)>, String> {
    let parent = window.hwnd().map_err(|_| "Cannot open sign-in prompt")?.0 as usize;
    let message = format!(
        "Sign in to {}. Use an app password or app token, not your normal password.",
        address.host_str().unwrap_or_default()
    );
    let username = username.to_owned();
    let (send, receive) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            let _ = send.send(credentials::prompt_once(
                windows::Win32::Foundation::HWND(parent as *mut _),
                "YuuTerm sync",
                &message,
                &username,
                true,
            ));
        })
        .map_err(|_| "Cannot open sign-in prompt")?;
    Ok(receive
        .await
        .map_err(|_| "Sign-in prompt closed")??
        .map(|p| (p.username, p.secret)))
}

#[tauri::command]
pub async fn sync_setup(
    window: WebviewWindow,
    address: Option<String>,
) -> Result<Option<Status>, String> {
    main_only(&window)?;
    let _guard = busy()?;
    let place = Place::find(&window.state::<Backend>())?;
    if place.load()?.is_some() {
        return Err("Sync is already set up".into());
    }
    let mut login = None;
    let mut folder = PathBuf::new();
    let mut webdav = None;
    let store = if let Some(address) = address {
        if place.fixture {
            return Err("WebDAV is unavailable in fixtures".into());
        }
        let url = webdav::address(&address)?;
        let Some((username, secret)) = webdav_login(&window, &url, "").await? else {
            return Ok(None);
        };
        webdav = Some(url.to_string());
        let client = webdav::Client::new(url, &username, &secret)?;
        login = Some((username, secret));
        Store::Webdav(client)
    } else {
        folder = if place.fixture {
            fixture_folder(&place)?
        } else {
            let Some(folder) = rfd::AsyncFileDialog::new()
                .set_parent(&window)
                .set_title("Choose a folder that your PCs share")
                .pick_folder()
                .await
            else {
                return Ok(None);
            };
            folder.path().to_owned()
        };
        Store::Folder(folder.clone())
    };
    let (store, creating) = tauri::async_runtime::spawn_blocking(move || {
        if let Store::Webdav(client) = &store
            && client.list()?.is_none()
        {
            client.create()?;
        }
        let creating = store.list()?.is_empty();
        Ok::<_, String>((store, creating))
    })
    .await
    .map_err(|_| "Sync worker stopped")??;
    let secret = if place.fixture {
        Secret::new(FIXTURE_PASSPHRASE.into())?
    } else {
        let Some(secret) = session_transfer::passphrase(&window, &SYNC_PROMPTS, creating).await?
        else {
            return Ok(None);
        };
        secret
    };
    tauri::async_runtime::spawn_blocking(move || {
        store.documents(&secret)?;
        let identity = StorageIdentity::fresh()?;
        let local = Local {
            folder,
            webdav,
            credential: identity.as_local_metadata().into(),
            automatic: false,
            last_sync: None,
            state: State {
                device: format!("{:016x}", random()?),
                ..Default::default()
            },
        };
        let result = (|| {
            if !place.fixture {
                credentials::store(&Target::for_sync(&identity), "YuuTerm sync", &secret)?;
            }
            if let (Some(address), Some((username, secret))) = (&local.webdav, &login) {
                credentials::store(&Target::for_webdav(&identity, address), username, secret)?;
            }
            place.save(&local)
        })();
        if let Err(e) = result {
            if !place.fixture {
                let _ = forget_logins(&local);
            }
            return Err(e);
        }
        Ok(Some(status(&local)))
    })
    .await
    .map_err(|_| "Sync worker stopped")?
}

fn forget_logins(local: &Local) -> Result<(), String> {
    let identity = StorageIdentity::from_local_metadata(&local.credential)?;
    let webdav = local.webdav.as_ref().map_or(Ok(()), |address| {
        credentials::forget(&Target::for_webdav(&identity, address))
    });
    credentials::forget(&Target::for_sync(&identity)).and(webdav)
}

#[tauri::command]
pub async fn sync_sign_in(window: WebviewWindow) -> Result<bool, String> {
    main_only(&window)?;
    let _guard = busy()?;
    let place = Place::find(&window.state::<Backend>())?;
    let local = place.load()?.ok_or("Sync is not set up")?;
    let address = local.webdav.ok_or("This sync does not use WebDAV")?;
    let url = webdav::address(&address)?;
    let identity = StorageIdentity::from_local_metadata(&local.credential)?;
    let target = Target::for_webdav(&identity, &address);
    let known = credentials::load(&target)?.map_or(String::new(), |(username, _)| username);
    let Some((username, secret)) = webdav_login(&window, &url, &known).await? else {
        return Ok(false);
    };
    tauri::async_runtime::spawn_blocking(move || {
        webdav::Client::new(url, &username, &secret)?.list()?;
        credentials::store(&target, &username, &secret)?;
        Ok(true)
    })
    .await
    .map_err(|_| "Sync worker stopped")?
}

fn fixture_folder(place: &Place) -> Result<PathBuf, String> {
    let folder = place.settings.with_file_name("sync-folder");
    std::fs::create_dir_all(&folder).map_err(|_| "Cannot create the fixture folder")?;
    let mut prefs = Preferences::fresh();
    prefs.profiles.push(yuuterm_core::Profile {
        id: 1,
        name: "Example NAS".into(),
        group: "Example".into(),
        host: "nas.example.test".into(),
        username: "demo".into(),
        ..Default::default()
    });
    let state = State {
        device: "0000000000000001".into(),
        ..Default::default()
    };
    let merged = sync::merge(&prefs, &state, &[], now(), random, None)?;
    publish(
        &Store::Folder(folder.clone()),
        &merged.state,
        &SyncFiles::default(),
        &Secret::new(FIXTURE_PASSPHRASE.into())?,
        "EXAMPLE-PC",
    )?;
    let peer = folder.with_file_name("sync-peer");
    std::fs::create_dir_all(&peer).map_err(|_| "Cannot create the fixture peer")?;
    prefs.profiles[0].name = "Studio NAS".into();
    let changed = sync::merge(&prefs, &merged.state, &[], now(), random, None)?;
    publish(
        &Store::Folder(peer),
        &changed.state,
        &SyncFiles::default(),
        &Secret::new(FIXTURE_PASSPHRASE.into())?,
        "EXAMPLE-PC",
    )?;
    Ok(folder)
}

#[tauri::command]
pub async fn sync_preview(
    window: WebviewWindow,
    automatic: Option<bool>,
) -> Result<Preview, String> {
    main_only(&window)?;
    let _guard = busy()?;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Backend>();
        *lock(&state.pending_sync)? = None;
        let place = Place::find(&state)?;
        let local = place.load()?.ok_or("Sync is not set up")?;
        let automatic = automatic.unwrap_or(false);
        if automatic && !status(&local).automatic {
            return Err("Automatic sync is off.".into());
        }
        let files = Store::open(&local)?.documents(&place.secret(&local)?)?;
        let documents = &files.documents;
        let prefs = lock(&state.config)?.prefs.clone();
        let merged = sync::merge(&prefs, &local.state, documents, now(), random, None)?;
        let token = state
            .next_edit
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let devices: BTreeSet<String> = documents
            .iter()
            .filter(|d| d.device != local.state.device)
            .map(|d| d.name.clone())
            .collect();
        let missing_local =
            local.last_sync.is_some() && !files.contains_device(&local.state.device);
        let review_required = automatic && (missing_local || needs_review(&prefs, &merged));
        if !review_required {
            *lock(&state.pending_sync)? = Some(Draft {
                automatic,
                token,
                snapshot: snapshot(&prefs)?,
                files,
                local,
            });
        }
        Ok(Preview {
            review_required,
            missing_local,
            token,
            devices: devices.into_iter().collect(),
            incoming: merged.incoming,
            outgoing: merged.outgoing,
            conflicts: merged.conflicts,
        })
    })
    .await
    .map_err(|_| "Sync worker stopped")?
}

// Do not resolve a conflict, propagate a deletion or silently redirect an
// existing connection. Commands and behavior changes need a deliberate review.
fn needs_review(current: &Preferences, merged: &sync::Merged) -> bool {
    !merged.conflicts.is_empty()
        || merged
            .incoming
            .iter()
            .chain(&merged.outgoing)
            .any(|c| c.action == sync::Action::Removed)
        || merged.incoming.iter().any(|c| {
            matches!(
                c.key.as_str(),
                "setting:ssh_commands" | "setting:rdp_commands" | "setting:behavior"
            )
        })
        || merged.prefs.profiles.iter().any(|new| {
            let Some(old) = current.profiles.iter().find(|p| p.id == new.id) else {
                return new.wireguard.is_some()
                    || new
                        .proxy
                        .as_ref()
                        .is_some_and(|p| p.kind == yuuterm_core::ProxyKind::Vpn);
            };
            let mut candidate = new.clone();
            !profile_commands::carry_credentials(old, &mut candidate).is_empty()
                || sync::added_access(old, new).is_some()
                || old.proxy != candidate.proxy
                || old.wireguard != candidate.wireguard
                || old.gateways != candidate.gateways
                || old.ssh.auth != candidate.ssh.auth
                || old.ssh.config_host != candidate.ssh.config_host
                || old.ssh.identity_fingerprint != candidate.ssh.identity_fingerprint
                || old.ssh.x11_forward != candidate.ssh.x11_forward
                || old.rdp.tools_username != candidate.rdp.tools_username
                || old.rdp.tools_sign_in != candidate.rdp.tools_sign_in
                || old.rdp.tools_port != candidate.rdp.tools_port
        })
}

fn removed(current: &Preferences, merged: &Preferences) -> Vec<yuuterm_core::Profile> {
    current
        .profiles
        .iter()
        .filter(|p| !merged.profiles.iter().any(|m| m.id == p.id))
        .cloned()
        .collect()
}

#[tauri::command]
pub async fn sync_apply(
    window: WebviewWindow,
    token: u64,
    theirs: BTreeSet<String>,
) -> Result<Applied, String> {
    main_only(&window)?;
    let _guard = busy()?;
    let state = window.state::<Backend>();
    let draft = lock(&state.pending_sync)?
        .take_if(|d| d.token == token)
        .ok_or("Sync preview expired; sync again")?;
    let current = lock(&state.config)?.prefs.clone();
    if snapshot(&current)? != draft.snapshot {
        return Err(CHANGED.into());
    }
    let mut merged = sync::merge(
        &current,
        &draft.local.state,
        &draft.files.documents,
        now(),
        random,
        Some(&theirs),
    )?;
    if draft.automatic && needs_review(&current, &merged) {
        return Err("Review the changes in Sync.".into());
    }
    let gone = removed(&current, &merged.prefs);
    let ids: Vec<u64> = gone.iter().map(|p| p.id).collect();
    if !ids.is_empty() {
        session_actions::ensure_rdp_closed(&window, &ids).await?;
    }
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Backend>();
        let place = Place::find(&state)?;
        let mut local = draft.local;
        let secret = place.secret(&local)?;
        let store = Store::open(&local)?;
        // Check the encrypted bytes again before committing changes. An idle
        // automatic poll does not need a second download from WebDAV.
        if !draft.automatic
            || merged.state != local.state
            || !merged.incoming.is_empty()
            || !merged.outgoing.is_empty()
            || !draft.files.published(&merged.state)
        {
            draft.files.verify(&store)?;
        }
        let mut forget = Vec::new();
        for new in &mut merged.prefs.profiles {
            if let Some(old) = current.profiles.iter().find(|p| p.id == new.id)
                && merged_differs(old, new)?
            {
                forget.extend(profile_commands::carry_credentials(old, new));
            }
        }
        merged.prefs.validate()?;
        session_actions::ensure_closed(&state, &ids)?;
        {
            let mut c = lock(&state.config)?;
            if snapshot(&c.prefs)? != draft.snapshot {
                return Err(CHANGED.into());
            }
            if snapshot(&merged.prefs)? != draft.snapshot {
                if !place.fixture {
                    place.back_up()?;
                    config::save(&merged.prefs)?;
                }
                state
                    .engine
                    .set_options(ssh_options(&merged.prefs.behavior));
                credentials::dialog::apply_theme(&merged.prefs);
                c.prefs = merged.prefs.clone();
            }
        }
        for old in forget {
            let _ = rdp::forget_password(&old);
        }
        for old in &gone {
            ssh_gateways::forget_passwords(old);
        }
        // The local commit already succeeded. Return the new preferences even
        // when publishing fails so the UI cannot overwrite them with stale data.
        let delivery = (|| -> Result<(), String> {
            if local.state != merged.state {
                local.state = merged.state;
                place.save(&local)?;
            }
            let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into());
            publish(&store, &local.state, &draft.files, &secret, &name)?;
            let previous = local.last_sync.replace(now());
            if let Err(error) = place.save(&local) {
                local.last_sync = previous;
                return Err(error);
            }
            Ok(())
        })();
        Ok(Applied {
            warning: delivery.err(),
            prefs: merged.prefs,
            status: status(&local),
        })
    })
    .await
    .map_err(|_| "Sync worker stopped")?
}

fn merged_differs(
    old: &yuuterm_core::Profile,
    new: &yuuterm_core::Profile,
) -> Result<bool, String> {
    let encode = |p| serde_json::to_vec(p).map_err(|_| "Cannot encode session");
    Ok(encode(old)? != encode(new)?)
}

#[tauri::command]
pub async fn sync_disconnect(window: WebviewWindow) -> Result<(), String> {
    main_only(&window)?;
    let _guard = busy()?;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Backend>();
        *lock(&state.pending_sync)? = None;
        let place = Place::find(&state)?;
        if let Ok(Some(local)) = place.load()
            && !place.fixture
        {
            forget_logins(&local)?;
        }
        match std::fs::remove_file(place.file()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err("Cannot remove the local sync state".into())
            }
            _ => Ok(()),
        }
    })
    .await
    .map_err(|_| "Sync worker stopped")?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret(value: &str) -> Secret {
        Secret::new(value.into()).unwrap()
    }
    fn state(device: &str, prefs: &Preferences) -> State {
        let state = State {
            device: device.into(),
            ..Default::default()
        };
        sync::merge(prefs, &state, &[], now(), random, None)
            .unwrap()
            .state
    }
    fn prefs() -> Preferences {
        let mut prefs = Preferences::fresh();
        prefs.profiles.push(yuuterm_core::Profile {
            id: 1,
            name: "Office".into(),
            host: "office.example.test".into(),
            ..Default::default()
        });
        prefs
    }

    fn merge_from_peer(base: &State, here: &Preferences, there: &Preferences) -> sync::Merged {
        let remote = State {
            device: "b".into(),
            ..base.clone()
        };
        let changed = sync::merge(there, &remote, &[], now() + 100, random, None).unwrap();
        let document = Document {
            version: sync::VERSION,
            device: remote.device,
            name: "B".into(),
            records: changed.state.records,
        };
        sync::merge(here, base, &[document], now() + 200, random, None).unwrap()
    }

    fn review_after_edit(
        initial: &Preferences,
        edit: impl FnOnce(&mut yuuterm_core::Profile),
    ) -> bool {
        let mut other = initial.clone();
        edit(&mut other.profiles[0]);
        let merged = merge_from_peer(&state("a", initial), initial, &other);
        let review = needs_review(initial, &merged);
        assert_eq!(merged.incoming[0].name.starts_with("Enable "), review);
        review
    }

    #[test]
    fn automatic_sync_reviews_new_remote_access() {
        use yuuterm_core::Protocol;
        let mut initial = prefs();
        initial.profiles[0].protocol = Protocol::Rdp;
        initial.profiles[0].port = 3389;
        initial.profiles[0].rdp.clipboard = false;
        assert!(review_after_edit(&initial, |p| p.rdp.clipboard = true));
        initial.profiles[0].protocol = Protocol::Vnc;
        initial.profiles[0].port = 5900;
        initial.profiles[0].vnc.clipboard = false;
        initial.profiles[0].vnc.view_only = true;
        assert!(review_after_edit(&initial, |p| p.vnc.clipboard = true));
        assert!(review_after_edit(&initial, |p| p.vnc.view_only = false));
        initial.profiles[0].vnc.view_only = false;
        initial.profiles[0].vnc.clipboard = true;
        assert!(!review_after_edit(&initial, |p| {
            p.vnc.view_only = true;
            p.vnc.clipboard = false;
        }));
    }

    #[test]
    fn automatic_sync_allows_renames_and_themes_but_stops_before_sensitive_changes() {
        let initial = prefs();
        let base = state("a", &initial);
        let check = |here: &Preferences, there: &Preferences| {
            needs_review(here, &merge_from_peer(&base, here, there))
        };
        let mut other = initial.clone();
        other.profiles[0].name = "Studio".into();
        other.theme = "nord".into();
        assert!(!check(&initial, &other));
        let mut mine = initial.clone();
        mine.profiles[0].name = "Home".into();
        assert!(check(&mine, &other));
        other.profiles[0].host = "new.example.test".into();
        assert!(check(&initial, &other));
        other.profiles.clear();
        assert!(check(&initial, &other));
        assert!(check(&other, &initial));
        let mut behavior = initial.clone();
        behavior.behavior.paste_confirm = !behavior.behavior.paste_confirm;
        assert!(check(&initial, &behavior));
    }

    #[test]
    fn files_are_encrypted_per_device_and_a_bad_file_stops_the_sync() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::Folder(dir.path().into());
        let pass = secret("fictional sync phrase");
        for device in ["a", "b"] {
            publish(
                &store,
                &state(device, &prefs()),
                &SyncFiles::default(),
                &pass,
                "PC",
            )
            .unwrap();
        }
        std::fs::write(dir.path().join("notes.txt"), "unrelated").unwrap();

        let original = store.documents(&pass).unwrap();
        assert_eq!(original.documents.len(), 2);
        assert!(original.contains_device("b"));
        assert!(!original.contains_device("missing"));
        original.verify(&store).unwrap();
        let file = dir.path().join("yuuterm-a.ytsync");
        let copy = dir.path().join("yuuterm-a-conflict.ytsync");
        std::fs::copy(&file, &copy).unwrap();
        assert_eq!(original.verify(&store).unwrap_err(), REMOTE_CHANGED);
        assert!(
            store
                .documents(&pass)
                .unwrap_err()
                .contains("conflicting copies")
        );
        std::fs::remove_file(copy).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        assert!(!bytes.windows(12).any(|w| w == b"example.test"));
        assert!(store.documents(&secret("another sync phrase")).is_err());
        assert!(!session_backup::has_header(&bytes));
        std::fs::write(&file, &bytes[..bytes.len() / 2]).unwrap();
        assert_eq!(original.verify(&store).unwrap_err(), REMOTE_CHANGED);
        assert!(
            store
                .documents(&pass)
                .unwrap_err()
                .contains("yuuterm-a.ytsync")
        );
    }

    #[test]
    fn storage_limits_count_replacements_only_once() {
        let files = SyncFiles {
            versions: (0..MAX_FILES)
                .map(|i| (i.to_string(), [0; 32], MAX_TOTAL / MAX_FILES))
                .collect(),
            ..Default::default()
        };
        assert!(files.check_capacity("0", MAX_TOTAL / MAX_FILES).is_ok());
        assert!(
            files
                .check_capacity("0", MAX_TOTAL / MAX_FILES + 1)
                .is_err()
        );
        assert!(files.check_capacity("extra", 1).is_err());
    }

    #[test]
    fn an_unchanged_state_is_not_written_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::Folder(dir.path().into());
        let pass = secret("fictional sync phrase");
        let state = state("a", &prefs());
        publish(&store, &state, &SyncFiles::default(), &pass, "PC").unwrap();
        let file = dir.path().join("yuuterm-a.ytsync");
        let before = std::fs::read(&file).unwrap();
        let documents = store.documents(&pass).unwrap();
        publish(&store, &state, &documents, &pass, "PC").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    #[test]
    fn two_pcs_exchange_sessions_through_webdav() {
        let server = webdav::tests::serve();
        let store = Store::Webdav(webdav::tests::client(&server.url, &server.password));
        let pass = secret("fictional sync phrase");
        assert!(store.list().is_err());
        let Store::Webdav(client) = &store else {
            unreachable!()
        };
        client.create().unwrap();
        publish(
            &store,
            &state("a", &prefs()),
            &SyncFiles::default(),
            &pass,
            "PC",
        )
        .unwrap();
        let documents = store.documents(&pass).unwrap();
        let empty = State {
            device: "b".into(),
            ..Default::default()
        };
        let merged = sync::merge(
            &Preferences::fresh(),
            &empty,
            &documents.documents,
            now(),
            random,
            None,
        )
        .unwrap();
        assert_eq!(merged.prefs.profiles[0].name, "Office");
        publish(&store, &merged.state, &documents, &pass, "PC").unwrap();
        assert_eq!(store.list().unwrap().len(), 2);
        assert_eq!(documents.verify(&store).unwrap_err(), REMOTE_CHANGED);
        let files = server.files.lock().unwrap();
        for bytes in files.as_ref().unwrap().values() {
            assert!(!bytes.windows(12).any(|w| w == b"example.test"));
        }
    }

    #[test]
    fn folder_states_from_before_webdav_still_load() {
        let old = r#"{"folder":"C:\\Sync","credential":"","last_sync":null,"state":{"device":"a","links":{},"records":{}}}"#;
        let local: Local = serde_json::from_str(old).unwrap();
        assert!(local.webdav.is_none());
        assert!(!status(&local).webdav);
        assert!(!status(&local).automatic);
        let mut local = local;
        local.automatic = true;
        assert!(!status(&local).automatic);
        local.last_sync = Some(123);
        assert!(status(&local).automatic);
        let restored: Local = serde_json::from_slice(&serde_json::to_vec(&local).unwrap()).unwrap();
        assert!(status(&restored).automatic);
    }

    #[test]
    fn settings_backups_are_bounded_and_leave_other_files_alone() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place {
            settings: dir.path().join("settings.json"),
            fixture: false,
        };
        std::fs::write(&place.settings, "current").unwrap();
        let backups = dir.path().join("sync-backups");
        std::fs::create_dir(&backups).unwrap();
        std::fs::write(backups.join("mine.json"), "keep").unwrap();
        for i in 0..KEEP_BACKUPS + 3 {
            std::fs::write(backups.join(format!("settings-{:013}.json", i)), "old").unwrap();
        }
        place.back_up().unwrap();
        assert_eq!(
            std::fs::read_dir(&backups).unwrap().count(),
            KEEP_BACKUPS + 1
        );
        assert!(backups.join("mine.json").exists());
        assert!(!backups.join("settings-0000000000003.json").exists());
    }
}
