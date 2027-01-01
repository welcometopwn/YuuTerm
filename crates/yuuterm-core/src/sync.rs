use crate::{Gateway, Profile, config::Preferences, gateway_from_profile};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const VERSION: u32 = 1;
const SESSION: &str = "session:";
const SETTING: &str = "setting:";
const MAX_STAMP: u64 = 1 << 53;
const NEWER: &str =
    "The sync folder contains data this YuuTerm version cannot read. Update YuuTerm on this PC.";
const SETTINGS: [(&str, &str); 12] = [
    ("mocha", "Light or dark mode"),
    ("theme", "Theme"),
    ("font_size", "Font size"),
    ("font_family", "Font"),
    ("scrollback_lines", "Terminal history"),
    ("cursor_style", "Cursor style"),
    ("steady_cursor", "Cursor blinking"),
    ("highlighting", "Highlighting"),
    ("statistics", "Host statistics"),
    ("ssh_commands", "SSH commands"),
    ("rdp_commands", "RDP commands"),
    ("behavior", "Behavior"),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub stamp: u64,
    pub device: String,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub position: u32,
    #[serde(default)]
    pub value: Value,
}
pub type Records = BTreeMap<String, Record>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub device: String,
    pub links: BTreeMap<u64, u64>,
    pub records: Records,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Document {
    pub version: u32,
    pub device: String,
    pub name: String,
    pub records: Records,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Added,
    Changed,
    Removed,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub key: String,
    pub name: String,
    pub action: Action,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Conflict {
    pub key: String,
    pub name: String,
    pub here_deleted: bool,
    pub there_deleted: bool,
    pub theirs: bool,
}
pub struct Merged {
    pub prefs: Preferences,
    pub state: State,
    pub incoming: Vec<Change>,
    pub outgoing: Vec<Change>,
    pub conflicts: Vec<Conflict>,
}

pub fn parse(bytes: &[u8]) -> Result<Document, String> {
    let head: Value = serde_json::from_slice(bytes).map_err(|_| "Invalid sync file")?;
    if head["version"].as_u64() != Some(VERSION as u64) {
        return Err(NEWER.into());
    }
    let document: Document = serde_json::from_value(head).map_err(|_| "Invalid sync file")?;
    if document.records.values().any(|r| r.stamp >= MAX_STAMP) {
        return Err("Invalid sync file".into());
    }
    Ok(document)
}

fn session_key(id: u64) -> String {
    format!("{SESSION}{id:016x}")
}
fn session_id(key: &str) -> Option<u64> {
    u64::from_str_radix(key.strip_prefix(SESSION)?, 16).ok()
}
fn encode(value: &impl Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|_| "Cannot encode sync data".into())
}
fn decode_profile(value: &Value) -> Result<Profile, String> {
    let mut p: Profile = serde_json::from_value(value.clone()).map_err(|_| NEWER)?;
    strip(&mut p);
    p.validate()?;
    Ok(p)
}

fn strip(p: &mut Profile) {
    let defaults = Profile::default();
    p.temporary = false;
    p.clear_saved_logins();
    p.clear_local_access();
    p.ssh.key_file.clear();
    p.ssh.config_file.clear();
    p.ssh.agent_pipe.clone_from(&defaults.ssh.agent_pipe);
    p.rdp.tools_key_file.clear();
    p.local.directory.clear();
    for gateway in &mut p.gateways {
        if let Gateway::Manual(hop) = gateway {
            hop.key_file.clear();
            hop.agent_pipe.clone_from(&defaults.ssh.agent_pipe);
        }
    }
}

pub fn added_access(old: &Profile, new: &Profile) -> Option<&'static str> {
    use crate::Protocol;
    match new.protocol {
        Protocol::Rdp if !old.rdp.clipboard && new.rdp.clipboard => Some("Enable RDP clipboard"),
        Protocol::Vnc => match (
            !old.vnc.clipboard && new.vnc.clipboard,
            old.vnc.view_only && !new.vnc.view_only,
        ) {
            (true, true) => Some("Enable VNC clipboard and remote control"),
            (true, false) => Some("Enable VNC clipboard"),
            (false, true) => Some("Enable VNC remote control"),
            _ => None,
        },
        _ => None,
    }
}

fn keep_local(old: &Profile, new: &mut Profile) {
    new.logging = old.logging.clone();
    if same_destination(old, new) {
        new.rdp.drives = old.rdp.drives.clone();
        new.rdp.tools_auto_connect = old.rdp.tools_auto_connect
            && old.rdp.tools_port == new.rdp.tools_port
            && old.rdp.tools_username == new.rdp.tools_username
            && old.rdp.tools_sign_in == new.rdp.tools_sign_in;
    }
    new.rdp.tools_key_file = old.rdp.tools_key_file.clone();
    new.ssh.key_file = old.ssh.key_file.clone();
    new.ssh.config_file = old.ssh.config_file.clone();
    new.ssh.agent_pipe = old.ssh.agent_pipe.clone();
    new.local.directory = old.local.directory.clone();
    for (old, new) in old.gateways.iter().zip(&mut new.gateways) {
        if let (Gateway::Manual(old), Gateway::Manual(new)) = (old, new)
            && old.host == new.host
            && old.port == new.port
            && old.username == new.username
        {
            new.key_file = old.key_file.clone();
            new.agent_pipe = old.agent_pipe.clone();
        }
    }
}

fn portable(p: &Profile, links: &BTreeMap<u64, u64>) -> Result<Value, String> {
    let mut p = p.clone();
    p.id = *links.get(&p.id).ok_or("Session has no sync identity")?;
    for gateway in &mut p.gateways {
        if let Gateway::Saved { profile_id } = gateway {
            *profile_id = *links
                .get(profile_id)
                .ok_or("A gateway session no longer exists")?;
        }
    }
    strip(&mut p);
    encode(&p)
}

fn same_session(a: &Profile, b: &Profile) -> bool {
    a.name == b.name && same_destination(a, b)
}

fn same_destination(a: &Profile, b: &Profile) -> bool {
    a.protocol == b.protocol
        && a.host.eq_ignore_ascii_case(&b.host)
        && a.port == b.port
        && a.username == b.username
}

fn setting(prefs: &Preferences, name: &str) -> Result<Value, String> {
    let mut base = prefs.clone();
    base.profiles.clear();
    base.behavior.ai_access = false;
    Ok(encode(&base)?.get(name).cloned().unwrap_or_default())
}
fn with_settings<'a>(
    prefs: &Preferences,
    values: impl Iterator<Item = (&'a str, &'a Value)>,
) -> Result<Preferences, String> {
    let mut base = prefs.clone();
    let profiles = std::mem::take(&mut base.profiles);
    let mut object = encode(&base)?;
    let map = object.as_object_mut().ok_or("Cannot encode settings")?;
    for (name, value) in values {
        if value.is_null() {
            map.remove(name);
        } else {
            map.insert(name.into(), value.clone());
        }
    }
    let mut result: Preferences = serde_json::from_value(object).map_err(|_| NEWER)?;
    result.behavior.ai_access = prefs.behavior.ai_access;
    result.validate()?;
    result.profiles = profiles;
    Ok(result)
}

fn canonical(key: &str, record: &Record) -> Result<Value, String> {
    if record.deleted {
        return Ok(Value::Null);
    }
    if session_id(key).is_some() {
        return encode(&decode_profile(&record.value)?);
    }
    match key.strip_prefix(SETTING) {
        Some(name) if SETTINGS.iter().any(|(known, _)| *known == name) => setting(
            &with_settings(
                &Preferences::fresh(),
                std::iter::once((name, &record.value)),
            )?,
            name,
        ),
        _ => Ok(record.value.clone()),
    }
}
fn same(key: &str, a: &Record, b: &Record) -> Result<bool, String> {
    Ok(a.deleted == b.deleted && canonical(key, a)? == canonical(key, b)?)
}
fn newer(a: &Record, b: &Record) -> bool {
    (a.stamp, &a.device) > (b.stamp, &b.device)
}
fn label(key: &str, record: &Record) -> String {
    key.strip_prefix(SETTING)
        .and_then(|name| SETTINGS.iter().find(|(known, _)| *known == name))
        .map(|(_, label)| (*label).to_owned())
        .or_else(|| record.value["name"].as_str().map(str::to_owned))
        .unwrap_or_else(|| "Session".into())
}

pub fn merge(
    current: &Preferences,
    state: &State,
    documents: &[Document],
    now: u64,
    mut fresh_id: impl FnMut() -> Result<u64, String>,
    choices: Option<&BTreeSet<String>>,
) -> Result<Merged, String> {
    current.validate()?;
    let mut remote = Records::new();
    for (key, record) in documents.iter().flat_map(|d| &d.records) {
        if remote.get(key).is_none_or(|known| newer(record, known)) {
            remote.insert(key.clone(), record.clone());
        }
    }
    let stamp = state
        .records
        .values()
        .chain(remote.values())
        .map(|r| r.stamp + 1)
        .fold(now, u64::max);
    let record = |value: Value, position: usize| Record {
        stamp,
        device: state.device.clone(),
        deleted: false,
        position: position as u32,
        value,
    };
    let saved: Vec<&Profile> = current.profiles.iter().filter(|p| !p.temporary).collect();

    let mut links: BTreeMap<u64, u64> = state
        .links
        .iter()
        .filter(|(id, _)| saved.iter().any(|p| p.id == **id))
        .map(|(a, b)| (*a, *b))
        .collect();
    let mut used: BTreeSet<u64> = state
        .records
        .keys()
        .filter_map(|k| session_id(k))
        .chain(links.values().copied())
        .collect();
    let mut adopted = BTreeSet::new();
    let mut open = Vec::new();
    for (key, r) in &remote {
        if let Some(id) = session_id(key)
            && !r.deleted
            && !used.contains(&id)
        {
            open.push((id, decode_profile(&r.value)?));
        }
    }
    for p in &saved {
        if links.contains_key(&p.id) {
            continue;
        }
        let id = if let Some(i) = open.iter().position(|(_, other)| same_session(p, other)) {
            let id = open.remove(i).0;
            adopted.insert(session_key(id));
            id
        } else {
            loop {
                let id = fresh_id()?;
                if id != 0 && !used.contains(&id) && !remote.contains_key(&session_key(id)) {
                    break id;
                }
            }
        };
        used.insert(id);
        links.insert(p.id, id);
    }

    let mut local = Records::new();
    for (position, p) in saved.iter().enumerate() {
        local.insert(
            session_key(links[&p.id]),
            record(portable(p, &links)?, position),
        );
    }
    for (name, _) in SETTINGS {
        local.insert(
            format!("{SETTING}{name}"),
            record(setting(current, name)?, 0),
        );
    }

    let mut edits = Records::new();
    for (key, mine) in &local {
        let unchanged = match state.records.get(key) {
            Some(base) => same(key, base, mine)?,
            None => adopted.contains(key) || (key.starts_with(SETTING) && remote.contains_key(key)),
        };
        if !unchanged {
            edits.insert(key.clone(), mine.clone());
        }
    }
    for (key, base) in &state.records {
        if session_id(key).is_some() && !base.deleted && !local.contains_key(key) {
            let mut gone = record(Value::Null, 0);
            gone.deleted = true;
            edits.insert(key.clone(), gone);
        }
    }

    let mut records = state.records.clone();
    let published = documents.iter().find(|d| d.device == state.device);
    let mut conflicts = Vec::new();
    let keys: BTreeSet<String> = records
        .keys()
        .chain(remote.keys())
        .chain(edits.keys())
        .cloned()
        .collect();
    for key in &keys {
        let mut base = state.records.get(key);
        // The local commit precedes the upload. If both PCs edited the last
        // published version, an interrupted upload is still a local edit.
        if let (Some(ours), Some(file), Some(peer)) = (base, published, remote.get(key))
            && ours.device == state.device
            && peer.device != state.device
            && file
                .records
                .get(key)
                .is_none_or(|old| newer(ours, old) && newer(peer, old))
        {
            base = file.records.get(key);
            edits.entry(key.clone()).or_insert_with(|| Record {
                stamp,
                ..ours.clone()
            });
        }
        let theirs = remote.get(key).filter(|r| base.is_none_or(|b| newer(r, b)));
        let chosen = match (edits.get(key), theirs) {
            (None, None) => continue,
            (Some(mine), None) => mine,
            (None, Some(theirs)) => theirs,
            (Some(mine), Some(theirs)) if same(key, mine, theirs)? => theirs,
            (Some(mine), Some(theirs)) => {
                if let Some(base) = base
                    && same(key, base, theirs)?
                {
                    mine
                } else {
                    let use_theirs = choices.map_or(mine.deleted, |c| c.contains(key));
                    let named = if mine.deleted { theirs } else { mine };
                    conflicts.push(Conflict {
                        key: key.clone(),
                        name: label(key, named),
                        here_deleted: mine.deleted,
                        there_deleted: theirs.deleted,
                        theirs: use_theirs,
                    });
                    if use_theirs { theirs } else { mine }
                }
            }
        };
        records.insert(key.clone(), chosen.clone());
    }

    loop {
        let mut missing = BTreeSet::new();
        for (key, r) in &records {
            if session_id(key).is_none() || r.deleted {
                continue;
            }
            for gateway in decode_profile(&r.value)?.gateways {
                if let Gateway::Saved { profile_id } = gateway {
                    let target = session_key(profile_id);
                    if records.get(&target).is_none_or(|r| r.deleted) {
                        missing.insert(target);
                    }
                }
            }
        }
        if missing.is_empty() {
            break;
        }
        for key in missing {
            let source = [local.get(&key), state.records.get(&key)]
                .into_iter()
                .flatten()
                .chain(documents.iter().filter_map(|d| d.records.get(&key)))
                .filter(|r| !r.deleted)
                .max_by_key(|r| r.stamp)
                .ok_or("A synced session uses a gateway that no longer exists")?;
            let restored = record(source.value.clone(), source.position as usize);
            records.insert(key, restored);
        }
    }

    let mut prefs = with_settings(
        current,
        records
            .iter()
            .filter_map(|(key, r)| Some((key.strip_prefix(SETTING)?, r)))
            .filter(|(name, _)| SETTINGS.iter().any(|(known, _)| known == name))
            .map(|(name, r)| (name, &r.value)),
    )?;
    // Retire the machine-local flag from records written by earlier builds.
    if let Some(record) = records.get_mut("setting:behavior")
        && record.value.get("ai_access").is_some()
    {
        record.value = setting(&prefs, "behavior")?;
    }
    let mut live: Vec<(u64, u32, Profile)> = Vec::new();
    for (key, r) in &records {
        if let Some(id) = session_id(key).filter(|_| !r.deleted) {
            let p = decode_profile(&r.value)?;
            if p.id != id {
                return Err("Invalid sync file".into());
            }
            live.push((id, r.position, p));
        }
    }
    live.sort_by_key(|(id, position, _)| (*position, *id));
    let known: BTreeSet<u64> = links.values().copied().collect();
    let mut next = current.profiles.iter().map(|p| p.id).max().unwrap_or(0);
    for (id, _, _) in live.iter().filter(|(id, _, _)| !known.contains(id)) {
        next = next.checked_add(1).ok_or("Session ID limit reached")?;
        links.insert(next, *id);
    }
    let alive: BTreeSet<u64> = live.iter().map(|(id, _, _)| *id).collect();
    links.retain(|_, id| alive.contains(id));
    let locals: BTreeMap<u64, u64> = links.iter().map(|(a, b)| (*b, *a)).collect();

    let mut incoming = Vec::new();
    let mut updated: BTreeMap<u64, Profile> = BTreeMap::new();
    let mut added = Vec::new();
    for (id, _, mut p) in live {
        let key = session_key(id);
        let here = local.get(&key);
        if let Some(here) = here
            && same(&key, here, &records[&key])?
        {
            continue;
        }
        p.id = locals[&id];
        let previous = saved.iter().find(|old| old.id == p.id);
        incoming.push(Change {
            name: match previous.and_then(|old| added_access(old, &p)) {
                Some(access) => format!("{access} — {}", p.name),
                None => p.name.clone(),
            },
            action: if here.is_some() {
                Action::Changed
            } else {
                Action::Added
            },
            key,
        });
        for gateway in &mut p.gateways {
            if let Gateway::Saved { profile_id } = gateway {
                *profile_id = locals[profile_id];
            }
        }
        if let Some(old) = previous {
            keep_local(old, &mut p);
            updated.insert(p.id, p);
        } else {
            added.push(p);
        }
    }
    let gone: Vec<&Profile> = saved
        .iter()
        .copied()
        .filter(|p| !links.contains_key(&p.id))
        .collect();
    for p in &gone {
        incoming.push(Change {
            key: String::new(),
            name: p.name.clone(),
            action: Action::Removed,
        });
    }
    prefs
        .profiles
        .retain(|p| !gone.iter().any(|gone| gone.id == p.id));
    for p in &mut prefs.profiles {
        if let Some(new) = updated.remove(&p.id) {
            *p = new;
        }
        if p.temporary {
            for gateway in &mut p.gateways {
                if let Gateway::Saved { profile_id } = gateway
                    && let Some(source) = gone.iter().find(|gone| gone.id == *profile_id)
                {
                    let mut hop = gateway_from_profile(source);
                    hop.credential_id.clear();
                    *gateway = Gateway::Manual(hop);
                }
            }
        }
    }
    prefs.profiles.append(&mut added);
    prefs.validate()?;

    for (name, title) in SETTINGS {
        if setting(current, name)? != setting(&prefs, name)? {
            incoming.push(Change {
                key: format!("{SETTING}{name}"),
                name: title.into(),
                action: Action::Changed,
            });
        }
    }
    let mut outgoing = Vec::new();
    let mut ordered: Vec<_> = records.iter().collect();
    ordered.sort_by_key(|(key, r)| (key.starts_with(SETTING), r.position));
    for (key, r) in ordered {
        let there = remote.get(key);
        let action = match there {
            Some(there) if same(key, there, r)? => continue,
            None if r.deleted => continue,
            Some(there) if !there.deleted && r.deleted => Action::Removed,
            Some(there) if !there.deleted => Action::Changed,
            _ => Action::Added,
        };
        outgoing.push(Change {
            name: label(key, if r.deleted { there.unwrap_or(r) } else { r }),
            key: key.clone(),
            action,
        });
    }
    Ok(Merged {
        prefs,
        state: State {
            device: state.device.clone(),
            links,
            records,
        },
        incoming,
        outgoing,
        conflicts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SshAuth, session_actions};

    struct Pc {
        prefs: Preferences,
        state: State,
    }
    struct World {
        documents: BTreeMap<String, Document>,
        now: u64,
        next: u64,
    }
    impl World {
        fn new() -> Self {
            Self {
                documents: BTreeMap::new(),
                now: 1000,
                next: 0x9000_0000_0000_0000,
            }
        }
        fn preview(&mut self, pc: &Pc, choices: Option<&[&str]>) -> Result<Merged, String> {
            self.now += 1;
            let documents: Vec<_> = self
                .documents
                .values()
                .map(|d| parse(&serde_json::to_vec(d).unwrap()).unwrap())
                .collect();
            let choices = choices.map(|c| c.iter().map(|s| s.to_string()).collect());
            let next = &mut self.next;
            merge(
                &pc.prefs,
                &pc.state,
                &documents,
                self.now,
                || {
                    *next += 1;
                    Ok(*next)
                },
                choices.as_ref(),
            )
        }
        fn sync_with(&mut self, pc: &mut Pc, choices: Option<&[&str]>) -> Merged {
            let merged = self.preview(pc, choices).unwrap();
            pc.prefs = merged.prefs.clone();
            pc.state = serde_json::from_slice(&serde_json::to_vec(&merged.state).unwrap()).unwrap();
            self.documents.insert(
                pc.state.device.clone(),
                Document {
                    version: VERSION,
                    device: pc.state.device.clone(),
                    name: "PC".into(),
                    records: pc.state.records.clone(),
                },
            );
            merged
        }
        fn sync(&mut self, pc: &mut Pc) -> Merged {
            self.sync_with(pc, None)
        }
    }
    fn pc(device: &str, names: &[&str]) -> Pc {
        let mut prefs = Preferences::fresh();
        for (i, name) in names.iter().enumerate() {
            prefs.profiles.push(session(i as u64 + 1, name));
        }
        Pc {
            prefs,
            state: State {
                device: device.into(),
                ..Default::default()
            },
        }
    }
    fn session(id: u64, name: &str) -> Profile {
        Profile {
            id,
            name: name.into(),
            host: format!("{name}.test"),
            username: "demo".into(),
            ..Default::default()
        }
    }
    fn names(pc: &Pc) -> Vec<&str> {
        pc.prefs.profiles.iter().map(|p| p.name.as_str()).collect()
    }
    fn find<'a>(pc: &'a mut Pc, name: &str) -> &'a mut Profile {
        pc.prefs
            .profiles
            .iter_mut()
            .find(|p| p.name == name)
            .unwrap()
    }
    fn quiet(m: &Merged) -> bool {
        m.incoming.is_empty() && m.outgoing.is_empty() && m.conflicts.is_empty()
    }

    #[test]
    fn a_new_pc_receives_everything_in_order_and_then_both_stay_quiet() {
        let mut w = World::new();
        let mut a = pc("a", &["zeta", "alpha", "mid"]);
        a.prefs.font_size = 13.1;
        a.prefs.profiles[1].font_size = Some(15.3);
        let mut b = pc("b", &[]);
        let outgoing = w.sync(&mut a).outgoing;
        assert_eq!(outgoing.len(), 3 + SETTINGS.len());
        assert_eq!(outgoing[0].name, "zeta");
        assert_eq!(outgoing[2].name, "mid");
        let first = w.sync(&mut b);
        assert_eq!(names(&b), ["zeta", "alpha", "mid"]);
        assert_eq!(b.prefs.font_size, 13.1);
        assert!(first.outgoing.is_empty() && first.conflicts.is_empty());
        for _ in 0..3 {
            assert!(quiet(&w.sync(&mut a)));
            assert!(quiet(&w.sync(&mut b)));
        }
    }

    #[test]
    fn two_pcs_with_the_same_sessions_pair_without_duplicates() {
        let mut w = World::new();
        let mut a = pc("a", &["one", "two"]);
        a.prefs.profiles[0].group = "Servers".into();
        let mut b = pc("b", &["two", "one", "only-b"]);
        b.prefs.profiles[1].credential_id = "0f8fad5b-d9cb-469f-a165-70867728950e".into();
        w.sync(&mut a);
        w.sync(&mut b);
        assert_eq!(names(&b), ["two", "one", "only-b"]);
        assert_eq!(find(&mut b, "one").group, "Servers");
        w.sync(&mut a);
        assert_eq!(names(&a), ["one", "two", "only-b"]);
        assert!(quiet(&w.sync(&mut b)));
    }

    #[test]
    fn renames_edits_and_deletions_arrive_and_do_not_come_back() {
        let mut w = World::new();
        let mut a = pc("a", &["one", "two", "three"]);
        let mut b = pc("b", &[]);
        w.sync(&mut a);
        w.sync(&mut b);
        find(&mut a, "one").name = "renamed".into();
        a.prefs.profiles.retain(|p| p.name != "two");
        find(&mut b, "three").port = 2222;
        w.sync(&mut a);
        let m = w.sync(&mut b);
        assert!(m.conflicts.is_empty());
        assert_eq!(names(&b), ["renamed", "three"]);
        w.sync(&mut a);
        assert_eq!(names(&a), ["renamed", "three"]);
        assert_eq!(find(&mut a, "three").port, 2222);
        assert!(quiet(&w.sync(&mut b)));
    }

    #[test]
    fn interrupted_upload_keeps_local_edits_in_conflict_review() {
        for keep_remote in [false, true] {
            let mut w = World::new();
            let mut a = pc("a", &["one"]);
            let mut b = pc("b", &[]);
            w.sync(&mut a);
            w.sync(&mut b);
            find(&mut a, "one").name = "Studio".into();
            a.state = w.preview(&a, None).unwrap().state;
            assert!(w.preview(&a, None).unwrap().conflicts.is_empty());
            find(&mut b, "one").name = "Office".into();
            w.sync(&mut b);
            let preview = w.preview(&a, None).unwrap();
            assert_eq!(preview.conflicts.len(), 1);
            let key = [preview.conflicts[0].key.as_str()];
            w.sync_with(&mut a, Some(if keep_remote { &key } else { &[] }));
            w.sync(&mut b);
            assert_eq!(names(&a), [if keep_remote { "Office" } else { "Studio" }]);
            assert_eq!(names(&a), names(&b));
            assert!(quiet(&w.sync(&mut a)));
        }
    }

    #[test]
    fn conflicting_edits_ask_and_both_answers_converge() {
        for theirs in [false, true] {
            let mut w = World::new();
            let mut a = pc("a", &["one"]);
            let mut b = pc("b", &[]);
            w.sync(&mut a);
            w.sync(&mut b);
            find(&mut a, "one").port = 1001;
            find(&mut b, "one").port = 1002;
            w.sync(&mut a);
            let m = w.preview(&b, None).unwrap();
            assert_eq!(m.conflicts.len(), 1);
            assert!(!m.conflicts[0].theirs);
            let key = m.conflicts[0].key.clone();
            let picked = [key.as_str()];
            w.sync_with(&mut b, Some(if theirs { &picked } else { &[] }));

            w.sync(&mut a);
            let expected = if theirs { 1001 } else { 1002 };
            assert_eq!(a.prefs.profiles[0].port, expected);
            assert_eq!(b.prefs.profiles[0].port, expected);
            assert!(quiet(&w.sync(&mut b)) && quiet(&w.sync(&mut a)));
        }
    }

    #[test]
    fn an_edit_survives_a_deletion_on_the_other_pc_by_default() {
        for a_deletes in [true, false] {
            let mut w = World::new();
            let mut a = pc("a", &["one"]);
            let mut b = pc("b", &[]);
            w.sync(&mut a);
            w.sync(&mut b);
            let (gone, edited) = if a_deletes {
                (&mut a, &mut b)
            } else {
                (&mut b, &mut a)
            };
            gone.prefs.profiles.clear();
            edited.prefs.profiles[0].port = 2222;
            w.sync(&mut a);
            assert_eq!(w.sync(&mut b).conflicts.len(), 1);
            w.sync(&mut a);
            assert_eq!(a.prefs.profiles[0].port, 2222);
            assert_eq!(b.prefs.profiles[0].port, 2222);
            assert!(quiet(&w.sync(&mut b)));
        }
    }

    #[test]
    fn passwords_and_local_paths_never_leave_and_are_kept_on_update() {
        let mut w = World::new();
        let mut a = pc("a", &["one"]);
        let mut b = pc("b", &[]);
        w.sync(&mut a);
        w.sync(&mut b);
        let p = &mut a.prefs.profiles[0];
        p.credential_id = "0f8fad5b-d9cb-469f-a165-70867728950e".into();
        p.ssh.auth = SshAuth::KeyFile;
        p.ssh.key_file = r"C:\secret\key".into();
        p.logging.enabled = true;
        p.rdp.drives.insert('C');
        w.sync(&mut a);
        let text = serde_json::to_string(&w.documents["a"]).unwrap();
        assert!(!text.contains("secret") && !text.contains("0f8fad5b"));
        w.sync(&mut b);
        let p = &mut b.prefs.profiles[0];
        assert!(p.ssh.key_file.is_empty() && !p.logging.enabled && p.rdp.drives.is_empty());
        p.port = 2222;
        w.sync(&mut b);
        w.sync(&mut a);
        let p = &a.prefs.profiles[0];
        assert_eq!((p.port, p.ssh.key_file.as_str()), (2222, r"C:\secret\key"));
        assert!(p.logging.enabled && p.rdp.drives.is_empty());
    }

    #[test]
    fn saved_gateways_follow_their_session_and_a_used_gateway_is_restored() {
        let mut w = World::new();
        let mut a = pc("a", &["jump", "target"]);
        a.prefs.profiles[1].gateways = vec![Gateway::Saved { profile_id: 1 }];
        let mut b = pc("b", &["other", "more"]);
        w.sync(&mut a);
        w.sync(&mut b);
        let jump = find(&mut b, "jump").id;
        assert_ne!(jump, 1);
        assert_eq!(
            find(&mut b, "target").gateways,
            [Gateway::Saved { profile_id: jump }]
        );
        w.sync(&mut a);
        a.prefs = session_actions::remove_detaching(&a.prefs, &[1], true).unwrap();
        find(&mut b, "other").gateways = vec![Gateway::Saved { profile_id: jump }];
        w.sync(&mut a);
        w.sync(&mut b);
        w.sync(&mut a);
        assert!(names(&a).contains(&"jump") && names(&b).contains(&"jump"));
        a.prefs.validate().unwrap();
        assert!(quiet(&w.sync(&mut b)) && quiet(&w.sync(&mut a)));
    }

    #[test]
    fn ai_access_stays_local_even_with_older_sync_documents() {
        let mut w = World::new();
        let mut a = pc("a", &[]);
        let mut b = pc("b", &[]);
        a.prefs.behavior.ai_access = true;
        a.prefs.behavior.copy_on_select = true;
        w.sync(&mut a);
        assert!(a.prefs.behavior.ai_access);
        assert!(
            !serde_json::to_string(&w.documents["a"])
                .unwrap()
                .contains("ai_access")
        );
        let doc = w.documents.get_mut("a").unwrap();
        doc.records.get_mut("setting:behavior").unwrap().value["ai_access"] = Value::Bool(true);
        w.sync(&mut b);
        assert!(b.prefs.behavior.copy_on_select && !b.prefs.behavior.ai_access);
        assert!(
            !serde_json::to_string(&w.documents["b"])
                .unwrap()
                .contains("ai_access")
        );
        b.prefs.behavior.copy_on_select = false;
        w.sync(&mut b);
        w.sync(&mut a);
        assert!(a.prefs.behavior.ai_access && !a.prefs.behavior.copy_on_select);
        assert!(quiet(&w.sync(&mut b)));
    }

    #[test]
    fn rdp_permissions_follow_renames_but_never_a_new_destination() {
        let mut w = World::new();
        let mut a = pc("a", &["desktop"]);
        let mut b = pc("b", &[]);
        let p = &mut a.prefs.profiles[0];
        p.protocol = crate::Protocol::Rdp;
        p.rdp.drives.insert('C');
        p.rdp.tools_auto_connect = true;
        w.sync(&mut a);
        w.sync(&mut b);
        b.prefs.profiles[0].name = "renamed".into();
        w.sync(&mut b);
        w.sync(&mut a);
        let rdp = &a.prefs.profiles[0].rdp;
        assert!(rdp.drives.contains(&'C') && rdp.tools_auto_connect);
        b.prefs.profiles[0].rdp.tools_port = 2222;
        w.sync(&mut b);
        w.sync(&mut a);
        let rdp = &a.prefs.profiles[0].rdp;
        assert!(rdp.drives.contains(&'C') && !rdp.tools_auto_connect);
        b.prefs.profiles[0].host = "other.example".into();
        w.sync(&mut b);
        w.sync(&mut a);
        assert!(a.prefs.profiles[0].rdp.drives.is_empty());
    }

    #[test]
    fn different_settings_merge_and_device_settings_stay() {
        let mut w = World::new();
        let mut a = pc("a", &[]);
        let mut b = pc("b", &[]);
        w.sync(&mut a);
        w.sync(&mut b);
        a.prefs.font_size = 18.0;
        a.prefs.update_check = false;
        b.prefs.behavior.copy_on_select = true;
        w.sync(&mut a);
        assert!(w.sync(&mut b).conflicts.is_empty());
        w.sync(&mut a);
        for pc in [&a, &b] {
            assert_eq!(pc.prefs.font_size, 18.0);
            assert!(pc.prefs.behavior.copy_on_select);
        }
        assert!(b.prefs.update_check && !a.prefs.update_check);
        b.prefs.behavior = Default::default();
        w.sync(&mut b);
        w.sync(&mut a);
        assert!(!a.prefs.behavior.copy_on_select);
    }

    #[test]
    fn three_pcs_converge_in_any_order_and_quick_connects_stay_local() {
        let mut w = World::new();
        let mut a = pc("a", &["one"]);
        let mut b = pc("b", &["two"]);
        let mut c = pc("c", &["three"]);
        let mut quick = session(9, "quick");
        quick.temporary = true;
        c.prefs.profiles.push(quick);
        for _ in 0..2 {
            w.sync(&mut c);
            w.sync(&mut a);
            w.sync(&mut b);
        }
        w.sync(&mut c);
        for pc in [&a, &b] {
            let mut all = names(pc);
            all.sort_unstable();
            assert_eq!(all, ["one", "three", "two"]);
        }
        assert_eq!(names(&c).len(), 4);
        assert!(quiet(&w.sync(&mut a)) && quiet(&w.sync(&mut b)));
    }

    #[test]
    fn losing_the_sync_state_neither_duplicates_nor_deletes() {
        let mut w = World::new();
        let mut a = pc("a", &["one", "two"]);
        let mut b = pc("b", &[]);
        w.sync(&mut a);
        w.sync(&mut b);
        b.state = State {
            device: "b2".into(),
            ..Default::default()
        };
        assert!(quiet(&w.sync(&mut b)));
        assert!(quiet(&w.sync(&mut a)));
        assert_eq!(names(&a), names(&b));
    }

    #[test]
    fn unreadable_newer_or_forged_data_stops_without_a_result() {
        let mut w = World::new();
        let mut a = pc("a", &["one"]);
        w.sync(&mut a);
        let mut newer = w.documents["a"].clone();
        newer.version = 2;
        assert!(parse(&serde_json::to_vec(&newer).unwrap()).is_err());
        let mut forged = w.documents["a"].clone();
        for r in forged.records.values_mut() {
            r.stamp = u64::MAX;
        }
        assert!(parse(&serde_json::to_vec(&forged).unwrap()).is_err());
        let key = session_key(a.state.links[&1]);
        let record = w
            .documents
            .get_mut("a")
            .unwrap()
            .records
            .get_mut(&key)
            .unwrap();
        record.value["protocol"] = "Future".into();
        assert!(w.preview(&pc("b", &[]), None).is_err());
    }
}
