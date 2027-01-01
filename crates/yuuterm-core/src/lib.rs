//! Protocol-independent metadata. Credentials and live transports do not belong here.
pub mod broadcast;
pub mod config;
mod gateway;
pub use gateway::*;
mod connection_import;
pub mod highlight_import;
pub mod instance;
pub mod mobaxterm;
pub mod session_actions;
pub mod session_icon;
pub mod session_transfer;
pub mod sync;
pub mod vnc;
pub mod wol;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Protocol {
    #[default]
    Ssh,
    Telnet,
    Rdp,
    Vnc,
    Serial,
    /// A local Windows shell in a pseudo console; no network.
    Local,
}

impl Protocol {
    /// The remote protocols (Local is a separate, local session type).
    pub const ALL: [Self; 5] = [Self::Ssh, Self::Telnet, Self::Rdp, Self::Vnc, Self::Serial];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ssh => "SSH",
            Self::Telnet => "TELNET",
            Self::Rdp => "RDP",
            Self::Vnc => "VNC",
            Self::Serial => "SERIAL",
            Self::Local => "LOCAL",
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            Self::Ssh => 22,
            Self::Telnet => 23,
            Self::Rdp => 3389,
            Self::Vnc => 5900,
            Self::Serial | Self::Local => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TabStyle {
    pub pinned: bool,
    pub color: Option<TabColor>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabColor {
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
}

/// A bookmark ID must never be reused as a live connection incarnation ID.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: u64,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// Sidebar group (folder); empty for ungrouped sessions.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    /// Optional Ethernet MAC for explicit Wake-on-LAN requests.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mac_address: String,
    /// Quick connect: lives only in memory for this run; never written to the
    /// settings file or exported, and never stores a password.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub temporary: bool,
    pub protocol: Protocol,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub font_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<TabStyle>,
    #[serde(default)]
    pub statistics_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub statistics_hidden: Vec<StatisticsItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statistics_custom: Option<config::StatisticsSettings>,
    #[serde(default)]
    pub logging: LoggingSettings,
    #[serde(default)]
    pub ssh: SshSettings,
    #[serde(default)]
    pub telnet: TelnetSettings,
    #[serde(default)]
    pub serial: SerialSettings,
    #[serde(default)]
    pub local: LocalSettings,
    #[serde(default)]
    pub rdp: RdpSettings,
    #[serde(default)]
    pub vnc: vnc::VncSettings,
    /// Local, non-recycled identity of this bookmark's saved password in the
    /// Windows Credential Manager. Never copied, exported or imported.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub credential_id: String,
    /// SSH gateways (jump hosts) in connection order; empty is direct.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gateways: Vec<Gateway>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<Proxy>,
    /// Require this Windows WireGuard service before opening a network connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wireguard: Option<String>,
}

/// Where remote audio plays. Values match the Microsoft control's
/// AudioRedirectionMode (0 local, 1 on the remote computer, 2 off).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RdpAudio {
    Local,
    Remote,
    #[default]
    Off,
}

/// Where Windows key combinations (Win, Alt+Tab, ...) go while the remote
/// desktop has focus. Values match the control's KeyboardHookMode (1 remote,
/// 0 this computer).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RdpKeyboard {
    #[default]
    Remote,
    Local,
}

/// Windows-key chords share their initial modifier press. Keep them on one
/// desktop for the full press/release sequence.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum RdpShortcut {
    Windows,
    AltTab,
    AltEsc,
    CtrlEsc,
    CtrlShiftEsc,
}

/// Deliberate per-session RDP channels; everything else stays off. The
/// clipboard (text and files, both directions) is on by default at the user's
/// request (18 October 2026), like mstsc.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RdpSettings {
    pub clipboard: bool,
    pub audio: RdpAudio,
    pub keyboard: RdpKeyboard,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub shortcut_overrides: std::collections::BTreeMap<RdpShortcut, RdpKeyboard>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub local_task_view: bool,
    pub tools_port: u16,
    /// How the remote tools (an SSH session to the same host) sign in.
    pub tools_sign_in: RdpToolsSignIn,
    pub tools_key_file: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tools_username: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tools_credential_id: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tools_auto_connect: bool,
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub drives: std::collections::BTreeSet<char>,
    #[serde(skip_serializing_if = "RdpQuality::is_automatic")]
    pub quality: RdpQuality,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RdpQuality {
    #[default]
    Automatic,
    Lan,
    Vpn,
    Slow,
}
impl RdpQuality {
    fn is_automatic(&self) -> bool {
        *self == Self::Automatic
    }
}
impl Default for RdpSettings {
    fn default() -> Self {
        Self {
            clipboard: true,
            audio: RdpAudio::default(),
            keyboard: RdpKeyboard::default(),
            shortcut_overrides: Default::default(),
            local_task_view: false,
            tools_port: 22,
            tools_sign_in: RdpToolsSignIn::default(),
            tools_key_file: String::new(),
            tools_username: String::new(),
            tools_credential_id: String::new(),
            tools_auto_connect: false,
            drives: Default::default(),
            quality: RdpQuality::default(),
        }
    }
}

impl RdpSettings {
    pub fn separate_tools_login(&self) -> bool {
        self.tools_sign_in == RdpToolsSignIn::Password && !self.tools_username.is_empty()
    }

    fn validate(&self) -> Result<(), &'static str> {
        if self.tools_username.len() > 256
            || self.tools_username.chars().any(char::is_control)
            || self.tools_username.trim() != self.tools_username
        {
            return Err(
                "The SSH user name has up to 256 bytes, no control characters or outer spaces.",
            );
        }
        if !self.tools_credential_id.is_empty() && !valid_credential_id(&self.tools_credential_id) {
            return Err("Invalid saved-password identity.");
        }
        if !self.drives.iter().all(char::is_ascii_uppercase) {
            return Err("Shared drives must be drive letters from A to Z.");
        }
        Ok(())
    }

    pub fn remote_shortcuts(&self) -> u32 {
        use RdpShortcut::*;
        [Windows, AltTab, AltEsc, CtrlEsc, CtrlShiftEsc]
            .into_iter()
            .filter(|key| {
                self.shortcut_overrides.get(key).unwrap_or(&self.keyboard) == &RdpKeyboard::Remote
            })
            .fold(0, |mask, key| mask | key.bit())
    }
}

impl RdpShortcut {
    pub fn bit(self) -> u32 {
        1 << (self as u32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatisticsItem {
    Host,
    Cpu,
    Memory,
    Network,
    Uptime,
    Disk,
    Latency,
    Temperature,
    Load,
    Swap,
    DiskIo,
    Interface,
    Processes,
    Os,
    Kernel,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RdpToolsSignIn {
    /// The account's password (saved for the RDP bookmark or prompted).
    #[default]
    Password,
    /// A key held by the Windows OpenSSH agent; no password prompt.
    Agent,
    KeyFile,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoggingSettings {
    pub enabled: bool,
    /// Empty selects the Windows Documents/YuuTerm/session directory.
    pub file: String,
    /// Explicit opt-in; None preserves timestamped defaults and the stop cap.
    #[serde(default)]
    pub rotation: Option<LogRotation>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogRotation {
    pub max_mib: u32,
    /// Includes the active file.
    pub keep_files: u8,
}
impl LoggingSettings {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self
            .rotation
            .is_some_and(|r| !(1..=64).contains(&r.max_mib) || !(2..=10).contains(&r.keep_files))
        {
            return Err("Log rotation requires 1–64 MiB and 2–10 files including the active log.");
        }
        let file = &self.file;
        if file.is_empty() {
            return Ok(());
        }
        if file.len() > 1024
            || file.chars().any(char::is_control)
            || !std::path::Path::new(file).is_absolute()
            || file.starts_with(r"\\?\")
            || file.starts_with(r"\\.\")
            || file.ends_with(['\\', '/'])
            || file
                .chars()
                .enumerate()
                .any(|(i, c)| "<>\"|?*".contains(c) || (c == ':' && i != 1))
        {
            return Err(
                "Log file must be an absolute Windows file path without device names or control characters.",
            );
        }
        for part in file.split(['\\', '/']).filter(|p| !p.is_empty()).skip(1) {
            let base = part.split('.').next().unwrap_or("").to_ascii_uppercase();
            if part.ends_with([' ', '.'])
                || matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                || ["COM", "LPT"].iter().any(|prefix| {
                    base.strip_prefix(prefix).is_some_and(|suffix| {
                        suffix.chars().count() == 1 && "123456789¹²³".contains(suffix)
                    })
                })
            {
                return Err("Choose a regular log filename, not a reserved Windows device name.");
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SerialParity {
    #[default]
    None,
    Odd,
    Even,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SerialFlow {
    #[default]
    None,
    Software,
    Hardware,
}

/// Shell of a local terminal session. Only these fixed system shells run;
/// bookmarks never carry a command line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LocalShell {
    #[default]
    PowerShell,
    WindowsPowerShell,
    Cmd,
    GitBash,
    Wsl,
    Cygwin,
}

impl LocalShell {
    pub const ALL: [Self; 6] = [
        Self::PowerShell,
        Self::WindowsPowerShell,
        Self::Cmd,
        Self::GitBash,
        Self::Wsl,
        Self::Cygwin,
    ];
}

impl LocalShell {
    pub fn label(self) -> &'static str {
        match self {
            Self::PowerShell => "PowerShell 7",
            Self::WindowsPowerShell => "Windows PowerShell",
            Self::Cmd => "Command Prompt",
            Self::GitBash => "Git Bash",
            Self::Wsl => "WSL",
            Self::Cygwin => "Cygwin",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LocalSettings {
    pub shell: LocalShell,
    /// Absolute start directory; empty starts in the user profile folder.
    pub directory: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SerialSettings {
    pub baud_rate: u32,
    pub data_bits: u8,
    pub parity: SerialParity,
    pub stop_bits: u8,
    pub flow_control: SerialFlow,
    pub dtr: bool,
    pub rts: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TelnetSettings {
    /// Browser-local draft; only explicit submission enters the terminal engine.
    pub local_line_editing: bool,
}

impl Default for SerialSettings {
    fn default() -> Self {
        Self {
            baud_rate: 115200,
            data_bits: 8,
            parity: SerialParity::None,
            stop_bits: 1,
            flow_control: SerialFlow::None,
            dtr: false,
            rts: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SshAuth {
    #[default]
    WindowsAgent,
    KeyFile,
    /// Secret is supplied separately at connection time, never in profile metadata.
    Password,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SshSettings {
    /// Explicit opt-in; local X server credentials remain runtime-only.
    pub x11_forward: bool,
    pub auth: SshAuth,
    pub agent_pipe: String,
    pub identity_fingerprint: String,
    pub config_host: String,
    pub config_file: String,
    pub key_file: String,
    #[serde(skip)]
    pub remote_command: Option<&'static str>,
}

impl Default for SshSettings {
    fn default() -> Self {
        Self {
            x11_forward: false,
            auth: SshAuth::WindowsAgent,
            agent_pipe: r"\\.\pipe\openssh-ssh-agent".into(),
            identity_fingerprint: String::new(),
            config_host: String::new(),
            config_file: String::new(),
            key_file: String::new(),
            remote_command: None,
        }
    }
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            icon: String::new(),
            group: String::new(),
            mac_address: String::new(),
            temporary: false,
            protocol: Protocol::Ssh,
            host: String::new(),
            port: 22,
            username: String::new(),
            font_size: None,
            font_family: None,
            font_color: None,
            tab: None,
            statistics_enabled: None,
            statistics_hidden: Vec::new(),
            statistics_custom: None,
            logging: LoggingSettings::default(),
            ssh: SshSettings::default(),
            telnet: TelnetSettings::default(),
            serial: SerialSettings::default(),
            local: LocalSettings::default(),
            rdp: RdpSettings::default(),
            vnc: vnc::VncSettings::default(),
            credential_id: String::new(),
            gateways: Vec::new(),
            proxy: None,
            wireguard: None,
        }
    }
}

pub fn valid_tunnel(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_=+.-".contains(&b))
        && !matches!(name, "." | "..")
}

impl Profile {
    pub(crate) fn clear_saved_logins(&mut self) {
        self.credential_id.clear();
        self.rdp.tools_credential_id.clear();
        gateway::clear_gateway_credentials(self);
    }

    pub(crate) fn clear_local_access(&mut self) {
        self.logging = Default::default();
        self.rdp.drives.clear();
        self.rdp.tools_auto_connect = false;
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        session_icon::validate(&self.icon)?;
        if self.wireguard.as_deref().is_some_and(|name| {
            !valid_tunnel(name) || matches!(self.protocol, Protocol::Local | Protocol::Serial)
        }) {
            return Err("Invalid WireGuard tunnel for this session.");
        }
        if !self.mac_address.is_empty() {
            wol::parse_mac(&self.mac_address)?;
        }
        if !self.credential_id.is_empty() && !valid_credential_id(&self.credential_id) {
            return Err("Invalid saved-password identity.");
        }
        self.logging.validate()?;
        self.rdp.validate()?;
        for value in [
            &self.ssh.agent_pipe,
            &self.ssh.key_file,
            &self.rdp.tools_key_file,
            &self.ssh.identity_fingerprint,
            &self.ssh.config_host,
            &self.ssh.config_file,
        ] {
            if value.len() > 4096 || value.chars().any(char::is_control) {
                return Err("SSH identity settings are too long or contain control characters.");
            }
        }
        if self.protocol == Protocol::Ssh
            && self.ssh.auth == SshAuth::Password
            && self.username.trim().is_empty()
        {
            return Err("SSH password authentication requires an explicit username.");
        }
        if self.ssh.config_host.len() > 253 || self.ssh.config_host.chars().any(char::is_whitespace)
        {
            return Err("OpenSSH identity host must be a single host entry of up to 253 bytes.");
        }
        if self.ssh.auth == SshAuth::WindowsAgent && !self.ssh.agent_pipe.starts_with(r"\\.\pipe\")
        {
            return Err(r"Use a local Windows agent pipe, for example \\.\pipe\openssh-ssh-agent.");
        }
        if self.group.len() > 64
            || self.group.chars().any(char::is_control)
            || self.group.trim() != self.group
        {
            return Err("Group names have up to 64 bytes, no control characters or outer spaces.");
        }
        if self.name.trim().is_empty()
            || self.name.len() > 128
            || self.name.chars().any(char::is_control)
        {
            return Err("Enter a session name (up to 128 bytes, no control characters).");
        }
        if self.protocol == Protocol::Local {
            let dir = &self.local.directory;
            let absolute = dir.len() >= 3
                && dir.as_bytes()[0].is_ascii_alphabetic()
                && dir[1..].starts_with(":\\");
            if dir.len() > 1024
                || dir.chars().any(char::is_control)
                || (!dir.is_empty() && !absolute)
            {
                return Err(r"Start directory must be empty or an absolute path such as C:\Work.");
            }
            if !self.host.is_empty() || self.ssh.x11_forward {
                return Err("A local terminal has no host or forwarding.");
            }
        } else {
            validate_host(&self.host)?;
        }
        if self.protocol == Protocol::Serial {
            let suffix = self
                .host
                .strip_prefix("COM")
                .ok_or("Use a COM device such as COM3.")?;
            if !suffix.bytes().all(|b| b.is_ascii_digit())
                || suffix.starts_with('0')
                || suffix.parse::<u16>().ok().filter(|n| *n > 0).is_none()
            {
                return Err("Use a COM device such as COM3.");
            }
        } else if self.port == 0 && self.protocol != Protocol::Local {
            return Err("Port must be between 1 and 65535.");
        }
        if self.protocol == Protocol::Rdp && self.rdp.tools_port == 0 {
            return Err("Remote tools SSH port must be between 1 and 65535.");
        }
        if !(50..=4_000_000).contains(&self.serial.baud_rate)
            || !(5..=8).contains(&self.serial.data_bits)
            || !(1..=2).contains(&self.serial.stop_bits)
        {
            return Err(
                "Serial settings require 50–4000000 baud, 5–8 data bits and 1 or 2 stop bits.",
            );
        }
        if self.username.len() > 256 || self.username.chars().any(char::is_control) {
            return Err("Username is too long or contains control characters.");
        }
        if self
            .font_size
            .is_some_and(|s| !s.is_finite() || !(8.0..=32.0).contains(&s))
        {
            return Err("Font size must be between 8 and 32.");
        }
        if self
            .font_family
            .as_deref()
            .is_some_and(|f| !config::validate_terminal_font(f))
        {
            return Err("Invalid terminal font family.");
        }
        if self.font_color.as_deref().is_some_and(|c| {
            c.len() != 7
                || !c.starts_with('#')
                || !c.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        }) {
            return Err("Text color must be #RRGGBB.");
        }
        if let Some(settings) = &self.statistics_custom {
            settings.validate()?;
        }
        if self.statistics_hidden.len() > 16 {
            return Err("Too many hidden statistics.");
        }
        validate_gateways(self)
    }

    pub fn effective_font_size(&self, global: f32) -> f32 {
        self.font_size.unwrap_or(global)
    }
}

pub(crate) fn validate_host(host: &str) -> Result<(), &'static str> {
    if host.is_empty()
        || host.len() > 253
        || host.starts_with('-')
        || host.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("Enter a host, IP address or COM device without spaces or options.");
    }
    Ok(())
}

/// User name and identity fields of an SSH endpoint other than the target.
pub(crate) fn validate_ssh_identity(
    username: &str,
    auth: SshAuth,
    agent_pipe: &str,
    others: &[&str],
) -> Result<(), &'static str> {
    if username.len() > 256 || username.chars().any(char::is_control) {
        return Err("Username is too long or contains control characters.");
    }
    if std::iter::once(agent_pipe)
        .chain(others.iter().copied())
        .any(|v| v.len() > 4096 || v.chars().any(char::is_control))
    {
        return Err("SSH identity settings are too long or contain control characters.");
    }
    if auth == SshAuth::Password && username.trim().is_empty() {
        return Err("SSH password authentication requires an explicit username.");
    }
    if auth == SshAuth::WindowsAgent && !agent_pipe.starts_with(r"\\.\pipe\") {
        return Err(r"Use a local Windows agent pipe, for example \\.\pipe\openssh-ssh-agent.");
    }
    Ok(())
}

/// Lowercase UUID, not all zeros.
pub fn valid_credential_id(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                c == b'-'
            } else {
                c.is_ascii_digit() || (b'a'..=b'f').contains(&c)
            }
        })
        && value.bytes().any(|b| b != b'-' && b != b'0')
}

/// Deny by default. Call `remove` on disconnect, before allocating a new live ID.
#[derive(Default, Debug)]
pub struct BroadcastTargets(std::collections::BTreeSet<u64>);

impl BroadcastTargets {
    pub fn select(&mut self, live_id: u64) {
        self.0.insert(live_id);
    }
    pub fn remove(&mut self, live_id: u64) {
        self.0.remove(&live_id);
    }
    pub fn stop(&mut self) {
        self.0.clear();
    }
    pub fn recipients(&self, connected_terminal_ids: &[u64]) -> Vec<u64> {
        self.0
            .iter()
            .copied()
            .filter(|id| connected_terminal_ids.contains(id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rdp_shortcuts_inherit_legacy_defaults_and_round_trip_exceptions() {
        let mut settings: RdpSettings = serde_json::from_str(r#"{"keyboard":"Local"}"#).unwrap();
        assert_eq!(settings.remote_shortcuts(), 0);
        assert!(!settings.local_task_view);
        settings
            .shortcut_overrides
            .insert(RdpShortcut::Windows, RdpKeyboard::Remote);
        settings.local_task_view = true;
        let encoded = serde_json::to_string(&settings).unwrap();
        let restored: RdpSettings = serde_json::from_str(&encoded).unwrap();
        assert_eq!(restored.remote_shortcuts(), RdpShortcut::Windows.bit());
        assert!(restored.local_task_view);
        assert!(
            serde_json::from_str::<RdpSettings>(r#"{"shortcut_overrides":{"Unknown":"Remote"}}"#)
                .is_err()
        );
    }

    #[test]
    fn rdp_tools_port_is_independent_of_the_desktop_port() {
        let mut profile = Profile {
            name: "Desktop".into(),
            host: "desktop.invalid".into(),
            protocol: Protocol::Rdp,
            username: "test".into(),
            port: 3389,
            ..Default::default()
        };
        profile.rdp.tools_port = 2222;
        profile.validate().unwrap();
        let saved = serde_json::to_string(&profile).unwrap();
        let restored: Profile = serde_json::from_str(&saved).unwrap();
        assert_eq!((restored.port, restored.rdp.tools_port), (3389, 2222));
        profile.rdp.tools_port = 0;
        assert!(profile.validate().is_err());
    }

    #[test]
    fn rdp_extras_stay_off_and_unwritten_until_chosen() {
        let old: RdpSettings = serde_json::from_str("{}").unwrap();
        assert!(old.tools_username.is_empty() && !old.tools_auto_connect);
        assert!(old.drives.is_empty() && old.quality == RdpQuality::Automatic);
        let written = serde_json::to_string(&old).unwrap();
        for field in [
            "tools_username",
            "tools_credential_id",
            "tools_auto_connect",
            "drives",
            "quality",
        ] {
            assert!(!written.contains(field), "{field}");
        }
        let chosen: RdpSettings = serde_json::from_str(
            r#"{"tools_username":"admin","tools_auto_connect":true,"drives":["D","C"],"quality":"Slow"}"#,
        )
        .unwrap();
        assert!(chosen.separate_tools_login());
        let again: RdpSettings =
            serde_json::from_str(&serde_json::to_string(&chosen).unwrap()).unwrap();
        assert_eq!(again.drives.iter().collect::<String>(), "CD");
        assert_eq!(again.quality, RdpQuality::Slow);
        assert!(again.validate().is_ok());
        let key = RdpSettings {
            tools_sign_in: RdpToolsSignIn::Agent,
            ..chosen.clone()
        };
        assert!(!key.separate_tools_login());
        for bad in [
            r#"{"tools_username":" admin"}"#,
            r#"{"tools_username":"a\nb"}"#,
            r#"{"tools_credential_id":"nope"}"#,
            r#"{"drives":["c"]}"#,
            r#"{"drives":["*"]}"#,
        ] {
            let settings: RdpSettings = serde_json::from_str(bad).unwrap();
            assert!(settings.validate().is_err(), "{bad}");
        }
        assert!(serde_json::from_str::<RdpSettings>(r#"{"drives":["C:"]}"#).is_err());
    }

    #[test]
    fn rdp_tools_sign_in_defaults_to_password_for_older_bookmarks() {
        let old: RdpSettings = serde_json::from_str(r#"{"clipboard":false}"#).unwrap();
        assert_eq!(old.tools_sign_in, RdpToolsSignIn::Password);
        assert_eq!(old.tools_port, 22);
        assert!(!old.clipboard);
        let agent: RdpSettings = serde_json::from_str(r#"{"tools_sign_in":"Agent"}"#).unwrap();
        assert_eq!(agent.tools_sign_in, RdpToolsSignIn::Agent);
        let key: RdpSettings =
            serde_json::from_str(r#"{"tools_sign_in":"KeyFile","tools_key_file":"C:/k"}"#).unwrap();
        assert_eq!(key.tools_sign_in, RdpToolsSignIn::KeyFile);
        assert_eq!(key.tools_key_file, "C:/k");
        assert!(serde_json::from_str::<RdpSettings>(r#"{"tools_sign_in":"Key"}"#).is_err());
    }

    #[test]
    fn terminal_overrides_and_hidden_statistics_are_validated() {
        let mut p = profile();
        p.font_family = Some("Consolas".into());
        p.font_color = Some("#a6e3a1".into());
        p.statistics_hidden = vec![StatisticsItem::Cpu, StatisticsItem::Network];
        p.validate().unwrap();
        let json = serde_json::to_string(&p).unwrap();
        let back: Profile = serde_json::from_str(&json).unwrap();
        assert_eq!(back.statistics_hidden, p.statistics_hidden);
        assert_eq!(back.font_color.as_deref(), Some("#a6e3a1"));
        p.font_color = Some("red".into());
        assert!(p.validate().is_err());
        p.font_color = None;
        p.font_family = Some("x; url(a)".into());
        assert!(p.validate().is_err());
        let old = profile();
        let json = serde_json::to_string(&old).unwrap();
        assert!(!json.contains("font_family") && !json.contains("statistics_hidden"));
    }

    fn profile() -> Profile {
        Profile {
            name: "Server".into(),
            host: "server.example".into(),
            ..Default::default()
        }
    }

    #[test]
    fn group_names_are_bounded_and_trimmed() {
        let mut p = Profile {
            name: "Grouped".into(),
            host: "host.test".into(),
            ..Default::default()
        };
        for good in ["", "Development", "Kunden / Wien"] {
            p.group = good.into();
            assert!(p.validate().is_ok(), "{good:?}");
        }
        for bad in [" padded", "tab	name", &"g".repeat(65)] {
            p.group = bad.into();
            assert!(p.validate().is_err(), "{bad:?}");
        }
        let old: Profile = serde_json::from_str(
            r#"{"id":1,"name":"Old","protocol":"Ssh","host":"h","port":22,"username":"","font_size":null}"#,
        )
        .unwrap();
        assert_eq!(old.group, "", "settings without groups still load");
    }
    #[test]
    fn validate_metadata_and_overrides() {
        let mut p = profile();
        assert!(p.validate().is_ok());
        assert_eq!(p.effective_font_size(14.0), 14.0);
        p.font_size = Some(16.0);
        assert_eq!(p.effective_font_size(14.0), 16.0);
        for host in ["-oProxyCommand=cmd", "host\ncommand", "", "host name"] {
            p.host = host.into();
            assert!(p.validate().is_err());
        }
    }

    #[test]
    fn ports_serial_and_nonfinite_font_are_checked() {
        let mut p = profile();
        p.port = 0;
        assert!(p.validate().is_err());
        p.protocol = Protocol::Serial;
        p.host = "COM3".into();
        assert!(p.validate().is_ok());
        p.host = "COM0".into();
        assert!(p.validate().is_err());
        for bad in ["COM+3", "COM03", "COM65536", "COM", r"\\.\COM3"] {
            p.host = bad.into();
            assert!(p.validate().is_err());
        }
        p.host = "COM3".into();
        p.font_size = Some(f32::NAN);
        assert!(p.validate().is_err());
    }

    #[test]
    fn metadata_roundtrip_rejects_secret_fields() {
        let p = profile();
        let mut json = serde_json::to_value(&p).unwrap();
        json.as_object_mut().unwrap().remove("ssh");
        let old: Profile = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(old.ssh.auth, SshAuth::WindowsAgent);
        assert!(!old.ssh.x11_forward);
        assert!(serde_json::from_value::<Profile>(json.clone()).is_ok());
        json["password"] = "must not be saved here".into();
        assert!(serde_json::from_value::<Profile>(json).is_err());
    }

    #[test]
    fn serial_defaults_preserve_old_profiles_and_reject_invalid_parameters() {
        let mut json = serde_json::to_value(profile()).unwrap();
        json.as_object_mut().unwrap().remove("serial");
        let mut old: Profile = serde_json::from_value(json).unwrap();
        assert_eq!(old.serial.baud_rate, 115200);
        assert!(!old.serial.dtr && !old.serial.rts);
        old.serial.baud_rate = 0;
        assert!(old.validate().is_err());
        old.serial.baud_rate = 9600;
        old.serial.data_bits = 9;
        assert!(old.validate().is_err());
        old.serial.data_bits = 7;
        old.serial.stop_bits = 3;
        assert!(old.validate().is_err());
        old.serial.stop_bits = 2;
        assert!(old.validate().is_ok());
    }

    #[test]
    fn broadcast_never_enrolls_new_or_reconnected_sessions() {
        let mut b = BroadcastTargets::default();
        assert!(b.recipients(&[1, 2]).is_empty());
        b.select(1);
        assert_eq!(b.recipients(&[1, 2, 3]), vec![1]);
        b.remove(1);
        assert!(b.recipients(&[2, 3, 4]).is_empty());
        b.select(2);
        assert!(b.recipients(&[3]).is_empty());
        b.stop();
        assert!(b.recipients(&[2]).is_empty());
    }
}
