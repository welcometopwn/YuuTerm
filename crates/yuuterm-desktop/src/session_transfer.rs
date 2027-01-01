use crate::{Backend, credentials, lock, main_only, session_backup};
use serde::Serialize;
use std::{
    io::{Read, Write},
    path::PathBuf,
};
use tauri::{Manager, State, WebviewWindow};
use yuuterm_core::{
    Profile,
    config::{self, Preferences},
    session_transfer as transfer,
};

pub struct Draft {
    token: u64,
    profiles: Vec<Profile>,
    passwords: Option<session_backup::Passwords>,
    settings: Option<Preferences>,
}
#[derive(Serialize)]
pub struct Preview {
    token: u64,
    profiles: Vec<Profile>,
    format: &'static str,
    skipped: Vec<yuuterm_core::mobaxterm::Skipped>,
    duplicates: usize,
    passwords: usize,
    has_settings: bool,
}
fn fixture_file(fixture: bool, importing: bool) -> Result<Option<PathBuf>, String> {
    if cfg!(feature = "capture") && fixture {
        let base = std::env::var("YUUTERM_CAPTURE_PROFILE").map_err(|_| "Fixture path missing")?;
        return Ok(Some(PathBuf::from(base).with_file_name(
            if importing && std::env::var_os("YUUTERM_CAPTURE_EXTERNAL_IMPORT").is_some() {
                "session-import.fixture"
            } else {
                "session-export.json"
            },
        )));
    }
    Ok(None)
}

#[tauri::command]
pub async fn profiles_export(
    window: WebviewWindow,
    state: State<'_, Backend>,
) -> Result<bool, String> {
    main_only(&window)?;
    let (prefs, fixture) = {
        let c = lock(&state.config)?;
        (c.prefs.clone(), c.fixture)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = transfer::export(&prefs)?;
        let path = fixture_file(fixture, false)?.or_else(|| {
            rfd::FileDialog::new()
                .set_title("Export YuuTerm sessions")
                .add_filter("YuuTerm sessions", &["json"])
                .set_file_name("YuuTerm-sessions.json")
                .save_file()
        });
        let Some(path) = path else { return Ok(false) };
        write_export(&path, &bytes)?;
        Ok(true)
    })
    .await
    .map_err(|_| "Export worker stopped")?
}

pub(crate) fn write_export(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("Choose an absolute export filename")?;
    let mut temp =
        tempfile::NamedTempFile::new_in(parent).map_err(|_| "Cannot create export file")?;
    temp.write_all(bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| "Cannot write export file")?;
    temp.persist(path)
        .map_err(|_| "Cannot replace export destination; previous file preserved")?;
    Ok(())
}

#[tauri::command]
pub async fn profiles_import_preview(
    window: WebviewWindow,
    state: State<'_, Backend>,
) -> Result<Option<Preview>, String> {
    main_only(&window)?;
    let fixture = {
        let c = lock(&state.config)?;
        if !c.can_save && !(cfg!(feature = "capture") && c.fixture) {
            return Err("Settings saving is disabled".into());
        }
        c.fixture
    };
    *lock(&state.pending_import)? = None;
    #[cfg(feature = "capture")]
    if fixture && FIXTURE_BACKUP.swap(false, std::sync::atomic::Ordering::Relaxed) {
        let _guard = BACKUP
            .try_lock()
            .map_err(|_| "Another backup operation is running")?;
        let prefs = lock(&state.config)?.prefs.clone();
        let contents = session_backup::preview_fixture(prefs)?;
        return backup_review(&window, &state, contents);
    }
    let path = match fixture_file(fixture, true)? {
        Some(path) => path,
        None => {
            let Some(file) = rfd::AsyncFileDialog::new()
                .set_parent(&window)
                .set_title("Import")
                .add_filter(
                    "All supported session files",
                    &["ytbackup", "json", "mxtsessions", "ini", "xml", "csv"],
                )
                .add_filter("YuuTerm sessions and backups", &["ytbackup", "json"])
                .add_filter("MobaXterm bookmarks", &["mxtsessions", "ini"])
                .add_filter("Royal TS export", &["csv"])
                .add_filter("mRemoteNG connections", &["xml"])
                .pick_file()
                .await
            else {
                return Ok(None);
            };
            file.path().to_owned()
        }
    };
    let (backup, bytes) = tauri::async_runtime::spawn_blocking(move || {
        let file = std::fs::File::open(path).map_err(|_| "Cannot open import file")?;
        read_import(file)
    })
    .await
    .map_err(|_| "Import worker stopped")??;
    if backup {
        return backup_import(&window, &state, bytes).await;
    }
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let imported = transfer::parse_import_with_icons(&bytes, crate::moba_icons::installed())?;
        let profiles = imported.profiles;
        let state = app.state::<Backend>();
        let c = lock(&state.config)?;
        let preview = if profiles.is_empty() {
            Vec::new()
        } else {
            transfer::merge(&c.prefs, &profiles)?.profiles[c.prefs.profiles.len()..].to_vec()
        };
        let token = state
            .next_edit
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let duplicates = profiles.len() - preview.len();
        *lock(&state.pending_import)? = Some(Draft {
            token,
            profiles,
            passwords: None,
            settings: None,
        });
        Ok(Some(Preview {
            token,
            profiles: preview,
            format: imported.format,
            skipped: imported.skipped,
            duplicates,
            passwords: 0,
            has_settings: false,
        }))
    })
    .await
    .map_err(|_| "Import worker stopped")?
}

fn read_import(mut reader: impl Read) -> Result<(bool, Vec<u8>), String> {
    let mut bytes = Vec::new();
    (&mut reader)
        .take(8)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read import file")?;
    let backup = session_backup::has_header(&bytes);
    let limit = if backup {
        session_backup::MAX_FILE
    } else {
        transfer::MAX_BYTES
    };
    reader
        .take((limit + 1 - bytes.len()) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read import file")?;
    Ok((backup, bytes))
}

#[cfg(feature = "capture")]
static FIXTURE_BACKUP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
pub fn capture_backup_import(window: WebviewWindow, state: State<Backend>) -> Result<(), String> {
    main_only(&window)?;
    #[cfg(feature = "capture")]
    if lock(&state.config)?.fixture {
        FIXTURE_BACKUP.store(true, std::sync::atomic::Ordering::Relaxed);
        return Ok(());
    }
    let _ = state;
    Err("Unavailable outside fixtures".into())
}

// Bound native prompts and memory-hard KDF work to one backup at a time.
pub(crate) static BACKUP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(crate) struct Prompts {
    open: (&'static str, &'static str),
    create: (&'static str, &'static str),
    confirm: (&'static str, &'static str),
}
const BACKUP_PROMPTS: Prompts = Prompts {
    open: ("Open YuuTerm backup", "Enter the backup passphrase."),
    create: (
        "Export sessions and saved passwords",
        "Choose a new backup passphrase of at least 12 characters. Do not enter your Windows password.",
    ),
    confirm: (
        "Confirm YuuTerm backup",
        "Repeat the passphrase to authorize exporting saved passwords.",
    ),
};
pub(crate) const SYNC_PROMPTS: Prompts = Prompts {
    open: (
        "Join YuuTerm sync",
        "Enter the sync passphrase from your other PC.",
    ),
    create: (
        "Set up YuuTerm sync",
        "Choose a new sync passphrase of at least 12 characters. Do not enter your Windows password.",
    ),
    confirm: (
        "Confirm YuuTerm sync",
        "Repeat the passphrase. You need it on every PC you sync.",
    ),
};

fn request_passphrase(
    prompts: &Prompts,
    creating: bool,
    mut prompt: impl FnMut(&str, &str) -> Result<Option<credentials::Secret>, String>,
) -> Result<Option<credentials::Secret>, String> {
    if !creating {
        return prompt(prompts.open.0, prompts.open.1);
    }
    let Some(first) = prompt(prompts.create.0, prompts.create.1)? else {
        return Ok(None);
    };
    let value = first.expose_for_authentication();
    if value.trim().chars().count() < 12 {
        return Err("Use a passphrase of at least 12 characters".into());
    }
    let Some(second) = prompt(prompts.confirm.0, prompts.confirm.1)? else {
        return Ok(None);
    };
    if value != second.expose_for_authentication() {
        return Err("The passphrases do not match".into());
    }
    Ok(Some(first))
}

pub(crate) async fn passphrase(
    window: &WebviewWindow,
    prompts: &'static Prompts,
    creating: bool,
) -> Result<Option<credentials::Secret>, String> {
    let parent = window
        .hwnd()
        .map_err(|_| "Cannot open passphrase prompt")?
        .0 as usize;
    let (send, receive) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            let result = request_passphrase(prompts, creating, |caption, message| {
                credentials::dialog::Dialog {
                    caption,
                    message,
                    username: "",
                    kind: credentials::dialog::Kind::Passphrase,
                    remember: false,
                    notice: "",
                }
                .show(windows::Win32::Foundation::HWND(parent as *mut _))
                .map(|result| result.map(|p| p.secret))
            });
            let _ = send.send(result);
        })
        .map_err(|_| "Cannot open passphrase prompt")?;
    receive.await.map_err(|_| "Passphrase prompt closed")?
}

#[derive(Serialize)]
pub struct BackupResult {
    passwords: usize,
}

#[tauri::command]
pub async fn profiles_backup_export(
    window: WebviewWindow,
    state: State<'_, Backend>,
) -> Result<Option<BackupResult>, String> {
    main_only(&window)?;
    let _guard = BACKUP
        .try_lock()
        .map_err(|_| "Another backup operation is running")?;
    let prefs = {
        let config = lock(&state.config)?;
        if config.fixture {
            return Err("Backup export unavailable in fixtures".into());
        }
        config.prefs.clone()
    };
    let Some(path) = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_title("Export encrypted YuuTerm backup")
        .add_filter("Encrypted YuuTerm backup", &["ytbackup"])
        .set_file_name("YuuTerm.ytbackup")
        .save_file()
        .await
    else {
        return Ok(None);
    };
    let Some(secret) = passphrase(&window, &BACKUP_PROMPTS, true).await? else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let (bytes, passwords) = session_backup::export(&prefs, &secret)?;
        write_export(path.path(), &bytes)?;
        Ok(Some(BackupResult { passwords }))
    })
    .await
    .map_err(|_| "Backup export worker stopped")?
}

async fn backup_import(
    window: &WebviewWindow,
    state: &Backend,
    bytes: Vec<u8>,
) -> Result<Option<Preview>, String> {
    let _guard = BACKUP
        .try_lock()
        .map_err(|_| "Another backup operation is running")?;
    {
        let config = lock(&state.config)?;
        if !config.can_save || config.fixture {
            return Err("Backup import requires writable settings".into());
        }
    }
    session_backup::check_file(&bytes)?;
    let Some(secret) = passphrase(window, &BACKUP_PROMPTS, false).await? else {
        return Ok(None);
    };
    let contents =
        tauri::async_runtime::spawn_blocking(move || session_backup::open(&bytes, &secret))
            .await
            .map_err(|_| "Backup import worker stopped")??;
    backup_review(window, state, contents)
}

fn backup_review(
    window: &WebviewWindow,
    state: &Backend,
    contents: session_backup::Contents,
) -> Result<Option<Preview>, String> {
    let session_backup::Contents {
        profiles,
        passwords,
        settings,
    } = contents;
    let has_settings = settings.is_some();
    let preview = if profiles.is_empty() {
        Vec::new()
    } else {
        let config = lock(&state.config)?;
        let merged = transfer::restore_copies(&config.prefs, &profiles)?;
        merged
            .profiles
            .into_iter()
            .skip(config.prefs.profiles.len())
            .collect()
    };
    let token = state
        .next_edit
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let count = passwords.len();
    *lock(&state.pending_import)? = Some(Draft {
        token,
        profiles,
        passwords: Some(passwords),
        settings,
    });
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(300)).await;
        let state = app.state::<Backend>();
        if let Ok(mut pending) = lock(&state.pending_import)
            && pending.as_ref().is_some_and(|p| p.token == token)
        {
            *pending = None;
        }
    });
    Ok(Some(Preview {
        token,
        profiles: preview,
        format: "YuuTerm encrypted",
        skipped: Vec::new(),
        duplicates: 0,
        passwords: count,
        has_settings,
    }))
}

#[tauri::command]
pub fn profiles_import_cancel(
    window: WebviewWindow,
    state: State<Backend>,
    token: u64,
) -> Result<(), String> {
    main_only(&window)?;
    let mut pending = lock(&state.pending_import)?;
    if pending.as_ref().is_some_and(|p| p.token == token) {
        *pending = None;
    }
    Ok(())
}

fn restore_base(
    current: &Preferences,
    settings: Option<&Preferences>,
    replace: bool,
    empty: bool,
) -> Result<Preferences, String> {
    if !replace {
        if empty {
            return Err("Select settings to restore this backup".into());
        }
        return Ok(current.clone());
    }
    let mut base = settings.ok_or("This backup has no settings")?.clone();
    base.profiles = current.profiles.clone();
    base.behavior.ai_access = current.behavior.ai_access;
    base.validate()?;
    Ok(base)
}

#[tauri::command]
pub async fn profiles_import_apply(
    window: WebviewWindow,
    token: u64,
    restore_settings: Option<bool>,
) -> Result<Preferences, String> {
    main_only(&window)?;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Backend>();
        let mut c = lock(&state.config)?;
        let capture_only = cfg!(feature = "capture") && c.fixture;
        if !c.can_save && !capture_only {
            return Err("Settings saving is disabled".into());
        }
        let mut pending = lock(&state.pending_import)?;
        let draft = pending
            .as_ref()
            .filter(|p| p.token == token)
            .ok_or("Import preview expired; choose the file again")?;
        let candidate = if let Some(passwords) = &draft.passwords {
            if c.fixture {
                return Err("Credential migration unavailable in fixtures".into());
            }
            let base = restore_base(
                &c.prefs,
                draft.settings.as_ref(),
                restore_settings.unwrap_or(false),
                draft.profiles.is_empty(),
            )?;
            session_backup::restore(&base, &draft.profiles, passwords)?
        } else {
            let candidate = transfer::merge(&c.prefs, &draft.profiles)?;
            if !capture_only {
                config::save(&candidate)?;
            }
            candidate
        };
        credentials::dialog::apply_theme(&candidate);
        c.prefs = candidate.clone();
        *pending = None;
        Ok(candidate)
    })
    .await
    .map_err(|_| "Import worker stopped")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_uses_the_versioned_header_and_the_matching_read_limit() {
        let ini = b"YUUTERM_OPTION=1\n[Bookmarks]\n";
        assert_eq!(super::read_import(&ini[..]).unwrap(), (false, ini.to_vec()));
        for version in [1, 2] {
            let mut input = b"YUUTERM".to_vec();
            input.push(version);
            assert!(super::read_import(&input[..]).unwrap().0);
        }
        let (_, data) = super::read_import(std::io::repeat(b'x')).unwrap();
        assert_eq!(data.len(), yuuterm_core::session_transfer::MAX_BYTES + 1);
    }

    #[test]
    fn replace_preferences_requires_consent_and_preserves_local_profiles() {
        let mut local = Preferences::fresh();
        local.profiles.push(Profile {
            id: 1,
            name: "Test".into(),
            host: "local.test".into(),
            ..Default::default()
        });
        let mut incoming = Preferences::fresh();
        incoming.font_size = 22.;
        incoming.behavior.ai_access = true;
        let keep = restore_base(&local, Some(&incoming), false, false).unwrap();
        assert_eq!(keep.font_size, local.font_size);
        let replace = restore_base(&local, Some(&incoming), true, true).unwrap();
        assert_eq!(replace.font_size, 22.);
        assert!(!replace.behavior.ai_access);
        assert_eq!(replace.profiles[0].name, "Test");
        assert!(restore_base(&local, None, true, false).is_err());
        assert!(restore_base(&local, Some(&incoming), false, true).is_err());
    }
    #[test]
    fn backup_passphrase_requires_explicit_confirmation_and_allows_cancellation() {
        let prompt = |creating, responses: &[&str]| {
            let mut answers = responses.iter();
            request_passphrase(&BACKUP_PROMPTS, creating, |_, _| {
                answers
                    .next()
                    .map(|value| credentials::Secret::new(value.as_bytes().to_vec()))
                    .transpose()
            })
        };
        let sample = "synthetic phrase";
        assert!(prompt(true, &[]).unwrap().is_none());
        assert!(prompt(true, &[sample]).unwrap().is_none());
        assert!(prompt(true, &["  too short  "]).is_err());
        assert!(prompt(true, &[sample, "mismatched phrase"]).is_err());
        assert!(prompt(true, &[sample, sample]).unwrap().is_some());
        assert!(prompt(false, &[sample]).unwrap().is_some());
        assert!(prompt(false, &[]).unwrap().is_none());
    }
}
