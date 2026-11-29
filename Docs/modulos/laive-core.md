# Módulo `laive-core` (`crates/laive-core`)

Crate base do ecossistema **Laive Áudio Driver**. Não depende de hardware de áudio nem de servidor HTTP; concentra o modelo de dados do mixer, os contratos de comunicação WebSocket, o monitor de áudio por regras e o protocolo binário **Laive Bridge v3**.

## Dependências Principais
- `serde` / `serde_json` — serialização do estado e eventos WebSocket.
- `thiserror` — tipagem de erros.
- `ring` — primitivas criptográficas (**ChaCha20-Poly1305** e **PBKDF2-SHA256**) para o transporte *Laive Bridge*.

---

## Estrutura de Arquivos

### 1. `src/model.rs` — Modelo de Estado (`MixerState`)
Define todas as estruturas centrais compartilhadas entre motor, servidor, Bridge e UI:
- **Constantes:** `MAX_CHANNELS = 32`, `SAMPLE_RATE_HZ = 48_000`.
- **`ChannelState`:** `index` (1..32), `name`, `role` (`Voice`, `Preacher`, `Instrument`, `Ambience`, `Playback`), `subgroup` (`SubgroupId`), `color` (`ChannelColor`), `fader_db`, `trim_db`, `pan`, `mute`, `solo_pfl`, `eq` (`ChannelEq`), `comp` (`CompIntensity`: `Off`, `Soft`, `Medium`, `Strong`), `gate_enabled`, `reverb_send_db`, `delay_send_db`.
- **`ChannelEq` e `EqUserPreset`:** `enabled`, `preset` (`EqPreset`), `hpf_hz`, `low_db`, `mid_db`, `high_db`, `user_preset`. Inclui `EqUserPreset::factory_defaults()` (Flat, Voz masculina, Voz feminina, Pregação, Violão, Teclado, Bateria).
- **`Bank`:** bancos personalizáveis de canais (padrão inicial: 4 bancos de 8 canais `1–8` a `25–32`).
- **`SubgroupState`:** subgrupos dinâmicos com `id`, `label`, `fader_db`, `mute`.
- **`ScenePreset`, `SceneScope` e `MixerSnapshot`:** cenas com snapshot completo do mix, escopo seletivo (quais canais/grupos/parâmetros restaurar) e tempo de fade configurável.
- **`AutomationConfig`:** `level_assistant`, `speech_automixer`, `auto_ducking`, `loudness_auto`, `target_lufs` (padrão `-14.0`).
- **`MasterState`:** fader, mute, limiter (`limiter_enabled`, `ceiling_dbtp`), `lip_sync_delay_ms`.
- **`BridgeState`, `BridgeRole`, `BridgeStatus`:** configuração e telemetria do transporte em rede.
- **`MeterFrame` e `LoudnessMetrics`:** quadro de medidores em tempo real enviado à UI (`channels_db`, `loudness`, `spectrum_db`, `master_l_db`, `master_r_db`).
- **`Alert` e `AlertSeverity`:** alertas gerados pelo `Monitor` (`Info`, `Warn`, `Critical`).

### 2. `src/protocol.rs` — Contrato WebSocket
- **`ClientCommand`:** enum tagged (`#[serde(tag = "type", rename_all = "snake_case")]`) com comandos de canal (`SetChannelFader`, `SetChannelTrim`, `SetChannelPan`, `SetChannelMute`, `SetChannelSolo`, `SetChannelEq`, `SetChannelComp`, `SetChannelGate`, `SetChannelSends`, `SetChannelMeta`, `SetChannelLabel`), presets de EQ (`SaveEqPreset`, `UpdateEqPreset`, `RenameEqPreset`, `DeleteEqPreset`), bancos (`CreateBank`, `RenameBank`, `DeleteBank`, `SetBankChannels`, `MoveBank`), subgrupos (`CreateSubgroup`, `RenameSubgroup`, `DeleteSubgroup`, `SetChannelSubgroup`, `SetSubgroup`), cenas, automação, gravação, conexão e `Laive Bridge`.
- **`ServerEvent`:** eventos enviados do `laive-server` para os clientes WebSocket (estado completo, `MeterFrame`, alertas ativos, info do host).

### 3. `src/monitor.rs` — Monitor de Áudio por Regras (`Monitor`)
Avaliador determinístico (sem IA) que recebe `(t_secs, &MeterFrame, &MixerState)` e devolve `Option<Vec<Alert>>` apenas quando a lista de alertas muda. Usa **histerese temporal** (*raise* / *clear*) por regra para evitar oscilações:
- `tp_clip` (`Critical`): `true_peak_window_dbtp > 0.0` (0 s / 5 s).
- `tp_hot` (`Warn`): acima de `master.ceiling_dbtp` e `<= 0.0` (0,5 s / 5 s).
- `loudness_high` / `loudness_low` (`Warn` / `Info`): curto prazo fora de `target_lufs ± 3.0 LU` (10 s / 5 s e 15 s / 5 s).
- `silence` (`Warn`): após programa detectado, `momentary_lufs <= -60.0` (10 s / 1 s).
- `phase` (`Warn`): correlação L/R `< -0.3` (5 s / 5 s).
- `ch_clip_{1..32}` (`Warn`): pico de canal `> -1.0 dBFS` (0,3 s / 3 s).

### 4. `src/bridge/` — Protocolo Laive Bridge v3
Submódulo de transporte de áudio em rede local (UDP/PCM):
- **`codec.rs`:** formato binário v3 (42 bytes de cabeçalho little-endian + payload cifrado + tag de 16 bytes), derivação de chave via PBKDF2-SHA256 (200.000 iterações), tipos `Audio` (`float32` / `int24`), `Report`, `Announce` e `Subscribe`.
- **`jitter.rs`:** *Jitter Buffer* adaptativo com reordenação por sequência (suporte a wraparound de 32 bits), ocultação de perda (decaimento + fade-in) e alvo dinâmico entre 8 ms e 150 ms.
- **`resample.rs`:** reamostrador cúbico com controle PI para compensar deriva de relógio (*clock drift*) entre máquinas e converter 44,1 kHz → 48 kHz.
- **`receiver.rs`:** orquestra recepção, autenticação, jitter buffer e saída contínua para o `laive-server` no papel de **Destino**.
