//! Windows owns tunnel configuration and private keys. Only address WireGuard's tunnel services.
use std::ptr::null;
use windows_sys::Win32::System::Services::*;

#[tauri::command]
pub async fn wireguard_names(window: tauri::WebviewWindow) -> Result<Vec<String>, String> {
    crate::main_only(&window)?;
    tauri::async_runtime::spawn_blocking(|| {
        let services = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
            .open_subkey(r"SYSTEM\CurrentControlSet\Services")
            .map_err(|e| e.to_string())?;
        Ok(services
            .enum_keys()
            .filter_map(Result::ok)
            .filter_map(|s| {
                s.strip_prefix("WireGuardTunnel$")
                    .filter(|n| yuuterm_core::valid_tunnel(n))
                    .map(str::to_owned)
            })
            .take(256)
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

struct Handle(SC_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_named_wireguard_service_is_accepted() {
        for bad in [
            "",
            "..",
            "x\0other",
            "a/b",
            "host name",
            "bad$service",
            "a\\b",
        ] {
            assert!(!yuuterm_core::valid_tunnel(bad));
        }
        assert!(yuuterm_core::valid_tunnel("Lab-us_1"));
    }

    #[test]
    fn a_missing_required_tunnel_blocks_connection() {
        let mut profile = yuuterm_core::Profile::default();
        assert!(require(&profile).is_ok());
        profile.wireguard = Some(format!("yt-missing-{}", std::process::id()));
        assert!(require(&profile).is_err());
        profile.protocol = yuuterm_core::Protocol::Local;
        assert!(profile.validate().is_err());
    }
}

fn error(name: &str) -> String {
    let err = std::io::Error::last_os_error();
    match err.raw_os_error() {
        Some(1060) => format!("WireGuard tunnel {name} is not installed as a Windows service."),
        Some(5) => {
            format!("Windows denied access to tunnel {name}. Check its service permissions.")
        }
        _ => format!("WireGuard {name}: {err}"),
    }
}

fn service(name: &str, rights: u32) -> Result<Handle, String> {
    if !yuuterm_core::valid_tunnel(name) {
        return Err("Invalid WireGuard tunnel name".into());
    }
    let service: Vec<u16> = format!("WireGuardTunnel${name}\0").encode_utf16().collect();
    unsafe {
        let manager = Handle(OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT));
        if manager.0.is_null() {
            return Err(error(name));
        }
        let handle = OpenServiceW(manager.0, service.as_ptr(), rights);
        if handle.is_null() {
            return Err(error(name));
        }
        Ok(Handle(handle))
    }
}

fn status(name: &str) -> Result<u32, String> {
    let handle = service(name, SERVICE_QUERY_STATUS)?;
    let mut state = SERVICE_STATUS::default();
    if unsafe { QueryServiceStatus(handle.0, &mut state) } == 0 {
        return Err(error(name));
    }
    Ok(state.dwCurrentState)
}

pub fn require(profile: &yuuterm_core::Profile) -> Result<(), String> {
    if let Some(name) = &profile.wireguard
        && status(name)? != SERVICE_RUNNING
    {
        return Err(format!(
            "Start the WireGuard tunnel {name} before connecting."
        ));
    }
    Ok(())
}

#[tauri::command]
pub async fn wireguard_tunnel(
    window: tauri::WebviewWindow,
    name: String,
    action: String,
) -> Result<bool, String> {
    crate::main_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = status(&name)?;
        let start = match action.as_str() {
            "check" => return Ok(state == SERVICE_RUNNING),
            "start" => true,
            "stop" => false,
            _ => return Err("Unknown WireGuard action".into()),
        };
        let goal = if start {
            SERVICE_RUNNING
        } else {
            SERVICE_STOPPED
        };
        if state == goal {
            return Ok(start);
        }
        if start && state == SERVICE_STOPPED {
            let h = service(&name, SERVICE_START)?;
            if unsafe { StartServiceW(h.0, 0, null()) } == 0
                && std::io::Error::last_os_error().raw_os_error() != Some(1056)
            {
                return Err(error(&name));
            }
        } else if !start && state == SERVICE_RUNNING {
            let h = service(&name, SERVICE_STOP)?;
            let mut info = SERVICE_STATUS::default();
            if unsafe { ControlService(h.0, SERVICE_CONTROL_STOP, &mut info) } == 0 {
                return Err(error(&name));
            }
        }
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            if status(&name)? == goal {
                return Ok(start);
            }
        }
        Err(format!(
            "WireGuard tunnel {name} did not reach the requested state."
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}
