import { useState } from 'react';
import { clamp, colorVar, fmtDb, fmtPan } from '../lib/format';
import { CHANNEL_COLORS } from '../types/mixer';
import type { ChannelColor, ChannelState, ClientCommand, CompIntensity, MixerState } from '../types/mixer';
import { Knob } from './ui/Knob';
import { Modal } from './ui/Modal';
import { Select } from './ui/Select';

const COMP: { id: CompIntensity; label: string }[] = [
  { id: 'off', label: 'Off' },
  { id: 'soft', label: 'Suave' },
  { id: 'medium', label: 'Médio' },
  { id: 'strong', label: 'Forte' },
];

interface Props {
  mixer: MixerState;
  channel: ChannelState;
  onCommand: (cmd: ClientCommand) => void;
}

function Bar({ value, min, max }: { value: number; min: number; max: number }) {
  return (
    <span className="bar" aria-hidden="true">
      <i style={{ width: `${clamp(((value - min) / (max - min)) * 100, 0, 100)}%` }} />
    </span>
  );
}

export function ChannelParams({ mixer, channel: ch, onCommand }: Props) {
  const idx = ch.index;
  const [editing, setEditing] = useState(false);
  const [name, setName] = useState('');
  const [color, setColor] = useState<ChannelColor>(ch.color);
  const saveLabel = () => {
    onCommand({ type: 'set_channel_label', index: idx, name, color });
    setEditing(false);
  };
  const sends = (rev: number, dly: number) =>
    onCommand({ type: 'set_channel_sends', index: idx, reverb_send_db: rev, delay_send_db: dly });

  return (
    <div className="params">
      <div>
        <dl className="kv">
          <dt>Canal</dt>
          <dd>
            <button type="button" className="name-btn" title="Renomear canal e escolher cor" onClick={() => { setName(ch.name); setColor(ch.color); setEditing(true); }}>
              {String(idx).padStart(2, '0')} → {ch.name} <span aria-hidden="true">✎</span>
            </button>
          </dd>
          <dt>Grupo</dt>
          <dd>
            <Select
              variant="inline"
              ariaLabel="Grupo do canal"
              value={ch.subgroup}
              options={[{ value: '', label: 'Sem grupo' }, ...mixer.subgroups.map((g) => ({ value: g.id, label: g.label }))]}
              onChange={(v) => onCommand({ type: 'set_channel_subgroup', index: idx, subgroup: v })}
            />
          </dd>
          <dt>Fader</dt>
          <dd>
            {fmtDb(ch.fader_db)} <Bar value={ch.fader_db} min={-60} max={10} />
          </dd>
          <dt>Trim</dt>
          <dd>
            {fmtDb(ch.trim_db)} <Bar value={ch.trim_db} min={-18} max={18} />
          </dd>
        </dl>
      </div>

      <div>
        <div className="radio-list" role="group" aria-label="Compressor">
          <span className="title">Compressor</span>
          {COMP.map((c) => (
            <button
              key={c.id}
              type="button"
              aria-pressed={ch.comp === c.id}
              onClick={() => onCommand({ type: 'set_channel_comp', index: idx, comp: c.id })}
            >
              {c.label}
            </button>
          ))}
        </div>
      </div>

      <div className="ctl-row">
        <div className="ctl">
          <span className="ctl-label">Fader</span>
          <Knob label="Fader" variant="solid" size={52} value={ch.fader_db} min={-60} max={10} reset={0} display={fmtDb(ch.fader_db)} onChange={(v) => onCommand({ type: 'set_channel_fader', index: idx, fader_db: Math.round(v * 2) / 2 })} />
        </div>
        <div className="ctl">
          <span className="ctl-label">Pan</span>
          <Knob label="Pan" size={44} value={ch.pan} min={-1} max={1} reset={0} display={fmtPan(ch.pan)} onChange={(v) => onCommand({ type: 'set_channel_pan', index: idx, pan: Math.round(v * 20) / 20 })} />
        </div>
        <div className="ctl">
          <span className="ctl-label">Trim</span>
          <Knob label="Trim" size={44} value={ch.trim_db} min={-18} max={18} reset={0} display={`${fmtDb(ch.trim_db)} dB`} tone="var(--c-teal)" onChange={(v) => onCommand({ type: 'set_channel_trim', index: idx, trim_db: Math.round(v * 2) / 2 })} />
        </div>
        <div className="ctl">
          <span className="ctl-label">Reverb</span>
          <Knob label="Envio reverb" size={44} value={ch.reverb_send_db} min={-60} max={6} reset={-60} display={fmtDb(ch.reverb_send_db)} tone="var(--c-mauve)" onChange={(v) => sends(Math.round(v * 2) / 2, ch.delay_send_db)} />
        </div>
        <div className="ctl">
          <span className="ctl-label">Delay</span>
          <Knob label="Envio delay" size={44} value={ch.delay_send_db} min={-60} max={6} reset={-60} display={fmtDb(ch.delay_send_db)} tone="var(--c-blue)" onChange={(v) => sends(ch.reverb_send_db, Math.round(v * 2) / 2)} />
        </div>
        <div className="ctl">
          <span className="ctl-label">Gate</span>
          <button
            type="button"
            className="toggle-text"
            aria-pressed={ch.gate_enabled}
            style={{ marginTop: 14 }}
            onClick={() => onCommand({ type: 'set_channel_gate', index: idx, gate_enabled: !ch.gate_enabled })}
          >
            {ch.gate_enabled ? 'On' : 'Off'}
          </button>
        </div>
      </div>
      {editing && (
        <Modal title={`Canal ${String(idx).padStart(2, '0')}`} onClose={() => setEditing(false)}>
          <label className="field">
            Nome
            <input className="input" autoFocus value={name} maxLength={24} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && name.trim() && saveLabel()} />
          </label>
          <div className="field">
            Cor
            <div className="row">
              {CHANNEL_COLORS.map((c) => (
                <button key={c} type="button" className="color-swatch" aria-label={c} aria-pressed={color === c} style={{ background: colorVar(c) }} onClick={() => setColor(c)} />
              ))}
            </div>
          </div>
          <div className="row" style={{ justifyContent: 'flex-end' }}>
            <button type="button" className="btn btn-ghost" onClick={() => setEditing(false)}>
              Cancelar
            </button>
            <button type="button" className="btn btn-accent" disabled={!name.trim()} onClick={saveLabel}>
              Salvar
            </button>
          </div>
        </Modal>
      )}
    </div>
  );
}
