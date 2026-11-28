mod eq;
mod limiter;
mod loudness;
mod spectrum;

use std::collections::VecDeque;

use eq::EqChain;
use limiter::Limiter;
use loudness::LoudnessMeter;
use laive_core::model::{
    ChannelRole, CompIntensity, LoudnessMetrics, MeterFrame, MixerState, MAX_CHANNELS,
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

pub struct LiveAudioEngine {
    sample_rate: f32,
    channel_dsp: Vec<ChannelDspState>,
    delay_line_l: Vec<f32>,
    delay_line_r: Vec<f32>,
    delay_write_pos: usize,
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
        Self {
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
        let frames = inputs.first().map_or(0, Vec::len);
        let mut master_l = vec![0.0_f32; frames];
        let mut master_r = vec![0.0_f32; frames];
        let mut cue_l = vec![0.0_f32; frames];
        let mut cue_r = vec![0.0_f32; frames];
        let mut channels_db = vec![-60.0_f32; MAX_CHANNELS];

        let any_solo = state.channels.iter().any(|c| c.solo_pfl)
            || state.fx1_reverb.solo_pfl
            || state.fx2_delay.solo_pfl;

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

        let mut fx1_acc = 0.0_f32;
        let mut fx2_acc = 0.0_f32;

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

            let base_gain = db_to_gain(ch.trim_db) * db_to_gain(ch.fader_db) * sub_gain;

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

            let reverb_send = db_to_gain(ch.reverb_send_db) * db_to_gain(state.fx1_reverb.fader_db);
            let delay_send = db_to_gain(ch.delay_send_db) * db_to_gain(state.fx2_delay.fader_db);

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

                    if !state.fx1_reverb.mute && reverb_send > 0.0001 {
                        let rev = processed * reverb_send * 0.35;
                        master_l[f] += rev;
                        master_r[f] += rev;
                        fx1_acc = fx1_acc.max(rev.abs());
                    }
                    if !state.fx2_delay.mute && delay_send > 0.0001 {
                        let del = processed * delay_send * 0.30;
                        master_l[f] += del;
                        master_r[f] += del;
                        fx2_acc = fx2_acc.max(del.abs());
                    }
                }

                if ch.solo_pfl {
                    cue_l[f] += processed * pan_l;
                    cue_r[f] += processed * pan_r;
                }
            }

            if is_focus {
                self.spectrum.push(&spec_block);
            }

            channels_db[idx] = if ch.mute { -60.0 } else { gain_to_db(peak) };
        }

        // 3) Master Bus: Loudness Auto-Target + Limiter + Lip-Sync Delay
        let master_gain = if state.master.mute {
            0.0
        } else {
            db_to_gain(state.master.fader_db) * db_to_gain(self.loudness_corr_db)
        };
        let ceiling = db_to_gain(state.master.ceiling_dbtp);
        let limit = if state.master.limiter_enabled { ceiling } else { f32::INFINITY };
        let delay_samples = ((state.master.lip_sync_delay_ms.clamp(0.0, 300.0) / 1000.0)
            * self.sample_rate) as usize;
        let dl_len = self.delay_line_l.len();

        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;

        for f in 0..frames {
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
            let out_l = self.delay_line_l[read_pos];
            let out_r = self.delay_line_r[read_pos];
            self.delay_write_pos = (self.delay_write_pos + 1) % dl_len;

            master_l[f] = out_l;
            master_r[f] = out_r;

            if !any_solo {
                let mon_gain = db_to_gain(state.master.monitor_pfl_db);
                cue_l[f] = out_l * mon_gain;
                cue_r[f] = out_r * mon_gain;
            }

            peak_l = peak_l.max(out_l.abs());
            peak_r = peak_r.max(out_r.abs());
        }

        // Mede a saída final (depois do limiter e do lip-sync), que é o que vai para a live.
        self.loudness.process(&master_l, &master_r);
        let m = self.loudness.reading();
        let dt = frames as f32 / self.sample_rate;

        // Correção automática de loudness: integrador lento (T=6 s). O medidor já enxerga o ganho
        // aplicado e responde com atraso de ~1,5 s, então o ganho do laço tem que ser baixo.
        if state.automation.loudness_auto && m.short_term_lufs > -45.0 {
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

        let spectrum_db = self.spectrum.analyze();

        DspMixResult {
            master_l,
            master_r,
            cue_l,
            cue_r,
            meters: MeterFrame {
                channels_db,
                fx1_db: gain_to_db(fx1_acc),
                fx2_db: gain_to_db(fx2_acc),
                master_l_db: gain_to_db(peak_l),
                master_r_db: gain_to_db(peak_r),
                pfl_active: any_solo,
                loudness: LoudnessMetrics {
                    short_term_lufs: m.short_term_lufs,
                    momentary_lufs: m.momentary_lufs,
                    integrated_lufs: m.integrated_lufs,
                    true_peak_dbtp: m.true_peak_hold_dbtp,
                    history_60s: self.history_60s.iter().copied().collect(),
                    lra: m.lra,
                    true_peak_window_dbtp: m.true_peak_window_dbtp,
                    correlation: m.correlation,
                },
                spectrum_db,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
