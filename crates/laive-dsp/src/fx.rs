use std::f32::consts::FRAC_1_SQRT_2;

use crate::eq::Biquad;

const MIN_TIME_MS: f32 = 50.0;
const MAX_TIME_MS: f32 = 5000.0;

#[derive(Default)]
struct WetHighPass {
    filter: Biquad,
    cutoff_hz: f32,
}

impl WetHighPass {
    fn configure(&mut self, frequency: f32, sample_rate: f32) {
        let frequency = frequency.clamp(20.0, 1000.0_f32.min(sample_rate * 0.45));
        if frequency != self.cutoff_hz {
            self.filter.highpass(frequency, FRAC_1_SQRT_2, sample_rate);
            self.cutoff_hz = frequency;
        }
    }
}

pub(crate) struct Echo {
    highpass: WetHighPass,
    line: Vec<f32>,
    write: usize,
    frames: usize,
    old_frames: usize,
    fade_left: usize,
    fade_frames: usize,
}

impl Echo {
    pub(crate) fn new(sample_rate: f32) -> Self {
        Self {
            highpass: WetHighPass::default(),
            line: vec![0.0; (sample_rate * MAX_TIME_MS / 1000.0).ceil() as usize + 1],
            write: 0,
            frames: 0,
            old_frames: 0,
            fade_left: 0,
            fade_frames: (sample_rate * 0.015).round().max(1.0) as usize,
        }
    }

    pub(crate) fn configure(&mut self, time_ms: f32, cutoff_hz: f32, sample_rate: f32) {
        self.highpass.configure(cutoff_hz, sample_rate);
        let frames = (time_ms.clamp(MIN_TIME_MS, MAX_TIME_MS) * sample_rate / 1000.0)
            .round() as usize;
        let frames = frames.clamp(1, self.line.len() - 1);
        if frames != self.frames {
            self.old_frames = self.frames;
            self.frames = frames;
            if self.old_frames != 0 {
                self.fade_left = self.fade_frames;
            }
        }
    }

    pub(crate) fn process(&mut self, dry: f32) -> f32 {
        let mut wet = self.tap(self.frames);
        if self.fade_left > 0 {
            let old_weight = self.fade_left as f32 / self.fade_frames as f32;
            wet = wet * (1.0 - old_weight) + self.tap(self.old_frames) * old_weight;
            self.fade_left -= 1;
        }

        self.line[self.write] = clean(self.highpass.filter.process(dry) + wet * 0.35);
        self.write = (self.write + 1) % self.line.len();
        wet
    }

    fn tap(&self, delay_frames: usize) -> f32 {
        self.line[(self.write + self.line.len() - delay_frames) % self.line.len()]
    }
}

struct DelayLine {
    samples: Vec<f32>,
    cursor: usize,
}

impl DelayLine {
    fn new(delay_ms: f32, sample_rate: f32) -> Self {
        let frames = (delay_ms * sample_rate / 1000.0).round().max(1.0) as usize;
        Self { samples: vec![0.0; frames], cursor: 0 }
    }

    fn peek(&self) -> f32 {
        self.samples[self.cursor]
    }

    fn push(&mut self, value: f32) {
        self.samples[self.cursor] = clean(value);
        self.cursor += 1;
        if self.cursor == self.samples.len() {
            self.cursor = 0;
        }
    }

    fn diffuse(&mut self, input: f32) -> f32 {
        let delayed = self.peek();
        let output = delayed - input * 0.5;
        self.push(input + output * 0.5);
        output
    }
}

struct Comb {
    line: DelayLine,
    damped: f32,
    feedback: f32,
}

impl Comb {
    fn new(delay_ms: f32, sample_rate: f32) -> Self {
        Self { line: DelayLine::new(delay_ms, sample_rate), damped: 0.0, feedback: 0.0 }
    }

    fn process(&mut self, input: f32) -> f32 {
        let delayed = self.line.peek();
        self.damped = clean(delayed * 0.75 + self.damped * 0.25);
        self.line.push(input + self.damped * self.feedback);
        delayed
    }
}

pub(crate) struct Reverb {
    highpass: WetHighPass,
    combs: [Comb; 6],
    diffusion: [DelayLine; 2],
    decay_ms: f32,
}

impl Reverb {
    pub(crate) fn new(sample_rate: f32) -> Self {
        Self {
            highpass: WetHighPass::default(),
            combs: [29.7, 37.1, 41.1, 31.7, 39.7, 43.7].map(|ms| Comb::new(ms, sample_rate)),
            diffusion: [4.7, 6.1].map(|ms| DelayLine::new(ms, sample_rate)),
            decay_ms: 0.0,
        }
    }

    pub(crate) fn configure(&mut self, decay_ms: f32, cutoff_hz: f32, sample_rate: f32) {
        self.highpass.configure(cutoff_hz, sample_rate);
        let decay_ms = decay_ms.clamp(MIN_TIME_MS, MAX_TIME_MS);
        if decay_ms != self.decay_ms {
            let decay_frames = sample_rate * decay_ms / 1000.0;
            for comb in &mut self.combs {
                // -60 dB após o tempo de decaimento escolhido.
                comb.feedback = 0.001_f32.powf(comb.line.samples.len() as f32 / decay_frames);
            }
            self.decay_ms = decay_ms;
        }
    }

    pub(crate) fn process(&mut self, dry: f32) -> (f32, f32) {
        let input = self.highpass.filter.process(dry);
        let (left, right) = self.combs.split_at_mut(3);
        let l = left.iter_mut().map(|comb| comb.process(input)).sum::<f32>() * 0.25;
        let r = right.iter_mut().map(|comb| comb.process(input)).sum::<f32>() * 0.25;
        (self.diffusion[0].diffuse(l), self.diffusion[1].diffuse(r))
    }
}

#[inline]
fn clean(sample: f32) -> f32 {
    if sample.abs() >= 1e-20 { sample } else { 0.0 }
}
