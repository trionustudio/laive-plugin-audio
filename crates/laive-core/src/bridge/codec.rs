use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use ring::pbkdf2;
use thiserror::Error;

pub const BRIDGE_MAGIC: [u8; 2] = *b"LA";
pub const BRIDGE_VERSION: u8 = 3;
/// magic(2) versão(1) tipo(1) stream(4) fluxo(1) canais(1) formato(1) reservado(1) seq(4) taxa(4)
/// timestamp(8) payload(2) nonce(12). Tudo isso viaja em claro e é autenticado; o payload é cifrado.
pub const BRIDGE_HEADER_SIZE: usize = 42;
/// Tag de autenticação do ChaCha20-Poly1305.
pub const BRIDGE_TAG_SIZE: usize = 16;
/// Um fluxo carrega até 8 canais: com mais que isso o pacote de 1 ms estoura o MTU.
/// Streams maiores (ex.: 32 canais da X32) viajam como vários fluxos, alinhados pelo número de sequência.
pub const MAX_CHANNELS_PER_FLOW: usize = 8;
/// Payload máximo de áudio: pacote inteiro abaixo de ~1,3 KB, longe do MTU (1500 B).
pub const MAX_PAYLOAD_BYTES: usize = 1200;
/// 2,5 ms a 48 kHz: pacote padrão do perfil Programa.
pub const MAX_FRAMES_PER_PACKET: usize = 120;
/// Código curto cai em força bruta offline sobre pacotes capturados: exige 8 ou mais caracteres.
pub const MIN_CODE_LEN: usize = 8;
pub const MAX_STREAM_NAME: usize = 48;

const REPORT_SIZE: usize = 16;
const KIND_AUDIO: u8 = 0;
const KIND_REPORT: u8 = 1;
const KIND_ANNOUNCE: u8 = 2;
const KIND_SUBSCRIBE: u8 = 3;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum BridgeError {
    #[error("pacote muito curto: {0} bytes")]
    PacketTooShort(usize),
    #[error("assinatura inválida do protocolo Laive Bridge")]
    InvalidMagic,
    #[error("versão de protocolo não suportada: {0}")]
    UnsupportedVersion(u8),
    #[error("tipo de pacote desconhecido: {0}")]
    InvalidKind(u8),
    #[error("tamanho do pacote inconsistente")]
    BadLength,
    #[error("autenticação falhou (código da rede diferente?)")]
    BadAuth,
    #[error("payload inválido")]
    BadPayload,
}

/// Formato das amostras no fio. Dentro do programa tudo é `f32`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SampleFormat {
    /// 4 bytes por amostra: sem perda, o padrão em LAN.
    #[default]
    F32,
    /// 3 bytes por amostra: 25 % menos banda, para muitos canais.
    I24,
}

impl SampleFormat {
    pub fn bytes(self) -> usize {
        match self {
            Self::F32 => 4,
            Self::I24 => 3,
        }
    }

    fn wire(self) -> u8 {
        match self {
            Self::F32 => 0,
            Self::I24 => 1,
        }
    }

    fn from_wire(b: u8) -> Option<Self> {
        match b {
            0 => Some(Self::F32),
            1 => Some(Self::I24),
            _ => None,
        }
    }
}

/// Frames que cabem num pacote de áudio com esta configuração (no máximo 120 = 2,5 ms a 48 kHz).
pub fn frames_per_packet(channels: usize, format: SampleFormat) -> usize {
    (MAX_PAYLOAD_BYTES / (channels.max(1) * format.bytes())).clamp(1, MAX_FRAMES_PER_PACKET)
}

/// Chave derivada do código da rede digitado em todas as máquinas. Cifra (ChaCha20-Poly1305) e autentica.
///
/// O nonce de cada pacote é `sender (4 B, sorteado ao criar a chave) + contador (8 B)`. Os clones da
/// chave dividem o contador, então nenhum pacote do processo repete nonce; máquinas diferentes têm
/// `sender` diferente. Cópias do mesmo pacote (redundância) reaproveitam os mesmos bytes.
#[derive(Clone)]
pub struct BridgeKey {
    key: Arc<LessSafeKey>,
    sender: u32,
    counter: Arc<AtomicU64>,
}

impl BridgeKey {
    pub fn from_code(code: &str) -> Self {
        let mut secret = [0u8; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            NonZeroU32::new(200_000).expect("iterações > 0"),
            b"laive-bridge-v3",
            code.as_bytes(),
            &mut secret,
        );
        let unbound = UnboundKey::new(&CHACHA20_POLY1305, &secret).expect("chave de 32 bytes");
        let mut sender = [0u8; 4];
        SystemRandom::new().fill(&mut sender).expect("fonte de aleatoriedade do sistema");
        Self { key: Arc::new(LessSafeKey::new(unbound)), sender: u32::from_le_bytes(sender), counter: Arc::default() }
    }

    fn next_nonce(&self) -> [u8; NONCE_LEN] {
        let mut n = [0u8; NONCE_LEN];
        n[..4].copy_from_slice(&self.sender.to_le_bytes());
        n[4..].copy_from_slice(&self.counter.fetch_add(1, Ordering::Relaxed).to_le_bytes());
        n
    }
}

/// Relatório que o destino devolve à fonte (1 por segundo): confirma o link e mostra a qualidade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReceiverReport {
    pub received: u32,
    pub lost: u32,
    pub late: u32,
    pub buffer_ms: u32,
}

/// Anúncio de um stream: nome para a lista de seleção e quantos canais/fluxos ele tem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamInfo {
    pub name: String,
    /// Total de canais do stream (todos os fluxos).
    pub channels: u8,
    pub flows: u8,
    /// Que tipo de áudio é: a lista do destino só mostra o tipo que ele escolheu.
    pub content: crate::model::BridgeContent,
}

/// Pedido (renovado a cada segundo) de um destino para receber um stream: o publicador manda o áudio
/// para o IP de quem pediu, na porta `listen_port`. Sem renovação, a inscrição expira.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscription {
    pub listen_port: u16,
    /// `false` = cancelar agora.
    pub active: bool,
    /// Outros IPv4 do destino (outras placas): a fonte usa os que alcança como caminho redundante.
    pub extra_addrs: Vec<std::net::Ipv4Addr>,
}

/// No máximo 4 endereços extras na inscrição.
pub const MAX_EXTRA_ADDRS: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub enum BridgeBody {
    /// Frames intercalados (C1 C2 … C1 C2 …), `f32`.
    Audio(Vec<f32>),
    Report(ReceiverReport),
    Announce(StreamInfo),
    Subscribe(Subscription),
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgePacket {
    /// Muda a cada vez que a fonte inicia: o destino reinicia o buffer.
    pub stream_id: u32,
    /// Fluxo dentro do stream (0 = primeiro grupo de até 8 canais).
    pub flow: u8,
    /// Canais deste fluxo (áudio). 0 nos demais tipos.
    pub channels: u8,
    pub format: SampleFormat,
    pub seq: u32,
    pub sample_rate: u32,
    /// Posição do primeiro frame no stream, em µs desde o início da transmissão.
    pub timestamp_us: u64,
    pub body: BridgeBody,
}

impl BridgePacket {
    /// Pacote de áudio.
    #[allow(clippy::too_many_arguments)] // espelha os campos do cabeçalho, na ordem do fio
    pub fn audio(
        stream_id: u32,
        flow: u8,
        channels: u8,
        format: SampleFormat,
        seq: u32,
        sample_rate: u32,
        timestamp_us: u64,
        samples: Vec<f32>,
    ) -> Self {
        Self {
            stream_id,
            flow,
            channels,
            format,
            seq,
            sample_rate,
            timestamp_us,
            body: BridgeBody::Audio(samples),
        }
    }

    /// Pacote sem áudio (relatório ou anúncio).
    pub fn control(stream_id: u32, seq: u32, body: BridgeBody) -> Self {
        Self {
            stream_id,
            flow: 0,
            channels: 0,
            format: SampleFormat::F32,
            seq,
            sample_rate: 0,
            timestamp_us: 0,
            body,
        }
    }

    pub fn encode(&self, key: &BridgeKey) -> Vec<u8> {
        let mut payload = Vec::new();
        let kind = match &self.body {
            BridgeBody::Audio(samples) => {
                match self.format {
                    SampleFormat::F32 => samples.iter().for_each(|s| payload.extend_from_slice(&s.to_le_bytes())),
                    SampleFormat::I24 => samples.iter().for_each(|s| {
                        let v = (s.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32;
                        payload.extend_from_slice(&v.to_le_bytes()[..3]);
                    }),
                }
                KIND_AUDIO
            }
            BridgeBody::Report(r) => {
                for v in [r.received, r.lost, r.late, r.buffer_ms] {
                    payload.extend_from_slice(&v.to_le_bytes());
                }
                KIND_REPORT
            }
            BridgeBody::Announce(info) => {
                let name = &info.name.as_bytes()[..info.name.len().min(MAX_STREAM_NAME)];
                payload.push(name.len() as u8);
                payload.extend_from_slice(name);
                payload.push(info.channels);
                payload.push(info.flows);
                payload.push(info.content.wire());
                KIND_ANNOUNCE
            }
            BridgeBody::Subscribe(sub) => {
                payload.extend_from_slice(&sub.listen_port.to_le_bytes());
                payload.push(u8::from(sub.active));
                let extra = &sub.extra_addrs[..sub.extra_addrs.len().min(MAX_EXTRA_ADDRS)];
                payload.push(extra.len() as u8);
                extra.iter().for_each(|a| payload.extend_from_slice(&a.octets()));
                KIND_SUBSCRIBE
            }
        };

        let mut buf = Vec::with_capacity(BRIDGE_HEADER_SIZE + payload.len() + BRIDGE_TAG_SIZE);
        buf.extend_from_slice(&BRIDGE_MAGIC);
        buf.push(BRIDGE_VERSION);
        buf.push(kind);
        buf.extend_from_slice(&self.stream_id.to_le_bytes());
        buf.push(self.flow);
        buf.push(self.channels);
        buf.push(self.format.wire());
        buf.push(0);
        buf.extend_from_slice(&self.seq.to_le_bytes());
        buf.extend_from_slice(&self.sample_rate.to_le_bytes());
        buf.extend_from_slice(&self.timestamp_us.to_le_bytes());
        buf.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        let nonce = key.next_nonce();
        buf.extend_from_slice(&nonce);
        // O cabeçalho inteiro (com o nonce) é dado associado: autenticado, mas não cifrado.
        let header = buf.clone();
        buf.extend_from_slice(&payload);
        let tag = key
            .key
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(&header),
                &mut buf[BRIDGE_HEADER_SIZE..],
            )
            .expect("cifrar em memória não falha");
        buf.extend_from_slice(tag.as_ref());
        buf
    }

    /// Valida estrutura e autenticação antes de interpretar qualquer campo.
    pub fn decode(data: &[u8], key: &BridgeKey) -> Result<Self, BridgeError> {
        if data.len() < BRIDGE_HEADER_SIZE + BRIDGE_TAG_SIZE {
            return Err(BridgeError::PacketTooShort(data.len()));
        }
        if data[0..2] != BRIDGE_MAGIC {
            return Err(BridgeError::InvalidMagic);
        }
        if data[2] != BRIDGE_VERSION {
            return Err(BridgeError::UnsupportedVersion(data[2]));
        }
        let payload_len = usize::from(u16::from_le_bytes([data[28], data[29]]));
        if data.len() != BRIDGE_HEADER_SIZE + payload_len + BRIDGE_TAG_SIZE {
            return Err(BridgeError::BadLength);
        }
        let mut nonce = [0u8; NONCE_LEN];
        nonce.copy_from_slice(&data[30..42]);
        let mut plain = data[BRIDGE_HEADER_SIZE..].to_vec();
        let payload = key
            .key
            .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(&data[..BRIDGE_HEADER_SIZE]), &mut plain)
            .map_err(|_| BridgeError::BadAuth)?;

        let u32_at = |o: usize| u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
        let (flow, channels) = (data[8], data[9]);
        let format = SampleFormat::from_wire(data[10]).ok_or(BridgeError::BadPayload)?;
        let body = match data[3] {
            KIND_AUDIO => {
                let ch = usize::from(channels);
                if !(1..=MAX_CHANNELS_PER_FLOW).contains(&ch) {
                    return Err(BridgeError::BadPayload);
                }
                let frame_bytes = ch * format.bytes();
                if payload.is_empty()
                    || payload.len() % frame_bytes != 0
                    || payload.len() / frame_bytes > MAX_FRAMES_PER_PACKET
                {
                    return Err(BridgeError::BadPayload);
                }
                BridgeBody::Audio(match format {
                    SampleFormat::F32 => payload
                        .as_chunks::<4>().0.iter()
                        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                        .collect(),
                    SampleFormat::I24 => payload
                        .as_chunks::<3>().0.iter()
                        .map(|c| {
                            // Estende o sinal de 24 para 32 bits.
                            let v = i32::from_le_bytes([c[0], c[1], c[2], if c[2] & 0x80 != 0 { 0xFF } else { 0 }]);
                            v as f32 / 8_388_608.0
                        })
                        .collect(),
                })
            }
            KIND_REPORT => {
                if payload.len() != REPORT_SIZE {
                    return Err(BridgeError::BadPayload);
                }
                let at = |i: usize| {
                    u32::from_le_bytes([payload[i], payload[i + 1], payload[i + 2], payload[i + 3]])
                };
                BridgeBody::Report(ReceiverReport {
                    received: at(0),
                    lost: at(4),
                    late: at(8),
                    buffer_ms: at(12),
                })
            }
            KIND_ANNOUNCE => {
                let name_len = usize::from(*payload.first().ok_or(BridgeError::BadPayload)?);
                if name_len > MAX_STREAM_NAME || payload.len() != name_len + 4 {
                    return Err(BridgeError::BadPayload);
                }
                let name = std::str::from_utf8(&payload[1..1 + name_len]).map_err(|_| BridgeError::BadPayload)?;
                BridgeBody::Announce(StreamInfo {
                    name: name.to_string(),
                    channels: payload[1 + name_len],
                    flows: payload[2 + name_len],
                    content: crate::model::BridgeContent::from_wire(payload[3 + name_len]).ok_or(BridgeError::BadPayload)?,
                })
            }
            KIND_SUBSCRIBE => {
                let n = usize::from(*payload.get(3).ok_or(BridgeError::BadPayload)?);
                if n > MAX_EXTRA_ADDRS || payload.len() != 4 + n * 4 {
                    return Err(BridgeError::BadPayload);
                }
                BridgeBody::Subscribe(Subscription {
                    listen_port: u16::from_le_bytes([payload[0], payload[1]]),
                    active: payload[2] != 0,
                    extra_addrs: payload[4..].as_chunks::<4>().0.iter().map(|c| std::net::Ipv4Addr::new(c[0], c[1], c[2], c[3])).collect(),
                })
            }
            other => return Err(BridgeError::InvalidKind(other)),
        };
        Ok(Self {
            stream_id: u32_at(4),
            flow,
            channels,
            format,
            seq: u32_at(12),
            sample_rate: u32_at(16),
            timestamp_us: u64::from_le_bytes([
                data[20], data[21], data[22], data[23], data[24], data[25], data[26], data[27],
            ]),
            body,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(seq: u32) -> BridgePacket {
        BridgePacket::audio(7, 0, 2, SampleFormat::F32, seq, 48_000, 1_234_567, vec![0.25, -0.5, 0.75, -0.125])
    }

    #[test]
    fn roundtrip_audio_report_and_announce() {
        let key = BridgeKey::from_code("culto-2024");
        let pkt = audio(42);
        assert_eq!(BridgePacket::decode(&pkt.encode(&key), &key).unwrap(), pkt);

        let rep = BridgePacket::control(
            7,
            1,
            BridgeBody::Report(ReceiverReport { received: 10, lost: 2, late: 1, buffer_ms: 25 }),
        );
        assert_eq!(BridgePacket::decode(&rep.encode(&key), &key).unwrap(), rep);

        let ann = BridgePacket::control(
            7,
            2,
            BridgeBody::Announce(StreamInfo { name: "Master ST · Culto".into(), channels: 32, flows: 4, content: crate::model::BridgeContent::Inputs }),
        );
        assert_eq!(BridgePacket::decode(&ann.encode(&key), &key).unwrap(), ann);

        let sub = BridgePacket::control(7, 3, BridgeBody::Subscribe(Subscription {
                listen_port: 7321,
                active: true,
                extra_addrs: vec![std::net::Ipv4Addr::new(10, 0, 1, 20)],
            }),
        );
        assert_eq!(BridgePacket::decode(&sub.encode(&key), &key).unwrap(), sub);
    }

    #[test]
    fn multichannel_flow_and_int24_roundtrip() {
        let key = BridgeKey::from_code("abcd");
        let frames = frames_per_packet(8, SampleFormat::I24);
        assert!(frames >= 48, "um fluxo de 8 canais em int24 comporta 1 ms: {frames}");
        let samples: Vec<f32> = (0..frames * 8).map(|i| ((i % 17) as f32 - 8.0) / 8.5).collect();
        let pkt = BridgePacket::audio(9, 3, 8, SampleFormat::I24, 5, 48_000, 0, samples.clone());
        let bytes = pkt.encode(&key);
        assert!(bytes.len() <= 1300);
        let back = BridgePacket::decode(&bytes, &key).unwrap();
        assert_eq!((back.flow, back.channels, back.format), (3, 8, SampleFormat::I24));
        let BridgeBody::Audio(got) = back.body else { panic!("esperava áudio") };
        assert_eq!(got.len(), samples.len());
        for (a, b) in got.iter().zip(&samples) {
            assert!((a - b).abs() < 2e-7, "int24 perdeu precisão: {a} vs {b}");
        }
    }

    #[test]
    fn audio_is_encrypted_on_the_wire_and_nonces_never_repeat() {
        let key = BridgeKey::from_code("culto-2024");
        let samples: Vec<f32> = (0..240).map(|i| (i as f32 / 240.0) - 0.5).collect();
        let pkt = BridgePacket::audio(1, 0, 2, SampleFormat::F32, 1, 48_000, 0, samples.clone());
        let a = pkt.encode(&key);
        let plain: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        assert!(!a.windows(32).any(|w| plain.windows(32).any(|p| p == w)), "áudio em claro no pacote");
        let b = pkt.encode(&key.clone());
        assert_ne!(a[30..42], b[30..42], "mesmo nonce em dois pacotes");
        assert_ne!(a[BRIDGE_HEADER_SIZE..], b[BRIDGE_HEADER_SIZE..], "mesmo texto cifrado");
        // Mexer no cabeçalho (ex.: o número de sequência) também invalida o pacote.
        let mut forged = a.clone();
        forged[12] ^= 1;
        assert_eq!(BridgePacket::decode(&forged, &key), Err(BridgeError::BadAuth));
    }

    #[test]
    fn stereo_f32_packet_is_one_kilobyte() {
        let key = BridgeKey::from_code("abcd");
        assert_eq!(frames_per_packet(2, SampleFormat::F32), MAX_FRAMES_PER_PACKET);
        let pkt = BridgePacket::audio(1, 0, 2, SampleFormat::F32, 1, 48_000, 0, vec![0.0; MAX_FRAMES_PER_PACKET * 2]);
        assert!(pkt.encode(&key).len() <= 1100);
    }

    #[test]
    fn wrong_code_and_tampering_are_rejected() {
        let key = BridgeKey::from_code("culto-2024");
        let other = BridgeKey::from_code("outro-codigo");
        let mut bytes = audio(1).encode(&key);
        assert_eq!(BridgePacket::decode(&bytes, &other), Err(BridgeError::BadAuth));
        bytes[BRIDGE_HEADER_SIZE] ^= 0x01;
        assert_eq!(BridgePacket::decode(&bytes, &key), Err(BridgeError::BadAuth));
    }

    #[test]
    fn malformed_packets_are_rejected() {
        let key = BridgeKey::from_code("abcd");
        assert_eq!(BridgePacket::decode(&[0; 10], &key), Err(BridgeError::PacketTooShort(10)));
        let mut bytes = audio(1).encode(&key);
        bytes[0] = b'X';
        assert_eq!(BridgePacket::decode(&bytes, &key), Err(BridgeError::InvalidMagic));
        let mut bytes = audio(1).encode(&key);
        bytes[2] = 9;
        assert_eq!(BridgePacket::decode(&bytes, &key), Err(BridgeError::UnsupportedVersion(9)));
        let mut bytes = audio(1).encode(&key);
        bytes.push(0);
        assert_eq!(BridgePacket::decode(&bytes, &key), Err(BridgeError::BadLength));
        // Autenticado mas inválido: nove canais num fluxo.
        let bad = BridgePacket::audio(1, 0, 9, SampleFormat::F32, 1, 48_000, 0, vec![0.0; 9]);
        assert_eq!(BridgePacket::decode(&bad.encode(&key), &key), Err(BridgeError::BadPayload));
    }
}
