# Laive Áudio Driver

Solução multiplataforma (**macOS + Windows**) de driver virtual de áudio, mixagem individual e supervisório remoto para integrar a **Behringer X32** (e consoles futuros) ao **OBS Studio** e **vMix** em transmissões ao vivo.

## Estrutura do Projeto

- `Docs/` — Documentação técnica completa e especificação arquitetural.
- `crates/laive-core` — Modelo de estado do mixer, protocolo binário **Laive Bridge** (UDP/PCM) e contratos WebSocket.
- `crates/laive-dsp` — Motor DSP em tempo real: HPF, EQ 3 bandas com presets, Compressor, Gate, FX Reverb/Delay, Subgrupos, Loudness (LUFS/True Peak), Limiter, Delay Lip-Sync, Automixer/Auto-Ducking e barramento duplo (`ST` + `Cue/PFL`).
- `crates/laive-x32` — Trait `MixerAdapter` e cliente OSC para **Behringer X32** (porta UDP `10023`).
- `crates/laive-server` — Host principal: motor de áudio + servidor HTTP/WebSocket para o **Painel Desktop** e **Mobile (Android/iOS)** na rede local.
- `ui/` — Interface **React + TypeScript + Vite** responsiva (Desktop + PWA Mobile).
- `drivers/macos-coreaudio` — Base do driver virtual **CoreAudio HAL (`AudioServerPlugIn`)** para macOS (`LaiveAudio.driver`).
- `drivers/windows-asio` — Base do driver **ASIO COM DLL** (`Laive Audio ASIO`) para Windows (vMix / `obs-asio`).

## Como Executar o MVP Localmente

### 1. Compilar a interface Web/Desktop/Mobile
```bash
cd ui
pnpm install
pnpm build
```

### 2. Executar o Host (Motor + Servidor HTTP/WebSocket)
```bash
cargo run -p laive-server
```

Acesse no computador em `http://localhost:7320` ou pelo celular **Android/iOS** (ou notebook do técnico) usando o IP local exibido no terminal e na aba **Conexão**.
