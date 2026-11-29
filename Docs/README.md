# Documentação Técnica — Laive Áudio Driver

Esta pasta reúne a documentação institucional, arquitetural, de design e a especificação detalhada de cada módulo do **Laive Áudio Driver** — solução unificada em **Rust + React/TypeScript** para integrar a **Behringer X32** (e consoles futuros) ao **OBS Studio** e **vMix** em **Windows** e **macOS**.

---

## Manual de Operação

- [**Manual de Operação**](MANUAL-OPERACAO.md)
  - Guia de consulta da equipe: topologia com dois Macs, instalação, configuração, mixagem, cenas, alertas, rotina de culto e solução de problemas.

---

## Documento Institucional e Visão de Produto

- [**00 — Documento Institucional**](00-documento-institucional.md)
  - Propósito, missão, problema de mercado, proposta de valor, pilares tecnológicos e público-alvo.

---

## Documentação Geral e Arquitetura

1. [**01 — Visão Geral, Topologias e Requisitos**](01-visao-geral-e-requisitos.md)
   - Objetivo do projeto (substituir Dante + DAW externa)
   - Topologias de operação (Máquina Única, *Laive Bridge* v2 em 2 máquinas, Estação Remota e OSC)
   - Experiência única LADS v2, segurança operacional e requisitos de hardware/rede/SO

2. [**02 — Arquitetura de Driver, Motor de Áudio e Rede**](02-arquitetura-driver-e-rede.md)
   - Visão modular do workspace Rust + UI
   - Drivers virtuais (`Laive Audio ASIO` em Rust e base `CoreAudio HAL`) via `Local\LaiveAudioShmV1`
   - Isolamento do motor, persistência atômica e barramento duplo (`ST` + `Cue/PFL`)
   - Transporte em rede (*Laive Bridge v3* UDP `7321`/`7322`, ChaCha20-Poly1305, jitter buffer e reamostrador cúbico)
   - Camada `MixerAdapter` (`X32OscAdapter`) e autenticação WorkOS

3. [**03 — Cadeia DSP, Automação, Monitoramento, Co-piloto e Interface**](03-dsp-automacao-e-ui.md)
   - Cadeia DSP (`laive-dsp`: Trim, HPF, EQ 3 bandas, Compressor, Gate, FX, Subgrupos, Loudness BS.1770-4, Limiter 4×, Lip-Sync Delay e FFT)
   - Automações (Assistente de Nível, Automixer de Fala, Auto-Ducking, Loudness Automático)
   - Monitor de Áudio por Regras (`Monitor`), Co-piloto de Mixagem (IA) e visão geral da UI

4. [**04 — Design System, Tipografia e Padrão UI/UX (LADS v2)**](04-design-system-ui-ux.md)
   - Padrão **"Slate & Signal"** (`#2a2d2f`, hairline, Inter Variable + JetBrains Mono)
   - Paleta semântica, layout (Sidebar, Header, AlertsBar, Workspace, MasterRail) e componentes táteis

5. [**05 — Login com WorkOS AuthKit**](05-workos-login.md)
   - Configuração do painel remoto HTTPS, WorkOS e cache de chaves

---

## Documentação Detalhada por Módulo (`Docs/modulos/`)

| Módulo | Documento | Escopo |
| :--- | :--- | :--- |
| `crates/laive-core` | [**laive-core.md**](modulos/laive-core.md) | `MixerState`, protocolo WebSocket, `Monitor` por regras e protocolo *Laive Bridge v2* (`codec`, `jitter`, `resample`, `receiver`). |
| `crates/laive-dsp` | [**laive-dsp.md**](modulos/laive-dsp.md) | `LiveAudioEngine`, `EqChain`, `Limiter` lookahead 4×, `LoudnessMeter` BS.1770-4 e `SpectrumAnalyzer` FFT. |
| `crates/laive-x32` | [**laive-x32.md**](modulos/laive-x32.md) | Trait `MixerAdapter` e cliente OSC UDP `X32OscAdapter` (porta `10023`). |
| `crates/laive-server` | [**laive-server.md**](modulos/laive-server.md) | Host HTTP/WebSocket (`:7320`), CPAL/WASAPI, memória compartilhada, Bridge LAN, WorkOS Auth, Co-piloto IA, WAV e `store`. |
| `crates/laive-asio-win` | [**laive-asio-win.md**](modulos/laive-asio-win.md) | Driver ASIO 2.3 COM DLL em Rust (`LaiveAudioASIO.dll`) e contratos em `drivers/`. |
| `crates/laive-desktop` | [**laive-desktop.md**](modulos/laive-desktop.md) | Janela desktop Windows WebView2 sem bordas (`tao` + `wry`) e inicialização automática do servidor. |
| `crates/laive-installer` | [**laive-installer.md**](modulos/laive-installer.md) | Empacotamento Windows x64 e macOS, assinatura e publicação por tag. |
| `ui/` | [**ui.md**](modulos/ui.md) | Frontend React 19 + TypeScript + Vite (LADS v2), hook WebSocket, views e componentes. |

---

## Especificações de Referência

- [**Upgrade Laive Áudio Driver.md**](Upgrade%20Laive%20%C3%81udio%20Driver.md) — Documento de especificação de evolução e referência arquitetural.
