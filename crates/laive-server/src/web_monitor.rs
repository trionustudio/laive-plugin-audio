//! Retorno de áudio em tempo real para o navegador (`/ws/monitor`).
//!
//! Envia blocos PCM16 estéreo intercalados via WebSocket binário para tablets, notebooks Windows/Mac
//! e celulares na rede local — funciona sobre HTTP sem HTTPS/WebRTC. Nunca bloqueia o laço DSP:
//! usa `tokio::sync::broadcast` com fila curta (clientes lentos pulam blocos antigos).

use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket};
use laive_core::model::BridgeContent;
use serde::Deserialize;
use tokio::sync::broadcast;

use crate::auth::Auth;

pub const HEADER_BYTES: usize = 8;
pub const FLAG_SOLO_ACTIVE: u8 = 0x01;
pub const FLAG_IS_CUE: u8 = 0x02;
pub const FLAG_UNAVAILABLE: u8 = 0x04;

/// Bloco publicado pelo laço DSP a cada tick (5 ms ou 20 ms).
#[derive(Clone, Debug)]
pub struct MonitorChunk {
    pub sample_rate: u32,
    pub seq: u16,
    pub solo_active: bool,
    pub master_pcm: Vec<i16>,
    pub cue_pcm: Vec<i16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MonitorMode {
    /// Toca `Cue/PFL` quando houver Solo ativo e `Master ST` caso contrário.
    #[default]
    Auto,
    /// Sempre toca o `Master ST` final.
    Master,
    /// Sempre toca o barramento `Cue/PFL`.
    Cue,
}

#[derive(Deserialize)]
struct ClientControl {
    #[serde(default)]
    mode: Option<MonitorMode>,
}

/// Canal broadcast de monitoração web. Só converte/empacota quando há ao menos 1 ouvinte.
#[derive(Clone)]
pub struct WebMonitorHub {
    tx: broadcast::Sender<Arc<MonitorChunk>>,
}

impl WebMonitorHub {
    pub fn new() -> Self {
        // Fila curta (8 blocos ≈ 40–160 ms): quem atrasar no Wi-Fi descarta blocos velhos sem acumular latência.
        let (tx, _) = broadcast::channel(8);
        Self { tx }
    }

    pub fn has_listeners(&self) -> bool {
        self.tx.receiver_count() > 0
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<MonitorChunk>> {
        self.tx.subscribe()
    }

    /// Publica um bloco estéreo (Master + Cue). Não-bloqueante e sem alocação se ninguém estiver ouvindo.
    pub fn publish(
        &self,
        sample_rate: u32,
        seq: u16,
        solo_active: bool,
        (master_l, master_r): (&[f32], &[f32]),
        (cue_l, cue_r): (&[f32], &[f32]),
    ) {
        if !self.has_listeners() {
            return;
        }
        let master_pcm = interleave_i16(master_l, master_r);
        let cue_pcm = if solo_active || !cue_l.is_empty() {
            interleave_i16(cue_l, cue_r)
        } else {
            master_pcm.clone()
        };
        let _ = self.tx.send(Arc::new(MonitorChunk {
            sample_rate,
            seq,
            solo_active,
            master_pcm,
            cue_pcm,
        }));
    }

    pub fn publish_bridge(&self, sample_rate: u32, seq: u16, content: BridgeContent, pcm: &[f32]) {
        if !self.has_listeners() {
            return;
        }
        let samples = pcm.as_chunks::<2>().0.iter().flatten().map(|&sample| f32_to_i16(sample)).collect();
        let (master_pcm, cue_pcm) = match content {
            BridgeContent::Master => (samples, Vec::new()),
            BridgeContent::Cue => (Vec::new(), samples),
            BridgeContent::Inputs => return,
        };
        let _ = self.tx.send(Arc::new(MonitorChunk {
            sample_rate,
            seq,
            solo_active: content == BridgeContent::Cue,
            master_pcm,
            cue_pcm,
        }));
    }
}

fn interleave_i16(left: &[f32], right: &[f32]) -> Vec<i16> {
    let frames = left.len().min(right.len());
    let mut out = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        out.push(f32_to_i16(left[i]));
        out.push(f32_to_i16(right[i]));
    }
    out
}

#[inline]
fn f32_to_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
}

/// Empacota o bloco no formato binário lido pelo cliente WebAudio:
/// `[flags (1)] [channels=2 (1)] [sample_rate LE (4)] [seq LE (2)] [PCM16 LE interleaved...]`
pub fn encode_packet(chunk: &MonitorChunk, mode: MonitorMode) -> Vec<u8> {
    let use_cue = match mode {
        MonitorMode::Auto => chunk.solo_active,
        MonitorMode::Master => false,
        MonitorMode::Cue => true,
    };
    let pcm = if use_cue { &chunk.cue_pcm } else { &chunk.master_pcm };
    let mut flags = 0u8;
    if chunk.solo_active {
        flags |= FLAG_SOLO_ACTIVE;
    }
    if use_cue {
        flags |= FLAG_IS_CUE;
    }

    let pcm_bytes = if pcm.is_empty() {
        flags |= FLAG_UNAVAILABLE;
        chunk.master_pcm.len().max(chunk.cue_pcm.len()) * 2
    } else {
        pcm.len() * 2
    };
    let mut buf = Vec::with_capacity(HEADER_BYTES + pcm_bytes);
    buf.push(flags);
    buf.push(2u8); // stereo
    buf.extend_from_slice(&chunk.sample_rate.to_le_bytes());
    buf.extend_from_slice(&chunk.seq.to_le_bytes());
    for &s in pcm {
        buf.extend_from_slice(&s.to_le_bytes());
    }
    buf.resize(HEADER_BYTES + pcm_bytes, 0);
    buf
}

pub async fn handle_monitor_socket(mut socket: WebSocket, hub: WebMonitorHub, auth: Option<Arc<Auth>>) {
    let mut session = match crate::auth::begin_session(&mut socket, auth.as_deref()).await {
        Ok(session) => session,
        Err(()) => return,
    };

    let mut rx = hub.subscribe();
    let mut mode = MonitorMode::Auto;

    loop {
        tokio::select! {
            biased;
            _ = crate::auth::wait_for_expiry(session.as_ref()) => {
                let Some(auth) = &auth else { break; };
                let Some(renewed) = crate::auth::renew_session(&mut socket, auth, session.as_ref()).await else { break; };
                session = Some(renewed);
                rx = hub.subscribe();
            }
            msg = rx.recv() => {
                match msg {
                    Ok(chunk) => {
                        let bytes = encode_packet(&chunk, mode);
                        if socket.send(Message::Binary(bytes.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        // Cliente lento no Wi-Fi: pula blocos velhos para manter baixa latência.
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(ctrl) = serde_json::from_str::<ClientControl>(&text)
                            && let Some(next) = ctrl.mode
                        {
                            mode = next;
                        }
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_cue_is_unavailable_as_master() {
        let hub = WebMonitorHub::new();
        let mut receiver = hub.subscribe();
        hub.publish_bridge(48_000, 1, BridgeContent::Cue, &[0.5, -0.5]);
        let chunk = receiver.try_recv().unwrap();
        let master = encode_packet(&chunk, MonitorMode::Master);
        assert_ne!(master[0] & FLAG_UNAVAILABLE, 0);
        assert!(master[HEADER_BYTES..].iter().all(|&byte| byte == 0));
        for mode in [MonitorMode::Auto, MonitorMode::Cue] {
            let cue = encode_packet(&chunk, mode);
            assert_ne!(cue[0] & FLAG_IS_CUE, 0);
            assert_eq!(cue[0] & FLAG_UNAVAILABLE, 0);
            assert_ne!(cue[HEADER_BYTES..], master[HEADER_BYTES..]);
        }
    }

    #[test]
    fn encode_packet_selects_master_or_cue_by_mode() {
        let chunk = MonitorChunk {
            sample_rate: 48_000,
            seq: 42,
            solo_active: true,
            master_pcm: vec![100, -100],
            cue_pcm: vec![500, -500],
        };

        // Auto com solo ativo -> cue
        let pkt_auto = encode_packet(&chunk, MonitorMode::Auto);
        assert_eq!(pkt_auto[0], FLAG_SOLO_ACTIVE | FLAG_IS_CUE);
        assert_eq!(pkt_auto[1], 2);
        assert_eq!(u32::from_le_bytes(pkt_auto[2..6].try_into().unwrap()), 48_000);
        assert_eq!(u16::from_le_bytes(pkt_auto[6..8].try_into().unwrap()), 42);
        assert_eq!(i16::from_le_bytes(pkt_auto[8..10].try_into().unwrap()), 500);

        // Master forçado -> master mesmo com solo ativo
        let pkt_master = encode_packet(&chunk, MonitorMode::Master);
        assert_eq!(pkt_master[0], FLAG_SOLO_ACTIVE);
        assert_eq!(i16::from_le_bytes(pkt_master[8..10].try_into().unwrap()), 100);

        // Cue forçado com solo desligado -> cue
        let chunk_no_solo = MonitorChunk { solo_active: false, ..chunk };
        let pkt_cue = encode_packet(&chunk_no_solo, MonitorMode::Cue);
        assert_eq!(pkt_cue[0], FLAG_IS_CUE);
        assert_eq!(i16::from_le_bytes(pkt_cue[8..10].try_into().unwrap()), 500);
    }

    #[test]
    fn hub_skips_work_without_listeners_and_broadcasts_with_listener() {
        let hub = WebMonitorHub::new();
        assert!(!hub.has_listeners());
        hub.publish(48_000, 1, false, (&[0.5], &[-0.5]), (&[0.0], &[0.0]));

        let mut rx = hub.subscribe();
        assert!(hub.has_listeners());
        hub.publish(48_000, 2, true, (&[0.25], &[-0.25]), (&[0.75], &[-0.75]));
        let received = rx.try_recv().unwrap();
        assert_eq!(received.seq, 2);
        assert!(received.solo_active);
        assert!(received.cue_pcm[0] > received.master_pcm[0]);
    }
}
