import type { ChannelEq } from '../types/mixer';

export const F_MIN = 20;
export const F_MAX = 20000;
export const EQ_DB_RANGE = 12;
export const SAMPLE_RATE = 48000;
export const SPECTRUM_BANDS = 96;

// Mesmos valores de crates/laive-dsp/src/eq.rs — a curva da tela é a resposta real do filtro do motor.
export const BAND_FREQ = { low: 120, mid: 1500, high: 7000 } as const;
const MID_Q = 0.9;
const HPF_Q = Math.SQRT1_2;

// Margem lateral para os nós das pontas (HPF em 20 Hz) não ficarem cortados.
const PAD = 26;

export function freqToX(f: number, w: number): number {
  return PAD + (Math.log10(f / F_MIN) / Math.log10(F_MAX / F_MIN)) * (w - 2 * PAD);
}

export function xToFreq(x: number, w: number): number {
  const r = Math.min(1, Math.max(0, (x - PAD) / (w - 2 * PAD)));
  return F_MIN * Math.pow(F_MAX / F_MIN, r);
}

export function dbToY(db: number, h: number): number {
  return h / 2 - (db / EQ_DB_RANGE) * (h / 2);
}

export function yToDb(y: number, h: number): number {
  return ((h / 2 - y) / (h / 2)) * EQ_DB_RANGE;
}

/** Coeficientes [b0, b1, b2, a0, a1, a2] (RBJ cookbook). */
type Coefs = [number, number, number, number, number, number];

function highpass(fc: number, q: number): Coefs {
  const w0 = (2 * Math.PI * fc) / SAMPLE_RATE;
  const c = Math.cos(w0);
  const alpha = Math.sin(w0) / (2 * q);
  return [(1 + c) / 2, -(1 + c), (1 + c) / 2, 1 + alpha, -2 * c, 1 - alpha];
}

function peaking(fc: number, q: number, db: number): Coefs {
  const a = Math.pow(10, db / 40);
  const w0 = (2 * Math.PI * fc) / SAMPLE_RATE;
  const c = Math.cos(w0);
  const alpha = Math.sin(w0) / (2 * q);
  return [1 + alpha * a, -2 * c, 1 - alpha * a, 1 + alpha / a, -2 * c, 1 - alpha / a];
}

function shelf(fc: number, db: number, high: boolean): Coefs {
  const a = Math.pow(10, db / 40);
  const w0 = (2 * Math.PI * fc) / SAMPLE_RATE;
  const c = Math.cos(w0);
  const t = 2 * Math.sqrt(a) * (Math.sin(w0) / Math.SQRT2);
  if (high) {
    return [
      a * (a + 1 + (a - 1) * c + t),
      -2 * a * (a - 1 + (a + 1) * c),
      a * (a + 1 + (a - 1) * c - t),
      a + 1 - (a - 1) * c + t,
      2 * (a - 1 - (a + 1) * c),
      a + 1 - (a - 1) * c - t,
    ];
  }
  return [
    a * (a + 1 - (a - 1) * c + t),
    2 * a * (a - 1 - (a + 1) * c),
    a * (a + 1 - (a - 1) * c - t),
    a + 1 + (a - 1) * c + t,
    -2 * (a - 1 + (a + 1) * c),
    a + 1 + (a - 1) * c - t,
  ];
}

function magnitudeDb([b0, b1, b2, a0, a1, a2]: Coefs, f: number): number {
  const w = (2 * Math.PI * f) / SAMPLE_RATE;
  const [c1, s1, c2, s2] = [Math.cos(w), Math.sin(w), Math.cos(2 * w), Math.sin(2 * w)];
  const nr = b0 + b1 * c1 + b2 * c2;
  const ni = -(b1 * s1 + b2 * s2);
  const dr = a0 + a1 * c1 + a2 * c2;
  const di = -(a1 * s1 + a2 * s2);
  return 10 * Math.log10(Math.max(1e-12, (nr * nr + ni * ni) / (dr * dr + di * di)));
}

/** Filtros ativos do canal (mesmas regras do motor: HPF ≥ 20 Hz, bandas com |ganho| > 0,05 dB). */
export function eqFilters(eq: ChannelEq): Coefs[] {
  const out: Coefs[] = [];
  if (eq.hpf_hz >= 20) out.push(highpass(eq.hpf_hz, HPF_Q));
  if (Math.abs(eq.low_db) > 0.05) out.push(shelf(BAND_FREQ.low, eq.low_db, false));
  if (Math.abs(eq.mid_db) > 0.05) out.push(peaking(BAND_FREQ.mid, MID_Q, eq.mid_db));
  if (Math.abs(eq.high_db) > 0.05) out.push(shelf(BAND_FREQ.high, eq.high_db, true));
  return out;
}

export function eqPath(eq: ChannelEq, w: number, h: number): string {
  const filters = eqFilters(eq);
  const pts: string[] = [];
  for (let i = 0; i <= 160; i++) {
    const x = (i / 160) * w;
    const f = xToFreq(x, w);
    const db = filters.reduce((sum, c) => sum + magnitudeDb(c, f), 0);
    const y = dbToY(Math.max(-EQ_DB_RANGE, Math.min(EQ_DB_RANGE, db)), h);
    pts.push(`${i === 0 ? 'M' : 'L'}${x.toFixed(1)},${y.toFixed(1)}`);
  }
  return pts.join(' ');
}

/** Caminho do espectro (área preenchida + contorno) a partir das bandas em dBFS. */
export function spectrumPaths(bands: number[], w: number, h: number): { fill: string; line: string } {
  if (bands.length === 0) return { fill: '', line: '' };
  const top = 46;
  const yOf = (db: number) => h - ((Math.max(-96, Math.min(-6, db)) + 96) / 90) * (h - top);
  const pts = bands.map((db, i) => {
    const f = F_MIN * Math.pow(F_MAX / F_MIN, (i + 0.5) / bands.length);
    return [freqToX(f, w), yOf(db)] as const;
  });
  const line = pts.map(([x, y], i) => `${i === 0 ? 'M' : 'L'}${x.toFixed(1)},${y.toFixed(1)}`).join(' ');
  const fill = `${line} L${pts[pts.length - 1][0].toFixed(1)},${h} L${pts[0][0].toFixed(1)},${h} Z`;
  return { fill, line };
}
