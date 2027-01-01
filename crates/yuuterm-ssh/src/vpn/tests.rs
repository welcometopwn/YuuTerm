use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use smoltcp::socket::udp;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn profile(endpoint: &str, peer: [u8; 32]) -> String {
    format!(
        "[Interface]\nAddress = 192.0.2.1/32, fd00::1/128\nPrivateKey = {}\nDNS = 192.0.2.2\n[Peer]\nPublicKey = {}\nEndpoint = {endpoint}\nAllowedIPs = 192.0.2.2/32, ::/0\nPersistentKeepalive = 25\n",
        STANDARD.encode(rand::random::<[u8; 32]>()),
        STANDARD.encode(peer)
    )
}

#[test]
fn rejects_unsupported_options_without_echoing_secrets() {
    let valid = profile("vpn.example:51820", rand::random());
    assert!(Config::parse(&valid).is_ok());
    for text in [
        format!("{valid}[Peer]\n"),
        format!("{valid}PostUp = secret-value"),
        valid.replace("DNS = 192.0.2.2", "DNS = 203.0.113.1"),
        valid.replace("PrivateKey = ", "PrivateKey = secret-value"),
        valid.replace("/32", "/61"),
    ] {
        let error = Config::parse(&text).err().unwrap().to_string();
        assert!(!error.contains("secret-value"));
    }
}

#[tokio::test]
async fn blocks_out_of_scope_ips_and_never_uses_system_dns_for_targets() {
    let text = profile("127.0.0.1:51820", rand::random()).replace("DNS = 192.0.2.2\n", "");
    let cfg = Config::parse(&text).unwrap();
    for host in ["203.0.113.1", "::1", "localhost", "127.0.0.1"] {
        assert!(cfg.connect(host, 22).await.is_err());
    }
}

#[tokio::test]
async fn cancellation_closes_worker_on_an_unresponsive_peer() {
    let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let cfg = Config::parse(&profile(
        &udp.local_addr().unwrap().to_string(),
        rand::random(),
    ))
    .unwrap();
    let task = tokio::spawn(async move { cfg.connect("192.0.2.2", 22).await });
    let (_, source) = timeout(Duration::from_secs(3), udp.recv_from(&mut [0; 2048]))
        .await
        .unwrap()
        .unwrap();
    task.abort();
    assert!(task.await.is_err());
    timeout(Duration::from_secs(2), async {
        while UdpSocket::bind(source).await.is_err() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

async fn echo_peer(udp: UdpSocket, key: StaticSecret, client: PublicKey) {
    serve(udp, key, client, None).await
}

async fn serve(
    udp: UdpSocket,
    key: StaticSecret,
    client: PublicKey,
    bridge: Option<tokio::net::TcpStream>,
) {
    socket2::SockRef::from(&udp)
        .set_recv_buffer_size(1024 * 1024)
        .unwrap();
    let mut tunnel = Tunn::new(key, client, None, None, 10, None);
    let mut link = Link {
        mtu: 1380,
        ..Default::default()
    };
    let mut iface = Interface::new(
        smoltcp::iface::Config::new(HardwareAddress::Ip),
        &mut link,
        Instant::ZERO,
    );
    iface.update_ip_addrs(|ips| {
        ips.push(IpCidr::new(IpAddress::v4(192, 0, 2, 2), 24))
            .unwrap()
    });
    let mut sockets = SocketSet::new(vec![]);
    let buffer = || tcp::SocketBuffer::new(vec![0; BUFFER]);
    let streams = [2222, 2223].map(|port| {
        let mut s = tcp::Socket::new(buffer(), buffer());
        s.listen(port).unwrap();
        sockets.add(s)
    });
    let packet = || udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 4], vec![0; 2048]);
    let mut dns = udp::Socket::new(packet(), packet());
    dns.bind(53).unwrap();
    let dns = sockets.add(dns);
    let mut input = [0; 2048];
    let mut output = [0; 2048];
    let start = Clock::now();
    let (_, addr) = udp.peek_from(&mut input).await.unwrap();
    udp.connect(addr).await.unwrap();
    loop {
        tokio::select! {
            r=udp.recv(&mut input)=>{
                let n=r.unwrap();
                match tunnel.decapsulate(Some(addr.ip()),&input[..n],&mut output){
                    TunnResult::WriteToNetwork(b)=>{udp.send(b).await.unwrap();}
                    TunnResult::WriteToTunnelV4(b,_)=>link.incoming.push_back(b.to_vec()),
                    TunnResult::Done=>(),
                    _=>panic!("Unexpected test packet"),
                }
            },
            _=tokio::time::sleep(Duration::from_millis(2))=>(),
        }
        let now = Instant::from_micros(start.elapsed().as_micros() as i64);
        iface.poll(now, &mut link, &mut sockets);
        let responder = sockets.get_mut::<udp::Socket>(dns);
        if let Ok((q, src)) = responder.recv() {
            assert_eq!(&q[12..], b"\x05probe\x04test\x00\x00\x01\x00\x01");
            let mut answer = q.to_vec();
            answer[2..4].copy_from_slice(&[0x81, 0x80]);
            answer[6..8].copy_from_slice(&[0, 1]);
            answer.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 30, 0, 4, 192, 0, 2, 2]);
            responder.send_slice(&answer, src).unwrap();
        }
        for h in streams {
            let s = sockets.get_mut::<tcp::Socket>(h);
            if let Some(remote) = &bridge {
                if s.can_recv() {
                    s.recv(|data| {
                        let n = remote.try_write(data).unwrap_or_else(|e| {
                            assert_eq!(e.kind(), io::ErrorKind::WouldBlock);
                            0
                        });
                        (n, ())
                    })
                    .unwrap();
                }
                if s.can_send() {
                    s.send(|out| {
                        let n = remote.try_read(out).unwrap_or_else(|e| {
                            assert_eq!(e.kind(), io::ErrorKind::WouldBlock);
                            0
                        });
                        (n, ())
                    })
                    .unwrap();
                }
            } else if s.can_recv() && s.can_send() {
                let mut data = [0; 8192];
                let available = data.len().min(s.send_capacity() - s.send_queue());
                let n = s.recv_slice(&mut data[..available]).unwrap();
                assert_eq!(s.send_slice(&data[..n]).unwrap(), n);
            }
        }
        iface.poll(now, &mut link, &mut sockets);
        while let Some(p) = link.outgoing.pop_front() {
            if let TunnResult::WriteToNetwork(b) = tunnel.encapsulate(&p, &mut output) {
                udp.send(b).await.unwrap();
            }
        }
    }
}

#[tokio::test]
async fn two_streams_share_one_peer_with_tunneled_dns_and_backpressure() {
    let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let key = StaticSecret::from(rand::random::<[u8; 32]>());
    let cfg = Config::parse(&profile(
        &udp.local_addr().unwrap().to_string(),
        PublicKey::from(&key).to_bytes(),
    ))
    .unwrap();
    let server = tokio::spawn(echo_peer(
        udp,
        key,
        PublicKey::from(&StaticSecret::from(*cfg.0.key)),
    ));
    let transfer = async |host: &str, port, tag| {
        let mut stream = cfg.connect(host, port).await.unwrap();
        let data = vec![tag; BUFFER * 4 + 321];
        let mut reply = vec![0; data.len()];
        let (mut r, mut w) = tokio::io::split(&mut stream);
        tokio::try_join!(w.write_all(&data), r.read_exact(&mut reply)).unwrap();
        assert!(data == reply);
    };
    timeout(Duration::from_secs(10), async {
        tokio::join!(
            transfer("probe.test", 2222, 42),
            transfer("192.0.2.2", 2223, 93)
        );
    })
    .await
    .unwrap();
    server.abort();
}

#[tokio::test]
async fn routed_protocols_use_vpn_and_missing_config_blocks_dial() {
    use yuuterm_core::{Profile, Protocol, Proxy, ProxyKind};
    let temp = tempfile::tempdir().unwrap();
    let engine = crate::Engine::new(temp.path().join("trust.json")).unwrap();
    let mut profile_data = Profile {
        id: 1,
        name: "Probe".into(),
        host: "192.0.2.2".into(),
        username: "fixture".into(),
        port: 2222,
        proxy: Some(Proxy {
            kind: ProxyKind::Vpn,
            host: "Lab.0123456789abcdef0123456789abcdef".into(),
            port: 0,
            authenticate: false,
        }),
        ..Default::default()
    };
    assert!(
        engine
            .connect(profile_data.clone(), Arc::new(|| {}))
            .is_err()
    );
    for protocol in [Protocol::Rdp, Protocol::Vnc, Protocol::Telnet] {
        profile_data.protocol = protocol;
        assert!(
            engine
                .forward_via(
                    profile_data.clone(),
                    crate::Route::default(),
                    Arc::new(|| {})
                )
                .is_err()
        );
        let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let key = StaticSecret::from(rand::random::<[u8; 32]>());
        let cfg = Config::parse(&profile(
            &udp.local_addr().unwrap().to_string(),
            PublicKey::from(&key).to_bytes(),
        ))
        .unwrap();
        let server = tokio::spawn(echo_peer(
            udp,
            key,
            PublicKey::from(&StaticSecret::from(*cfg.0.key)),
        ));
        let route = crate::Route {
            vpn: Some(cfg),
            ..Default::default()
        };
        let (live, addr) = engine
            .forward_via(profile_data.clone(), route, Arc::new(|| {}))
            .unwrap();
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(b"roundtrip").await.unwrap();
        let mut reply = [0; 9];
        timeout(Duration::from_secs(5), stream.read_exact(&mut reply))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&reply, b"roundtrip");
        live.disconnect();
        server.abort();
    }
}

#[path = "../../tests/support/mod.rs"]
#[allow(dead_code, unused_imports)]
mod support;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ssh_authentication_and_sftp_cross_the_encrypted_link() {
    use russh::keys::{Algorithm, PrivateKey, ssh_key::LineEnding};
    use yuuterm_core::{Profile, Proxy, ProxyKind, SshAuth};
    let temp = tempfile::tempdir().unwrap();
    let engine = crate::Engine::new(temp.path().join("trust.json")).unwrap();
    let ssh_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let path = temp.path().join("fixture-key");
    ssh_key.write_openssh_file(&path, LineEnding::LF).unwrap();
    let fixture = support::Fixture::start(ssh_key.public_key().clone()).await;
    let upstream = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, fixture.port))
        .await
        .unwrap();
    let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let key = StaticSecret::from(rand::random::<[u8; 32]>());
    let cfg = Config::parse(&profile(
        &udp.local_addr().unwrap().to_string(),
        PublicKey::from(&key).to_bytes(),
    ))
    .unwrap();
    let server = tokio::spawn(serve(
        udp,
        key,
        PublicKey::from(&StaticSecret::from(*cfg.0.key)),
        Some(upstream),
    ));
    let mut p = Profile {
        id: 1,
        name: "Probe".into(),
        host: "probe.test".into(),
        port: 2222,
        username: "fixture".into(),
        proxy: Some(Proxy {
            kind: ProxyKind::Vpn,
            host: "Lab.0123456789abcdef0123456789abcdef".into(),
            port: 0,
            authenticate: false,
        }),
        ..Default::default()
    };
    p.ssh.auth = SshAuth::KeyFile;
    p.ssh.key_file = path.to_string_lossy().into_owned();
    let (live, _out) = engine
        .connect_streaming_via(
            p,
            crate::Route {
                vpn: Some(cfg),
                ..Default::default()
            },
            Arc::new(|| {}),
            None,
        )
        .unwrap();
    timeout(Duration::from_secs(12), async {
        loop {
            let state = live.snapshot();
            assert!(!state.finished, "{}", state.status);
            if let Some(trust) = state.trust {
                assert_eq!(trust.host, "[probe.test]:2222");
                live.trust(true);
            }
            if state.connected && !state.files.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(fixture.auth.load(std::sync::atomic::Ordering::SeqCst), 1);
    live.disconnect();
    server.abort();
}
