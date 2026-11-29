//! Pareamento por 1 clique: o destino recebe o código da rede da fonte sem ninguém digitar nada.
//!
//! O destino manda um pedido por broadcast com uma chave pública efêmera (X25519). A fonte responde
//! na hora com a própria chave pública (`OFFER`); os dois lados combinam a chave e mostram o mesmo
//! PIN de 4 dígitos. O usuário confere os PINs e só então clica em Aceitar na fonte, que envia o código
//! da rede cifrado (ChaCha20-Poly1305). Quem apenas escuta não lê o código, e um intruso no meio da
//! conversa acaba com um PIN diferente em cada tela.

use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use laive_core::model::BridgeContent;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305};
use ring::agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, X25519};
use ring::digest::{Context, SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

pub const PAIR_PORT: u16 = 7323;
const MAGIC: &[u8; 4] = b"LVPR";
const REQ: u8 = 1;
const GRANT: u8 = 2;
const OFFER: u8 = 3;
const NAME_MAX: usize = 48;
/// Quanto tempo o destino fica pedindo depois do clique.
const SEARCH_FOR: Duration = Duration::from_secs(60);
/// Um pedido que a fonte não respondeu some da tela depois disto.
const REQUEST_TTL: Duration = Duration::from_secs(20);
const RESEND_EVERY: Duration = Duration::from_secs(1);
const TAG_LEN: usize = 16;

type Id = [u8; 8];
type Public = [u8; 32];

/// O que a fonte entrega ao destino: o suficiente para ele ligar e assinar o stream sozinho.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Payload {
    pub code: String,
    pub stream_name: String,
    pub content: BridgeContent,
}

struct Search {
    id: Id,
    private: Option<EphemeralPrivateKey>,
    public: Public,
    until: Instant,
    /// Preenchidos quando a fonte responde com a chave pública dela.
    key: Option<LessSafeKey>,
    pin: Option<String>,
}

struct Incoming {
    id: Id,
    from: SocketAddr,
    name: String,
    at: Instant,
    pin: String,
    key: Option<LessSafeKey>,
    offer: Vec<u8>,
}

#[derive(Default)]
struct State {
    search: Option<Search>,
    incoming: Option<Incoming>,
    granted: Option<Payload>,
}

pub struct Pairing {
    sock: Arc<UdpSocket>,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
}

fn lock(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

fn new_search(until: Instant) -> Option<Search> {
    let rng = SystemRandom::new();
    let private = EphemeralPrivateKey::generate(&X25519, &rng).ok()?;
    let public: Public = private.compute_public_key().ok()?.as_ref().try_into().ok()?;
    let mut id = [0u8; 8];
    rng.fill(&mut id).ok()?;
    Some(Search { id, private: Some(private), public, until, key: None, pin: None })
}

fn hash(label: &[u8], shared: &[u8], id: &Id, receiver: &Public, source: &Public) -> ring::digest::Digest {
    let mut ctx = Context::new(&SHA256);
    for part in [label, shared, id, receiver, source] {
        ctx.update(part);
    }
    ctx.finish()
}

/// Chave de cifra do código e PIN de conferência: dependem do segredo combinado, do pedido e das
/// duas chaves públicas. Quem fica no meio tem um segredo diferente com cada lado, logo PINs diferentes.
fn derive(shared: &[u8], id: &Id, receiver: &Public, source: &Public) -> Option<(LessSafeKey, String)> {
    let key = UnboundKey::new(&CHACHA20_POLY1305, hash(b"laive-pair-v1", shared, id, receiver, source).as_ref()).ok()?;
    let digest = hash(b"laive-pair-pin", shared, id, receiver, source);
    let pin = u32::from_be_bytes(digest.as_ref()[..4].try_into().ok()?) % 10_000;
    Some((LessSafeKey::new(key), format!("{pin:04}")))
}

fn agree(private: EphemeralPrivateKey, peer: &Public, id: &Id, receiver: &Public, source: &Public) -> Option<(LessSafeKey, String)> {
    agree_ephemeral(private, &UnparsedPublicKey::new(&X25519, peer), |shared| derive(shared, id, receiver, source)).ok().flatten()
}

fn local_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|n| n.trim().chars().take(NAME_MAX).collect::<String>())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Receptor Laive".to_string())
}

impl Pairing {
    /// Escuta na porta de pareamento. `Err` se a porta estiver ocupada (o pareamento fica indisponível).
    pub fn start() -> Result<Self, String> {
        let sock = UdpSocket::bind(("0.0.0.0", PAIR_PORT)).map_err(|e| format!("Pareamento indisponível (porta {PAIR_PORT}): {e}"))?;
        Self::start_on(sock, None, local_name())
    }

    /// `targets`: para onde mandar os pedidos; `None` = broadcast de cada placa.
    fn start_on(sock: UdpSocket, targets: Option<Vec<SocketAddr>>, name: String) -> Result<Self, String> {
        sock.set_nonblocking(true).map_err(|e| e.to_string())?;
        sock.set_broadcast(true).map_err(|e| e.to_string())?;
        let sock = Arc::new(sock);
        let state = Arc::new(Mutex::new(State::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (s, st, sp) = (sock.clone(), state.clone(), stop.clone());
        thread::Builder::new()
            .name("laive-pairing".into())
            .spawn(move || run(&s, &st, &sp, targets, &name))
            .map_err(|e| e.to_string())?;
        Ok(Self { sock, state, stop })
    }

    /// Destino: começa a pedir o código a qualquer fonte da rede.
    pub fn search(&self) {
        let mut s = lock(&self.state);
        s.granted = None;
        s.search = new_search(Instant::now() + SEARCH_FOR);
    }

    pub fn cancel(&self) {
        lock(&self.state).search = None;
    }

    pub fn searching(&self) -> bool {
        lock(&self.state).search.is_some()
    }

    /// Fonte: quem está pedindo o código agora (nome, IP, PIN de conferência).
    pub fn incoming(&self) -> Option<(String, IpAddr, String)> {
        lock(&self.state).incoming.as_ref().map(|i| (i.name.clone(), i.from.ip(), i.pin.clone()))
    }

    /// Destino: PIN de conferência, assim que a fonte responde. Deve ser igual ao da tela da fonte.
    pub fn pin(&self) -> Option<String> {
        lock(&self.state).search.as_ref().and_then(|x| x.pin.clone())
    }

    pub fn decline(&self) {
        lock(&self.state).incoming = None;
    }

    /// Fonte: manda o código cifrado a quem pediu.
    pub fn accept(&self, payload: &Payload) -> Result<(), String> {
        let mut incoming = lock(&self.state).incoming.take().ok_or("Nenhum pedido de pareamento pendente.")?;
        let fail = || "Falha ao cifrar o pareamento.".to_string();
        let key = incoming.key.take().ok_or_else(fail)?;
        let mut nonce = [0u8; 12];
        SystemRandom::new().fill(&mut nonce).map_err(|_| fail())?;
        let mut sealed = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
        key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(incoming.id), &mut sealed)
            .map_err(|_| fail())?;
        let mut packet = [MAGIC.as_slice(), &[GRANT], &incoming.id, &nonce].concat();
        packet.extend_from_slice(&sealed);
        self.sock.send_to(&packet, incoming.from).map_err(|e| format!("Não foi possível responder ao receptor: {e}"))?;
        Ok(())
    }

    /// Destino: o código recebido, uma única vez.
    pub fn take_granted(&self) -> Option<Payload> {
        lock(&self.state).granted.take()
    }
}

impl Drop for Pairing {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn run(sock: &UdpSocket, state: &Mutex<State>, stop: &AtomicBool, targets: Option<Vec<SocketAddr>>, name: &str) {
    let mut buf = [0u8; 512];
    let mut next_request = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        loop {
            match sock.recv_from(&mut buf) {
                Ok((n, from)) => handle(&buf[..n], from, state, sock),
                Err(e) if matches!(e.kind(), ErrorKind::ConnectionReset | ErrorKind::ConnectionRefused) => {}
                Err(_) => break,
            }
        }
        let now = Instant::now();
        let request = {
            let mut s = lock(state);
            if s.search.as_ref().is_some_and(|x| now >= x.until) {
                s.search = None;
            }
            if s.incoming.as_ref().is_some_and(|i| now.duration_since(i.at) > REQUEST_TTL) {
                s.incoming = None;
            }
            s.search.as_ref().map(|x| [MAGIC.as_slice(), &[REQ], &x.id, &x.public, name.as_bytes()].concat())
        };
        if now >= next_request {
            next_request = now + RESEND_EVERY;
            if let Some(packet) = request {
                let to = targets.clone().unwrap_or_else(|| crate::discovery::broadcast_targets(PAIR_PORT));
                for addr in to {
                    // Falha de envio (rede fora do ar) é transitória: o próximo ciclo tenta de novo.
                    let _ = sock.send_to(&packet, addr);
                }
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn handle(data: &[u8], from: SocketAddr, state: &Mutex<State>, sock: &UdpSocket) {
    let _ = try_handle(data, from, state, sock);
}

fn try_handle(data: &[u8], from: SocketAddr, state: &Mutex<State>, sock: &UdpSocket) -> Option<()> {
    if data.len() < 13 || &data[..4] != MAGIC {
        return None;
    }
    let id: Id = data[5..13].try_into().ok()?;
    match data[4] {
        // Fonte: um receptor pede o código. Responde na hora com a chave pública (a oferta) e guarda o PIN.
        REQ if data.len() >= 45 => {
            let receiver: Public = data[13..45].try_into().ok()?;
            let mut s = lock(state);
            // O próprio pedido volta pelo broadcast: ignora.
            if s.search.as_ref().is_some_and(|x| x.id == id) {
                return None;
            }
            // Pedido repetido (o receptor insiste a cada segundo): mesma oferta, mesmo PIN.
            if let Some(i) = s.incoming.as_mut().filter(|i| i.id == id) {
                i.at = Instant::now();
                let _ = sock.send_to(&i.offer, from);
                return Some(());
            }
            let private = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).ok()?;
            let source: Public = private.compute_public_key().ok()?.as_ref().try_into().ok()?;
            let (key, pin) = agree(private, &receiver, &id, &receiver, &source)?;
            let offer = [MAGIC.as_slice(), &[OFFER], &id, &source].concat();
            let _ = sock.send_to(&offer, from);
            let name: String = String::from_utf8_lossy(&data[45..]).trim().chars().filter(|c| !c.is_control()).take(NAME_MAX).collect();
            let name = if name.is_empty() { "Receptor".to_string() } else { name };
            s.incoming = Some(Incoming { id, from, name, at: Instant::now(), pin, key: Some(key), offer });
        }
        // Destino: a fonte respondeu. Combina a chave e mostra o PIN para conferir.
        OFFER if data.len() >= 45 => {
            let source: Public = data[13..45].try_into().ok()?;
            let mut s = lock(state);
            let search = s.search.as_mut().filter(|x| x.id == id && x.key.is_none())?;
            let until = search.until;
            let receiver = search.public;
            let private = search.private.take()?;
            match agree(private, &source, &id, &receiver, &source) {
                Some((key, pin)) => {
                    search.key = Some(key);
                    search.pin = Some(pin);
                }
                None => s.search = new_search(until),
            }
        }
        // Destino: o código cifrado, enviado depois que o usuário aceitou na fonte.
        GRANT if data.len() >= 25 + TAG_LEN => {
            let nonce: [u8; 12] = data[13..25].try_into().ok()?;
            let mut s = lock(state);
            let search = s.search.as_mut().filter(|x| x.id == id)?;
            let until = search.until;
            let key = search.key.take()?;
            let mut sealed = data[25..].to_vec();
            let payload = key
                .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(id), &mut sealed)
                .ok()
                .and_then(|plain| serde_json::from_slice::<Payload>(plain).ok());
            match payload {
                Some(payload) => {
                    s.granted = Some(payload);
                    s.search = None;
                }
                // Resposta inválida (de um intruso): recomeça com chave nova, sem perder o tempo restante.
                None => s.search = new_search(until),
            }
        }
        _ => {}
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sock() -> (UdpSocket, SocketAddr) {
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = s.local_addr().unwrap();
        (s, addr)
    }

    fn wait_for<T>(what: &str, mut probe: impl FnMut() -> Option<T>) -> T {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(6) {
            if let Some(v) = probe() {
                return v;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("tempo esgotado esperando: {what}");
    }

    fn payload() -> Payload {
        Payload { code: "codigo-secreto-da-igreja".into(), stream_name: "Master ST".into(), content: BridgeContent::Master }
    }

    #[test]
    fn code_reaches_the_receiver_only_after_the_source_accepts_and_pins_match() {
        let ((sa, aa), (sb, _)) = (sock(), sock());
        let source = Pairing::start_on(sa, None, "Mesa".into()).unwrap();
        let receiver = Pairing::start_on(sb, Some(vec![aa]), "Mac do OBS".into()).unwrap();

        receiver.search();
        let (name, ip, source_pin) = wait_for("pedido chegar", || source.incoming());
        assert_eq!((name.as_str(), ip.is_loopback()), ("Mac do OBS", true));
        let receiver_pin = wait_for("oferta chegar", || receiver.pin());
        assert_eq!(receiver_pin, source_pin, "os dois lados mostram o mesmo PIN");
        assert_eq!(source_pin.len(), 4);
        thread::sleep(Duration::from_millis(1500));
        assert_eq!(source.incoming().map(|i| i.2), Some(source_pin), "pedido repetido não troca o PIN");
        assert!(receiver.take_granted().is_none(), "sem aceitar, nada é entregue");

        source.accept(&payload()).unwrap();
        assert_eq!(wait_for("código chegar", || receiver.take_granted()), payload());
        assert!(!receiver.searching());
        assert!(source.incoming().is_none());
    }

    #[test]
    fn declined_request_never_delivers_and_accept_without_request_fails() {
        let ((sa, aa), (sb, _)) = (sock(), sock());
        let source = Pairing::start_on(sa, None, "Mesa".into()).unwrap();
        let receiver = Pairing::start_on(sb, Some(vec![aa]), "Intruso".into()).unwrap();
        assert!(source.accept(&payload()).is_err());
        receiver.search();
        wait_for("pedido chegar", || source.incoming());
        source.decline();
        assert!(source.accept(&payload()).is_err());
        thread::sleep(Duration::from_millis(300));
        assert!(receiver.take_granted().is_none());
    }

    #[test]
    fn intruder_in_the_middle_gets_a_different_pin_and_a_forged_grant_is_rejected() {
        let ((sa, aa), (sb, ab)) = (sock(), sock());
        let receiver = Pairing::start_on(sb, Some(vec![aa]), "Mac".into()).unwrap();
        receiver.search();
        // O intruso recebe o pedido e responde com a chave dele no lugar da fonte verdadeira.
        sa.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut buf = [0u8; 512];
        let (n, _) = sa.recv_from(&mut buf).unwrap();
        assert!(n > 45);
        let id: Id = buf[5..13].try_into().unwrap();
        let receiver_pub: Public = buf[13..45].try_into().unwrap();
        let private = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).unwrap();
        let intruder_pub: Public = private.compute_public_key().unwrap().as_ref().try_into().unwrap();
        let (_, intruder_pin) = agree(private, &receiver_pub, &id, &receiver_pub, &intruder_pub).unwrap();
        sa.send_to(&[MAGIC.as_slice(), &[OFFER], &id, &intruder_pub].concat(), ab).unwrap();
        assert_eq!(wait_for("oferta chegar", || receiver.pin()), intruder_pin);
        // A fonte verdadeira (outra chave) mostra um PIN que não bate com o do receptor interceptado.
        let real = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).unwrap();
        let real_pub: Public = real.compute_public_key().unwrap().as_ref().try_into().unwrap();
        let (_, real_pin) = agree(real, &receiver_pub, &id, &receiver_pub, &real_pub).unwrap();
        assert_ne!(real_pin, intruder_pin);
        // Grant com lixo: recusado, e a busca recomeça com chave nova (sem PIN).
        let mut forged = [MAGIC.as_slice(), &[GRANT], &id, &[0u8; 12]].concat();
        forged.extend_from_slice(&[1u8; 40]);
        sa.send_to(&forged, ab).unwrap();
        thread::sleep(Duration::from_millis(300));
        assert!(receiver.take_granted().is_none());
        assert!(receiver.searching());
        assert!(receiver.pin().is_none());
    }
}
