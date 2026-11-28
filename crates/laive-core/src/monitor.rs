//! Monitor de áudio por regras (sem IA): olha o `MeterFrame` e o `MixerState` e mantém a lista de alertas.
//! Cada regra tem histerese: só dispara depois de `raise` segundos seguidos de condição verdadeira e só
//! some depois de `clear` segundos seguidos de condição falsa. Isso evita alerta piscando.
//! O tempo vem de fora (`t`, em segundos), então os testes são determinísticos.

use std::collections::BTreeMap;

use crate::model::{Alert, AlertSeverity, MeterFrame, MixerState, MAX_CHANNELS};

/// Com menos que isso o master está sem programa (mesmo corte do `loudness_auto`).
const PROGRAM_LUFS: f32 = -45.0;
const SILENT_LUFS: f32 = -60.0;
const LOUDNESS_TOLERANCE_LU: f32 = 3.0;
const CHANNEL_CLIP_DB: f32 = -1.0;
const PHASE_CORRELATION: f32 = -0.3;

#[derive(Default)]
struct Track {
    true_since: Option<f64>,
    false_since: Option<f64>,
    active: Option<Alert>,
}

#[derive(Default)]
pub struct Monitor {
    tracks: BTreeMap<String, Track>,
    had_program: bool,
}

impl Monitor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Avalia as regras. Devolve a lista completa de alertas ativos só quando ela mudou.
    pub fn update(&mut self, t: f64, frame: &MeterFrame, state: &MixerState) -> Option<Vec<Alert>> {
        let l = &frame.loudness;
        let program = l.short_term_lufs > PROGRAM_LUFS;
        if l.momentary_lufs > -40.0 {
            self.had_program = true;
        }
        let target = state.automation.target_lufs;
        let mut changed = false;

        // True peak: estourando o teto digital (crítico) ou acima do teto de −1 dBTP do YouTube (aviso).
        let tp = l.true_peak_window_dbtp;
        changed |= self.track(t, "tp_clip", tp > 0.0, 0.0, 5.0, || {
            alert("tp_clip", AlertSeverity::Critical, format!("True peak {tp:.1} dBTP: o master está estourando"), None)
        });
        changed |= self.track(t, "tp_hot", tp > state.master.ceiling_dbtp && tp <= 0.0, 0.5, 5.0, || {
            alert("tp_hot", AlertSeverity::Warn, format!("True peak {tp:.1} dBTP: acima do teto de {:.1} dBTP", state.master.ceiling_dbtp), None)
        });

        // Loudness longe do alvo por tempo suficiente (a automação não está dando conta).
        let st = l.short_term_lufs;
        changed |= self.track(t, "loudness_high", program && st > target + LOUDNESS_TOLERANCE_LU, 10.0, 5.0, || {
            alert("loudness_high", AlertSeverity::Warn, format!("Loudness {st:.1} LUFS: {:.1} LU acima do alvo ({target:.0})", st - target), None)
        });
        changed |= self.track(t, "loudness_low", program && st < target - LOUDNESS_TOLERANCE_LU, 15.0, 5.0, || {
            alert("loudness_low", AlertSeverity::Info, format!("Loudness {st:.1} LUFS: {:.1} LU abaixo do alvo ({target:.0})", target - st), None)
        });

        // Silêncio no master depois de ter tido programa.
        let silent = self.had_program && l.momentary_lufs <= SILENT_LUFS;
        changed |= self.track(t, "silence", silent, 10.0, 1.0, || {
            alert("silence", AlertSeverity::Warn, "Master em silêncio há mais de 10 s".to_string(), None)
        });

        // Fase: correlação negativa cancela em mono (celular, caixa de som única).
        let corr = l.correlation;
        changed |= self.track(t, "phase", program && corr < PHASE_CORRELATION, 5.0, 5.0, || {
            alert("phase", AlertSeverity::Warn, format!("Correlação L/R {corr:.2}: risco de cancelamento em mono"), None)
        });

        // Canais no limite.
        for (i, &db) in frame.channels_db.iter().enumerate().take(MAX_CHANNELS) {
            let idx = i + 1;
            let key = format!("ch_clip_{idx}");
            changed |= self.track(t, &key, db > CHANNEL_CLIP_DB, 0.3, 3.0, || {
                let name = state.channels.get(i).map_or("", |c| c.name.trim());
                let label = if name.is_empty() { format!("Canal {idx}") } else { format!("Canal {idx} {name}") };
                alert(&key, AlertSeverity::Warn, format!("{label}: {db:.1} dBFS, no limite"), Some(idx))
            });
        }

        changed.then(|| self.active())
    }

    /// Alertas ativos, do mais grave para o menos grave.
    pub fn active(&self) -> Vec<Alert> {
        let mut v: Vec<Alert> = self.tracks.values().filter_map(|t| t.active.clone()).collect();
        v.sort_by(|a, b| b.severity.cmp(&a.severity).then_with(|| a.key.cmp(&b.key)));
        v
    }

    /// Atualiza a histerese de uma regra. Devolve true se o alerta apareceu ou sumiu.
    fn track(&mut self, t: f64, key: &str, cond: bool, raise: f64, clear: f64, make: impl FnOnce() -> Alert) -> bool {
        if !self.tracks.contains_key(key) {
            if !cond {
                return false; // regra nunca ativada e ainda falsa: não cria entrada
            }
            self.tracks.insert(key.to_string(), Track::default());
        }
        let tr = self.tracks.get_mut(key).expect("faixa criada acima");
        if cond {
            tr.false_since = None;
            let since = *tr.true_since.get_or_insert(t);
            if tr.active.is_none() && t - since >= raise {
                tr.active = Some(make());
                return true;
            }
        } else {
            tr.true_since = None;
            let since = *tr.false_since.get_or_insert(t);
            if tr.active.is_some() && t - since >= clear {
                tr.active = None;
                return true;
            }
        }
        false
    }
}

fn alert(key: &str, severity: AlertSeverity, message: String, channel: Option<usize>) -> Alert {
    Alert { key: key.to_string(), severity, message, channel }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> MeterFrame {
        let mut f = MeterFrame::master_only(-30.0, -30.0);
        f.channels_db = vec![-40.0; MAX_CHANNELS];
        f.loudness.momentary_lufs = -14.0;
        f.loudness.short_term_lufs = -14.0;
        f.loudness.true_peak_window_dbtp = -3.0;
        f.loudness.correlation = 0.8;
        f
    }

    /// Roda o monitor por `secs` segundos (passos de 20 ms) e devolve a última lista emitida.
    fn run(m: &mut Monitor, from: f64, secs: f64, f: &MeterFrame, s: &MixerState) -> Option<Vec<Alert>> {
        let mut last = None;
        let steps = (secs / 0.02) as usize;
        for i in 0..=steps {
            if let Some(a) = m.update(from + i as f64 * 0.02, f, s) {
                last = Some(a);
            }
        }
        last
    }

    fn keys(a: &[Alert]) -> Vec<&str> {
        a.iter().map(|x| x.key.as_str()).collect()
    }

    #[test]
    fn mix_saudavel_nao_alerta() {
        let (mut m, s) = (Monitor::new(), MixerState::default_church_setup());
        assert!(run(&mut m, 0.0, 60.0, &frame(), &s).is_none());
        assert!(m.active().is_empty());
    }

    #[test]
    fn true_peak_acima_de_zero_e_critico_e_some_com_histerese() {
        let (mut m, s) = (Monitor::new(), MixerState::default_church_setup());
        let mut f = frame();
        f.loudness.true_peak_window_dbtp = 0.8;
        let a = run(&mut m, 0.0, 0.1, &f, &s).expect("alerta");
        assert_eq!(a[0].key, "tp_clip");
        assert_eq!(a[0].severity, AlertSeverity::Critical);
        assert!(a[0].message.contains("0.8"));

        f.loudness.true_peak_window_dbtp = -3.0;
        assert!(run(&mut m, 1.0, 3.0, &f, &s).is_none(), "ainda dentro da histerese de 5 s");
        assert!(m.active().iter().any(|x| x.key == "tp_clip"));
        let a = run(&mut m, 5.0, 6.0, &f, &s).expect("limpou");
        assert!(a.is_empty());
    }

    #[test]
    fn true_peak_entre_teto_e_zero_e_so_aviso() {
        let (mut m, s) = (Monitor::new(), MixerState::default_church_setup());
        let mut f = frame();
        f.loudness.true_peak_window_dbtp = -0.5;
        let a = run(&mut m, 0.0, 1.0, &f, &s).expect("alerta");
        assert_eq!(keys(&a), ["tp_hot"]);
        assert_eq!(a[0].severity, AlertSeverity::Warn);
    }

    #[test]
    fn loudness_alto_so_alerta_depois_de_10_s() {
        let (mut m, s) = (Monitor::new(), MixerState::default_church_setup());
        let mut f = frame();
        f.loudness.short_term_lufs = s.automation.target_lufs + 5.0;
        assert!(run(&mut m, 0.0, 9.0, &f, &s).is_none());
        let a = run(&mut m, 9.0, 2.0, &f, &s).expect("alerta");
        assert_eq!(keys(&a), ["loudness_high"]);
    }

    #[test]
    fn condicao_que_pisca_nao_dispara() {
        let (mut m, s) = (Monitor::new(), MixerState::default_church_setup());
        let (mut hot, ok) = (frame(), frame());
        hot.loudness.short_term_lufs = s.automation.target_lufs + 5.0;
        for k in 0..30 {
            let f = if k % 2 == 0 { &hot } else { &ok };
            assert!(run(&mut m, k as f64 * 2.0, 1.98, f, &s).is_none(), "disparou no ciclo {k}");
        }
    }

    #[test]
    fn silencio_so_conta_depois_de_ter_tido_programa() {
        let s = MixerState::default_church_setup();
        let mut quiet = frame();
        quiet.loudness.momentary_lufs = -70.0;
        quiet.loudness.short_term_lufs = -70.0;

        let mut m = Monitor::new();
        assert!(run(&mut m, 0.0, 30.0, &quiet, &s).is_none(), "setup sem programa não alerta");

        let mut m = Monitor::new();
        run(&mut m, 0.0, 1.0, &frame(), &s);
        let a = run(&mut m, 1.0, 12.0, &quiet, &s).expect("alerta");
        assert_eq!(keys(&a), ["silence"]);
    }

    #[test]
    fn fase_invertida_alerta_so_com_programa() {
        let (mut m, s) = (Monitor::new(), MixerState::default_church_setup());
        let mut f = frame();
        f.loudness.correlation = -0.8;
        let a = run(&mut m, 0.0, 6.0, &f, &s).expect("alerta");
        assert_eq!(keys(&a), ["phase"]);
    }

    #[test]
    fn canal_no_limite_traz_numero_e_nome_do_canal() {
        let (mut m, s) = (Monitor::new(), MixerState::default_church_setup());
        let mut f = frame();
        f.channels_db[4] = -0.2;
        let a = run(&mut m, 0.0, 1.0, &f, &s).expect("alerta");
        assert_eq!(a[0].key, "ch_clip_5");
        assert_eq!(a[0].channel, Some(5));
        assert!(a[0].message.starts_with("Canal 5 "), "{}", a[0].message);
        assert!(a[0].message.contains(s.channels[4].name.trim()), "{}", a[0].message);
    }

    #[test]
    fn mais_grave_vem_primeiro() {
        let (mut m, s) = (Monitor::new(), MixerState::default_church_setup());
        let mut f = frame();
        f.channels_db[0] = -0.2;
        f.loudness.true_peak_window_dbtp = 1.0;
        let a = run(&mut m, 0.0, 1.0, &f, &s).expect("alertas");
        assert_eq!(a[0].severity, AlertSeverity::Critical);
        assert_eq!(a.last().unwrap().severity, AlertSeverity::Warn);
    }
}
