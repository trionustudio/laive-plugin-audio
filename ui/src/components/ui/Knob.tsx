import { useRef } from 'react';
import { clamp } from '../../lib/format';

interface KnobProps {
  label: string;
  value: number;
  min: number;
  max: number;
  /** Valor ao dar duplo-clique. */
  reset: number;
  onChange: (v: number) => void;
  display: string;
  size?: number;
  /** 'arc' = anel + ponteiro; 'solid' = disco sólido (controle principal). */
  variant?: 'arc' | 'solid';
  tone?: string;
}

const START = 135;
const SWEEP = 270;

function polar(cx: number, cy: number, r: number, deg: number): [number, number] {
  const rad = ((deg - 90) * Math.PI) / 180;
  return [cx + r * Math.cos(rad), cy + r * Math.sin(rad)];
}

function arc(cx: number, cy: number, r: number, from: number, to: number): string {
  const [x1, y1] = polar(cx, cy, r, from);
  const [x2, y2] = polar(cx, cy, r, to);
  return `M${x1.toFixed(2)},${y1.toFixed(2)} A${r},${r} 0 ${to - from > 180 ? 1 : 0} 1 ${x2.toFixed(2)},${y2.toFixed(2)}`;
}

export function Knob({
  label,
  value,
  min,
  max,
  reset,
  onChange,
  display,
  size = 44,
  variant = 'arc',
  tone = 'var(--c-coral)',
}: KnobProps) {
  const drag = useRef<{ y: number; v: number } | null>(null);
  const ratio = clamp((value - min) / (max - min), 0, 1);
  const angle = START + ratio * SWEEP;
  const c = size / 2;
  const r = c - 4;

  const onPointerDown = (e: React.PointerEvent<SVGSVGElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { y: e.clientY, v: value };
  };
  const onPointerMove = (e: React.PointerEvent<SVGSVGElement>) => {
    if (!drag.current) return;
    const perPx = (max - min) / (e.shiftKey ? 1200 : 150);
    onChange(clamp(drag.current.v + (drag.current.y - e.clientY) * perPx, min, max));
  };
  const onKey = (e: React.KeyboardEvent) => {
    const step = (max - min) / (e.shiftKey ? 200 : 40);
    if (e.key === 'ArrowUp' || e.key === 'ArrowRight') onChange(clamp(value + step, min, max));
    if (e.key === 'ArrowDown' || e.key === 'ArrowLeft') onChange(clamp(value - step, min, max));
  };

  const [px, py] = polar(c, c, r - 5, angle);

  return (
    <div className="knob">
      <svg
        width={size}
        height={size}
        viewBox={`0 0 ${size} ${size}`}
        role="slider"
        tabIndex={0}
        aria-label={label}
        aria-valuemin={min}
        aria-valuemax={max}
        aria-valuenow={Number(value.toFixed(2))}
        aria-valuetext={display}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={() => (drag.current = null)}
        onPointerCancel={() => (drag.current = null)}
        onDoubleClick={() => onChange(reset)}
        onKeyDown={onKey}
      >
        <path d={arc(c, c, r, START, START + SWEEP)} fill="none" stroke="rgba(255,255,255,0.12)" strokeWidth="3" strokeLinecap="round" />
        {ratio > 0.005 && (
          <path d={arc(c, c, r, START, angle)} fill="none" stroke={tone} strokeWidth="3" strokeLinecap="round" />
        )}
        {variant === 'solid' ? (
          <>
            <circle cx={c} cy={c} r={r - 6} fill="#6c7073" />
            <circle cx={px} cy={py} r="2.4" fill="#2a2d2f" />
          </>
        ) : (
          <>
            <circle cx={c} cy={c} r={r - 6} fill="#1b1d1f" stroke="rgba(255,255,255,0.1)" />
            <line x1={c} y1={c} x2={px} y2={py} stroke="#fff" strokeWidth="2" strokeLinecap="round" />
          </>
        )}
      </svg>
      <span className="val">{display}</span>
      <span className="knob-label">{label}</span>
    </div>
  );
}
