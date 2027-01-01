//! Queued uploads and downloads. The WebView only holds opaque tokens for
//! local paths chosen in native dialogs or dropped on the window.
use super::*;
use std::{
    collections::BTreeMap,
    path::Path,
    sync::atomic::{AtomicU64, Ordering as AtomicOrdering},
};
use yuuterm_ssh::TransferProgress;

const MAX_STAGED: usize = 1024;
static STAGED: Mutex<BTreeMap<u64, (u64, Staged)>> = Mutex::new(BTreeMap::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

enum Staged {
    Upload(PathBuf),
    Folder(PathBuf),
    SaveAs { local: PathBuf, remote: String },
}

pub(crate) fn discard_session(id: u64) {
    if let Ok(mut staged) = STAGED.lock() {
        staged.retain(|_, (owner, _)| *owner != id);
    }
}
fn stage(id: u64, entry: Staged) -> Result<u64, String> {
    let token = NEXT.fetch_add(1, AtomicOrdering::Relaxed);
    let mut staged = lock(&STAGED)?;
    while staged.len() >= MAX_STAGED {
        staged.pop_first();
    }
    staged.insert(token, (id, entry));
    Ok(token)
}

pub(super) fn stage_folder(id: u64, directory: PathBuf) -> Result<u64, String> {
    stage(id, Staged::Folder(directory))
}

#[derive(Serialize)]
pub(crate) struct QueuedUpload {
    token: u64,
    name: String,
    size: Option<u64>,
}

#[derive(Serialize, Default)]
pub(crate) struct Picked {
    uploads: Vec<QueuedUpload>,
    skipped: Vec<String>,
}

fn queue_uploads(id: u64, paths: Vec<PathBuf>) -> Result<Picked, String> {
    let mut picked = Picked::default();
    for local in paths {
        let name = local
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        let supported = std::fs::symlink_metadata(&local)
            .ok()
            .filter(|m| m.is_file() || m.is_dir());
        match supported {
            Some(metadata) if !name.is_empty() && validate_name(&name).is_ok() => {
                picked.uploads.push(QueuedUpload {
                    token: stage(id, Staged::Upload(local))?,
                    name,
                    size: metadata.is_file().then_some(metadata.len()),
                });
            }
            _ => picked.skipped.push(if name.is_empty() {
                local.to_string_lossy().into()
            } else {
                name
            }),
        }
    }
    Ok(picked)
}

#[tauri::command]
pub(crate) async fn transfer_pick_uploads(
    state: State<'_, Backend>,
    id: u64,
    window: WebviewWindow,
) -> Result<Picked, String> {
    main_only(&window)?;
    if cfg!(feature = "capture") && lock(&state.config)?.fixture {
        let local = PathBuf::from(
            std::env::var("YUUTERM_CAPTURE_PROFILE").map_err(|_| "Fixture path missing")?,
        )
        .with_file_name("retry-test.txt");
        std::fs::write(&local, b"queue test\n".repeat(3000)).map_err(|e| e.to_string())?;
        return queue_uploads(id, vec![local]);
    }
    let files = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_title("Upload files — existing remote names are never overwritten")
        .pick_files()
        .await
        .unwrap_or_default();
    if files.len() > 100 {
        return Err("Choose at most 100 files per batch".into());
    }
    queue_uploads(id, files.into_iter().map(|f| f.path().to_owned()).collect())
}

#[tauri::command]
pub(crate) fn transfer_take_drop(
    id: u64,
    window: WebviewWindow,
    token: u64,
) -> Result<Picked, String> {
    main_only(&window)?;
    let mut dropped = lock(&DROPPED)?;
    match dropped.take() {
        Some(d) if d.token == token && d.at.elapsed() < std::time::Duration::from_secs(30) => {
            drop(dropped);
            queue_uploads(id, d.paths)
        }
        other => {
            *dropped = other;
            Err("This drop expired; drop the files again".into())
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Folder {
    token: u64,
    label: String,
}

#[tauri::command]
pub(crate) async fn transfer_save_as(
    window: WebviewWindow,
    id: u64,
    path: String,
) -> Result<Option<u64>, String> {
    main_only(&window)?;
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_title("Download remote file")
        .set_file_name(safe_name(&path))
        .save_file()
        .await
    else {
        return Ok(None);
    };
    stage(
        id,
        Staged::SaveAs {
            local: file.path().to_owned(),
            remote: path,
        },
    )
    .map(Some)
}
#[tauri::command]
pub(crate) async fn transfer_pick_folder(
    id: u64,
    window: WebviewWindow,
    state: State<'_, Backend>,
) -> Result<Option<Folder>, String> {
    main_only(&window)?;
    let fixture = cfg!(feature = "capture") && lock(&state.config)?.fixture;
    let folder = if fixture {
        let folder = PathBuf::from(
            std::env::var("YUUTERM_CAPTURE_PROFILE").map_err(|_| "Fixture path missing")?,
        )
        .with_file_name("downloads");
        tokio::fs::create_dir_all(&folder)
            .await
            .map_err(|e| e.to_string())?;
        Some(folder)
    } else {
        rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .set_title("Choose a download folder — existing files are never overwritten")
            .pick_folder()
            .await
            .map(|f| f.path().to_owned())
    };
    let Some(folder) = folder else {
        return Ok(None);
    };
    let label = folder
        .file_name()
        .unwrap_or(folder.as_os_str())
        .to_string_lossy()
        .into_owned();
    Ok(Some(Folder {
        token: stage(id, Staged::Folder(folder))?,
        label,
    }))
}

/// Picks a free name in `directory`; retries never replace earlier output.
fn free_child(directory: &Path, name: &str) -> Result<PathBuf, String> {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty() && ext.contains(|c: char| c.is_ascii_alphabetic()) =>
        {
            (stem, format!(".{ext}"))
        }
        _ => (name, String::new()),
    };
    (1..=100)
        .map(|n| {
            directory.join(if n == 1 {
                name.to_owned()
            } else {
                format!("{stem} ({n}){extension}")
            })
        })
        .find(|candidate| std::fs::symlink_metadata(candidate).is_err())
        .ok_or_else(|| format!("No free local name for {name}"))
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Job {
    Upload { token: u64, directory: String },
    Download { path: String, folder: u64 },
}

#[derive(Serialize)]
pub(crate) struct JobResult {
    bytes: u64,
    skipped: u64,
}

#[tauri::command]
pub(crate) async fn transfer_run(
    window: WebviewWindow,
    state: State<'_, Backend>,
    id: u64,
    key: u64,
    job: Job,
) -> Result<JobResult, String> {
    main_only(&window)?;
    let (client, lease) = begin_job(&state, id, Some(key))?;
    let action = {
        let staged = lock(&STAGED)?;
        let lookup = |token: &u64| {
            staged
                .get(token)
                .filter(|(owner, _)| *owner == id)
                .map(|(_, entry)| entry)
        };
        match job {
            Job::Upload { token, directory } => {
                let Some(Staged::Upload(local)) = lookup(&token) else {
                    return Err("This upload is no longer available; choose the file again".into());
                };
                if !directory.starts_with('/') || directory.len() > 4096 || directory.contains('\0')
                {
                    return Err("Choose an absolute remote directory".into());
                }
                let name = local
                    .file_name()
                    .and_then(|s| s.to_str())
                    .ok_or("Filename is not Unicode")?;
                validate_name(name).map_err(|e| e.to_string())?;
                let path = format!("{}/{name}", directory.trim_end_matches('/'));
                let local = local.clone();
                if local.is_dir() {
                    FileAction::UploadTree { path, local }
                } else {
                    FileAction::Upload { path, local }
                }
            }
            Job::Download { path, folder } => {
                if !path.starts_with('/') || path.len() > 4096 || path.contains('\0') {
                    return Err("Invalid absolute remote path".into());
                }
                match lookup(&folder) {
                    Some(Staged::SaveAs { remote, local }) if remote == &path => {
                        FileAction::Download {
                            path,
                            local: local.clone(),
                            edit: false,
                        }
                    }
                    Some(Staged::Folder(directory)) => FileAction::DownloadTree {
                        local: free_child(directory, &safe_name(&path))?,
                        path,
                    },
                    _ => return Err("Choose a download destination for this connection".into()),
                }
            }
        }
    };
    let done = client.execute(action, lease.cancel.clone()).await?;
    Ok(JobResult {
        bytes: done.bytes,
        skipped: done.skipped,
    })
}

#[tauri::command]
pub(crate) fn transfer_progress(
    window: WebviewWindow,
    state: State<Backend>,
    id: u64,
    key: u64,
) -> Result<Option<TransferProgress>, String> {
    main_only(&window)?;
    let sessions = lock(&state.sessions)?;
    let Some(session) = sessions.get(&id) else {
        return Ok(None);
    };
    if !lock(&session.file_busy)?
        .as_ref()
        .is_some_and(|job| job.key == Some(key))
    {
        return Ok(None);
    }
    Ok(session.live.subscribe_snapshot().borrow().transfer.clone())
}

#[tauri::command]
pub(crate) fn transfer_forget(window: WebviewWindow, tokens: Vec<u64>) -> Result<(), String> {
    main_only(&window)?;
    let mut staged = lock(&STAGED)?;
    for token in tokens {
        staged.remove(&token);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_child_never_reuses_an_existing_name() {
        let directory = tempfile::tempdir().unwrap();
        assert_eq!(
            free_child(directory.path(), "a.txt").unwrap(),
            directory.path().join("a.txt")
        );
        std::fs::write(directory.path().join("a.txt"), b"x").unwrap();
        assert_eq!(
            free_child(directory.path(), "a.txt").unwrap(),
            directory.path().join("a (2).txt")
        );
        std::fs::create_dir(directory.path().join("app-6.26.0")).unwrap();
        assert_eq!(
            free_child(directory.path(), "app-6.26.0").unwrap(),
            directory.path().join("app-6.26.0 (2)")
        );
        std::fs::create_dir(directory.path().join("logs")).unwrap();
        assert_eq!(
            free_child(directory.path(), "logs").unwrap(),
            directory.path().join("logs (2)")
        );
    }

    #[test]
    fn staged_tokens_are_bounded() {
        let first = stage(0, Staged::Folder(PathBuf::from("first"))).unwrap();
        for _ in 0..MAX_STAGED {
            stage(0, Staged::Folder(PathBuf::new())).unwrap();
        }
        let staged = lock(&STAGED).unwrap();
        assert!(staged.len() <= MAX_STAGED);
        assert!(!staged.contains_key(&first));
    }

    #[test]
    fn jobs_reject_unknown_fields() {
        assert!(
            serde_json::from_str::<Job>(r#"{"kind":"download","path":"/a","folder":1,"x":1}"#)
                .is_err()
        );
        assert!(
            serde_json::from_str::<Job>(r#"{"kind":"upload","token":1,"directory":"/tmp"}"#)
                .is_ok()
        );
    }
}
