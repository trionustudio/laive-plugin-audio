import { useState } from 'react';
import { colorVar, fmtDb } from '../lib/format';
import type { ClientCommand, MeterFrame, MixerState } from '../types/mixer';
import { BanksModal } from './BanksModal';
import { Modal } from './ui/Modal';
import { VFader } from './ui/VFader';

const GROUPS = 'groups';

interface Props {
  mixer: MixerState;
  meters: MeterFrame | null;
  selected: number;
  onSelect: (index: number) => void;
  onCommand: (cmd: ClientCommand) => void;
}

export function Console({ mixer, meters, selected, onSelect, onCommand }: Props) {
  const [bankId, setBankId] = useState<string>('');
  const [editingBanks, setEditingBanks] = useState(false);
  const [dialog, setDialog] = useState<
    | { kind: 'new' }
    | { kind: 'edit'; id: string; label: string }
    | { kind: 'delete'; id: string; label: string }
    | null
  >(null);
  const [text, setText] = useState('');

  // Banco escolhido que deixou de existir (excluído) cai para o primeiro.
  const current = mixer.banks.find((b) => b.id === bankId);
  const showGroups = bankId === GROUPS;
  const active = showGroups ? null : (current ?? mixer.banks[0] ?? null);
  const channels = active ? mixer.channels.filter((c) => active.channels.includes(c.index)) : [];

  const commit = () => {
    const label = text.trim();
    if (!label || !dialog) return;
    if (dialog.kind === 'new') onCommand({ type: 'create_subgroup', label });
    if (dialog.kind === 'edit') onCommand({ type: 'rename_subgroup', id: dialog.id, label });
    setDialog(null);
  };

  return (
    <section aria-label="Console de mixagem" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <div className="banks" role="group" aria-label="Bancos de canais">
        {mixer.banks.map((b) => (
          <button key={b.id} type="button" aria-pressed={active?.id === b.id} onClick={() => setBankId(b.id)}>
            {b.name}
          </button>
        ))}
        <button type="button" aria-pressed={showGroups} onClick={() => setBankId(GROUPS)}>
          Grupos
        </button>
        <button type="button" className="banks-edit" onClick={() => setEditingBanks(true)}>
          Editar bancos
        </button>
      </div>

      <div className="strips">
        {showGroups
          ? mixer.subgroups.map((g) => (
              <div className="strip" key={g.id}>
                <div className="strip-ms">
                  <button
                    type="button"
                    className="ms m"
                    aria-pressed={g.mute}
                    aria-label={`Mutar grupo ${g.label}`}
                    onClick={() => onCommand({ type: 'set_subgroup', id: g.id, fader_db: g.fader_db, mute: !g.mute })}
                  >
                    M
                  </button>
                </div>
                <VFader
                  label={`Fader do grupo ${g.label}`}
                  value={g.fader_db}
                  onChange={(db) => onCommand({ type: 'set_subgroup', id: g.id, fader_db: db, mute: g.mute })}
                />
                <span className="readout">{fmtDb(g.fader_db)}</span>
                <button
                  type="button"
                  className="strip-name"
                  title="Renomear ou excluir"
                  onClick={() => {
                    setText(g.label);
                    setDialog({ kind: 'edit', id: g.id, label: g.label });
                  }}
                >
                  <small>{mixer.channels.filter((c) => c.subgroup === g.id).length} canais</small>
                  {g.label}
                </button>
              </div>
            ))
          : channels.map((ch) => (
              <div className="strip" key={ch.index} aria-current={selected === ch.index}>
                <div className="strip-ms">
                  <button
                    type="button"
                    className="ms m"
                    aria-pressed={ch.mute}
                    aria-label={`Mutar ${ch.name}`}
                    onClick={() => onCommand({ type: 'set_channel_mute', index: ch.index, mute: !ch.mute })}
                  >
                    M
                  </button>
                  <button
                    type="button"
                    className="ms s"
                    aria-pressed={ch.solo_pfl}
                    aria-label={`Solo PFL ${ch.name}`}
                    title="PFL: vai só para o fone, nunca para a transmissão"
                    onClick={() => onCommand({ type: 'set_channel_solo', index: ch.index, solo_pfl: !ch.solo_pfl })}
                  >
                    S
                  </button>
                </div>
                <VFader
                  label={`Fader ${ch.name}`}
                  value={ch.fader_db}
                  meterDb={meters?.channels_db[ch.index - 1] ?? -60}
                  onChange={(db) => onCommand({ type: 'set_channel_fader', index: ch.index, fader_db: db })}
                />
                <span className="readout">{fmtDb(ch.fader_db)}</span>
                <button type="button" className="strip-name" onClick={() => onSelect(ch.index)} title={ch.name}>
                  <small>{String(ch.index).padStart(2, '0')}</small>
                  {ch.name}
                </button>
                <span className="strip-tag" style={{ background: colorVar(ch.color) }} />
              </div>
            ))}

        {showGroups && (
          <div className="strip-add">
            <button
              type="button"
              className="text-btn"
              onClick={() => {
                setText('');
                setDialog({ kind: 'new' });
              }}
            >
              + Grupo
            </button>
          </div>
        )}

        {(['fx1_reverb', 'fx2_delay'] as const).map((key, i) => {
          const fx = mixer[key];
          const bus = i + 1;
          const name = i ? 'delay' : 'reverb';
          const send = (patch: Partial<typeof fx>) => onCommand({ type: 'set_fx_bus', bus, ...fx, ...patch });
          return (
            <div className="strip" key={key}>
              <div className="strip-ms">
                <button type="button" className="ms m" aria-pressed={fx.mute} aria-label={`Mutar ${name}`} onClick={() => send({ mute: !fx.mute })}>
                  M
                </button>
                <button type="button" className="ms s" aria-pressed={fx.solo_pfl} aria-label={`Solo PFL ${name}`} onClick={() => send({ solo_pfl: !fx.solo_pfl })}>
                  S
                </button>
              </div>
              <VFader
                label={`Fader FX ${name}`}
                value={fx.fader_db}
                meterDb={(i ? meters?.fx2_db : meters?.fx1_db) ?? -60}
                onChange={(db) => send({ fader_db: db })}
              />
              <span className="readout">{fmtDb(fx.fader_db)}</span>
              <span className="strip-name">
                <small>FX{bus}</small>
                {i ? 'Delay' : 'Reverb'}
              </span>
              <span className="strip-tag" style={{ background: 'var(--c-mauve)' }} />
            </div>
          );
        })}
      </div>

      {editingBanks && <BanksModal mixer={mixer} onCommand={onCommand} onClose={() => setEditingBanks(false)} />}

      {dialog && dialog.kind !== 'delete' && (
        <Modal title={dialog.kind === 'new' ? 'Novo grupo' : 'Editar grupo'} onClose={() => setDialog(null)}>
          <label className="field">
            Nome
            <input
              className="input"
              autoFocus
              value={text}
              maxLength={30}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && commit()}
            />
          </label>
          <div className="row between">
            {dialog.kind === 'edit' ? (
              <button type="button" className="btn btn-danger" onClick={() => setDialog({ kind: 'delete', id: dialog.id, label: dialog.label })}>
                Excluir
              </button>
            ) : (
              <span />
            )}
            <div className="row">
              <button type="button" className="btn btn-ghost" onClick={() => setDialog(null)}>
                Cancelar
              </button>
              <button type="button" className="btn btn-accent" disabled={!text.trim()} onClick={commit}>
                Salvar
              </button>
            </div>
          </div>
        </Modal>
      )}

      {dialog?.kind === 'delete' && (
        <Modal title="Excluir grupo?" onClose={() => setDialog(null)}>
          <p style={{ margin: 0 }}>
            O grupo <b>{dialog.label}</b> será removido e seus canais ficarão sem grupo. Não dá para desfazer.
          </p>
          <div className="row" style={{ justifyContent: 'flex-end' }}>
            <button type="button" className="btn btn-ghost" onClick={() => setDialog(null)}>
              Cancelar
            </button>
            <button
              type="button"
              className="btn btn-danger"
              onClick={() => {
                onCommand({ type: 'delete_subgroup', id: dialog.id });
                setDialog(null);
              }}
            >
              Excluir
            </button>
          </div>
        </Modal>
      )}
    </section>
  );
}
