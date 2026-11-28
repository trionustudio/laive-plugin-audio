use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use tracing::{info, warn};

pub const SIM_INPUT_NAME: &str = "Simulação de Culto (Teste)";
pub const DEFAULT_OUTPUT_NAME: &str = "Padrão do Sistema (OBS / Monitor)";

pub fn list_input_devices() -> Vec<String> {
    let mut list = vec![SIM_INPUT_NAME.to_string()];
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

pub struct AudioDeviceHandle {
    cmd_tx: std::sync::mpsc::Sender<AudioDeviceCmd>,
    pub sample_rate: u32,
}

enum AudioDeviceCmd {
    Switch {
        input_device: String,
        output_device: String,
    },
}

impl AudioDeviceHandle {
    pub fn spawn(
        initial_output: String,
        input_queue: Arc<Mutex<VecDeque<f32>>>,
        output_queue: Arc<Mutex<VecDeque<f32>>>,
        input_channels_out: Arc<std::sync::atomic::AtomicUsize>,
    ) -> Self {
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<AudioDeviceCmd>();
        let (sr_tx, sr_rx) = std::sync::mpsc::channel::<u32>();

        std::thread::spawn(move || {
            let mut _out_stream = start_output_stream(&initial_output, output_queue.clone());
            let initial_sr = _out_stream.as_ref().map(|s| s.sample_rate).unwrap_or(48_000);
            let _ = sr_tx.send(initial_sr);

            let mut _in_stream: Option<InputCapture> = None;

            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    AudioDeviceCmd::Switch {
                        input_device,
                        output_device,
                    } => {
                        _in_stream = None;
                        input_channels_out.store(0, std::sync::atomic::Ordering::Release);
                        if let Ok(mut q) = input_queue.lock() {
                            q.clear();
                        }
                        if let Some(cap) = start_input_stream(&input_device, input_queue.clone()) {
                            input_channels_out
                                .store(cap.channels, std::sync::atomic::Ordering::Release);
                            _in_stream = Some(cap);
                        }

                        _out_stream = None;
                        if let Ok(mut q) = output_queue.lock() {
                            q.clear();
                        }
                        _out_stream = start_output_stream(&output_device, output_queue.clone());
                    }
                }
            }
        });

        let sample_rate = sr_rx.recv().unwrap_or(48_000);
        Self {
            cmd_tx,
            sample_rate,
        }
    }

    pub fn switch_devices(&self, input_device: String, output_device: String) {
        let _ = self.cmd_tx.send(AudioDeviceCmd::Switch {
            input_device,
            output_device,
        });
    }
}

pub struct OutputPlayback {
    _stream: Stream,
    pub sample_rate: u32,
}

pub fn start_output_stream(
    device_name: &str,
    queue: Arc<Mutex<VecDeque<f32>>>,
) -> Option<OutputPlayback> {
    let host = cpal::default_host();
    let device = if device_name == DEFAULT_OUTPUT_NAME {
        host.default_output_device()?
    } else {
        host.output_devices()
            .ok()?
            .find(|d| d.name().map(|n| n == device_name).unwrap_or(false))
            .or_else(|| host.default_output_device())?
    };

    let supported = device.default_output_config().ok()?;
    let sample_rate = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let config: StreamConfig = supported.clone().into();
    let dev_label = device.name().unwrap_or_else(|_| "Desconhecido".to_string());

    let err_fn = |err| warn!("Erro no stream de saída de áudio: {err}");

    let stream = match supported.sample_format() {
        SampleFormat::F32 => device
            .build_output_stream(
                &config,
                move |data: &mut [f32], _| {
                    fill_output_f32(data, channels, &queue);
                },
                err_fn,
                None,
            )
            .ok()?,
        SampleFormat::I16 => device
            .build_output_stream(
                &config,
                move |data: &mut [i16], _| {
                    let mut tmp = vec![0.0_f32; data.len()];
                    fill_output_f32(&mut tmp, channels, &queue);
                    for (dst, src) in data.iter_mut().zip(tmp.iter()) {
                        *dst = (src.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                    }
                },
                err_fn,
                None,
            )
            .ok()?,
        _ => return None,
    };

    if stream.play().is_err() {
        return None;
    }

    info!("Saída Master ST ativa em '{}' ({} Hz, {} ch)", dev_label, sample_rate, channels);
    Some(OutputPlayback {
        _stream: stream,
        sample_rate,
    })
}

fn fill_output_f32(data: &mut [f32], out_channels: usize, queue: &Arc<Mutex<VecDeque<f32>>>) {
    let Ok(mut q) = queue.lock() else {
        data.fill(0.0);
        return;
    };
    let frames = data.len() / out_channels.max(1);
    for f in 0..frames {
        let l = q.pop_front().unwrap_or(0.0);
        let r = q.pop_front().unwrap_or(l);
        let base = f * out_channels;
        if out_channels >= 2 {
            data[base] = l;
            data[base + 1] = r;
            for c in 2..out_channels {
                data[base + c] = 0.0;
            }
        } else if out_channels == 1 {
            data[base] = (l + r) * 0.5;
        }
    }
}

pub struct InputCapture {
    _stream: Stream,
    pub channels: usize,
}

pub fn start_input_stream(
    device_name: &str,
    queue: Arc<Mutex<VecDeque<f32>>>,
) -> Option<InputCapture> {
    if device_name == SIM_INPUT_NAME {
        return None;
    }
    let host = cpal::default_host();
    let device = host
        .input_devices()
        .ok()?
        .find(|d| d.name().map(|n| n == device_name).unwrap_or(false))?;

    let supported = device.default_input_config().ok()?;
    let channels = supported.channels() as usize;
    let config: StreamConfig = supported.clone().into();
    let dev_label = device.name().unwrap_or_else(|_| "Entrada".to_string());
    let err_fn = |err| warn!("Erro no stream de entrada de áudio: {err}");

    let stream = match supported.sample_format() {
        SampleFormat::F32 => device
            .build_input_stream(
                &config,
                move |data: &[f32], _| {
                    if let Ok(mut q) = queue.lock() {
                        if q.len() > 32_768 {
                            q.clear();
                        }
                        q.extend(data.iter().copied());
                    }
                },
                err_fn,
                None,
            )
            .ok()?,
        SampleFormat::I16 => device
            .build_input_stream(
                &config,
                move |data: &[i16], _| {
                    if let Ok(mut q) = queue.lock() {
                        if q.len() > 32_768 {
                            q.clear();
                        }
                        q.extend(data.iter().map(|&s| s as f32 / i16::MAX as f32));
                    }
                },
                err_fn,
                None,
            )
            .ok()?,
        _ => return None,
    };

    if stream.play().is_err() {
        return None;
    }

    info!("Entrada de áudio ativa em '{}' ({} ch)", dev_label, channels);
    Some(InputCapture {
        _stream: stream,
        channels,
    })
}
