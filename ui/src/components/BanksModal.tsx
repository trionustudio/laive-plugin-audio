import { useState } from 'react';
import type { Bank, ClientCommand, MixerState } from '../types/mixer';
import { Modal } from './ui/Modal';

interface Props {
  mixer: MixerState;
  onCommand: (cmd: ClientCommand) => void;
  onClose: () => void;
}

export function BanksModal({ mixer, onCommand, onClose }: Props) {
  const [name, setName] = useState('');
  const [openId, setOpenId] = useState<string | null>(null);
  const [confirmId, setConfirmId] = useState<string | null>(null);
  const [edits, setEdits] = useState<Record<string, string>>({});

  const create = () => {
    const n = name.trim();
    if (!n) return;
    onCommand({ type: 'create_bank', name: n });
    setName('');
  };

  const commitRename = (b: Bank) => {
    const n = (edits[b.id] ?? b.name).trim();
    setEdits(({ [b.id]: _drop, ...rest }) => rest);
    if (n && n !== b.name) onCommand({ type: 'rename_bank', id: b.id, name: n });
  };

  // Cliques seguidos partem do valor local, sem esperar o eco do servidor (senão se perdem).
  const [local, setLocal] = useState<Record<string, number[]>>({});
  const chosen = (b: Bank) => local[b.id] ?? b.channels;
  const toggle = (b: Bank, index: number) => {
    const cur = chosen(b);
    const channels = cur.includes(index) ? cur.filter((c) => c !== index) : [...cur, index];
    setLocal((l) => ({ ...l, [b.id]: channels }));
    onCommand({ type: 'set_bank_channels', id: b.id, channels });
  };

  return (
    <Modal title="Bancos de canais" onClose={onClose}>
      <div className="field">
        Novo banco
        <div className="row" style={{ flexWrap: 'nowrap' }}>
          <input
            className="input"
            autoFocus
            placeholder="Ex.: Bateria, Vozes, Coral"
            value={name}
            maxLength={24}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && create()}
          />
          <button type="button" className="btn btn-accent" disabled={!name.trim()} onClick={create}>
            Criar
          </button>
        </div>
      </div>

      <hr className="hairline" />

      {mixer.banks.length === 0 && (
        <p className="muted" style={{ margin: 0 }}>
          Nenhum banco. Crie um acima e escolha quais canais ele mostra.
        </p>
      )}

      <ul className="preset-list">
        {mixer.banks.map((b, i) => (
          <li key={b.id} className="bank-item">
            <div className="bank-row">
              <input
                className="input preset-name"
                aria-label={`Nome do banco ${b.name}`}
                value={edits[b.id] ?? b.name}
                maxLength={24}
                onChange={(e) => setEdits({ ...edits, [b.id]: e.target.value })}
                onBlur={() => commitRename(b)}
                onKeyDown={(e) => e.key === 'Enter' && (e.currentTarget as HTMLInputElement).blur()}
              />
              <button type="button" className="icon-btn" aria-label="Mover para cima" disabled={i === 0} onClick={() => onCommand({ type: 'move_bank', id: b.id, delta: -1 })}>
                ↑
              </button>
              <button type="button" className="icon-btn" aria-label="Mover para baixo" disabled={i === mixer.banks.length - 1} onClick={() => onCommand({ type: 'move_bank', id: b.id, delta: 1 })}>
                ↓
              </button>
              <button type="button" className="btn btn-ghost" aria-expanded={openId === b.id} onClick={() => setOpenId(openId === b.id ? null : b.id)}>
                Canais ({chosen(b).length})
              </button>
              {confirmId === b.id ? (
                <button
                  type="button"
                  className="btn btn-danger"
                  autoFocus
                  onBlur={() => setConfirmId(null)}
                  onClick={() => {
                    onCommand({ type: 'delete_bank', id: b.id });
                    setConfirmId(null);
                  }}
                >
                  Confirmar?
                </button>
              ) : (
                <button type="button" className="btn btn-ghost btn-danger" onClick={() => setConfirmId(b.id)}>
                  Excluir
                </button>
              )}
            </div>
            {openId === b.id && (
              <div className="bank-grid" role="group" aria-label={`Canais do banco ${b.name}`}>
                {mixer.channels.map((c) => (
                  <button key={c.index} type="button" aria-pressed={chosen(b).includes(c.index)} onClick={() => toggle(b, c.index)} title={c.name}>
                    <small>{String(c.index).padStart(2, '0')}</small>
                    {c.name}
                  </button>
                ))}
              </div>
            )}
          </li>
        ))}
      </ul>

      <div className="row" style={{ justifyContent: 'flex-end' }}>
        <button type="button" className="btn btn-ghost" onClick={onClose}>
          Fechar
        </button>
      </div>
    </Modal>
  );
}
