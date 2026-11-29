//! Limiter brickwall estéreo com lookahead e detecção de true peak (4x), no lugar do clamp duro.
//! Ganho = mínimo deslizante do ganho necessário (janela de ataque) -> release suave -> média móvel,
//! o que garante que o ganho já chegou ao valor exigido quando o pico passa, sem degrau.
//! Latência fixa (`latency()`), inclusive com o limiter desligado, para não deslocar o áudio ao ligar/desligar.

use std::collections::VecDeque;

use crate::loudness::TruePeak;

const ATTACK_SECS: f32 = 0.0015;
const RELEASE_SECS: f32 = 0.05;
/// Atraso do detector de true peak (meia janela do interpolador de 12 pontos).
const DETECTOR_LATENCY: usize = 6;
/// -0,26 dB de folga para o erro do interpolador de 12 pontos.
const MARGIN: f32 = 0.97;

pub struct Limiter {
    tp_l: TruePeak,
    tp_r: TruePeak,
    delay_l: Vec<f32>,
    delay_r: Vec<f32>,
    delay_pos: usize,
    window: usize,
    mins: VecDeque<(u64, f32)>,
    n: u64,
    release: f32,
    release_coeff: f32,
    avg_ring: Vec<f32>,
    avg_pos: usize,
    avg_sum: f64,
}

impl Limiter {
    pub fn new(sample_rate: f32) -> Self {
        let attack = ((sample_rate * ATTACK_SECS).round() as usize).max(1);
        let window = attack + 1;
        Self {
            tp_l: TruePeak::new(),
            tp_r: TruePeak::new(),
            delay_l: vec![0.0; attack + DETECTOR_LATENCY],
            delay_r: vec![0.0; attack + DETECTOR_LATENCY],
            delay_pos: 0,
            window,
            mins: VecDeque::new(),
            n: 0,
            release: 1.0,
            release_coeff: 1.0 - (-1.0 / (RELEASE_SECS * sample_rate)).exp(),
            avg_ring: vec![1.0; window],
            avg_pos: 0,
            avg_sum: window as f64,
        }
    }

    /// Atraso do áudio em amostras.
    #[cfg(test)]
    pub fn latency(&self) -> usize {
        self.delay_l.len()
    }

    /// `ceiling` é linear; `f32::INFINITY` deixa o ganho em 1 (limiter desligado) mantendo o atraso.
    #[inline]
    pub fn process(&mut self, l: f32, r: f32, ceiling: f32) -> (f32, f32) {
        let peak = self.tp_l.push(l).max(self.tp_r.push(r));
        let req = if peak > 1e-9 { (ceiling * MARGIN / peak).min(1.0) } else { 1.0 };

        while self.mins.back().is_some_and(|&(_, v)| v >= req) {
            self.mins.pop_back();
        }
        self.mins.push_back((self.n, req));
        while self.mins.front().is_some_and(|&(i, _)| i + self.window as u64 <= self.n) {
            self.mins.pop_front();
        }
        let gmin = self.mins.front().map_or(1.0, |&(_, v)| v);
        self.n += 1;

        self.release = if gmin < self.release {
            gmin
        } else {
            self.release + (gmin - self.release) * self.release_coeff
        };

        self.avg_sum += f64::from(self.release) - f64::from(self.avg_ring[self.avg_pos]);
        self.avg_ring[self.avg_pos] = self.release;
        self.avg_pos = (self.avg_pos + 1) % self.window;
        let gain = (self.avg_sum / self.window as f64) as f32;

        let p = self.delay_pos;
        let (dl, dr) = (self.delay_l[p], self.delay_r[p]);
        self.delay_l[p] = l;
        self.delay_r[p] = r;
        self.delay_pos = (p + 1) % self.delay_l.len();
        (dl * gain, dr * gain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    const SR: f32 = 48_000.0;
    const CEIL: f32 = 0.891_25; // -1 dBTP

    fn sine(freq: f64, amp: f64, phase: f64, n: usize) -> Vec<f32> {
        (0..n).map(|i| (amp * (2.0 * PI * freq * i as f64 / f64::from(SR) + phase).sin()) as f32).collect()
    }

    fn run(x: &[f32], ceiling: f32) -> Vec<f32> {
        let mut lim = Limiter::new(SR);
        x.iter().map(|&v| lim.process(v, v, ceiling).0).collect()
    }

    /// Pico verdadeiro por interpolação 8x com sinc longo (64 pontos): independente do detector do limiter.
    fn peak_8x(x: &[f32], from: usize, to: usize) -> f32 {
        let mut peak = 0.0_f64;
        for n in from.max(32)..to.min(x.len() - 32) {
            for s in 0..8 {
                let frac = f64::from(s) / 8.0;
                let mut acc = 0.0_f64;
                for j in -31_i32..=32 {
                    let d = f64::from(j) - frac;
                    let sinc = if d.abs() < 1e-9 { 1.0 } else { (PI * d).sin() / (PI * d) };
                    let hann = 0.5 * (1.0 + (PI * d / 33.0).cos());
                    acc += f64::from(x[(n as i32 + j) as usize]) * sinc * hann;
                }
                peak = peak.max(acc.abs());
            }
        }
        peak as f32
    }

    #[test]
    fn sinal_abaixo_do_teto_passa_intacto_so_atrasado() {
        let x = sine(1000.0, 0.3, 0.0, 4800);
        let y = run(&x, CEIL);
        let d = Limiter::new(SR).latency();
        for n in d..x.len() {
            assert!((y[n] - x[n - d]).abs() < 1e-6, "amostra {n}: {} vs {}", y[n], x[n - d]);
        }
    }

    #[test]
    fn seno_acima_do_teto_fica_no_teto_sem_estourar() {
        let x = sine(1000.0, 2.0, 0.0, 24_000);
        let y = run(&x, CEIL);
        let tp = peak_8x(&y, 2400, 23_000);
        assert!(tp <= CEIL * 1.03, "true peak {tp} acima do teto {CEIL}");
        assert!(tp >= CEIL * 0.93, "limitou demais: {tp}");
    }

    #[test]
    fn pico_entre_amostras_tambem_e_contido() {
        // fs/4 com fase 45°: amostras em ±1,06, pico real 1,5
        let x = sine(f64::from(SR) / 4.0, 1.5, PI / 4.0, 14_400);
        let y = run(&x, CEIL);
        let tp = peak_8x(&y, 2400, 14_000);
        assert!(tp <= CEIL * 1.03, "true peak {tp}");
    }

    #[test]
    fn clique_isolado_e_contido_e_ganho_volta_a_1() {
        let mut x = vec![0.0_f32; 24_000];
        x[5000] = 1.0;
        let y = run(&x, CEIL);
        assert!(peak_8x(&y, 0, y.len()) <= CEIL * 1.03);
        // depois do release o ganho volta ao normal
        let mut lim = Limiter::new(SR);
        for &v in &x {
            lim.process(v, v, CEIL);
        }
        let (a, _) = lim.process(0.5, 0.5, CEIL);
        for _ in 0..lim.latency() {
            lim.process(0.5, 0.5, CEIL);
        }
        let (b, _) = lim.process(0.5, 0.5, CEIL);
        assert!(a.abs() <= 0.5 && (b - 0.5).abs() < 1e-3, "{a} {b}");
    }

    #[test]
    fn desligado_nao_muda_o_ganho_nem_o_atraso() {
        let x = sine(1000.0, 2.0, 0.0, 4800);
        let y = run(&x, f32::INFINITY);
        let d = Limiter::new(SR).latency();
        for n in d..x.len() {
            assert!((y[n] - x[n - d]).abs() < 1e-6);
        }
    }
}
