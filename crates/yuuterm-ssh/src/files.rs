//! Bounded SFTP work, independent of the terminal input/output queue.
use crate::{Snapshot, Wake};
use anyhow::{Context, Result, bail, ensure};
use futures_util::{
    StreamExt,
    future::BoxFuture,
    stream::{FuturesOrdered, FuturesUnordered},
};
use russh_sftp::{
    client::{RawSftpSession, error::Error as SftpError},
    protocol::{FileAttributes, OpenFlags, Packet, StatusCode},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::{Semaphore, mpsc, oneshot, watch},
};
use tokio_util::sync::CancellationToken;

pub const MAX_EDIT: u64 = 64 * 1024 * 1024;
/// Bounds for a directory download: entries visited, nesting depth.
pub const MAX_TREE_ENTRIES: usize = 10_000;
pub const MAX_TREE_DEPTH: usize = 32;
/// Aggregate filename bytes retained for one recursive directory listing.
pub const MAX_TREE_NAME_BYTES: usize = 1024 * 1024;
pub const NOT_EMPTY: &str = "Directory is not empty";
const CHUNK: usize = 32768;
const MAX_REQUESTS: usize = 64;
const FIRST_REQUESTS: usize = 2;
const SLOW_REQUEST: Duration = Duration::from_millis(1500);
const PARALLEL_FILES: usize = 16;
const CANCEL_GRACE: Duration = Duration::from_secs(12);

#[derive(Debug)]
pub enum FileAction {
    Create {
        path: String,
    },
    Mkdir {
        path: String,
    },
    Verify {
        path: String,
    },
    Revision {
        path: String,
    },
    Resolve {
        path: String,
    },
    Properties {
        path: String,
    },
    Rename {
        path: String,
        name: String,
    },
    Delete {
        path: String,
        recursive: bool,
    },
    Permissions {
        path: String,
        mode: u32,
        /// Like `chmod -R`: the same mode for everything inside a directory.
        /// Symlinks and special files are skipped, never followed.
        recursive: bool,
    },
    Download {
        path: String,
        local: PathBuf,
        edit: bool,
    },
    Upload {
        path: String,
        local: PathBuf,
    },
    UploadTree {
        path: String,
        local: PathBuf,
    },
    /// A regular file, or a directory copied recursively into `local`.
    /// Symlinks and special files inside the tree are skipped, never followed.
    DownloadTree {
        path: String,
        local: PathBuf,
    },
    Replace {
        path: String,
        local: PathBuf,
        expected: String,
        expected_local: Option<String>,
    },
}
impl FileAction {
    pub fn path(&self) -> &str {
        match self {
            Self::Create { path }
            | Self::Mkdir { path }
            | Self::Verify { path }
            | Self::Revision { path }
            | Self::Resolve { path }
            | Self::Properties { path }
            | Self::Rename { path, .. }
            | Self::Delete { path, .. }
            | Self::Permissions { path, .. }
            | Self::Download { path, .. }
            | Self::Upload { path, .. }
            | Self::UploadTree { path, .. }
            | Self::DownloadTree { path, .. }
            | Self::Replace { path, .. } => path,
        }
    }
    pub fn changes_remote(&self) -> bool {
        matches!(
            self,
            Self::Create { .. }
                | Self::Mkdir { .. }
                | Self::Rename { .. }
                | Self::Delete { .. }
                | Self::Permissions { .. }
                | Self::Upload { .. }
                | Self::UploadTree { .. }
                | Self::Replace { .. }
        )
    }
    pub(crate) fn unbounded(&self) -> bool {
        matches!(
            self,
            Self::Download { edit: false, .. }
                | Self::DownloadTree { .. }
                | Self::Upload { .. }
                | Self::UploadTree { .. }
        )
    }
    fn validate(&self) -> Result<()> {
        let path = self.path();
        ensure!(
            !path.is_empty() && path.len() <= 4096 && !path.contains('\0'),
            "Invalid remote path"
        );
        ensure!(
            path != "/"
                && path != "."
                && path != ".."
                && !path.ends_with("/.")
                && !path.ends_with("/.."),
            "Choose a concrete file or directory"
        );
        if let Self::Rename { name, .. } = self {
            validate_name(name)?;
        }
        if let Self::Permissions { mode, .. } = self {
            ensure!(*mode <= 0o7777, "Permissions must be between 0000 and 7777");
        }
        Ok(())
    }
}
pub fn validate_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.len() <= 255
            && !matches!(name, "." | "..")
            && !name.contains(['/', '\\', '\0']),
        "Enter a single filename (at most 255 bytes)"
    );
    Ok(())
}

/// Drive-absolute paths returned by Windows OpenSSH (not relative `C:file`).
pub fn windows_drive_path(path: &str) -> bool {
    let path = path.strip_prefix('/').unwrap_or(path).as_bytes();
    path.len() >= 3
        && path[0].is_ascii_alphabetic()
        && path[1] == b':'
        && matches!(path[2], b'/' | b'\\')
}

#[derive(Clone, Debug, Serialize)]
pub struct Properties {
    /// Windows OpenSSH drive paths expose a read-only approximation, not NTFS ACLs.
    pub windows_permissions: bool,
    pub size: Option<u64>,
    pub permissions: Option<u32>,
    pub uid: Option<u32>,
    pub gid: Option<u32>,
    pub mtime: Option<u32>,
    pub directory: bool,
    pub symlink: bool,
}
impl From<FileAttributes> for Properties {
    fn from(a: FileAttributes) -> Self {
        Self {
            windows_permissions: false,
            size: a.size,
            permissions: a.permissions,
            uid: a.uid,
            gid: a.gid,
            mtime: a.mtime,
            directory: a.is_dir(),
            symlink: a.is_symlink(),
        }
    }
}
#[derive(Debug, Serialize)]
pub struct Resolved {
    pub path: String,
    pub directory: bool,
}

pub async fn resolve(sftp: &RawSftpSession, path: &str) -> Result<Resolved> {
    let names = sftp.realpath(path).await?.files;
    ensure!(
        names.len() == 1,
        "Server returned an ambiguous resolved path"
    );
    let path = names[0].filename.clone();
    ensure!(
        path.starts_with('/') && path.len() <= 4096 && !path.contains('\0'),
        "Invalid resolved path"
    );
    let attrs = sftp.lstat(&path).await?.attrs;
    ensure!(
        !attrs.is_symlink() && (attrs.is_dir() || attrs.is_regular()),
        "Link target is unavailable, unresolved or not a regular file/directory"
    );
    Ok(Resolved {
        path,
        directory: attrs.is_dir(),
    })
}

pub fn nano_command(path: &str) -> Result<Vec<u8>> {
    ensure!(
        !windows_drive_path(path),
        "Open in nano requires a POSIX shell; Windows OpenSSH paths are unsupported"
    );
    ensure!(
        path.starts_with('/') && path.len() <= 4096 && !path.chars().any(char::is_control),
        "Invalid terminal editor path"
    );
    Ok(format!("nano -- '{}'\r", path.replace('\'', "'\"'\"'")).into_bytes())
}

#[derive(Debug, Default, Serialize)]
pub struct FileResult {
    pub resolved: Option<Resolved>,
    pub properties: Option<Properties>,
    pub bytes: u64,
    pub fingerprint: Option<String>,
    /// Symlinks and special files left out of a directory download or
    /// recursive permission change.
    pub skipped: u64,
    /// Entries whose permissions were changed.
    pub changed: u64,
}
#[derive(Debug)]
pub(crate) enum Request {
    Browse(String),
    BrowseWait {
        path: String,
        cancel: CancellationToken,
        reply: oneshot::Sender<std::result::Result<String, String>>,
    },
    Action {
        action: FileAction,
        cancel: CancellationToken,
        reply: oneshot::Sender<Result<FileResult, String>>,
    },
    Removed(String),
    Switch(Switch),
}
pub(crate) struct Switch {
    pub admin: Option<russh::Channel<russh::client::Msg>>,
    pub reply: oneshot::Sender<Result<(), String>>,
}
impl std::fmt::Debug for Switch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Switch(admin: {})", self.admin.is_some())
    }
}
#[derive(Clone)]
pub struct FileClient {
    tx: mpsc::Sender<Request>,
    session: CancellationToken,
}
impl FileClient {
    /// Complete only when the canonical directory/listing has been published.
    pub async fn browse(&self, path: String) -> std::result::Result<String, String> {
        if path.len() > 4096 || path.contains('\0') {
            return Err("Invalid directory path".into());
        }
        let cancel = self.session.child_token();
        let _guard = cancel.clone().drop_guard();
        let (reply, received) = oneshot::channel();
        tokio::select! {
            biased;
            _=cancel.cancelled()=>Err("Original connection closed".into()),
            result=tokio::time::timeout(Duration::from_secs(25),async {
                self.tx.send(Request::BrowseWait {path,cancel:cancel.clone(),reply}).await.map_err(|_| "SFTP is unavailable".to_owned())?;
                received.await.map_err(|_| "SFTP directory request stopped".to_owned())?
            })=>result.unwrap_or_else(|_|Err("Directory request timed out".into())),
        }
    }
    pub(crate) fn new(tx: mpsc::Sender<Request>, session: CancellationToken) -> Self {
        Self { tx, session }
    }
    pub async fn execute(
        &self,
        action: FileAction,
        cancel: CancellationToken,
    ) -> Result<FileResult, String> {
        action.validate().map_err(|e| e.to_string())?;
        if self.session.is_cancelled() || cancel.is_cancelled() {
            return Err("Original connection or operation was cancelled".into());
        }
        let deleting = matches!(&action, FileAction::Delete { .. });
        let (reply, mut rx) = oneshot::channel();
        self.tx
            .try_send(Request::Action {
                action,
                cancel: cancel.clone(),
                reply,
            })
            .map_err(|_| "SFTP is busy or unavailable")?;
        tokio::select! {
            biased;
            _=self.session.cancelled()=>{
                cancel.cancel();
                Err("Original connection closed; remote result may be uncertain. Refresh before retrying.".into())
            },
            _=cancel.cancelled(), if deleting=>match tokio::time::timeout(CANCEL_GRACE,&mut rx).await {
                Ok(Ok(result))=>result,
                _=>Err("Cancelled; the last deletion was not confirmed. Refresh before retrying.".into()),
            },
            _=cancel.cancelled()=>Err("Cancelled; partial files may remain. Refresh/reconnect before retrying.".into()),
            result=&mut rx=>result.unwrap_or_else(|_|Err("SFTP closed; remote result may be uncertain. Refresh before retrying.".into())),
        }
    }
}

pub(crate) async fn execute(
    sftp: &RawSftpSession,
    action: &FileAction,
    posix_rename: bool,
    state: &watch::Sender<Snapshot>,
    wake: &Wake,
) -> Result<FileResult> {
    action.validate()?;
    let path = action.path();
    let transfer = Transfer::new(sftp, state, wake);
    match action {
        FileAction::Mkdir { .. } => {
            sftp.mkdir(
                path,
                FileAttributes {
                    permissions: Some(0o700),
                    ..Default::default()
                },
            )
            .await?;
            Ok(FileResult::default())
        }
        FileAction::Create { .. } => {
            let handle = sftp
                .open(
                    path,
                    OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE,
                    FileAttributes {
                        permissions: Some(0o600),
                        ..Default::default()
                    },
                )
                .await?
                .handle;
            sftp.close(handle).await?;
            Ok(FileResult::default())
        }
        FileAction::Verify { .. } => Ok(FileResult {
            fingerprint: Some(remote_hash(&transfer, path).await?.0),
            ..Default::default()
        }),
        FileAction::Revision { .. } => {
            let attrs = regular(sftp, path, Some(MAX_EDIT)).await?;
            Ok(FileResult {
                fingerprint: Some(metadata_revision(&attrs)),
                ..Default::default()
            })
        }
        FileAction::Resolve { .. } => Ok(FileResult {
            resolved: Some(resolve(sftp, path).await?),
            ..Default::default()
        }),
        FileAction::Properties { .. } => {
            let mut properties: Properties = sftp.lstat(path).await?.attrs.into();
            properties.windows_permissions = windows_drive_path(path);
            Ok(FileResult {
                properties: Some(properties),
                ..Default::default()
            })
        }
        FileAction::Rename { name, .. } => {
            let parent = path
                .rsplit_once('/')
                .map_or(".", |(p, _)| if p.is_empty() { "/" } else { p });
            let target = format!("{}/{name}", parent.trim_end_matches('/'));
            ensure_missing(sftp, &target).await?;
            sftp.rename(path, target).await?;
            Ok(FileResult::default())
        }
        FileAction::Delete { recursive, .. } => {
            delete(sftp, path, *recursive, &CancellationToken::new()).await
        }
        FileAction::Permissions {
            mode, recursive, ..
        } => {
            let attrs = sftp.lstat(path).await?.attrs;
            ensure!(
                attrs.permissions.is_some() && !attrs.is_symlink(),
                "Permissions on symlinks or unknown file types are not changed"
            );
            if *recursive && attrs.is_dir() {
                ensure!(
                    !windows_drive_path(path),
                    "Recursive permissions are not available for Windows drive paths"
                );
                return chmod_tree(sftp, path, *mode).await;
            }
            set_mode(sftp, path, *mode).await?;
            Ok(FileResult {
                changed: 1,
                ..Default::default()
            })
        }
        FileAction::Download { local, edit, .. } => {
            let target = resolve(sftp, path).await?;
            ensure!(!target.directory, "Choose a regular file, not a directory");
            let limit = edit.then_some(MAX_EDIT);
            download(&transfer, &target.path, local, limit, Target::Replace).await
        }
        FileAction::DownloadTree { local, .. } => download_tree(&transfer, path, local).await,
        FileAction::Upload { local, .. } => {
            ensure_missing(sftp, path).await?;
            upload(&transfer, path, local, None, None, posix_rename).await
        }
        FileAction::UploadTree { local, .. } => {
            upload_tree(&transfer, path, local, posix_rename).await
        }
        FileAction::Replace {
            local,
            expected,
            expected_local,
            ..
        } => {
            let expected = Some((expected, expected_local.as_deref()));
            upload(&transfer, path, local, expected, None, posix_rename).await
        }
    }
}

#[cfg(test)]
mod browse_tests {
    use super::*;
    #[tokio::test]
    async fn cancelled_browse_calls_cancel_the_queued_request_and_ignore_late_replies() {
        let (tx, mut rx) = mpsc::channel(1);
        let session = CancellationToken::new();
        let client = FileClient::new(tx, session.clone());
        let task = tokio::spawn(async move { client.browse("/fixture".into()).await });
        let Request::BrowseWait { cancel, reply, .. } = rx.recv().await.unwrap() else {
            panic!("Wrong request")
        };
        session.cancel();
        assert!(task.await.unwrap().is_err());
        assert!(cancel.is_cancelled());
        assert!(reply.send(Ok("/late".into())).is_err());
    }
    #[tokio::test]
    async fn dropped_browse_future_cancels_its_pending_request() {
        let (tx, mut rx) = mpsc::channel(1);
        let session = CancellationToken::new();
        let client = FileClient::new(tx, session.clone());
        let task = tokio::spawn(async move { client.browse("/fixture".into()).await });
        let Request::BrowseWait { cancel, .. } = rx.recv().await.unwrap() else {
            panic!("Wrong request")
        };
        task.abort();
        let _ = task.await;
        assert!(cancel.is_cancelled());
        assert!(!session.is_cancelled());
    }
}
async fn ensure_missing(sftp: &RawSftpSession, path: &str) -> Result<()> {
    match sftp.lstat(path).await {
        Err(SftpError::Status(s)) if s.status_code == StatusCode::NoSuchFile => Ok(()),
        Ok(_) => bail!("Destination already exists; no file was overwritten"),
        Err(e) => Err(e.into()),
    }
}
async fn regular(sftp: &RawSftpSession, path: &str, limit: Option<u64>) -> Result<FileAttributes> {
    let attrs = sftp.lstat(path).await?.attrs;
    ensure!(
        attrs.is_regular() && !attrs.is_symlink(),
        "Choose a regular file; symlinks and special files are not transferred"
    );
    if let Some(limit) = limit {
        ensure!(
            attrs.size.is_some_and(|s| s <= limit),
            "File exceeds the {} MiB edit limit or has unknown size",
            limit / 1024 / 1024
        );
    }
    Ok(attrs)
}
fn fingerprint(attrs: &FileAttributes, hash: Sha256) -> String {
    format!(
        "{}:{}",
        metadata_revision(attrs),
        crate::hex::lower(hash.finalize())
    )
}
pub fn metadata_revision(attrs: &FileAttributes) -> String {
    format!(
        "{:?}:{:?}:{:?}:{:?}:{:?}",
        attrs.size, attrs.permissions, attrs.uid, attrs.gid, attrs.mtime
    )
}
struct Transfer<'a> {
    sftp: &'a RawSftpSession,
    state: &'a watch::Sender<Snapshot>,
    wake: &'a Wake,
    done: AtomicU64,
    shown: Mutex<Option<Instant>>,
    permits: Semaphore,
    requests: AtomicUsize,
    stopped: AtomicBool,
}
impl<'a> Transfer<'a> {
    fn new(sftp: &'a RawSftpSession, state: &'a watch::Sender<Snapshot>, wake: &'a Wake) -> Self {
        Self {
            sftp,
            state,
            wake,
            done: AtomicU64::new(0),
            shown: Mutex::new(None),
            permits: Semaphore::new(FIRST_REQUESTS),
            requests: AtomicUsize::new(FIRST_REQUESTS),
            stopped: AtomicBool::new(false),
        }
    }
    async fn paced<T>(&self, work: impl Future<Output = T>) -> Result<T> {
        let permit = self.permits.acquire().await?;
        let started = Instant::now();
        let output = work.await;
        let change = |next: fn(usize) -> Option<usize>| {
            self.requests
                .try_update(Ordering::Relaxed, Ordering::Relaxed, next)
                .is_ok()
        };
        if started.elapsed() > SLOW_REQUEST {
            if change(|n| (n > 1).then(|| n - 1)) {
                permit.forget();
            }
        } else if change(|n| (n < MAX_REQUESTS).then_some(n + 1)) {
            self.permits.add_permits(1);
        }
        Ok(output)
    }
    fn report(&self, upload: bool, bytes: u64, total: u64, force: bool) {
        let bytes = self.done.fetch_add(bytes, Ordering::Relaxed) + bytes;
        let Ok(mut shown) = self.shown.lock() else {
            return;
        };
        if !force && shown.is_some_and(|at| at.elapsed() < Duration::from_millis(150)) {
            return;
        }
        *shown = Some(Instant::now());
        let verb = if upload { "Uploading" } else { "Downloading" };
        self.state.send_modify(|s| {
            s.files_status = format!("{verb} · {bytes} bytes");
            s.transfer = Some(crate::TransferProgress {
                upload,
                bytes,
                total: Some(total),
            });
        });
        (self.wake)();
    }
    async fn block(&self, handle: &str, offset: u64, length: usize) -> Result<Vec<u8>> {
        let mut block = Vec::new();
        while block.len() < length {
            let missing = length - block.len();
            let read = self
                .sftp
                .read(handle, offset + block.len() as u64, missing as u32);
            match self.paced(read).await? {
                Ok(data) => {
                    ensure!(
                        !data.data.is_empty() && data.data.len() <= missing,
                        "Invalid SFTP data length"
                    );
                    if block.is_empty() {
                        block = data.data;
                    } else {
                        block.extend_from_slice(&data.data);
                    }
                }
                Err(SftpError::Status(s)) if s.status_code == StatusCode::Eof => break,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(block)
    }
    async fn read(
        &self,
        handle: &str,
        expected: u64,
        limit: Option<u64>,
        hash: &mut Sha256,
        mut target: Option<(&mut tokio::fs::File, u64)>,
    ) -> Result<u64> {
        let mut blocks = FuturesOrdered::new();
        let (mut asked, mut offset) = (0u64, 0u64);
        loop {
            while blocks.len() < MAX_REQUESTS && asked < expected {
                let length = (expected - asked).min(CHUNK as u64) as usize;
                blocks.push_back(self.block(handle, asked, length));
                asked += length as u64;
            }
            if expected == 0 {
                blocks.push_back(self.block(handle, asked, CHUNK));
                asked += CHUNK as u64;
            }
            let Some(block) = blocks.next().await else {
                break;
            };
            let block = block?;
            ensure!(
                !self.stopped.load(Ordering::Relaxed),
                "Stopped because another file failed"
            );
            let complete = offset + block.len() as u64 == asked.min(offset + CHUNK as u64);
            offset += block.len() as u64;
            ensure!(
                limit.is_none_or(|limit| offset <= limit),
                "File grew beyond the edit limit"
            );
            hash.update(&block);
            if let Some((file, total)) = target.as_mut() {
                file.write_all(&block).await?;
                self.report(false, block.len() as u64, *total, false);
            }
            if !complete {
                break;
            }
        }
        Ok(offset)
    }
}
#[derive(Clone, Copy)]
enum Target {
    Replace,
    New,
    Tree { total: u64 },
}

async fn remote_hash(transfer: &Transfer<'_>, path: &str) -> Result<(String, FileAttributes)> {
    let sftp = transfer.sftp;
    let attrs = regular(sftp, path, Some(MAX_EDIT)).await?;
    let handle = sftp
        .open(path, OpenFlags::READ, FileAttributes::default())
        .await?
        .handle;
    let result = async {
        let mut hash = Sha256::new();
        let expected = attrs.size.unwrap_or(0);
        let mut offset = transfer
            .read(&handle, expected, Some(MAX_EDIT), &mut hash, None)
            .await?;
        if expected > 0 && offset == expected {
            offset += transfer.block(&handle, offset, 1).await?.len() as u64;
        }
        ensure!(
            Some(offset) == attrs.size,
            "Remote file changed during verification"
        );
        Ok((fingerprint(&attrs, hash), attrs))
    }
    .await;
    let closed = sftp.close(handle).await;
    let result = result?;
    closed?;
    Ok(result)
}

async fn download(
    transfer: &Transfer<'_>,
    path: &str,
    local: &Path,
    limit: Option<u64>,
    target: Target,
) -> Result<FileResult> {
    let sftp = transfer.sftp;
    let mut attrs = regular(sftp, path, limit).await?;
    let expected = attrs.size.unwrap_or(0);
    let total = match target {
        Target::Tree { total } => total,
        _ => expected,
    };
    let parent = local
        .parent()
        .context("Destination has no parent directory")?;
    let partial = parent.join(format!(".yuuterm-{:032x}.part", rand::random::<u128>()));
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&partial)
        .await?;
    let handle = sftp
        .open(path, OpenFlags::READ, FileAttributes::default())
        .await?
        .handle;
    let result = async {
        let mut hash = Sha256::new();
        transfer.report(false, 0, total, false);
        let offset = transfer
            .read(
                &handle,
                expected,
                limit,
                &mut hash,
                Some((&mut file, total)),
            )
            .await?;
        if offset < expected {
            attrs = sftp.fstat(&handle).await?.attrs;
            ensure!(
                attrs.size == Some(offset),
                "Remote file changed size during download; partial retained"
            );
        }
        if matches!(target, Target::Tree { .. }) {
            file.flush().await?;
        } else {
            file.sync_all().await?;
            transfer.report(false, 0, total, true);
        }
        Ok(FileResult {
            bytes: offset,
            properties: Some(attrs.clone().into()),
            fingerprint: Some(fingerprint(&attrs, hash)),
            ..Default::default()
        })
    }
    .await;
    let closed = sftp.close(handle).await;
    drop(file);
    let result =
        result.with_context(|| format!("Partial download retained at {}", partial.display()))?;
    closed?;
    ensure!(
        matches!(target, Target::Replace) || tokio::fs::symlink_metadata(local).await.is_err(),
        "{} was created during the download and is not overwritten; the download is at {}",
        local.display(),
        partial.display()
    );
    tokio::fs::rename(&partial, local).await.with_context(|| {
        format!(
            "Could not finish download; partial retained at {}",
            partial.display()
        )
    })?;
    Ok(result)
}

/// Map a remote filename to a name Windows accepts.
pub fn windows_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .take(100)
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim_end_matches(['.', ' ']);
    // Windows ignores spaces before the extension when matching device names.
    let stem = cleaned
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|rest| {
            let mut digits = rest.chars();
            digits
                .next()
                .is_some_and(|d| d.is_ascii_digit() || "¹²³".contains(d))
                && digits.next().is_none()
        })
    };
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || numbered("COM")
        || numbered("LPT");
    if cleaned.is_empty() || reserved {
        format!("remote-{cleaned}")
    } else {
        cleaned.to_owned()
    }
}

pub(crate) async fn list(
    sftp: &RawSftpSession,
    path: &str,
) -> Result<Vec<(String, FileAttributes)>> {
    let handle = sftp.opendir(path).await?.handle;
    let result = async {
        let mut entries = Vec::new();
        let mut name_bytes = 0usize;
        loop {
            match sftp.readdir(handle.clone()).await {
                Ok(batch) => {
                    ensure!(
                        !batch.files.is_empty(),
                        "Server returned an empty directory batch"
                    );
                    for f in batch.files {
                        if f.filename == "." || f.filename == ".." {
                            continue;
                        }
                        ensure!(
                            !f.filename.is_empty()
                                && !f.filename.contains(['/', '\0'])
                                && entries.len() < MAX_TREE_ENTRIES,
                            "Server returned an invalid or oversized directory listing"
                        );
                        name_bytes = name_bytes.saturating_add(f.filename.len());
                        ensure!(
                            name_bytes <= MAX_TREE_NAME_BYTES,
                            "Directory listing exceeds the 1 MiB filename budget"
                        );
                        entries.push((f.filename, f.attrs));
                    }
                }
                Err(SftpError::Status(s)) if s.status_code == StatusCode::Eof => break,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(entries)
    }
    .await;
    let _ = sftp.close(handle).await;
    result
}

async fn set_mode(sftp: &RawSftpSession, path: &str, mode: u32) -> Result<()> {
    sftp.setstat(
        path,
        FileAttributes {
            permissions: Some(mode),
            ..Default::default()
        },
    )
    .await?;
    Ok(())
}

/// Lists the whole tree first and changes directories deepest first, so a mode
/// without read or execute cannot stop the walk halfway.
async fn chmod_tree(sftp: &RawSftpSession, path: &str, mode: u32) -> Result<FileResult> {
    let root = path.trim_end_matches('/').to_owned();
    let mut result = FileResult::default();
    let mut directories = vec![root.clone()];
    let mut files = Vec::new();
    let mut pending = vec![(root, 0)];
    while let Some((remote, depth)) = pending.pop() {
        for (name, attrs) in list(sftp, &remote).await? {
            ensure!(
                directories.len() + files.len() < MAX_TREE_ENTRIES,
                "Recursive permissions stopped at {MAX_TREE_ENTRIES} entries; nothing was changed"
            );
            let child = format!("{remote}/{name}");
            ensure!(
                child.len() <= 4096,
                "Remote child path exceeds the 4096-byte limit; nothing was changed"
            );
            if attrs.is_symlink() || !(attrs.is_dir() || attrs.is_regular()) {
                result.skipped += 1;
            } else if attrs.is_dir() {
                ensure!(
                    depth < MAX_TREE_DEPTH,
                    "{child} is nested deeper than {MAX_TREE_DEPTH} levels; nothing was changed"
                );
                directories.push(child.clone());
                pending.push((child, depth + 1));
            } else {
                files.push(child);
            }
        }
    }
    // Parents are listed before their children, so reversing puts children first.
    for target in files.iter().chain(directories.iter().rev()) {
        set_mode(sftp, target, mode).await.with_context(|| {
            format!(
                "{target}: recursive permissions stopped after {} entries",
                result.changed
            )
        })?;
        result.changed += 1;
    }
    Ok(result)
}

pub(crate) async fn delete(
    sftp: &RawSftpSession,
    path: &str,
    recursive: bool,
    cancel: &CancellationToken,
) -> Result<FileResult> {
    ensure!(!cancel.is_cancelled(), "Cancelled; nothing was deleted");
    let attrs = sftp.lstat(path).await?.attrs;
    if attrs.is_dir() && recursive {
        return delete_tree(sftp, path, cancel).await;
    }
    if attrs.is_dir() {
        if let Err(error) = sftp.rmdir(path).await {
            ensure!(list(sftp, path).await?.is_empty(), NOT_EMPTY);
            return Err(error.into());
        }
    } else {
        sftp.remove(path).await?;
    }
    Ok(FileResult {
        changed: 1,
        ..Default::default()
    })
}

async fn delete_tree(
    sftp: &RawSftpSession,
    path: &str,
    cancel: &CancellationToken,
) -> Result<FileResult> {
    let root = path.trim_end_matches('/').to_owned();
    ensure!(!root.is_empty(), "The root directory is never deleted");
    let mut directories = vec![root.clone()];
    let mut files = Vec::new();
    let mut pending = vec![(root, 0)];
    while let Some((remote, depth)) = pending.pop() {
        ensure!(!cancel.is_cancelled(), "Cancelled; nothing was deleted");
        for (name, attrs) in list(sftp, &remote).await? {
            ensure!(
                directories.len() + files.len() < MAX_TREE_ENTRIES,
                "Deleting stopped at {MAX_TREE_ENTRIES} entries; nothing was deleted"
            );
            let child = format!("{remote}/{name}");
            ensure!(
                child.len() <= 4096,
                "Remote child path exceeds the 4096-byte limit; nothing was deleted"
            );
            if attrs.is_dir() && !attrs.is_symlink() {
                ensure!(
                    depth < MAX_TREE_DEPTH,
                    "{child} is nested deeper than {MAX_TREE_DEPTH} levels; nothing was deleted"
                );
                directories.push(child.clone());
                pending.push((child, depth + 1));
            } else {
                files.push(child);
            }
        }
    }
    let mut result = FileResult::default();
    for target in &files {
        ensure!(
            !cancel.is_cancelled(),
            "Cancelled after {} deleted entries; the rest was kept",
            result.changed
        );
        sftp.remove(target).await.with_context(|| {
            format!(
                "{target}: deleting stopped after {} entries",
                result.changed
            )
        })?;
        result.changed += 1;
    }
    for target in directories.iter().rev() {
        ensure!(
            !cancel.is_cancelled(),
            "Cancelled after {} deleted entries; the rest was kept",
            result.changed
        );
        sftp.rmdir(target).await.with_context(|| {
            format!(
                "{target}: deleting stopped after {} entries",
                result.changed
            )
        })?;
        result.changed += 1;
    }
    Ok(result)
}

async fn download_tree(transfer: &Transfer<'_>, path: &str, local: &Path) -> Result<FileResult> {
    let sftp = transfer.sftp;
    let attrs = sftp.lstat(path).await?.attrs;
    if !attrs.is_dir() || attrs.is_symlink() {
        return download(transfer, path, local, None, Target::New).await;
    }
    let mut result = FileResult::default();
    let mut directories = Vec::new();
    let mut files = Vec::new();
    let (mut visited, mut total, mut depth) = (0, 0u64, 0);
    let mut level = vec![(path.trim_end_matches('/').to_owned(), local.to_owned())];
    while !level.is_empty() {
        let mut next = Vec::new();
        // Drain open handles before checking each batch. A whole level can
        // exceed the tree limit many times over before we count its children.
        for batch in level.chunks(PARALLEL_FILES) {
            let jobs = batch
                .iter()
                .map(|(remote, _)| -> BoxFuture<'_, _> { Box::pin(list(sftp, remote)) });
            for ((remote, target), entries) in batch.iter().zip(in_order(jobs).await) {
                let mut names = std::collections::HashSet::new();
                for (name, attrs) in entries? {
                    visited += 1;
                    ensure!(
                        visited <= MAX_TREE_ENTRIES,
                        "The directory has more than {MAX_TREE_ENTRIES} entries; nothing was downloaded"
                    );
                    let child = format!("{remote}/{name}");
                    ensure!(
                        child.len() <= 4096,
                        "Remote child path exceeds the 4096-byte limit; nothing was downloaded"
                    );
                    let local_name = windows_name(&name);
                    ensure!(
                        names.insert(local_name.to_lowercase()),
                        "{child} collides with another name on Windows; nothing was downloaded"
                    );
                    let local_child = target.join(&local_name);
                    if attrs.is_symlink() || !(attrs.is_dir() || attrs.is_regular()) {
                        result.skipped += 1;
                    } else if attrs.is_dir() {
                        ensure!(
                            depth < MAX_TREE_DEPTH,
                            "{child} is nested deeper than {MAX_TREE_DEPTH} levels"
                        );
                        next.push((child, local_child));
                    } else {
                        total = total.saturating_add(attrs.size.unwrap_or(0));
                        files.push((child, local_child));
                    }
                }
                directories.push(target.clone());
            }
        }
        level = next;
        depth += 1;
    }
    for directory in &directories {
        tokio::fs::create_dir(directory)
            .await
            .with_context(|| format!("Cannot create {}", directory.display()))?;
    }
    let jobs = files.iter().map(|(remote, local)| -> BoxFuture<'_, _> {
        Box::pin(async move {
            download(transfer, remote, local, None, Target::Tree { total })
                .await
                .with_context(|| format!("{remote}: directory download stopped"))
        })
    });
    result.bytes = every_file(transfer, jobs).await?;
    transfer.report(false, 0, total, true);
    Ok(result)
}

async fn in_order<'a, T>(mut jobs: impl Iterator<Item = BoxFuture<'a, T>>) -> Vec<T> {
    let mut running = FuturesOrdered::new();
    let mut done = Vec::new();
    loop {
        while running.len() < PARALLEL_FILES
            && let Some(job) = jobs.next()
        {
            running.push_back(job);
        }
        match running.next().await {
            Some(output) => done.push(output),
            None => return done,
        }
    }
}

async fn every_file<'a>(
    transfer: &Transfer<'_>,
    mut jobs: impl Iterator<Item = BoxFuture<'a, Result<FileResult>>>,
) -> Result<u64> {
    let mut running = FuturesUnordered::new();
    let mut bytes = 0;
    let mut failure = None;
    loop {
        while failure.is_none()
            && running.len() < PARALLEL_FILES
            && let Some(job) = jobs.next()
        {
            running.push(job);
        }
        match running.next().await {
            Some(Ok(done)) => bytes += done.bytes,
            Some(Err(error)) => {
                transfer.stopped.store(true, Ordering::Relaxed);
                failure.get_or_insert(error);
            }
            None => return failure.map_or(Ok(bytes), Err),
        }
    }
}

async fn upload_tree(
    transfer: &Transfer<'_>,
    path: &str,
    local: &Path,
    posix_rename: bool,
) -> Result<FileResult> {
    let sftp = transfer.sftp;
    ensure!(
        tokio::fs::symlink_metadata(local).await?.is_dir(),
        "Choose a local folder"
    );
    ensure_missing(sftp, path).await?;
    let root = path.trim_end_matches('/').to_owned();
    let mut directories = vec![root.clone()];
    let mut files = Vec::new();
    let mut total = 0u64;
    let mut result = FileResult::default();
    let mut pending = vec![(local.to_owned(), root.clone(), 0)];
    while let Some((directory, remote, depth)) = pending.pop() {
        let mut entries = tokio::fs::read_dir(&directory).await?;
        while let Some(entry) = entries.next_entry().await? {
            let shown = entry.path();
            ensure!(
                directories.len() + files.len() < MAX_TREE_ENTRIES,
                "The folder has more than {MAX_TREE_ENTRIES} entries; nothing was uploaded"
            );
            let metadata = tokio::fs::symlink_metadata(&shown).await?;
            if !metadata.is_dir() && !metadata.is_file() {
                result.skipped += 1;
                continue;
            }
            let name = entry.file_name();
            let name = name
                .to_str()
                .filter(|name| validate_name(name).is_ok())
                .with_context(|| {
                    format!(
                        "{} has an unsupported name; nothing was uploaded",
                        shown.display()
                    )
                })?;
            let child = format!("{remote}/{name}");
            ensure!(
                child.len() <= 4096,
                "Remote child path exceeds the 4096-byte limit; nothing was uploaded"
            );
            if metadata.is_dir() {
                ensure!(
                    depth < MAX_TREE_DEPTH,
                    "{} is nested deeper than {MAX_TREE_DEPTH} levels; nothing was uploaded",
                    shown.display()
                );
                directories.push(child.clone());
                pending.push((shown, child, depth + 1));
            } else {
                total = total.saturating_add(metadata.len());
                files.push((shown, child));
            }
        }
    }
    let kept = || format!("The incomplete folder stays at {root}; delete it before retrying");
    let depth = |path: &String| path.matches('/').count();
    directories.sort_by_key(depth);
    for level in directories.chunk_by(|a, b| depth(a) == depth(b)) {
        let jobs = level.iter().map(|directory| -> BoxFuture<'_, _> {
            Box::pin(sftp.mkdir(
                directory,
                FileAttributes {
                    permissions: Some(0o700),
                    ..Default::default()
                },
            ))
        });
        let made = in_order(jobs).await;
        for made in made {
            made.with_context(kept)?;
        }
    }
    let jobs = files.iter().map(|(source, target)| -> BoxFuture<'_, _> {
        Box::pin(async move {
            upload(transfer, target, source, None, Some(total), posix_rename)
                .await
                .with_context(|| target.clone())
        })
    });
    result.bytes = every_file(transfer, jobs).await.with_context(kept)?;
    transfer.report(true, 0, total, true);
    Ok(result)
}

async fn upload(
    transfer: &Transfer<'_>,
    path: &str,
    local: &Path,
    expected: Option<(&String, Option<&str>)>,
    tree: Option<u64>,
    posix_rename: bool,
) -> Result<FileResult> {
    let sftp = transfer.sftp;
    let original = if let Some((expected, _)) = expected {
        ensure!(
            posix_rename,
            "Server lacks posix-rename@openssh.com; safe replacement is unavailable"
        );
        let (current, attrs) = remote_hash(transfer, path).await?;
        ensure!(
            &current == expected,
            "Conflict: the remote file changed. Your local edit is retained; download/review the remote version first."
        );
        Some(attrs)
    } else {
        None
    };
    let mut file = tokio::fs::File::open(local).await?;
    let metadata = file.metadata().await?;
    ensure!(metadata.is_file(), "Select a regular local file");
    if let Some(attrs) = original.as_ref() {
        ensure!(
            metadata.len() <= MAX_EDIT,
            "Edited files are limited to 64 MiB"
        );
        ensure!(
            attrs.uid.is_some() && attrs.gid.is_some() && attrs.permissions.is_some(),
            "Server did not provide owner/group/mode; replacement is disabled"
        );
    }
    let parent = path
        .rsplit_once('/')
        .map_or(".", |(p, _)| if p.is_empty() { "/" } else { p });
    let temporary = format!(
        "{}/.yuuterm-{:032x}.part",
        parent.trim_end_matches('/'),
        rand::random::<u128>()
    );
    let handle = sftp
        .open(
            &temporary,
            OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE,
            FileAttributes {
                permissions: Some(0o600),
                ..Default::default()
            },
        )
        .await?
        .handle;
    let result = async {
        let mut hash = Sha256::new();
        let total = tree.unwrap_or(metadata.len());
        transfer.report(true, 0, total, false);
        let mut offset = 0;
        let mut writes = FuturesUnordered::new();
        let mut finished = false;
        loop {
            while !finished && writes.len() < MAX_REQUESTS {
                let mut block = vec![0; CHUNK];
                let n = file.read(&mut block).await?;
                if n == 0 {
                    finished = true;
                    break;
                }
                block.truncate(n);
                ensure!(
                    offset + n as u64 <= metadata.len(),
                    "Local file grew during upload"
                );
                hash.update(&block);
                let write = sftp.write(&handle, offset, block);
                writes.push(async move { transfer.paced(write).await.map(|done| (n, done)) });
                offset += n as u64;
            }
            let Some(written) = writes.next().await else {
                break;
            };
            let (n, written) = written?;
            written?;
            ensure!(
                !transfer.stopped.load(Ordering::Relaxed),
                "Stopped because another file failed"
            );
            transfer.report(true, n as u64, total, false);
        }
        drop(writes);
        if tree.is_none() {
            transfer.report(true, 0, total, true);
        }
        ensure!(
            offset == metadata.len(),
            "Local file changed size during upload"
        );
        Ok((offset, crate::hex::lower(hash.finalize())))
    }
    .await;
    let closed = sftp.close(handle).await;
    let (bytes, uploaded_hash) =
        result.with_context(|| format!("Incomplete remote upload retained at {temporary}"))?;
    closed?;
    if let Some((_, Some(expected_local))) = expected {
        ensure!(
            uploaded_hash == expected_local,
            "Local file changed again; the selected saved revision was not uploaded. Temporary upload retained."
        );
    }
    let mut verify = tokio::fs::File::open(local).await?;
    let mut local_hash = Sha256::new();
    let mut read = 0;
    let mut buffer = vec![0; CHUNK];
    loop {
        let n = verify.read(&mut buffer).await?;
        if n == 0 {
            break;
        }
        read += n as u64;
        ensure!(
            read <= bytes,
            "Local file changed during upload; remote temporary upload retained at {temporary}"
        );
        local_hash.update(&buffer[..n]);
    }
    ensure!(
        read == bytes && crate::hex::lower(local_hash.finalize()) == uploaded_hash,
        "Local file changed during upload; remote temporary upload retained at {temporary}"
    );
    if let Some(attrs) = original {
        let mode = attrs.permissions.map(|m| m & 0o7777);
        // Windows OpenSSH maps owners to 0/0 but rejects chown, including a
        // redundant 0/0 request. Do not change ownership when the newly created
        // sibling already has exactly the required owner and group. On any
        // mismatch retain the existing strict chown-and-verify requirement.
        let temporary_attrs = sftp.lstat(&temporary).await?.attrs;
        if temporary_attrs.uid != attrs.uid || temporary_attrs.gid != attrs.gid {
            sftp.setstat(
            &temporary,
            FileAttributes {
                uid: attrs.uid,
                gid: attrs.gid,
                ..Default::default()
            },
        )
        .await
        .context(
            "Could not preserve original permissions/owner/group; remote temporary file retained",
        )?;
        }
        // chown can clear set-ID bits; restore the mode only after owner/group.
        sftp.setstat(
            &temporary,
            FileAttributes {
                permissions: mode,
                ..Default::default()
            },
        )
        .await
        .context("Could not preserve original mode; remote temporary file retained")?;
        let preserved = sftp.lstat(&temporary).await?.attrs;
        ensure!(
            preserved.is_regular()
                && preserved.uid == attrs.uid
                && preserved.gid == attrs.gid
                && preserved.permissions.map(|m| m & 0o7777) == mode,
            "Server did not preserve original owner/group/mode; remote temporary file retained"
        );
        let (current, _) = remote_hash(transfer, path).await?;
        ensure!(
            Some(&current) == expected.map(|(remote, _)| remote),
            "Conflict during upload: remote file changed. Both original and temporary upload are retained."
        );
        let mut packet = Vec::new();
        for value in [&temporary, path] {
            packet.extend_from_slice(&(value.len() as u32).to_be_bytes());
            packet.extend_from_slice(value.as_bytes());
        }
        match sftp.extended("posix-rename@openssh.com", packet).await? {
            Packet::Status(s) if s.status_code == StatusCode::Ok => {}
            _ => bail!("Atomic replacement failed; remote temporary upload retained"),
        }
    } else {
        ensure_missing(sftp, path).await?;
        sftp.rename(&temporary, path).await?;
    }
    let fingerprint = if expected.is_some() {
        let (current, _) = remote_hash(transfer, path).await?;
        ensure!(
            current.ends_with(&format!(":{uploaded_hash}")),
            "Upload completed but remote content changed again; local copy retained"
        );
        Some(current)
    } else {
        None
    };
    Ok(FileResult {
        bytes,
        fingerprint,
        ..Default::default()
    })
}

/// Hash only a staged regular file, bounded by the edit limit.
pub async fn local_revision(path: &Path) -> Result<String> {
    let before = tokio::fs::symlink_metadata(path).await?;
    ensure!(
        before.is_file() && before.len() <= MAX_EDIT,
        "Local edit must be a regular file up to 64 MiB"
    );
    let mut file = tokio::fs::File::open(path).await?;
    let mut buffer = vec![0; CHUNK];
    let mut hash = Sha256::new();
    let mut read = 0u64;
    loop {
        let n = file.read(&mut buffer).await?;
        if n == 0 {
            break;
        }
        read += n as u64;
        ensure!(read <= MAX_EDIT, "Local edit grew beyond 64 MiB");
        hash.update(&buffer[..n]);
    }
    let after = tokio::fs::symlink_metadata(path).await?;
    ensure!(
        read == before.len()
            && after.len() == before.len()
            && after.modified()? == before.modified()?,
        "Local edit is still being saved"
    );
    Ok(crate::hex::lower(hash.finalize()))
}

#[cfg(test)]
mod editor_tests {
    #[test]
    fn windows_drive_paths_and_single_names_are_unambiguous() {
        for path in ["/C:/Users/test/a", "C:/Users/test/a", "c:\\Users\\test\\a"] {
            assert!(super::windows_drive_path(path));
            assert!(super::nano_command(path).is_err());
        }
        for path in ["C:relative", "/tmp/C:/file", "/home/test", "//server/share"] {
            assert!(!super::windows_drive_path(path));
        }
        for name in ["../escape", "..\\escape", "dir\\file"] {
            assert!(super::validate_name(name).is_err());
        }
        assert!(super::validate_name("quote ' space Ω.txt").is_ok());
    }
    #[test]
    fn windows_names_are_sanitized() {
        use super::windows_name;
        assert_eq!(windows_name("a:b?.txt"), "a_b_.txt");
        assert_eq!(windows_name("trailing. "), "trailing");
        assert_eq!(windows_name("con.log"), "remote-con.log");
        assert_eq!(windows_name("COM1"), "remote-COM1");
        assert_eq!(windows_name("..."), "remote-");
        assert_eq!(windows_name("normal name.txt"), "normal name.txt");
        assert_eq!(windows_name("COM\u{b9}"), "remote-COM\u{b9}");
        assert_eq!(windows_name("lpt\u{b3}.txt"), "remote-lpt\u{b3}.txt");
        assert_eq!(windows_name("CONIN$"), "remote-CONIN$");
        assert_eq!(windows_name("conout$.log"), "remote-conout$.log");
        assert_eq!(windows_name("NUL .txt"), "remote-NUL .txt");
        assert_eq!(windows_name("COM10"), "COM10");
        assert_eq!(windows_name("console.txt"), "console.txt");
    }
    #[test]
    fn nano_path_is_quoted_and_control_input_is_refused() {
        let bytes = super::nano_command("/tmp/a'$(touch nope).txt").unwrap();
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            "nano -- '/tmp/a'\"'\"'$(touch nope).txt'\r"
        );
        for path in ["relative", "/tmp/a\nwhoami", "/tmp/a\u{1b}"] {
            assert!(super::nano_command(path).is_err());
        }
    }
}
