//! Local-only VPN profiles. IPC carries opaque references and display names only.
use crate::{
    credentials::{self, Secret, StorageIdentity, Target},
    main_only,
};
use std::io::Read;
use tauri::WebviewWindow;
use yuuterm_core::{Profile, ProxyKind};
use yuuterm_ssh::vpn::Config;
use zeroize::Zeroizing;

pub fn load(profile: &Profile) -> Result<Option<Config>, String> {
    let Some(proxy) = profile.proxy.as_ref().filter(|p| p.kind == ProxyKind::Vpn) else {
        return Ok(None);
    };
    let (_, secret) = credentials::load(&Target::for_vpn(&proxy.host)?)?
        .ok_or("VPN missing on this PC. Import the configuration and select it in Gateways.")?;
    Config::parse(secret.expose_for_authentication())
        .map(Some)
        .map_err(|e| e.to_string())
}

const FIXTURE_PROFILE: &str = "Lab.0123456789abcdef0123456789abcdef";

fn fixture(window: &WebviewWindow) -> Result<bool, String> {
    main_only(window)?;
    #[cfg(feature = "capture")]
    {
        use tauri::Manager;
        Ok(crate::lock(&window.state::<crate::Backend>().config)?.fixture)
    }
    #[cfg(not(feature = "capture"))]
    Ok(false)
}

#[tauri::command]
pub async fn vpn_names(window: WebviewWindow) -> Result<Vec<String>, String> {
    if fixture(&window)? {
        return Ok(vec![FIXTURE_PROFILE.into()]);
    }
    tauri::async_runtime::spawn_blocking(credentials::vpn_names)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn vpn_import(window: WebviewWindow) -> Result<Option<String>, String> {
    if fixture(&window)? {
        return Err("Unavailable during capture".into());
    }
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_title("Choose a VPN client profile")
        .add_filter("VPN profile", &["conf"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || import_file(file.path()))
        .await
        .map_err(|e| e.to_string())?
}

fn import_file(path: &std::path::Path) -> Result<Option<String>, String> {
    let invalid_name =
        "Rename the .conf file to a short profile name without spaces (up to 32 ASCII characters).";
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| yuuterm_core::valid_tunnel(s))
        .ok_or(invalid_name)?;
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("conf"))
    {
        return Err("Choose a .conf file".to_string());
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(2561));
    std::fs::File::open(path)
        .and_then(|f| f.take(2561).read_to_end(&mut bytes))
        .map_err(|_| "Cannot read the VPN configuration")?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "VPN configuration must be UTF-8")?;
    Config::parse(text).map_err(|e| e.to_string())?;
    static IMPORT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = crate::lock(&IMPORT)?;
    let names = credentials::vpn_names()?;
    if names.iter().any(|id| {
        id.rsplit_once('.')
            .is_some_and(|(n, _)| n.eq_ignore_ascii_case(name))
    }) {
        return Err("This VPN name already exists. Rename the file before importing.".into());
    }
    let id = format!(
        "{}.{}",
        name,
        StorageIdentity::fresh()?
            .as_local_metadata()
            .replace('-', "")
    );
    credentials::store(
        &Target::for_vpn(&id)?,
        name,
        &Secret::new(std::mem::take(&mut *bytes))?,
    )?;
    Ok(Some(id))
}

#[tauri::command]
pub async fn vpn_remove(window: WebviewWindow, id: String) -> Result<bool, String> {
    if fixture(&window)? {
        return Ok(id == FIXTURE_PROFILE);
    }
    let target = Target::for_vpn(&id)?;
    let name = id.rsplit_once('.').ok_or("Invalid VPN name")?.0;
    let description = format!(
        "Remove {name} and its keys from this PC? Active connections stay open. Saved sessions using it will need a new VPN selection."
    );
    let choice = rfd::AsyncMessageDialog::new()
        .set_parent(&window)
        .set_title("Remove local VPN?")
        .set_description(description)
        .set_buttons(rfd::MessageButtons::OkCancelCustom(
            "Remove".into(),
            "Cancel".into(),
        ))
        .show()
        .await;
    if !matches!(choice,rfd::MessageDialogResult::Custom(ref label) if label=="Remove")
        && choice != rfd::MessageDialogResult::Ok
    {
        return Ok(false);
    }
    tauri::async_runtime::spawn_blocking(move || credentials::forget(&target))
        .await
        .map_err(|e| e.to_string())??;
    Ok(true)
}
