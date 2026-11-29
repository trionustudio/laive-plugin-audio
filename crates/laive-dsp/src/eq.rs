//! EQ de canal: HPF (2ª ordem) + shelf grave + sino médio + shelf agudo, em biquads RBJ.
//! As frequências/Q devem ficar iguais às de `ui/src/lib/eq.ts` (a curva da tela usa a mesma matemática).

use laive_core::model::ChannelEq;

pub const LOW_HZ: f32 = 120.0;
pub const MID_HZ: f32 = 1500.0;
pub const MID_Q: f32 = 0.9;
pub const HIGH_HZ: f32 = 7000.0;
const HPF_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

#[derive(Debug, Clone, Copy)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Default for Biquad {
    fn default() -> Self {
        Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, z1: 0.0, z2: 0.0 }
    }
}

impl Biquad {
    fn set(&mut self, b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) {
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    pub fn identity(&mut self) {
        self.set(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    }

    pub fn highpass(&mut self, fc: f32, q: f32, sr: f32) {
        let w0 = 2.0 * std::f32::consts::PI * fc / sr;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        self.set((1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha);
    }

    pub fn peaking(&mut self, fc: f32, q: f32, gain_db: f32, sr: f32) {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * fc / sr;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        self.set(1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a);
    }

    pub fn low_shelf(&mut self, fc: f32, gain_db: f32, sr: f32) {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * fc / sr;
        let (sin, cos) = w0.sin_cos();
        let t = 2.0 * a.sqrt() * (sin / std::f32::consts::SQRT_2); // slope S = 1
        self.set(
            a * ((a + 1.0) - (a - 1.0) * cos + t),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
            a * ((a + 1.0) - (a - 1.0) * cos - t),
            (a + 1.0) + (a - 1.0) * cos + t,
            -2.0 * ((a - 1.0) + (a + 1.0) * cos),
            (a + 1.0) + (a - 1.0) * cos - t,
        );
    }

    pub fn high_shelf(&mut self, fc: f32, gain_db: f32, sr: f32) {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * fc / sr;
        let (sin, cos) = w0.sin_cos();
        let t = 2.0 * a.sqrt() * (sin / std::f32::consts::SQRT_2);
        self.set(
            a * ((a + 1.0) + (a - 1.0) * cos + t),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
            a * ((a + 1.0) + (a - 1.0) * cos - t),
            (a + 1.0) - (a - 1.0) * cos + t,
            2.0 * ((a - 1.0) - (a + 1.0) * cos),
            (a + 1.0) - (a - 1.0) * cos - t,
        );
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    #[cfg(test)]
    pub fn magnitude_db(&self, f: f32, sr: f32) -> f32 {
        let w = 2.0 * std::f32::consts::PI * f / sr;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).max(1e-12).log10()
    }
}

#[derive(Debug, Clone, Default)]
pub struct EqChain {
    hpf: Biquad,
    low: Biquad,
    mid: Biquad,
    high: Biquad,
    active: bool,
    last: Option<(f32, f32, f32, f32)>,
}

impl EqChain {
    /// Recalcula os coeficientes só quando os parâmetros mudam.
    pub fn update(&mut self, eq: &ChannelEq, sr: f32) {
        self.active = eq.enabled;
        if !eq.enabled {
            return;
        }
        let key = (eq.hpf_hz, eq.low_db, eq.mid_db, eq.high_db);
        if self.last == Some(key) {
            return;
        }
        self.last = Some(key);

        if eq.hpf_hz >= 20.0 {
            self.hpf.highpass(eq.hpf_hz.min(sr * 0.45), HPF_Q, sr);
        } else {
            self.hpf.identity();
        }
        if eq.low_db.abs() > 0.05 {
            self.low.low_shelf(LOW_HZ, eq.low_db, sr);
        } else {
            self.low.identity();
        }
        if eq.mid_db.abs() > 0.05 {
            self.mid.peaking(MID_HZ, MID_Q, eq.mid_db, sr);
        } else {
            self.mid.identity();
        }
        if eq.high_db.abs() > 0.05 {
            self.high.high_shelf(HIGH_HZ, eq.high_db, sr);
        } else {
            self.high.identity();
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        if !self.active {
            return x;
        }
        self.high.process(self.mid.process(self.low.process(self.hpf.process(x))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    #[test]
    fn shelves_and_bell_hit_target_gain() {
        let mut b = Biquad::default();
        b.low_shelf(LOW_HZ, 6.0, SR);
        assert!((b.magnitude_db(20.0, SR) - 6.0).abs() < 0.5);
        b.high_shelf(HIGH_HZ, -6.0, SR);
        assert!((b.magnitude_db(20_000.0, SR) + 6.0).abs() < 0.8);
        b.peaking(MID_HZ, MID_Q, 5.0, SR);
        assert!((b.magnitude_db(MID_HZ, SR) - 5.0).abs() < 0.1);
    }

    #[test]
    fn hpf_cuts_low_and_passes_high() {
        let mut b = Biquad::default();
        b.highpass(100.0, HPF_Q, SR);
        assert!(b.magnitude_db(20.0, SR) < -25.0); // 2ª ordem: ~-28 dB uma oitava e meia abaixo
        assert!(b.magnitude_db(1000.0, SR).abs() < 0.1);
    }

    #[test]
    fn disabled_chain_is_bit_exact_bypass() {
        let mut chain = EqChain::default();
        chain.update(&ChannelEq::default(), SR);
        assert_eq!(chain.process(0.37), 0.37);
    }
}
