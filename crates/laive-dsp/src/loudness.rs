//! Medidor do master: loudness ITU-R BS.1770-4 / EBU R128 (momentâneo, curto prazo, integrado, LRA),
//! true peak 4x em janela e correlação de fase L/R.
//! Trabalha por tempo (passos de 100 ms), então o resultado não depende do tamanho do bloco de áudio.
//! Os filtros são em f64 de propósito: o HPF de 38 Hz perde precisão em f32.

use std::collections::VecDeque;
use std::f64::consts::PI;

const FLOOR_LUFS: f64 = -70.0;
const STEP_SECS: f32 = 0.1;
const MOMENTARY_STEPS: usize = 4; // 400 ms
const SHORT_STEPS: usize = 30; // 3 s
const BIN_LU: f64 = 0.1;
const BINS: usize = 751; // -70,0 .. +5,0 LUFS

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub momentary_lufs: f32,
    pub short_term_lufs: f32,
    pub integrated_lufs: f32,
    pub lra: f32,
    /// Maior true peak desde o último reset.
    pub true_peak_hold_dbtp: f32,
    /// Maior true peak nos últimos 3 s.
    pub true_peak_window_dbtp: f32,
    /// Correlação L/R nos últimos 3 s: +1 mono, 0 descorrelacionado, -1 fase invertida.
    pub correlation: f32,
}

#[derive(Debug, Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Pré-filtro (shelf de agudos) + RLB (HPF 38 Hz) da BS.1770, para qualquer taxa de amostragem.
fn k_weighting(fs: f64) -> [Biquad; 2] {
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (PI * f0 / fs).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        z: [0.0; 2],
    };

    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (PI * f0 / fs).tan();
    let a0 = 1.0 + k / q + k * k;
    let rlb = Biquad {
        b: [1.0, -2.0, 1.0],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        z: [0.0; 2],
    };
    [shelf, rlb]
}

#[inline]
fn lufs(energy: f64) -> f64 {
    -0.691 + 10.0 * energy.log10()
}

fn floor_lufs(energy: f64) -> f32 {
    lufs(energy).max(FLOOR_LUFS) as f32
}

fn to_dbtp(lin: f32) -> f32 {
    if lin <= 3.2e-4 {
        FLOOR_LUFS as f32
    } else {
        20.0 * lin.log10()
    }
}

/// Histograma de loudness com a energia de cada faixa: memória fixa, gating por faixa.
struct Hist {
    count: Vec<u64>,
    energy: Vec<f64>,
}

impl Hist {
    fn new() -> Self {
        Self { count: vec![0; BINS], energy: vec![0.0; BINS] }
    }

    fn clear(&mut self) {
        self.count.fill(0);
        self.energy.fill(0.0);
    }

    /// Descarta o que está abaixo do gate absoluto (-70 LUFS).
    fn add(&mut self, energy: f64) {
        let l = lufs(energy);
        if l.is_nan() || l < FLOOR_LUFS {
            return;
        }
        let i = (((l - FLOOR_LUFS) / BIN_LU) as usize).min(BINS - 1);
        self.count[i] += 1;
        self.energy[i] += energy;
    }

    /// Primeira faixa acima do gate relativo (`rel_lu` abaixo da média de energia das faixas já filtradas).
    fn gated_start(&self, rel_lu: f64) -> Option<usize> {
        let (n, e) = self.sums(0);
        if n == 0 {
            return None;
        }
        let gate = lufs(e / n as f64) + rel_lu;
        Some((((gate - FLOOR_LUFS) / BIN_LU).ceil().max(0.0) as usize).min(BINS - 1))
    }

    fn sums(&self, start: usize) -> (u64, f64) {
        (self.count[start..].iter().sum(), self.energy[start..].iter().sum())
    }

    fn mean_lufs_from(&self, start: usize) -> Option<f64> {
        let (n, e) = self.sums(start);
        (n > 0).then(|| lufs(e / n as f64))
    }

    fn integrated(&self) -> f32 {
        self.gated_start(-10.0)
            .and_then(|s| self.mean_lufs_from(s))
            .map_or(FLOOR_LUFS as f32, |l| l.max(FLOOR_LUFS) as f32)
    }

    /// EBU Tech 3342: percentil 95 menos percentil 10 do loudness de curto prazo acima do gate de -20 LU.
    fn lra(&self) -> f32 {
        let Some(start) = self.gated_start(-20.0) else { return 0.0 };
        let total: u64 = self.count[start..].iter().sum();
        if total == 0 {
            return 0.0;
        }
        let percentile = |q: f64| -> f64 {
            let target = ((q * total as f64).ceil() as u64).max(1);
            let mut acc = 0;
            for i in start..BINS {
                acc += self.count[i];
                if acc >= target {
                    return FLOOR_LUFS + (i as f64 + 0.5) * BIN_LU;
                }
            }
            FLOOR_LUFS + (BINS as f64 - 0.5) * BIN_LU
        };
        (percentile(0.95) - percentile(0.10)).max(0.0) as f32
    }
}

/// True peak por interpolação 4x (sinc com janela Hann, 12 pontos por fase).
/// shortcut: não é o FIR de 48 pontos do anexo 2 da BS.1770 (erro de décimos de dB perto de Nyquist);
/// trocar pelos coeficientes oficiais se for preciso certificar o medidor.
pub(crate) struct TruePeak {
    hist: [f32; 12],
    phases: [[f32; 12]; 3],
}

impl TruePeak {
    pub(crate) fn new() -> Self {
        let mut phases = [[0.0_f32; 12]; 3];
        for (p, taps) in phases.iter_mut().enumerate() {
            let mut w = [0.0_f64; 12];
            for (k, wk) in w.iter_mut().enumerate() {
                let d = k as f64 - 5.0 - (p as f64 + 1.0) / 4.0;
                let sinc = (PI * d).sin() / (PI * d);
                let hann = 0.5 * (1.0 + (PI * d / 6.0).cos());
                *wk = sinc * hann;
            }
            let sum: f64 = w.iter().sum();
            for (t, wk) in taps.iter_mut().zip(w) {
                *t = (wk / sum) as f32;
            }
        }
        Self { hist: [0.0; 12], phases }
    }

    /// Entra uma amostra; devolve o maior |valor| entre a amostra (atrasada 6) e as 3 interpoladas.
    #[inline]
    pub(crate) fn push(&mut self, x: f32) -> f32 {
        self.hist.rotate_left(1);
        self.hist[11] = x;
        let mut peak = self.hist[5].abs();
        for taps in &self.phases {
            let s: f32 = taps.iter().zip(&self.hist).map(|(w, h)| w * h).sum();
            peak = peak.max(s.abs());
        }
        peak
    }
}

fn push_capped<T>(q: &mut VecDeque<T>, v: T, cap: usize) {
    if q.len() == cap {
        q.pop_front();
    }
    q.push_back(v);
}

fn mean_last(q: &VecDeque<f64>, n: usize) -> f64 {
    let take = n.min(q.len()).max(1);
    q.iter().rev().take(take).sum::<f64>() / take as f64
}

pub struct LoudnessMeter {
    k_l: [Biquad; 2],
    k_r: [Biquad; 2],
    tp_l: TruePeak,
    tp_r: TruePeak,
    step_len: usize,
    pos: usize,
    acc_k: f64,
    acc_corr: [f64; 3], // Σ L², Σ R², Σ L·R do passo
    acc_tp: f32,
    k_steps: VecDeque<f64>,
    corr_steps: VecDeque<[f64; 3]>,
    tp_steps: VecDeque<f32>,
    tp_hold: f32,
    blocks: Hist,
    shorts: Hist,
    cached: [f32; 4], // momentâneo, curto prazo, integrado, LRA
}

impl LoudnessMeter {
    pub fn new(sample_rate: f32) -> Self {
        let k = k_weighting(f64::from(sample_rate));
        Self {
            k_l: k,
            k_r: k,
            tp_l: TruePeak::new(),
            tp_r: TruePeak::new(),
            step_len: ((sample_rate * STEP_SECS).round() as usize).max(1),
            pos: 0,
            acc_k: 0.0,
            acc_corr: [0.0; 3],
            acc_tp: 0.0,
            k_steps: VecDeque::with_capacity(SHORT_STEPS),
            corr_steps: VecDeque::with_capacity(SHORT_STEPS),
            tp_steps: VecDeque::with_capacity(SHORT_STEPS),
            tp_hold: 0.0,
            blocks: Hist::new(),
            shorts: Hist::new(),
            cached: [FLOOR_LUFS as f32, FLOOR_LUFS as f32, FLOOR_LUFS as f32, 0.0],
        }
    }

    /// Zera integrado, LRA e o hold do true peak. Momentâneo e curto prazo seguem a janela.
    pub fn reset_integrated(&mut self) {
        self.blocks.clear();
        self.shorts.clear();
        self.tp_hold = 0.0;
        self.cached[2] = FLOOR_LUFS as f32;
        self.cached[3] = 0.0;
    }

    pub fn process(&mut self, l: &[f32], r: &[f32]) {
        for (&x, &y) in l.iter().zip(r) {
            let kl = self.k_l[0].process(f64::from(x));
            let kl = self.k_l[1].process(kl);
            let kr = self.k_r[0].process(f64::from(y));
            let kr = self.k_r[1].process(kr);
            self.acc_k += kl * kl + kr * kr;
            let (xd, yd) = (f64::from(x), f64::from(y));
            self.acc_corr[0] += xd * xd;
            self.acc_corr[1] += yd * yd;
            self.acc_corr[2] += xd * yd;
            self.acc_tp = self.acc_tp.max(self.tp_l.push(x)).max(self.tp_r.push(y));
            self.pos += 1;
            if self.pos == self.step_len {
                self.end_step();
            }
        }
    }

    fn end_step(&mut self) {
        let n = self.step_len as f64;
        push_capped(&mut self.k_steps, self.acc_k / n, SHORT_STEPS);
        push_capped(&mut self.corr_steps, self.acc_corr, SHORT_STEPS);
        push_capped(&mut self.tp_steps, self.acc_tp, SHORT_STEPS);
        self.tp_hold = self.tp_hold.max(self.acc_tp);
        self.pos = 0;
        self.acc_k = 0.0;
        self.acc_corr = [0.0; 3];
        self.acc_tp = 0.0;

        let momentary = mean_last(&self.k_steps, MOMENTARY_STEPS);
        let short = mean_last(&self.k_steps, SHORT_STEPS);
        if self.k_steps.len() >= MOMENTARY_STEPS {
            self.blocks.add(momentary);
        }
        if self.k_steps.len() >= SHORT_STEPS {
            self.shorts.add(short);
        }
        self.cached = [floor_lufs(momentary), floor_lufs(short), self.blocks.integrated(), self.shorts.lra()];
    }

    pub fn reading(&self) -> Reading {
        let window = self.tp_steps.iter().copied().fold(self.acc_tp, f32::max);
        let [ll, rr, lr] = self
            .corr_steps
            .iter()
            .fold(self.acc_corr, |a, s| [a[0] + s[0], a[1] + s[1], a[2] + s[2]]);
        let denom = (ll * rr).sqrt();
        Reading {
            momentary_lufs: self.cached[0],
            short_term_lufs: self.cached[1],
            integrated_lufs: self.cached[2],
            lra: self.cached[3],
            true_peak_hold_dbtp: to_dbtp(self.tp_hold.max(self.acc_tp)),
            true_peak_window_dbtp: to_dbtp(window),
            correlation: if denom > 1e-12 { (lr / denom).clamp(-1.0, 1.0) as f32 } else { 0.0 },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn sine(freq: f32, amp: f32, secs: f32, sr: f32, phase: f32) -> Vec<f32> {
        // f64: em f32 a fase perde precisão com n grande e o seno de teste sai errado
        (0..(secs * sr) as usize)
            .map(|n| {
                let ph = 2.0 * PI * f64::from(freq) * n as f64 / f64::from(sr) + f64::from(phase);
                (f64::from(amp) * ph.sin()) as f32
            })
            .collect()
    }

    fn db(amp_db: f32) -> f32 {
        10f32.powf(amp_db / 20.0)
    }

    fn feed(m: &mut LoudnessMeter, l: &[f32], r: &[f32]) {
        // blocos de tamanho estranho: o resultado não pode depender disso
        for (cl, cr) in l.chunks(997).zip(r.chunks(997)) {
            m.process(cl, cr);
        }
    }

    fn close(a: f32, b: f32, tol: f32) {
        assert!((a - b).abs() <= tol, "esperado {b} ±{tol}, veio {a}");
    }

    #[test]
    fn seno_997hz_menos_23_le_menos_23_lufs() {
        for sr in [48_000.0, 44_100.0] {
            let mut m = LoudnessMeter::new(sr);
            let s = sine(997.0, db(-23.0), 20.0, sr, 0.0);
            feed(&mut m, &s, &s);
            let r = m.reading();
            close(r.momentary_lufs, -23.0, 0.1);
            close(r.short_term_lufs, -23.0, 0.1);
            close(r.integrated_lufs, -23.0, 0.1);
        }
    }

    #[test]
    fn silencio_digital_fica_no_piso() {
        let mut m = LoudnessMeter::new(SR);
        let z = vec![0.0; 48_000 * 5];
        feed(&mut m, &z, &z);
        let r = m.reading();
        assert_eq!(r.momentary_lufs, -70.0);
        assert_eq!(r.integrated_lufs, -70.0);
        assert_eq!(r.true_peak_hold_dbtp, -70.0);
    }

    #[test]
    fn gate_relativo_ignora_trecho_20_lu_abaixo() {
        let mut m = LoudnessMeter::new(SR);
        let mut s = sine(997.0, db(-23.0), 20.0, SR, 0.0);
        s.extend(sine(997.0, db(-43.0), 20.0, SR, 0.0));
        feed(&mut m, &s, &s);
        close(m.reading().integrated_lufs, -23.0, 0.15);
    }

    #[test]
    fn lra_de_dois_patamares_10_lu() {
        let mut m = LoudnessMeter::new(SR);
        let mut s = sine(997.0, db(-33.0), 40.0, SR, 0.0);
        s.extend(sine(997.0, db(-23.0), 40.0, SR, 0.0));
        feed(&mut m, &s, &s);
        close(m.reading().lra, 10.0, 0.5);
    }

    #[test]
    fn true_peak_acha_pico_entre_amostras() {
        // seno em fs/4 com fase de 45°: amostras em ±0,707, pico real 1,0
        let mut m = LoudnessMeter::new(SR);
        let s = sine(SR / 4.0, 1.0, 1.0, SR, std::f32::consts::FRAC_PI_4);
        let sample_peak = s.iter().fold(0.0_f32, |a, v| a.max(v.abs()));
        close(to_dbtp(sample_peak), -3.01, 0.05);
        feed(&mut m, &s, &s);
        close(m.reading().true_peak_hold_dbtp, 0.0, 0.3);
    }

    #[test]
    fn true_peak_da_janela_cai_e_o_hold_nao() {
        let mut m = LoudnessMeter::new(SR);
        let loud = sine(1000.0, 0.9, 1.0, SR, 0.0);
        feed(&mut m, &loud, &loud);
        let quiet = sine(1000.0, 0.05, 4.0, SR, 0.0);
        feed(&mut m, &quiet, &quiet);
        let r = m.reading();
        assert!(r.true_peak_hold_dbtp > -1.5, "hold {}", r.true_peak_hold_dbtp);
        assert!(r.true_peak_window_dbtp < -20.0, "janela {}", r.true_peak_window_dbtp);
        m.reset_integrated();
        assert!(m.reading().true_peak_hold_dbtp < -20.0);
    }

    #[test]
    fn correlacao_mono_invertido_e_ruido() {
        let s = sine(440.0, 0.3, 4.0, SR, 0.0);
        let inv: Vec<f32> = s.iter().map(|v| -v).collect();
        let mut m = LoudnessMeter::new(SR);
        feed(&mut m, &s, &s);
        close(m.reading().correlation, 1.0, 0.01);
        let mut m = LoudnessMeter::new(SR);
        feed(&mut m, &s, &inv);
        close(m.reading().correlation, -1.0, 0.01);

        let mut seed = 12345_u32;
        let mut noise = |n: usize| -> Vec<f32> {
            (0..n)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 8) as f32 / (1 << 24) as f32 - 0.5
                })
                .collect()
        };
        let (a, b) = (noise(48_000 * 4), noise(48_000 * 4));
        let mut m = LoudnessMeter::new(SR);
        feed(&mut m, &a, &b);
        assert!(m.reading().correlation.abs() < 0.05);
    }

    #[test]
    fn tamanho_do_bloco_nao_muda_o_resultado() {
        let s = sine(997.0, db(-20.0), 10.0, SR, 0.0);
        let mut a = LoudnessMeter::new(SR);
        a.process(&s, &s);
        let mut b = LoudnessMeter::new(SR);
        for (cl, cr) in s.chunks(64).zip(s.chunks(64)) {
            b.process(cl, cr);
        }
        close(a.reading().integrated_lufs, b.reading().integrated_lufs, 0.001);
        close(a.reading().short_term_lufs, b.reading().short_term_lufs, 0.001);
    }
}
