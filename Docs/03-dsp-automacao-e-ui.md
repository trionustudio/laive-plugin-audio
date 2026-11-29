# 03 — Cadeia DSP, Automação, Monitoramento, Co-piloto e Interface

## 1. Cadeia DSP em Tempo Real (`laive-dsp`)

O motor `LiveAudioEngine` processa até 32 canais mono @ 48 kHz em dois barramentos simultâneos (**Master `ST`** e **Monitor `Cue/PFL`**):

### 1.1. Processamento por Canal
1. **Trim (Ganho Digital):** ajuste fino de entrada em dB (`-18` a `+18 dB`).
2. **HPF + Equalizador de 3 Bandas Fixas (`eq.rs`):**
   - **HPF:** filtro passa-altas (`0` / `20–400 Hz`, presets típicos em 80–120 Hz).
   - **3 Bandas:** `Low` (shelf em 120 Hz), `Mid` (pico/sino em 1,5 kHz, Q 0,9) e `High` (shelf em 7 kHz), com presets de fábrica (*Flat, Voz masculina, Voz feminina, Pregação, Violão, Teclado, Bateria*) e **presets customizáveis do usuário**.
3. **Compressor de 4 Níveis (`Off`, `Soft`, `Medium`, `Strong`):**
   - `Soft`: razão ~2:1 acima de −7 dBFS.
   - `Medium`: razão ~3,5:1 acima de −11 dBFS.
   - `Strong`: razão ~6:1 acima de −16 dBFS.
4. **Gate Fixo:** abaixo de ~−38 dBFS de envelope, atenua 20 dB para limpar sobras de microfones ociosos.
5. **Fader, Mute, Solo/PFL, Pan (`L-C-R`) e Envios de FX:**
   - Envios dedicados para `FX1 Reverb` e `FX2 Delay` (com retornos estéreo independentes e `Solo/PFL` próprio).

### 1.2. Subgrupos Dinâmicos e Barramento Master (`ST`)
- **Subgrupos Livres (`SubgroupState`):** criação, renomeação e exclusão livres de grupos (ex.: *Vozes, Banda, Pregação, Ambiência*) com fader e mute próprios.
- **Medição de Loudness (`loudness.rs`):** implementação **ITU-R BS.1770-4 / EBU R128** em precisão `f64` (passos de 100 ms):
  - **Momentâneo** (400 ms), **Curto Prazo** (3 s), **Integrado** (com gating + botão de reset), **LRA** (Loudness Range), **True Peak 4×** (janela de 3 s e hold desde o reset) e **Correlação L/R** (3 s).
- **Limiter Lookahead (`limiter.rs`):** *brickwall* estéreo com detecção de true peak 4×, ataque de `1,5 ms`, release de `50 ms`, teto configurável (`ceiling_dbtp`, padrão `-1,0 dBTP`) e latência fixa mesmo quando desligado.
- **Delay de Sincronia (Lip-Sync):** linha de atraso ajustável de `0` a `300 ms` (buffer até 350 ms) para alinhar o áudio com câmeras no OBS/vMix.
- **Analisador de Espectro (`spectrum.rs`):** FFT de `2048 pontos` (janela Hann) agrupada em `96 bandas` logarítmicas (`20 Hz` a `20 kHz`) para o canal em foco na UI.

---

## 2. Automação Inteligente

Quatro módulos atuam opcionalmente sobre o áudio em tempo real:
- **Assistente de Nível (`level_assistant`):** puxa gradualmente cada canal ativo em direção ao RMS-alvo definido para o seu papel (*Pregador* ≈ −13 dBFS, *Voz* ≈ −15, *Playback* ≈ −16, *Instrumento* ≈ −17, *Ambiente* ≈ −23).
- **Automixer de Fala (`speech_automixer`):** divide dinamicamente o ganho entre canais de fala ativos, priorizando quem está falando e reduzindo sobras de palco.
- **Auto-Ducking (`auto_ducking`):** atenua instrumentos e playback em ~8,4 dB quando o canal de *Pregador* ultrapassa o limiar de fala.
- **Loudness Automático (`loudness_auto`):** integrador lento (`T ≈ 6 s`) no ganho do Master, limitado a `±6 dB`, mantendo a transmissão próxima ao alvo (`target_lufs`, padrão `-14 LUFS`).

---

## 3. Monitor de Áudio por Regras (`laive_core::monitor`)

Sistema determinístico (sem IA) que avalia continuamente o `MeterFrame` e o `MixerState` com **histerese temporal** (*raise* / *clear* em segundos) para evitar alertas piscando:
- **`tp_clip` (Crítico):** True Peak > `0,0 dBTP` (dispara imediato, limpa em 5 s).
- **`tp_hot` (Aviso):** True Peak acima do teto configurado (ex.: `-1,0 dBTP`) por 0,5 s.
- **`loudness_high` / `loudness_low` (Aviso/Info):** curto prazo fora da tolerância de `±3 LU` do alvo por 10–15 s.
- **`silence` (Aviso):** Master em silêncio (`≤ -60 LUFS`) por > 10 s após já ter tido programa.
- **`phase` (Aviso):** correlação L/R `< -0,3` por 5 s (risco de cancelamento em mono).
- **`ch_clip_{n}` (Aviso):** canal individual acima de `-1,0 dBFS` por 0,3 s (com link direto na UI para focar o canal).

---

## 4. Co-piloto de Mixagem com IA (`copilot.rs`)

Assistente técnico integrado (aba **Assistente**), alimentado pela API da Anthropic (`claude-sonnet-5-5` por padrão, configurável via `ANTHROPIC_API_KEY`):
- **Somente Leitura:** o modelo **não ouve o áudio** e **não altera parâmetros** do mix; ele consulta ferramentas `get_mix_state` e `get_metrics` para diagnosticar estrutura de ganho, dinâmica, EQ/mascaramento, balanço, loudness para YouTube, imagem estéreo e Lip-Sync.
- **Formato para Cabine Escura:** responde com veredito direto (`**CRÍTICO**`, `**ATENÇÃO**`, `**OK**`), tabela de evidências e lista priorizada de ajustes (`de → para`).

---

## 5. Visão Geral da Interface (LADS v2)

A interface (`ui/`) foi redesenhada na **v2 ("Slate & Signal")** para operação unificada em Desktop (`laive-desktop` WebView2) e Mobile/PWA:
- **Sidebar Lateral:** alterna entre `Mixer`, `Cenas`, `Assistente` (Co-piloto), `Conexão` e `Conta`.
- **Header:** barra de cenas rápidas (`SceneBar`, com atalhos `1`–`9`), status da X32/WebSocket, leitura de Loudness, botão `Gravar WAV` e controles nativos de janela (`WindowControls`).
- **AlertsBar:** faixa contextual exibindo alertas ativos do `Monitor` com clique para focar o canal afetado.
- **Workspace do Mixer:**
  1. **EqStage:** palco interativo de EQ com curva de resposta, nós arrastáveis (`HPF`, `Low`, `Mid`, `High`), espectro FFT em tempo real e gerenciador de presets do usuário (`EqPresetsModal`).
  2. **ChannelParams:** dock de parâmetros do canal em foco (`Trim`, `Pan`, `Compressor`, `Gate`, `Sends`, `Subgrupo`, nome/cor/papel).
  3. **LoudnessBars:** medidores LUFS (Momentâneo, Curto Prazo, Integrado, LRA, True Peak, Correlação) + toggles de Automação.
  4. **Console:** faders verticais (`VFader`), medidores VU com gradiente verde→âmbar→vermelho, `M`/`S`, edição de bancos (`BanksModal`) e retornos `FX1`/`FX2`.
  5. **MasterRail:** strip fixa à direita com Master `ST`, Limiter (`Bypass` e teto), Lip-Sync Delay e medidores de saída.
- **Telas Dedicadas:** `ScenesView` (criação/edição/exclusão, escopo parcial e tempo de fade), `CopilotView` (chat com o Co-piloto), `ConnectionView` (dispositivos de áudio, X32 IP/OSC e *Laive Bridge* Fonte/Destino) e `AccountView` (sessão WorkOS).
