use crate::Profile;
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 1024 * 1024;
fn default_true() -> bool {
    true
}
fn default_scrollback() -> u32 {
    500
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    pub version: u32,
    pub profiles: Vec<Profile>,
    pub mocha: bool,
    /// Theme id; empty means the legacy `mocha` choice decides.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub theme: String,
    pub font_size: f32,
    #[serde(default = "default_terminal_font")]
    pub font_family: String,
    #[serde(default = "default_scrollback")]
    pub scrollback_lines: u32,
    // Written only when changed, so settings left at the defaults stay readable
    // by older versions, which reject unknown fields.
    #[serde(default, skip_serializing_if = "is_default")]
    pub cursor_style: CursorStyle,
    /// The cursor blinks unless this is set.
    #[serde(default, skip_serializing_if = "is_default")]
    pub steady_cursor: bool,
    #[serde(default)]
    pub highlighting: Highlighting,
    #[serde(default)]
    pub statistics: StatisticsSettings,
    #[serde(default)]
    pub local_shell: crate::LocalShell,
    #[serde(default = "default_true")]
    pub update_check: bool,
    /// SSH tools layout; empty keeps the built-in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ssh_commands: Vec<CommandCategory>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rdp_commands: Vec<CommandCategory>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub behavior: Behavior,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabFlash {
    System,
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileEditor {
    #[default]
    VsCode,
    VsCodium,
    Cursor,
    NotepadPlusPlus,
    SublimeText,
    Notepad,
    Ask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Behavior {
    pub tab_flash: TabFlash,
    pub notify_bell: bool,
    pub notify_input: bool,
    pub notify_done: bool,
    pub notify_taskbar: bool,
    pub files_on_connect: bool,
    pub sftp_on_demand: bool,
    pub confirm_close_connected: bool,
    pub copy_on_select: bool,
    pub right_click_paste: bool,
    pub paste_confirm: bool,
    pub command_notice_secs: u16,
    pub keepalive_secs: u16,
    pub auto_reconnect: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub file_editor: FileEditor,
    #[serde(skip_serializing_if = "is_default")]
    pub refresh_open_files: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub ai_access: bool,
    #[serde(skip_serializing_if = "is_default_success")]
    pub success_secs: Option<u16>,
    #[serde(skip_serializing_if = "is_default_info")]
    pub info_secs: Option<u16>,
    #[serde(skip_serializing_if = "is_default_error")]
    pub error_secs: Option<u16>,
}

const SUCCESS_SECS: Option<u16> = Some(5);
const INFO_SECS: Option<u16> = Some(10);
const ERROR_SECS: Option<u16> = Some(30);
fn is_default_success(value: &Option<u16>) -> bool {
    *value == SUCCESS_SECS
}
fn is_default_info(value: &Option<u16>) -> bool {
    *value == INFO_SECS
}
fn is_default_error(value: &Option<u16>) -> bool {
    *value == ERROR_SECS
}

impl Default for Behavior {
    fn default() -> Self {
        Self {
            tab_flash: TabFlash::System,
            notify_bell: true,
            notify_input: true,
            notify_done: true,
            notify_taskbar: true,
            files_on_connect: true,
            sftp_on_demand: false,
            confirm_close_connected: false,
            copy_on_select: false,
            right_click_paste: false,
            paste_confirm: true,
            command_notice_secs: 30,
            keepalive_secs: 30,
            auto_reconnect: false,
            file_editor: FileEditor::VsCode,
            refresh_open_files: false,
            ai_access: false,
            success_secs: SUCCESS_SECS,
            info_secs: INFO_SECS,
            error_secs: ERROR_SECS,
        }
    }
}

impl Behavior {
    pub fn validate(&self) -> Result<(), String> {
        if self.command_notice_secs > 3600 {
            return Err("Command notification delay must be 0–3600 seconds.".into());
        }
        if self.keepalive_secs != 0 && !(5..=3600).contains(&self.keepalive_secs) {
            return Err("SSH keepalive must be off or 5–3600 seconds.".into());
        }
        if [self.success_secs, self.info_secs, self.error_secs]
            .iter()
            .any(|secs| secs.is_some_and(|secs| secs > 3600))
        {
            return Err("Messages can stay visible for at most 3600 seconds.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CursorStyle {
    #[default]
    Block,
    Underline,
    Bar,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandCategory {
    pub name: String,
    #[serde(default)]
    pub hidden: bool,
    pub items: Vec<CommandItem>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum CommandItem {
    Builtin {
        id: String,
    },
    Custom {
        label: String,
        command: String,
        mode: CommandMode,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandMode {
    Run,
    Confirm,
    /// Typed without Enter so the user can finish the line.
    Insert,
}

/// Command text is typed into a terminal followed by Enter, so a control
/// character (newline, escape) could run more than the confirmed line.
pub fn validate_ssh_commands(categories: &[CommandCategory]) -> Result<(), String> {
    let text = |s: &str, max: usize| {
        !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
    };
    if categories.len() > 64 {
        return Err("At most 64 command categories.".into());
    }
    let mut names = std::collections::HashSet::new();
    let mut builtins = std::collections::HashSet::new();
    let mut custom = 0;
    for category in categories {
        if !text(&category.name, 48) || !names.insert(category.name.trim().to_lowercase()) {
            return Err("Command categories need unique names of 1–48 bytes.".into());
        }
        if category.items.len() > 200 {
            return Err("At most 200 commands per category.".into());
        }
        for item in &category.items {
            match item {
                CommandItem::Builtin { id } => {
                    if id.is_empty()
                        || id.len() > 48
                        || !id
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                        || !builtins.insert(id.as_str())
                    {
                        return Err("Invalid built-in command reference.".into());
                    }
                }
                CommandItem::Custom { label, command, .. } => {
                    custom += 1;
                    if !text(label, 64) || !text(command, 4096) {
                        return Err("Commands need a name (1–64 bytes) and a single-line command (1–4096 bytes) without control characters.".into());
                    }
                }
            }
        }
    }
    if custom > 500 {
        return Err("At most 500 custom commands.".into());
    }
    Ok(())
}

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize)]
pub enum NetworkUnit {
    #[default]
    Megabytes,
    Kilobytes,
    Megabits,
    Auto,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum MemoryDisplay {
    Pair,
    Percent,
    Both,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum DiskDisplay {
    UsedPercent,
    FreePercent,
    UsedSize,
    FreeSize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StatisticsSettings {
    pub enabled: bool,
    pub network_unit: NetworkUnit,
    pub metrics: Vec<crate::StatisticsItem>,
    pub interval: u8,
    pub compact: bool,
    pub memory: MemoryDisplay,
    pub disk: DiskDisplay,
    pub warnings: [Option<u8>; 3],
}

impl StatisticsSettings {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !matches!(self.interval, 1 | 3 | 5 | 10 | 30)
            || self.metrics.is_empty()
            || self.metrics.len() > 15
            || self
                .metrics
                .iter()
                .enumerate()
                .any(|(i, m)| self.metrics[..i].contains(m))
            || self
                .warnings
                .iter()
                .flatten()
                .any(|n| !(1..=100).contains(n))
        {
            return Err("Invalid host statistics settings");
        }
        Ok(())
    }
}

#[test]
fn statistics_defaults_and_limits() {
    let mut old: StatisticsSettings =
        serde_json::from_str(r#"{"enabled":false,"network_unit":"Kilobytes"}"#).unwrap();
    assert!(!old.enabled);
    assert_eq!(old.metrics.len(), 7);
    old.validate().unwrap();
    old.metrics.push(crate::StatisticsItem::Cpu);
    assert!(old.validate().is_err());
    old.metrics.pop();
    old.interval = 0;
    assert!(old.validate().is_err());
    old.interval = 30;
    old.warnings = [None, Some(101), Some(50)];
    assert!(old.validate().is_err());
}

impl Default for StatisticsSettings {
    fn default() -> Self {
        use crate::StatisticsItem::*;
        Self {
            enabled: true,
            network_unit: NetworkUnit::Megabytes,
            metrics: vec![Host, Cpu, Memory, Network, Uptime, Disk, Latency],
            interval: 1,
            compact: false,
            memory: MemoryDisplay::Pair,
            disk: DiskDisplay::UsedPercent,
            warnings: [Some(90), Some(90), Some(90)],
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HighlightRule {
    pub keywords: String,
    pub color: String,
    #[serde(default)]
    pub regex: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Highlighting {
    pub enabled: bool,
    pub ipv4: bool,
    #[serde(default = "default_ipv6")]
    pub ipv6: bool,
    pub ipv4_color: String,
    #[serde(default = "default_ip_color")]
    pub ipv6_color: String,
    pub rules: Vec<HighlightRule>,
}
fn default_terminal_font() -> String {
    "YuuTerm JetBrains Mono".into()
}
fn default_ipv6() -> bool {
    true
}
fn default_ip_color() -> String {
    "#89b4fa".into()
}
pub fn validate_terminal_font(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-".contains(c))
}
pub fn validate_theme(id: &str) -> bool {
    id.len() <= 32
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
impl Default for Highlighting {
    fn default() -> Self {
        Self {
            enabled: false,
            ipv4: true,
            ipv6: true,
            ipv4_color: "#89b4fa".into(),
            ipv6_color: default_ip_color(),
            rules: [
                ("error, failed, failure, fatal, denied", "#f38ba8"),
                ("warning, warn, deprecated", "#f9e2af"),
                ("success, successful, passed, ready", "#a6e3a1"),
            ]
            .into_iter()
            .map(|(keywords, color)| HighlightRule {
                keywords: keywords.into(),
                color: color.into(),
                regex: false,
            })
            .collect(),
        }
    }
}
impl Highlighting {
    pub fn validate(&self) -> Result<(), String> {
        let color = |s: &str| {
            s.len() == 7
                && s.starts_with('#')
                && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        };
        if self.rules.len() > 12 || !color(&self.ipv4_color) || !color(&self.ipv6_color) {
            return Err("Highlighting needs at most 12 rules and #RRGGBB colors.".into());
        }
        for rule in &self.rules {
            if rule.keywords.len() > 1100 || !color(&rule.color) {
                return Err("Invalid highlighting rule or color.".into());
            }
            if rule.regex {
                if rule.keywords.is_empty()
                    || rule.keywords.len() > 128
                    || rule.keywords.chars().any(char::is_control)
                {
                    return Err(
                        "Regex patterns need 1–128 bytes without control characters.".into(),
                    );
                }
                regex::RegexBuilder::new(&rule.keywords)
                    .case_insensitive(true)
                    .size_limit(64 * 1024)
                    .dfa_size_limit(256 * 1024)
                    .build()
                    .map_err(|_| "Invalid or overly complex regular expression".to_string())?;
                continue;
            }
            let words: Vec<_> = rule
                .keywords
                .split(|c: char| c == ',' || c.is_ascii_whitespace())
                .filter(|s| !s.is_empty())
                .collect();
            if words.is_empty()
                || words.len() > 32
                || words.iter().any(|word| {
                    word.len() > 32
                        || !word
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                })
            {
                return Err("Each rule needs 1–32 literal ASCII words (letters, digits, _ or -), up to 32 characters each.".into());
            }
        }
        Ok(())
    }
}

impl Preferences {
    /// Change group metadata in one candidate; bookmarks and credential identities
    /// stay intact. None removes the group by making its saved sessions ungrouped.
    pub fn with_group_change(&self, group: &str, new_name: Option<&str>) -> Result<Self, String> {
        if group.is_empty()
            || !self
                .profiles
                .iter()
                .any(|p| !p.temporary && p.group == group)
        {
            return Err("Group no longer exists".into());
        }
        let target = match new_name {
            Some(name) => {
                let name = name.trim();
                if name.is_empty() || name.len() > 64 || name.chars().any(char::is_control) {
                    return Err(
                        "Group name must contain 1–64 UTF-8 bytes and no control characters".into(),
                    );
                }
                if name != group
                    && self
                        .profiles
                        .iter()
                        .any(|p| !p.temporary && p.group == name)
                {
                    return Err("A group with that name already exists".into());
                }
                name
            }
            None => "",
        };
        let mut candidate = self.clone();
        for profile in &mut candidate.profiles {
            if !profile.temporary && profile.group == group {
                profile.group = target.into();
            }
        }
        candidate.validate()?;
        Ok(candidate)
    }

    pub fn with_duplicate(&self, source_id: u64) -> Result<Self, String> {
        self.validate()?;
        if self.profiles.len() >= 1000 {
            return Err("Session limit reached.".into());
        }
        let mut copy = self
            .profiles
            .iter()
            .find(|p| p.id == source_id)
            .ok_or("Session no longer exists")?
            .clone();
        let source_position = self
            .profiles
            .iter()
            .position(|p| p.id == source_id)
            .ok_or("Session no longer exists")?;
        // A copy never inherits the source's saved password.
        copy.clear_saved_logins();
        copy.id = self
            .profiles
            .iter()
            .map(|p| p.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("Session ID limit reached")?;
        for n in 1..=1001 {
            let suffix = if n == 1 {
                " (copy)".to_string()
            } else {
                format!(" (copy {n})")
            };
            let mut end = copy.name.len().min(128 - suffix.len());
            while !copy.name.is_char_boundary(end) {
                end -= 1;
            }
            let name = format!("{}{}", &copy.name[..end], suffix);
            if !self.profiles.iter().any(|p| p.name == name) {
                copy.name = name;
                let mut candidate = self.clone();
                candidate.profiles.insert(source_position + 1, copy);
                candidate.validate()?;
                return Ok(candidate);
            }
        }
        Err("No free copy name available".into())
    }

    pub fn fresh() -> Self {
        Self {
            version: 1,
            font_size: 14.0,
            font_family: default_terminal_font(),
            scrollback_lines: default_scrollback(),
            update_check: true,
            ..Default::default()
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        self.statistics.validate()?;
        self.highlighting.validate()?;
        self.behavior.validate()?;
        validate_ssh_commands(&self.ssh_commands)?;
        validate_ssh_commands(&self.rdp_commands)?;
        if self.version != 1
            || !validate_terminal_font(&self.font_family)
            || !validate_theme(&self.theme)
            || !(0..=100_000).contains(&self.scrollback_lines)
            || self.profiles.len() > 1000
            || !self.font_size.is_finite()
            || !(8.0..=32.0).contains(&self.font_size)
        {
            return Err("Unsupported or invalid settings file.".into());
        }
        let mut ids = std::collections::HashSet::new();
        for p in &self.profiles {
            p.validate()?;
            if p.id == 0 || !ids.insert(p.id) {
                return Err("Duplicate or missing session ID.".into());
            }
        }
        crate::gateway::validate_references(&self.profiles)
    }
}

/// Portable mode: a `yuuterm.portable` file next to the executable keeps local
/// data (settings, host keys, editor recovery, WebView profile) in a `data`
/// folder beside it instead of %LOCALAPPDATA%\YuuTerm. Saved passwords stay in
/// the current Windows user's Credential Manager.
pub fn portable_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    dir.join("yuuterm.portable")
        .is_file()
        .then(|| dir.join("data"))
}

pub fn path() -> io::Result<PathBuf> {
    if let Some(dir) = portable_dir() {
        return Ok(dir.join("settings.json"));
    }
    std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join("YuuTerm").join("settings.json"))
        .ok_or_else(|| io::Error::other("LOCALAPPDATA is unavailable; settings were not saved."))
}

pub fn load() -> Result<Preferences, String> {
    let path = path().map_err(|e| e.to_string())?;
    load_from(&path)
}

fn load_from(path: &Path) -> Result<Preferences, String> {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Preferences::fresh()),
        Err(e) => return Err(e.to_string()),
    };
    use io::Read;
    let mut data = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX_BYTES {
        return Err("Settings exceed the 1 MiB limit.".into());
    }
    let prefs: Preferences = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    prefs.validate()?;
    Ok(prefs)
}

pub fn save(prefs: &Preferences) -> Result<(), String> {
    let path = path().map_err(|e| e.to_string())?;
    save_to(prefs, &path)
}

fn save_to(prefs: &Preferences, path: &Path) -> Result<(), String> {
    prefs.validate()?;
    // Quick-connect sessions are never persisted.
    let mut stored = prefs.clone();
    stored.profiles.retain(|p| !p.temporary);
    let data = serde_json::to_vec_pretty(&stored).map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX_BYTES {
        return Err("Settings exceed the 1 MiB limit.".into());
    }
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let temp = path.with_extension("json.tmp");
    use io::Write;
    let mut file = std::fs::File::create(&temp).map_err(|e| e.to_string())?;
    file.write_all(&data)
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    drop(file);
    // On Windows rename replaces an existing file through MoveFileExW.
    std::fs::rename(temp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn duplicate_clears_manual_hop_credentials() {
        let mut prefs = Preferences::fresh();
        let mut p = Profile {
            id: 1,
            name: "Target".into(),
            host: "t".into(),
            ..Default::default()
        };
        p.gateways = vec![crate::Gateway::Manual(crate::ManualGateway {
            host: "b".into(),
            username: "u".into(),
            credential_id: "a3bb189e-8bf9-3888-9912-ace4e6543002".into(),
            ..Default::default()
        })];
        prefs.profiles = vec![p];
        let prefs = prefs.with_duplicate(1).unwrap();
        let copy = prefs.profiles.iter().find(|p| p.id == 2).unwrap();
        let crate::Gateway::Manual(hop) = &copy.gateways[0] else {
            panic!()
        };
        assert_eq!(hop.host, "b");
        assert!(hop.credential_id.is_empty());
    }

    #[test]
    fn duplicate_is_inserted_after_its_source_without_copying_credentials() {
        let mut prefs = Preferences::fresh();
        prefs.profiles = (1..=3)
            .map(|id| Profile {
                id,
                name: format!("Session {id}"),
                host: "example.test".into(),
                group: "Servers".into(),
                mac_address: "02:11:22:33:44:55".into(),
                ..Default::default()
            })
            .collect();
        prefs.profiles[1].credential_id = "0f8fad5b-d9cb-469f-a165-70867728950e".into();
        let copy = prefs.with_duplicate(2).unwrap();
        assert_eq!(
            copy.profiles.iter().map(|p| p.id).collect::<Vec<_>>(),
            [1, 2, 4, 3]
        );
        assert_eq!(copy.profiles[2].group, "Servers");
        assert_eq!(copy.profiles[2].mac_address, prefs.profiles[1].mac_address);
        assert!(copy.profiles[2].credential_id.is_empty());
        assert_eq!(
            copy.profiles[1].credential_id,
            prefs.profiles[1].credential_id
        );
    }
    #[test]
    fn batch_order_groups_and_wol_survive_disk_reload_and_exchange() {
        let mut prefs = Preferences::fresh();
        prefs.profiles = (1..=3)
            .map(|id| crate::Profile {
                id,
                name: format!("Session {id}"),
                host: "example.test".into(),
                mac_address: "02:11:22:33:44:55".into(),
                ..Default::default()
            })
            .collect();
        let moved = crate::session_actions::move_to(&prefs, &[3], "", Some(1)).unwrap();
        let moved = crate::session_actions::move_to(&moved, &[1, 2], "Servers", None).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "yuuterm-batch-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("settings.json");
        save_to(&moved, &path).unwrap();
        let loaded = load_from(&path).unwrap();
        assert_eq!(
            loaded.profiles.iter().map(|p| p.id).collect::<Vec<_>>(),
            [3, 1, 2]
        );
        assert_eq!(loaded.profiles[1].group, "Servers");
        assert_eq!(loaded.profiles[1].mac_address, "02:11:22:33:44:55");
        let imported =
            crate::session_transfer::parse(&crate::session_transfer::export(&loaded).unwrap())
                .unwrap();
        assert_eq!(imported[1].mac_address, loaded.profiles[1].mac_address);
        let removed = crate::session_actions::remove(&loaded, &[1, 2]).unwrap();
        save_to(&removed, &path).unwrap();
        assert_eq!(load_from(&path).unwrap().profiles.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn quick_connect_sessions_are_never_saved_or_exported() {
        let mut prefs = Preferences::fresh();
        for (id, temporary) in [(1, false), (2, true)] {
            prefs.profiles.push(crate::Profile {
                id,
                name: format!("s{id}"),
                host: "host.test".into(),
                temporary,
                ..Default::default()
            });
        }
        let dir = std::env::temp_dir().join(format!("yuuterm-quick-{}", std::process::id()));
        let path = dir.join("settings.json");
        save_to(&prefs, &path).unwrap();
        let loaded = load_from(&path).unwrap();
        assert_eq!(
            loaded.profiles.iter().map(|p| p.id).collect::<Vec<_>>(),
            [1]
        );
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("temporary")
        );
        let exported = String::from_utf8(crate::session_transfer::export(&prefs).unwrap()).unwrap();
        assert!(exported.contains("s1") && !exported.contains("s2"));
        let merged =
            crate::session_transfer::merge(&Preferences::fresh(), &prefs.profiles[1..]).unwrap();
        assert!(
            !merged.profiles[0].temporary,
            "imports are always real bookmarks"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn logging_defaults_paths_and_invalid_saves_preserve_settings() {
        let old = r#"{"id":1,"name":"test","protocol":"Ssh","host":"example.test","port":22,"username":"test","font_size":null}"#;
        let mut profile: crate::Profile = serde_json::from_str(old).unwrap();
        assert!(!profile.logging.enabled && profile.logging.file.is_empty());
        profile.logging.enabled = true;
        profile.logging.file = r"C:\blabla\custom.log".into();
        let mut prefs = Preferences::fresh();
        prefs.profiles.push(profile);
        let dir = std::env::temp_dir().join(format!("yuuterm-log-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        save_to(&prefs, &path).unwrap();
        let loaded = load_from(&path).unwrap();
        assert!(loaded.profiles[0].logging.enabled);
        assert_eq!(loaded.profiles[0].logging.file, r"C:\blabla\custom.log");
        let original = std::fs::read(&path).unwrap();
        for invalid in [
            "relative.log",
            r"C:\logs\NUL.log",
            r"C:\logs\COM¹.log",
            r"C:\logs\file:stream",
            r"\\.\COM1",
            "C:\\logs\\bad\n.log",
        ] {
            prefs.profiles[0].logging.file = invalid.into();
            assert!(save_to(&prefs, &path).is_err(), "{invalid}");
            assert_eq!(std::fs::read(&path).unwrap(), original);
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    use super::*;
    #[test]
    fn statistics_defaults_overrides_units_and_persistence_are_explicit() {
        let old = br#"{"version":1,"profiles":[{"id":1,"name":"fixture","protocol":"Ssh","host":"example.test","port":22,"username":"test"}],"mocha":false,"font_size":14}"#;
        let mut prefs: Preferences = serde_json::from_slice(old).unwrap();
        assert!(prefs.statistics.enabled);
        assert!(matches!(
            prefs.statistics.network_unit,
            NetworkUnit::Megabytes
        ));
        assert_eq!(prefs.profiles[0].statistics_enabled, None);
        prefs.statistics.enabled = false;
        prefs.statistics.network_unit = NetworkUnit::Megabits;
        prefs.profiles[0].statistics_enabled = Some(true);
        let dir =
            std::env::temp_dir().join(format!("yuuterm-statistics-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        save_to(&prefs, &path).unwrap();
        let loaded = load_from(&path).unwrap();
        assert!(!loaded.statistics.enabled);
        assert!(matches!(
            loaded.statistics.network_unit,
            NetworkUnit::Megabits
        ));
        assert_eq!(loaded.profiles[0].statistics_enabled, Some(true));
        prefs.profiles[0].statistics_enabled = Some(false);
        prefs.statistics.network_unit = NetworkUnit::Kilobytes;
        save_to(&prefs, &path).unwrap();
        assert_eq!(
            load_from(&path).unwrap().profiles[0].statistics_enabled,
            Some(false)
        );
        let invalid = std::fs::read_to_string(&path)
            .unwrap()
            .replace("Kilobytes", "UnknownUnit");
        assert!(serde_json::from_str::<Preferences>(&invalid).is_err());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn cursor_settings_default_to_a_blinking_block_and_stay_out_of_default_files() {
        let prefs = Preferences::fresh();
        assert_eq!(prefs.cursor_style, CursorStyle::Block);
        assert!(!prefs.steady_cursor);
        let text = serde_json::to_string(&prefs).unwrap();
        assert!(!text.contains("cursor"), "{text}");
        let mut changed = prefs;
        changed.cursor_style = CursorStyle::Underline;
        changed.steady_cursor = true;
        let back: Preferences =
            serde_json::from_str(&serde_json::to_string(&changed).unwrap()).unwrap();
        assert_eq!(back.cursor_style, CursorStyle::Underline);
        assert!(back.steady_cursor);
        assert!(
            serde_json::from_str::<Preferences>(
                r#"{"version":1,"profiles":[],"mocha":false,"font_size":14,"cursor_style":"Beam"}"#
            )
            .is_err()
        );
    }

    #[test]
    fn appearance_defaults_regex_and_font_roundtrip_are_validated() {
        let old = br##"{"version":1,"profiles":[],"mocha":false,"font_size":14,"highlighting":{"enabled":true,"ipv4":true,"ipv4_color":"#89b4fa","rules":[{"keywords":"error","color":"#ffffff"}]}}"##;
        let mut prefs: Preferences = serde_json::from_slice(old).unwrap();
        assert_eq!(prefs.scrollback_lines, 500);
        assert_eq!(prefs.font_family, "YuuTerm JetBrains Mono");
        assert!(prefs.highlighting.ipv6);
        assert_eq!(prefs.highlighting.ipv6_color, "#89b4fa");
        prefs.highlighting.ipv6_color = "#ffffff".into();
        assert!(!prefs.highlighting.rules[0].regex);
        prefs.font_family = "Consolas".into();
        prefs.scrollback_lines = 100_000;
        prefs.highlighting.rules[0].regex = true;
        prefs.highlighting.rules[0].keywords = "warn[0-9]+|error".into();
        prefs.validate().unwrap();
        let dir =
            std::env::temp_dir().join(format!("yuuterm-appearance-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        save_to(&prefs, &path).unwrap();
        let loaded = load_from(&path).unwrap();
        assert_eq!(loaded.font_family, "Consolas");
        assert_eq!(loaded.scrollback_lines, 100_000);
        assert!(loaded.highlighting.rules[0].regex);
        assert_eq!(loaded.highlighting.ipv6_color, "#ffffff");
        assert_eq!(loaded.highlighting.ipv4_color, "#89b4fa");
        let original = std::fs::read(&path).unwrap();
        prefs.scrollback_lines = 100_001;
        assert!(save_to(&prefs, &path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        prefs.scrollback_lines = 1000;
        prefs.highlighting.rules[0].keywords = "(?<=error)foo".into();
        assert!(save_to(&prefs, &path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        prefs.highlighting.rules[0].keywords = "error".into();
        prefs.font_family = "Consolas; url(example)".into();
        assert!(prefs.validate().is_err());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn duplicate_preserves_source_settings_and_roundtrips_with_distinct_names_and_ids() {
        let mut prefs = Preferences::fresh();
        let mut source = Profile {
            id: 7,
            name: "服务器".repeat(14),
            host: "example.test".into(),
            ..Default::default()
        };
        source.ssh.config_host = "sample-alias".into();
        source.font_size = Some(18.0);
        prefs.profiles.push(source);
        let original = serde_json::to_value(&prefs.profiles[0]).unwrap();
        let first = prefs.with_duplicate(7).unwrap();
        let second = first.with_duplicate(7).unwrap();
        assert_eq!(serde_json::to_value(&second.profiles[0]).unwrap(), original);
        assert_eq!(second.profiles[1].id, 9);
        assert_eq!(second.profiles[2].id, 8);
        assert_ne!(second.profiles[1].name, second.profiles[2].name);
        let mut copied = serde_json::to_value(&second.profiles[1]).unwrap();
        copied["id"] = original["id"].clone();
        copied["name"] = original["name"].clone();
        assert_eq!(copied, original);
        let dir = std::env::temp_dir().join(format!("yuuterm-copy-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        save_to(&second, &path).unwrap();
        assert_eq!(
            serde_json::to_value(load_from(&path).unwrap()).unwrap(),
            serde_json::to_value(&second).unwrap()
        );
        assert!(prefs.with_duplicate(999).is_err());
        prefs.profiles[0].id = u64::MAX;
        assert!(prefs.with_duplicate(u64::MAX).is_err());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn replaces_and_reloads_metadata_without_losing_original_on_invalid_save() {
        let dir = std::env::temp_dir().join(format!("yuuterm-store-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        let mut p = Preferences::fresh();
        save_to(&p, &path).unwrap();
        p.mocha = true;
        save_to(&p, &path).unwrap();
        assert!(load_from(&path).unwrap().mocha);
        p.theme = "tokyo-night".into();
        save_to(&p, &path).unwrap();
        assert_eq!(load_from(&path).unwrap().theme, "tokyo-night");
        p.theme = "Nord; url(x)".into();
        assert!(save_to(&p, &path).is_err());
        p.theme.clear();
        let original = std::fs::read(&path).unwrap();
        p.version = 999;
        assert!(save_to(&p, &path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        // Only these test-owned files are removed.
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn refuses_invalid_and_oversized_files() {
        let dir = std::env::temp_dir().join(format!("yuuterm-bounds-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, b"not json").unwrap();
        assert!(load_from(&path).is_err());
        std::fs::write(&path, vec![b' '; (MAX_BYTES + 1) as usize]).unwrap();
        assert!(matches!(load_from(&path), Err(e) if e.contains("1 MiB")));
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
    #[test]
    fn update_check_is_on_for_new_and_older_settings_files() {
        assert!(Preferences::fresh().update_check);
        let old = r#"{"version":1,"profiles":[],"mocha":false,"font_size":14.0}"#;
        assert!(
            serde_json::from_str::<Preferences>(old)
                .unwrap()
                .update_check
        );
        let off =
            r#"{"version":1,"profiles":[],"mocha":false,"font_size":14.0,"update_check":false}"#;
        assert!(
            !serde_json::from_str::<Preferences>(off)
                .unwrap()
                .update_check
        );
    }

    #[test]
    fn notification_preferences_preserve_old_defaults_and_round_trip() {
        let mut b: Behavior = serde_json::from_str(r#"{"command_notice_secs":0}"#).unwrap();
        assert_eq!(b.tab_flash, TabFlash::System);
        assert!(b.notify_input && b.notify_bell && b.notify_taskbar);
        assert_eq!(b.command_notice_secs, 0);
        b.tab_flash = TabFlash::Always;
        b.notify_input = false;
        b.notify_done = false;
        let saved = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Behavior>(&saved).unwrap(), b);
        assert!(serde_json::from_str::<Behavior>(r#"{"tab_flash":"bad"}"#).is_err());
    }

    #[test]
    fn message_and_editor_settings_are_written_only_when_changed() {
        let mut b = Behavior {
            copy_on_select: true,
            ..Default::default()
        };
        let saved = serde_json::to_string(&b).unwrap();
        assert!(!saved.contains("_editor") && !saved.contains("error_secs"));
        assert!(!saved.contains("refresh_open_files"));
        b.error_secs = None;
        b.info_secs = Some(0);
        b.file_editor = FileEditor::NotepadPlusPlus;
        b.refresh_open_files = true;
        let saved = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Behavior>(&saved).unwrap(), b);
        assert!(b.validate().is_ok());
        b.success_secs = Some(3601);
        assert!(b.validate().is_err());
    }

    #[test]
    fn behavior_defaults_stay_out_of_the_file_and_keepalive_is_bounded() {
        let old = r#"{"version":1,"profiles":[],"mocha":false,"font_size":14.0}"#;
        let mut p: Preferences = serde_json::from_str(old).unwrap();
        assert_eq!(p.behavior, Behavior::default());
        assert!(p.behavior.files_on_connect && p.behavior.paste_confirm);
        assert_eq!(p.behavior.keepalive_secs, 30);
        assert!(!serde_json::to_string(&p).unwrap().contains("behavior"));
        p.behavior.sftp_on_demand = true;
        p.behavior.keepalive_secs = 0;
        assert!(p.validate().is_ok());
        let again: Preferences = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(again.behavior, p.behavior);
        let partial = r#"{"version":1,"profiles":[],"mocha":false,"font_size":14.0,"behavior":{"auto_reconnect":true}}"#;
        let partial: Preferences = serde_json::from_str(partial).unwrap();
        assert!(partial.behavior.auto_reconnect && partial.behavior.paste_confirm);
        for invalid in [1, 4, 3601] {
            p.behavior.keepalive_secs = invalid;
            assert!(p.validate().is_err());
        }
        assert!(serde_json::from_str::<Behavior>(r#"{"unknown":true}"#).is_err());
    }

    #[test]
    fn ssh_command_layout_round_trips_and_rejects_unsafe_text() {
        let json = r#"{"version":1,"profiles":[],"mocha":false,"font_size":14.0,"ssh_commands":[{"name":"Docker","items":[{"kind":"custom","label":"Compose up","command":"docker compose up -d","mode":"confirm"},{"kind":"builtin","id":"docker-ps"}]},{"name":"Power","hidden":true,"items":[]}]}"#;
        let p: Preferences = serde_json::from_str(json).unwrap();
        assert!(p.validate().is_ok());
        assert_eq!(p.ssh_commands[0].items.len(), 2);
        assert!(p.ssh_commands[1].hidden);
        let again: Preferences = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(again.ssh_commands, p.ssh_commands);
        assert!(
            !serde_json::to_string(&Preferences::fresh())
                .unwrap()
                .contains("ssh_commands")
        );

        let custom = |name: &str, label: &str, command: &str| CommandCategory {
            name: name.into(),
            hidden: false,
            items: vec![CommandItem::Custom {
                label: label.into(),
                command: command.into(),
                mode: CommandMode::Run,
            }],
        };
        assert!(validate_ssh_commands(&[custom("Mine", "Up", "uptime")]).is_ok());
        for (label, command) in [
            ("Up", "uptime\nreboot"),
            ("Up", "uptime\r"),
            ("Up", "printf '\u{1b}'"),
            ("Up", " "),
            ("", "uptime"),
        ] {
            assert!(
                validate_ssh_commands(&[custom("Mine", label, command)]).is_err(),
                "{command:?}"
            );
        }
        assert!(validate_ssh_commands(&[custom("Mine", "Up", &"x".repeat(4097))]).is_err());
        let twice = [custom("Mine", "A", "a"), custom("mine ", "B", "b")];
        assert!(validate_ssh_commands(&twice).is_err(), "duplicate names");
        let builtin = |id: &str| CommandCategory {
            name: "System".into(),
            hidden: false,
            items: vec![
                CommandItem::Builtin { id: id.into() },
                CommandItem::Builtin {
                    id: "memory".into(),
                },
            ],
        };
        assert!(validate_ssh_commands(&[builtin("htop")]).is_ok());
        assert!(validate_ssh_commands(&[builtin("memory")]).is_err());
        assert!(validate_ssh_commands(&[builtin("Bad ID")]).is_err());
        assert!(
            serde_json::from_str::<CommandItem>(
                r#"{"kind":"custom","label":"a","command":"b","mode":"run","extra":1}"#
            )
            .is_err()
        );
    }

    #[test]
    fn reject_ambiguous_or_unbounded_settings() {
        let mut p = Preferences::fresh();
        assert!(p.validate().is_ok());
        p.version = 2;
        assert!(p.validate().is_err());
        p.version = 1;
        let profile = Profile {
            id: 1,
            name: "Test".into(),
            host: "localhost".into(),
            ..Default::default()
        };
        p.profiles = vec![profile.clone(), profile];
        assert!(p.validate().is_err());
    }

    #[test]
    fn highlighting_preserves_old_settings_and_rejects_unbounded_rules() {
        let old = br##"{"version":1,"profiles":[],"mocha":false,"font_size":14}"##;
        let mut p: Preferences = serde_json::from_slice(old).unwrap();
        assert!(!p.highlighting.enabled);
        p.highlighting.enabled = true;
        let data = serde_json::to_vec(&p).unwrap();
        let loaded: Preferences = serde_json::from_slice(&data).unwrap();
        assert!(loaded.highlighting.enabled);
        assert_eq!(loaded.highlighting.rules[0].color, "#f38ba8");
        assert!(p.validate().is_ok());
        p.highlighting.rules[0].keywords = "(a+)+$".into();
        assert!(p.validate().is_err());
        p.highlighting = Highlighting::default();
        p.highlighting.rules[0].color = "url(example)".into();
        assert!(p.validate().is_err());
        p.highlighting = Highlighting::default();
        p.highlighting.rules = vec![p.highlighting.rules[0].clone(); 13];
        assert!(p.validate().is_err());
        p.highlighting = Highlighting::default();
        p.highlighting.rules[0].keywords = "word ".repeat(33);
        assert!(p.validate().is_err());
    }
    #[test]
    fn group_changes_preserve_all_session_data_and_roundtrip() {
        let mut prefs = Preferences::fresh();
        for (id, group, temporary) in [
            (1, "Servers", false),
            (2, "Servers", false),
            (3, "Other", false),
            (4, "Servers", true),
        ] {
            prefs.profiles.push(crate::Profile {
                id,
                name: format!("Session {id}"),
                host: "example.test".into(),
                group: group.into(),
                temporary,
                credential_id: format!("00000000-0000-0000-0000-{id:012x}"),
                ..Default::default()
            });
        }
        let renamed = prefs
            .with_group_change("Servers", Some("  Renamed  "))
            .unwrap();
        let mut expected = prefs.clone();
        for p in &mut expected.profiles[..2] {
            p.group = "Renamed".into();
        }
        assert_eq!(
            serde_json::to_value(&renamed).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );
        let removed = renamed.with_group_change("Renamed", None).unwrap();
        for p in &mut expected.profiles[..2] {
            p.group.clear();
        }
        assert_eq!(
            serde_json::to_value(&removed).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );
        let loaded: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&removed).unwrap()).unwrap();
        loaded.validate().unwrap();
        assert_eq!(loaded.profiles.len(), 4);
        assert_eq!(
            loaded.profiles[0].credential_id,
            "00000000-0000-0000-0000-000000000001"
        );
        assert_eq!(prefs.profiles[0].group, "Servers");
    }

    #[test]
    fn invalid_group_changes_leave_source_unchanged() {
        let mut prefs = Preferences::fresh();
        for (id, group) in [(1, "Servers"), (2, "Other")] {
            prefs.profiles.push(crate::Profile {
                id,
                name: format!("Session {id}"),
                host: "example.test".into(),
                group: group.into(),
                ..Default::default()
            });
        }
        let before = serde_json::to_value(&prefs).unwrap();
        for name in ["", "   ", "Other", "bad\nname", &"é".repeat(33)] {
            assert!(prefs.with_group_change("Servers", Some(name)).is_err());
            assert_eq!(serde_json::to_value(&prefs).unwrap(), before);
        }
        assert!(prefs.with_group_change("", None).is_err());
        assert!(prefs.with_group_change("Missing", None).is_err());
        assert!(prefs.with_group_change("Servers", Some("Servers")).is_ok());
    }

    #[test]
    fn log_rotation_is_opt_in_bounded_and_invalid_save_preserves_disk() {
        use crate::{LogRotation, LoggingSettings};
        let old: LoggingSettings = serde_json::from_str(r#"{"enabled":true,"file":""}"#).unwrap();
        assert!(old.rotation.is_none());
        let mut p = Preferences::fresh();
        p.profiles.push(crate::Profile {
            id: 1,
            name: "log fixture".into(),
            host: "example.test".into(),
            ..Default::default()
        });
        p.profiles[0].logging = LoggingSettings {
            enabled: true,
            file: String::new(),
            rotation: Some(LogRotation {
                max_mib: 1,
                keep_files: 2,
            }),
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/log-rotation-tests");
        std::fs::create_dir_all(&root).unwrap();
        let dir = root.join(format!("core-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        save_to(&p, &path).unwrap();
        let loaded = load_from(&path).unwrap();
        assert_eq!(loaded.profiles[0].logging.rotation.unwrap().keep_files, 2);
        let original = std::fs::read(&path).unwrap();
        for (max_mib, keep_files) in [(0, 2), (65, 2), (1, 0), (1, 1), (1, 11)] {
            p.profiles[0].logging.rotation = Some(LogRotation {
                max_mib,
                keep_files,
            });
            assert!(save_to(&p, &path).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), original);
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn telnet_line_mode_defaults_off_and_roundtrips_as_metadata_only() {
        let old=br#"{"id":1,"name":"TELNET fixture","protocol":"Telnet","host":"example.test","port":23,"username":"","font_size":null}"#;
        let mut profile: crate::Profile = serde_json::from_slice(old).unwrap();
        assert!(!profile.telnet.local_line_editing);
        profile.telnet.local_line_editing = true;
        let loaded: crate::Profile =
            serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
        assert!(loaded.telnet.local_line_editing);
        assert!(loaded.validate().is_ok());
        assert!(
            serde_json::from_str::<crate::TelnetSettings>(r#"{"local_line_editing":"yes"}"#)
                .is_err()
        );
        assert!(
            serde_json::from_str::<crate::TelnetSettings>(r#"{"command":"fixture-secret"}"#)
                .is_err()
        );
    }
}
