use std::collections::BTreeMap;
use std::f32::consts::PI;

use super::MAX_FRAMES_PER_PACKET;

const MIN_TARGET_US: i64 = 8_000;
const MAX_TARGET_US: i64 = 150_000;
/// Folga somada à variação de atraso medida.
const MARGIN_US: i64 = 6_000;
const DEFAULT_TARGET_US: i64 = 20_000;
/// Tráfego mínimo observado antes de confiar na variação de atraso medida.
const MIN_LEARN_US: u64 = 500_000;
/// A reserva encolhe no máximo 2 ms por segundo.
const TARGET_DROP_PER_SEC_US: i64 = 2_000;
const WINDOW_SECS: u64 = 10;
/// Salto de sequência que só pode ser um stream novo (≈ 50 s de pacotes de 2,5 ms).
const MAX_SEQ_JUMP: u64 = 20_000;
const FADE_FRAMES: usize = 64;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JitterStats {
    pub received: u64,
    /// Pacotes que não chegaram a tempo e foram ocultados.
    pub lost: u64,
    /// Pacotes que chegaram depois de já terem sido ocultados.
    pub late: u64,
    pub overflow: u64,
    pub underruns: u64,
}

/// Variação de atraso dos últimos segundos: maior trânsito menos menor trânsito.
#[derive(Default)]
struct DelayWindow {
    /// (segundo, menor trânsito, maior trânsito) em µs.
    buckets: Vec<(u64, i64, i64)>,
    first_us: Option<u64>,
    last_us: u64,
}

impl DelayWindow {
    /// Medição só vale depois de algum tráfego: no começo o atraso parece menor do que é.
    fn is_learned(&self) -> bool {
        self.first_us.is_some_and(|f| self.last_us.saturating_sub(f) >= MIN_LEARN_US)
    }

    fn observe(&mut self, now_us: u64, transit: i64) {
        self.first_us.get_or_insert(now_us);
        self.last_us = self.last_us.max(now_us);
        let sec = now_us / 1_000_000;
        match self.buckets.last_mut() {
            Some(b) if b.0 == sec => {
                b.1 = b.1.min(transit);
                b.2 = b.2.max(transit);
            }
            _ => self.buckets.push((sec, transit, transit)),
        }
        self.buckets.retain(|b| b.0 + WINDOW_SECS > sec);
    }

    fn excursion_us(&self) -> Option<i64> {
        let min = self.buckets.iter().map(|b| b.1).min()?;
        let max = self.buckets.iter().map(|b| b.2).max()?;
        Some(max - min)
    }
}

/// Buffer de recepção: reordena por número de sequência, oculta perdas e dimensiona a reserva
/// a partir da variação de atraso observada na rede.
pub struct JitterBuffer {
    sample_rate: u32,
    channels: usize,
    packets: BTreeMap<u64, Vec<f32>>,
    buffered: usize,
    next_seq: u64,
    highest: Option<u64>,
    primed: bool,
    last_frame: Vec<f32>,
    last_frames_len: usize,
    concealing: bool,
    window: DelayWindow,
    target_us: i64,
    last_target_us: u64,
    stats: JitterStats,
}

impl JitterBuffer {
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let channels = channels.max(1);
        Self {
            sample_rate,
            channels,
            packets: BTreeMap::new(),
            buffered: 0,
            next_seq: 0,
            highest: None,
            primed: false,
            last_frame: vec![0.0; channels],
            last_frames_len: MAX_FRAMES_PER_PACKET,
            concealing: false,
            window: DelayWindow::default(),
            target_us: DEFAULT_TARGET_US,
            last_target_us: 0,
            stats: JitterStats::default(),
        }
    }

    pub fn stats(&self) -> JitterStats {
        self.stats
    }

    pub fn buffered_frames(&self) -> usize {
        self.buffered
    }

    pub fn is_primed(&self) -> bool {
        self.primed
    }

    /// Áudio que ainda vai ser reproduzido, contando como presentes os pacotes que faltam no meio
    /// (serão ocultados): a perda de um pacote não pode parecer queda de nível para o controle.
    pub fn level_frames(&self) -> usize {
        match self.highest {
            Some(h) if self.primed && h >= self.next_seq => {
                (h + 1 - self.next_seq) as usize * self.last_frames_len
            }
            _ => self.buffered,
        }
    }

    /// Reserva desejada, em frames de entrada.
    pub fn target_frames(&self) -> usize {
        (self.target_us as u64 * u64::from(self.sample_rate) / 1_000_000) as usize
    }

    /// Sobe na hora quando a rede piora; desce devagar para o controle de deriva acompanhar sem sobressalto.
    fn update_target(&mut self, now_us: u64) {
        let desired = match self.window.excursion_us() {
            Some(e) if self.window.is_learned() => (e + MARGIN_US).clamp(MIN_TARGET_US, MAX_TARGET_US),
            Some(e) => (e + MARGIN_US).clamp(DEFAULT_TARGET_US, MAX_TARGET_US),
            None => DEFAULT_TARGET_US,
        };
        let elapsed = now_us.saturating_sub(self.last_target_us) as i64;
        self.last_target_us = self.last_target_us.max(now_us);
        let slowest_drop = elapsed * TARGET_DROP_PER_SEC_US / 1_000_000;
        self.target_us = if desired >= self.target_us {
            desired
        } else {
            desired.max(self.target_us - slowest_drop)
        };
    }

    fn max_frames(&self) -> usize {
        self.target_frames() + self.sample_rate as usize / 5
    }

    /// Número de sequência de 32 bits estendido para 64, sem perder a ordem na virada.
    fn extend(&self, seq: u32) -> u64 {
        match self.highest {
            None => u64::from(seq) + (1 << 32),
            Some(h) => {
                let diff = i64::from(seq.wrapping_sub(h as u32) as i32);
                (h as i64 + diff) as u64
            }
        }
    }

    fn clear(&mut self) {
        self.packets.clear();
        self.buffered = 0;
        self.highest = None;
        self.primed = false;
        self.concealing = false;
    }

    /// `samples`: frames estéreo intercalados. `now_us`: relógio local; `timestamp_us`: da fonte.
    pub fn push(&mut self, seq: u32, samples: Vec<f32>, now_us: u64, timestamp_us: u64) {
        let mut ext = self.extend(seq);
        if self.highest.is_some_and(|h| ext.abs_diff(h) > MAX_SEQ_JUMP) {
            self.clear();
            ext = self.extend(seq);
        }
        self.window.observe(now_us, now_us as i64 - timestamp_us as i64);
        self.update_target(now_us);

        if self.primed && ext < self.next_seq {
            self.stats.late += 1;
            return;
        }
        if self.packets.contains_key(&ext) {
            return;
        }
        self.buffered += samples.len() / self.channels;
        self.packets.insert(ext, samples);
        self.highest = Some(self.highest.map_or(ext, |h| h.max(ext)));
        self.stats.received += 1;

        while self.buffered > self.max_frames() {
            let Some((seq, dropped)) = self.packets.pop_first() else { break };
            self.buffered -= dropped.len() / self.channels;
            self.next_seq = seq + 1;
            self.stats.overflow += 1;
        }
    }

    /// Próximo bloco na ordem de reprodução: real, ou ocultado se o pacote não chegou.
    /// `None` = ainda enchendo a reserva, ou o buffer esvaziou (underrun).
    pub fn pop_block(&mut self) -> Option<Vec<f32>> {
        if !self.primed {
            if self.buffered == 0 || self.buffered < self.target_frames() {
                return None;
            }
            self.primed = true;
            self.next_seq = *self.packets.keys().next()?;
        }
        if let Some(mut block) = self.packets.remove(&self.next_seq) {
            self.next_seq += 1;
            let frames = block.len() / self.channels;
            self.buffered -= frames;
            self.last_frames_len = frames;
            if self.concealing {
                fade_in(&mut block, self.channels);
                self.concealing = false;
            }
            self.last_frame.copy_from_slice(&block[block.len() - self.channels..]);
            return Some(block);
        }
        if self.packets.is_empty() {
            self.stats.underruns += 1;
            self.primed = false;
            self.concealing = false;
            return None;
        }
        self.next_seq += 1;
        self.stats.lost += 1;
        Some(self.conceal())
    }

    /// Mantém o último frame e o faz decair suavemente (sem clique); perdas seguidas viram silêncio.
    fn conceal(&mut self) -> Vec<f32> {
        let frames = self.last_frames_len;
        let ch = self.channels;
        let mut block = vec![0.0; frames * ch];
        if !self.concealing {
            for i in 0..frames {
                let g = 0.5 + 0.5 * (PI * (i + 1) as f32 / frames as f32).cos();
                for c in 0..ch {
                    block[i * ch + c] = self.last_frame[c] * g;
                }
            }
        }
        self.concealing = true;
        block
    }
}

fn fade_in(block: &mut [f32], channels: usize) {
    let n = (block.len() / channels).min(FADE_FRAMES);
    for i in 0..n {
        let g = 0.5 - 0.5 * (PI * i as f32 / n as f32).cos();
        for c in 0..channels {
            block[i * channels + c] *= g;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 48_000;

    fn block(v: f32) -> Vec<f32> {
        vec![v; MAX_FRAMES_PER_PACKET * 2]
    }

    /// Entrega `n` pacotes consecutivos como se chegassem no ritmo certo.
    fn fill(jb: &mut JitterBuffer, from: u32, n: u32) {
        for i in 0..n {
            let ts = u64::from(from + i) * 2_500;
            jb.push(from + i, block(1.0), ts, ts);
        }
    }

    #[test]
    fn primes_then_plays_in_order() {
        let mut jb = JitterBuffer::new(SR, 2);
        assert!(jb.pop_block().is_none());
        // Chegada fora de ordem: 1, 0, 3, 2…
        for seq in [1u32, 0, 3, 2, 5, 4, 7, 6, 9, 8] {
            let ts = u64::from(seq) * 2_500;
            jb.push(seq, block(seq as f32), ts, ts);
        }
        let first = jb.pop_block().unwrap();
        assert_eq!(first[0], 0.0);
        assert_eq!(jb.pop_block().unwrap()[0], 1.0);
        assert_eq!(jb.stats().lost, 0);
    }

    #[test]
    fn conceals_missing_packet_and_drops_it_when_late() {
        let mut jb = JitterBuffer::new(SR, 2);
        fill(&mut jb, 0, 1);
        for seq in [2u32, 3, 4, 5, 6, 7, 8, 9] {
            let ts = u64::from(seq) * 2_500;
            jb.push(seq, block(1.0), ts, ts);
        }
        assert!(jb.pop_block().is_some()); // seq 0
        let concealed = jb.pop_block().unwrap(); // seq 1 ausente
        assert_eq!(jb.stats().lost, 1);
        assert_eq!(concealed.len(), MAX_FRAMES_PER_PACKET * 2);
        assert!(concealed[0] > 0.9, "começa onde o sinal parou");
        assert!(concealed[concealed.len() - 2].abs() < 0.01, "termina em silêncio");
        let next = jb.pop_block().unwrap(); // seq 2, com fade-in
        assert!(next[0].abs() < 0.01 && next[200] > 0.99, "fade-in só no começo do bloco");
        jb.push(1, block(1.0), 30_000, 2_500);
        assert_eq!(jb.stats().late, 1);
    }

    #[test]
    fn underrun_reprimes() {
        let mut jb = JitterBuffer::new(SR, 2);
        fill(&mut jb, 0, 10);
        while jb.pop_block().is_some() {}
        assert_eq!(jb.stats().underruns, 1);
        assert!(!jb.is_primed());
        fill(&mut jb, 10, 10);
        assert!(jb.pop_block().is_some());
    }

    #[test]
    fn sequence_wraparound_keeps_order() {
        let mut jb = JitterBuffer::new(SR, 2);
        for (i, seq) in [u32::MAX - 2, u32::MAX - 1, u32::MAX, 0, 1, 2, 3, 4, 5, 6].into_iter().enumerate() {
            let ts = i as u64 * 2_500;
            jb.push(seq, block(i as f32), ts, ts);
        }
        for expected in 0..10 {
            assert_eq!(jb.pop_block().unwrap()[0], expected as f32);
        }
        assert_eq!(jb.stats().lost, 0);
    }

    #[test]
    fn duplicates_are_ignored_and_overflow_is_bounded() {
        let mut jb = JitterBuffer::new(SR, 2);
        fill(&mut jb, 0, 3);
        fill(&mut jb, 0, 3);
        assert_eq!(jb.stats().received, 3);
        fill(&mut jb, 3, 400);
        assert!(jb.buffered_frames() <= jb.max_frames());
        assert!(jb.stats().overflow > 0);
    }

    #[test]
    fn target_grows_with_network_jitter() {
        let mut calm = JitterBuffer::new(SR, 2);
        let mut rough = JitterBuffer::new(SR, 2);
        for i in 0..4_000u32 {
            let ts = u64::from(i) * 2_500;
            calm.push(i, block(0.0), ts + 200, ts);
            let delay = if i % 10 == 0 { 30_000 } else { 200 };
            rough.push(i, block(0.0), ts + delay, ts);
        }
        assert!(rough.target_frames() > calm.target_frames() * 2);
        assert!(calm.target_frames() < 12 * SR as usize / 1000);
    }

    #[test]
    fn absurd_sequence_jump_restarts_the_stream() {
        let mut jb = JitterBuffer::new(SR, 2);
        fill(&mut jb, 0, 5);
        jb.push(1_000_000, block(9.0), 0, 0);
        assert_eq!(jb.buffered_frames(), MAX_FRAMES_PER_PACKET);
    }

    #[test]
    fn eight_channel_blocks_conceal_and_fade_per_channel() {
        let mut jb = JitterBuffer::new(SR, 8);
        let frames = 50;
        let block8 = |v: f32| -> Vec<f32> { (0..frames * 8).map(|i| v * ((i % 8) + 1) as f32).collect() };
        for seq in std::iter::once(0u32).chain(2..25) {
            let ts = u64::from(seq) * 1_000;
            jb.push(seq, block8(0.1), ts, ts);
        }
        assert_eq!(jb.buffered_frames(), 24 * frames);
        assert_eq!(jb.pop_block().unwrap().len(), frames * 8);
        let concealed = jb.pop_block().unwrap();
        assert_eq!(jb.stats().lost, 1);
        for c in 0..8 {
            assert!((concealed[c] - 0.1 * (c + 1) as f32).abs() < 0.01, "canal {c} começa onde parou");
            assert!(concealed[(frames - 1) * 8 + c].abs() < 0.01, "canal {c} termina em silêncio");
        }
    }
}

