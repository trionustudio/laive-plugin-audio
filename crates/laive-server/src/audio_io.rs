use std::collections::VecDeque;
use std::sync::{Arc, Mutex, atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig, SupportedStreamConfig};
use laive_core::{bridge::Resampler, model::{MAX_CHANNELS, SAMPLE_RATE_HZ}};
use tracing::{info, warn};

pub const DISABLED_INPUT_NAME: &str = "Nenhuma entrada";
pub const SIM_INPUT_NAME: &str = "Simulação de Culto (Teste)";
pub const DEFAULT_OUTPUT_NAME: &str = "Padrão do Sistema (OBS / Monitor)";

pub fn is_physical_input(name: &str) -> bool {
    name != SIM_INPUT_NAME && name != DISABLED_INPUT_NAME
}

pub fn list_input_devices() -> Vec<String> {
    let mut list = vec![DISABLED_INPUT_NAME.to_string(), SIM_INPUT_NAME.to_string()];
    let host = cpal::default_host();
    if let Ok(devices) = host.input_devices() {
        for dev in devices {
            if let Ok(name) = dev.name()
                && !list.contains(&name) {
                    list.push(name);
                }
        }
    }
    list
}

pub fn list_output_devices() -> Vec<String> {
    let mut list = vec![DEFAULT_OUTPUT_NAME.to_string()];
    let host = cpal::default_host();
    if let Ok(devices) = host.output_devices() {
        for dev in devices {
            if let Ok(name) = dev.name()
                && !list.contains(&name) {
                    list.push(name);
                }
        }
    }
    list
}

type AudioQueue = Arc<Mutex<VecDeque<f32>>>;

/// A taxa nominal é fixa, mas cada interface tem um oscilador independente.
#[derive(Default)]
struct QueueClock {
    error: f64,
}

impl QueueClock {
    fn ratio(&mut self, available: usize, target: usize) -> f64 {
        let error = (available as f64 - target as f64) / f64::from(SAMPLE_RATE_HZ);
        self.error += 0.02 * (error - self.error);
        1.0 + (self.error * 0.3).clamp(-0.004, 0.004)
    }
}

pub struct CaptureReader {
    channels: usize,
    primed: bool,
    clock: QueueClock,
    converter: Resampler,
    input: Vec<f32>,
    converted: Vec<f32>,
}

impl CaptureReader {
    pub fn new() -> Self {
        Self {
            channels: 0,
            primed: false,
            clock: QueueClock::default(),
            converter: Resampler::new(1),
            input: Vec::new(),
            converted: Vec::new(),
        }
    }

    pub fn read(&mut self, queue: &AudioQueue, channels: usize, frames: usize, output: &mut [Vec<f32>]) {
        if channels != self.channels {
            *self = Self::new();
            self.channels = channels;
            self.converter = Resampler::new(channels);
        }
        if channels == 0 {
            return;
        }
        self.input.clear();
        self.converted.clear();
        let ratio = {
            let Ok(mut queue) = queue.lock() else { return };
            let available = queue.len() / channels;
            if !self.primed && available < frames + SAMPLE_RATE_HZ as usize / 100 {
                return;
            }
            self.primed = true;
            let ratio = self.clock.ratio(available, frames + SAMPLE_RATE_HZ as usize / 100);
            let needed = ((frames as f64 * ratio).ceil() + 4.0 - self.converter.level()).max(0.0) as usize;
            let take = needed.min(available) * channels;
            self.input.extend(queue.drain(..take));
            ratio
        };
        self.converter.push(&self.input);
        let produced = self.converter.process(ratio, frames, &mut self.converted);
        for (index, frame) in self.converted.chunks_exact(channels).enumerate() {
            for (channel, sample) in output.iter_mut().zip(frame) {
                channel[index] = *sample;
            }
        }
        if produced < frames {
            self.primed = false;
        }
    }
}

pub struct AudioDeviceHandle {
    commands: mpsc::Sender<(String, String)>,
    pub output_active: Arc<AtomicBool>,
}

struct OpenStream {
    _stream: Stream,
    failed: Arc<AtomicBool>,
}

impl AudioDeviceHandle {
    pub fn spawn(
        mut input: String,
        mut output: String,
        input_queue: AudioQueue,
        output_queue: AudioQueue,
        input_channels: Arc<AtomicUsize>,
        bridge_output: Arc<AtomicBool>,
    ) -> Self {
        let (commands, rx) = mpsc::channel();
        let output_active = Arc::new(AtomicBool::new(false));
        let active = output_active.clone();
        std::thread::spawn(move || {
            let mut capture: Option<OpenStream> = None;
            let mut playback: Option<OpenStream> = None;
            let retry = Duration::from_secs(1);
            let mut input_retry = Instant::now();
            let mut output_retry = input_retry;
            loop {
                if capture.as_ref().is_some_and(|s| s.failed.load(Ordering::Acquire)) {
                    capture = None;
                    input_channels.store(0, Ordering::Release);
                    clear(&input_queue);
                    input_retry = Instant::now() + retry;
                }
                if playback.as_ref().is_some_and(|s| s.failed.load(Ordering::Acquire)) {
                    playback = None;
                    active.store(false, Ordering::Release);
                    clear(&output_queue);
                    output_retry = Instant::now() + retry;
                }
                if is_physical_input(&input) && capture.is_none() && Instant::now() >= input_retry {
                    clear(&input_queue);
                    if let Some((stream, channels)) = start_input(&input, input_queue.clone()) {
                        capture = Some(stream);
                        input_channels.store(channels, Ordering::Release);
                    }
                    input_retry = Instant::now() + retry;
                }
                if playback.is_none() && Instant::now() >= output_retry {
                    clear(&output_queue);
                    playback = start_output(&output, output_queue.clone(), bridge_output.clone());
                    active.store(playback.is_some(), Ordering::Release);
                    output_retry = Instant::now() + retry;
                }

                match rx.recv_timeout(Duration::from_millis(200)) {
                    Ok((new_input, new_output)) => {
                        if input != new_input {
                            capture = None;
                            input_channels.store(0, Ordering::Release);
                            clear(&input_queue);
                            input = new_input;
                            input_retry = Instant::now();
                        }
                        if output != new_output {
                            playback = None;
                            active.store(false, Ordering::Release);
                            clear(&output_queue);
                            output = new_output;
                            output_retry = Instant::now();
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        Self { commands, output_active }
    }

    pub fn switch_devices(&self, input: String, output: String) -> bool {
        self.commands.send((input, output)).is_ok()
    }
}

fn clear(queue: &AudioQueue) {
    if let Ok(mut q) = queue.lock() {
        q.clear();
    }
}

fn supported_format(format: SampleFormat) -> bool {
    matches!(format, SampleFormat::F32 | SampleFormat::I16 | SampleFormat::U16 | SampleFormat::I32)
}

fn take_config(device: &cpal::Device, input: bool) -> Option<SupportedStreamConfig> {
    let default = if input {
        device.default_input_config().ok()?
    } else {
        device.default_output_config().ok()?
    };
    let mut ranges = if input {
        device.supported_input_configs().ok().map(|configs| configs.collect::<Vec<_>>()).unwrap_or_default()
    } else {
        device.supported_output_configs().ok().map(|configs| configs.collect::<Vec<_>>()).unwrap_or_default()
    };
    // Keep the output layout. For a multichannel capture interface prefer its highest
    // supported channel count so stereo defaults do not discard X-USB inputs.
    ranges.retain(|range| supported_format(range.sample_format())
        && if input { range.channels() >= default.channels() } else { range.channels() == default.channels() }
        && (range.min_sample_rate().0..=range.max_sample_rate().0).contains(&SAMPLE_RATE_HZ));
    ranges.sort_by_key(|range| (range.channels(), range.sample_format() == default.sample_format()));
    ranges.pop().map(|range| range.with_sample_rate(cpal::SampleRate(SAMPLE_RATE_HZ)))
        .or_else(|| supported_format(default.sample_format()).then_some(default))
}

fn mark_failed(failed: Arc<AtomicBool>, flow: &'static str) -> impl FnMut(cpal::StreamError) + Send {
    move |err| {
        if !failed.swap(true, Ordering::AcqRel) {
            warn!("Erro no stream de {flow}: {err}");
        }
    }
}

fn start_input(name: &str, queue: AudioQueue) -> Option<(OpenStream, usize)> {
    let device = cpal::default_host().input_devices().ok()?
        .find(|device| device.name().is_ok_and(|label| label == name))?;
    let supported = take_config(&device, true)?;
    let channels = usize::from(supported.channels()).min(MAX_CHANNELS);
    let config = supported.config();
    let failed = Arc::new(AtomicBool::new(false));
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build_input::<f32>(&device, &config, queue, failed.clone()),
        SampleFormat::I16 => build_input::<i16>(&device, &config, queue, failed.clone()),
        SampleFormat::U16 => build_input::<u16>(&device, &config, queue, failed.clone()),
        SampleFormat::I32 => build_input::<i32>(&device, &config, queue, failed.clone()),
        _ => return None,
    }.ok()?;
    stream.play().ok()?;
    info!("Entrada ativa em '{name}' ({} Hz, {channels} ch)", config.sample_rate.0);
    Some((OpenStream { _stream: stream, failed }, channels))
}

fn build_input<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    queue: AudioQueue,
    failed: Arc<AtomicBool>,
) -> Result<Stream, cpal::BuildStreamError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let stride = usize::from(config.channels);
    let channels = stride.min(MAX_CHANNELS);
    let mut capture = CaptureBuffer::new(channels, config.sample_rate.0, queue);
    let mut pcm = Vec::new();
    let report = failed.clone();
    device.build_input_stream(config, move |data: &[T], _| {
        if !failed.load(Ordering::Acquire) {
            pcm.clear();
            for frame in data.chunks_exact(stride) {
                pcm.extend(frame[..channels].iter().map(|&sample| {
                    let sample = f32::from_sample(sample);
                    if sample.is_finite() { sample } else { 0.0 }
                }));
            }
            capture.push(&pcm);
        }
    }, mark_failed(report, "entrada"), None)
}

struct CaptureBuffer {
    queue: AudioQueue,
    channels: usize,
    ratio: f64,
    resampler: Resampler,
    converted: Vec<f32>,
}

impl CaptureBuffer {
    fn new(channels: usize, input_rate: u32, queue: AudioQueue) -> Self {
        Self {
            queue, channels,
            ratio: f64::from(input_rate) / f64::from(SAMPLE_RATE_HZ),
            resampler: Resampler::new(channels),
            converted: Vec::new(),
        }
    }

    fn push(&mut self, pcm: &[f32]) {
        let samples = if self.ratio == 1.0 {
            pcm
        } else {
            self.converted.clear();
            self.resampler.push(pcm);
            let frames = (self.resampler.level() / self.ratio).ceil() as usize;
            self.resampler.process(self.ratio, frames, &mut self.converted);
            &self.converted
        };
        if let Ok(mut q) = self.queue.lock() {
            q.extend(samples);
            let maximum = (SAMPLE_RATE_HZ as usize / 4) * self.channels;
            let excess = q.len().saturating_sub(maximum);
            q.drain(..excess);
        }
    }
}

fn start_output(name: &str, queue: AudioQueue, bridge_output: Arc<AtomicBool>) -> Option<OpenStream> {
    let host = cpal::default_host();
    let device = if name == DEFAULT_OUTPUT_NAME {
        host.default_output_device()?
    } else {
        host.output_devices().ok()?
            .find(|device| device.name().is_ok_and(|label| label == name))?
    };
    let supported = take_config(&device, false)?;
    let config = supported.config();
    let failed = Arc::new(AtomicBool::new(false));
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build_output::<f32>(&device, &config, queue, failed.clone(), bridge_output),
        SampleFormat::I16 => build_output::<i16>(&device, &config, queue, failed.clone(), bridge_output),
        SampleFormat::U16 => build_output::<u16>(&device, &config, queue, failed.clone(), bridge_output),
        SampleFormat::I32 => build_output::<i32>(&device, &config, queue, failed.clone(), bridge_output),
        _ => return None,
    }.ok()?;
    stream.play().ok()?;
    info!("Saída ativa em '{name}' ({} Hz, {} ch)", config.sample_rate.0, config.channels);
    Some(OpenStream { _stream: stream, failed })
}

fn build_output<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    queue: AudioQueue,
    failed: Arc<AtomicBool>,
    bridge_output: Arc<AtomicBool>,
) -> Result<Stream, cpal::BuildStreamError>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = usize::from(config.channels);
    let nominal_ratio = f64::from(SAMPLE_RATE_HZ) / f64::from(config.sample_rate.0);
    let mut converter = Resampler::new(2);
    let mut clock = QueueClock::default();
    let mut remote = false;
    let mut raw = Vec::new();
    let mut converted = Vec::new();
    let report = failed.clone();
    device.build_output_stream(config, move |data: &mut [T], _| {
        let frames = data.len() / channels;
        raw.clear();
        converted.clear();
        let bridge = bridge_output.load(Ordering::Acquire);
        if remote != bridge {
            converter = Resampler::new(2);
            clock = QueueClock::default();
            remote = bridge;
        }
        let mut ratio = nominal_ratio;
        let passthrough = bridge && nominal_ratio == 1.0;
        if !failed.load(Ordering::Acquire)
            && let Ok(mut q) = queue.lock() {
                if !bridge {
                    // O receptor Cue já controla seu próprio relógio pela ocupação desta fila.
                    ratio *= clock.ratio(q.len() / 2, (frames as f64 * nominal_ratio) as usize + 240);
                }
                let needed_frames = if passthrough { frames } else {
                    ((frames as f64 * ratio).ceil() + 4.0 - converter.level()).max(0.0) as usize
                };
                let take = (needed_frames * 2).min(q.len());
                raw.extend(q.drain(..take));
            }
        let pcm = if passthrough {
            &raw
        } else {
            converter.push(&raw);
            converter.process(ratio, frames, &mut converted);
            &converted
        };
        for (i, frame) in data.chunks_exact_mut(channels).enumerate() {
            let left = pcm.get(2 * i).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
            let right = pcm.get(2 * i + 1).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
            frame.fill(T::EQUILIBRIUM);
            if channels == 1 {
                frame[0] = T::from_sample((left + right) * 0.5);
            } else {
                frame[0] = T::from_sample(left);
                frame[1] = T::from_sample(right);
            }
        }
    }, mark_failed(report, "saída"), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_converts_44100_without_crossing_channels() {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let mut capture = CaptureBuffer::new(2, 44_100, queue.clone());
        let mut output = Vec::new();
        for _ in 0..100 {
            capture.push(&[0.25, -0.25].repeat(441));
            output.extend(queue.lock().unwrap().drain(..));
        }
        assert!((47_990..=48_001).contains(&(output.len() / 2)));
        for (&sample, expected) in output.iter().skip(8).zip([0.25, -0.25].into_iter().cycle()) {
            assert!((sample - expected).abs() < 1e-6);
        }
    }
}
