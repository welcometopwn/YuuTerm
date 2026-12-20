use ring::signature::{ED25519, UnparsedPublicKey};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

pub fn filename(version: &str) -> String {
    format!("YuuTerm-{version}-x64-setup.exe")
}

pub fn installed() -> bool {
    if cfg!(feature = "capture") || super::config::portable_dir().is_some() {
        return false;
    }
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\YuuTerm")
    else {
        return false;
    };
    let Ok(command): Result<String, _> = key.get_value("UninstallString") else {
        return false;
    };
    let path = PathBuf::from(command.trim_matches('"'));
    let Some(dir) = path.parent() else {
        return false;
    };
    path.is_file()
        && path.ends_with("uninstall.exe")
        && std::env::current_exe().is_ok_and(|exe| exe == dir.join("yuuterm-desktop.exe"))
}

struct Pending {
    dir: tempfile::TempDir,
    version: String,
    signature: Vec<u8>,
}
enum State {
    Idle,
    Downloading(Arc<AtomicBool>),
    Ready(Pending),
}
static STATE: Mutex<State> = Mutex::new(State::Idle);

fn verify(key: &[u8], version: &str, digest: &[u8], signature: &[u8]) -> Result<(), String> {
    let mut message = format!("{}\n", filename(version)).into_bytes();
    message.extend_from_slice(digest);
    UnparsedPublicKey::new(&ED25519, key)
        .verify(&message, signature)
        .map_err(|_| "Invalid update signature. Nothing was installed.".into())
}
fn public_key() -> Result<Vec<u8>, String> {
    let hex = include_str!("../update-key.hex").trim();
    if hex.len() != 64 || !hex.is_ascii() {
        return Err("Invalid update key".into());
    }
    (0..64)
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| "Invalid update key".into()))
        .collect()
}

fn download(version: String, cancel: &AtomicBool) -> Result<Pending, String> {
    let name = filename(&version);
    let path = format!("/welcometopwn/yuuterm/releases/download/v{version}/{name}");
    let get = |url: &str, limit| {
        super::update_check::request("github.com", url, limit, || cancel.load(Ordering::Acquire))
    };
    let signature = get(&format!("{path}.sig"), 64)?;
    if signature.len() != 64 || cancel.load(Ordering::Acquire) {
        return Err("Update signature unavailable".into());
    }
    let bytes = get(&path, 128 * 1024 * 1024)?;
    verify(
        &public_key()?,
        &version,
        &Sha256::digest(&bytes),
        &signature,
    )?;
    let dir = tempfile::Builder::new()
        .prefix("YuuTerm-update-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    File::create_new(dir.path().join("setup.exe"))
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|e| e.to_string())?;
    Ok(Pending {
        dir,
        version,
        signature,
    })
}

#[tauri::command]
pub async fn prepare_update(window: tauri::WebviewWindow, version: String) -> Result<(), String> {
    super::main_only(&window)?;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut state = STATE.lock().map_err(|_| "Update busy")?;
        if !matches!(*state, State::Idle) {
            return Err("An update is already pending".into());
        }
        *state = State::Downloading(cancel.clone());
    }
    let worker = cancel.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        if !installed() || !super::update_check::is_upgrade(&version) {
            return Err("This build cannot install that update".into());
        }
        download(version, &worker)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    let mut state = STATE.lock().map_err(|_| "Update busy")?;
    *state = State::Idle;
    if cancel.load(Ordering::Acquire) {
        return Err("Update cancelled".into());
    }
    *state = State::Ready(result?);
    Ok(())
}

#[tauri::command]
pub fn cancel_update(window: tauri::WebviewWindow) -> Result<(), String> {
    super::main_only(&window)?;
    let mut state = STATE.lock().map_err(|_| "Update busy")?;
    if let State::Downloading(flag) = &*state {
        flag.store(true, Ordering::Release);
    } else {
        *state = State::Idle;
    }
    Ok(())
}

#[tauri::command]
pub fn quit_for_update(
    window: tauri::WebviewWindow,
    state: tauri::State<super::Backend>,
) -> Result<(), String> {
    super::main_only(&window)?;
    if !matches!(*STATE.lock().map_err(|_| "Update busy")?, State::Ready(_))
        || !super::lock(&state.sessions)?.is_empty()
    {
        return Err("Close all sessions before quitting".into());
    }
    window.close().map_err(|e| e.to_string())
}

fn launch(p: Pending) -> Result<(), String> {
    if !installed() {
        return Err("The installation path changed".into());
    }
    // Deny writes and deletion between final verification and CreateProcess.
    let path = p.dir.path().join("setup.exe");
    let mut file = File::options()
        .read(true)
        .share_mode(1)
        .open(&path)
        .map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    verify(&public_key()?, &p.version, &hash.finalize(), &p.signature)?;
    std::process::Command::new(&path)
        .current_dir(p.dir.path())
        .args([
            "/P",
            "/UPDATE",
            "/NS",
            &format!("/WAITPID={}", std::process::id()),
        ])
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn on_exit() {
    let Ok(mut state) = STATE.lock() else { return };
    if let State::Ready(p) = std::mem::replace(&mut *state, State::Idle)
        && let Err(error) = launch(p)
    {
        rfd::MessageDialog::new()
            .set_title("YuuTerm update failed")
            .set_description(error)
            .show();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    #[test]
    fn binds_version_platform_and_contents() {
        assert_eq!(public_key().unwrap().len(), 32);
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let digest = Sha256::digest(b"package");
        let mut msg = b"YuuTerm-1.2.3-x64-setup.exe\n".to_vec();
        msg.extend_from_slice(&digest);
        let sig = pair.sign(&msg);
        let key = pair.public_key().as_ref();
        assert!(verify(key, "1.2.3", &digest, sig.as_ref()).is_ok());
        assert!(verify(key, "1.2.4", &digest, sig.as_ref()).is_err());
        assert!(verify(key, "1.2.3", &Sha256::digest(b"changed"), sig.as_ref()).is_err());
        assert!(verify(&public_key().unwrap(), "1.2.3", &digest, sig.as_ref()).is_err());
    }
}
