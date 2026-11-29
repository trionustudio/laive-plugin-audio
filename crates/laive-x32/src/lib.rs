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
        info!("X32 OSC adapter inicializado para {}", target_addr);
        Ok(adapter)
    }

    pub async fn ping_info(&self) -> Result<bool, AdapterError> {
        self.send_message("/xinfo", vec![]).await?;
        let mut buf = [0u8; 1024];
        let result = tokio::time::timeout(Duration::from_millis(450), async {
            loop {
                let len = self.socket.recv(&mut buf).await?;
                if is_xinfo_response(&buf[..len]) {
                    return Ok::<_, std::io::Error>(true);
                }
            }
        }).await;
        match result {
            Ok(answer) => Ok(answer?),
            Err(_) => {
                warn!("X32 em {} não confirmou /xinfo", self.target_addr);
                Ok(false)
            }
        }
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

fn is_xinfo_response(data: &[u8]) -> bool {
    matches!(rosc::decoder::decode_udp(data),
        Ok(([], OscPacket::Message(message))) if message.addr == "/xinfo"
            && matches!(message.args.as_slice(),
                [OscType::String(_), OscType::String(_), OscType::String(model), OscType::String(_)]
                    if model.to_ascii_uppercase().starts_with("X32")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_an_osc_xinfo_response() {
        let packet = |addr: &str, args| encoder::encode(&OscPacket::Message(OscMessage {
            addr: addr.into(),
            args,
        })).unwrap();
        assert!(!is_xinfo_response(b"not OSC"));
        assert!(!is_xinfo_response(&packet("/xremote", vec![])));
        assert!(!is_xinfo_response(&packet("/xinfo", vec![])));
        assert!(is_xinfo_response(&packet("/xinfo", vec![
            OscType::String("192.168.0.2".into()),
            OscType::String("FOH".into()),
            OscType::String("X32".into()),
            OscType::String("4.06".into()),
        ])));
    }
}
