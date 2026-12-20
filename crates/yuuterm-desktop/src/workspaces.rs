use crate::{main_only, rdp::OleApartment};
use std::{
    cell::RefCell,
    io,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{Emitter, Manager, WebviewWindow};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile},
            DataExchange::COPYDATASTRUCT,
        },
        UI::{
            Shell::{
                DefSubclassProc, FOLDERID_Desktop, IShellLinkW, KF_FLAG_DEFAULT,
                RemoveWindowSubclass, SHGetKnownFolderPath, SetWindowSubclass, ShellLink,
            },
            WindowsAndMessaging::{
                SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COPYDATA, WM_NCDESTROY,
            },
        },
    },
    core::{HSTRING, Interface},
};

const TAG: usize = 0x59545731;
const ID_LEN: usize = 36;

fn valid(id: &str) -> bool {
    id.len() == ID_LEN
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

pub fn argument(args: &[String]) -> Option<String> {
    match args {
        [_, flag, id] if flag == "--workspace" && valid(id) => Some(id.clone()),
        _ => None,
    }
}

pub struct Requests(Mutex<Pending>);
struct Pending {
    id: Option<String>,
    listening: bool,
}
impl Requests {
    pub fn new(id: Option<String>) -> Self {
        Self(Mutex::new(Pending {
            id,
            listening: false,
        }))
    }
}

#[tauri::command]
pub fn take_workspace_request(
    window: WebviewWindow,
    state: tauri::State<Requests>,
) -> Result<Option<String>, String> {
    main_only(&window)?;
    let mut pending = crate::lock(&state.0)?;
    pending.listening = true;
    Ok(pending.id.take())
}

thread_local! {
    static RECEIVER: RefCell<Option<WebviewWindow>> = const { RefCell::new(None) };
}

pub fn attach(window: &WebviewWindow) -> Result<(), Box<dyn std::error::Error>> {
    let hwnd = window.hwnd()?;
    unsafe { SetWindowSubclass(hwnd, Some(receive), TAG, 0).ok()? };
    RECEIVER.set(Some(window.clone()));
    Ok(())
}

fn deliver(id: &str) -> bool {
    let Some(window) = RECEIVER.with_borrow(Clone::clone) else {
        return false;
    };
    let requests = window.state::<Requests>();
    let Ok(mut pending) = requests.0.lock() else {
        return false;
    };
    if !pending.listening {
        pending.id = Some(id.to_owned());
        return true;
    }
    drop(pending);
    window.emit("workspace-open", id).is_ok()
}

unsafe extern "system" fn receive(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        unsafe {
            let _ = RemoveWindowSubclass(hwnd, Some(receive), TAG);
        }
        RECEIVER.set(None);
    }

    if msg == WM_COPYDATA && lp.0 != 0 {
        let data = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
        if data.dwData == TAG {
            if data.cbData as usize != ID_LEN || data.lpData.is_null() {
                return LRESULT(0);
            }
            let bytes = unsafe { std::slice::from_raw_parts(data.lpData.cast::<u8>(), ID_LEN) };
            let ok = std::str::from_utf8(bytes).is_ok_and(|id| valid(id) && deliver(id));
            return LRESULT(ok as isize);
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

pub fn forward(hwnd: HWND, id: &str) -> io::Result<()> {
    let data = COPYDATASTRUCT {
        dwData: TAG,
        cbData: id.len() as u32,
        lpData: id.as_ptr().cast_mut().cast(),
    };
    let mut reply = 0;
    let sent = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(std::ptr::from_ref(&data) as isize),
            SMTO_ABORTIFHUNG,
            3000,
            Some(&mut reply),
        )
    };
    if sent.0 == 0 || reply != 1 {
        return Err(io::Error::other(
            "The running instance could not accept this workspace. Open it from the workspace menu.",
        ));
    }
    Ok(())
}

fn desktop() -> Result<PathBuf, String> {
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None)
            .map_err(|_| "Windows Desktop folder is unavailable")?;
        let result = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        result
            .map(PathBuf::from)
            .map_err(|_| "Invalid desktop path".into())
    }
}

fn save_link(folder: &Path, id: &str, name: &str) -> Result<PathBuf, String> {
    if !valid(id)
        || name.trim().is_empty()
        || name.len() > 512
        || name.chars().any(char::is_control)
    {
        return Err("Invalid workspace name or ID".into());
    }
    let label: String = name
        .trim()
        .chars()
        .take(64)
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    let dest = folder.join(format!("YuuTerm - {label}.lnk"));
    let temp = tempfile::Builder::new()
        .suffix(".lnk")
        .tempfile_in(folder)
        .map_err(|_| "Cannot create a desktop shortcut")?
        .into_temp_path();
    let exe = std::env::current_exe().map_err(|_| "YuuTerm executable path unavailable")?;
    let _ole = OleApartment::enter()?;
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        link.SetPath(&HSTRING::from(exe.as_path()))
            .map_err(|e| e.to_string())?;
        link.SetArguments(&HSTRING::from(format!("--workspace {id}")))
            .map_err(|e| e.to_string())?;
        let file: IPersistFile = link.cast().map_err(|e| e.to_string())?;
        file.Save(&HSTRING::from(temp.to_path_buf().as_path()), true)
            .map_err(|e| e.to_string())?;
    }
    temp.persist_noclobber(&dest).map_err(
        |_| "Cannot save shortcut. Check the desktop for an existing shortcut with this name.",
    )?;
    Ok(dest)
}

#[tauri::command]
pub async fn workspace_shortcut(
    window: WebviewWindow,
    id: String,
    name: String,
) -> Result<(), String> {
    main_only(&window)?;
    let mut folder: Option<PathBuf> = None;
    if crate::lock(&window.state::<crate::Backend>().config)?.fixture {
        if std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() != Ok("workspaces") {
            return Err("Shortcuts disabled in fixtures".into());
        }
        let report = std::env::var_os("YUUTERM_CAPTURE_REPORT").ok_or("Missing fixture path")?;
        folder = Some(
            Path::new(&report)
                .parent()
                .ok_or("Missing fixture directory")?
                .to_owned(),
        );
    }
    tauri::async_runtime::spawn_blocking(move || {
        let folder = match folder {
            Some(path) => path,
            None => desktop()?,
        };
        save_link(&folder, &id, &name).map(|_| ())
    })
    .await
    .map_err(|_| "Shortcut worker stopped")?
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "05dfa0af-92bf-4c60-9395-5081a1cb48ac";
    #[test]
    fn only_a_single_workspace_id_is_forwarded() {
        let mut args = vec!["app".into(), "--workspace".into(), ID.into()];
        assert_eq!(argument(&args).as_deref(), Some(ID));
        args.push("extra".into());
        assert_eq!(argument(&args), None);
        for id in [
            "",
            "server",
            "../host",
            "05dfa0af-92bf-4c60-9395-5081a1cb48a/",
        ] {
            assert!(!valid(id));
        }
    }

    #[test]
    fn shortcut_has_only_id_and_never_replaces_an_existing_file() {
        use windows::Win32::System::Com::STGM_READ;
        let dir = tempfile::tempdir().unwrap();
        let link_path = save_link(dir.path(), ID, "Host A/B").unwrap();
        assert_eq!(link_path.parent(), Some(dir.path()));
        let _ole = OleApartment::enter().unwrap();
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            let file: IPersistFile = link.cast().unwrap();
            file.Load(&HSTRING::from(link_path.as_path()), STGM_READ)
                .unwrap();
            let mut args = [0u16; 128];
            link.GetArguments(&mut args).unwrap();
            let end = args.iter().position(|v| *v == 0).unwrap();
            assert_eq!(
                String::from_utf16(&args[..end]).unwrap(),
                format!("--workspace {ID}")
            );
        }
        let bytes = std::fs::read(&link_path).unwrap();
        assert!(save_link(dir.path(), ID, "Host A/B").is_err());
        assert_eq!(std::fs::read(&link_path).unwrap(), bytes);
        assert!(save_link(dir.path(), "../x", "Host A").is_err());
    }
}
