/// Reamostrador multicanal (cúbico de Catmull-Rom) com razão variável. A razão fica a ~1 ± 0,1 %:
/// só compensa a diferença entre o relógio da fonte e o do consumidor.
pub struct Resampler {
    channels: usize,
    /// Frames intercalados. O primeiro frame é o histórico exigido pelo interpolador.
    buf: Vec<f32>,
    pos: f64,
}

impl Resampler {
    pub fn new(channels: usize) -> Self {
        let channels = channels.max(1);
        Self { channels, buf: vec![0.0; channels], pos: 1.0 }
    }

    fn frames(&self) -> usize {
        self.buf.len() / self.channels
    }

    /// `interleaved`: frames com `channels` amostras cada.
    pub fn push(&mut self, interleaved: &[f32]) {
        self.buf.extend_from_slice(&interleaved[..interleaved.len() - interleaved.len() % self.channels]);
    }

    /// Frames de entrada ainda utilizáveis (à frente da posição de leitura).
    pub fn level(&self) -> f64 {
        (self.frames() as f64 - 2.0 - self.pos).max(0.0)
    }

    /// Gera até `max_out` frames; `ratio` = frames de entrada consumidos por frame de saída.
    /// Devolve quantos gerou (menos que `max_out` = faltou entrada).
    pub fn process(&mut self, ratio: f64, max_out: usize, out: &mut Vec<f32>) -> usize {
        let ch = self.channels;
        let mut n = 0;
        while n < max_out {
            let i = self.pos as usize;
            if i + 2 >= self.frames() {
                break;
            }
            let t = (self.pos - i as f64) as f32;
            for c in 0..ch {
                out.push(catmull_rom(
                    self.buf[(i - 1) * ch + c],
                    self.buf[i * ch + c],
                    self.buf[(i + 1) * ch + c],
                    self.buf[(i + 2) * ch + c],
                    t,
                ));
            }
            self.pos += ratio;
            n += 1;
        }
        let consumed = (self.pos as usize).saturating_sub(1);
        if consumed >= 2048 {
            self.buf.drain(..consumed * ch);
            self.pos -= consumed as f64;
        }
        n
    }
}

fn catmull_rom(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    0.5 * (2.0 * p1
        + (p2 - p0) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t
        + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t * t * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(frames: usize, offset: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|n| {
                let v = (2.0 * std::f32::consts::PI * 440.0 * (n + offset) as f32 / 48_000.0).sin() * 0.5;
                [v, -v]
            })
            .collect()
    }

    #[test]
    fn ratio_one_is_transparent() {
        let mut rs = Resampler::new(2);
        let input = sine(1000, 0);
        rs.push(&input);
        let mut out = Vec::new();
        let n = rs.process(1.0, 900, &mut out);
        assert_eq!(n, 900);
        for (a, b) in out.iter().zip(&input) {
            assert!((a - b).abs() < 1e-6);
        }
    }

    #[test]
    fn ratio_changes_the_amount_consumed() {
        let mut rs = Resampler::new(2);
        rs.push(&sine(10_000, 0));
        let before = rs.level();
        let mut out = Vec::new();
        rs.process(1.01, 1000, &mut out);
        let consumed = before - rs.level();
        assert!((consumed - 1010.0).abs() < 1.5, "consumiu {consumed}");
    }

    #[test]
    fn stays_smooth_across_pushes_and_ratio_changes() {
        let mut rs = Resampler::new(2);
        let mut out = Vec::new();
        let mut offset = 0;
        for k in 0..200 {
            rs.push(&sine(120, offset));
            offset += 120;
            let ratio = 1.0 + 0.0008 * ((k as f64) * 0.1).sin();
            rs.process(ratio, 118, &mut out);
        }
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        // Seno de 440 Hz a 0,5: passo máximo ≈ 0,029 por amostra.
        let max_step = left.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(max_step < 0.035, "degrau {max_step}");
    }

    #[test]
    fn channels_never_mix() {
        let mut rs = Resampler::new(8);
        // Canal k vale sempre (k+1)/10: qualquer vazamento entre canais aparece.
        let input: Vec<f32> = (0..4000).flat_map(|_| (0..8).map(|k| (k + 1) as f32 / 10.0)).collect();
        rs.push(&input);
        let mut out = Vec::new();
        let n = rs.process(1.0007, 3000, &mut out);
        assert_eq!(out.len(), n * 8);
        for frame in out.as_chunks::<8>().0.iter().skip(4) {
            for (k, v) in frame.iter().enumerate() {
                assert!((v - (k + 1) as f32 / 10.0).abs() < 1e-5, "canal {k} = {v}");
            }
        }
    }
}
