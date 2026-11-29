# 01 — Visão Geral, Topologias e Requisitos

## 1. Problema e Objetivo do Laive Áudio Driver

Em transmissões ao vivo de igrejas e eventos, a mixagem da sala (PA) raramente serve para a transmissão:
- Instrumentos acústicos (bateria, amplificadores) têm volume próprio no ambiente e ficam baixos na live.
- Microfones de ambiência precisam de dosagem controlada para não prejudicar a clareza da fala.
- Soluções tradicionais baseadas em **Dante + DAW externa (ex.: Logic Pro / Reaper)** trazem alta complexidade de roteamento, custos de licença/hardware, pontos extras de falha e curva de aprendizado inviável para equipes de voluntários.

O **Laive Áudio Driver** resolve esse cenário substituindo tanto o transporte complexo quanto a DAW intermediária por um sistema único em **Rust + React/TypeScript** que oferece:
1. **Driver Virtual Nativo:** reconhecido diretamente pelo **vMix**, **Reaper** e **OBS Studio** (`Laive Audio ASIO` no Windows via `obs-asio` e base `CoreAudio HAL` no macOS).
2. **Mixagem Individual Simplificada:** controle independente da sala para até 32 canais, com cadeia DSP essencial para transmissão ao vivo e subgrupos livres.
3. **Operação Colaborativa em Rede (*Laive Bridge* e Painel WebSocket):** o operador de vídeo (OBS/vMix) e o técnico de áudio podem trabalhar em máquinas diferentes, com transporte de áudio UDP/PCM na rede local e controle via **Desktop WebView2** ou navegador/PWA (**Android/iOS**).
4. **Automação e Assistência Inteligente:** assistentes de nível, automixer de fala, auto-ducking, loudness automático (`-14 LUFS`), **Monitor de Áudio por Regras** (com histerese) e **Co-piloto de Mixagem (IA)** somente leitura para diagnóstico em tempo real.

---

## 2. Topologias de Operação Suportadas

### 2.1. Cenário A — Máquina Única (Single-PC / Single-Mac)
- A **Behringer X32** conecta-se via cabo **USB (placa X-USB)** diretamente ao computador da transmissão (Windows ou macOS).
- O `laive-server` captura os canais da X32 (ou roda em *Simulação de Culto* para testes sem mesa), aplica o motor DSP (`laive-dsp`) e entrega o par estéreo final (`ST`) via memória compartilhada (`Local\LaiveAudioShmV1`) ao driver virtual consumido pelo OBS Studio ou vMix, além de permitir saída simultânea via WASAPI/CPAL e gravação local em WAV.
- **Indicado para:** quando a mesa de som está fisicamente próxima ao computador da live (até ~5 m de cabo USB).

### 2.2. Cenário B — Distância Longa via Rede (*Laive Bridge* v2 — Perfil LAN)
- Quando a X32 fica distante do computador da live (ex.: mesa no fundo do templo e PC/Mac da live em outra sala), o cabo USB não alcança.
- O `laive-server` roda na máquina junto à X32 no papel de **Fonte** e envia o áudio pela **rede cabeada Gigabit** (protocolo binário **Laive Bridge v3** sobre UDP `7321`/`7322` com cifragem autenticada ChaCha20-Poly1305) para outro `laive-server` no papel de **Destino** no PC do OBS/vMix.
- O Destino compensa *jitter* e deriva de relógio (*clock drift*) e escreve na memória compartilhada local (`Local\LaiveAudioShmV1`) para o driver ASIO entregar ao OBS/vMix.
- **Vantagem:** substitui o Dante utilizando a infraestrutura Ethernet já existente, sem placa X-Dante e sem licença DVS.

### 2.3. Cenário C — Operação com 2 Pessoas (Operador da Live + Técnico Remoto)
- **Computador da Live (Host):** executa o motor principal (`laive-server` / `laive-desktop`) + OBS/vMix.
- **Estação do Técnico (Notebook, Tablet ou Celular Android/iOS):** conecta-se ao Host pela rede local na porta HTTP/WebSocket `7320` para ajustar faders, EQ, dinâmica, cenas e acompanhar medidores e alertas em tempo real.
- Caso o técnico esteja em outra sala com fones, o motor mantém o barramento independente de **Monitoramento (`Cue/PFL`)** para `Solo` sem vazar áudio para a transmissão.

### 2.4. Cenário D — Mixagem na Própria X32 (OSC) + Captura Estéreo
- A mixagem da live é feita em um *Mix Bus Stereo* ou *Matrix* interno da X32.
- O `laive-x32` atua via protocolo **OSC** (UDP `10023`) e o motor aplica o acabamento final de Loudness (`-14 LUFS`), Limiter lookahead e Delay de Lip-Sync antes do OBS/vMix.

---

## 3. Modelo de Experiência Única e Segurança Operacional

A interface atual (**LADS v2 — "Slate & Signal"**) adota um **perfil único e direto** (substituindo a antiga divisão rígida entre *Modo Voluntário* e *Modo Técnico*):
- **Cenas rápidas com Escopo e Fade suave:** atalhos de teclado (`1`–`9`) e barra de cenas no topo permitem alternar estados do culto sem risco operacional.
- **Organização livre:** bancos de canais customizáveis, subgrupos dinâmicos, presets de EQ do usuário e persistência atômica em disco.
- **Segurança contra falhas:**
  - O **áudio nunca depende de login nem de internet**: mesmo sem sessão WorkOS ou sem conexão externa, o motor continua entregando o Master ao OBS/vMix.
  - **Monitor de Áudio por Regras (`Monitor`):** vigia clipping, true peak (`> 0 dBTP` ou acima do teto), desvio de loudness, silêncio prolongado e correlação de fase negativa.
  - **Co-piloto de Mixagem (IA):** conselheiro técnico sob demanda na aba *Assistente*, com acesso somente leitura ao estado e às medições (nunca altera o mix sozinho).

---

## 4. Requisitos de Hardware, Rede e Sistema Operacional

- **Sistemas Operacionais:**
  - **Windows 10/11 (x64):** suporte completo com aplicativo desktop nativo (`laive-desktop.exe` via WebView2), driver ASIO COM DLL (`LaiveAudioASIO.dll`) e instalador nativo (`LaiveAudioDriver-Setup-0.1.0-x64.exe`).
  - **macOS (Apple Silicon / Intel):** suporte de servidor/UI e base do driver virtual **CoreAudio HAL (`AudioServerPlugIn`)** em `drivers/macos-coreaudio`.
- **Processador:** CPU moderna de entrada/intermediária (ex.: Intel Core i3 recente, Apple M1+ ou equivalente). A mixagem de 32 canais @ 48 kHz em Rust consome tipicamente ~5% a 10% de CPU.
- **Rede:** obrigatoriamente **cabo Ethernet Gigabit (1 Gbps)** para transporte de áudio entre máquinas (*Laive Bridge*). O **Wi-Fi** é recomendado apenas para **controle remoto** do painel WebSocket (celulares/tablets).
- **Áudio:** taxa de amostragem nativa de **48 kHz** (`Float32LSB`), com suporte a reamostragem automática no receptor do *Laive Bridge* para fontes em 44,1 kHz.
- **Ajustes no Sistema:** no Windows, usar plano de energia *Alto Desempenho* e desativar suspensão seletiva de portas USB; liberar `laive-server` na rede privada no Firewall do Windows para uso do *Laive Bridge* e acesso remoto na porta `7320`.
