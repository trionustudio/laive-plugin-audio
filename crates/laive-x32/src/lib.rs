use std::net::SocketAddr;
use std::time::Duration;

use rosc::{encoder, OscMessage, OscPacket, OscType};
use thiserror::Error;
use tokio::net::UdpSocket;
use tracing::{info, warn};

pub const X32_OSC_PORT: u16 = 10023;

#[derive(Debug, Error)]
pub enum AdapterError {
    #[error("erro de rede UDP: {0}")]
    Io(#[from] std::io::Error),
    #[error("erro ao codificar OSC: {0}")]
    Osc(#[from] rosc::OscError),
    #[error("endereço inválido: {0}")]
    InvalidAddress(String),
}

/// Camada de abstração de consoles (Behringer X32, Soundcraft Ui24R, etc.).
pub trait MixerAdapter {
    fn console_name(&self) -> &'static str;
}

/// Cliente OSC UDP para Behringer X32 (porta 10023).
pub struct X32OscAdapter {
    target_addr: SocketAddr,
    socket: UdpSocket,
}

impl MixerAdapter for X32OscAdapter {
    fn console_name(&self) -> &'static str {
        "Behringer X32"
    }
}

impl X32OscAdapter {
    pub async fn connect(ip: &str) -> Result<Self, AdapterError> {
        let target_addr: SocketAddr = format!("{ip}:{X32_OSC_PORT}")
            .parse()
            .map_err(|_| AdapterError::InvalidAddress(ip.to_string()))?;

        let socket = UdpSocket::bind("0.0.0.0:0").await?;
        socket.connect(target_addr).await?;

        let adapter = Self {
            target_addr,
            socket,
        };
        adapter.send_xremote().await?;
        info!("X32 OSC adapter inicializado para {}", target_addr);
        Ok(adapter)
    }

    pub async fn ping_info(&self) -> Result<bool, AdapterError> {
        self.send_message("/xinfo", vec![]).await?;
        let mut buf = [0u8; 1024];
        match tokio::time::timeout(Duration::from_millis(450), self.socket.recv(&mut buf)).await {
            Ok(Ok(len)) if len > 0 => Ok(true),
            _ => {
                warn!("X32 em {} não respondeu ao /xinfo (modo simulação ativo)", self.target_addr);
                Ok(false)
            }
        }
    }

    /// Mantém a assinatura de atualizações da X32 ativa (deve ser chamado a cada <10s).
    pub async fn send_xremote(&self) -> Result<(), AdapterError> {
        self.send_message("/xremote", vec![]).await
    }

    pub async fn set_channel_fader(&self, channel_1_based: usize, normalized_0_to_1: f32) -> Result<(), AdapterError> {
        let addr = format!("/ch/{channel_1_based:02}/mix/fader");
        self.send_message(&addr, vec![OscType::Float(normalized_0_to_1.clamp(0.0, 1.0))])
            .await
    }

    pub async fn set_channel_mute(&self, channel_1_based: usize, mute: bool) -> Result<(), AdapterError> {
        let addr = format!("/ch/{channel_1_based:02}/mix/on");
        let on_value = if mute { 0 } else { 1 };
        self.send_message(&addr, vec![OscType::Int(on_value)]).await
    }

    async fn send_message(&self, addr: &str, args: Vec<OscType>) -> Result<(), AdapterError> {
        let packet = OscPacket::Message(OscMessage {
            addr: addr.to_string(),
            args,
        });
        let encoded = encoder::encode(&packet)?;
        self.socket.send(&encoded).await?;
        Ok(())
    }
}
