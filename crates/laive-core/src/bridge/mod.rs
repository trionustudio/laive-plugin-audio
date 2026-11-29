//! Laive Bridge: transporte de áudio UDP (perfil LAN) entre a máquina da mesa (fonte) e a do
//! OBS/vMix (destino). Tudo aqui é puro (sem sockets nem threads), testável com relógio virtual.
//!
//! - `codec`: pacote binário cifrado e autenticado (ChaCha20-Poly1305) com o código de pareamento.
//! - `jitter`: reordenação, ocultação de perda e tamanho de buffer adaptativo.
//! - `resample`: reamostrador cúbico que absorve a deriva entre os relógios das duas máquinas.
//! - `receiver`: motor do destino (jitter + controle de deriva + entrega ao consumidor).

mod codec;
mod flows;
mod jitter;
mod receiver;
mod resample;

pub use codec::*;
pub use flows::*;
pub use jitter::*;
pub use receiver::*;
pub use resample::*;
