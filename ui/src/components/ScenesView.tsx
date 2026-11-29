import { useEffect, useRef, useState } from 'react';
import { colorVar, SCENE_COLORS } from '../lib/format';
import type { AutomationConfig, ClientCommand, MixerState, ScenePreset, SceneScope } from '../types/mixer';
import { Modal } from './ui/Modal';
import { Switch } from './ui/Switch';

interface Props {
  mixer: MixerState;
  onCommand: (cmd: ClientCommand) => void;
}

type Dialog = { kind: 'create' } | { kind: 'delete'; scene: ScenePreset } | { kind: 'overwrite'; scene: ScenePreset } | null;

const AUTOMATION: { key: keyof Omit<AutomationConfig, 'target_lufs'>; label: string; hint: string }[] = [
  { key: 'level_assistant', label: 'Assistente de nível', hint: 'Sugere ajustes de ganho conforme o sinal.' },
  { key: 'speech_automixer', label: 'Automixer de fala', hint: 'Abre só os microfones que estão em uso.' },
  { key: 'auto_ducking', label: 'Auto-ducking', hint: 'Abaixa a banda enquanto há fala.' },
  { key: 'loudness_auto', label: 'Correção de loudness', hint: 'Mantém a transmissão no alvo de LUFS.' },
];

const SCOPE: { key: keyof SceneScope; label: string; hint: string }[] = [
  { key: 'faders', label: 'Faders', hint: 'Volume, trim e pan dos canais' },
  { key: 'mutes', label: 'Mutes', hint: 'Canais mutados' },
  { key: 'eq', label: 'EQ', hint: 'HPF e bandas' },
  { key: 'dynamics', label: 'Dinâmica', hint: 'Compressor e gate' },
  { key: 'sends', label: 'Envios e FX', hint: 'Reverb, delay e retornos' },
  { key: 'groups', label: 'Grupos', hint: 'Grupos e seus níveis' },
  { key: 'master', label: 'Master', hint: 'Fader, limiter e sincronia' },
];

const FADES = [
  { ms: 0, label: 'Instantânea' },
  { ms: 1000, label: '1 s' },
  { ms: 2000, label: '2 s' },
  { ms: 5000, label: '5 s' },
];

const fadeLabel = (ms: number) => FADES.find((f) => f.ms === ms)?.label ?? `${(ms / 1000).toFixed(1)} s`;
const partial = (s: SceneScope) => Object.values(s).some((v) => !v);

export function ScenesView({ mixer, onCommand }: Props) {
  const [selectedId, setSelectedId] = useState(mixer.active_scene_id);
  const [dialog, setDialog] = useState<Dialog>(null);
  const [newName, setNewName] = useState('');
  const [dragId, setDragId] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const a = mixer.automation;

  const selected = mixer.scenes.find((s) => s.id === selectedId) ?? mixer.scenes.find((s) => s.id === mixer.active_scene_id) ?? mixer.scenes[0];
  const isActive = selected?.id === mixer.active_scene_id;

  // Campos de texto com rascunho local; gravam ao sair do campo.
  const [name, setName] = useState(selected?.name ?? '');
  const [desc, setDesc] = useState(selected?.description ?? '');
  useEffect(() => {
    setName(selected?.name ?? '');
    setDesc(selected?.description ?? '');
  }, [selected?.id, selected?.name, selected?.description]);

  if (!selected) return <div className="view muted">Nenhuma cena.</div>;

  const saveText = () => {
    const n = name.trim();
    if (!n) return setName(selected.name);
    if (n !== selected.name || desc !== selected.description) {
      onCommand({ type: 'rename_scene', scene_id: selected.id, name: n, color: selected.color || 'coral', description: desc });
    }
  };

  const setScope = (key: keyof SceneScope, v: boolean) =>
    onCommand({ type: 'update_scene_options', scene_id: selected.id, scope: { ...selected.scope, [key]: v }, transition_ms: selected.transition_ms });
  const setFade = (ms: number) => onCommand({ type: 'update_scene_options', scene_id: selected.id, scope: selected.scope, transition_ms: ms });

  const create = () => {
    if (!newName.trim()) return;
    onCommand({ type: 'save_scene', name: newName.trim(), description: '' });
    setDialog(null);
    setNewName('');
  };

  const exportScenes = () => {
    const blob = new Blob([JSON.stringify({ app: 'laive-audio-driver', version: 1, scenes: mixer.scenes }, null, 2)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = 'cenas-laive.json';
    link.click();
    URL.revokeObjectURL(url);
  };

  const importScenes = async (file: File) => {
    try {
      const data = JSON.parse(await file.text()) as { scenes?: ScenePreset[] };
      const list = Array.isArray(data.scenes) ? data.scenes.filter((s) => s && typeof s.name === 'string' && s.automation) : [];
      if (list.length === 0) return setNotice('Arquivo sem cenas válidas.');
      onCommand({ type: 'import_scenes', scenes: list.slice(0, 64) });
      setNotice(`${list.length} cena(s) importada(s).`);
    } catch {
      setNotice('Não foi possível ler o arquivo.');
    }
  };

  const dropOn = (target: ScenePreset) => {
    if (!dragId || dragId === target.id) return;
    const from = mixer.scenes.findIndex((s) => s.id === dragId);
    const to = mixer.scenes.findIndex((s) => s.id === target.id);
    onCommand({ type: 'move_scene', scene_id: dragId, delta: to - from });
    setDragId(null);
  };

  return (
    <div className="scenes-page">
      <section className="scenes-col" aria-label="Lista de cenas">
        <div className="row between">
          <h2 className="section-title">Suas cenas · {mixer.scenes.length}</h2>
          <div className="row" style={{ gap: 6 }}>
            <button type="button" className="btn btn-ghost" title="Salvar todas as cenas em um arquivo" onClick={exportScenes}>
              Exportar
            </button>
            <button type="button" className="btn btn-ghost" title="Adicionar cenas de um arquivo exportado" onClick={() => fileRef.current?.click()}>
              Importar
            </button>
            <input
              ref={fileRef}
              type="file"
              accept="application/json,.json"
              hidden
              onChange={(e) => {
                const f = e.target.files?.[0];
                if (f) void importScenes(f);
                e.target.value = '';
              }}
            />
          </div>
        </div>
        {notice && (
          <p className="micro muted" role="status" style={{ margin: 0 }}>
            {notice}
          </p>
        )}

        <div className="scene-cards">
          {mixer.scenes.map((s, i) => {
            const active = s.id === mixer.active_scene_id;
            return (
              <div
                key={s.id}
                className="scene-card"
                data-selected={s.id === selected.id}
                data-active={active}
                draggable
                onDragStart={() => setDragId(s.id)}
                onDragOver={(e) => dragId && e.preventDefault()}
                onDrop={() => dropOn(s)}
                onDragEnd={() => setDragId(null)}
              >
                <span className="scene-grip" aria-hidden="true" title="Arraste para reordenar">
                  ⋮⋮
                </span>
                <button type="button" className="scene-card-main" onClick={() => setSelectedId(s.id)}>
                  <span className="scene-card-bar" style={{ background: colorVar(s.color) }} />
                  <span className="scene-card-text">
                    <span className="scene-card-name">
                      {s.name}
                      {active && <em className="tag tag-on">ativa</em>}
                      {active && mixer.scene_dirty && <em className="tag tag-dirty">● alterada</em>}
                    </span>
                    <span className="scene-card-meta">
                      {s.description || 'Sem descrição'}
                      <br />
                      Fade {fadeLabel(s.transition_ms)}
                      {partial(s.scope) ? ' · escopo parcial' : ''}
                    </span>
                  </span>
                </button>
                <div className="scene-card-actions">
                  <button type="button" className="icon-btn" disabled={i === 0} aria-label={`Subir ${s.name}`} onClick={() => onCommand({ type: 'move_scene', scene_id: s.id, delta: -1 })}>
                    ↑
                  </button>
                  <button type="button" className="icon-btn" disabled={i === mixer.scenes.length - 1} aria-label={`Descer ${s.name}`} onClick={() => onCommand({ type: 'move_scene', scene_id: s.id, delta: 1 })}>
                    ↓
                  </button>
                </div>
              </div>
            );
          })}
        </div>
        <button type="button" className="btn scenes-new" onClick={() => setDialog({ kind: 'create' })}>
          + Nova cena do mix atual
        </button>
      </section>

      <section className="scene-detail" aria-label={`Ajustes da cena ${selected.name}`}>
        <div className="detail-head">
          <div className="detail-title">
            <span className="dot" style={{ background: colorVar(selected.color) }} />
            <input className="input-bare" aria-label="Nome da cena" value={name} maxLength={40} onChange={(e) => setName(e.target.value)} onBlur={saveText} onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()} />
          </div>
          <button
            type="button"
            className={`btn ${isActive ? 'btn-ghost' : 'btn-accent'}`}
            disabled={isActive && !mixer.scene_dirty}
            onClick={() => onCommand({ type: 'recall_scene', scene_id: selected.id })}
          >
            {isActive ? (mixer.scene_dirty ? 'Descartar alterações' : 'Cena ativa') : 'Ativar cena'}
          </button>
        </div>

        <div className="detail-grid">
          <label className="field">
            Descrição
            <input className="input" value={desc} maxLength={200} placeholder="Para que serve esta cena" onChange={(e) => setDesc(e.target.value)} onBlur={saveText} onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()} />
          </label>
          <div className="field">
            Cor
            <div className="row">
              {SCENE_COLORS.map((c) => (
                <button
                  key={c}
                  type="button"
                  className="color-swatch"
                  aria-label={c}
                  aria-pressed={(selected.color || 'coral') === c}
                  style={{ background: colorVar(c) }}
                  onClick={() => onCommand({ type: 'rename_scene', scene_id: selected.id, name: selected.name, color: c })}
                />
              ))}
            </div>
          </div>
        </div>

        <div className="detail-block">
          <h3 className="block-title">Transição ao entrar</h3>
          <div className="seg" role="group" aria-label="Duração do fade">
            {FADES.map((f) => (
              <button key={f.ms} type="button" aria-pressed={selected.transition_ms === f.ms} onClick={() => setFade(f.ms)}>
                {f.label}
              </button>
            ))}
          </div>
          <p className="micro muted" style={{ margin: 0 }}>
            Os faders sobem e descem suavemente. Canais que serão mutados calam só no fim do fade.
          </p>
        </div>

        <div className="detail-block">
          <h3 className="block-title">O que esta cena restaura</h3>
          <div className="scope-grid">
            {SCOPE.map((s) => (
              <div className="scope-item" key={s.key}>
                <div>
                  <div>{s.label}</div>
                  <div className="micro muted">{s.hint}</div>
                </div>
                <Switch label={s.label} checked={selected.scope[s.key]} onChange={(v) => setScope(s.key, v)} />
              </div>
            ))}
          </div>
        </div>

        <div className="detail-block">
          <h3 className="block-title">Automação</h3>
          {isActive ? (
            <>
              <div className="scope-grid">
                {AUTOMATION.map((item) => (
                  <div className="scope-item" key={item.key}>
                    <div>
                      <div>{item.label}</div>
                      <div className="micro muted">{item.hint}</div>
                    </div>
                    <Switch label={item.label} checked={a[item.key]} onChange={(v) => onCommand({ type: 'set_automation', automation: { ...a, [item.key]: v } })} />
                  </div>
                ))}
              </div>
              <label className="field" style={{ maxWidth: 360 }}>
                <span className="row between">
                  <span>Alvo de loudness</span>
                  <b className="mono" style={{ color: 'var(--text)' }}>
                    {a.target_lufs.toFixed(0)} LUFS
                  </b>
                </span>
                <input className="range" type="range" min={-24} max={-9} step={1} value={a.target_lufs} onChange={(e) => onCommand({ type: 'set_automation', automation: { ...a, target_lufs: Number(e.target.value) } })} />
              </label>
              <p className="micro muted" style={{ margin: 0 }}>
                A automação é guardada ao usar “Salvar mix atual nesta cena”.
              </p>
            </>
          ) : (
            <p className="muted" style={{ margin: 0 }}>
              Ative esta cena para ajustar a automação dela.
            </p>
          )}
        </div>

        <div className="detail-foot">
          <button type="button" className="btn" title="Grava o mix atual dentro desta cena" onClick={() => setDialog({ kind: 'overwrite', scene: selected })}>
            Salvar mix atual nesta cena
          </button>
          <button type="button" className="btn btn-ghost" onClick={() => onCommand({ type: 'duplicate_scene', scene_id: selected.id })}>
            Duplicar
          </button>
          <button type="button" className="btn btn-ghost btn-danger" disabled={mixer.scenes.length <= 1} onClick={() => setDialog({ kind: 'delete', scene: selected })}>
            Excluir
          </button>
        </div>
      </section>

      {dialog?.kind === 'create' && (
        <Modal title="Nova cena a partir do mix atual" onClose={() => setDialog(null)}>
          <label className="field">
            Nome
            <input className="input" autoFocus value={newName} maxLength={40} onChange={(e) => setNewName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && create()} />
          </label>
          <div className="row" style={{ justifyContent: 'flex-end' }}>
            <button type="button" className="btn btn-ghost" onClick={() => setDialog(null)}>
              Cancelar
            </button>
            <button type="button" className="btn btn-accent" disabled={!newName.trim()} onClick={create}>
              Criar cena
            </button>
          </div>
        </Modal>
      )}

      {dialog?.kind === 'overwrite' && (
        <Modal title="Sobrescrever a cena?" onClose={() => setDialog(null)}>
          <p style={{ margin: 0 }}>
            O mix atual vai substituir o que está guardado em <b>{dialog.scene.name}</b>. Isso não pode ser desfeito.
          </p>
          <div className="row" style={{ justifyContent: 'flex-end' }}>
            <button type="button" className="btn btn-ghost" onClick={() => setDialog(null)}>
              Cancelar
            </button>
            <button
              type="button"
              className="btn btn-accent"
              onClick={() => {
                onCommand({ type: 'update_scene', scene_id: dialog.scene.id });
                setDialog(null);
              }}
            >
              Sobrescrever
            </button>
          </div>
        </Modal>
      )}

      {dialog?.kind === 'delete' && (
        <Modal title="Excluir cena?" onClose={() => setDialog(null)}>
          <p style={{ margin: 0 }}>
            A cena <b>{dialog.scene.name}</b> será removida. Essa ação não pode ser desfeita.
          </p>
          <div className="row" style={{ justifyContent: 'flex-end' }}>
            <button type="button" className="btn btn-ghost" onClick={() => setDialog(null)}>
              Cancelar
            </button>
            <button
              type="button"
              className="btn btn-danger"
              onClick={() => {
                onCommand({ type: 'delete_scene', scene_id: dialog.scene.id });
                setDialog(null);
              }}
            >
              Excluir
            </button>
          </div>
        </Modal>
      )}
    </div>
  );
}
