import { clamp, fmtLufs } from '../lib/format';
import type { AutomationConfig, LoudnessMetrics } from '../types/mixer';

const BARS = 60;
const MIN = -42;
const MAX = -6;

interface Props {
  loudness: LoudnessMetrics | null;
  automation: AutomationConfig;
  onResetIntegrated: () => void;
}

// Meia-altura (px) da barra simétrica para um nível em LUFS.
const half = (v: number) => ((clamp(v, MIN, MAX) - MIN) / (MAX - MIN)) * 20 + 2;

export function LoudnessBars({ loudness, automation, onResetIntegrated }: Props) {
  const history = loudness?.history_60s ?? [];
  const target = automation.target_lufs;
  const bars = Array.from({ length: BARS }, (_, i) => history[history.length - BARS + i] ?? null);
  const near = (v: number) => Math.abs(v - target) <= 1.5;

  return (
    <section className="loud" aria-label="Loudness da transmissão">
      <div className="loud-hero">
        <span className="loud-main" title="Loudness de curto prazo (3 s)">
          <span className="loud-value">{fmtLufs(loudness?.short_term_lufs ?? -60)}</span>
          <span className="micro muted">LUFS</span>
        </span>
        <div className="loud-meta">
          <span>
            M <b>{fmtLufs(loudness?.momentary_lufs ?? -60)}</b>
          </span>
          <span>
            I <b>{fmtLufs(loudness?.integrated_lufs ?? -60)}</b>
          </span>
          <span>
            TP <b>{fmtLufs(loudness?.true_peak_dbtp ?? -60)}</b>
          </span>
        </div>
        <button type="button" className="text-btn" title="Zerar loudness integrado" style={{ fontSize: 12, padding: 0 }} onClick={onResetIntegrated}>
          Zerar I
        </button>
      </div>

      <div className="loud-bars">
        <svg viewBox="0 0 600 48" preserveAspectRatio="none" role="img" aria-label={`Histórico de loudness, alvo ${target} LUFS`}>
          <line x1="0" x2="600" y1={24 - half(target)} y2={24 - half(target)} stroke="rgba(255,255,255,0.35)" strokeDasharray="3 4" />
          <line x1="0" x2="600" y1={24 + half(target)} y2={24 + half(target)} stroke="rgba(255,255,255,0.35)" strokeDasharray="3 4" />
          {bars.map((v, i) =>
            v === null ? (
              <line key={i} x1={i * 10 + 5} x2={i * 10 + 5} y1={22} y2={26} stroke="rgba(255,255,255,0.12)" strokeWidth="3" />
            ) : (
              <line
                key={i}
                x1={i * 10 + 5}
                x2={i * 10 + 5}
                y1={24 - half(v)}
                y2={24 + half(v)}
                stroke={near(v) ? 'var(--c-teal)' : v > target ? 'var(--c-coral)' : 'var(--c-olive)'}
                strokeWidth="3"
              />
            )
          )}
        </svg>
      </div>
    </section>
  );
}
