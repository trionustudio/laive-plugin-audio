import { useRef } from 'react';
import { clamp, MAX_DB, MIN_DB, meterRatio } from '../../lib/format';

interface VFaderProps {
  value: number;
  onChange: (db: number) => void;
  /** Nível pós-fader em dBFS (medidor). */
  meterDb?: number;
  label: string;
  height?: number;
}

export function VFader({ value, onChange, meterDb = -60, label, height }: VFaderProps) {
  const ref = useRef<HTMLDivElement>(null);
  const active = useRef(false);

  const setFromPointer = (clientY: number, fine: boolean) => {
    const rect = ref.current?.getBoundingClientRect();
    if (!rect) return;
    const raw = 1 - (clientY - rect.top) / rect.height;
    const db = MIN_DB + clamp(raw, 0, 1) * (MAX_DB - MIN_DB);
    onChange(Math.round((fine ? (value + db) / 2 : db) * 2) / 2);
  };

  const pos = (value - MIN_DB) / (MAX_DB - MIN_DB);
  const unity = (0 - MIN_DB) / (MAX_DB - MIN_DB);

  return (
    <div className="fader-wrap" style={height ? { height } : undefined}>
      <div
        ref={ref}
        className="fader"
        role="slider"
        tabIndex={0}
        aria-label={label}
        aria-orientation="vertical"
        aria-valuemin={MIN_DB}
        aria-valuemax={MAX_DB}
        aria-valuenow={value}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          active.current = true;
          setFromPointer(e.clientY, e.shiftKey);
        }}
        onPointerMove={(e) => active.current && setFromPointer(e.clientY, e.shiftKey)}
        onPointerUp={() => (active.current = false)}
        onPointerCancel={() => (active.current = false)}
        onDoubleClick={() => onChange(0)}
        onKeyDown={(e) => {
          const step = e.shiftKey ? 0.5 : 2;
          if (e.key === 'ArrowUp') onChange(clamp(value + step, MIN_DB, MAX_DB));
          if (e.key === 'ArrowDown') onChange(clamp(value - step, MIN_DB, MAX_DB));
        }}
      >
        <div className="fader-fill" style={{ height: `${pos * 100}%` }} />
        <div className="fader-unity" style={{ bottom: `${unity * 100}%` }} />
        <div className="fader-thumb" style={{ bottom: `${pos * 100}%` }} />
      </div>
      <div className="vu" aria-hidden="true">
        <div className="vu-fill" style={{ ['--lvl' as string]: `${meterRatio(meterDb) * 100}%` }} />
      </div>
    </div>
  );
}
