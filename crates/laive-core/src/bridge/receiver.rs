use super::{flow_channels, flow_count, BridgeBody, BridgePacket, FlowAssembler, JitterBuffer, SeqWindow, JitterStats, Resampler};

/// O driver ASIO trabalha sempre a 48 kHz; fontes em outra taxa são reamostradas.
pub const OUTPUT_SAMPLE_RATE: u32 = 48_000;

/// Sem pacotes por este tempo = a fonte parou.
const LIVE_TIMEOUT_US: u64 = 1_000_000;
/// Rampa de entrada/saída de silêncio (128 frames ≈ 2,7 ms): sem clique ao parar ou retomar.
const GATE_STEP: f32 = 1.0 / 128.0;

/// Quais streams o destino aceita.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StreamFilter {
    /// O primeiro que chegar (fonte configurada à mão, sem lista).
    #[default]
    Any,
    /// Só este (inscrição por nome já resolvida).
    Only(u32),
    /// Nenhum: inscrito por nome, mas o publicador ainda não apareceu.
    Nothing,
}

/// Estado do consumidor (driver ASIO lendo a memória compartilhada).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConsumerState {
    /// Frames já escritos que o consumidor ainda não leu.
    pub queued_frames: usize,
    /// Frames que ele lê por vez (tamanho do buffer ASIO).
    pub block_frames: usize,
}

pub trait AudioSink {
    /// Canais que o consumidor espera (o driver ASIO atual é estéreo).
    fn channels(&self) -> usize {
        2
    }
    /// Entrega frames intercalados (C1 C2 … C1 C2 …) a 48 kHz.
    fn write(&mut self, interleaved: &[f32]);
    /// `None` = nenhum consumidor ativo (OBS/vMix fechado): o motor gera no ritmo do relógio local.
    fn consumer(&mut self, now_us: u64) -> Option<ConsumerState>;
}

/// Controle PI do nível do buffer: ajusta a razão de reamostragem para o nível ficar no alvo,
/// o que anula a deriva entre o relógio da fonte e o do consumidor.
#[derive(Default)]
struct DriftController {
    filtered: f64,
    integral: f64,
    ready: bool,
}

impl DriftController {
    /// Constante de tempo do filtro de nível: esconde o serrilhado dos pacotes e o jitter rápido.
    const TAU: f64 = 1.0;
    const KP: f64 = 0.25;
    const KI: f64 = 0.02;
    /// Relógios de áudio reais diferem em centenas de ppm; 0,5 % deixa folga larga.
    const MAX_INTEGRAL: f64 = 0.005;
    const MAX_DEVIATION: f64 = 0.01;

    /// Recomeça o filtro de nível, mantendo a deriva já aprendida.
    fn resync(&mut self) {
        self.ready = false;
    }

    /// Devolve o desvio relativo `u` da razão de consumo (0,001 = consome 0,1 % mais rápido).
    fn update(&mut self, level: f64, setpoint: f64, dt: f64, in_sr: f64) -> f64 {
        if !self.ready {
            self.filtered = level;
            self.ready = true;
        }
        self.filtered += (level - self.filtered) * (dt / (Self::TAU + dt));
        let err = (self.filtered - setpoint) / in_sr;
        self.integral = (self.integral + Self::KI * err * dt).clamp(-Self::MAX_INTEGRAL, Self::MAX_INTEGRAL);
        (Self::KP * err + self.integral).clamp(-Self::MAX_DEVIATION, Self::MAX_DEVIATION)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ReceiverStats {
    pub jitter: JitterStats,
    /// Chegando pacotes agora.
    pub streaming: bool,
    /// Áudio retido na rede + reamostrador.
    pub buffer_ms: f32,
    /// Retenção total até o consumidor (rede + memória compartilhada).
    pub latency_ms: f32,
    /// Diferença entre o relógio da fonte e o do consumidor.
    pub drift_ppm: f32,
}

/// Motor do destino: recebe pacotes, aplica jitter buffer, compensa a deriva e entrega ao consumidor.
/// Não tem relógio próprio: `now_us` vem do chamador (testável com tempo virtual).
pub struct DestinationEngine<S: AudioSink> {
    sink: S,
    channels: usize,
    assembler: FlowAssembler,
    /// Uma janela por fluxo: descarta a cópia que chega pela segunda rede.
    seen: Vec<SeqWindow>,
    filter: StreamFilter,
    jb: JitterBuffer,
    rs: Resampler,
    ctrl: DriftController,
    in_sr: u32,
    stream_id: Option<u32>,
    last_packet_us: Option<u64>,
    last_step_us: u64,
    last_ctrl_us: u64,
    out_acc: f64,
    sink_queued: usize,
    /// Desvio atual da razão de consumo, calculado pelo controle de deriva.
    deviation: f64,
    gain: f32,
    last_frame: Vec<f32>,
    out: Vec<f32>,
    peaks: Vec<f32>,
}

impl<S: AudioSink> DestinationEngine<S> {
    pub fn new(sink: S) -> Self {
        let channels = sink.channels().max(1);
        Self {
            sink,
            channels,
            assembler: FlowAssembler::new(channels),
            seen: (0..flow_count(channels)).map(|_| SeqWindow::default()).collect(),
            filter: StreamFilter::Any,
            jb: JitterBuffer::new(OUTPUT_SAMPLE_RATE, channels),
            rs: Resampler::new(channels),
            ctrl: DriftController::default(),
            in_sr: OUTPUT_SAMPLE_RATE,
            stream_id: None,
            last_packet_us: None,
            last_step_us: 0,
            last_ctrl_us: 0,
            out_acc: 0.0,
            sink_queued: 0,
            deviation: 0.0,
            gain: 0.0,
            last_frame: vec![0.0; channels],
            out: Vec::new(),
            peaks: vec![0.0; channels],
        }
    }

    pub fn into_sink(self) -> S {
        self.sink
    }

    pub fn stream_id(&self) -> Option<u32> {
        self.stream_id
    }

    /// Muda quais streams entram. Se o stream atual deixou de ser aceito, o buffer é descartado.
    pub fn set_filter(&mut self, filter: StreamFilter) {
        if filter == self.filter {
            return;
        }
        self.filter = filter;
        let current_ok = match (filter, self.stream_id) {
            (StreamFilter::Any, _) => true,
            (StreamFilter::Only(want), Some(cur)) => want == cur,
            _ => false,
        };
        if !current_ok {
            self.stream_id = None;
            self.last_packet_us = None;
        }
    }

    fn is_live(&self, now_us: u64) -> bool {
        self.last_packet_us.is_some_and(|t| now_us.saturating_sub(t) < LIVE_TIMEOUT_US)
    }

    fn start_stream(&mut self, stream_id: u32, sample_rate: u32) {
        self.jb = JitterBuffer::new(sample_rate, self.channels);
        self.rs = Resampler::new(self.channels);
        self.assembler = FlowAssembler::new(self.channels);
        self.seen = (0..flow_count(self.channels)).map(|_| SeqWindow::default()).collect();
        self.ctrl = DriftController::default();
        self.deviation = 0.0;
        self.in_sr = sample_rate;
        self.stream_id = Some(stream_id);
    }

    /// `false` = pacote ignorado: não é áudio, tem fluxo ou número de canais que não bate com o
    /// consumidor, taxa inválida, ou é de outra fonte
    /// enquanto a atual ainda transmite.
    pub fn on_packet(&mut self, packet: BridgePacket, now_us: u64) -> bool {
        let BridgePacket { stream_id, flow, channels, seq, sample_rate, timestamp_us, body: BridgeBody::Audio(samples), .. } =
            packet
        else {
            return false;
        };
        let flow = usize::from(flow);
        if flow >= flow_count(self.channels)
            || usize::from(channels) != flow_channels(self.channels, flow)
            || !(8_000..=192_000).contains(&sample_rate)
        {
            return false;
        }
        match self.filter {
            StreamFilter::Any => {}
            StreamFilter::Only(want) if want == stream_id => {}
            _ => return false,
        }
        if self.stream_id != Some(stream_id) || self.in_sr != sample_rate {
            if self.stream_id.is_some() && self.is_live(now_us) {
                return false;
            }
            self.start_stream(stream_id, sample_rate);
        }
        self.last_packet_us = Some(now_us);
        if !self.seen[flow].first_time(seq) {
            return true; // cópia da outra rede: o pacote é válido, só não conta de novo
        }
        // Stream com vários fluxos: só entra no jitter buffer quando todos os fluxos do bloco chegaram.
        if let Some((ts, block)) = self.assembler.push(seq, flow, samples, timestamp_us) {
            self.jb.push(seq, block, now_us, ts);
        }
        true
    }

    /// Chamar a cada poucos ms: completa o que o consumidor precisa.
    pub fn step(&mut self, now_us: u64) {
        let dt = now_us.saturating_sub(self.last_step_us) as f64 / 1e6;
        self.last_step_us = now_us;
        let out_sr = f64::from(OUTPUT_SAMPLE_RATE);

        let need = match self.sink.consumer(now_us) {
            Some(c) => {
                // Mantém a memória compartilhada cheia até um bloco do driver mais uma folga:
                // o ritmo de saída passa a ser o do relógio do próprio driver.
                self.out_acc = 0.0;
                self.sink_queued = c.queued_frames;
                let target = c.block_frames + (c.block_frames / 4).clamp(256, 512);
                target.saturating_sub(c.queued_frames)
            }
            None => {
                self.sink_queued = 0;
                self.out_acc = (self.out_acc + dt * out_sr).min(4096.0);
                let n = self.out_acc as usize;
                self.out_acc -= n as f64;
                n
            }
        };
        if need == 0 {
            return;
        }

        let in_sr = f64::from(self.in_sr);
        let ratio = in_sr / out_sr * (1.0 + self.deviation);

        // Só puxa do jitter buffer o que vai usar agora: a reserva fica lá, onde pacotes
        // atrasados ainda podem ser reordenados.
        let want = (need as f64 * ratio).ceil() as usize + 4;
        while (self.rs.level() as usize) < want {
            match self.jb.pop_block() {
                Some(block) => self.rs.push(&block),
                None => break,
            }
        }

        self.out.clear();
        let got = self.rs.process(ratio, need, &mut self.out);
        self.apply_gate(got, need);
        self.sink.write(&self.out);

        // O nível é medido depois da retirada: é o mínimo da reserva, o que de fato protege
        // contra falta de áudio. (Antes da retirada o nível parece folgado e engana o controle.)
        if self.jb.is_primed() {
            let level = self.jb.level_frames() as f64 + self.rs.level();
            let ctrl_dt = now_us.saturating_sub(self.last_ctrl_us) as f64 / 1e6;
            self.deviation = self.ctrl.update(level, self.jb.target_frames() as f64, ctrl_dt.min(0.1), in_sr);
        } else {
            self.ctrl.resync();
        }
        self.last_ctrl_us = now_us;
    }

    /// Frames reais com rampa de entrada; frames que faltaram mantêm o último valor em rampa de saída.
    fn apply_gate(&mut self, got: usize, need: usize) {
        let ch = self.channels;
        for f in 0..got {
            self.gain = (self.gain + GATE_STEP).min(1.0);
            for c in 0..ch {
                let v = self.out[f * ch + c];
                self.last_frame[c] = v;
                self.out[f * ch + c] = v * self.gain;
            }
        }
        for _ in got..need {
            self.gain = (self.gain - GATE_STEP).max(0.0);
            for c in 0..ch {
                self.out.push(self.last_frame[c] * self.gain);
            }
        }
        for frame in self.out.chunks_exact(ch) {
            for (peak, v) in self.peaks.iter_mut().zip(frame) {
                *peak = peak.max(v.abs());
            }
        }
    }

    /// Pico (linear) de cada canal desde a última leitura.
    pub fn take_peaks(&mut self) -> Vec<f32> {
        std::mem::replace(&mut self.peaks, vec![0.0; self.channels])
    }

    pub fn stats(&self, now_us: u64) -> ReceiverStats {
        let buffered = (self.jb.buffered_frames() as f64 + self.rs.level()) / f64::from(self.in_sr);
        let queued = self.sink_queued as f64 / f64::from(OUTPUT_SAMPLE_RATE);
        ReceiverStats {
            jitter: self.jb.stats(),
            streaming: self.is_live(now_us),
            buffer_ms: (buffered * 1000.0) as f32,
            latency_ms: ((buffered + queued) * 1000.0) as f32,
            drift_ppm: (self.ctrl.integral * 1e6) as f32,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::bridge::SampleFormat;

    /// Alimenta o motor com um pacote estéreo `f32`.
    fn feed(
        engine: &mut DestinationEngine<SimDriver>,
        stream_id: u32,
        seq: u32,
        sample_rate: u32,
        timestamp_us: u64,
        samples: Vec<f32>,
        now_us: u64,
    ) -> bool {
        let packet = BridgePacket::audio(stream_id, 0, 2, SampleFormat::F32, seq, sample_rate, timestamp_us, samples);
        engine.on_packet(packet, now_us)
    }

    /// Driver ASIO simulado: lê `block` frames por vez no seu próprio relógio (com deriva).
    struct SimDriver {
        channels: usize,
        pending: VecDeque<f32>,
        block: usize,
        period_us: f64,
        next_read_us: f64,
        last_read_us: Option<u64>,
        played_left: Vec<f32>,
        /// Tudo o que o driver tocou, canal por canal.
        played: Vec<Vec<f32>>,
        /// Instantes em que o driver quis ler e não havia bloco inteiro.
        starves: Vec<u64>,
        max_queued: usize,
    }

    impl SimDriver {
        fn new(block: usize, clock_ppm: f64) -> Self {
            Self::with_channels(2, block, clock_ppm)
        }

        fn with_channels(channels: usize, block: usize, clock_ppm: f64) -> Self {
            Self {
                channels,
                played: vec![Vec::new(); channels],
                pending: VecDeque::new(),
                block,
                period_us: block as f64 / (48_000.0 * (1.0 + clock_ppm * 1e-6)) * 1e6,
                next_read_us: 0.0,
                last_read_us: None,
                played_left: Vec::new(),
                starves: Vec::new(),
                max_queued: 0,
            }
        }

        fn advance(&mut self, now_us: u64) {
            while self.next_read_us <= now_us as f64 {
                if self.pending.len() / self.channels >= self.block {
                    for _ in 0..self.block {
                        for c in 0..self.channels {
                            let v = self.pending.pop_front().unwrap();
                            self.played[c].push(v);
                            if c == 0 {
                                self.played_left.push(v);
                            }
                        }
                    }
                    self.last_read_us = Some(self.next_read_us as u64);
                } else {
                    self.starves.push(self.next_read_us as u64);
                }
                self.next_read_us += self.period_us;
            }
        }
    }

    impl AudioSink for SimDriver {
        fn channels(&self) -> usize {
            self.channels
        }

        fn write(&mut self, interleaved: &[f32]) {
            self.pending.extend(interleaved);
            self.max_queued = self.max_queued.max(self.pending.len() / self.channels);
        }

        fn consumer(&mut self, now_us: u64) -> Option<ConsumerState> {
            self.advance(now_us);
            self.last_read_us
                .is_some_and(|t| now_us - t < 500_000)
                .then_some(ConsumerState { queued_frames: self.pending.len() / self.channels, block_frames: self.block })
        }
    }

    struct Scenario {
        sender_ppm: f64,
        consumer_ppm: f64,
        jitter_us: u64,
        /// Descarta 1 a cada N pacotes.
        loss_every: Option<u32>,
        seconds: u32,
        block: usize,
    }

    struct Outcome {
        stats: ReceiverStats,
        driver: SimDriver,
        /// Instantes em que o jitter buffer esvaziou.
        underruns_at: Vec<u64>,
    }

    fn run(s: &Scenario) -> Outcome {
        let mut rng = 0x2545_F491_4F6C_DD1Du64;
        let mut next_rand = move || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };

        // (chegada µs, seq, timestamp µs, amostras)
        let total_packets = u64::from(s.seconds) * 48_000 / 120;
        let mut events = Vec::new();
        for k in 0..total_packets {
            if s.loss_every.is_some_and(|n| k % u64::from(n) == u64::from(n) / 2) {
                continue;
            }
            let ts = k * 2_500;
            let sent_real = ts as f64 / (1.0 + s.sender_ppm * 1e-6);
            let jitter = if s.jitter_us > 0 { next_rand() % s.jitter_us } else { 0 };
            let samples = (0..120u64)
                .flat_map(|f| {
                    let n = k * 120 + f;
                    let v = (2.0 * std::f64::consts::PI * 440.0 * n as f64 / 48_000.0).sin() as f32 * 0.5;
                    [v, v]
                })
                .collect::<Vec<f32>>();
            events.push(((sent_real + 2_000.0) as u64 + jitter, k as u32, ts, samples));
        }
        events.sort_by_key(|e| e.0);

        let mut engine = DestinationEngine::new(SimDriver::new(s.block, s.consumer_ppm));
        let mut next_event = 0;
        let end = u64::from(s.seconds) * 1_000_000;
        let mut now = 0;
        let mut underruns_at = Vec::new();
        while now < end {
            while next_event < events.len() && events[next_event].0 <= now {
                let (_, seq, ts, samples) = events[next_event].clone();
                feed(&mut engine, 1, seq, 48_000, ts, samples, now);
                next_event += 1;
            }
            engine.step(now);
            if engine.stats(now).jitter.underruns as usize > underruns_at.len() {
                underruns_at.push(now);
            }
            now += 500;
        }
        let stats = engine.stats(now);
        Outcome { stats, driver: engine.into_sink(), underruns_at }
    }

    fn assert_clean_playback(o: &Outcome, from_s: u64) {
        assert!(
            o.driver.starves.iter().all(|&t| t < from_s * 1_000_000),
            "driver ficou sem áudio depois da partida: {:?}",
            o.driver.starves.iter().filter(|&&t| t >= from_s * 1_000_000).take(5).collect::<Vec<_>>()
        );
        let tail = &o.driver.played_left[(from_s * 48_000) as usize..];
        let max_step = tail.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        // Seno de 440 Hz a 0,5 de amplitude: passo natural ≈ 0,029.
        assert!(max_step < 0.04, "clique no áudio: degrau {max_step}");
        assert!(tail.iter().any(|v| v.abs() > 0.4), "sem sinal");
    }

    #[test]
    fn absorbs_clock_drift_in_both_directions() {
        for (sender_ppm, consumer_ppm) in [(100.0, 0.0), (-120.0, 30.0), (0.0, -80.0)] {
            let o = run(&Scenario { sender_ppm, consumer_ppm, jitter_us: 3_000, loss_every: None, seconds: 150, block: 256 });
            assert_clean_playback(&o, 8);
            assert!(o.underruns_at.is_empty(), "buffer esvaziou em {:?} µs", o.underruns_at);
            assert_eq!(o.stats.jitter.lost, 0, "reordenação não pode virar perda");
            let expected = sender_ppm - consumer_ppm;
            assert!(
                (f64::from(o.stats.drift_ppm) - expected).abs() < 35.0,
                "deriva estimada {} ppm, esperada {expected}",
                o.stats.drift_ppm
            );
            assert!(o.driver.max_queued < 2048, "memória compartilhada chegou a {} frames", o.driver.max_queued);
        }
    }

    #[test]
    fn survives_packet_loss() {
        let o = run(&Scenario { sender_ppm: 50.0, consumer_ppm: 0.0, jitter_us: 2_000, loss_every: Some(100), seconds: 60, block: 128 });
        assert!(o.driver.starves.iter().all(|&t| t < 8_000_000), "o áudio não pode parar por perda");
        assert!(o.underruns_at.is_empty(), "buffer esvaziou em {:?} µs", o.underruns_at);
        let lost = o.stats.jitter.lost as f64;
        let total = 60.0 * 48_000.0 / 120.0;
        assert!((lost / total - 0.01).abs() < 0.003, "perda medida {}", lost / total);
        assert!(o.driver.played_left.iter().all(|v| v.is_finite() && v.abs() <= 0.5001));
    }

    #[test]
    fn works_with_large_asio_buffers() {
        let o = run(&Scenario { sender_ppm: 40.0, consumer_ppm: 0.0, jitter_us: 1_000, loss_every: None, seconds: 40, block: 1024 });
        assert_clean_playback(&o, 8);
        assert!(o.driver.max_queued < 3500);
    }

    #[test]
    fn silences_cleanly_when_source_stops() {
        let mut engine = DestinationEngine::new(SimDriver::new(256, 0.0));
        let mut now = 0u64;
        let mut k = 0u32;
        while now < 4_000_000 {
            // A fonte para em 2 s.
            if now < 2_000_000 && now >= u64::from(k) * 2_500 {
                let samples = vec![0.4; 240];
                feed(&mut engine, 9, k, 48_000, u64::from(k) * 2_500, samples, now);
                k += 1;
            }
            engine.step(now);
            now += 500;
        }
        let stats = engine.stats(now);
        assert!(!stats.streaming);
        let driver = engine.into_sink();
        let tail = &driver.played_left[driver.played_left.len() - 4_800..];
        assert!(tail.iter().all(|v| v.abs() < 1e-3), "deve terminar em silêncio");
        let max_step = driver.played_left.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(max_step < 0.01, "degrau {max_step} ao parar");
    }

    #[test]
    fn second_source_cannot_hijack_a_live_stream_but_can_replace_a_dead_one() {
        let mut engine = DestinationEngine::new(SimDriver::new(256, 0.0));
        assert!(feed(&mut engine, 1, 0, 48_000, 0, vec![0.0; 240], 0));
        assert!(!feed(&mut engine, 2, 0, 48_000, 0, vec![0.0; 240], 500_000));
        assert!(feed(&mut engine, 2, 0, 48_000, 0, vec![0.0; 240], 2_000_000));
        assert_eq!(engine.stream_id(), Some(2));
        assert!(!feed(&mut engine, 2, 1, 5, 0, vec![0.0; 240], 2_000_100), "taxa inválida");
    }

    #[test]
    fn converts_other_sample_rates() {
        let mut engine = DestinationEngine::new(SimDriver::new(256, 0.0));
        // Fonte a 44,1 kHz: 441 frames a cada 10 ms durante 20 s.
        let mut now = 0u64;
        let mut k = 0u32;
        let mut sent = 0u64;
        while now < 20_000_000 {
            if now >= u64::from(k) * 10_000 {
                let samples: Vec<f32> = (0..441u64)
                    .flat_map(|f| {
                        let n = sent + f;
                        let v = (2.0 * std::f64::consts::PI * 440.0 * n as f64 / 44_100.0).sin() as f32 * 0.5;
                        [v, v]
                    })
                    .collect();
                // Pacotes de 441 frames passam do limite do protocolo; o teste fala direto com o motor.
                feed(&mut engine, 3, k, 44_100, u64::from(k) * 10_000, samples, now);
                sent += 441;
                k += 1;
            }
            engine.step(now);
            now += 500;
        }
        let driver = engine.into_sink();
        let seconds = driver.played_left.len() as f64 / 48_000.0;
        assert!((seconds - 20.0).abs() < 0.2);
        let tail = &driver.played_left[10 * 48_000..];
        // 440 Hz continua 440 Hz: ~880 cruzamentos por zero por segundo.
        let crossings = tail.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f64;
        let hz = crossings / (tail.len() as f64 / 48_000.0);
        assert!((hz - 440.0).abs() < 5.0, "frequência {hz} Hz");
    }

    #[test]
    fn eight_channels_stay_separate_and_clean_with_drift() {
        let mut engine = DestinationEngine::new(SimDriver::with_channels(8, 128, -40.0));
        // 8 canais em int24: 50 frames (~1 ms) por pacote. Canal k = DC (k+1)/20 mais um seno de 300 Hz.
        let frames_per_packet = 50u64;
        let packet_us = 1_000.0 * frames_per_packet as f64 / 48.0;
        let mut now = 0u64;
        let mut seq = 0u32;
        let mut n = 0u64;
        let mut next_send = 0.0f64;
        while now < 60_000_000 {
            // Relógio da fonte ~60 ppm adiantado em relação ao nominal.
            while next_send <= now as f64 {
                let samples: Vec<f32> = (0..frames_per_packet)
                    .flat_map(|f| {
                        let t = (n + f) as f64 / 48_000.0;
                        let wave = (2.0 * std::f64::consts::PI * 300.0 * t).sin() as f32 * 0.05;
                        (0..8).map(move |k| (k + 1) as f32 / 20.0 + wave)
                    })
                    .collect();
                n += frames_per_packet;
                let packet =
                    BridgePacket::audio(5, 0, 8, SampleFormat::I24, seq, 48_000, u64::from(seq) * packet_us as u64, samples);
                assert!(engine.on_packet(packet, now));
                seq += 1;
                next_send += packet_us / (1.0 + 60e-6);
            }
            engine.step(now);
            now += 500;
        }
        let stats = engine.stats(now);
        let driver = engine.into_sink();
        assert!(driver.starves.iter().all(|&t| t < 8_000_000), "driver ficou sem áudio");
        assert_eq!(stats.jitter.underruns, 0);
        for (k, ch) in driver.played.iter().enumerate() {
            let tail = &ch[10 * 48_000..];
            let expected = (k + 1) as f32 / 20.0;
            let (min, max) = tail.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
            let mid = (min + max) / 2.0;
            assert!((mid - expected).abs() < 0.01, "canal {k} fora do lugar: {min}..{max}");
            assert!(max - min < 0.12 && max - min > 0.08, "canal {k} com vazamento: {min}..{max}");
        }
    }

    #[test]
    fn filter_locks_the_engine_to_the_subscribed_stream() {
        let mut engine = DestinationEngine::new(SimDriver::new(256, 0.0));
        assert!(feed(&mut engine, 1, 0, 48_000, 0, vec![0.0; 240], 0));
        engine.set_filter(StreamFilter::Only(2));
        assert_eq!(engine.stream_id(), None, "o stream antigo sai quando a inscrição muda");
        assert!(!feed(&mut engine, 1, 1, 48_000, 0, vec![0.0; 240], 100));
        assert!(feed(&mut engine, 2, 0, 48_000, 0, vec![0.0; 240], 200));
        engine.set_filter(StreamFilter::Nothing);
        assert!(!feed(&mut engine, 2, 1, 48_000, 0, vec![0.0; 240], 300));
        engine.set_filter(StreamFilter::Any);
        assert!(feed(&mut engine, 3, 0, 48_000, 0, vec![0.0; 240], 400));
    }

    #[test]
    fn rejects_packets_that_do_not_match_the_consumer() {
        let mut engine = DestinationEngine::new(SimDriver::new(256, 0.0));
        let six = BridgePacket::audio(1, 0, 6, SampleFormat::F32, 0, 48_000, 0, vec![0.0; 120]);
        assert!(!engine.on_packet(six, 0), "consumidor estéreo não aceita 6 canais");
        let second_flow = BridgePacket::audio(1, 1, 2, SampleFormat::F32, 0, 48_000, 0, vec![0.0; 240]);
        assert!(!engine.on_packet(second_flow, 0), "fluxo que não existe num stream estéreo");
        assert!(!engine.on_packet(BridgePacket::control(1, 0, BridgeBody::Report(Default::default())), 0));
    }

    #[test]
    fn thirty_two_channels_in_four_flows_arrive_aligned_and_separate() {
        let mut engine = DestinationEngine::new(SimDriver::with_channels(32, 256, 30.0));
        let fpp = 50usize; // 8 canais em int24
        let packet_us = 1_000.0 * fpp as f64 / 48.0;
        let (mut now, mut seq, mut n, mut next_send) = (0u64, 0u32, 0u64, 0.0f64);
        while now < 40_000_000 {
            while next_send <= now as f64 {
                let frames: Vec<Vec<f32>> = (0..fpp)
                    .map(|f| {
                        let wave = (2.0 * std::f64::consts::PI * 300.0 * (n + f as u64) as f64 / 48_000.0).sin() as f32 * 0.04;
                        (0..32).map(|c| (c + 1) as f32 / 80.0 + wave).collect()
                    })
                    .collect();
                n += fpp as u64;
                // Os fluxos de um mesmo bloco chegam embaralhados.
                for k in [2usize, 0, 3, 1] {
                    let samples: Vec<f32> = frames.iter().flat_map(|fr| fr[k * 8..k * 8 + 8].iter().copied()).collect();
                    let p = BridgePacket::audio(9, k as u8, 8, SampleFormat::I24, seq, 48_000, u64::from(seq) * packet_us as u64, samples);
                    assert!(engine.on_packet(p, now));
                }
                seq += 1;
                next_send += packet_us;
            }
            engine.step(now);
            now += 500;
        }
        let stats = engine.stats(now);
        let d = engine.into_sink();
        assert_eq!(stats.jitter.underruns, 0);
        assert_eq!(stats.jitter.lost, 0);
        assert!(d.starves.iter().all(|&t| t < 8_000_000));
        for (c, ch) in d.played.iter().enumerate() {
            let tail = &ch[8 * 48_000..];
            let (min, max) = tail.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
            assert!(((min + max) / 2.0 - (c + 1) as f32 / 80.0).abs() < 0.005, "canal {c}: {min}..{max}");
            assert!(max - min < 0.09 && max - min > 0.07, "canal {c} vazando: {min}..{max}");
        }
    }

    #[test]
    fn duplicate_paths_neither_double_count_nor_inflate_late_or_buffer() {
        let mut one = DestinationEngine::new(SimDriver::new(256, 0.0));
        let mut two = DestinationEngine::new(SimDriver::new(256, 0.0));
        let (mut now, mut seq, mut pending): (u64, u32, Vec<(u64, u32)>) = (0, 0, Vec::new());
        while now < 20_000_000 {
            while u64::from(seq) * 2_500 <= now {
                let ts = u64::from(seq) * 2_500;
                let packet = || BridgePacket::audio(1, 0, 2, SampleFormat::F32, seq, 48_000, ts, vec![0.1; 240]);
                one.on_packet(packet(), now);
                two.on_packet(packet(), now); // caminho A
                pending.push((now + 4_000 + u64::from(seq % 7) * 900, seq)); // caminho B, mais lento
                seq += 1;
            }
            for (_, s) in pending.iter().filter(|(due, _)| *due <= now).copied().collect::<Vec<_>>() {
                let ts = u64::from(s) * 2_500;
                assert!(two.on_packet(BridgePacket::audio(1, 0, 2, SampleFormat::F32, s, 48_000, ts, vec![0.1; 240]), now));
            }
            pending.retain(|(due, _)| *due > now);
            one.step(now);
            two.step(now);
            now += 500;
        }
        let (a, b) = (one.stats(now), two.stats(now));
        assert_eq!((b.jitter.received, b.jitter.late, b.jitter.lost), (a.jitter.received, 0, 0));
        assert!((b.buffer_ms - a.buffer_ms).abs() < 3.0, "cópia lenta não pode aumentar o buffer: {} vs {}", b.buffer_ms, a.buffer_ms);
    }
}
