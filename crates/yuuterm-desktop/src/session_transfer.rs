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
}
#[derive(Serialize)]
pub struct Preview {
    token: u64,
    profiles: Vec<Profile>,
    format: &'static str,
    skipped: Vec<yuuterm_core::mobaxterm::Skipped>,
    duplicates: usize,
    passwords: usize,
}
fn fixture_file(fixture: bool, importing: bool) -> Result<Option<PathBuf>, String> {
    if cfg!(feature = "capture") && fixture {
        let base = std::env::var("YUUTERM_CAPTURE_PROFILE").map_err(|_| "Fixture path missing")?;
        return Ok(Some(PathBuf::from(base).with_file_name(
            if importing && std::env::var_os("YUUTERM_CAPTURE_MOBA_IMPORT").is_some() {
                "moba-import.ini"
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

fn write_export(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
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
    // Invalidate an earlier review even if this picker is cancelled or invalid.
    *lock(&state.pending_import)? = None;
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let path = fixture_file(fixture, true)?.or_else(|| {
            rfd::FileDialog::new()
                .set_title("Import sessions")
                .add_filter(
                    "YuuTerm or MobaXterm sessions",
                    &["json", "mxtsessions", "ini"],
                )
                .pick_file()
        });
        let Some(path) = path else { return Ok(None) };
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .map_err(|_| "Cannot open import file")?
            .take(transfer::MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Cannot read import file")?;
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
        });
        Ok(Some(Preview {
            token,
            profiles: preview,
            format: imported.format,
            skipped: imported.skipped,
            duplicates,
            passwords: 0,
        }))
    })
    .await
    .map_err(|_| "Import worker stopped")?
}

// Bound native prompts and memory-hard KDF work to one backup at a time.
static BACKUP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn request_passphrase(
    creating: bool,
    mut prompt: impl FnMut(&str, &str) -> Result<Option<credentials::Secret>, String>,
) -> Result<Option<credentials::Secret>, String> {
    if !creating {
        return prompt(
            "Open YuuTerm backup",
            "Enter the backup passphrase in the password field. The user name is ignored.",
        );
    }
    let Some(first) = prompt(
        "Export sessions and saved passwords",
        "Choose a new backup passphrase of at least 12 characters. Do not enter your Windows password.",
    )?
    else {
        return Ok(None);
    };
    let value = first.expose_for_authentication();
    if value.trim().chars().count() < 12 {
        return Err("Use a backup passphrase of at least 12 characters".into());
    }
    let Some(second) = prompt(
        "Confirm YuuTerm backup",
        "Repeat the passphrase to authorize exporting saved passwords.",
    )?
    else {
        return Ok(None);
    };
    if value != second.expose_for_authentication() {
        return Err("Backup passphrases do not match".into());
    }
    Ok(Some(first))
}

async fn passphrase(
    window: &WebviewWindow,
    creating: bool,
) -> Result<Option<credentials::Secret>, String> {
    let parent = window.hwnd().map_err(|_| "Cannot open backup prompt")?.0 as usize;
    let (send, receive) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            let result = request_passphrase(creating, |caption, message| {
                credentials::prompt_once(
                    windows::Win32::Foundation::HWND(parent as *mut _),
                    caption,
                    message,
                    "YuuTerm backup",
                    false,
                )
                .map(|result| result.map(|p| p.secret))
            });
            let _ = send.send(result);
        })
        .map_err(|_| "Cannot open backup prompt")?;
    receive.await.map_err(|_| "Backup prompt closed")?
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
        if config.fixture || !config.prefs.profiles.iter().any(|p| !p.temporary) {
            return Err("No saved sessions available for backup".into());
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
    let Some(secret) = passphrase(&window, true).await? else {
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

#[tauri::command]
pub async fn profiles_backup_preview(
    window: WebviewWindow,
    state: State<'_, Backend>,
) -> Result<Option<Preview>, String> {
    main_only(&window)?;
    let _guard = BACKUP
        .try_lock()
        .map_err(|_| "Another backup operation is running")?;
    *lock(&state.pending_import)? = None;
    {
        let config = lock(&state.config)?;
        #[cfg(feature = "capture")]
        if config.fixture {
            let prefs = config.prefs.clone();
            drop(config);
            let (profiles, passwords) = session_backup::preview_fixture(prefs)?;
            return backup_review(&window, &state, profiles, passwords);
        }
        if !config.can_save || config.fixture {
            return Err("Backup import requires writable settings".into());
        }
    }
    let Some(path) = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_title("Open encrypted YuuTerm backup")
        .add_filter("Encrypted YuuTerm backup", &["ytbackup"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let mut bytes = Vec::new();
        std::fs::File::open(path.path())
            .map_err(|_| "Cannot open backup")?
            .take(session_backup::MAX_FILE as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Cannot read backup")?;
        session_backup::check_file(&bytes)?;
        Ok::<_, String>(bytes)
    })
    .await
    .map_err(|_| "Backup read worker stopped")??;
    let Some(secret) = passphrase(&window, false).await? else {
        return Ok(None);
    };
    let (profiles, passwords) =
        tauri::async_runtime::spawn_blocking(move || session_backup::open(&bytes, &secret))
            .await
            .map_err(|_| "Backup import worker stopped")??;
    backup_review(&window, &state, profiles, passwords)
}

fn backup_review(
    window: &WebviewWindow,
    state: &Backend,
    profiles: Vec<Profile>,
    passwords: session_backup::Passwords,
) -> Result<Option<Preview>, String> {
    let preview = {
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

#[tauri::command]
pub async fn profiles_import_apply(
    window: WebviewWindow,
    token: u64,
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
            session_backup::restore(&c.prefs, &draft.profiles, passwords)?
        } else {
            let candidate = transfer::merge(&c.prefs, &draft.profiles)?;
            if !capture_only {
                config::save(&candidate)?;
            }
            candidate
        };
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
    fn backup_passphrase_requires_explicit_confirmation_and_allows_cancellation() {
        let prompt = |creating, responses: &[&str]| {
            let mut answers = responses.iter();
            request_passphrase(creating, |_, _| {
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
