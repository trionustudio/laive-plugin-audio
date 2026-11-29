//! Descoberta e inscrição de streams do Laive Link na rede local.
//!
//! Cada máquina com a ponte ligada escuta anúncios de stream na porta de descoberta. Quem publica
//! anuncia por broadcast a cada 2 s. Quem quer receber escolhe um stream **pelo nome**: manda
//! `Subscribe` ao publicador a cada segundo (estado "mole": sem renovação, a inscrição expira e o
//! áudio para sozinho). Tudo é assinado com o código da rede, então só máquinas com o mesmo código
//! se enxergam e ninguém de fora anuncia ou assina nada.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use laive_core::bridge::{BridgeBody, BridgeKey, BridgePacket, StreamInfo, Subscription};

pub const DISCOVERY_PORT: u16 = 7322;
pub const MAX_EXTRA: usize = laive_core::bridge::MAX_EXTRA_ADDRS;
const ANNOUNCE_EVERY: Duration = Duration::from_secs(2);
const SUBSCRIBE_EVERY: Duration = Duration::from_secs(1);
/// Sem anúncio por este tempo = o stream saiu da rede.
const STREAM_TTL: Duration = Duration::from_secs(7);
/// Sem renovação por este tempo = o destino saiu.
const SUBSCRIBER_TTL: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(5);

#[derive(Debug, Clone)]
pub struct LocalStream {
    pub stream_id: u32,
    pub info: StreamInfo,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteStream {
    pub stream_id: u32,
    pub info: StreamInfo,
    /// Endereço de descoberta de quem publica (para onde vai o `Subscribe`).
    pub host: SocketAddr,
}

#[derive(Default)]
struct State {
    directory: HashMap<u32, (RemoteStream, Instant)>,
    /// Onde mandar o áudio do stream local: IP de quem assinou + a porta de áudio dele, com os
    /// outros IPv4 que ele anunciou (outras placas).
    subscribers: HashMap<SocketAddr, (Instant, Vec<Ipv4Addr>)>,
    wanted: Option<String>,
}

pub struct Discovery {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    join: Mutex<Option<JoinHandle<()>>>,
}

/// IPv4 de cada placa ativa: (endereço, máscara, broadcast). Sem loopback nem link-local.
pub fn local_ipv4() -> Vec<(Ipv4Addr, Ipv4Addr, Option<Ipv4Addr>)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(v4) if !v4.ip.is_loopback() && !v4.ip.is_link_local() => {
                Some((v4.ip, v4.netmask, v4.broadcast))
            }
            _ => None,
        })
        .collect()
}

/// Broadcast global mais o broadcast real de cada placa (calculado pela máscara dela, não por `/24`).
pub fn broadcast_targets(port: u16) -> Vec<SocketAddr> {
    let mut targets = vec![SocketAddr::new(Ipv4Addr::BROADCAST.into(), port)];
    for (ip, mask, bcast) in local_ipv4() {
        let b = bcast.unwrap_or_else(|| Ipv4Addr::from(u32::from(ip) | !u32::from(mask)));
        let t = SocketAddr::new(b.into(), port);
        if !targets.contains(&t) {
            targets.push(t);
        }
    }
    targets
}

fn same_subnet(a: Ipv4Addr, b: Ipv4Addr, mask: Ipv4Addr) -> bool {
    u32::from(a) & u32::from(mask) == u32::from(b) & u32::from(mask)
}

/// Dos IPs extras que o destino anunciou, fica com os que esta máquina alcança diretamente (estão na
/// sub-rede de alguma placa local) e que não são o IP principal: cada um é um caminho redundante.
pub fn reachable_extras(extras: &[Ipv4Addr], primary: IpAddr, locals: &[(Ipv4Addr, Ipv4Addr, Option<Ipv4Addr>)]) -> Vec<Ipv4Addr> {
    extras
        .iter()
        .copied()
        .filter(|e| IpAddr::V4(*e) != primary && locals.iter().any(|(ip, mask, _)| same_subnet(*e, *ip, *mask)))
        .collect()
}

impl Discovery {
    /// `local`: stream que esta máquina publica (anunciado). `listen_port`: porta de áudio em que
    /// esta máquina recebe quando assina algo.
    pub fn start(
        sock: UdpSocket,
        key: BridgeKey,
        targets: Vec<SocketAddr>,
        local: Option<LocalStream>,
        listen_port: u16,
        extra_addrs: Vec<Ipv4Addr>,
    ) -> Result<Self, String> {
        sock.set_nonblocking(true).map_err(|e| e.to_string())?;
        sock.set_broadcast(true).map_err(|e| e.to_string())?;
        let state = Arc::new(Mutex::new(State::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (st, sp) = (state.clone(), stop.clone());
        let join = thread::Builder::new()
            .name("laive-discovery".into())
            .spawn(move || run(&sock, &key, &targets, local.as_ref(), (listen_port, extra_addrs), &st, &sp))
            .map_err(|e| e.to_string())?;
        Ok(Self { state, stop, join: Mutex::new(Some(join)) })
    }

    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut self.state.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn set_wanted(&self, name: Option<String>) {
        self.with(|s| s.wanted = name.filter(|n| !n.trim().is_empty()));
    }

    pub fn wanted(&self) -> Option<String> {
        self.with(|s| s.wanted.clone())
    }

    /// Streams de outras máquinas vistos agora, em ordem de nome.
    pub fn streams(&self) -> Vec<RemoteStream> {
        self.with(|s| {
            let mut all: Vec<RemoteStream> = s.directory.values().map(|(r, _)| r.clone()).collect();
            all.sort_by(|a, b| (&a.info.name, a.host).cmp(&(&b.info.name, b.host)));
            all
        })
    }

    /// O stream escolhido pelo nome. Se o publicador reiniciou e há dois com o mesmo nome, vale o
    /// que anunciou por último.
    pub fn selected(&self) -> Option<RemoteStream> {
        self.with(|s| {
            let name = s.wanted.as_ref()?;
            s.directory
                .values()
                .filter(|(r, _)| &r.info.name == name)
                .max_by_key(|(_, seen)| *seen)
                .map(|(r, _)| r.clone())
        })
    }

    /// Destinos de áudio de quem assinou o stream local.
    pub fn subscribers(&self) -> Vec<SocketAddr> {
        let locals = local_ipv4();
        self.with(|s| {
            let mut all: Vec<SocketAddr> = Vec::new();
            for (primary, (_, extras)) in &s.subscribers {
                all.push(*primary);
                all.extend(
                    reachable_extras(extras, primary.ip(), &locals).into_iter().map(|e| SocketAddr::new(e.into(), primary.port())),
                );
            }
            all.sort();
            all.dedup();
            all
        })
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.lock().ok().and_then(|mut j| j.take()) {
            let _ = join.join();
        }
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn send(sock: &UdpSocket, key: &BridgeKey, stream_id: u32, seq: &mut u32, body: BridgeBody, to: SocketAddr) {
    *seq = seq.wrapping_add(1);
    // Falha de envio (rede fora do ar) é transitória: o próximo ciclo tenta de novo.
    let _ = sock.send_to(&BridgePacket::control(stream_id, *seq, body).encode(key), to);
}

fn run(
    sock: &UdpSocket,
    key: &BridgeKey,
    targets: &[SocketAddr],
    local: Option<&LocalStream>,
    (listen_port, extra_addrs): (u16, Vec<Ipv4Addr>),
    state: &Mutex<State>,
    stop: &AtomicBool,
) {
    let mut buf = [0u8; 2048];
    let mut seq = 0u32;
    let mut next_announce = Instant::now();
    let mut next_subscribe = Instant::now();
    let mut subscribed_to: Option<(u32, SocketAddr)> = None;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());

    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();

        loop {
            match sock.recv_from(&mut buf) {
                Ok((n, from)) => {
                    let Ok(packet) = BridgePacket::decode(&buf[..n], key) else { continue };
                    match packet.body {
                        // O próprio anúncio volta pelo broadcast: ignora.
                        BridgeBody::Announce(info) if local.is_none_or(|l| l.stream_id != packet.stream_id) => {
                            let remote = RemoteStream { stream_id: packet.stream_id, info, host: from };
                            lock().directory.insert(packet.stream_id, (remote, now));
                        }
                        BridgeBody::Subscribe(Subscription { listen_port, active, extra_addrs })
                            if local.is_some_and(|l| l.stream_id == packet.stream_id) =>
                        {
                            let audio_to = SocketAddr::new(from.ip(), listen_port);
                            let mut s = lock();
                            if active {
                                s.subscribers.insert(audio_to, (now, extra_addrs));
                            } else {
                                s.subscribers.remove(&audio_to);
                            }
                        }
                        _ => {}
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::ConnectionReset | ErrorKind::ConnectionRefused) => {}
                Err(_) => break,
            }
        }

        if now >= next_announce {
            next_announce = now + ANNOUNCE_EVERY;
            if let Some(l) = local {
                for to in targets {
                    send(sock, key, l.stream_id, &mut seq, BridgeBody::Announce(l.info.clone()), *to);
                }
            }
        }

        if now >= next_subscribe {
            next_subscribe = now + SUBSCRIBE_EVERY;
            let wanted = {
                let s = lock();
                s.wanted.as_ref().and_then(|name| {
                    s.directory
                        .values()
                        .filter(|(r, _)| &r.info.name == name)
                        .max_by_key(|(_, seen)| *seen)
                        .map(|(r, _)| (r.stream_id, r.host))
                })
            };
            if subscribed_to != wanted
                && let Some((id, host)) = subscribed_to
            {
                send(sock, key, id, &mut seq, BridgeBody::Subscribe(Subscription { listen_port, active: false, extra_addrs: vec![] }), host);
            }
            if let Some((id, host)) = wanted {
                send(sock, key, id, &mut seq, BridgeBody::Subscribe(Subscription { listen_port, active: true, extra_addrs: extra_addrs.clone() }), host);
            }
            subscribed_to = wanted;
        }

        {
            let mut s = lock();
            s.directory.retain(|_, (_, seen)| now.duration_since(*seen) < STREAM_TTL);
            s.subscribers.retain(|_, (seen, _)| now.duration_since(*seen) < SUBSCRIBER_TTL);
        }
        thread::sleep(POLL);
    }

    // Saída limpa: o publicador para de mandar áudio na hora, sem esperar a inscrição expirar.
    if let Some((id, host)) = subscribed_to {
        send(sock, key, id, &mut seq, BridgeBody::Subscribe(Subscription { listen_port, active: false, extra_addrs: vec![] }), host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sock() -> (UdpSocket, SocketAddr) {
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = s.local_addr().unwrap();
        (s, addr)
    }

    fn info(name: &str) -> StreamInfo {
        StreamInfo { name: name.to_string(), channels: 2, flows: 1, content: laive_core::model::BridgeContent::Master }
    }

    fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(6) {
            if cond() {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("tempo esgotado esperando: {what}");
    }

    #[test]
    fn publisher_is_listed_and_subscription_follows_the_name() {
        let _realtime = crate::net_bridge::REALTIME_TEST.lock().unwrap_or_else(|error| error.into_inner());
        let key = BridgeKey::from_code("culto-2024");
        let ((sa, aa), (sb, ab)) = (sock(), sock());
        let publisher = Discovery::start(
            sa,
            key.clone(),
            vec![ab],
            Some(LocalStream { stream_id: 11, info: info("Master ST") }),
            0,
            vec![],
        )
        .unwrap();
        let listener = Discovery::start(sb, key, vec![], None, 7321, vec![]).unwrap();

        wait_for("anúncio chegar", || listener.streams().len() == 1);
        let seen = listener.streams().remove(0);
        assert_eq!((seen.stream_id, seen.info.name.as_str(), seen.host), (11, "Master ST", aa));
        assert!(listener.selected().is_none(), "sem nome escolhido não há seleção");
        assert!(publisher.subscribers().is_empty());

        listener.set_wanted(Some("Master ST".into()));
        wait_for("inscrição chegar", || publisher.subscribers() == vec![SocketAddr::new(ab.ip(), 7321)]);
        assert_eq!(listener.selected().map(|s| s.stream_id), Some(11));

        listener.set_wanted(None);
        wait_for("inscrição cancelada", || publisher.subscribers().is_empty());
        assert!(listener.selected().is_none());

        publisher.stop();
        listener.stop();
    }

    #[test]
    fn subscribing_to_an_unknown_name_does_nothing_until_it_appears() {
        let _realtime = crate::net_bridge::REALTIME_TEST.lock().unwrap_or_else(|error| error.into_inner());
        let key = BridgeKey::from_code("culto-2024");
        let ((sa, _), (sb, ab)) = (sock(), sock());
        let listener = Discovery::start(sb, key.clone(), vec![], None, 7321, vec![]).unwrap();
        listener.set_wanted(Some("Palco".into()));
        thread::sleep(Duration::from_millis(300));
        assert!(listener.selected().is_none());

        // O stream aparece depois: a inscrição acontece sozinha.
        let publisher = Discovery::start(sa, key, vec![ab], Some(LocalStream { stream_id: 5, info: info("Palco") }), 0, vec![]).unwrap();
        wait_for("inscrição automática", || publisher.subscribers().len() == 1);
        publisher.stop();
        listener.stop();
    }

    #[test]
    fn a_different_network_code_sees_nothing_and_cannot_subscribe() {
        let _realtime = crate::net_bridge::REALTIME_TEST.lock().unwrap_or_else(|error| error.into_inner());
        let ((sa, _), (sb, ab)) = (sock(), sock());
        let publisher = Discovery::start(
            sa,
            BridgeKey::from_code("culto-2024"),
            vec![ab],
            Some(LocalStream { stream_id: 1, info: info("Master ST") }),
            0,
            vec![],
        )
        .unwrap();
        let stranger = Discovery::start(sb, BridgeKey::from_code("outra-igreja"), vec![], None, 7321, vec![]).unwrap();
        stranger.set_wanted(Some("Master ST".into()));
        thread::sleep(Duration::from_millis(2500));
        assert!(stranger.streams().is_empty());
        assert!(publisher.subscribers().is_empty());
        publisher.stop();
        stranger.stop();
    }

    #[test]
    fn broadcast_targets_include_the_global_address() {
        let targets = broadcast_targets(DISCOVERY_PORT);
        assert_eq!(targets[0], SocketAddr::new(Ipv4Addr::BROADCAST.into(), DISCOVERY_PORT));
    }

    #[test]
    fn second_network_is_used_only_when_the_source_reaches_it() {
        let a = Ipv4Addr::new(192, 168, 1, 10);
        let b = Ipv4Addr::new(10, 0, 1, 10);
        let mask = Ipv4Addr::new(255, 255, 255, 0);
        let locals = [(a, mask, None), (b, mask, None)];
        let dest_a = Ipv4Addr::new(192, 168, 1, 20);
        let dest_b = Ipv4Addr::new(10, 0, 1, 20);
        let vpn = Ipv4Addr::new(172, 16, 5, 9);
        // O destino anuncia as três; a fonte só alcança a rede B (a A já é o IP principal).
        assert_eq!(reachable_extras(&[dest_a, dest_b, vpn], dest_a.into(), &locals), vec![dest_b]);
        assert!(reachable_extras(&[dest_b], dest_a.into(), &locals[..1]).is_empty(), "sem placa na rede B não há caminho");
        // Máscara real, não /24: a broadcast de 10.0.0.0/16 não é x.y.z.255.
        let wide = Ipv4Addr::new(255, 255, 0, 0);
        assert!(reachable_extras(&[Ipv4Addr::new(10, 0, 7, 7)], dest_a.into(), &[(Ipv4Addr::new(10, 0, 1, 10), wide, None)]).len() == 1);
    }
}
