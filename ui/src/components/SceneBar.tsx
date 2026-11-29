import { useState } from 'react';
import { colorVar } from '../lib/format';
import type { ClientCommand, MixerState } from '../types/mixer';
import { Modal } from './ui/Modal';
import { Select } from './ui/Select';

interface Props {
  mixer: MixerState;
  onCommand: (cmd: ClientCommand) => void;
}

export function SceneBar({ mixer, onCommand }: Props) {
  const [creating, setCreating] = useState(false);
  const [overwriting, setOverwriting] = useState(false);
  const [name, setName] = useState('');
  const active = mixer.scenes.find((s) => s.id === mixer.active_scene_id);
  const previous = mixer.scenes.find((s) => s.id === mixer.previous_scene_id && s.id !== mixer.active_scene_id);
  const index = mixer.scenes.findIndex((s) => s.id === mixer.active_scene_id);
  const go = (i: number) => {
    const target = mixer.scenes[i];
    if (target) onCommand({ type: 'recall_scene', scene_id: target.id });
  };

  const create = () => {
    const trimmed = name.trim();
    if (!trimmed) return;
    onCommand({ type: 'save_scene', name: trimmed, description: '' });
    setName('');
    setCreating(false);
  };

  return (
    <div className="scene-bar">
      <span className="muted scene-label">Cena</span>
      <button type="button" className="icon-btn" aria-label="Cena anterior" disabled={index <= 0} onClick={() => go(index - 1)}>
        ‹
      </button>
      <Select
        variant="chip"
        ariaLabel="Escolher cena"
        value={mixer.active_scene_id}
        options={mixer.scenes.map((sc) => ({ value: sc.id, label: sc.name, dot: colorVar(sc.color) }))}
        onChange={(id) => onCommand({ type: 'recall_scene', scene_id: id })}
        footer={{ label: '+ Nova cena do mix atual', onClick: () => setCreating(true) }}
      />
      <button type="button" className="icon-btn" aria-label="Próxima cena" disabled={index < 0 || index >= mixer.scenes.length - 1} onClick={() => go(index + 1)}>
        ›
      </button>

      {mixer.scene_dirty && (
        <>
          <span className="tag tag-dirty" title="O mix atual difere da cena salva">
            ● alterada
          </span>
          <button type="button" className="btn" onClick={() => setOverwriting(true)}>
            Salvar
          </button>
          <button type="button" className="btn btn-ghost" onClick={() => onCommand({ type: 'recall_scene', scene_id: mixer.active_scene_id })}>
            Descartar
          </button>
        </>
      )}
      {previous && !mixer.scene_dirty && (
        <button type="button" className="btn btn-ghost" title={`Voltar para ${previous.name}`} onClick={() => onCommand({ type: 'recall_scene', scene_id: previous.id })}>
          ↩ {previous.name}
        </button>
      )}

      {overwriting && active && (
        <Modal title="Sobrescrever a cena?" onClose={() => setOverwriting(false)}>
          <p style={{ margin: 0 }}>
            O mix atual vai substituir o que está guardado em <b>{active.name}</b>. Isso não pode ser desfeito.
          </p>
          <div className="row" style={{ justifyContent: 'flex-end' }}>
            <button type="button" className="btn btn-ghost" onClick={() => setOverwriting(false)}>
              Cancelar
            </button>
            <button
              type="button"
              className="btn btn-accent"
              onClick={() => {
                onCommand({ type: 'update_scene', scene_id: active.id });
                setOverwriting(false);
              }}
            >
              Sobrescrever
            </button>
          </div>
        </Modal>
      )}

      {creating && (
        <Modal title="Nova cena a partir do mix atual" onClose={() => setCreating(false)}>
          <label className="field">
            Nome da cena
            <input
              className="input"
              autoFocus
              value={name}
              maxLength={40}
              onChange={(e) => setName(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && create()}
            />
          </label>
          <div className="row" style={{ justifyContent: 'flex-end' }}>
            <button type="button" className="btn btn-ghost" onClick={() => setCreating(false)}>
              Cancelar
            </button>
            <button type="button" className="btn btn-accent" disabled={!name.trim()} onClick={create}>
              Criar cena
            </button>
          </div>
        </Modal>
      )}
    </div>
  );
}
