import { useState } from 'react';
import type { ChannelEq, ClientCommand, EqUserPreset } from '../types/mixer';
import { Modal } from './ui/Modal';

interface Props {
  presets: EqUserPreset[];
  /** EQ atual do canal em foco: é o que "Salvar" e "Atualizar" gravam. */
  current: ChannelEq;
  channelName: string;
  onCommand: (cmd: ClientCommand) => void;
  onClose: () => void;
}

const values = (e: ChannelEq | EqUserPreset) => ({
  hpf_hz: e.hpf_hz,
  low_db: e.low_db,
  mid_db: e.mid_db,
  high_db: e.high_db,
});

const summary = (p: EqUserPreset) =>
  `HPF ${p.hpf_hz > 0 ? `${Math.round(p.hpf_hz)} Hz` : 'off'} · ${p.low_db} / ${p.mid_db} / ${p.high_db} dB`;

export function EqPresetsModal({ presets, current, channelName, onCommand, onClose }: Props) {
  const [name, setName] = useState('');
  const [confirmId, setConfirmId] = useState<string | null>(null);
  const [edits, setEdits] = useState<Record<string, string>>({});

  const create = () => {
    const n = name.trim();
    if (!n) return;
    onCommand({ type: 'save_eq_preset', name: n, ...values(current) });
    setName('');
  };

  const commitRename = (p: EqUserPreset) => {
    const n = (edits[p.id] ?? p.name).trim();
    setEdits(({ [p.id]: _drop, ...rest }) => rest);
    if (n && n !== p.name) onCommand({ type: 'rename_eq_preset', id: p.id, name: n });
  };

  return (
    <Modal title="Presets de EQ" onClose={onClose}>
      <div className="field">
        Salvar o EQ atual de <b style={{ color: 'var(--text)' }}>{channelName}</b> como novo preset
        <div className="row" style={{ flexWrap: 'nowrap' }}>
          <input
            className="input"
            autoFocus
            placeholder="Nome do preset"
            value={name}
            maxLength={40}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && create()}
          />
          <button type="button" className="btn btn-accent" disabled={!name.trim()} onClick={create}>
            Salvar
          </button>
        </div>
      </div>

      <hr className="hairline" />

      {presets.length === 0 ? (
        <p className="muted" style={{ margin: 0 }}>
          Nenhum preset. Ajuste o EQ do canal, dê um nome acima e salve.
        </p>
      ) : (
        <ul className="preset-list">
          {presets.map((p) => (
            <li key={p.id}>
              <div className="preset-main">
                <input
                  className="input preset-name"
                  aria-label={`Nome do preset ${p.name}`}
                  value={edits[p.id] ?? p.name}
                  maxLength={40}
                  onChange={(e) => setEdits({ ...edits, [p.id]: e.target.value })}
                  onBlur={() => commitRename(p)}
                  onKeyDown={(e) => e.key === 'Enter' && (e.currentTarget as HTMLInputElement).blur()}
                />
                <span className="micro muted mono">{summary(p)}</span>
              </div>
              <button
                type="button"
                className="btn btn-ghost"
                title={`Sobrescrever com o EQ atual de ${channelName}`}
                onClick={() => onCommand({ type: 'update_eq_preset', id: p.id, ...values(current) })}
              >
                Atualizar
              </button>
              {confirmId === p.id ? (
                <button
                  type="button"
                  className="btn btn-danger"
                  onClick={() => {
                    onCommand({ type: 'delete_eq_preset', id: p.id });
                    setConfirmId(null);
                  }}
                  onBlur={() => setConfirmId(null)}
                  autoFocus
                >
                  Confirmar?
                </button>
              ) : (
                <button type="button" className="btn btn-ghost btn-danger" onClick={() => setConfirmId(p.id)}>
                  Excluir
                </button>
              )}
            </li>
          ))}
        </ul>
      )}

      <div className="row" style={{ justifyContent: 'flex-end' }}>
        <button type="button" className="btn btn-ghost" onClick={onClose}>
          Fechar
        </button>
      </div>
    </Modal>
  );
}
