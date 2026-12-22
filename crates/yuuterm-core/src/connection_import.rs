use crate::{
    Profile, Protocol,
    mobaxterm::{Import, Skipped},
};
use quick_xml::{Reader, XmlVersion, events::Event};
use std::collections::BTreeMap;

fn normalized(value: &str) -> String {
    value
        .trim()
        .replace([' ', '_', '-'], "")
        .to_ascii_lowercase()
}

#[derive(Default)]
struct Connection {
    name: String,
    host: String,
    kind: String,
    port: String,
    user: String,
    domain: String,
    group: String,
}

impl Connection {
    fn profile(self) -> Result<Profile, &'static str> {
        let protocol = match normalized(&self.kind).as_str() {
            "ssh" | "ssh;ssh" | "ssh2" | "sshconnection" | "royalsshconnection"
            | "terminal(ssh)" => Protocol::Ssh,
            "rdp"
            | "rds"
            | "remotedesktop"
            | "remotedesktopconnection"
            | "royalrdsconnection"
            | "royalrdpconnection" => Protocol::Rdp,
            "vnc" | "vncconnection" | "royalvncconnection" => Protocol::Vnc,
            "telnet"
            | "telnet;telnet"
            | "telnetconnection"
            | "royaltelnetconnection"
            | "terminal(telnet)" => Protocol::Telnet,
            _ => return Err("Unsupported connection type"),
        };
        let host = self.host.trim();
        if host.contains(['@', '/', '\\', '?', '#'])
            || (host.contains(':') && host.parse::<std::net::Ipv6Addr>().is_err())
        {
            return Err("Expected a host name or IP address without credentials or port");
        }
        let port = match self.port.trim() {
            "" => protocol.default_port(),
            value => value.parse().map_err(|_| "Invalid connection port")?,
        };
        let username = if protocol == Protocol::Vnc {
            String::new()
        } else if protocol == Protocol::Rdp
            && !self.domain.is_empty()
            && !self.user.is_empty()
            && !self.user.contains(['\\', '@'])
        {
            format!("{}\\{}", self.domain, self.user)
        } else {
            self.user
        };
        let profile = Profile {
            name: self.name.trim().into(),
            host: host.into(),
            port,
            protocol,
            username,
            group: self.group,
            ..Default::default()
        };
        profile.validate()?;
        Ok(profile)
    }
}

fn add(result: &mut Import, line: usize, connection: Connection) -> Result<(), String> {
    let count = result.profiles.len() + result.skipped.len();
    if count >= 1000 {
        return Err("Session import exceeds 1000 entries".into());
    }
    match connection.profile() {
        Ok(mut profile) => {
            profile.id = count as u64 + 1;
            result.profiles.push(profile);
        }
        Err(reason) => result.skipped.push(Skipped { line, reason }),
    }
    Ok(())
}

pub fn royal(text: &str) -> Result<Import, String> {
    let mut result = Import {
        format: "Royal TS",
        profiles: vec![],
        skipped: vec![],
    };
    let header = text.trim_start().lines().next().unwrap_or_default();
    let delimiter = header
        .bytes()
        .find(|c| matches!(c, b',' | b';' | b'\t'))
        .ok_or("Missing CSV delimiter")?;
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .from_reader(text.as_bytes());
    let columns: Vec<_> = reader
        .headers()
        .map_err(|_| "Invalid CSV headers")?
        .iter()
        .map(normalized)
        .collect();
    let find = |names: &[&str]| {
        names
            .iter()
            .find_map(|name| columns.iter().position(|c| c == name))
    };
    let name = find(&["name", "displayname", "objectname"]);
    let object = find(&["objecttype", "objecttypename", "type"]);
    let connection = find(&["connectiontype", "protocol"]);
    let host = find(&["uri", "computername", "hostname", "host", "address"]);
    if name.is_none() || (object.is_none() && connection.is_none()) || host.is_none() {
        return Err("Export Royal TS CSV with headers for Name, ObjectType and URI".into());
    }
    let port = find(&["port", "portnumber"]);
    let user = find(&["username", "credentialusername"]);
    let domain = find(&["domain"]);
    let folder = find(&["folderpath", "folder", "parentpath", "path", "group"]);
    for row in reader.records() {
        let row = row.map_err(|_| "Invalid Royal TS CSV row or column count")?;
        let get = |index: Option<usize>| index.and_then(|i| row.get(i)).unwrap_or_default().trim();
        let kind = match normalized(get(object)).as_str() {
            "" | "royalsshconnection" | "terminal" if !get(connection).is_empty() => {
                get(connection)
            }
            _ => get(object),
        };
        add(
            &mut result,
            row.position().unwrap().line() as usize,
            Connection {
                name: get(name).into(),
                kind: kind.into(),
                host: get(host).into(),
                user: get(user).into(),
                domain: get(domain).into(),
                port: get(port).into(),
                group: get(folder)
                    .split(['\\', '/'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" / "),
            },
        )?;
    }
    if result.profiles.is_empty() && result.skipped.is_empty() {
        return Err("Empty Royal TS CSV".into());
    }
    Ok(result)
}

pub fn mremote(text: &str) -> Result<Import, String> {
    const INVALID: &str = "Invalid mRemoteNG connections XML";
    let mut result = Import {
        format: "mRemoteNG",
        profiles: vec![],
        skipped: vec![],
    };
    let mut reader = Reader::from_str(text);
    reader.config_mut().expand_empty_elements = true;
    let mut stack: Vec<Connection> = Vec::new();
    let mut closed = false;
    let mut leaf = false;
    let mut line = 1;
    loop {
        let pos = reader.buffer_position() as usize;
        let event = reader.read_event().map_err(|_| INVALID)?;
        let start = line;
        line += text.as_bytes()[pos..reader.buffer_position() as usize]
            .iter()
            .filter(|&&b| b == b'\n')
            .count();
        match event {
            Event::Start(node) => {
                if closed || leaf || stack.len() > 32 {
                    return Err(INVALID.into());
                }
                let mut fields = BTreeMap::new();
                for attr in node.attributes().take(513) {
                    let attr = attr.map_err(|_| INVALID)?;
                    if fields.len() >= 512 {
                        return Err(INVALID.into());
                    }
                    let value = attr
                        .normalized_value(XmlVersion::Implicit1_0)
                        .map_err(|_| INVALID)?;
                    fields.insert(attr.key.as_ref().to_owned(), value);
                }
                let get = |key: &str| fields.get(key).map(|s| s.as_ref()).unwrap_or("");
                if stack.is_empty() {
                    if node.local_name().as_ref() != "Connections" {
                        return Err(INVALID.into());
                    }
                    if matches!(
                        get("FullFileEncryption").to_ascii_lowercase().as_str(),
                        "true" | "1"
                    ) {
                        return Err("Export mRemoteNG XML without full-file encryption".into());
                    }
                    stack.push(Connection::default());
                    continue;
                }
                if node.local_name().as_ref() != "Node" {
                    return Err(INVALID.into());
                }
                let parent = stack.last().unwrap();
                let inherited = |key: &str, fallback: &String| {
                    if get(&format!("Inherit{key}")).eq_ignore_ascii_case("true") {
                        fallback.clone()
                    } else {
                        get(key).to_owned()
                    }
                };
                let mut connection = Connection {
                    name: get("Name").into(),
                    host: get("Hostname").into(),
                    kind: inherited("Protocol", &parent.kind),
                    port: inherited("Port", &parent.port),
                    user: inherited("Username", &parent.user),
                    domain: inherited("Domain", &parent.domain),
                    group: parent.group.clone(),
                };
                match get("Type") {
                    "Container" => {
                        if connection.group.len() + connection.name.len() > 1024
                            || connection.user.len()
                                + connection.domain.len()
                                + connection.kind.len()
                                + connection.port.len()
                                > 1024
                        {
                            return Err("Oversized mRemoteNG folder metadata".into());
                        }
                        if !connection.group.is_empty() {
                            connection.group.push_str(" / ");
                        }
                        connection.group.push_str(connection.name.trim());
                        stack.push(connection);
                    }
                    "Connection" => {
                        add(&mut result, start, connection)?;
                        leaf = true;
                    }
                    _ => return Err(INVALID.into()),
                }
            }
            Event::End(_) if leaf => leaf = false,
            Event::End(_) => {
                stack.pop().ok_or(INVALID)?;
                closed = stack.is_empty();
            }
            Event::Decl(_) if stack.is_empty() && !closed => {}
            Event::Comment(_) => {}
            Event::Text(t) if t.as_ref().trim().is_empty() => {}
            Event::Eof if closed && (!result.profiles.is_empty() || !result.skipped.is_empty()) => {
                return Ok(result);
            }
            _ => return Err(INVALID.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Protocol,
        config::Preferences,
        session_transfer::{merge, parse_import},
    };

    #[test]
    fn external_sessions_are_metadata_only_and_repeatable() {
        for (format, bytes) in [
            (
                "Royal TS",
                include_bytes!("../tests/fixtures/RoyalTS.csv").as_slice(),
            ),
            (
                "mRemoteNG",
                include_bytes!("../tests/fixtures/mRemoteNG.xml").as_slice(),
            ),
        ] {
            let import = parse_import(bytes).unwrap();
            assert_eq!(import.format, format);
            assert!(
                !serde_json::to_string(&import)
                    .unwrap()
                    .contains("fixture-secret")
            );
            assert_eq!(import.skipped.len(), 1);
            let profiles = &import.profiles;
            assert_eq!(
                profiles.iter().map(|p| p.protocol).collect::<Vec<_>>(),
                [
                    Protocol::Ssh,
                    Protocol::Rdp,
                    Protocol::Vnc,
                    Protocol::Telnet
                ]
            );
            assert_eq!(profiles[0].group, "Team / Lab");
            assert_eq!(profiles[0].username, "demo");
            assert_eq!(profiles[0].port, 2222);
            assert_eq!(profiles[1].port, 3389);
            if format == "mRemoteNG" {
                assert_eq!(profiles[0].name, "Build & test");
                assert_eq!(profiles[1].username, r"LAB\demo");
                assert_eq!(import.skipped[0].line, 11);
            } else {
                assert_eq!(profiles[0].name, "Build; Linux");
                assert_eq!(import.skipped[0].line, 6);
            }
            let first = merge(&Preferences::fresh(), profiles).unwrap();
            assert_eq!(
                merge(&first, profiles).unwrap().profiles.len(),
                first.profiles.len()
            );
        }
    }

    #[test]
    fn royal_terminal_type_takes_precedence_over_the_shared_object_class() {
        let input=b"Name,ObjectType,ConnectionType,URI\nSwitch,RoyalSSHConnection,telnet;Telnet,switch.test\nBuild,RoyalSSHConnection,ssh;SSH,build.test";
        let result = parse_import(input).unwrap();
        assert_eq!(result.profiles[0].protocol, Protocol::Telnet);
        assert_eq!(result.profiles[0].port, 23);
        assert_eq!(result.profiles[1].protocol, Protocol::Ssh);
    }

    #[test]
    fn rejects_invalid_files_and_unsafe_hosts() {
        for input in [
            "<Connections FullFileEncryption=\"true\">hidden</Connections>",
            "<Connections><Node Type=\"Connection\"/>",
            "<!DOCTYPE Connections><Connections><Node Type=\"Connection\"/></Connections>",
            "Name,URI\nx,x.test",
            "Name,Protocol,Host\nx,SSH",
        ] {
            assert!(parse_import(input.as_bytes()).is_err());
        }
        let csv = "Name\tProtocol\tHost\nTest\tSSH\tuser:fixture-secret@host\nDemo\tSSH\t::1";
        let bytes: Vec<_> = "\u{feff}"
            .encode_utf16()
            .chain(csv.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        let import = parse_import(&bytes).unwrap();
        assert_eq!(import.profiles.len(), 1);
        assert_eq!(import.skipped.len(), 1);
        assert!(
            !serde_json::to_string(&import)
                .unwrap()
                .contains("fixture-secret")
        );
        let large = format!("Name,Protocol,Host\n{}", "x,SSH,host\n".repeat(1001));
        assert!(parse_import(large.as_bytes()).is_err());
    }
}
