use crate::{
    credentials::{self, Secret, StorageIdentity, Target},
    ssh_gateways::{gateway_credential_owner, tools_credential_owner},
};
use aes_gcm::{AeadInOut, Aes256Gcm, KeyInit};
use argon2::{Algorithm, Argon2, Params, Version};
use yuuterm_core::{Gateway, Profile, Protocol, SshAuth, config::Preferences, session_transfer};
use zeroize::Zeroizing;

// v1 and v2: magic/version, random salt, random nonce, ciphertext and 16-byte tag.
// The fixed format determines the KDF cost. Untrusted files cannot increase it.
const LEGACY: &[u8; 8] = b"YUUTERM\x01";
const MAGIC: &[u8; 8] = b"YUUTERM\x02";
const SYNC: &[u8; 8] = b"YUUSYNC\x01";
const HEADER: usize = MAGIC.len() + 16 + 12;
const TAG: usize = 16;
pub const MAX_FILE: usize = 20 * 1024 * 1024;
const INVALID: &str = "Invalid or unsupported YuuTerm backup";
const AUTH_FAILED: &str = "Incorrect passphrase or damaged backup";

fn cipher(passphrase: &Secret, salt: &[u8]) -> Result<Aes256Gcm, String> {
    // RFC 9106, second recommended Argon2id profile.
    let params = Params::new(65536, 3, 4, Some(32)).map_err(|_| "Invalid backup parameters")?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(
            passphrase.expose_for_authentication().as_bytes(),
            salt,
            &mut *key,
        )
        .map_err(|_| "Cannot derive backup key")?;
    Ok(Aes256Gcm::new((&*key).into()))
}

fn seal(data: Zeroizing<Vec<u8>>, passphrase: &Secret) -> Result<Vec<u8>, String> {
    seal_version(data, passphrase, MAGIC)
}
fn seal_version(
    mut data: Zeroizing<Vec<u8>>,
    passphrase: &Secret,
    magic: &[u8; 8],
) -> Result<Vec<u8>, String> {
    if data.len() > MAX_FILE - HEADER - TAG {
        return Err("Backup exceeds 20 MiB".into());
    }
    let mut header = [0u8; HEADER];
    header[..8].copy_from_slice(magic);
    getrandom::fill(&mut header[8..]).map_err(|_| "Cannot generate backup randomness")?;
    let nonce: &[u8; 12] = header[24..].try_into().unwrap();
    cipher(passphrase, &header[8..24])?
        .encrypt_in_place(nonce.into(), &header, &mut *data)
        .map_err(|_| "Cannot encrypt backup")?;
    Ok([header.as_slice(), data.as_slice()].concat())
}

pub fn has_header(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC) || bytes.starts_with(LEGACY)
}

pub fn check_file(bytes: &[u8]) -> Result<(), String> {
    if !(HEADER + TAG..=MAX_FILE).contains(&bytes.len()) || !has_header(bytes) {
        return Err(INVALID.into());
    }
    Ok(())
}

pub fn seal_sync(data: Vec<u8>, passphrase: &Secret) -> Result<Vec<u8>, String> {
    seal_version(Zeroizing::new(data), passphrase, SYNC)
}
pub fn open_sync(bytes: &[u8], passphrase: &Secret) -> Result<Zeroizing<Vec<u8>>, String> {
    if !(HEADER + TAG..=MAX_FILE).contains(&bytes.len()) || !bytes.starts_with(SYNC) {
        return Err("Not a supported YuuTerm sync file".into());
    }
    unseal(bytes, passphrase)
}

pub struct Contents {
    pub profiles: Vec<Profile>,
    pub passwords: Passwords,
    pub settings: Option<Preferences>,
}

fn unseal(bytes: &[u8], passphrase: &Secret) -> Result<Zeroizing<Vec<u8>>, String> {
    let (header, payload) = bytes.split_at(HEADER);
    let nonce: &[u8; 12] = header[24..].try_into().unwrap();
    let mut data = Zeroizing::new(payload.to_vec());
    cipher(passphrase, &header[8..24])?
        .decrypt_in_place(nonce.into(), header, &mut *data)
        .map_err(|_| AUTH_FAILED)?;
    Ok(data)
}

pub fn open(bytes: &[u8], passphrase: &Secret) -> Result<Contents, String> {
    check_file(bytes)?;
    decode_version(&unseal(bytes, passphrase)?, bytes.starts_with(MAGIC))
}

// Fixed order: one slot per session followed by its gateway slots. The normal
// metadata exporter resolves saved hops into manual copies and strips all IDs
// used for password storage. Never look up a credential from incoming metadata.
struct Entry {
    profile: usize,
    slot: Slot,
    account: String,
    password: Secret,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Session,
    Gateway(usize),
    Tools,
}

pub struct Passwords(Vec<Entry>);
impl Passwords {
    pub fn len(&self) -> usize {
        self.0.len()
    }
}

fn eligible(p: &Profile) -> bool {
    matches!(p.protocol, Protocol::Rdp | Protocol::Vnc)
        || (p.protocol == Protocol::Ssh && p.ssh.auth == SshAuth::Password)
}

fn field(data: &mut Vec<u8>, bytes: &[u8]) {
    data.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    data.extend_from_slice(bytes);
}

type Login = (String, Secret);

fn valid_login(profile: Option<&Profile>, account: &str, password: &[u8]) -> bool {
    let password_only = profile.is_some_and(|p| {
        p.protocol == Protocol::Vnc && p.vnc.auth == yuuterm_core::vnc::VncAuth::Vnc
    });
    account.len() <= 256
        && !account.chars().any(char::is_control)
        && !password.contains(&0)
        && (!password_only || (password.is_ascii() && password.len() <= 8 && account.is_empty()))
}

fn encode(
    prefs: &Preferences,
    load: impl Fn(&Profile) -> Result<Option<Login>, String>,
) -> Result<(Zeroizing<Vec<u8>>, usize), String> {
    let metadata = if prefs.profiles.iter().any(|p| !p.temporary) {
        let bytes = session_transfer::export(prefs)?;
        session_transfer::parse(&bytes)?;
        bytes
    } else {
        Vec::new()
    };
    let mut settings = prefs.clone();
    settings.profiles.clear();
    settings.behavior.ai_access = false;
    settings.validate()?;
    let settings = Zeroizing::new(serde_json::to_vec(&settings).map_err(|_| INVALID)?);
    if settings.len() > session_transfer::MAX_BYTES {
        return Err("Backup settings exceed 1 MiB".into());
    }
    // Reserve before writing secrets so growing the buffer leaves no old copy.
    let slots: usize = prefs.profiles.iter().map(|p| 2 + p.gateways.len()).sum();
    let mut data = Zeroizing::new(Vec::with_capacity(
        8 + settings.len() + metadata.len() + slots * (2560 + 256 + 8) + TAG,
    ));
    field(&mut data, &settings);
    field(&mut data, &metadata);
    let mut count = 0;
    let mut write = |profile: Option<&Profile>| -> Result<(), String> {
        let saved =
            if let Some(profile) = profile.filter(|p| eligible(p) && !p.credential_id.is_empty()) {
                load(profile).map_err(|_| "Cannot read saved login")?
            } else {
                None
            };
        if let Some((account, secret)) = saved {
            let bytes = secret.expose_for_authentication().as_bytes();
            if !valid_login(profile, &account, bytes) {
                return Err("Invalid saved login".into());
            }
            field(&mut data, bytes);
            field(&mut data, account.as_bytes());
            count += 1;
        } else {
            field(&mut data, &[]);
        }
        Ok(())
    };
    for p in prefs.profiles.iter().filter(|p| !p.temporary) {
        write(Some(p)).map_err(|e| format!("{e} for session “{}”", p.name))?;
        for resolved in yuuterm_core::resolve_gateways(p, &prefs.profiles)? {
            let result = if let Some(id) = resolved.source_profile_id {
                let source = prefs.profiles.iter().find(|p| p.id == id).ok_or(INVALID)?;
                write(Some(source))
            } else if resolved.hop.auth == SshAuth::Password {
                write(Some(&gateway_credential_owner(
                    p,
                    resolved.index,
                    &resolved.hop,
                )))
            } else {
                write(None)
            };
            result.map_err(|e| {
                format!(
                    "{e} for gateway {} of session “{}”",
                    resolved.index + 1,
                    p.name
                )
            })?;
        }
        if let Some(tools) = tools_credential_owner(p) {
            write(Some(&tools))
                .map_err(|e| format!("{e} for remote tools of session “{}”", p.name))?;
        }
    }
    Ok((data, count))
}

pub fn export(prefs: &Preferences, passphrase: &Secret) -> Result<(Vec<u8>, usize), String> {
    let (data, count) = encode(prefs, |p| {
        let Some(target) = Target::saved_for(p)? else {
            return Ok(None);
        };
        credentials::load(&target)
    })?;
    Ok((seal(data, passphrase)?, count))
}

#[cfg(feature = "capture")]
pub fn preview_fixture(mut prefs: Preferences) -> Result<Contents, String> {
    let first = prefs.profiles.first_mut().ok_or(INVALID)?;
    first.ssh.auth = SshAuth::Password;
    first.credential_id = StorageIdentity::fresh()?.as_local_metadata().into();
    let (data, _) = encode(&prefs, |p| {
        Ok(Some((
            p.username.clone(),
            Secret::new(b"fixture".to_vec())?,
        )))
    })?;
    decode_version(&data, true)
}

fn read_field<'a>(input: &mut &'a [u8], max: usize) -> Result<&'a [u8], String> {
    let (len, rest) = input.split_at_checked(4).ok_or(INVALID)?;
    let len = u32::from_le_bytes(len.try_into().unwrap()) as usize;
    if len > max {
        return Err(INVALID.into());
    }
    let (bytes, rest) = rest.split_at_checked(len).ok_or(INVALID)?;
    *input = rest;
    Ok(bytes)
}

fn decode_version(mut data: &[u8], v2: bool) -> Result<Contents, String> {
    let settings = if v2 {
        let prefs: Preferences =
            serde_json::from_slice(read_field(&mut data, session_transfer::MAX_BYTES)?)
                .map_err(|_| INVALID)?;
        if !prefs.profiles.is_empty() {
            return Err(INVALID.into());
        }
        prefs.validate().map_err(|_| INVALID)?;
        Some(prefs)
    } else {
        None
    };
    let metadata = read_field(&mut data, session_transfer::MAX_BYTES)?;
    let profiles = if v2 && metadata.is_empty() {
        Vec::new()
    } else {
        session_transfer::parse(metadata).map_err(|_| INVALID)?
    };
    let mut entries = Vec::new();
    for (profile, p) in profiles.iter().enumerate() {
        if p.temporary {
            return Err(INVALID.into());
        }
        let tools = tools_credential_owner(p).map(|_| Slot::Tools);
        for slot in std::iter::once(Slot::Session)
            .chain((0..p.gateways.len()).map(Slot::Gateway))
            .chain(tools)
        {
            let bytes = read_field(&mut data, 2560)?;
            if bytes.is_empty() {
                continue;
            }
            let allowed = match slot {
                Slot::Session => eligible(p),
                Slot::Tools => true,
                Slot::Gateway(i) => {
                    matches!(&p.gateways[i],Gateway::Manual(h) if h.auth == SshAuth::Password)
                }
            };
            let account = std::str::from_utf8(read_field(&mut data, 256)?).map_err(|_| INVALID)?;
            if !allowed || !valid_login((slot == Slot::Session).then_some(p), account, bytes) {
                return Err(INVALID.into());
            }
            entries.push(Entry {
                profile,
                slot,
                account: account.to_owned(),
                password: Secret::new(bytes.to_vec()).map_err(|_| INVALID)?,
            });
        }
    }
    if !data.is_empty() {
        return Err(INVALID.into());
    }
    Ok(Contents {
        profiles,
        passwords: Passwords(entries),
        settings,
    })
}

pub fn restore(
    current: &Preferences,
    incoming: &[Profile],
    passwords: &Passwords,
) -> Result<Preferences, String> {
    restore_with(
        current,
        incoming,
        passwords,
        credentials::store,
        credentials::forget,
        yuuterm_core::config::save,
    )
}

fn restore_with(
    current: &Preferences,
    incoming: &[Profile],
    passwords: &Passwords,
    store: impl Fn(&Target, &str, &Secret) -> Result<(), String>,
    forget: impl Fn(&Target) -> Result<(), String>,
    save: impl FnOnce(&Preferences) -> Result<(), String>,
) -> Result<Preferences, String> {
    let mut candidate = if incoming.is_empty() {
        current.clone()
    } else {
        session_transfer::restore_copies(current, incoming)?
    };
    let added = &mut candidate.profiles[current.profiles.len()..];
    let mut writes = Vec::with_capacity(passwords.len());
    for entry in &passwords.0 {
        let p = added.get_mut(entry.profile).ok_or(INVALID)?;
        let identity = StorageIdentity::fresh()?;
        let target = match entry.slot {
            Slot::Session if eligible(p) => {
                let target = Target::for_profile(p, &identity)?;
                p.credential_id = identity.as_local_metadata().to_owned();
                target
            }
            Slot::Tools => {
                let owner = tools_credential_owner(p).ok_or(INVALID)?;
                let target = Target::for_profile(&owner, &identity)?;
                p.rdp.tools_credential_id = identity.as_local_metadata().to_owned();
                target
            }
            Slot::Gateway(index) => {
                let Some(Gateway::Manual(hop)) = p.gateways.get(index) else {
                    return Err(INVALID.into());
                };
                if hop.auth != SshAuth::Password {
                    return Err(INVALID.into());
                }
                let owner = gateway_credential_owner(p, index, hop);
                let target = Target::for_profile(&owner, &identity)?;
                let Gateway::Manual(hop) = &mut p.gateways[index] else {
                    unreachable!()
                };
                hop.credential_id = identity.as_local_metadata().to_owned();
                target
            }
            _ => return Err(INVALID.into()),
        };
        writes.push((target, entry));
    }
    candidate.validate()?;
    let mut written = 0;
    let result = writes
        .iter()
        .try_for_each(|(target, entry)| {
            store(target, &entry.account, &entry.password)?;
            written += 1;
            Ok(())
        })
        .and_then(|()| save(&candidate));
    if let Err(e) = result {
        let mut failed = false;
        for (target, _) in writes[..written].iter().rev() {
            failed |= forget(target).is_err();
        }
        if failed {
            return Err("Import failed. Some new Windows credentials could not be removed.".into());
        }
        return Err(e);
    }
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn decode(data: &[u8]) -> Result<(Vec<Profile>, Passwords), String> {
        let c = decode_version(data, true)?;
        Ok((c.profiles, c.passwords))
    }
    use std::cell::Cell;
    use yuuterm_core::ManualGateway;

    fn secret(value: &str) -> Secret {
        Secret::new(value.as_bytes().to_vec()).unwrap()
    }
    fn fixture() -> Preferences {
        let mut prefs = Preferences::fresh();
        let mut ssh = Profile {
            id: 21,
            name: "Jump".into(),
            protocol: Protocol::Ssh,
            host: "jump.example.test".into(),
            username: "demo".into(),
            credential_id: StorageIdentity::fresh().unwrap().as_local_metadata().into(),
            ..Default::default()
        };
        ssh.ssh.auth = SshAuth::Password;
        let mut rdp = Profile {
            id: 22,
            name: "Office".into(),
            protocol: Protocol::Rdp,
            host: "office.example.test".into(),
            port: 3389,
            username: "demo".into(),
            credential_id: StorageIdentity::fresh().unwrap().as_local_metadata().into(),
            gateways: vec![
                Gateway::Saved { profile_id: ssh.id },
                Gateway::Manual(ManualGateway {
                    host: "manual.example.test".into(),
                    username: "second".into(),
                    auth: SshAuth::Password,
                    credential_id: StorageIdentity::fresh().unwrap().as_local_metadata().into(),
                    ..Default::default()
                }),
            ],
            ..Default::default()
        };
        rdp.logging.enabled = true;
        let mut key = ssh.clone();
        key.id = 23;
        key.name = "Key".into();
        key.ssh.auth = SshAuth::KeyFile;
        key.ssh.key_file = "C:\\fixture\\key".into();
        let mut vnc = ssh.clone();
        vnc.id = 24;
        vnc.name = "Desktop".into();
        vnc.protocol = Protocol::Vnc;
        vnc.vnc.auth = yuuterm_core::vnc::VncAuth::Vnc;
        let mut quick = ssh.clone();
        quick.id = 25;
        quick.temporary = true;
        prefs.profiles = vec![ssh, rdp, key, vnc, quick];
        prefs
    }
    fn login(profile: &Profile) -> Result<Option<Login>, String> {
        assert!(!profile.temporary && profile.ssh.auth != SshAuth::KeyFile);
        let account = if profile.protocol == Protocol::Vnc {
            String::new()
        } else {
            profile.username.clone()
        };
        Ok(Some((
            account,
            secret(if profile.protocol == Protocol::Vnc {
                "demo"
            } else {
                "synthetic-密碼-🔐"
            }),
        )))
    }
    #[test]
    fn export_reports_the_affected_session_without_exposing_login_data() {
        let prefs = fixture();
        for (account, password) in [
            ("", "123456789"),
            ("", "密碼"),
            ("user", "short"),
            ("", "a\0b"),
        ] {
            let result = encode(&prefs, |p| {
                if p.protocol == Protocol::Vnc {
                    Ok(Some((account.into(), secret(password))))
                } else {
                    login(p)
                }
            });
            assert_eq!(
                result.err().as_deref(),
                Some("Invalid saved login for session “Desktop”")
            );
        }
        let result = encode(&prefs, |p| {
            if p.username == "second" {
                Err("internal detail".into())
            } else {
                login(p)
            }
        });
        assert_eq!(
            result.err().as_deref(),
            Some("Cannot read saved login for gateway 2 of session “Office”")
        );
    }

    #[test]
    fn encrypted_roundtrip_rejects_wrong_passphrase_and_modified_data() {
        let prefs = fixture();
        let (data, count) = encode(&prefs, login).unwrap();
        assert_eq!(count, 5);
        let pass = secret("fictional backup phrase");
        let mut bytes = seal(data, &pass).unwrap();
        for marker in [
            "office.example.test",
            "synthetic-密碼-🔐",
            "fictional backup phrase",
        ] {
            assert!(!bytes.windows(marker.len()).any(|w| w == marker.as_bytes()));
        }
        let Contents {
            profiles,
            passwords,
            settings,
        } = open(&bytes, &pass).unwrap();
        assert_eq!(settings.unwrap().font_size, prefs.font_size);
        assert_eq!(profiles.len(), 4);
        assert_eq!(passwords.len(), count);
        assert!(passwords.0[1].password.expose_for_authentication() == "synthetic-密碼-🔐");
        assert!(
            profiles
                .iter()
                .all(|p| p.credential_id.is_empty() && !p.logging.enabled)
        );
        assert!(matches!(open(&bytes,&secret("different phrase")),Err(e) if e==AUTH_FAILED));
        bytes[HEADER] ^= 1;
        assert!(matches!(open(&bytes,&pass),Err(e) if e==AUTH_FAILED));
        bytes[7] = 3;
        assert!(check_file(&bytes).is_err());
    }
    #[test]
    fn restore_keeps_passwords_aligned_with_fresh_copies_and_gateways() {
        let prefs = fixture();
        let (data, _) = encode(&prefs, login).unwrap();
        let (profiles, passwords) = decode(&data).unwrap();
        assert!(matches!(profiles[1].gateways[0], Gateway::Manual(_)));
        assert_eq!(passwords.0[2].slot, Slot::Gateway(0));
        assert_eq!(passwords.0[3].slot, Slot::Gateway(1));
        assert_eq!(passwords.0[3].account, "second");
        let writes = Cell::new(0);
        let saved = restore_with(
            &prefs,
            &profiles,
            &passwords,
            |_, _, _| {
                writes.set(writes.get() + 1);
                Ok(())
            },
            |_| panic!(),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(writes.get(), 5);
        let added = &saved.profiles[prefs.profiles.len()..];
        assert_eq!(added.len(), 4);
        assert_ne!(added[0].name, profiles[0].name);
        assert_eq!(
            saved.profiles[0].credential_id,
            prefs.profiles[0].credential_id
        );
        assert_ne!(added[0].credential_id, prefs.profiles[0].credential_id);
        assert!(added[2].credential_id.is_empty());
        let mut ids = std::collections::HashSet::new();
        for p in added {
            for hop in &p.gateways {
                let Gateway::Manual(g) = hop else { panic!() };
                assert!(!g.credential_id.is_empty() && ids.insert(&g.credential_id));
            }
            if !p.credential_id.is_empty() {
                assert!(ids.insert(&p.credential_id));
            }
        }
        assert_eq!(ids.len(), 5);
        let standard = session_transfer::export(&saved).unwrap();
        assert!(!String::from_utf8_lossy(&standard).contains("credential_id"));
        assert!(!String::from_utf8_lossy(&standard).contains("synthetic-"));
    }
    #[test]
    fn a_separate_tools_login_moves_with_the_backup_and_others_keep_the_old_layout() {
        let mut prefs = fixture();
        let (before, count) = encode(&prefs, login).unwrap();
        let rdp = &mut prefs.profiles[1];
        rdp.rdp.tools_username = "tools-admin".into();
        rdp.rdp.tools_credential_id = StorageIdentity::fresh().unwrap().as_local_metadata().into();
        let (data, with_tools) = encode(&prefs, login).unwrap();
        assert_eq!(with_tools, count + 1);
        let (profiles, passwords) = decode(&data).unwrap();
        assert!(profiles[1].rdp.tools_credential_id.is_empty());
        let entry = &passwords.0[4];
        assert_eq!((entry.profile, entry.slot), (1, Slot::Tools));
        assert_eq!(entry.account, "tools-admin");
        assert_eq!(passwords.0[5].slot, Slot::Session);
        let accounts = std::cell::RefCell::new(Vec::new());
        let saved = restore_with(
            &Preferences::fresh(),
            &profiles,
            &passwords,
            |_, account, _| {
                accounts.borrow_mut().push(account.to_owned());
                Ok(())
            },
            |_| panic!(),
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(accounts.borrow()[4], "tools-admin");
        let restored = &saved.profiles[1];
        assert!(!restored.rdp.tools_credential_id.is_empty());
        assert_ne!(restored.rdp.tools_credential_id, restored.credential_id);
        assert_ne!(
            restored.rdp.tools_credential_id,
            prefs.profiles[1].rdp.tools_credential_id
        );
        assert_eq!(decode(&before).unwrap().1.len(), count);
    }
    #[test]
    fn partial_writes_and_failed_settings_save_rollback_new_entries() {
        let (data, _) = encode(&fixture(), login).unwrap();
        let (profiles, passwords) = decode(&data).unwrap();
        for fail_at in [2, 5] {
            let count = Cell::new(0);
            let restored = restore_with(
                &Preferences::fresh(),
                &profiles,
                &passwords,
                |_, _, _| {
                    if count.get() == fail_at {
                        return Err("write".into());
                    }
                    count.set(count.get() + 1);
                    Ok(())
                },
                |_| {
                    count.set(count.get() - 1);
                    Ok(())
                },
                |_| Err("save".into()),
            );
            assert_eq!(
                restored.err().as_deref(),
                Some(if fail_at == 2 { "write" } else { "save" })
            );
            assert_eq!(count.get(), 0);
        }
    }
    #[test]
    #[ignore = "Uses fresh disposable targets in Windows Credential Manager"]
    fn windows_backup_roundtrip_cleans_up_only_its_new_identities() {
        let (data, _) = encode(&fixture(), login).unwrap();
        let (profiles, passwords) = decode(&data).unwrap();
        let pass = secret("temporary roundtrip phrase");
        let mut output = None;
        // Force the normal rollback path instead of touching the settings file.
        let error = restore_with(
            &Preferences::fresh(),
            &profiles,
            &passwords,
            |target, account, password| {
                if credentials::load(target)?.is_some() {
                    return Err("Unexpected occupied test identity".into());
                }
                credentials::store(target, account, password)
            },
            |target| {
                credentials::forget(target)?;
                if credentials::load(target)?.is_some() {
                    return Err("Test target was not removed".into());
                }
                Ok(())
            },
            |prefs| {
                output = Some(export(prefs, &pass)?);
                Err("fixture cleanup".into())
            },
        );
        assert_eq!(error.err().as_deref(), Some("fixture cleanup"));
        let (bytes, count) = output.unwrap();
        assert_eq!(count, passwords.len());
        let Contents {
            profiles: copies,
            passwords: restored,
            ..
        } = open(&bytes, &pass).unwrap();
        assert_eq!(copies.len(), profiles.len());
        assert_eq!(restored.len(), count);
        for (original, copy) in passwords.0.iter().zip(restored.0) {
            assert_eq!(original.profile, copy.profile);
            assert_eq!(original.slot, copy.slot);
            assert_eq!(original.account, copy.account);
            assert!(
                original.password.expose_for_authentication()
                    == copy.password.expose_for_authentication()
            );
        }
    }

    #[test]
    fn rejects_invalid_lengths_truncation_trailing_data_and_ineligible_secrets() {
        let (mut data, count) = encode(&fixture(), |_| Ok(None)).unwrap();
        assert_eq!(count, 0);
        assert!(decode(&data).unwrap().1.0.is_empty());
        assert!(decode(&data[..data.len() - 1]).is_err());
        data.push(0);
        assert!(decode(&data).is_err());
        assert!(decode(&u32::MAX.to_le_bytes()).is_err());
        let mut prefs = fixture();
        prefs.profiles = vec![prefs.profiles[2].clone()];
        let mut forged = Vec::new();
        field(&mut forged, &session_transfer::export(&prefs).unwrap());
        field(&mut forged, b"fixture");
        field(&mut forged, b"demo");
        assert!(decode_version(&forged, false).is_err());

        let mut invalid = Vec::new();
        field(&mut invalid, &serde_json::to_vec(&fixture()).unwrap());
        field(&mut invalid, &[]);
        assert!(decode_version(&invalid, true).is_err());
    }

    #[test]
    fn encrypted_settings_and_both_command_lists_roundtrip_without_sessions() {
        use yuuterm_core::config::{CommandCategory, CommandItem, CommandMode};
        let mut prefs = Preferences::fresh();
        prefs.scrollback_lines = 100_000;
        prefs.behavior.command_notice_secs = 15;
        prefs.behavior.ai_access = true;
        prefs.ssh_commands = vec![CommandCategory {
            name: "Tools".into(),
            hidden: false,
            items: vec![CommandItem::Custom {
                label: "Check".into(),
                command: "echo synthetic-check".into(),
                mode: CommandMode::Confirm,
            }],
        }];
        prefs.rdp_commands = prefs.ssh_commands.clone();
        let pass = secret("fictional backup phrase");
        let (bytes, n) = export(&prefs, &pass).unwrap();
        assert_eq!(n, 0);
        assert!(!bytes.windows(15).any(|s| s == b"synthetic-check"));
        let c = open(&bytes, &pass).unwrap();
        assert!(c.profiles.is_empty());
        let settings = c.settings.unwrap();
        assert!(settings.profiles.is_empty());
        assert_eq!(settings.ssh_commands, prefs.ssh_commands);
        assert_eq!(settings.rdp_commands, prefs.rdp_commands);
        prefs.behavior.ai_access = false;
        assert_eq!(settings.behavior, prefs.behavior);
        assert_eq!(settings.scrollback_lines, 100_000);
    }
    #[test]
    fn old_encrypted_backups_do_not_replace_settings() {
        let (data, n) = encode(&fixture(), login).unwrap();
        let mut payload = &data[..];
        read_field(&mut payload, session_transfer::MAX_BYTES).unwrap();
        let pass = secret("fictional backup phrase");
        let bytes = seal_version(Zeroizing::new(payload.to_vec()), &pass, LEGACY).unwrap();
        let restored = open(&bytes, &pass).unwrap();
        assert!(restored.settings.is_none());
        assert_eq!(restored.passwords.len(), n);
        assert_eq!(restored.profiles.len(), 4);
    }
}
