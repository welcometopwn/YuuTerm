pub mod chat;
pub mod mcp;
mod pipe;

use super::{Backend, lock, main_only, popout};
use pipe::{Answer, Call};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tokio::{io::AsyncReadExt, sync::oneshot};
use tokio_util::sync::CancellationToken;
use yuuterm_ssh::{
    Command,
    assist::{Reply, Request},
};

const CHANGED: &str = "ai-access-changed";
const ACTIVITY_LIMIT: usize = 100;
const APPROVAL_TIME: Duration = Duration::from_secs(300);
const TERMINAL_LIMIT: usize = 512 * 1024;
const PARALLEL_CALLS: usize = 8;
const STOPPED: &str = "The user stopped sharing this session.";

#[derive(Clone, Serialize)]
struct Activity {
    id: u64,
    at: u64,
    client: String,
    action: &'static str,
    detail: String,
    result: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Commands {
    Off,
    Ask,
    Bypass,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Permissions {
    terminal: bool,
    files: bool,
    statistics: bool,
    commands: Commands,
}

impl Permissions {
    fn allows(self, tool: &str) -> bool {
        match tool {
            "read_terminal" => self.terminal,
            "list_directory" | "read_file" => self.files,
            "system_statistics" => self.statistics,
            "run_command" => self.commands != Commands::Off,
            _ => false,
        }
    }
}

struct Share {
    cancel: CancellationToken,
    permissions: Permissions,
    activity: VecDeque<Activity>,
}

struct Approval {
    session: u64,
    client: String,
    command: String,
    cancel: CancellationToken,
    answer: oneshot::Sender<bool>,
}

struct TerminalRead {
    window: String,
    answer: oneshot::Sender<String>,
}

#[derive(Default)]
pub struct Access {
    shares: Mutex<BTreeMap<u64, Share>>,
    approvals: Mutex<BTreeMap<u64, Approval>>,
    reads: Mutex<BTreeMap<u64, TerminalRead>>,
    next: AtomicU64,
    server: Mutex<Option<CancellationToken>>,
    problem: Mutex<String>,
}

#[derive(Serialize)]
struct ShareStatus {
    id: u64,
    permissions: Permissions,
    activity: Vec<Activity>,
}

#[derive(Serialize)]
struct ApprovalStatus {
    request: u64,
    id: u64,
    client: String,
    command: String,
}

#[derive(Serialize)]
pub struct Status {
    enabled: bool,
    problem: String,
    shares: Vec<ShareStatus>,
    approvals: Vec<ApprovalStatus>,
}

fn changed(app: &AppHandle) {
    let _ = app.emit_to("main", CHANGED, ());
}

fn helper_folder() -> io::Result<PathBuf> {
    let settings = yuuterm_core::config::path()?;
    Ok(settings
        .parent()
        .ok_or(io::ErrorKind::NotFound)?
        .join("mcp"))
}

fn helper_path() -> io::Result<PathBuf> {
    Ok(helper_folder()?.join(mcp::HELPER).with_extension("exe"))
}

fn same_content(a: &Path, b: &Path) -> io::Result<bool> {
    use std::io::Read;
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut left, mut right) = (vec![0; 1 << 20], vec![0; 1 << 20]);
    loop {
        let read = a.read(&mut left)?;
        if read == 0 {
            return Ok(true);
        }
        b.read_exact(&mut right[..read])?;
        if left[..read] != right[..read] {
            return Ok(false);
        }
    }
}

fn install_helper(source: &Path, target: &Path) -> io::Result<()> {
    let folder = target.parent().ok_or(io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(folder)?;
    for entry in std::fs::read_dir(folder)?.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with("replaced-") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    if target.is_file() && same_content(source, target)? {
        return Ok(());
    }
    let staged = tempfile::Builder::new()
        .prefix("replaced-")
        .suffix(".exe")
        .tempfile_in(folder)?
        .into_temp_path();
    std::fs::copy(source, &staged)?;
    if target.exists() && std::fs::remove_file(target).is_err() {
        let old = tempfile::Builder::new()
            .prefix("replaced-")
            .suffix(".exe")
            .tempfile_in(folder)?
            .into_temp_path()
            .keep()
            .map_err(|e| e.error)?;
        std::fs::remove_file(&old)?;
        std::fs::rename(target, old)?;
    }
    staged.persist(target).map_err(|e| e.error)
}

pub fn apply(app: &AppHandle, enabled: bool) {
    let state = app.state::<Backend>();
    let access = &state.ai;
    let Ok(mut server) = access.server.lock() else {
        return;
    };
    if enabled == server.is_some() {
        return;
    }
    if let Some(running) = server.take() {
        running.cancel();
    }
    if let Ok(mut problem) = access.problem.lock() {
        problem.clear();
    }
    if enabled {
        let cancel = CancellationToken::new();
        *server = Some(cancel.clone());
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let result = tokio::select! {
                _ = cancel.cancelled() => return,
                result = listen(&app, &cancel) => result,
            };
            if let Err(error) = result {
                if let Ok(mut problem) = app.state::<Backend>().ai.problem.lock() {
                    *problem = format!("AI access could not start: {error}");
                }
                changed(&app);
            }
        });
    } else {
        if let Ok(mut shares) = access.shares.lock() {
            for share in std::mem::take(&mut *shares).into_values() {
                share.cancel.cancel();
            }
        }
        if let Ok(mut approvals) = access.approvals.lock() {
            approvals.clear();
        }
    }
    drop(server);
    changed(app);
}

async fn listen(app: &AppHandle, cancel: &CancellationToken) -> Result<(), String> {
    let name = tauri::async_runtime::spawn_blocking(|| {
        let target = helper_path()?;
        install_helper(&std::env::current_exe()?, &target)?;
        pipe::name(
            target
                .parent()
                .and_then(Path::parent)
                .ok_or(io::ErrorKind::NotFound)?,
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let mut server = pipe::serve(&name, true).map_err(|e| e.to_string())?;
    let slots = Arc::new(tokio::sync::Semaphore::new(PARALLEL_CALLS));
    loop {
        let slot = slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| e.to_string())?;
        let connected = server.connect().await;
        let mut stream = std::mem::replace(
            &mut server,
            pipe::serve(&name, false).map_err(|e| e.to_string())?,
        );
        if connected.is_err() {
            continue;
        }
        let app = app.clone();
        let cancel = cancel.clone();
        tauri::async_runtime::spawn(async move {
            let _slot = slot;
            tokio::select! {
                _ = cancel.cancelled() => {}
                _ = serve_call(&app, &mut stream) => {}
            }
        });
    }
}

async fn serve_call(
    app: &AppHandle,
    stream: &mut tokio::net::windows::named_pipe::NamedPipeServer,
) -> io::Result<()> {
    let line = tokio::time::timeout(
        Duration::from_secs(10),
        pipe::read_line(&mut *stream, pipe::REQUEST_LIMIT),
    )
    .await??;
    let call: Call = serde_json::from_slice(&line)?;
    let answer = {
        let mut end = [0];
        tokio::select! {
            _ = stream.read(&mut end) => return Ok(()),
            result = answer(app, call) => result,
        }
    };
    let answer = match answer {
        Ok(text) => Answer { ok: true, text },
        Err(text) => Answer { ok: false, text },
    };
    pipe::write_line(stream, &answer).await?;
    let mut end = [0];
    let _ = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut end)).await;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionArguments {
    session: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TerminalArguments {
    session: String,
    #[serde(default = "default_lines")]
    lines: u32,
}
fn default_lines() -> u32 {
    100
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunArguments {
    session: String,
    command: String,
    #[serde(default = "default_timeout")]
    timeout_seconds: u64,
}
fn default_timeout() -> u64 {
    60
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArguments {
    session: String,
    #[serde(default = "home")]
    path: String,
}
fn home() -> String {
    ".".into()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadArguments {
    session: String,
    path: String,
    #[serde(default)]
    offset: u64,
    #[serde(default = "default_limit")]
    limit: u32,
}
fn default_limit() -> u32 {
    64 * 1024
}

fn arguments<T: DeserializeOwned>(value: serde_json::Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| format!("Invalid arguments: {e}"))
}

fn client_label(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(48)
        .collect();
    let name = name.trim();
    if name.is_empty() {
        "Unnamed client".into()
    } else {
        name.into()
    }
}

struct Target<'a> {
    app: &'a AppHandle,
    id: u64,
    client: String,
    cancel: CancellationToken,
}

fn live(state: &Backend, id: u64) -> Result<(), String> {
    let snapshot = lock(&state.sessions)?
        .get(&id)
        .ok_or("This session is closed. Call list_sessions again.")?
        .live
        .snapshot();
    if snapshot.connected && !snapshot.finished {
        Ok(())
    } else {
        Err("This session is not connected. Call list_sessions again.".into())
    }
}

fn target<'a>(
    app: &'a AppHandle,
    client: &str,
    session: &str,
    tool: &str,
) -> Result<Target<'a>, String> {
    let unknown = "No shared session has this ID. Call list_sessions again.";
    let id = session.parse().map_err(|_| unknown)?;
    let state = app.state::<Backend>();
    let cancel = {
        let shares = lock(&state.ai.shares)?;
        let share = shares.get(&id).ok_or(unknown)?;
        if !share.permissions.allows(tool) {
            return Err(format!("{tool} is disabled for this session."));
        }
        share.cancel.child_token()
    };
    live(&state, id)?;
    Ok(Target {
        app,
        id,
        client: client.into(),
        cancel,
    })
}

impl Target<'_> {
    fn record(&self, action: &'static str, detail: String, result: &str) -> u64 {
        let state = self.app.state::<Backend>();
        let id = state.ai.next.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut shares) = state.ai.shares.lock()
            && let Some(share) = shares.get_mut(&self.id)
        {
            if share.activity.len() >= ACTIVITY_LIMIT {
                share.activity.pop_front();
            }
            share.activity.push_back(Activity {
                id,
                at: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as u64),
                client: self.client.clone(),
                action,
                detail,
                result: result.into(),
            });
        }
        changed(self.app);
        id
    }

    fn finish(&self, entry: u64, result: &str) {
        let state = self.app.state::<Backend>();
        if let Ok(mut shares) = state.ai.shares.lock()
            && let Some(activity) = shares
                .get_mut(&self.id)
                .and_then(|share| share.activity.iter_mut().rev().find(|a| a.id == entry))
        {
            activity.result = result.chars().take(200).collect();
        }
        changed(self.app);
    }

    async fn stoppable<T>(
        &self,
        work: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        tokio::select! {
            biased;
            _ = self.cancel.cancelled() => Err(STOPPED.into()),
            result = work => result,
        }
    }

    async fn assist(&self, request: Request) -> Result<Reply, String> {
        request.validate()?;
        let cancel = self.cancel.child_token();
        let _stop = cancel.clone().drop_guard();
        let (reply, received) = oneshot::channel();
        {
            let state = self.app.state::<Backend>();
            lock(&state.sessions)?
                .get(&self.id)
                .ok_or("This session is closed.")?
                .live
                .send(Command::Assist {
                    request,
                    cancel,
                    reply,
                })?;
        }
        self.stoppable(async { received.await.map_err(|_| "The connection closed")? })
            .await
    }

    async fn approve(&self, command: &str) -> Result<(), String> {
        let state = self.app.state::<Backend>();
        {
            let shares = lock(&state.ai.shares)?;
            let share = shares.get(&self.id).ok_or(STOPPED)?;
            if self.cancel.is_cancelled() || share.permissions.commands == Commands::Off {
                return Err(STOPPED.into());
            }
            if share.permissions.commands == Commands::Bypass {
                return Ok(());
            }
        }
        let request = state.ai.next.fetch_add(1, Ordering::Relaxed);
        let (answer, received) = oneshot::channel();
        lock(&state.ai.approvals)?.insert(
            request,
            Approval {
                session: self.id,
                client: self.client.clone(),
                command: command.into(),
                cancel: self.cancel.clone(),
                answer,
            },
        );
        let _pending = Pending {
            app: self.app,
            request,
        };
        changed(self.app);
        let allowed = self
            .stoppable(async {
                tokio::time::timeout(APPROVAL_TIME, received)
                    .await
                    .map_err(|_| "The user did not answer in time. The command was not run.")?
                    .map_err(|_| STOPPED.to_owned())
            })
            .await?;
        if allowed {
            live(&state, self.id)
        } else {
            Err("The user denied this command. It was not run.".into())
        }
    }

    async fn terminal(&self, lines: u32) -> Result<String, String> {
        let state = self.app.state::<Backend>();
        let window = lock(&state.sessions)?
            .get(&self.id)
            .ok_or("This session is closed.")?
            .popout
            .window
            .clone()
            .unwrap_or_else(|| "main".into());
        let request = state.ai.next.fetch_add(1, Ordering::Relaxed);
        let (answer, received) = oneshot::channel();
        lock(&state.ai.reads)?.insert(
            request,
            TerminalRead {
                window: window.clone(),
                answer,
            },
        );
        let _reading = Reading {
            app: self.app,
            request,
        };
        self.app
            .emit_to(
                &window,
                "ai-terminal-read",
                serde_json::json!({
                    "request": request,
                    "window": window,
                    "id": if window == "main" { Some(self.id) } else { None },
                    "lines": lines,
                }),
            )
            .map_err(|e| e.to_string())?;
        self.stoppable(async {
            tokio::time::timeout(Duration::from_secs(5), received)
                .await
                .map_err(|_| "The terminal did not answer; try again")?
                .map_err(|_| "The terminal closed".to_owned())
        })
        .await
    }
}

struct Pending<'a> {
    app: &'a AppHandle,
    request: u64,
}
impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if let Ok(mut approvals) = self.app.state::<Backend>().ai.approvals.lock() {
            approvals.remove(&self.request);
        }
        changed(self.app);
    }
}

struct Reading<'a> {
    app: &'a AppHandle,
    request: u64,
}
impl Drop for Reading<'_> {
    fn drop(&mut self) {
        if let Ok(mut reads) = self.app.state::<Backend>().ai.reads.lock() {
            reads.remove(&self.request);
        }
    }
}

struct Running<'a> {
    target: &'a Target<'a>,
    entry: u64,
    done: bool,
}
impl Running<'_> {
    fn finish(&mut self, result: &str) {
        self.done = true;
        self.target.finish(self.entry, result);
    }
}
impl Drop for Running<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.target.finish(self.entry, "Cancelled by the AI tool");
        }
    }
}

fn sessions(app: &AppHandle) -> Result<String, String> {
    let state = app.state::<Backend>();
    let shared: BTreeMap<_, _> = lock(&state.ai.shares)?
        .iter()
        .map(|(id, share)| (*id, share.permissions))
        .collect();
    let live: Vec<_> = lock(&state.sessions)?
        .iter()
        .filter(|(id, _)| shared.contains_key(*id))
        .map(|(id, session)| (*id, session.profile_id, session.live.snapshot()))
        .filter(|(_, _, snapshot)| snapshot.connected && !snapshot.finished)
        .collect();
    let config = lock(&state.config)?;
    let list: Vec<_> = live
        .iter()
        .map(|(id, profile, snapshot)| {
            serde_json::json!({
                "session": id.to_string(),
                "name": config.prefs.profiles.iter().find(|p| p.id == *profile).map(|p| &p.name),
                "server": snapshot.endpoint,
                "permissions": shared[id],
            })
        })
        .collect();
    if list.is_empty() {
        return Ok(
            "No session is shared. Ask the user to open an SSH session in YuuTerm and share it with the AI button in its toolbar."
                .into(),
        );
    }
    serde_json::to_string_pretty(&list).map_err(|e| e.to_string())
}

fn file_text(path: &str, offset: u64, data: Vec<u8>, size: Option<u64>, end: bool) -> String {
    let next = offset + data.len() as u64;
    let position = if end {
        "end of file".to_owned()
    } else {
        format!("more from offset {next}")
    };
    let size = size.map_or("unknown size".to_owned(), |size| format!("{size} bytes"));
    if data.contains(&0) {
        return format!("{path} ({size}) is a binary file and is not shown.");
    }
    format!(
        "{path} ({size}, {position})\n\n{}",
        String::from_utf8_lossy(&data)
    )
}

async fn answer(app: &AppHandle, call: Call) -> Result<String, String> {
    let client = client_label(&call.client);
    if call.tool == "list_sessions" {
        return sessions(app);
    }
    match call.tool.as_str() {
        "read_terminal" => {
            let args: TerminalArguments = arguments(call.arguments)?;
            if !(1..=1000).contains(&args.lines) {
                return Err("lines must be 1 to 1000".into());
            }
            let target = target(app, &client, &args.session, &call.tool)?;
            let entry = target.record(
                "Read terminal",
                format!("Last {} lines", args.lines),
                "Reading",
            );
            logged(&target, entry, target.terminal(args.lines), |_| {
                "Done".into()
            })
            .await
        }
        "run_command" => {
            let args: RunArguments = arguments(call.arguments)?;
            let request = Request::Run {
                command: args.command.clone(),
                timeout: Duration::from_secs(args.timeout_seconds),
            };
            request.validate()?;
            let target = target(app, &client, &args.session, &call.tool)?;
            let entry = target.record("Run command", args.command.clone(), "Waiting for you");
            let work = async {
                target.approve(&args.command).await?;
                target.finish(entry, "Running");
                target.assist(request).await
            };
            let mut code = None;
            let reply = logged(&target, entry, work, |reply| match reply {
                Reply::Run {
                    exit_code: Some(exit),
                    ..
                } => {
                    code = Some(*exit);
                    format!("Exit code {exit}")
                }
                _ => "Done".into(),
            })
            .await?;
            let Reply::Run { output, .. } = reply else {
                return Err("Unexpected reply".into());
            };
            Ok(format!(
                "Exit code: {}\n\n{output}",
                code.map_or("unknown".to_owned(), |c| c.to_string())
            ))
        }
        "list_directory" => {
            let args: ListArguments = arguments(call.arguments)?;
            let request = Request::List {
                path: args.path.clone(),
            };
            request.validate()?;
            let target = target(app, &client, &args.session, &call.tool)?;
            let entry = target.record("List folder", args.path, "Reading");
            let reply = logged(&target, entry, target.assist(request), |_| "Done".into()).await?;
            let Reply::List {
                path,
                entries,
                more,
            } = reply
            else {
                return Err("Unexpected reply".into());
            };
            serde_json::to_string_pretty(&serde_json::json!({
                "path": path, "entries": entries, "more_entries_left_out": more,
            }))
            .map_err(|e| e.to_string())
        }
        "read_file" => {
            let args: ReadArguments = arguments(call.arguments)?;
            let request = Request::Read {
                path: args.path.clone(),
                offset: args.offset,
                limit: args.limit,
            };
            request.validate()?;
            let target = target(app, &client, &args.session, &call.tool)?;
            let entry = target.record("Read file", args.path, "Reading");
            let reply = logged(&target, entry, target.assist(request), |_| "Done".into()).await?;
            let Reply::Read {
                path,
                data,
                size,
                end,
            } = reply
            else {
                return Err("Unexpected reply".into());
            };
            Ok(file_text(&path, args.offset, data, size, end))
        }
        "system_statistics" => {
            let args: SessionArguments = arguments(call.arguments)?;
            let target = target(app, &client, &args.session, &call.tool)?;
            let entry = target.record("Read statistics", String::new(), "Reading");
            logged(
                &target,
                entry,
                target.stoppable(statistics(app, target.id)),
                |_| "Done".into(),
            )
            .await
        }
        _ => Err("Unknown tool".into()),
    }
}

async fn logged<T>(
    target: &Target<'_>,
    entry: u64,
    work: impl Future<Output = Result<T, String>>,
    result: impl FnOnce(&T) -> String,
) -> Result<T, String> {
    let mut running = Running {
        target,
        entry,
        done: false,
    };
    let outcome = work.await;
    match &outcome {
        Ok(value) => running.finish(&result(value)),
        Err(error) => running.finish(error),
    }
    outcome
}

async fn statistics(app: &AppHandle, id: u64) -> Result<String, String> {
    for _ in 0..10 {
        let (reply, received) = oneshot::channel();
        {
            let state = app.state::<Backend>();
            lock(&state.sessions)?
                .get(&id)
                .ok_or("This session is closed.")?
                .live
                .send(Command::Statistics(
                    yuuterm_ssh::statistics::Extras {
                        temperature: true,
                        load: true,
                        swap: true,
                        io: true,
                        processes: true,
                        network: true,
                    },
                    reply,
                ))?;
        }
        match received.await.map_err(|_| "The connection closed")? {
            Ok(sample) => return serde_json::to_string_pretty(&sample).map_err(|e| e.to_string()),
            Err(error) if error.contains("already in progress") => {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            Err(error) => return Err(error),
        }
    }
    Err("Statistics are busy; try again".into())
}

#[tauri::command]
pub fn ai_status(window: WebviewWindow, state: State<Backend>) -> Result<Status, String> {
    main_only(&window)?;
    let live: Vec<u64> = lock(&state.sessions)?
        .iter()
        .filter(|(_, s)| !s.live.snapshot().finished)
        .map(|(id, _)| *id)
        .collect();
    let enabled = lock(&state.ai.server)?.is_some();
    let mut current = lock(&state.ai.shares)?;
    current.retain(|id, share| {
        let keep = live.contains(id);
        if !keep {
            share.cancel.cancel();
        }
        keep
    });
    let shares = current
        .iter()
        .map(|(id, share)| ShareStatus {
            id: *id,
            permissions: share.permissions,
            activity: share.activity.iter().rev().cloned().collect(),
        })
        .collect();
    drop(current);
    Ok(Status {
        enabled,
        problem: lock(&state.ai.problem)?.clone(),
        shares,
        approvals: lock(&state.ai.approvals)?
            .iter()
            .map(|(request, approval)| ApprovalStatus {
                request: *request,
                id: approval.session,
                client: approval.client.clone(),
                command: approval.command.clone(),
            })
            .collect(),
    })
}

#[tauri::command]
pub fn ai_share(
    window: WebviewWindow,
    state: State<Backend>,
    id: u64,
    permissions: Option<Permissions>,
    editing: bool,
) -> Result<(), String> {
    main_only(&window)?;
    if let Some(permissions) = permissions {
        if !permissions.terminal
            && !permissions.files
            && !permissions.statistics
            && permissions.commands == Commands::Off
        {
            return Err("Choose at least one permission or stop sharing.".into());
        }
        let server = lock(&state.ai.server)?;
        if server.is_none() {
            return Err("Turn on AI access in the settings first".into());
        }
        live(&state, id)?;
        let ssh = lock(&state.sessions)?
            .get(&id)
            .is_some_and(|s| s.live.snapshot().protocol == yuuterm_core::Protocol::Ssh);
        if !ssh {
            return Err("Only SSH sessions can be shared".into());
        }
        let mut shares = lock(&state.ai.shares)?;
        if editing != shares.contains_key(&id) {
            return Err("Sharing changed. Open AI access again.".into());
        }
        let share = shares.entry(id).or_insert_with(|| Share {
            cancel: CancellationToken::new(),
            permissions,
            activity: VecDeque::new(),
        });
        if share.permissions != permissions {
            share.cancel.cancel();
            share.cancel = CancellationToken::new();
            share.permissions = permissions;
        }
    } else if let Some(share) = lock(&state.ai.shares)?.remove(&id) {
        share.cancel.cancel();
    }
    changed(window.app_handle());
    Ok(())
}

#[tauri::command]
pub fn ai_decide(
    window: WebviewWindow,
    state: State<Backend>,
    request: u64,
    allow: bool,
    always: bool,
) -> Result<(), String> {
    main_only(&window)?;
    let approval = lock(&state.ai.approvals)?
        .remove(&request)
        .ok_or("This request is no longer waiting")?;
    let result = decide(&state.ai, approval, allow, always);
    changed(window.app_handle());
    result
}

fn decide(access: &Access, approval: Approval, allow: bool, always: bool) -> Result<(), String> {
    // Stop sharing cancels the old token under this same lock. A new share
    // of the same connection must never inherit an outstanding approval.
    let mut shares = lock(&access.shares)?;
    let share = shares.get_mut(&approval.session).ok_or(STOPPED)?;
    if approval.cancel.is_cancelled() {
        return Err(STOPPED.into());
    }
    approval.answer.send(allow).map_err(|_| STOPPED)?;
    if allow && always {
        share.permissions.commands = Commands::Bypass;
    }
    Ok(())
}

#[tauri::command]
pub fn ai_terminal_text(
    window: WebviewWindow,
    state: State<Backend>,
    request: u64,
    text: String,
) -> Result<(), String> {
    if window.label() != "main" {
        popout::popout_only(&window)?;
    } else {
        main_only(&window)?;
    }
    let mut reads = lock(&state.ai.reads)?;
    if reads
        .get(&request)
        .is_none_or(|read| read.window != window.label())
    {
        return Ok(());
    }
    if let Some(read) = reads.remove(&request) {
        let mut start = text.len().saturating_sub(TERMINAL_LIMIT);
        while !text.is_char_boundary(start) {
            start += 1;
        }
        let _ = read.answer.send(text[start..].to_owned());
    }
    Ok(())
}

#[tauri::command]
pub fn ai_helper(window: WebviewWindow) -> Result<String, String> {
    main_only(&window)?;
    Ok(helper_path()
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_gate_each_tool_and_refuse_unknown_tools() {
        for mask in 0..16 {
            let p = Permissions {
                terminal: mask & 1 != 0,
                files: mask & 2 != 0,
                statistics: mask & 4 != 0,
                commands: if mask & 8 == 0 {
                    Commands::Off
                } else {
                    Commands::Ask
                },
            };
            assert_eq!(p.allows("read_terminal"), p.terminal);
            assert_eq!(p.allows("read_file"), p.files);
            assert_eq!(p.allows("list_directory"), p.files);
            assert_eq!(p.allows("system_statistics"), p.statistics);
            assert_eq!(p.allows("run_command"), mask & 8 != 0);
            assert!(!p.allows("unknown"));
        }
    }

    #[test]
    fn expired_approvals_cannot_grant_future_commands() {
        let access = Access::default();
        let current = CancellationToken::new();
        access.shares.lock().unwrap().insert(
            1,
            Share {
                cancel: current.clone(),
                permissions: Permissions {
                    terminal: true,
                    files: true,
                    statistics: true,
                    commands: Commands::Ask,
                },
                activity: VecDeque::new(),
            },
        );
        let request = |cancel: CancellationToken| {
            let (answer, received) = oneshot::channel();
            (
                Approval {
                    session: 1,
                    client: "test".into(),
                    command: "true".into(),
                    cancel,
                    answer,
                },
                received,
            )
        };
        let old = CancellationToken::new();
        let (stale, _waiting) = request(old.child_token());
        old.cancel();
        assert!(decide(&access, stale, true, true).is_err());
        let (expired, receiver) = request(current.child_token());
        drop(receiver);
        assert!(decide(&access, expired, true, true).is_err());
        assert!(access.shares.lock().unwrap()[&1].permissions.commands == Commands::Ask);
        let (valid, mut receiver) = request(current.child_token());
        decide(&access, valid, true, true).unwrap();
        assert!(
            receiver.try_recv().unwrap()
                && access.shares.lock().unwrap()[&1].permissions.commands == Commands::Bypass
        );
    }

    #[test]
    fn the_helper_is_replaced_even_while_it_runs() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("app.exe");
        let target = folder.path().join("mcp").join("yuuterm-mcp.exe");
        std::fs::write(&source, b"first").unwrap();
        install_helper(&source, &target).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"first");
        std::fs::copy(
            PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/PING.EXE"),
            &target,
        )
        .unwrap();
        let mut running = std::process::Command::new(&target)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::fs::write(&source, b"second").unwrap();
        let replaced = install_helper(&source, &target);
        running.kill().unwrap();
        running.wait().unwrap();
        replaced.unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"second");
        install_helper(&source, &target).unwrap();
        assert_eq!(
            std::fs::read_dir(target.parent().unwrap()).unwrap().count(),
            1
        );
    }

    #[test]
    fn client_names_are_short_plain_text() {
        assert_eq!(client_label("Claude Code"), "Claude Code");
        assert_eq!(client_label(" \u{202e}\n"), "Unnamed client");
        assert_eq!(client_label(&"x".repeat(100)).len(), 48);
    }

    #[test]
    fn unknown_arguments_and_binary_files_are_not_accepted() {
        let extra = serde_json::json!({"session": "1", "command": "ls", "sudo": true});
        assert!(arguments::<RunArguments>(extra).is_err());
        let run: RunArguments =
            arguments(serde_json::json!({"session": "1", "command": "ls"})).unwrap();
        assert_eq!(run.timeout_seconds, 60);
        assert!(file_text("/a", 0, vec![1, 0, 2], Some(3), true).contains("binary"));
        assert_eq!(
            file_text("/a", 2, b"hi".to_vec(), Some(9), false),
            "/a (9 bytes, more from offset 4)\n\nhi"
        );
    }
}
