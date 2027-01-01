use super::*;
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Condvar,
        atomic::{AtomicBool, Ordering as AtomicOrdering},
    },
    time::Duration,
};
use windows::Win32::{
    Foundation::{
        DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC, E_FAIL,
        E_NOTIMPL, OLE_E_ADVISENOTSUPPORTED, S_FALSE, S_OK,
    },
    Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL},
    System::{
        Com::{
            COINIT_MULTITHREADED, CoIncrementMTAUsage, CoInitializeEx, CoUninitialize, DATADIR_GET,
            DVASPECT_CONTENT, FORMATETC, IAdviseSink, IBindCtx, IDataObject, IDataObject_Impl,
            IEnumFORMATETC, IEnumSTATDATA, ISequentialStream_Impl, IStream, IStream_Impl, LOCKTYPE,
            STATFLAG, STATSTG, STGC, STGM_READ, STGM_SHARE_DENY_WRITE, STGMEDIUM, STGMEDIUM_0,
            STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
            TYMED_HGLOBAL, TYMED_ISTREAM,
        },
        DataExchange::RegisterClipboardFormatW,
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        Ole::{DROPEFFECT, DROPEFFECT_COPY, DoDragDrop, IDropSource, IDropSource_Impl},
        SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS},
    },
    UI::Shell::{
        CFSTR_FILECONTENTS, CFSTR_FILEDESCRIPTORW, FD_ATTRIBUTES, FD_FILESIZE, FD_UNICODE,
        FILEDESCRIPTORW, IDataObjectAsyncCapability, IDataObjectAsyncCapability_Impl,
        SHCreateStdEnumFmtEtc, SHCreateStreamOnFileEx,
    },
};
use windows_core::{AgileReference, BOOL, HRESULT, HSTRING, Ref, implement};

const LIVE_POLL: Duration = Duration::from_millis(50);
const CANCELLED: HRESULT = HRESULT(0x800704C7u32 as i32);
const MAX_NAME: usize = 259;
static DRAGS: Mutex<BTreeMap<u64, Arc<Shared>>> = Mutex::new(BTreeMap::new());

struct Item {
    name: Vec<u16>,
    local: PathBuf,
    directory: bool,
    size: u64,
}
enum Stage {
    Idle,
    Waiting,
    Ready(Arc<Vec<Item>>),
    Failed,
}
type Request = dyn Fn(Vec<PathBuf>) -> Result<(), String> + Send + Sync;
#[derive(Debug, PartialEq, Eq)]
enum Cancellation {
    Unused,
    Downloading,
}
type Cancel = dyn Fn(Cancellation) + Send + Sync;
struct Shared {
    stage: Mutex<Stage>,
    changed: Condvar,
    operating: AtomicBool,
    staging: Mutex<Option<tempfile::TempDir>>,
    request: Box<Request>,
    cancel: Box<Cancel>,
    live: Arc<Vec<Item>>,
    delivered: Vec<AtomicBool>,
}
impl Shared {
    fn new(live: Vec<Item>, request: Box<Request>, cancel: Box<Cancel>) -> Arc<Self> {
        Arc::new(Self {
            stage: Mutex::new(Stage::Idle),
            changed: Condvar::new(),
            operating: AtomicBool::new(false),
            staging: Mutex::new(None),
            request,
            cancel,
            delivered: live.iter().map(|_| AtomicBool::new(false)).collect(),
            live: Arc::new(live),
        })
    }
    fn set(&self, stage: Stage) {
        if let Ok(mut current) = self.stage.lock() {
            *current = stage;
        }
        self.changed.notify_all();
    }
    fn begin(&self) -> Result<(), String> {
        let directory = tempfile::Builder::new()
            .prefix("YuuTerm-drag-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        let root = directory.path().to_owned();
        *lock(&self.staging)? = Some(directory);
        if self.live.is_empty() {
            return (self.request)(vec![root]);
        }
        let folders = (0..self.live.len())
            .map(|index| root.join(index.to_string()))
            .collect::<Vec<_>>();
        for folder in &folders {
            std::fs::create_dir(folder).map_err(|e| e.to_string())?;
        }
        (self.request)(folders)
    }
    fn start(&self) -> Option<std::sync::MutexGuard<'_, Stage>> {
        let mut stage = self.stage.lock().ok()?;
        if matches!(*stage, Stage::Idle) {
            *stage = Stage::Waiting;
            drop(stage);
            if self.begin().is_err() {
                self.set(Stage::Failed);
                (self.cancel)(Cancellation::Unused);
            }
            stage = self.stage.lock().ok()?;
        }
        Some(stage)
    }
    fn items(&self) -> Option<Arc<Vec<Item>>> {
        if !self.operating.load(AtomicOrdering::Acquire) {
            return None;
        }
        if !self.live.is_empty() {
            return Some(self.live.clone());
        }
        let stage = self
            .changed
            .wait_while(self.start()?, |s| matches!(s, Stage::Waiting))
            .ok()?;
        match &*stage {
            Stage::Ready(items) => Some(items.clone()),
            _ => None,
        }
    }
    // Escape and drops rejected by Explorer never ask for file contents.
    // An async drop may still be idle when DoDragDrop returns.
    fn discard_unused(&self) {
        let Ok(mut stage) = self.stage.lock() else {
            return;
        };
        if matches!(*stage, Stage::Idle) && !self.operating.load(AtomicOrdering::Acquire) {
            *stage = Stage::Failed;
            drop(stage);
            (self.cancel)(Cancellation::Unused);
        }
    }
    fn ended(&self) {
        self.operating.store(false, AtomicOrdering::Release);
        self.discard_unused();
        let waiting = self
            .stage
            .lock()
            .is_ok_and(|stage| matches!(*stage, Stage::Waiting));
        if waiting
            && self
                .delivered
                .iter()
                .any(|done| !done.load(AtomicOrdering::Acquire))
        {
            (self.cancel)(Cancellation::Downloading);
        }
    }
    fn finish(&self, complete: bool) -> Result<(), String> {
        if complete && !self.live.is_empty() {
            self.set(Stage::Ready(self.live.clone()));
            return Ok(());
        }
        let result = if complete {
            lock(&self.staging)?
                .as_ref()
                .ok_or_else(|| "This drag is no longer active".to_owned())
                .and_then(|directory| staged_items(directory.path()))
        } else {
            Err("The download did not finish".into())
        };
        match result {
            Ok(items) => {
                self.set(Stage::Ready(Arc::new(items)));
                Ok(())
            }
            Err(error) => {
                self.set(Stage::Failed);
                Err(error)
            }
        }
    }
}

fn staged_items(root: &Path) -> Result<Vec<Item>, String> {
    let mut items = Vec::new();
    let mut pending = vec![(root.to_owned(), String::new())];
    while let Some((directory, prefix)) = pending.pop() {
        for entry in std::fs::read_dir(&directory).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let metadata = entry.metadata().map_err(|e| e.to_string())?;
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            let wide = name.encode_utf16().collect::<Vec<_>>();
            if wide.len() > MAX_NAME {
                return Err(format!(
                    "{name} is too long for drag and drop; use Download instead"
                ));
            }
            if metadata.is_dir() {
                pending.push((entry.path(), format!("{name}\\")));
            }
            items.push(Item {
                name: wide,
                local: entry.path(),
                directory: metadata.is_dir(),
                size: metadata.len(),
            });
        }
    }
    if items.is_empty() {
        return Err("Nothing was downloaded".into());
    }
    Ok(items)
}

fn live_items(files: &[DragFile]) -> Vec<Item> {
    let mut names = std::collections::HashSet::new();
    files
        .iter()
        .map(|file| {
            let name = safe_name(&file.path);
            let wide = name.encode_utf16().collect::<Vec<_>>();
            (wide.len() <= MAX_NAME && names.insert(name.to_lowercase())).then_some(Item {
                name: wide,
                local: name.into(),
                directory: false,
                size: file.size?,
            })
        })
        .collect::<Option<_>>()
        .unwrap_or_default()
}

#[implement(IStream, Agile = false)]
struct LiveStream {
    shared: Arc<Shared>,
    index: usize,
    position: Mutex<u64>,
    file: Mutex<Option<std::fs::File>>,
}
impl LiveStream {
    fn new(shared: Arc<Shared>, index: usize, position: u64) -> Self {
        Self {
            shared,
            index,
            position: Mutex::new(position),
            file: Mutex::new(None),
        }
    }
    fn folder(&self) -> Option<PathBuf> {
        let staging = self.shared.staging.lock().ok()?;
        Some(staging.as_ref()?.path().join(self.index.to_string()))
    }
    fn fill(&self, buffer: &mut [u8]) -> Result<usize, HRESULT> {
        use std::os::windows::fs::FileExt;
        let item = &self.shared.live[self.index];
        let mut position = self.position.lock().map_err(|_| E_FAIL)?;
        let mut file = self.file.lock().map_err(|_| E_FAIL)?;
        let folder = self.folder().ok_or(E_FAIL)?;
        let target = folder.join(&item.local);
        let mut filled = 0;
        loop {
            let finished = !matches!(
                *self.shared.stage.lock().map_err(|_| E_FAIL)?,
                Stage::Waiting
            );
            let done = target.is_file();
            if finished && !done {
                return Err(CANCELLED);
            }
            if file.is_none() {
                *file = if done {
                    Some(std::fs::File::open(&target).map_err(|_| E_FAIL)?)
                } else {
                    std::fs::read_dir(&folder)
                        .ok()
                        .and_then(|mut entries| entries.next()?.ok())
                        .and_then(|entry| std::fs::File::open(entry.path()).ok())
                };
            }
            let mut ended = false;
            if let Some(file) = file.as_ref() {
                // Explorer already has a fixed size in FILEDESCRIPTORW. A stale
                // listing must not turn a changed file into a successful copy.
                if done && file.metadata().map_err(|_| E_FAIL)?.len() != item.size {
                    return Err(CANCELLED);
                }
                while filled < buffer.len() && !ended {
                    let read = file
                        .seek_read(&mut buffer[filled..], *position + filled as u64)
                        .map_err(|_| E_FAIL)?;
                    filled += read;
                    ended = read == 0;
                }
            }
            let reached = *position + filled as u64;
            if done && file.is_some() && (ended || filled == buffer.len()) {
                *position = reached;
                if ended || reached >= item.size {
                    self.shared.delivered[self.index].store(true, AtomicOrdering::Release);
                }
                return Ok(filled);
            }
            if filled == buffer.len() && reached < item.size {
                *position = reached;
                return Ok(filled);
            }
            let stage = self.shared.stage.lock().map_err(|_| E_FAIL)?;
            drop(
                self.shared
                    .changed
                    .wait_timeout(stage, LIVE_POLL)
                    .map_err(|_| E_FAIL)?,
            );
        }
    }
}
impl ISequentialStream_Impl for LiveStream_Impl {
    fn Read(&self, target: *mut std::ffi::c_void, length: u32, read: *mut u32) -> HRESULT {
        if target.is_null() {
            return E_FAIL;
        }
        let buffer = unsafe {
            std::ptr::write_bytes(target.cast::<u8>(), 0, length as usize);
            std::slice::from_raw_parts_mut(target.cast::<u8>(), length as usize)
        };
        let (count, result) = match self.fill(buffer) {
            Ok(count) if count < buffer.len() => (count, S_FALSE),
            Ok(count) => (count, S_OK),
            Err(error) => (0, error),
        };
        if let Some(read) = unsafe { read.as_mut() } {
            *read = count as u32;
        }
        result
    }
    fn Write(&self, _: *const std::ffi::c_void, _: u32, _: *mut u32) -> HRESULT {
        E_NOTIMPL
    }
}
impl IStream_Impl for LiveStream_Impl {
    fn Seek(&self, offset: i64, origin: STREAM_SEEK, output: *mut u64) -> windows_core::Result<()> {
        let mut position = self.position.lock().map_err(|_| E_FAIL)?;
        let base = match origin {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => *position,
            STREAM_SEEK_END => self.shared.live[self.index].size,
            _ => return Err(E_FAIL.into()),
        };
        *position = base.checked_add_signed(offset).ok_or(E_FAIL)?;
        if let Some(output) = unsafe { output.as_mut() } {
            *output = *position;
        }
        Ok(())
    }
    fn SetSize(&self, _: u64) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn CopyTo(
        &self,
        target: Ref<IStream>,
        length: u64,
        read: *mut u64,
        written: *mut u64,
    ) -> windows_core::Result<()> {
        let target = target.ok()?;
        let mut buffer = vec![0; 256 * 1024];
        let mut copied = 0u64;
        while copied < length {
            let wanted = (length - copied).min(buffer.len() as u64) as usize;
            let count = self.fill(&mut buffer[..wanted])?;
            let mut offset = 0;
            while offset < count {
                let mut sent = 0;
                let rest = &buffer[offset..count];
                unsafe { target.Write(rest.as_ptr().cast(), rest.len() as u32, Some(&mut sent)) }
                    .ok()?;
                if sent == 0 {
                    return Err(E_FAIL.into());
                }
                offset += sent as usize;
            }
            copied += count as u64;
            if count < wanted {
                break;
            }
        }
        for output in [read, written] {
            if let Some(output) = unsafe { output.as_mut() } {
                *output = copied;
            }
        }
        Ok(())
    }
    fn Commit(&self, _: &STGC) -> windows_core::Result<()> {
        Ok(())
    }
    fn Revert(&self) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Stat(&self, output: *mut STATSTG, _: &STATFLAG) -> windows_core::Result<()> {
        let output = unsafe { output.as_mut() }.ok_or(E_FAIL)?;
        *output = STATSTG {
            r#type: STGTY_STREAM.0 as u32,
            cbSize: self.shared.live[self.index].size,
            ..Default::default()
        };
        Ok(())
    }
    fn Clone(&self) -> windows_core::Result<IStream> {
        let position = *self.position.lock().map_err(|_| E_FAIL)?;
        Ok(LiveStream::new(self.shared.clone(), self.index, position).into())
    }
}

fn formats() -> [FORMATETC; 2] {
    let format = |name, tymed| FORMATETC {
        cfFormat: unsafe { RegisterClipboardFormatW(name) } as u16,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed,
    };
    [
        format(CFSTR_FILEDESCRIPTORW, TYMED_HGLOBAL.0 as u32),
        format(CFSTR_FILECONTENTS, TYMED_ISTREAM.0 as u32),
    ]
}
fn requested(format: &FORMATETC) -> Option<usize> {
    formats().iter().position(|known| {
        known.cfFormat == format.cfFormat
            && known.dwAspect == format.dwAspect
            && known.tymed & format.tymed != 0
    })
}
fn descriptor(items: &[Item]) -> windows_core::Result<STGMEDIUM> {
    let mut bytes = (items.len() as u32).to_ne_bytes().to_vec();
    for item in items {
        let mut entry = FILEDESCRIPTORW {
            dwFlags: (FD_ATTRIBUTES.0 | FD_FILESIZE.0 | FD_UNICODE.0) as u32,
            dwFileAttributes: if item.directory {
                FILE_ATTRIBUTE_DIRECTORY.0
            } else {
                FILE_ATTRIBUTE_NORMAL.0
            },
            nFileSizeHigh: if item.directory {
                0
            } else {
                (item.size >> 32) as u32
            },
            nFileSizeLow: if item.directory { 0 } else { item.size as u32 },
            ..Default::default()
        };
        let mut name = [0u16; 260];
        name[..item.name.len()].copy_from_slice(&item.name);
        entry.cFileName = name;
        bytes.extend_from_slice(unsafe {
            std::slice::from_raw_parts(
                std::ptr::from_ref(&entry).cast::<u8>(),
                size_of::<FILEDESCRIPTORW>(),
            )
        });
    }
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let target = GlobalLock(memory).cast::<u8>();
        if target.is_null() {
            return Err(E_FAIL.into());
        }
        target.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        let _ = GlobalUnlock(memory);
        Ok(STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: memory },
            pUnkForRelease: Default::default(),
        })
    }
}

fn stream_medium(stream: IStream) -> STGMEDIUM {
    STGMEDIUM {
        tymed: TYMED_ISTREAM.0 as u32,
        u: STGMEDIUM_0 {
            pstm: std::mem::ManuallyDrop::new(Some(stream)),
        },
        pUnkForRelease: Default::default(),
    }
}

#[implement(IDataObject, IDataObjectAsyncCapability, Agile = false)]
struct RemoteFiles(Arc<Shared>);
impl IDataObject_Impl for RemoteFiles_Impl {
    fn GetData(&self, format: *const FORMATETC) -> windows_core::Result<STGMEDIUM> {
        let format = unsafe { format.as_ref() }.ok_or(E_FAIL)?;
        let kind = requested(format).ok_or(DV_E_FORMATETC)?;
        let items = self.0.items().ok_or(E_FAIL)?;
        if kind == 0 {
            return descriptor(&items);
        }
        let (index, item) = usize::try_from(format.lindex)
            .ok()
            .and_then(|index| Some((index, items.get(index)?)))
            .filter(|(_, item)| !item.directory)
            .ok_or(DV_E_FORMATETC)?;
        if !self.0.live.is_empty() {
            drop(self.0.start().ok_or(E_FAIL)?);
            return Ok(stream_medium(
                LiveStream::new(self.0.clone(), index, 0).into(),
            ));
        }
        let stream = unsafe {
            SHCreateStreamOnFileEx(
                &HSTRING::from(item.local.as_os_str()),
                STGM_READ.0 | STGM_SHARE_DENY_WRITE.0,
                0,
                false,
                None,
            )
        }?;
        Ok(stream_medium(stream))
    }
    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn QueryGetData(&self, format: *const FORMATETC) -> HRESULT {
        match unsafe { format.as_ref() }.and_then(requested) {
            Some(_) => S_OK,
            None => DV_E_FORMATETC,
        }
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, output: *mut FORMATETC) -> HRESULT {
        if let Some(output) = unsafe { output.as_mut() } {
            output.ptd = std::ptr::null_mut();
        }
        E_NOTIMPL
    }
    fn SetData(
        &self,
        _: *const FORMATETC,
        _: *const STGMEDIUM,
        _: BOOL,
    ) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumFormatEtc(&self, direction: u32) -> windows_core::Result<IEnumFORMATETC> {
        if direction != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        unsafe { SHCreateStdEnumFmtEtc(&formats()) }
    }
    fn DAdvise(
        &self,
        _: *const FORMATETC,
        _: u32,
        _: Ref<IAdviseSink>,
    ) -> windows_core::Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn DUnadvise(&self, _: u32) -> windows_core::Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn EnumDAdvise(&self) -> windows_core::Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}
impl IDataObjectAsyncCapability_Impl for RemoteFiles_Impl {
    fn SetAsyncMode(&self, _: BOOL) -> windows_core::Result<()> {
        Ok(())
    }
    fn GetAsyncMode(&self) -> windows_core::Result<BOOL> {
        Ok(true.into())
    }
    fn StartOperation(&self, _: Ref<IBindCtx>) -> windows_core::Result<()> {
        self.0.operating.store(true, AtomicOrdering::Release);
        Ok(())
    }
    fn InOperation(&self) -> windows_core::Result<BOOL> {
        Ok(self.0.operating.load(AtomicOrdering::Acquire).into())
    }
    fn EndOperation(&self, _: HRESULT, _: Ref<IBindCtx>, _: u32) -> windows_core::Result<()> {
        self.0.ended();
        Ok(())
    }
}

#[implement(IDropSource)]
struct Source(AtomicBool);
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if keys.contains(MK_LBUTTON) {
            self.0.store(true, AtomicOrdering::Relaxed);
            S_OK
        } else if self.0.load(AtomicOrdering::Relaxed) {
            DRAGDROP_S_DROP
        } else {
            DRAGDROP_S_CANCEL
        }
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

fn data_object(shared: Arc<Shared>) -> Result<AgileReference<IDataObject>, String> {
    static APARTMENT: std::sync::Once = std::sync::Once::new();
    APARTMENT.call_once(|| {
        let _ = unsafe { CoIncrementMTAUsage() };
    });
    std::thread::spawn(move || unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        let reference = {
            let object: IDataObject = RemoteFiles(shared).into();
            AgileReference::new(&object).map_err(|e| e.to_string())
        };
        CoUninitialize();
        reference
    })
    .join()
    .map_err(|_| "Drag and drop could not start".to_owned())?
}

fn drag(data: &AgileReference<IDataObject>) -> Result<(), String> {
    let data = data.resolve().map_err(|e| e.to_string())?;
    let source: IDropSource = Source(AtomicBool::new(false)).into();
    let mut effect = DROPEFFECT::default();
    unsafe { DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect) }
        .ok()
        .map_err(|e| e.to_string())
}

#[derive(Deserialize)]
pub(crate) struct DragFile {
    path: String,
    size: Option<u64>,
}

#[tauri::command]
pub(crate) async fn drag_out(
    window: WebviewWindow,
    state: State<'_, Backend>,
    id: u64,
    drag: u64,
    files: Vec<DragFile>,
) -> Result<(), String> {
    use tauri::Emitter;
    main_only(&window)?;
    active_session(&*lock(&state.sessions)?, id)?;
    let target = window.clone();
    let cancelled = window.clone();
    let shared = Shared::new(
        live_items(&files),
        Box::new(move |directories| {
            let folders = directories
                .into_iter()
                .map(|directory| transfers::stage_folder(id, directory))
                .collect::<Result<Vec<_>, _>>()?;
            target
                .emit(
                    "drag-out-requested",
                    serde_json::json!({"drag": drag, "folders": folders}),
                )
                .map_err(|e| e.to_string())
        }),
        Box::new(move |reason| {
            // Active downloads still need their staging folder until drag_out_ready.
            if reason == Cancellation::Unused
                && let Ok(mut drags) = DRAGS.lock()
            {
                drags.remove(&drag);
            }
            let _ = cancelled.emit("drag-out-cancelled", drag);
        }),
    );
    {
        let mut drags = lock(&DRAGS)?;
        if drags.contains_key(&drag) {
            return Err("This drag is already active".into());
        }
        drags.insert(drag, shared.clone());
    }
    let result = async {
        let data = data_object(shared.clone())?;
        #[cfg(feature = "capture")]
        if lock(&state.config)?.fixture {
            let directory = PathBuf::from(
                std::env::var("YUUTERM_CAPTURE_PROFILE").map_err(|_| "Fixture path missing")?,
            )
            .with_file_name("dragged");
            std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
            let shared = shared.clone();
            return tokio::task::spawn_blocking(move || {
                shell_drop::into_folder(&data, &directory, &shared)
            })
            .await
            .map_err(|e| e.to_string())?;
        }
        let (done, finished) = tokio::sync::oneshot::channel();
        window
            .run_on_main_thread(move || {
                let _ = done.send(super::drag_out::drag(&data));
            })
            .map_err(|e| e.to_string())?;
        finished
            .await
            .map_err(|_| "Drag and drop stopped".to_owned())?
    }
    .await;
    shared.discard_unused();
    result
}

#[tauri::command]
pub(crate) async fn drag_out_ready(
    window: WebviewWindow,
    drag: u64,
    complete: bool,
) -> Result<(), String> {
    main_only(&window)?;
    let shared = lock(&DRAGS)?.remove(&drag);
    match shared {
        Some(shared) => tokio::task::spawn_blocking(move || shared.finish(complete))
            .await
            .map_err(|e| e.to_string())?,
        None => Err("This drag is no longer active".into()),
    }
}

#[cfg(any(test, feature = "capture"))]
mod shell_drop {
    use super::*;
    use std::time::Instant;
    use windows::Win32::{
        Foundation::POINTL,
        System::Ole::{IDropTarget, OleInitialize, OleUninitialize},
        UI::{
            Shell::{BHID_SFUIObject, IShellItem, SHCreateItemFromParsingName},
            WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW},
        },
    };

    pub(super) fn into_folder(
        data: &AgileReference<IDataObject>,
        directory: &Path,
        shared: &Shared,
    ) -> Result<(), String> {
        unsafe {
            OleInitialize(None).map_err(|e| e.to_string())?;
            let result = run(data, directory, shared).map_err(|e| e.to_string());
            OleUninitialize();
            result
        }
    }
    unsafe fn run(
        data: &AgileReference<IDataObject>,
        directory: &Path,
        shared: &Shared,
    ) -> windows_core::Result<()> {
        unsafe {
            let data = data.resolve()?;
            let folder: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(directory.as_os_str()), None)?;
            let target: IDropTarget = folder.BindToHandler(None, &BHID_SFUIObject)?;
            let point = POINTL::default();
            let mut effect = DROPEFFECT_COPY;
            target.DragEnter(&data, MK_LBUTTON, point, &mut effect)?;
            if effect != DROPEFFECT_COPY || !matches!(*shared.stage.lock().unwrap(), Stage::Idle) {
                return Err(E_FAIL.into());
            }
            target.DragOver(MK_LBUTTON, point, &mut effect)?;
            target.Drop(&data, MODIFIERKEYS_FLAGS(0), point, &mut effect)?;
            let end = Instant::now() + Duration::from_secs(20);
            while Instant::now() < end {
                let mut message = MSG::default();
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
                let settled = matches!(
                    *shared.stage.lock().unwrap(),
                    Stage::Ready(_) | Stage::Failed
                );
                if settled && !shared.operating.load(AtomicOrdering::Acquire) {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(E_FAIL.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unused_drag_is_discarded_once_after_windows_releases_it() {
        for accepted in [false, true] {
            let (tx, rx) = std::sync::mpsc::channel();
            let shared = Shared::new(
                vec![],
                Box::new(|_| panic!("No download requested")),
                Box::new(move |reason| tx.send(reason).unwrap()),
            );
            shared.operating.store(accepted, AtomicOrdering::Release);
            shared.discard_unused();
            if accepted {
                assert!(rx.try_recv().is_err());
                shared.ended();
            }
            shared.discard_unused();
            assert_eq!(rx.try_iter().collect::<Vec<_>>(), [Cancellation::Unused]);
        }
    }

    #[test]
    fn finished_stream_rejects_missing_or_resized_files() {
        for size in [None, Some(2), Some(6)] {
            let shared = Shared::new(
                live_items(&[DragFile {
                    path: "/test.bin".into(),
                    size: Some(4),
                }]),
                Box::new(move |folders| {
                    if let Some(size) = size {
                        std::fs::write(folders[0].join("test.bin"), vec![1; size]).unwrap();
                    }
                    Ok(())
                }),
                Box::new(|_| {}),
            );
            drop(shared.start().unwrap());
            shared.finish(true).unwrap();
            let stream = LiveStream::new(shared.clone(), 0, 0);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || tx.send(stream.fill(&mut [0; 4])).unwrap());
            assert_eq!(
                rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                Err(CANCELLED)
            );
            assert!(!shared.delivered[0].load(AtomicOrdering::Acquire));
        }
    }

    fn dropped(fill: fn(&Path), complete: bool) -> (tempfile::TempDir, PathBuf) {
        let target = tempfile::tempdir().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let shared = Shared::new(
            Vec::new(),
            Box::new(move |mut folders| tx.send(folders.remove(0)).map_err(|e| e.to_string())),
            Box::new(|_| {}),
        );
        let data = data_object(shared.clone()).unwrap();
        let download = shared.clone();
        let worker = std::thread::spawn(move || {
            let staging = rx.recv_timeout(Duration::from_secs(20)).unwrap();
            fill(&staging);
            assert_eq!(download.finish(complete).is_ok(), complete);
            staging
        });
        let directory = target.path().to_owned();
        std::thread::spawn(move || {
            shell_drop::into_folder(&data, &directory, &shared).unwrap();
        })
        .join()
        .unwrap();
        (target, worker.join().unwrap())
    }

    #[test]
    fn the_windows_shell_copies_a_dragged_folder_with_its_content() {
        let (target, staging) = dropped(
            |staging| {
                std::fs::create_dir_all(staging.join("logs/deep/empty")).unwrap();
                std::fs::write(staging.join("logs/one.txt"), b"one").unwrap();
                std::fs::write(staging.join("logs/deep/zwei ä.bin"), vec![7; 200_000]).unwrap();
                std::fs::write(staging.join("single.txt"), b"").unwrap();
            },
            true,
        );
        let root = target.path();
        assert_eq!(std::fs::read(root.join("logs/one.txt")).unwrap(), b"one");
        assert_eq!(
            std::fs::read(root.join("logs/deep/zwei ä.bin")).unwrap(),
            vec![7; 200_000]
        );
        assert!(root.join("logs/deep/empty").is_dir());
        assert_eq!(std::fs::read(root.join("single.txt")).unwrap(), b"");
        for _ in 0..100 {
            if !staging.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!staging.exists());
    }

    #[test]
    fn a_failed_download_copies_nothing() {
        let (target, _) = dropped(
            |staging| std::fs::write(staging.join("partial.txt"), b"x").unwrap(),
            false,
        );
        assert_eq!(std::fs::read_dir(target.path()).unwrap().count(), 0);
    }

    #[test]
    #[ignore = "Requires the Windows Shell conflict dialog. Choose Skip, then Replace."]
    fn explorer_honors_skip_then_replace_for_an_existing_file() {
        let target = tempfile::tempdir().unwrap();
        let name = "yuuterm-drop-check.txt";
        let destination = target.path().join(name);
        std::fs::write(&destination, b"existing").unwrap();
        for replace in [false, true] {
            let (tx, rx) = std::sync::mpsc::channel();
            let cancel = tx.clone();
            let shared = Shared::new(
                live_items(&[DragFile {
                    path: format!("/srv/{name}"),
                    size: Some(11),
                }]),
                Box::new(move |folders| tx.send(Some(folders)).map_err(|e| e.to_string())),
                Box::new(move |_| {
                    let _ = cancel.send(None);
                }),
            );
            let data = data_object(shared.clone()).unwrap();
            let worker = std::thread::spawn({
                let shared = shared.clone();
                move || {
                    if let Some(folders) = rx.recv_timeout(Duration::from_secs(25)).unwrap() {
                        std::fs::write(folders[0].join(name), b"replacement").unwrap();
                        shared.finish(true).unwrap();
                    }
                }
            });
            eprintln!("Choose {}", if replace { "Replace" } else { "Skip" });
            shell_drop::into_folder(&data, target.path(), &shared).unwrap();
            worker.join().unwrap();
            assert_eq!(
                std::fs::read_to_string(&destination).unwrap(),
                if replace { "replacement" } else { "existing" }
            );
            assert_eq!(std::fs::read_dir(target.path()).unwrap().count(), 1);
        }
    }

    fn live_drop(
        size: u64,
        download: impl FnOnce(&Path, &Path, &Shared) + Send + 'static,
    ) -> (tempfile::TempDir, usize) {
        let target = tempfile::tempdir().unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<Vec<PathBuf>>();
        let cancels = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = cancels.clone();
        let shared = Shared::new(
            live_items(&[DragFile {
                path: "/srv/big.bin".into(),
                size: Some(size),
            }]),
            Box::new(move |folders| tx.send(folders).map_err(|e| e.to_string())),
            Box::new(move |_| {
                counted.fetch_add(1, AtomicOrdering::Relaxed);
            }),
        );
        let data = data_object(shared.clone()).unwrap();
        let worker = std::thread::spawn({
            let shared = shared.clone();
            let copied = target.path().join("big.bin");
            move || {
                let folders = rx.recv_timeout(Duration::from_secs(20)).unwrap();
                download(&folders[0], &copied, &shared);
            }
        });
        let directory = target.path().to_owned();
        std::thread::spawn(move || {
            shell_drop::into_folder(&data, &directory, &shared).unwrap();
        })
        .join()
        .unwrap();
        worker.join().unwrap();
        (target, cancels.load(AtomicOrdering::Relaxed))
    }

    #[test]
    fn a_dragged_file_reaches_windows_while_it_still_downloads() {
        use std::io::Write;
        let data = (0..6_000_000u32)
            .map(|i| (i / 251) as u8)
            .collect::<Vec<_>>();
        let expected = data.clone();
        let (target, cancels) = live_drop(data.len() as u64, move |folder, copied, shared| {
            let partial = folder.join(".yuuterm-test.part");
            let mut file = std::fs::File::create(&partial).unwrap();
            file.write_all(&data[..5_000_000]).unwrap();
            let end = std::time::Instant::now() + Duration::from_secs(10);
            while std::fs::read(copied).map_or(0, |bytes| bytes.iter().filter(|b| **b != 0).count())
                < 1_000_000
            {
                assert!(std::time::Instant::now() < end, "Windows received nothing");
                std::thread::sleep(Duration::from_millis(20));
            }
            file.write_all(&data[5_000_000..]).unwrap();
            drop(file);
            std::fs::rename(&partial, folder.join("big.bin")).unwrap();
            shared.finish(true).unwrap();
        });
        assert!(std::fs::read(target.path().join("big.bin")).unwrap() == expected);
        assert_eq!(cancels, 0);
    }

    fn copy_windows() -> usize {
        use windows::Win32::{
            Foundation::{HWND, LPARAM},
            UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible},
        };
        unsafe extern "system" fn count(window: HWND, total: LPARAM) -> BOOL {
            unsafe {
                let mut process = 0;
                GetWindowThreadProcessId(window, Some(&mut process));
                if process == std::process::id() && IsWindowVisible(window).as_bool() {
                    *(total.0 as *mut usize) += 1;
                }
            }
            true.into()
        }
        let mut total = 0usize;
        unsafe { EnumWindows(Some(count), LPARAM(&raw mut total as isize)) }.unwrap();
        total
    }

    #[test]
    fn a_slow_drag_shows_no_windows_copy_dialog() {
        use std::io::Write;
        let (target, _) = live_drop(2_000_000, |folder, _, shared| {
            let partial = folder.join(".yuuterm-test.part");
            let mut file = std::fs::File::create(&partial).unwrap();
            for _ in 0..8 {
                file.write_all(&[7; 250_000]).unwrap();
                std::thread::sleep(Duration::from_millis(500));
                assert_eq!(copy_windows(), 0);
            }
            drop(file);
            std::fs::rename(&partial, folder.join("big.bin")).unwrap();
            shared.finish(true).unwrap();
        });
        let copied = std::fs::metadata(target.path().join("big.bin")).unwrap();
        assert_eq!(copied.len(), 2_000_000);
    }

    #[test]
    fn explorer_does_not_keep_a_truncated_copy_after_a_size_change() {
        for actual in [400_000, 1_700_000] {
            let (target, _) = live_drop(1_000_000, move |folder, _, shared| {
                std::fs::write(folder.join("big.bin"), vec![7; actual]).unwrap();
                shared.finish(true).unwrap();
            });
            assert_eq!(std::fs::read_dir(target.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn a_dragged_file_that_fails_midway_leaves_no_partial_copy() {
        let (target, _) = live_drop(6_000_000, |folder, _, shared| {
            std::fs::write(folder.join(".yuuterm-test.part"), vec![5; 3_000_000]).unwrap();
            std::thread::sleep(Duration::from_millis(500));
            assert!(shared.finish(false).is_err());
        });
        assert_eq!(std::fs::read_dir(target.path()).unwrap().count(), 0);
    }

    #[test]
    fn only_files_with_known_sizes_and_distinct_names_are_streamed() {
        let file = |path: &str, size| DragFile {
            path: path.into(),
            size,
        };
        let names = |files: &[DragFile]| live_items(files).len();
        assert_eq!(names(&[file("/a", Some(1)), file("/b", Some(5 << 30))]), 2);
        assert_eq!(names(&[file("/a", Some(1)), file("/folder", None)]), 0);
        assert_eq!(names(&[file("/a:b", Some(1)), file("/a?b", Some(1))]), 0);
    }

    #[test]
    fn names_beyond_the_shell_limit_are_refused() {
        let staging = tempfile::tempdir().unwrap();
        let deep = staging
            .path()
            .join("a".repeat(100))
            .join("b".repeat(100))
            .join("c".repeat(100));
        std::fs::create_dir_all(deep).unwrap();
        let error = staged_items(staging.path()).err().unwrap();
        assert!(error.contains("too long"), "{error}");
    }
}
