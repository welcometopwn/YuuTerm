use super::{Config, credentials, gateway_capture, lock, ssh_gateways};
use std::sync::Mutex;
use yuuterm_core::{Profile, config::Preferences};

/// Capture builds only: the RDP fixture bookmark, kept to remove its saved
/// password when the window closes.
pub(super) static RDP_FIXTURE: Mutex<Vec<Profile>> = Mutex::new(Vec::new());

pub(super) fn rdp_fixture() -> Result<Config, Box<dyn std::error::Error>> {
    let var = |name: &str| std::env::var(name).map_err(|_| format!("{name} missing"));
    if std::env::var_os("LOCALAPPDATA")
        .is_none_or(|v| !v.to_string_lossy().contains("rdp-production-"))
    {
        return Err("The RDP fixture requires the isolated test profile folder".into());
    }
    let mut profile = Profile {
        id: 1,
        name: "RDP fixture".into(),
        protocol: yuuterm_core::Protocol::Rdp,
        host: var("YUUTERM_RDP_FIXTURE_HOST")?,
        port: var("YUUTERM_RDP_FIXTURE_PORT")?.parse()?,
        username: var("YUUTERM_RDP_FIXTURE_USER")?,
        ..Default::default()
    };
    profile.gateways = gateway_capture::hops();
    if let Ok(audio) = std::env::var("YUUTERM_RDP_FIXTURE_AUDIO") {
        profile.rdp.audio = match audio.as_str() {
            "Local" => yuuterm_core::RdpAudio::Local,
            "Remote" => yuuterm_core::RdpAudio::Remote,
            _ => yuuterm_core::RdpAudio::Off,
        };
    }
    match std::env::var("YUUTERM_RDP_FIXTURE_TOOLS").as_deref() {
        Ok("Agent") => profile.rdp.tools_sign_in = yuuterm_core::RdpToolsSignIn::Agent,
        Ok("KeyFile") => {
            profile.rdp.tools_sign_in = yuuterm_core::RdpToolsSignIn::KeyFile;
            profile.rdp.tools_key_file = var("YUUTERM_RDP_FIXTURE_TOOLS_KEY")?;
        }
        _ => {}
    }
    let extras = std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() == Ok("rdp-extras");
    if extras {
        profile.rdp.tools_username = var("YUUTERM_RDP_FIXTURE_TOOLS_USER")?;
        profile.rdp.tools_auto_connect = true;
        profile.rdp.drives = var("YUUTERM_RDP_FIXTURE_DRIVES")?.chars().collect();
        profile.rdp.quality = match var("YUUTERM_RDP_FIXTURE_QUALITY")?.as_str() {
            "Lan" => yuuterm_core::RdpQuality::Lan,
            "Vpn" => yuuterm_core::RdpQuality::Vpn,
            "Slow" => yuuterm_core::RdpQuality::Slow,
            _ => yuuterm_core::RdpQuality::Automatic,
        };
    }
    let two = std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() == Ok("ssh-two");
    if two || std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() == Ok("ssh-password") {
        profile.name = "SSH password fixture".into();
        profile.protocol = yuuterm_core::Protocol::Ssh;
        profile.port = 22;
        profile.ssh.auth = yuuterm_core::SshAuth::Password;
    }
    profile.validate()?;
    if std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() == Ok("gateway-rdp") {
        return Ok(Config {
            prefs: Preferences {
                profiles: vec![profile],
                ..Preferences::fresh()
            },
            can_save: false,
            notice: "RDP gateway qualification · Capture only".into(),
            fixture: true,
        });
    }
    let mut password = zeroize::Zeroizing::new(var("YUUTERM_RDP_FIXTURE_PASSWORD")?);
    if std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() == Ok("rdp-refused") {
        password.push_str("-wrong");
    }
    let identity = credentials::StorageIdentity::fresh()?;
    let target = credentials::Target::for_profile(&profile, &identity)?;
    credentials::store(
        &target,
        &profile.username,
        &credentials::Secret::new(password.as_bytes().to_vec())?,
    )?;
    profile.credential_id = identity.as_local_metadata().to_owned();
    if extras && let Ok(secret) = var("YUUTERM_RDP_FIXTURE_TOOLS_PASSWORD") {
        let secret = zeroize::Zeroizing::new(secret);
        let identity = credentials::StorageIdentity::fresh()?;
        profile.rdp.tools_credential_id = identity.as_local_metadata().to_owned();
        let owner = ssh_gateways::tools_credential_owner(&profile)
            .ok_or("The remote-tools fixture needs its own account")?;
        credentials::store(
            &credentials::Target::for_profile(&owner, &identity)?,
            &owner.username,
            &credentials::Secret::new(secret.as_bytes().to_vec())?,
        )?;
    }
    let mut profiles = vec![profile.clone()];
    if std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() == Ok("rdp-splits") {
        let mut ssh = Profile {
            id: 2,
            name: "SSH split fixture".into(),
            protocol: yuuterm_core::Protocol::Ssh,
            host: profile.host.clone(),
            username: profile.username.clone(),
            port: 22,
            ..Default::default()
        };
        ssh.ssh.auth = yuuterm_core::SshAuth::KeyFile;
        ssh.ssh.key_file = var("YUUTERM_RDP_FIXTURE_TOOLS_KEY")?;
        ssh.validate()?;
        profiles.push(ssh);
    }
    if two {
        let mut second = profile.clone();
        second.id = 2;
        second.name = "SSH password fixture 2".into();
        let target = credentials::Target::for_profile(&second, &identity)?;
        credentials::store(
            &target,
            &second.username,
            &credentials::Secret::new(password.as_bytes().to_vec())?,
        )?;
        profiles.push(second);
    }
    *lock(&RDP_FIXTURE)? = profiles.clone();
    Ok(Config {
        prefs: Preferences {
            profiles,
            ..Preferences::fresh()
        },
        can_save: false,
        notice: "RDP test target fixture · Capture only".into(),
        fixture: true,
    })
}

pub(super) fn local_fixture() -> Result<Config, Box<dyn std::error::Error>> {
    if std::env::var_os("LOCALAPPDATA")
        .is_none_or(|v| !v.to_string_lossy().contains("local-terminal-"))
    {
        return Err("The local terminal fixture requires an isolated profile folder".into());
    }
    let profile = Profile {
        id: 1,
        name: "Local terminal".into(),
        protocol: yuuterm_core::Protocol::Local,
        port: 0,
        local: yuuterm_core::LocalSettings {
            shell: if std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() == Ok("local-readme") {
                yuuterm_core::LocalShell::Cmd
            } else {
                yuuterm_core::LocalShell::WindowsPowerShell
            },
            directory: r"C:\Windows".into(),
        },
        ..Default::default()
    };
    profile.validate()?;
    let readme = std::env::var("YUUTERM_CAPTURE_SCOPE").as_deref() == Ok("local-readme");
    let profiles = if readme {
        let directory = std::env::current_dir()?.to_string_lossy().into_owned();
        ["Project", "Release checks"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| Profile {
                id: index as u64 + 1,
                name: name.into(),
                group: "Local workspace".into(),
                local: yuuterm_core::LocalSettings {
                    shell: yuuterm_core::LocalShell::Cmd,
                    directory: directory.clone(),
                },
                ..profile.clone()
            })
            .collect()
    } else {
        vec![profile]
    };
    Ok(Config {
        prefs: Preferences {
            profiles,
            theme: if readme {
                "catppuccin-mocha".into()
            } else {
                String::new()
            },
            ..Preferences::fresh()
        },
        can_save: false,
        notice: "Local terminal fixture · Capture only".into(),
        fixture: true,
    })
}
