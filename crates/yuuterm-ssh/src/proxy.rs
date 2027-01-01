use crate::ProxyCredentials;
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{net::IpAddr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use yuuterm_core::{Proxy, ProxyKind};
use zeroize::Zeroizing;

/// Connect only to the configured endpoint locally. The proxy resolves the destination.
pub(super) async fn dial(
    proxy: Option<&Proxy>,
    credentials: Option<&ProxyCredentials>,
    host: &str,
    port: u16,
) -> Result<TcpStream> {
    let Some(proxy) = proxy else {
        return super::ssh::connect_tcp(host, port).await;
    };
    ensure!(proxy.kind != ProxyKind::Vpn, "Missing local VPN transport");
    let stream = async {
        let mut stream = super::ssh::connect_tcp(&proxy.host, proxy.port).await?;
        match proxy.kind {
            ProxyKind::Vpn => anyhow::bail!("VPN requires an isolated transport"),
            ProxyKind::Socks5 => socks(&mut stream, credentials, host, port).await?,
            ProxyKind::HttpConnect => http(&mut stream, credentials, host, port).await?,
        }
        Ok(stream)
    };
    tokio::time::timeout(Duration::from_secs(15), stream)
        .await
        .context("Proxy connection timed out")?
}

fn socks_error(error: std::io::Error, stage: &str) -> anyhow::Error {
    use std::io::ErrorKind::*;
    match error.kind() {
        UnexpectedEof | ConnectionReset | ConnectionAborted | BrokenPipe => {
            anyhow::anyhow!("SOCKS5 proxy closed the connection {stage}")
        }
        _ => error.into(),
    }
}

async fn socks(
    stream: &mut TcpStream,
    auth: Option<&ProxyCredentials>,
    host: &str,
    port: u16,
) -> Result<()> {
    let method = if auth.is_some() { 2 } else { 0 };
    stream.write_all(&[5, 1, method]).await?;
    let mut selection = [0; 2];
    stream
        .read_exact(&mut selection)
        .await
        .map_err(|e| socks_error(e, "during negotiation"))?;
    ensure!(
        selection == [5, method],
        "SOCKS5 authentication method refused"
    );
    if let Some(auth) = auth {
        let (user, pass) = (auth.username.as_bytes(), auth.password.as_bytes());
        ensure!(
            (1..=255).contains(&user.len()) && (1..=255).contains(&pass.len()),
            "SOCKS5 credentials must each fit in 255 bytes"
        );
        let mut packet = Zeroizing::new(Vec::with_capacity(user.len() + pass.len() + 3));
        packet.extend([1, user.len() as u8]);
        packet.extend(user);
        packet.push(pass.len() as u8);
        packet.extend(pass);
        // Some proxies disconnect without returning an authentication status.
        let sign_in_error =
            |e| socks_error(e, "during sign-in. Check the proxy username and password.");
        stream.write_all(&packet).await.map_err(sign_in_error)?;
        stream
            .read_exact(&mut selection)
            .await
            .map_err(sign_in_error)?;
        ensure!(selection[0] == 1, "Invalid SOCKS5 sign-in response");
        ensure!(selection[1] == 0, "Proxy sign-in refused");
    }
    let mut request = vec![5, 1, 0];
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            request.push(1);
            request.extend(ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            request.push(4);
            request.extend(ip.octets());
        }
        Err(_) => {
            ensure!(
                !host.is_empty() && host.len() <= 255,
                "Invalid SOCKS5 destination"
            );
            request.extend([3, host.len() as u8]);
            request.extend(host.as_bytes());
        }
    }
    request.extend(port.to_be_bytes());
    let tunnel_error = |e| socks_error(e, "while opening the tunnel");
    stream.write_all(&request).await.map_err(tunnel_error)?;
    let mut header = [0; 4];
    stream.read_exact(&mut header).await.map_err(tunnel_error)?;
    ensure!(header[..3] == [5, 0, 0], "SOCKS5 connection refused");
    let len = match header[3] {
        1 => 4,
        4 => 16,
        3 => {
            let n = stream.read_u8().await.map_err(tunnel_error)? as usize;
            ensure!(n > 0, "Invalid SOCKS5 bound address");
            n
        }
        _ => anyhow::bail!("Invalid SOCKS5 address type"),
    };
    stream
        .read_exact(&mut [0u8; 257][..len + 2])
        .await
        .map_err(tunnel_error)?;
    Ok(())
}

async fn http(
    stream: &mut TcpStream,
    auth: Option<&ProxyCredentials>,
    host: &str,
    port: u16,
) -> Result<()> {
    let authority = match host.parse::<IpAddr>() {
        Ok(IpAddr::V6(ip)) => format!("[{ip}]:{port}"),
        _ => {
            ensure!(
                !host.is_empty()
                    && host
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)),
                "Invalid HTTP CONNECT destination"
            );
            format!("{host}:{port}")
        }
    };
    let preamble = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    stream.write_all(preamble.as_bytes()).await?;
    if let Some(auth) = auth {
        ensure!(
            !auth.username.contains(':') && auth.username.len() + auth.password.len() <= 8192,
            "Invalid HTTP proxy credentials"
        );
        let basic = Zeroizing::new(format!(
            "{}:{}",
            auth.username.as_str(),
            auth.password.as_str()
        ));
        let encoded = Zeroizing::new(STANDARD.encode(basic.as_bytes()));
        stream.write_all(b"Proxy-Authorization: Basic ").await?;
        stream.write_all(encoded.as_bytes()).await?;
        stream.write_all(b"\r\n").await?;
    }
    stream.write_all(b"\r\n").await?;
    // Leave any destination greeting following the headers in the socket.
    let mut reply = Vec::new();
    loop {
        ensure!(reply.len() < 8192, "HTTP proxy headers exceeded 8 KiB");
        reply.push(stream.read_u8().await?);
        if reply.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut response = httparse::Response::new(&mut headers);
    ensure!(
        response.parse(&reply).is_ok_and(|s| s.is_complete()),
        "Invalid HTTP proxy response"
    );
    ensure!(response.code != Some(407), "Proxy sign-in refused");
    ensure!(
        response.code.is_some_and(|code| (200..300).contains(&code)),
        "HTTP proxy refused the connection"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    async fn pair(kind: ProxyKind) -> (TcpListener, Proxy) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy = Proxy {
            kind,
            host: "127.0.0.1".into(),
            port: listener.local_addr().unwrap().port(),
            authenticate: false,
        };
        (listener, proxy)
    }

    #[tokio::test]
    async fn socks_distinguishes_sign_in_disconnects_from_refusal_and_tunnel_failure() {
        let hint = "SOCKS5 proxy closed the connection during sign-in. Check the proxy username and password.";
        for (reply, expected) in [
            (&[][..], hint),
            (&[1], hint),
            (&[1, 1], "Proxy sign-in refused"),
            (&[5, 0], "Invalid SOCKS5 sign-in response"),
            (
                &[1, 0],
                "SOCKS5 proxy closed the connection while opening the tunnel",
            ),
        ] {
            let (listener, mut proxy) = pair(ProxyKind::Socks5).await;
            proxy.authenticate = true;
            let credentials = ProxyCredentials {
                username: Zeroizing::new("x".into()),
                password: Zeroizing::new("y".into()),
            };
            let server = async {
                let (mut socket, _) = listener.accept().await.unwrap();
                socket.read_exact(&mut [0; 3]).await.unwrap();
                socket.write_all(&[5, 2]).await.unwrap();
                socket.read_exact(&mut [0; 5]).await.unwrap();
                socket.write_all(reply).await.unwrap();
                if reply == [1, 0] {
                    socket.read_exact(&mut [0; 9]).await.unwrap();
                }
                socket.shutdown().await.unwrap();
                assert_eq!(socket.read(&mut [0]).await.unwrap(), 0);
            };
            let (_, result) =
                tokio::join!(server, dial(Some(&proxy), Some(&credentials), "gw", 22));
            assert_eq!(format!("{:#}", result.unwrap_err()), expected);
        }
    }

    #[tokio::test]
    async fn socks_password_and_remote_dns() {
        let (listener, mut proxy) = pair(ProxyKind::Socks5).await;
        proxy.authenticate = true;
        let credentials = ProxyCredentials {
            username: Zeroizing::new("x".into()),
            password: Zeroizing::new("y".into()),
        };
        let server = async {
            let (mut socket, _) = listener.accept().await.unwrap();
            for (request, response) in [
                (&[5, 1, 2][..], &[5, 2][..]),
                (&[1, 1, b'x', 1, b'y'], &[1, 0]),
                (
                    &[5, 1, 0, 3, 2, b'g', b'w', 0, 22],
                    &[5, 0, 0, 1, 0, 0, 0, 0, 0, 0],
                ),
            ] {
                let mut bytes = vec![0; request.len()];
                socket.read_exact(&mut bytes).await.unwrap();
                assert_eq!(bytes, request);
                socket.write_all(response).await.unwrap();
            }
        };
        let (_, client) = tokio::join!(server, dial(Some(&proxy), Some(&credentials), "gw", 22));
        client.unwrap();
    }

    #[tokio::test]
    async fn connect_limits_headers_and_preserves_greeting() {
        for (reply, success) in [
            (b"HTTP/1.1 200 OK\r\n\r\nSSH".to_vec(), true),
            (
                b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n".to_vec(),
                false,
            ),
            (vec![b'a'; 8193], false),
        ] {
            let (listener, proxy) = pair(ProxyKind::HttpConnect).await;
            let server = async {
                let (mut socket, _) = listener.accept().await.unwrap();
                let expected = b"CONNECT [::1]:22 HTTP/1.1\r\nHost: [::1]:22\r\n\r\n";
                let mut request = vec![0; expected.len()];
                socket.read_exact(&mut request).await.unwrap();
                assert_eq!(request, expected);
                socket.write_all(&reply).await.unwrap();
            };
            let (_, client) = tokio::join!(server, dial(Some(&proxy), None, "::1", 22));
            assert_eq!(client.is_ok(), success);
            if let Ok(mut stream) = client {
                let mut greeting = [0; 3];
                stream.read_exact(&mut greeting).await.unwrap();
                assert_eq!(&greeting, b"SSH");
            }
        }
    }

    #[tokio::test]
    async fn cancelling_an_unanswered_proxy_closes_socket() {
        let (listener, proxy) = pair(ProxyKind::Socks5).await;
        let task = tokio::spawn(async move { dial(Some(&proxy), None, "target", 22).await });
        let (mut socket, _) = listener.accept().await.unwrap();
        socket.read_exact(&mut [0; 3]).await.unwrap();
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), socket.read(&mut [0]))
                .await
                .unwrap()
                .unwrap(),
            0
        );
    }

    #[tokio::test]
    #[ignore = "requires a loopback SOCKS5 + HTTP CONNECT proxy on YUUTERM_PROXY_TEST_PORT"]
    async fn real_proxy_round_trip() {
        let port = std::env::var("YUUTERM_PROXY_TEST_PORT")
            .unwrap()
            .parse()
            .unwrap();
        for kind in [ProxyKind::Socks5, ProxyKind::HttpConnect] {
            let (listener, mut proxy) = pair(kind).await;
            let target = proxy.port;
            proxy.port = port;
            let mut socket = dial(Some(&proxy), None, "127.0.0.1", target).await.unwrap();
            let (mut remote, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
                .await
                .unwrap()
                .unwrap();
            remote.write_all(b"hello").await.unwrap();
            let mut bytes = [0; 5];
            tokio::time::timeout(Duration::from_secs(3), socket.read_exact(&mut bytes))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(&bytes, b"hello");
            socket.write_all(b"world").await.unwrap();
            tokio::time::timeout(Duration::from_secs(3), remote.read_exact(&mut bytes))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(&bytes, b"world");
        }
    }
}
