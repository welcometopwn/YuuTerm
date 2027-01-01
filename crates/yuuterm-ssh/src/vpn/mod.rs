//! One worker per active key. Only the outer UDP endpoint uses the system resolver.
mod config;
mod link;
use anyhow::{Context, Result, bail, ensure};
use boringtun::{
    noise::{Tunn, TunnResult},
    x25519::{PublicKey, StaticSecret},
};
pub use config::Config;
use config::Settings;
use link::Link;
use smoltcp::{
    iface::{Interface, SocketHandle, SocketSet},
    socket::{dns, tcp},
    time::Instant,
    wire::{DnsQueryType, HardwareAddress, IpAddress, IpCidr},
};
use std::{
    future::poll_fn,
    io,
    net::{IpAddr, Ipv4Addr},
    pin::Pin,
    sync::{Arc, Mutex, Weak},
    task::{Context as Cx, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf},
    net::UdpSocket,
    sync::{mpsc, oneshot},
    time::{Instant as Clock, timeout},
};
const BUFFER: usize = 65536;
const LIMIT: usize = 32;

struct Worker {
    public: [u8; 32],
    id: [u8; 32],
    sender: mpsc::WeakSender<Open>,
}
static ACTIVE: Mutex<Vec<Worker>> = Mutex::new(Vec::new());
struct Open {
    host: String,
    port: u16,
    ready: oneshot::Sender<Result<()>>,
    pipe: DuplexStream,
    live: Weak<()>,
}
pub(crate) struct Stream {
    inner: DuplexStream,
    _live: Arc<()>,
    _worker: mpsc::Sender<Open>,
}
impl AsyncRead for Stream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Cx<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}
impl AsyncWrite for Stream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Cx<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Cx<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Cx<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
impl Config {
    fn worker(&self) -> Result<mpsc::Sender<Open>> {
        let public = PublicKey::from(&StaticSecret::from(*self.0.key)).to_bytes();
        let mut pool = ACTIVE
            .lock()
            .map_err(|_| anyhow::anyhow!("VPN registry unavailable"))?;
        pool.retain(|w| w.sender.upgrade().is_some_and(|s| !s.is_closed()));
        if let Some(w) = pool.iter().find(|w| w.public == public)
            && let Some(s) = w.sender.upgrade()
        {
            ensure!(
                w.id == self.0.id,
                "A different VPN profile already uses this private key"
            );
            return Ok(s);
        }
        ensure!(pool.len() < 16, "Local VPN limit reached");
        let (sender, rx) = mpsc::channel(16);
        pool.push(Worker {
            public,
            id: self.0.id,
            sender: sender.downgrade(),
        });
        let cfg = self.0.clone();
        tokio::spawn(async move {
            let mut rx = rx;
            let result = run(&cfg, &mut rx).await;
            if result.is_err() {
                rx.close();
                while let Some(open) = rx.recv().await {
                    let _ = open
                        .ready
                        .send(Err(anyhow::anyhow!("VPN endpoint unavailable")));
                }
            }
        });
        Ok(sender)
    }
    pub(crate) async fn connect(&self, host: &str, port: u16) -> Result<Stream> {
        match host.parse::<IpAddr>() {
            Ok(IpAddr::V4(ip)) => ensure!(self.0.allows(ip), "VPN destination outside AllowedIPs"),
            Ok(IpAddr::V6(_)) => bail!("Local VPN supports IPv4 destinations only"),
            Err(_) => ensure!(
                self.0.dns.is_some(),
                "Use an IPv4 destination or configure DNS in the VPN profile"
            ),
        }
        let sender = self.worker()?;
        let (inner, pipe) = tokio::io::duplex(BUFFER);
        let live = Arc::new(());
        let (ready, rx) = oneshot::channel();
        sender
            .try_send(Open {
                host: host.to_owned(),
                port,
                ready,
                pipe,
                live: Arc::downgrade(&live),
            })
            .map_err(|_| anyhow::anyhow!("VPN worker busy or closed"))?;
        timeout(Duration::from_secs(20), rx)
            .await
            .context("VPN connection timed out. Check endpoint, peer and AllowedIPs.")?
            .context("VPN closed while connecting")??;
        Ok(Stream {
            inner,
            _live: live,
            _worker: sender,
        })
    }
}

struct Flow {
    query: Option<dns::QueryHandle>,
    socket: SocketHandle,
    port: u16,
    local: u16,
    ready: Option<oneshot::Sender<Result<()>>>,
    pipe: DuplexStream,
    live: Weak<()>,
    eof: bool,
    finished: bool,
}
struct Stack {
    iface: Interface,
    link: Link,
    sockets: SocketSet<'static>,
    dns: SocketHandle,
    flows: Vec<Flow>,
}
impl Stack {
    fn new(cfg: &Settings) -> Self {
        let mut link = Link {
            mtu: cfg.mtu,
            ..Default::default()
        };
        let mut config = smoltcp::iface::Config::new(HardwareAddress::Ip);
        config.random_seed = rand::random();
        let mut iface = Interface::new(config, &mut link, Instant::ZERO);
        // Point-to-point medium. Egress policy is checked before opening any socket.
        iface.update_ip_addrs(|ips| ips.push(IpCidr::new(cfg.addr.into(), 0)).unwrap());
        let mut sockets = SocketSet::new(vec![]);
        let servers: Vec<IpAddress> = cfg.dns.into_iter().map(Into::into).collect();
        let dns = sockets.add(dns::Socket::new(&servers, vec![]));
        Self {
            iface,
            link,
            sockets,
            dns,
            flows: vec![],
        }
    }

    fn open(&mut self, open: Open) {
        if open.live.strong_count() == 0 {
            return;
        }
        if self.flows.len() >= LIMIT {
            let _ = open
                .ready
                .send(Err(anyhow::anyhow!("VPN stream limit reached")));
            return;
        }
        let buffer = || tcp::SocketBuffer::new(vec![0; BUFFER]);
        let mut tcp = tcp::Socket::new(buffer(), buffer());
        tcp.set_nagle_enabled(false);
        tcp.set_timeout(Some(smoltcp::time::Duration::from_secs(90)));
        tcp.set_keep_alive(Some(smoltcp::time::Duration::from_secs(30)));
        let mut local = rand::random_range(49152..=65535);
        while self.flows.iter().any(|f| f.local == local) {
            local = local.checked_add(1).unwrap_or(49152);
        }
        let query = if let Ok(ip) = open.host.parse::<Ipv4Addr>() {
            if tcp
                .connect(self.iface.context(), (ip, open.port), local)
                .is_err()
            {
                let _ = open
                    .ready
                    .send(Err(anyhow::anyhow!("Invalid VPN TCP endpoint")));
                return;
            }
            None
        } else {
            let dns = self.sockets.get_mut::<dns::Socket>(self.dns);
            match dns.start_query(self.iface.context(), &open.host, DnsQueryType::A) {
                Ok(q) => Some(q),
                Err(_) => {
                    let _ = open
                        .ready
                        .send(Err(anyhow::anyhow!("Cannot start VPN DNS lookup")));
                    return;
                }
            }
        };
        let socket = self.sockets.add(tcp);
        self.flows.push(Flow {
            query,
            socket,
            port: open.port,
            local,
            ready: Some(open.ready),
            pipe: open.pipe,
            live: open.live,
            eof: false,
            finished: false,
        });
    }

    fn pump(&mut self, cfg: &Settings, cx: &mut Cx<'_>) -> Poll<()> {
        let mut progress = false;
        self.flows.retain_mut(|f| {
            let mut keep = f.live.strong_count() > 0;
            if keep && let Some(q) = f.query {
                let result = self
                    .sockets
                    .get_mut::<dns::Socket>(self.dns)
                    .get_query_result(q);
                if matches!(result, Err(dns::GetQueryResultError::Pending)) {
                    return true;
                }
                f.query = None;
                let ip = result.ok().and_then(|v| {
                    v.iter()
                        .map(|IpAddress::Ipv4(ip)| *ip)
                        .find(|ip| cfg.allows(*ip))
                });
                keep = ip.is_some_and(|ip| {
                    self.sockets
                        .get_mut::<tcp::Socket>(f.socket)
                        .connect(self.iface.context(), (ip, f.port), f.local)
                        .is_ok()
                });
                if !keep && let Some(tx) = f.ready.take() {
                    let _ = tx.send(Err(anyhow::anyhow!(
                        "VPN DNS failed or no IPv4 answer in AllowedIPs"
                    )));
                }
                progress = true;
            }
            let tcp = self.sockets.get_mut::<tcp::Socket>(f.socket);
            if keep && f.ready.is_some() {
                if tcp.state() == tcp::State::SynSent {
                    return true;
                }
                keep = tcp.may_send();
                if keep && let Some(tx) = f.ready.take() {
                    keep = tx.send(Ok(())).is_ok();
                }
            }
            if keep && tcp.can_recv() {
                let result = tcp.recv(|data| match Pin::new(&mut f.pipe).poll_write(cx, data) {
                    Poll::Ready(Ok(n)) => {
                        progress |= n > 0;
                        (n, n > 0)
                    }
                    Poll::Pending => (0, true),
                    Poll::Ready(Err(_)) => (0, false),
                });
                keep = result.unwrap_or(false);
            }
            if keep && !tcp.may_recv() && !f.finished {
                let _ = Pin::new(&mut f.pipe).poll_shutdown(cx);
                f.finished = true;
            }
            if keep && tcp.can_send() && !f.eof {
                let _ = tcp.send(|out| {
                    let mut buf = ReadBuf::new(out);
                    match Pin::new(&mut f.pipe).poll_read(cx, &mut buf) {
                        Poll::Ready(Ok(())) => {
                            let n = buf.filled().len();
                            f.eof = n == 0;
                            progress = true;
                            (n, ())
                        }
                        Poll::Ready(Err(_)) => {
                            keep = false;
                            (0, ())
                        }
                        Poll::Pending => (0, ()),
                    }
                });
                if f.eof {
                    tcp.close();
                }
            }
            if !keep && tcp.is_active() {
                // Leave the socket in the set for one poll to emit its reset.
                tcp.abort();
                progress = true;
                return true;
            }
            if keep && tcp.is_active() {
                return true;
            }
            if let Some(q) = f.query.take() {
                self.sockets
                    .get_mut::<dns::Socket>(self.dns)
                    .cancel_query(q);
            }
            if let Some(tx) = f.ready.take() {
                let _ = tx.send(Err(anyhow::anyhow!("VPN TCP connection refused or closed")));
            }
            self.sockets.remove(f.socket);
            progress = true;
            false
        });
        if progress {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}
async fn run(cfg: &Settings, rx: &mut mpsc::Receiver<Open>) -> Result<()> {
    let outer = timeout(
        Duration::from_secs(8),
        tokio::net::lookup_host((cfg.endpoint.0.as_str(), cfg.endpoint.1)),
    )
    .await??
    .find(|a| a.is_ipv4())
    .context("VPN endpoint has no IPv4 address")?;
    let udp = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    // Allow several stream windows to arrive while the executor services other sessions.
    socket2::SockRef::from(&udp).set_recv_buffer_size(1024 * 1024)?;
    udp.connect(outer).await?;
    let mut tunnel = Tunn::new(
        StaticSecret::from(*cfg.key),
        PublicKey::from(cfg.peer),
        cfg.psk.as_deref().copied(),
        cfg.keepalive,
        rand::random::<u32>() >> 8,
        None,
    );
    let mut stack = Stack::new(cfg);
    let mut input = [0; 2048];
    let mut output = [0; 2048];
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let start = Clock::now();
    let mut closing = false;
    loop {
        if closing {
            for flow in &stack.flows {
                stack.sockets.get_mut::<tcp::Socket>(flow.socket).abort();
            }
        }
        let now = Instant::from_micros(start.elapsed().as_micros() as i64);
        stack.iface.poll(now, &mut stack.link, &mut stack.sockets);
        while let Some(ip) = stack.link.outgoing.pop_front() {
            // Enforce the route on actual packets too, including DNS and TCP replies.
            if ip.len() < 20 || !cfg.allows(Ipv4Addr::new(ip[16], ip[17], ip[18], ip[19])) {
                continue;
            }
            if let TunnResult::WriteToNetwork(bytes) = tunnel.encapsulate(&ip, &mut output) {
                udp.send(bytes).await?;
            }
        }
        if closing {
            return Ok(());
        }
        let delay = stack
            .iface
            .poll_delay(now, &stack.sockets)
            .map_or(Duration::from_millis(100), |d| {
                Duration::from_micros(d.total_micros())
            });
        tokio::select! {
            open = rx.recv() => match open {
                Some(request) => stack.open(request),
                None => closing = true,
            },
            _ = tick.tick() => match tunnel.update_timers(&mut output) {
                TunnResult::WriteToNetwork(bytes) => { udp.send(bytes).await?; }
                TunnResult::Err(_) => bail!("VPN handshake expired"),
                _ => ()
            },
            _ = poll_fn(|cx| stack.pump(cfg, cx)) => (),
            _ = tokio::time::sleep(delay) => (),
            result = udp.recv(&mut input) => {
                let n = result?;
                if n == 0 { continue; }
                let mut packet = &input[..n];
                loop {
                    match tunnel.decapsulate(Some(outer.ip()), packet, &mut output) {
                        TunnResult::WriteToNetwork(bytes) => {
                            udp.send(bytes).await?;
                            // An empty input drains packets queued during the handshake.
                            packet = &[];
                        }
                        TunnResult::WriteToTunnelV4(ip, source) => {
                            if (20..=cfg.mtu).contains(&ip.len())
                                && cfg.allows(source)
                                && ip[16..20] == cfg.addr.octets()
                                && stack.link.incoming.len() < 32
                            {
                                stack.link.incoming.push_back(ip.to_vec());
                            }
                            break;
                        }
                        _ => break,
                    }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests;
