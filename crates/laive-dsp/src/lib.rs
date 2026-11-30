mod eq;
mod fx;
mod limiter;
mod loudness;
mod spectrum;

use std::collections::VecDeque;

use eq::EqChain;
use fx::{Echo, Reverb};
use std::f32::consts::{FRAC_1_SQRT_2, TAU};
use limiter::Limiter;
use loudness::LoudnessMeter;
use laive_core::model::{
    ChannelRole, CompIntensity, MeterFrame, MixerState, MAX_CHANNELS,
};
use spectrum::SpectrumAnalyzer;

#[inline]
pub fn db_to_gain(db: f32) -> f32 {
    if db <= -59.5 {
        0.0
    } else {
        10.0_f32.powf(db / 20.0)
    }
}

#[inline]
pub fn gain_to_db(gain: f32) -> f32 {
    if gain <= 1e-6 {
        -60.0
    } else {
        (20.0 * gain.log10()).clamp(-60.0, 12.0)
    }
}

#[derive(Debug, Clone, Default)]
struct ChannelDspState {
    eq: EqChain,
    env: f32,
    auto_gain: f32,
}

pub struct DspMixResult {
    pub master_l: Vec<f32>,
    pub master_r: Vec<f32>,
    pub cue_l: Vec<f32>,
    pub cue_r: Vec<f32>,
    pub meters: MeterFrame,
}

impl DspMixResult {
    pub fn with_capacity(frames: usize) -> Self {
        Self {
            master_l: Vec::with_capacity(frames),
            master_r: Vec::with_capacity(frames),
            cue_l: Vec::with_capacity(frames),
            cue_r: Vec::with_capacity(frames),
            meters: MeterFrame::master_only(-90.0, -90.0),
        }
    }
}

pub struct LiveAudioEngine {
    reverb_input: Vec<f32>,
    delay_input: Vec<f32>,
    sample_rate: f32,
    channel_dsp: Vec<ChannelDspState>,
    delay_line_l: Vec<f32>,
    delay_line_r: Vec<f32>,
    delay_write_pos: usize,
    reverb: Reverb,
    echo: Echo,
    tone_phase: f32,
    limiter: Limiter,
    loudness: LoudnessMeter,
    history_60s: VecDeque<f32>,
    history_secs_acc: f32,
    loudness_corr_db: f32,
    spectrum: SpectrumAnalyzer,
    spectrum_channel: usize,
}

impl LiveAudioEngine {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate as f32;
        let max_delay_samples = (sr * 0.35) as usize; // até 350ms de Lip-Sync Delay
        let block_capacity = sample_rate as usize / 50;
        Self {
            reverb_input: Vec::with_capacity(block_capacity),
            delay_input: Vec::with_capacity(block_capacity),
            sample_rate: sr,
            channel_dsp: vec![
                ChannelDspState {
                    eq: EqChain::default(),
                    env: 0.0,
                    auto_gain: 1.0,
                };
                MAX_CHANNELS
            ],
            delay_line_l: vec![0.0; max_delay_samples.max(1)],
            delay_line_r: vec![0.0; max_delay_samples.max(1)],
            delay_write_pos: 0,
            reverb: Reverb::new(sr),
            echo: Echo::new(sr),
            tone_phase: 0.0,
            limiter: Limiter::new(sr),
            loudness: LoudnessMeter::new(sr),
            history_60s: VecDeque::from(vec![-24.0; 60]),
            history_secs_acc: 0.0,
            loudness_corr_db: 0.0,
            spectrum: SpectrumAnalyzer::new(sr),
            spectrum_channel: 0,
        }
    }

    pub fn reset_integrated(&mut self) {
        self.loudness.reset_integrated();
    }

    /// Processa um bloco de 32 canais mono -> Master ST (para OBS/vMix) + Cue/PFL (para Técnico).
    pub fn process_block(&mut self, inputs: &[Vec<f32>], state: &MixerState) -> DspMixResult {
        let mut output = DspMixResult::with_capacity(inputs.first().map_or(0, Vec::len));
        self.process_block_into(inputs, state, &mut output);
        output
    }

    /// Reutiliza os buffers do chamador e os buffers de efeitos do motor.
    pub fn process_block_into(&mut self, inputs: &[Vec<f32>], state: &MixerState, output: &mut DspMixResult) {
        let frames = inputs.first().map_or(0, Vec::len);
        let DspMixResult { master_l, master_r, cue_l, cue_r, meters } = output;
        let reverb_input = &mut self.reverb_input;
        let delay_input = &mut self.delay_input;
        for buffer in [&mut *master_l, &mut *master_r, &mut *cue_l, &mut *cue_r, &mut *reverb_input, &mut *delay_input] {
            buffer.resize(frames, 0.0);
            buffer.fill(0.0);
        }
        let channels_db = &mut meters.channels_db;
        channels_db.resize(MAX_CHANNELS, -60.0);
        channels_db.fill(-60.0);

        let any_solo = state.any_solo_active();
        let monitor_gain = db_to_gain(state.master.monitor_pfl_db);

        // 1) Calcula envelopes por canal para Automixer de fala e Auto-Ducking
        let mut preacher_energy = 0.0_f32;
        let mut active_speech_sum = 0.0_f32;

        for (idx, ch) in state.channels.iter().enumerate() {
            let Some(buf) = inputs.get(idx) else {
                continue;
            };
            let mut sum_sq = 0.0_f32;
            for &s in buf {
                sum_sq += s * s;
            }
            let rms = (sum_sq / (frames.max(1) as f32)).sqrt();
            let dsp = &mut self.channel_dsp[idx];
            dsp.env = dsp.env * 0.75 + rms * 0.25;

            if matches!(ch.role, ChannelRole::Preacher) && !ch.mute {
                preacher_energy = preacher_energy.max(dsp.env);
            }
            if matches!(ch.role, ChannelRole::Preacher | ChannelRole::Voice) && !ch.mute {
                active_speech_sum += dsp.env;
            }
        }

        // Ducking suave na banda/instrumentos quando o pregador fala
        let ducking_gain = if state.automation.auto_ducking && preacher_energy > 0.03 {
            0.38 // ~ -8.4 dB
        } else {
            1.0
        };

        // 2) Processamento por canal e soma nos barramentos
        for (idx, ch) in state.channels.iter().enumerate() {
            let Some(buf) = inputs.get(idx) else {
                continue;
            };

            let sub = state
                .subgroups
                .iter()
                .find(|s| s.id == ch.subgroup);
            let sub_gain = match sub {
                Some(s) if !s.mute => db_to_gain(s.fader_db),
                Some(_) => 0.0,
                None => 1.0,
            };

            let trim_gain = db_to_gain(ch.trim_db);
            let base_gain = trim_gain * db_to_gain(ch.fader_db) * sub_gain;

            // Automixer estilo Dugan simplificado para canais de fala
            let automix_gain = if state.automation.speech_automixer
                && matches!(ch.role, ChannelRole::Preacher | ChannelRole::Voice)
                && active_speech_sum > 0.002
            {
                (self.channel_dsp[idx].env / active_speech_sum).clamp(0.15, 1.0)
            } else {
                1.0
            };

            // Assistente de nível (mantém canais ativos próximos de um alvo saudável)
            if state.automation.level_assistant && self.channel_dsp[idx].env > 0.005 {
                let target = match ch.role {
                    ChannelRole::Preacher => 0.22,
                    ChannelRole::Voice => 0.18,
                    ChannelRole::Instrument => 0.14,
                    ChannelRole::Playback => 0.16,
                    ChannelRole::Ambience => 0.07,
                };
                let desired = (target / self.channel_dsp[idx].env).clamp(0.4, 2.2);
                self.channel_dsp[idx].auto_gain =
                    self.channel_dsp[idx].auto_gain * 0.92 + desired * 0.08;
            } else {
                self.channel_dsp[idx].auto_gain =
                    self.channel_dsp[idx].auto_gain * 0.9 + 0.1;
            }

            let role_duck = if matches!(ch.role, ChannelRole::Instrument | ChannelRole::Playback) {
                ducking_gain
            } else {
                1.0
            };

            let pan = ch.pan.clamp(-1.0, 1.0);
            let pan_l = ((1.0 - pan) * 0.5).sqrt();
            let pan_r = ((1.0 + pan) * 0.5).sqrt();

            let reverb_send = db_to_gain(ch.reverb_send_db);
            let delay_send = db_to_gain(ch.delay_send_db);

            let mut peak = 0.0_f32;
            let sr = self.sample_rate;
            self.channel_dsp[idx].eq.update(&ch.eq, sr);
            let is_focus = idx + 1 == state.spectrum_channel;
            if is_focus && self.spectrum_channel != idx + 1 {
                self.spectrum_channel = idx + 1;
                self.spectrum.reset();
            }
            let mut spec_block: Vec<f32> = if is_focus { Vec::with_capacity(frames) } else { Vec::new() };

            for f in 0..frames {
                let mut s = self.channel_dsp[idx].eq.process(buf[f]);

                // Gate simples
                if ch.gate_enabled && self.channel_dsp[idx].env < 0.012 {
                    s *= 0.1;
                }

                // Compressor simplificado (soft-knee)
                let comp_thresh = match ch.comp {
                    CompIntensity::Off => 10.0,
                    CompIntensity::Soft => 0.45,
                    CompIntensity::Medium => 0.28,
                    CompIntensity::Strong => 0.16,
                };
                let abs_s = s.abs();
                if abs_s > comp_thresh {
                    let excess = abs_s - comp_thresh;
                    let ratio = match ch.comp {
                        CompIntensity::Off => 1.0,
                        CompIntensity::Soft => 2.0,
                        CompIntensity::Medium => 3.5,
                        CompIntensity::Strong => 6.0,
                    };
                    let compressed = comp_thresh + excess / ratio;
                    s = s.signum() * compressed;
                }

                if is_focus {
                    spec_block.push(s);
                }

                let processed = s
                    * base_gain
                    * automix_gain
                    * self.channel_dsp[idx].auto_gain
                    * role_duck;

                peak = peak.max(processed.abs());

                if !ch.mute {
                    master_l[f] += processed * pan_l;
                    master_r[f] += processed * pan_r;

                    reverb_input[f] += processed * reverb_send;
                    delay_input[f] += processed * delay_send;
                }

                if ch.solo_pfl {
                    let pfl = s * trim_gain * FRAC_1_SQRT_2;
                    cue_l[f] += pfl;
                    cue_r[f] += pfl;
                }
            }

            if is_focus {
                self.spectrum.push(&spec_block);
            }

            channels_db[idx] = if ch.mute { -60.0 } else { gain_to_db(peak) };
        }

        self.reverb.configure(state.fx1_reverb.decay_or_time_ms, state.fx1_reverb.hpf_hz, self.sample_rate);
        self.echo.configure(state.fx2_delay.decay_or_time_ms, state.fx2_delay.hpf_hz, self.sample_rate);
        let reverb_gain = if state.fx1_reverb.mute { 0.0 } else { db_to_gain(state.fx1_reverb.fader_db) };
        let delay_gain = if state.fx2_delay.mute { 0.0 } else { db_to_gain(state.fx2_delay.fader_db) };
        let mut fx1_acc = 0.0_f32;
        let mut fx2_acc = 0.0_f32;

        // 3) Retornos de efeitos e Master ST.
        let test_tone = state.connection.test_tone;
        let master_gain = if state.master.mute {
            0.0
        } else if test_tone {
            db_to_gain(state.master.fader_db)
        } else {
            db_to_gain(state.master.fader_db) * db_to_gain(self.loudness_corr_db)
        };
        if !test_tone {
            self.tone_phase = 0.0;
        }
        let tone_step = TAU * 1000.0 / self.sample_rate;
        let ceiling = db_to_gain(state.master.ceiling_dbtp);
        let limit = if state.master.limiter_enabled { ceiling } else { f32::INFINITY };
        let delay_samples = ((state.master.lip_sync_delay_ms.clamp(0.0, 300.0) / 1000.0)
            * self.sample_rate) as usize;
        let dl_len = self.delay_line_l.len();

        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;

        for f in 0..frames {
            let (wet_l, wet_r) = self.reverb.process(reverb_input[f]);
            let echo = self.echo.process(delay_input[f]);
            let (rev_l, rev_r) = (wet_l * reverb_gain, wet_r * reverb_gain);
            let del = echo * delay_gain;
            fx1_acc = fx1_acc.max(rev_l.abs()).max(rev_r.abs());
            fx2_acc = fx2_acc.max(del.abs());
            master_l[f] += rev_l + del;
            master_r[f] += rev_r + del;
            if state.fx1_reverb.solo_pfl {
                cue_l[f] += wet_l;
                cue_r[f] += wet_r;
            }
            if state.fx2_delay.solo_pfl {
                cue_l[f] += echo;
                cue_r[f] += echo;
            }

            if test_tone {
                let tone = self.tone_phase.sin() * 0.125;
                self.tone_phase = (self.tone_phase + tone_step) % TAU;
                master_l[f] = tone;
                master_r[f] = tone;
            }

            // Limiter sempre no caminho (latência fixa); desligado = teto infinito.
            let (mut l, mut r) =
                self.limiter.process(master_l[f] * master_gain, master_r[f] * master_gain, limit);
            if state.master.limiter_enabled {
                // Rede de segurança: só atua se a detecção errar por mais que a folga.
                l = l.clamp(-ceiling, ceiling);
                r = r.clamp(-ceiling, ceiling);
            }

            // Delay de Lip-Sync
            self.delay_line_l[self.delay_write_pos] = l;
            self.delay_line_r[self.delay_write_pos] = r;
            let read_pos = (self.delay_write_pos + dl_len - (delay_samples % dl_len)) % dl_len;
            // Silencia imediatamente, inclusive amostras anteriores no delay e no lookahead.
            let out_l = if state.master.mute { 0.0 } else { self.delay_line_l[read_pos] };
            let out_r = if state.master.mute { 0.0 } else { self.delay_line_r[read_pos] };
            self.delay_write_pos = (self.delay_write_pos + 1) % dl_len;

            master_l[f] = out_l;
            master_r[f] = out_r;

            if any_solo {
                cue_l[f] *= monitor_gain;
                cue_r[f] *= monitor_gain;
            } else {
                cue_l[f] = out_l * monitor_gain;
                cue_r[f] = out_r * monitor_gain;
            }

            peak_l = peak_l.max(out_l.abs());
            peak_r = peak_r.max(out_r.abs());
        }

        // Mede a saída final (depois do limiter e do lip-sync), que é o que vai para a live.
        self.loudness.process(master_l, master_r);
        let m = self.loudness.reading();
        let dt = frames as f32 / self.sample_rate;

        // Correção automática de loudness: integrador lento (T=6 s). O medidor já enxerga o ganho
        // aplicado e responde com atraso de ~1,5 s, então o ganho do laço tem que ser baixo.
        if !test_tone && state.automation.loudness_auto && m.short_term_lufs > -45.0 {
            let err_db = state.automation.target_lufs - m.short_term_lufs;
            self.loudness_corr_db = (self.loudness_corr_db + err_db * dt / 6.0).clamp(-6.0, 6.0);
        } else {
            self.loudness_corr_db *= (1.0 - dt).max(0.0);
        }

        self.history_secs_acc += dt;
        if self.history_secs_acc >= 1.0 {
            self.history_secs_acc -= 1.0;
            if self.history_60s.len() >= 60 {
                self.history_60s.pop_front();
            }
            self.history_60s.push_back(m.short_term_lufs);
        }

        self.spectrum.analyze_into(&mut meters.spectrum_db);
        meters.fx1_db = gain_to_db(fx1_acc);
        meters.fx2_db = gain_to_db(fx2_acc);
        meters.master_l_db = gain_to_db(peak_l);
        meters.master_r_db = gain_to_db(peak_r);
        meters.pfl_active = any_solo;
        meters.loudness.short_term_lufs = m.short_term_lufs;
        meters.loudness.momentary_lufs = m.momentary_lufs;
        meters.loudness.integrated_lufs = m.integrated_lufs;
        meters.loudness.true_peak_dbtp = m.true_peak_hold_dbtp;
        meters.loudness.history_60s.clear();
        meters.loudness.history_60s.extend(self.history_60s.iter().copied());
        meters.loudness.lra = m.lra;
        meters.loudness.true_peak_window_dbtp = m.true_peak_window_dbtp;
        meters.loudness.correlation = m.correlation;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_output_buffers_across_block_sizes() {
        let state = MixerState::default_church_setup();
        let mut engine = LiveAudioEngine::new(48_000);
        let mut output = DspMixResult::with_capacity(960);
        let master = output.master_l.as_ptr();
        let cue = output.cue_l.as_ptr();
        for frames in [960, 240, 960] {
            engine.process_block_into(&[vec![0.0; frames]], &state, &mut output);
            assert_eq!(output.master_l.as_ptr(), master);
            assert_eq!(output.cue_l.as_ptr(), cue);
            assert_eq!(output.master_l, vec![0.0; frames]);
            assert_eq!(output.cue_l, vec![0.0; frames]);
        }
    }

    #[test]
    fn engine_mixes_and_isolates_pfl() {
        let mut engine = LiveAudioEngine::new(48_000);
        let mut state = MixerState::default_church_setup();
        state.channels[28].solo_pfl = true; // Pastor PR

        let mut inputs = vec![vec![0.0_f32; 128]; MAX_CHANNELS];
        for s in &mut inputs[28] {
            *s = 0.25;
        }

        let res = engine.process_block(&inputs, &state);
        assert!(res.meters.pfl_active);
        assert!(res.cue_l.iter().any(|&v| v.abs() > 0.01));
        assert!(res.master_l.iter().any(|&v| v.abs() > 0.01));
    }

    fn clean_mix() -> MixerState {
        let mut state = MixerState::default_church_setup();
        state.automation.speech_automixer = false;
        state.automation.level_assistant = false;
        state.automation.auto_ducking = false;
        state.automation.loudness_auto = false;
        state.master.limiter_enabled = false;
        for channel in &mut state.channels {
            channel.mute = true;
            channel.reverb_send_db = -60.0;
            channel.delay_send_db = -60.0;
        }
        let channel = &mut state.channels[0];
        channel.mute = false;
        channel.trim_db = 0.0;
        channel.fader_db = 0.0;
        channel.eq.enabled = false;
        channel.gate_enabled = false;
        channel.comp = CompIntensity::Off;
        state
    }

    #[test]
    fn pfl_ignores_channel_fader_pan_mute_and_subgroup() {
        let mut state = clean_mix();
        state.channels[0].fader_db = -60.0;
        state.channels[0].pan = -1.0;
        state.channels[0].mute = true;
        state.channels[0].solo_pfl = true;
        for subgroup in &mut state.subgroups {
            subgroup.mute = true;
        }

        let mixed = LiveAudioEngine::new(48_000).process_block(&[vec![0.25; 128]], &state);
        assert!(mixed.master_l.iter().all(|&sample| sample == 0.0));
        assert!(mixed.cue_l.iter().all(|&sample| sample > 0.1));
        assert_eq!(mixed.cue_l, mixed.cue_r);
    }

    #[test]
    fn delay_return_uses_time_and_fx_solo_is_pre_fader() {
        let mut state = clean_mix();
        state.channels[0].delay_send_db = 0.0;
        state.fx2_delay.fader_db = -60.0;
        state.fx2_delay.mute = true;
        state.fx2_delay.solo_pfl = true;
        state.fx2_delay.decay_or_time_ms = 80.0;
        let mut engine = LiveAudioEngine::new(48_000);
        let mut impulse = vec![0.0; 4096];
        impulse[0] = 0.5;

        let mixed = engine.process_block(&[impulse], &state);
        assert!(mixed.cue_l[..3840].iter().all(|&sample| sample == 0.0));
        assert!(mixed.cue_l[3840].abs() > 0.05);
        assert!(mixed.master_l[3840..].iter().all(|&sample| sample == 0.0));
    }

    #[test]
    fn reverb_has_stereo_tail_after_the_dry_input_stops() {
        let mut state = clean_mix();
        state.channels[0].reverb_send_db = 0.0;
        state.fx1_reverb.fader_db = 0.0;
        let mut engine = LiveAudioEngine::new(48_000);
        let mut impulse = vec![0.0; 960];
        impulse[0] = 0.5;

        let first = engine.process_block(&[impulse], &state);
        assert_eq!(first.meters.fx1_db, -60.0);
        let tail = engine.process_block(&[vec![0.0; 4800]], &state);
        assert!(tail.master_l.iter().any(|&sample| sample.abs() > 0.001));
        assert!(tail.master_r.iter().any(|&sample| sample.abs() > 0.001));
        assert_ne!(tail.master_l, tail.master_r);
    }

    #[test]
    fn test_tone_obeys_master_mute_limiter_and_lip_sync() {
        let mut state = clean_mix();
        state.connection.test_tone = true;
        state.master.limiter_enabled = true;
        state.master.ceiling_dbtp = -30.0;
        state.master.lip_sync_delay_ms = 10.0;
        let input = [vec![0.0; 2048]];
        let mut engine = LiveAudioEngine::new(48_000);

        let mixed = engine.process_block(&input, &state);
        let peak = mixed.master_l.iter().map(|sample| sample.abs()).fold(0.0, f32::max);
        assert!(peak > 0.02 && peak <= db_to_gain(-30.0));
        assert!(mixed.master_l[..480].iter().all(|&sample| sample == 0.0));

        state.master.mute = true;
        let muted = engine.process_block(&input, &state);
        assert!(muted.master_l.iter().all(|&sample| sample == 0.0));
        assert_eq!(muted.meters.master_l_db, -60.0);
    }

    /// O laço de loudness_auto mede a própria saída com atraso; tem que convergir sem oscilar.
    #[test]
    fn loudness_auto_converge_sem_oscilar() {
        let mut engine = LiveAudioEngine::new(48_000);
        let mut state = MixerState::default_church_setup();
        state.automation.loudness_auto = false;
        state.automation.speech_automixer = false;
        state.automation.level_assistant = false;
        state.automation.auto_ducking = false;
        state.channels[28].mute = false;
        state.channels[28].solo_pfl = false;

        let mut n = 0_usize;
        let mut run = |engine: &mut LiveAudioEngine, state: &MixerState, secs: usize| -> Vec<f32> {
            let mut st = Vec::new();
            for _ in 0..(48_000 * secs / 512) {
                let mut inputs = vec![vec![0.0_f32; 512]; MAX_CHANNELS];
                for s in &mut inputs[28] {
                    *s = 0.1 * (2.0 * std::f64::consts::PI * 1000.0 * n as f64 / 48_000.0).sin() as f32;
                    n += 1;
                }
                st.push(engine.process_block(&inputs, state).meters.loudness.short_term_lufs);
            }
            st
        };

        let open_loop = *run(&mut engine, &state, 8).last().unwrap();
        assert!(open_loop > -45.0, "sem sinal no master: {open_loop}");

        state.automation.loudness_auto = true;
        state.automation.target_lufs = open_loop + 4.0; // dentro do alcance de ±6 dB
        let st = run(&mut engine, &state, 60);
        let tail = &st[st.len() - 48_000 * 10 / 512..];
        let (lo, hi) = tail.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        assert!((tail[tail.len() - 1] - state.automation.target_lufs).abs() < 0.5, "terminou em {}", tail[tail.len() - 1]);
        assert!(hi - lo < 0.3, "oscila entre {lo} e {hi}");
    }
}
