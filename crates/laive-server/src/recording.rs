use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc::{self, SyncSender, TrySendError}};
use std::thread::JoinHandle;

use hound::{SampleFormat, WavSpec, WavWriter};
use laive_core::model::SAMPLE_RATE_HZ;

pub struct Recording {
    path: PathBuf,
    frames: SyncSender<Vec<f32>>,
    worker: JoinHandle<Result<(), String>>,
    error: Arc<Mutex<Option<String>>>,
}

impl Recording {
    pub fn start() -> Result<Self, String> {
        Self::start_in(&crate::store::data_dir().join("recordings"))
    }

    fn start_in(directory: &Path) -> Result<Self, String> {
        fs::create_dir_all(directory).map_err(|e| format!("Não foi possível criar a pasta de gravações: {e}"))?;
        let path = directory.join(format!("laive-live-{}.wav", uuid::Uuid::new_v4()));
        let file = File::options().write(true).create_new(true).open(&path)
            .map_err(|e| format!("Não foi possível abrir a gravação: {e}"))?;
        let writer = WavWriter::new(BufWriter::new(file), WavSpec {
            channels: 2,
            sample_rate: SAMPLE_RATE_HZ,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        }).map_err(|e| format!("Não foi possível iniciar o WAV: {e}"))?;

        let (frames, rx) = mpsc::sync_channel::<Vec<f32>>(64);
        let error = Arc::new(Mutex::new(None));
        let worker_error = error.clone();
        let worker = std::thread::Builder::new().name("laive-wav".into()).spawn(move || {
            let mut writer = writer;
            let result = (|| {
                for block in rx {
                    for s in block {
                        writer.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
                            .map_err(|e| format!("Falha ao gravar WAV: {e}"))?;
                    }
                }
                writer.finalize().map_err(|e| format!("Falha ao finalizar WAV: {e}"))
            })();
            if let Err(message) = &result
                && let Ok(mut slot) = worker_error.lock() {
                    *slot = Some(message.clone());
                }
            result
        }).map_err(|e| format!("Não foi possível iniciar a gravação: {e}"))?;
        Ok(Self { path, frames, worker, error })
    }

    pub fn path(&self) -> String {
        self.path.display().to_string()
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|slot| slot.clone())
    }

    pub fn push(&self, frames: Vec<f32>) {
        if self.error().is_some() {
            return;
        }
        let message = match self.frames.try_send(frames) {
            Ok(()) => return,
            Err(TrySendError::Full(_)) => "A gravação não acompanhou o áudio. Verifique o armazenamento.",
            Err(TrySendError::Disconnected(_)) => "A gravação foi interrompida por um erro de escrita.",
        };
        if let Ok(mut slot) = self.error.lock() {
            slot.get_or_insert_with(|| message.to_string());
        }
    }

    pub fn finish(self) -> Result<(), String> {
        let pending = self.error();
        drop(self.frames);
        self.worker.join().map_err(|_| "Falha interna ao finalizar WAV.".to_string())??;
        pending.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_recording_contains_only_master_samples() {
        use laive_core::model::BridgeContent;

        let dir = std::env::temp_dir().join(format!("laive-wav-bridge-test-{}", uuid::Uuid::new_v4()));
        let recording = Recording::start_in(&dir).unwrap();
        let path = recording.path();
        let recorder = Arc::new(Mutex::new(Some(recording)));
        let hub = crate::web_monitor::WebMonitorHub::new();
        let cue = crate::bridge_audio_tap(hub.clone(), recorder.clone(), BridgeContent::Cue);
        let master = crate::bridge_audio_tap(hub, recorder.clone(), BridgeContent::Master);

        cue(&[1.0, -1.0]);
        master(&[0.5, -0.5]);
        recorder.lock().unwrap().take().unwrap().finish().unwrap();

        let mut wav = hound::WavReader::open(&path).unwrap();
        let samples = wav.samples::<i16>().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(samples, [16_383, -16_383]);
        drop(wav);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn finalizes_distinct_stereo_wavs_at_the_engine_rate() {
        let dir = std::env::temp_dir().join(format!("laive-wav-test-{}", uuid::Uuid::new_v4()));
        let first = Recording::start_in(&dir).unwrap();
        let second = Recording::start_in(&dir).unwrap();
        assert_ne!(first.path(), second.path());
        first.push(vec![0.5, -0.5, 1.0, -1.0]);
        let path = first.path();
        first.finish().unwrap();
        second.finish().unwrap();

        let mut wav = hound::WavReader::open(path).unwrap();
        assert_eq!(wav.spec().channels, 2);
        assert_eq!(wav.spec().sample_rate, SAMPLE_RATE_HZ);
        let samples = wav.samples::<i16>().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(samples, [16_383, -16_383, 32_767, -32_767]);
        drop(wav);
        for path in fs::read_dir(&dir).unwrap() {
            fs::remove_file(path.unwrap().path()).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}
