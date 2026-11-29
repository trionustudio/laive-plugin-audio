use super::MAX_CHANNELS_PER_FLOW;

/// Pacotes incompletos guardados ao mesmo tempo: além disso o mais antigo é descartado
/// (um fluxo perdido vira perda do bloco inteiro, que o jitter buffer oculta).
const MAX_PENDING: usize = 64;

const WINDOW: u32 = 1024;

/// Reconhece cópias do mesmo pacote (redundância por duas redes): só a primeira conta.
pub struct SeqWindow {
    highest: Option<u32>,
    bits: [u64; (WINDOW / 64) as usize],
}

impl Default for SeqWindow {
    fn default() -> Self {
        Self { highest: None, bits: [0; (WINDOW / 64) as usize] }
    }
}

impl SeqWindow {
    fn slot(seq: u32) -> (usize, u64) {
        let i = seq % WINDOW;
        ((i / 64) as usize, 1 << (i % 64))
    }

    /// `true` na primeira vez que vê este número de sequência. Número muito antigo (fora da janela)
    /// passa: quem decide o que fazer com ele é o jitter buffer.
    pub fn first_time(&mut self, seq: u32) -> bool {
        let Some(h) = self.highest else {
            self.highest = Some(seq);
            let (w, m) = Self::slot(seq);
            self.bits[w] |= m;
            return true;
        };
        let d = seq.wrapping_sub(h) as i32;
        if d > 0 {
            if d >= WINDOW as i32 {
                self.bits = [0; (WINDOW / 64) as usize];
            } else {
                for s in 1..=d as u32 {
                    let (w, m) = Self::slot(h.wrapping_add(s));
                    self.bits[w] &= !m;
                }
            }
            self.highest = Some(seq);
        } else if d <= -(WINDOW as i32) {
            return true;
        }
        let (w, m) = Self::slot(seq);
        let fresh = self.bits[w] & m == 0;
        self.bits[w] |= m;
        fresh
    }
}

/// Canais do fluxo `flow` num stream de `total` canais (fluxos de até 8 canais, o último com o resto).
pub fn flow_channels(total: usize, flow: usize) -> usize {
    total.saturating_sub(flow * MAX_CHANNELS_PER_FLOW).min(MAX_CHANNELS_PER_FLOW)
}

pub fn flow_count(total: usize) -> usize {
    total.div_ceil(MAX_CHANNELS_PER_FLOW).max(1)
}

struct Partial {
    seq: u32,
    parts: Vec<Option<Vec<f32>>>,
    got: usize,
    timestamp_us: u64,
}

/// Junta os fluxos de um mesmo número de sequência num bloco único com todos os canais.
pub struct FlowAssembler {
    total: usize,
    pending: Vec<Partial>,
}

impl FlowAssembler {
    pub fn new(total_channels: usize) -> Self {
        Self { total: total_channels, pending: Vec::new() }
    }

    /// Devolve `(timestamp, frames intercalados com todos os canais)` quando o último fluxo chega.
    /// Fluxo inválido (índice, tamanho ou número de frames diferente dos irmãos) é descartado.
    pub fn push(&mut self, seq: u32, flow: usize, samples: Vec<f32>, timestamp_us: u64) -> Option<(u64, Vec<f32>)> {
        let flows = flow_count(self.total);
        let ch = flow_channels(self.total, flow);
        if flow >= flows || ch == 0 || samples.is_empty() || !samples.len().is_multiple_of(ch) {
            return None;
        }
        let idx = match self.pending.iter().position(|p| p.seq == seq) {
            Some(i) => i,
            None => {
                if self.pending.len() >= MAX_PENDING {
                    self.pending.remove(0);
                }
                self.pending.push(Partial { seq, parts: vec![None; flows], got: 0, timestamp_us });
                self.pending.len() - 1
            }
        };
        let p = &mut self.pending[idx];
        if p.parts[flow].is_some() {
            return None;
        }
        let frames = samples.len() / ch;
        p.parts[flow] = Some(samples);
        p.got += 1;
        if p.got < flows {
            return None;
        }
        let p = self.pending.remove(idx);
        let parts: Vec<Vec<f32>> = p.parts.into_iter().flatten().collect();
        // Todos os fluxos precisam ter o mesmo número de frames.
        if parts.iter().enumerate().any(|(k, part)| part.len() / flow_channels(self.total, k) != frames) {
            return None;
        }
        let mut out = Vec::with_capacity(frames * self.total);
        for f in 0..frames {
            for (k, part) in parts.iter().enumerate() {
                let c = flow_channels(self.total, k);
                out.extend_from_slice(&part[f * c..(f + 1) * c]);
            }
        }
        Some((p.timestamp_us, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fluxo `k` com `frames` frames: o canal global `g` vale `g + frame/100`.
    fn part(total: usize, k: usize, frames: usize) -> Vec<f32> {
        let c = flow_channels(total, k);
        (0..frames).flat_map(|f| (0..c).map(move |i| (k * 8 + i) as f32 + f as f32 / 100.0)).collect()
    }

    #[test]
    fn seq_window_drops_copies_across_wraparound_and_gaps() {
        let mut w = SeqWindow::default();
        for seq in [u32::MAX - 1, u32::MAX, 0, 1, 2] {
            assert!(w.first_time(seq), "primeira vez de {seq}");
            assert!(!w.first_time(seq), "cópia de {seq}");
        }
        assert!(w.first_time(5) && w.first_time(4), "fora de ordem ainda é novo");
        assert!(!w.first_time(4));
        assert!(w.first_time(5000), "salto grande limpa a janela");
        assert!(w.first_time(2), "muito antigo passa para o jitter buffer decidir");
        assert!(!w.first_time(5000));
    }

    #[test]
    fn splits_channels_into_flows_of_eight() {
        assert_eq!((flow_count(2), flow_channels(2, 0)), (1, 2));
        assert_eq!((flow_count(32), flow_channels(32, 3), flow_channels(32, 4)), (4, 8, 0));
        assert_eq!((flow_count(12), flow_channels(12, 0), flow_channels(12, 1)), (2, 8, 4));
    }

    #[test]
    fn joins_out_of_order_flows_into_one_block() {
        let mut a = FlowAssembler::new(32);
        assert!(a.push(7, 2, part(32, 2, 3), 99).is_none());
        assert!(a.push(7, 0, part(32, 0, 3), 99).is_none());
        assert!(a.push(7, 3, part(32, 3, 3), 99).is_none());
        let (ts, block) = a.push(7, 1, part(32, 1, 3), 99).expect("completo");
        assert_eq!((ts, block.len()), (99, 32 * 3));
        for f in 0..3 {
            for c in 0..32 {
                assert_eq!(block[f * 32 + c], c as f32 + f as f32 / 100.0, "frame {f} canal {c}");
            }
        }
    }

    #[test]
    fn missing_flow_never_completes_and_memory_stays_bounded() {
        let mut a = FlowAssembler::new(16);
        for seq in 0..500 {
            assert!(a.push(seq, 0, part(16, 0, 2), 0).is_none());
        }
        assert!(a.pending.len() <= MAX_PENDING);
        assert!(a.push(499, 1, part(16, 1, 2), 0).is_some(), "o mais recente ainda junta");
        assert!(a.push(0, 1, part(16, 1, 2), 0).is_none(), "o descartado nunca fecha");
    }

    #[test]
    fn rejects_bad_flows() {
        let mut a = FlowAssembler::new(16);
        assert!(a.push(1, 5, part(16, 0, 2), 0).is_none(), "índice fora");
        assert!(a.push(1, 0, vec![0.0; 7], 0).is_none(), "tamanho não múltiplo");
        assert!(a.push(1, 0, part(16, 0, 2), 0).is_none());
        assert!(a.push(1, 0, part(16, 0, 2), 0).is_none(), "fluxo repetido");
        assert!(a.push(1, 1, part(16, 1, 3), 0).is_none(), "frames diferentes dos irmãos");
    }
}
