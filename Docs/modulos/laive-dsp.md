# Módulo `laive-dsp` (`crates/laive-dsp`)

Motor de processamento digital de sinais (DSP) em tempo real do **Laive Áudio Driver**. Opera em blocos PCM de 32 canais mono @ 48 kHz e entrega dois barramentos estéreo independentes (**Master `ST`** e **Monitor `Cue/PFL`**), além das métricas completas para UI, `Monitor` e Co-piloto IA.

## Dependências
- `laive-core` (`MixerState`, `MeterFrame`, `LoudnessMetrics`, `ChannelRole`, `CompIntensity`, `MAX_CHANNELS`).

---

## Estrutura de Arquivos

### 1. `src/lib.rs` — `LiveAudioEngine` e `DspMixResult`
Ponto de entrada do motor DSP:
- **`LiveAudioEngine::new(sample_rate: u32)`:** inicializa estado DSP dos 32 canais (`EqChain`, envelope, `auto_gain`), linhas de atraso até `350 ms` para Lip-Sync, `Limiter`, `LoudnessMeter`, histórico de 60 s de LUFS e `SpectrumAnalyzer`.
- **`process_block(&mut self, inputs: &[Vec<f32>], state: &MixerState) -> DspMixResult`:**
  1. Calcula RMS por canal para **Automixer de Fala** (`speech_automixer`) e **Auto-Ducking** (`auto_ducking` acionado por energia de canais com papel `Preacher`).
  2. Para cada canal: aplica `Trim`, **Assistente de Nível** (`level_assistant`), **HPF + EQ 3 bandas**, **Gate** fixo (~−38 dBFS, atenuação de 20 dB), **Compressor** (`Soft` / `Medium` / `Strong`), fader de canal + fader de subgrupo + `Mute`, `Pan` (lei de pan L/R) e envios para `FX1 Reverb` e `FX2 Delay`.
  3. Soma os retornos de reverb estéreo e delay no **Master `ST`**. O **Monitor `Cue/PFL`** ouve os canais em solo antes do fader, pan e subgrupo e os retornos FX em solo antes do fader de retorno.
  4. Aplica **Loudness Automático** (`loudness_auto`, integrador lento `T ≈ 6 s`, limite `±6 dB`), **Limiter Lookahead**, **Lip-Sync Delay** (`0–300 ms`) e mede **Loudness + True Peak + Correlação** no sinal final de saída.
  5. Quando o tom de teste está ativo, usa 1 kHz como sinal de entrada do Master, sujeito a fader, mute, limiter e lip-sync.
  6. Atualiza o analisador de espectro (`SpectrumAnalyzer`) apenas para o canal em foco (`spectrum_channel`).
- Utilitários exportados: `db_to_gain(db)` e `gain_to_db(gain)`.

### 2. `src/eq.rs` — `EqChain`
Filtro passa-altas (HPF) em cascata com equalizador de 3 bandas fixas:
- **HPF:** corte ajustável em Hz (`hpf_hz`).
- **Low:** *low-shelf* centrado em `120 Hz`.
- **Mid:** filtro *peaking* (sino) centrado em `1,5 kHz` (`Q = 0,9`).
- **High:** *high-shelf* centrado em `7 kHz`.

### 3. `src/limiter.rs` — `Limiter`
Limiter *brickwall* estéreo com **lookahead** e detecção de **True Peak 4×**:
- Ataque de `1,5 ms`, release de `50 ms`, margem de `-0,26 dB` (`0.97`) para cobrir erro do interpolador de 12 pontos.
- Mantém **latência fixa** (`latency()`) mesmo quando desligado (`bypass`), evitando deslocamento temporal ao ativar/desativar ao vivo.

### 4. `src/loudness.rs` — `LoudnessMeter` e `TruePeak`
Medição conforme **ITU-R BS.1770-4 / EBU R128** em `f64` (filtros biquad K-weighting em dupla precisão para estabilidade do HPF de 38 Hz):
- Opera em passos de `100 ms`, tornando as leituras independentes do tamanho do bloco de áudio.
- Produz `Reading`:
  - `momentary_lufs` (janela de 400 ms / 4 passos)
  - `short_term_lufs` (janela de 3 s / 30 passos)
  - `integrated_lufs` (histórico com *gating* + `reset_integrated()`)
  - `lra` (Loudness Range)
  - `true_peak_hold_dbtp` e `true_peak_window_dbtp` (3 s) via interpolador 4×
  - `correlation` (correlação de fase L/R nos últimos 3 s: `+1` mono, `0` descorrelacionado, `-1` fase invertida)

### 5. `src/spectrum.rs` — `SpectrumAnalyzer`
Analisador de espectro em tempo real para o canal em foco:
- Janela **Hann** de `2048 pontos` (`FFT_SIZE = 2048`).
- Agrupamento em `96 bandas` logarítmicas (`BANDS = 96`) entre `20 Hz` e `20 kHz` com suavização temporal e piso em `-100 dBFS`.

### 6. `src/fx.rs` — Reverb e delay

Os envios pós-fader alimentam dois processadores com filtro passa-altas ajustável. O reverb estéreo usa filtros em pente e difusão com decaimento ajustável. O delay usa linha de atraso de 50 ms a 5 s, realimentação e transição entre tempos de atraso. Mute e fader atuam na soma dos retornos ao Master.
