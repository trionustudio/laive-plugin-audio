export const MIN_DB = -60;
export const MAX_DB = 10;

export function fmtDb(db: number, digits = 1): string {
  return db <= MIN_DB + 1 ? '−∞' : db.toFixed(digits).replace('-', '−');
}

export function fmtLufs(v: number): string {
  return v <= -59 ? '−∞' : v.toFixed(1).replace('-', '−');
}

export function fmtPan(pan: number): string {
  if (Math.abs(pan) < 0.05) return 'C';
  return pan < 0 ? `L${Math.round(-pan * 100)}` : `R${Math.round(pan * 100)}`;
}

/** Mapeia dBFS (-60..0) para 0..1 para os medidores. */
export function meterRatio(db: number): number {
  return Math.max(0, Math.min(1, (db + 60) / 60));
}

export function clamp(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v));
}

/** Cores de cena/canal em tokens CSS (Slate + Ash). */
export const COLOR_VARS: Record<string, string> = {
  coral: 'var(--c-coral)',
  teal: 'var(--c-teal)',
  cyan: 'var(--c-teal)',
  amber: 'var(--c-amber)',
  yellow: 'var(--c-yellow)',
  olive: 'var(--c-olive)',
  mauve: 'var(--c-mauve)',
  blue: 'var(--c-blue)',
  red: 'var(--c-coral)',
  purple: 'var(--c-mauve)',
  green: 'var(--c-green)',
  orange: 'var(--c-coral)',
};

export const SCENE_COLORS = ['coral', 'amber', 'olive', 'teal', 'blue', 'mauve'] as const;

export function colorVar(name: string): string {
  return COLOR_VARS[name] ?? 'var(--c-teal)';
}
