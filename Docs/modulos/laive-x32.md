# Módulo `laive-x32` (`crates/laive-x32`)

Camada de abstração e comunicação com mesas de som digitais, iniciando pela **Behringer X32** via protocolo **OSC (Open Sound Control)** sobre UDP.

O modo OSC do painel consulta a disponibilidade da X32. Os faders do painel ajustam a mixagem local do Laive. O áudio chega pela entrada X-USB ou pela captura L/R que o operador selecionar.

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
- **`connect(ip: &str)`:** valida o endereço e abre o socket UDP assíncrono. O adaptador é somente leitura: o Laive não altera faders, mutes nem outros parâmetros da mesa. A sondagem usa apenas a consulta `/xinfo` e deixa livres as assinaturas de atualização da mesa.
- **`ping_info()`:** envia `/xinfo` com timeout de `450 ms`. Valida o endereço OSC e os campos da resposta. Se a mesa não confirmar em 450 ms, retorna `Ok(false)` e o servidor informa a perda do status OSC. A captura de áudio segue a entrada selecionada.

### 3. Tratamento de Erros (`AdapterError`)
- `AdapterError::Io(std::io::Error)` — falhas de rede/socket UDP.
- `AdapterError::Osc(rosc::OscError)` — falhas de codificação OSC.
- `AdapterError::InvalidAddress(String)` — IP inválido informado pelo usuário.
