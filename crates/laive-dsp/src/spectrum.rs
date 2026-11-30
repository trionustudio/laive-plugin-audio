//! Analisador de espectro do canal em foco: FFT de 2048 pontos (Hann) agrupada em bandas log.

use std::collections::VecDeque;

pub const FFT_SIZE: usize = 2048;
pub const BANDS: usize = 96;
const F_MIN: f32 = 20.0;
const F_MAX: f32 = 20_000.0;
const FLOOR_DB: f32 = -100.0;

pub struct SpectrumAnalyzer {
    ring: VecDeque<f32>,
    window: Vec<f32>,
    smooth: Vec<f32>,
    sample_rate: f32,
}

impl SpectrumAnalyzer {
    pub fn new(sample_rate: f32) -> Self {
        let window = (0..FFT_SIZE)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FFT_SIZE as f32).cos())
            .collect();
        Self {
            ring: VecDeque::with_capacity(FFT_SIZE),
            window,
            smooth: vec![FLOOR_DB; BANDS],
            sample_rate,
        }
    }

    pub fn reset(&mut self) {
        self.ring.clear();
        self.smooth.fill(FLOOR_DB);
    }

    pub fn push(&mut self, samples: &[f32]) {
        for &s in samples {
            if self.ring.len() == FFT_SIZE {
                self.ring.pop_front();
            }
            self.ring.push_back(s);
        }
    }

    /// Bandas em dBFS, 1 casa decimal. Ataque instantâneo, queda de 2 dB por bloco.
    pub fn analyze_into(&mut self, bands: &mut Vec<f32>) {
        let mut re = [0.0_f32; FFT_SIZE];
        let mut im = [0.0_f32; FFT_SIZE];
        let offset = FFT_SIZE - self.ring.len();
        for (i, &s) in self.ring.iter().enumerate() {
            re[offset + i] = s * self.window[offset + i];
        }
        fft(&mut re, &mut im);

        // Amplitude de um seno de pico A vira A (janela Hann: soma = N/2).
        let scale = 4.0 / FFT_SIZE as f32;
        for (real, imag) in re[..=FFT_SIZE / 2].iter_mut().zip(&im) {
            *real = real.hypot(*imag) * scale;
        }
        let amp = &re[..=FFT_SIZE / 2];
        let df = self.sample_rate / FFT_SIZE as f32;
        let ratio = (F_MAX / F_MIN).powf(1.0 / BANDS as f32);

        for b in 0..BANDS {
            let lo = F_MIN * ratio.powi(b as i32);
            let hi = lo * ratio;
            let (k_lo, k_hi) = ((lo / df).ceil() as usize, (hi / df).floor() as usize);
            let a = if k_lo <= k_hi {
                amp[k_lo..=k_hi.min(FFT_SIZE / 2)].iter().copied().fold(0.0, f32::max)
            } else {
                // Banda mais estreita que um bin: interpola no centro.
                let pos = (lo * hi).sqrt() / df;
                let i = (pos.floor() as usize).min(FFT_SIZE / 2 - 1);
                let t = pos - i as f32;
                amp[i] * (1.0 - t) + amp[i + 1] * t
            };
            let db = (20.0 * a.max(1e-6).log10()).clamp(FLOOR_DB, 0.0);
            let prev = self.smooth[b];
            self.smooth[b] = if db > prev { db } else { (prev - 2.0).max(db) };
        }
        bands.clear();
        bands.extend(self.smooth.iter().map(|v| (v * 10.0).round() / 10.0));
    }
}

/// FFT radix-2 iterativa, in-place. `re.len()` deve ser potência de 2.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0_f32, 0.0_f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_peaks_in_right_band_at_right_level() {
        let sr = 48_000.0;
        let mut an = SpectrumAnalyzer::new(sr);
        let tone: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / sr).sin())
            .collect();
        an.push(&tone);
        let mut bands = Vec::new();
        an.analyze_into(&mut bands);

        let (peak_band, peak_db) = bands
            .iter()
            .copied()
            .enumerate()
            .fold((0, f32::MIN), |m, (i, v)| if v > m.1 { (i, v) } else { m });
        let centre = 20.0 * (1000.0_f32).powf((peak_band as f32 + 0.5) / BANDS as f32);
        assert!((centre / 1000.0).log2().abs() < 0.2, "pico em {centre} Hz");
        assert!((peak_db - (-6.0)).abs() < 1.5, "nível {peak_db} dB");
    }
}
