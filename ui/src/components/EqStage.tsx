import { useEffect, useRef, useState } from 'react';
import { BAND_FREQ, EQ_DB_RANGE, dbToY, eqPath, freqToX, spectrumPaths, xToFreq, yToDb } from '../lib/eq';
import { clamp, colorVar, fmtDb } from '../lib/format';
import type { ChannelEq, ChannelState, ClientCommand, EqUserPreset } from '../types/mixer';
import { Knob } from './ui/Knob';
import { EqPresetsModal } from './EqPresetsModal';
import { Select } from './ui/Select';

const W = 1000;
const FREQ_LABELS = [50, 100, 200, 500, 1000, 2000, 5000, 10000];
const DB_LABELS = [-12, -6, 0, 6, 12];

type Band = 'hpf' | 'low' | 'mid' | 'high';
const NODE_COLOR: Record<Band, string> = {
  hpf: '#e0629a',
  low: '#46c28a',
  mid: '#8b6fe0',
  high: '#4f8fe8',
};
const BAND_NAME: Record<Band, string> = { hpf: 'HPF', low: 'Grave', mid: 'Médio', high: 'Agudo' };

interface EqStageProps {
  channel: ChannelState;
  spectrum: number[];
  userPresets: EqUserPreset[];
  onCommand: (cmd: ClientCommand) => void;
}

export function EqStage({ channel, spectrum, userPresets, onCommand }: EqStageProps) {
  const svgRef = useRef<SVGSVGElement>(null);
  const dragging = useRef<Band | null>(null);
  const [active, setActive] = useState<Band | null>(null);
  const [managing, setManaging] = useState(false);
  // Altura do viewBox acompanha o espaço disponível, sem distorcer nós nem textos.
  const [H, setH] = useState(340);
  useEffect(() => {
    const el = svgRef.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => {
      const { width, height } = e.contentRect;
      if (width > 0 && height > 0) setH(Math.max(160, Math.round((W * height) / width)));
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const spec = spectrumPaths(spectrum, W, H);
  const eq = channel.eq;
  const idx = channel.index;

  const send = (next: Partial<ChannelEq>) =>
    onCommand({
      type: 'set_channel_eq',
      index: idx,
      eq: { ...eq, enabled: true, user_preset: '', ...next },
    });

  const toSvg = (e: { clientX: number; clientY: number }) => {
    const rect = svgRef.current!.getBoundingClientRect();
    return { x: ((e.clientX - rect.left) / rect.width) * W, y: ((e.clientY - rect.top) / rect.height) * H };
  };

  const nodes: { band: Band; x: number; y: number }[] = [
    { band: 'hpf', x: freqToX(eq.hpf_hz > 0 ? eq.hpf_hz : 20, W), y: dbToY(0, H) },
    { band: 'low', x: freqToX(BAND_FREQ.low, W), y: dbToY(eq.low_db, H) },
    { band: 'mid', x: freqToX(BAND_FREQ.mid, W), y: dbToY(eq.mid_db, H) },
    { band: 'high', x: freqToX(BAND_FREQ.high, W), y: dbToY(eq.high_db, H) },
  ];

  const move = (e: { clientX: number; clientY: number }) => {
    const band = dragging.current;
    if (!band) return;
    const { x, y } = toSvg(e);
    if (band === 'hpf') {
      const f = clamp(xToFreq(clamp(x, 0, W), W), 20, 400);
      send({ hpf_hz: f < 24 ? 0 : Math.round(f), preset: 'flat' });
    } else {
      const db = Math.round(clamp(yToDb(y, H), -EQ_DB_RANGE, EQ_DB_RANGE) * 2) / 2;
      send({ [`${band}_db`]: db, preset: 'flat' } as Partial<ChannelEq>);
    }
  };

  // Toque em qualquer ponto do gráfico pega o ponto mais próximo (alvo grande para touch).
  const nearest = (e: { clientX: number; clientY: number }): Band => {
    const { x, y } = toSvg(e);
    let best: Band = 'mid';
    let d = Infinity;
    for (const n of nodes) {
      const dist = Math.abs(n.x - x) + 0.35 * Math.abs(n.y - y);
      if (dist < d) {
        d = dist;
        best = n.band;
      }
    }
    return best;
  };

  const resetBand = (band: Band) =>
    send(band === 'hpf' ? { hpf_hz: 0 } : ({ [`${band}_db`]: 0 } as Partial<ChannelEq>));

  const end = () => {
    dragging.current = null;
    setActive(null);
  };

  const applyPreset = (id: string) => {
    const u = userPresets.find((x) => x.id === id);
    if (u) send({ preset: 'flat', user_preset: u.id, hpf_hz: u.hpf_hz, low_db: u.low_db, mid_db: u.mid_db, high_db: u.high_db });
  };
  const known = userPresets.some((u) => u.id === eq.user_preset);

  const valueText = (band: Band) =>
    band === 'hpf' ? (eq.hpf_hz > 0 ? `${eq.hpf_hz} Hz` : 'off') : `${fmtDb(eq[`${band}_db` as 'low_db'])} dB`;

  return (
    <section className={`stage ${eq.enabled ? '' : 'eq-off'}`} aria-label={`Equalizador do canal ${channel.name}`}>
      <div className="stage-head">
        <div className="stage-title">
          <span className="n">{String(idx).padStart(2, '0')}</span>
          <span style={{ color: colorVar(channel.color) }}>{channel.name}</span>
        </div>
        <div className="row">
          <Select
            variant="chip"
            alignEnd
            ariaLabel="Preset de EQ"
            value={known ? eq.user_preset : ''}
            display={known ? undefined : 'Personalizado'}
            options={userPresets.map((u) => ({ value: u.id, label: u.name }))}
            onChange={applyPreset}
            footer={{ label: 'Gerenciar presets…', onClick: () => setManaging(true) }}
          />
          <button
            type="button"
            className={`btn ${eq.enabled ? 'btn-accent' : 'btn-ghost'}`}
            aria-pressed={eq.enabled}
            onClick={() => onCommand({ type: 'set_channel_eq', index: idx, eq: { ...eq, enabled: !eq.enabled } })}
          >
            EQ {eq.enabled ? 'on' : 'off'}
          </button>
        </div>
      </div>

      <div className="stage-body">
        <svg
          ref={svgRef}
          viewBox={`0 0 ${W} ${H}`}
          onPointerDown={(e) => {
            e.currentTarget.setPointerCapture(e.pointerId);
            const band = nearest(e);
            dragging.current = band;
            setActive(band);
            move(e);
          }}
          onPointerMove={move}
          onPointerUp={end}
          onPointerCancel={end}
          onDoubleClick={(e) => resetBand(nearest(e))}
          role="img"
          aria-label="Curva de resposta do EQ. Arraste os pontos; toque duplo zera o ponto mais próximo."
        >
          {FREQ_LABELS.map((f) => (
            <g key={f}>
              <line className="stage-grid" x1={freqToX(f, W)} x2={freqToX(f, W)} y1={30} y2={H} />
              <text className="stage-axis" x={freqToX(f, W)} y={20} textAnchor="middle">
                {f >= 1000 ? `${f / 1000}K` : f}
              </text>
            </g>
          ))}
          {DB_LABELS.filter((d) => d !== 0).map((d) => (
            <g key={d}>
              <line className="stage-grid" x1={0} x2={W} y1={dbToY(d, H)} y2={dbToY(d, H)} />
              <text className="stage-axis" x={8} y={dbToY(d, H) - 4}>
                {d > 0 ? `+${d}` : d}
              </text>
            </g>
          ))}
          {spec.fill && (
            <g aria-hidden="true">
              <path className="spec-fill" d={spec.fill} />
              <path className="spec-line" d={spec.line} />
            </g>
          )}
          <line className="stage-zero" x1={0} x2={W} y1={dbToY(0, H)} y2={dbToY(0, H)} />
          <path className="eq-curve" d={eqPath(eq, W, H)} />
          {nodes.map((n) => {
            const on = active === n.band;
            return (
              <g
                key={n.band}
                className="eq-node"
                onPointerEnter={() => !dragging.current && setActive(n.band)}
                onPointerLeave={() => !dragging.current && setActive(null)}
              >
                <circle cx={n.x} cy={n.y} r={34} fill="transparent" />
                {on && <circle cx={n.x} cy={n.y} r={22} fill={NODE_COLOR[n.band]} opacity={0.18} />}
                <circle className="ring" cx={n.x} cy={n.y} r={on ? 12 : 10} stroke={NODE_COLOR[n.band]} />
                <text className="node-tag" x={n.x} y={n.y + (n.band !== 'hpf' && n.y > 50 ? -22 : 32)} textAnchor="middle" opacity={on ? 1 : 0.65}>
                  {BAND_NAME[n.band]}
                  {on ? ` · ${valueText(n.band)}` : ''}
                </text>
              </g>
            );
          })}
        </svg>

        <div className="eq-panel" role="group" aria-label="Parâmetros do EQ">
          <Knob size={52} label="HPF" value={eq.hpf_hz} min={0} max={400} reset={0} display={valueText('hpf')} tone={NODE_COLOR.hpf} onChange={(v) => send({ hpf_hz: Math.round(v), preset: 'flat' })} />
          <Knob size={52} label="Grave" value={eq.low_db} min={-EQ_DB_RANGE} max={EQ_DB_RANGE} reset={0} display={valueText('low')} tone={NODE_COLOR.low} onChange={(v) => send({ low_db: Math.round(v * 2) / 2, preset: 'flat' })} />
          <Knob size={52} label="Médio" value={eq.mid_db} min={-EQ_DB_RANGE} max={EQ_DB_RANGE} reset={0} display={valueText('mid')} tone={NODE_COLOR.mid} onChange={(v) => send({ mid_db: Math.round(v * 2) / 2, preset: 'flat' })} />
          <Knob size={52} label="Agudo" value={eq.high_db} min={-EQ_DB_RANGE} max={EQ_DB_RANGE} reset={0} display={valueText('high')} tone={NODE_COLOR.high} onChange={(v) => send({ high_db: Math.round(v * 2) / 2, preset: 'flat' })} />
        </div>
      </div>

      {managing && (
        <EqPresetsModal presets={userPresets} current={eq} channelName={channel.name} onCommand={onCommand} onClose={() => setManaging(false)} />
      )}
    </section>
  );
}
