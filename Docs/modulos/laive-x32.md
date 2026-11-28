# Módulo `laive-x32` (`crates/laive-x32`)

Camada de abstração e comunicação com mesas de som digitais, iniciando pela **Behringer X32** via protocolo **OSC (Open Sound Control)** sobre UDP.

## Dependências Principais
- `rosc` — codificação e decodificação de pacotes OSC.
- `tokio` (`UdpSocket`, timeout assíncrono).
- `thiserror` — enum `AdapterError`.
- `tracing` — logs operacionais.

---

## Arquitetura (`src/lib.rs`)

### 1. Trait `MixerAdapter`
Define o contrato mínimo para suportar múltiplas mesas no futuro (ex.: Soundcraft Ui24R, Allen & Heath SQ) sem alterar `laive-dsp` nem `laive-server`:
```rust
pub trait MixerAdapter {
    fn console_name(&self) -> &'static str;
}
```

### 2. `X32OscAdapter`
Cliente OSC UDP para **Behringer X32** na porta padrão **`X32_OSC_PORT = 10023`**:
- **`connect(ip: &str)`:** valida o endereço, abre socket UDP assíncrono e envia imediatamente `/xremote` para registrar a assinatura de atualizações.
- **`ping_info()`:** envia `/xinfo` com timeout de `450 ms`. Se a mesa não responder, registra aviso e retorna `Ok(false)` para o servidor operar em **modo simulação/local** sem interromper o motor.
- **`send_xremote()`:** renova a assinatura `/xremote` (deve ser chamado a cada `< 10 s` pelo loop do servidor).
- **`set_channel_fader(channel_1_based, normalized_0_to_1)`:** envia `/ch/{01..32}/mix/fader` com float normalizado `[0.0, 1.0]`.
- **`set_channel_mute(channel_1_based, mute)`:** envia `/ch/{01..32}/mix/on` (`0` para mute, `1` para ativo).

### 3. Tratamento de Erros (`AdapterError`)
- `AdapterError::Io(std::io::Error)` — falhas de rede/socket UDP.
- `AdapterError::Osc(rosc::OscError)` — falhas de codificação OSC.
- `AdapterError::InvalidAddress(String)` — IP inválido informado pelo usuário.
