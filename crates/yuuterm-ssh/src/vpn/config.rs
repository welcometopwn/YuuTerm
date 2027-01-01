//! One-peer IPv4 client. Never include a field value in parse errors.
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use smoltcp::wire::Ipv4Cidr;
use std::{
    net::{IpAddr, Ipv4Addr},
    str::FromStr,
    sync::Arc,
};
use zeroize::Zeroizing;

#[derive(Clone)]
pub struct Config(pub(super) Arc<Settings>);

pub(super) struct Settings {
    pub key: Zeroizing<[u8; 32]>,
    pub peer: [u8; 32],
    pub psk: Option<Zeroizing<[u8; 32]>>,
    pub endpoint: (String, u16),
    pub addr: Ipv4Addr,
    pub allowed: Vec<Ipv4Cidr>,
    pub dns: Option<Ipv4Addr>,
    pub mtu: usize,
    pub keepalive: Option<u16>,
    pub id: [u8; 32],
}

fn decode(value: &str) -> Result<Zeroizing<[u8; 32]>> {
    let mut key = Zeroizing::new([0; 32]);
    ensure!(
        STANDARD.decode_slice(value, &mut key[..]).ok() == Some(32) && *key != [0; 32],
        "Invalid VPN key"
    );
    Ok(key)
}

fn ipv4(value: &str) -> Result<Option<Ipv4Cidr>> {
    let (ip, prefix) = value
        .trim()
        .split_once('/')
        .map_or((value.trim(), None), |(i, p)| (i, Some(p)));
    let ip = IpAddr::from_str(ip).context("Invalid VPN network address")?;
    let max = if ip.is_ipv4() { 32 } else { 128 };
    let prefix = prefix
        .map(str::parse::<u8>)
        .transpose()
        .context("Invalid VPN prefix")?
        .unwrap_or(max);
    ensure!(prefix <= max, "Invalid VPN prefix");
    Ok(match ip {
        IpAddr::V4(v) => Some(Ipv4Cidr::new(v, prefix)),
        _ => None,
    })
}

impl Settings {
    pub fn allows(&self, ip: Ipv4Addr) -> bool {
        !ip.is_unspecified()
            && !ip.is_broadcast()
            && !ip.is_multicast()
            && !ip.is_loopback()
            && ip != self.addr
            && self.allowed.iter().any(|net| net.contains_addr(&ip))
    }
}
impl Config {
    pub fn parse(text: &str) -> Result<Self> {
        ensure!(
            text.len() <= 2560,
            "VPN profile exceeds the 2560-byte local vault limit"
        );
        let mut section = "";
        let mut fields = std::collections::BTreeMap::new();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if line == "[Interface]" && section.is_empty() {
                section = "interface";
                continue;
            }
            if line == "[Peer]" && section == "interface" {
                section = "peer";
                continue;
            }
            let (field, value) = line
                .split_once('=')
                .context("Expected one [Interface] and one [Peer]")?;
            let field = field.trim();
            ensure!(
                matches!(
                    (section, field),
                    ("interface", "PrivateKey" | "Address" | "DNS" | "MTU")
                        | (
                            "peer",
                            "PublicKey"
                                | "PresharedKey"
                                | "AllowedIPs"
                                | "Endpoint"
                                | "PersistentKeepalive"
                        )
                ),
                "Unsupported VPN option. Use a single client peer without scripts, ListenPort or OS routing options."
            );
            ensure!(
                fields.insert(field, value.trim()).is_none(),
                "Duplicate VPN option"
            );
        }
        let required = |name: &str| {
            fields
                .get(name)
                .copied()
                .with_context(|| format!("Missing VPN field {name}"))
        };
        let mut addr = None;
        for a in required("Address")?.split(',') {
            if let Some(net) = ipv4(a)? {
                ensure!(
                    addr.replace(net.address()).is_none(),
                    "Only one local IPv4 address is supported"
                );
            }
        }
        let addr = addr.context("VPN requires an IPv4 address")?;
        ensure!(
            !addr.is_unspecified()
                && !addr.is_broadcast()
                && !addr.is_multicast()
                && !addr.is_loopback(),
            "Invalid VPN interface address"
        );
        let allowed = required("AllowedIPs")?
            .split(',')
            .map(ipv4)
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        ensure!(
            !allowed.is_empty(),
            "AllowedIPs requires at least one IPv4 network"
        );
        let (host, port) = required("Endpoint")?
            .rsplit_once(':')
            .context("VPN endpoint requires host:port")?;
        ensure!(
            !host.is_empty()
                && host.len() <= 253
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)),
            "Use an IPv4 address or hostname for the VPN endpoint"
        );
        let port = port
            .parse::<u16>()
            .ok()
            .filter(|n| *n > 0)
            .context("Invalid VPN endpoint port")?;
        let mtu = fields
            .get("MTU")
            .unwrap_or(&"1380")
            .parse()
            .context("Invalid VPN MTU")?;
        ensure!(
            (576..=1420).contains(&mtu),
            "VPN MTU must be between 576 and 1420"
        );
        let mut dns = None;
        if let Some(value) = fields.get("DNS") {
            for item in value.split(',') {
                if let IpAddr::V4(ip) = item
                    .trim()
                    .parse::<IpAddr>()
                    .context("VPN DNS requires IP addresses")?
                {
                    dns.get_or_insert(ip);
                }
            }
            ensure!(dns.is_some(), "VPN DNS requires IPv4");
        }
        let settings = Settings {
            key: decode(required("PrivateKey")?)?,
            peer: *decode(required("PublicKey")?)?,
            psk: fields.get("PresharedKey").map(|v| decode(v)).transpose()?,
            endpoint: (host.into(), port),
            addr,
            allowed,
            dns,
            mtu,
            keepalive: fields
                .get("PersistentKeepalive")
                .map(|v| v.parse::<u16>())
                .transpose()
                .context("Invalid VPN keepalive")?
                .filter(|v| *v != 0),
            id: Sha256::digest(text.as_bytes()).into(),
        };
        ensure!(
            dns.is_none_or(|ip| settings.allows(ip)),
            "VPN DNS server is outside AllowedIPs"
        );
        Ok(Self(Arc::new(settings)))
    }
}
