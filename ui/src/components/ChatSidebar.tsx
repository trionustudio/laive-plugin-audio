import { useEffect, useRef, useState, type DragEvent, type ReactNode } from 'react';
import { ageLabel, groupByDay, type ChatFolder, type SavedChat } from '../lib/chatStore';

/** Tipo do que se arrasta: só aceita conversas, nunca texto solto vindo de fora. */
const MIME = 'application/x-laive-chat';

interface Props {
  folders: ChatFolder[];
  chats: SavedChat[];
  activeId: string | null;
  onNew: () => void;
  onOpen: (id: string) => void;
  onDeleteChat: (id: string) => void;
  onMoveChat: (id: string, folderId: string | null) => void;
  /** Cria a pasta e devolve o id, para entrar direto em modo de renomear. */
  onCreateFolder: () => string;
  onRenameFolder: (id: string, name: string) => void;
  onDeleteFolder: (id: string) => void;
  onToggleFolder: (id: string) => void;
}

const svg = (d: ReactNode, size = 16) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {d}
  </svg>
);
const IconFolder = () => (
  <span className="icon-folder">{svg(<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Z" />)}</span>
);
const IconPlus = () => svg(<path d="M12 5v14M5 12h14" />);
const IconPencil = () => svg(<path d="M4 20h4L19 9l-4-4L4 16v4ZM13 7l4 4" />, 14);
const IconTrash = () => svg(<path d="M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3" />, 14);
const IconMore = () => svg(<path d="M5 12h.01M12 12h.01M19 12h.01" />, 16);
const IconChevron = ({ open }: { open: boolean }) => (
  <span className={open ? 'chev is-open' : 'chev'}>{svg(<path d="m9 6 6 6-6 6" />, 14)}</span>
);

function RenameInput({ initial, onDone }: { initial: string; onDone: (name: string | null) => void }) {
  const [v, setV] = useState(initial);
  const cancelled = useRef(false);
  return (
    <input
      className="folder-input"
      autoFocus
      value={v}
      maxLength={40}
      aria-label="Nome da pasta"
      onChange={(e) => setV(e.target.value)}
      onFocus={(e) => e.target.select()}
      onBlur={() => onDone(cancelled.current ? null : v.trim() || null)}
      onKeyDown={(e) => {
        if (e.key === 'Enter') e.currentTarget.blur();
        if (e.key === 'Escape') {
          cancelled.current = true;
          e.currentTarget.blur();
        }
      }}
    />
  );
}

export function ChatSidebar(p: Props) {
  const [renaming, setRenaming] = useState<string | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const [menuFor, setMenuFor] = useState<string | null>(null);
  const [closedDays, setClosedDays] = useState<Set<string>>(new Set());
  const now = Date.now();

  useEffect(() => {
    if (!menuFor) return;
    const close = () => setMenuFor(null);
    const esc = (e: KeyboardEvent) => e.key === 'Escape' && close();
    window.addEventListener('click', close);
    window.addEventListener('keydown', esc);
    return () => {
      window.removeEventListener('click', close);
      window.removeEventListener('keydown', esc);
    };
  }, [menuFor]);

  const folderIds = new Set(p.folders.map((f) => f.id));
  const loose = p.chats.filter((c) => !c.folderId || !folderIds.has(c.folderId));
  const groups = groupByDay(loose, now);

  const accepts = (e: DragEvent) => e.dataTransfer.types.includes(MIME);
  const dropProps = (target: string) => ({
    onDragOver: (e: DragEvent) => {
      if (!accepts(e)) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = 'move';
      setDropTarget(target);
    },
    onDragLeave: (e: DragEvent) => {
      if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropTarget((t) => (t === target ? null : t));
    },
    onDrop: (e: DragEvent) => {
      const id = e.dataTransfer.getData(MIME);
      setDropTarget(null);
      if (!id) return;
      e.preventDefault();
      p.onMoveChat(id, target === 'history' ? null : target);
    },
  });

  const chatRow = (c: SavedChat) => (
    <div
      key={c.id}
      className={c.id === p.activeId ? 'chat-item is-active' : 'chat-item'}
      draggable
      onDragStart={(e) => {
        e.dataTransfer.setData(MIME, c.id);
        e.dataTransfer.effectAllowed = 'move';
      }}
    >
      <button type="button" className="chat-open" aria-current={c.id === p.activeId ? 'true' : undefined} onClick={() => p.onOpen(c.id)} title={c.title}>
        <span className="chat-title">{c.title}</span>
        <span className="chat-age">{ageLabel(c.updatedAt, now)}</span>
      </button>
      <span className="row-actions">
        <button
          type="button"
          className="icon-btn"
          aria-label="Mover para uma pasta"
          aria-haspopup="menu"
          onClick={(e) => {
            e.stopPropagation();
            setMenuFor(menuFor === c.id ? null : c.id);
          }}
        >
          <IconMore />
        </button>
        <button type="button" className="icon-btn danger" aria-label="Excluir conversa" onClick={() => p.onDeleteChat(c.id)}>
          <IconTrash />
        </button>
      </span>
      {menuFor === c.id && (
        <div className="chat-menu" role="menu">
          <button type="button" role="menuitem" disabled={!c.folderId} onClick={() => p.onMoveChat(c.id, null)}>
            Histórico (sem pasta)
          </button>
          {p.folders.map((f) => (
            <button key={f.id} type="button" role="menuitem" disabled={c.folderId === f.id} onClick={() => p.onMoveChat(c.id, f.id)}>
              {f.name}
            </button>
          ))}
          {p.folders.length === 0 && <span className="chat-hint">Crie uma pasta primeiro.</span>}
        </div>
      )}
    </div>
  );

  return (
    <aside className="chat-side" aria-label="Histórico de conversas">
      <button type="button" className="chat-new" onClick={p.onNew}>
        <IconPlus /> Nova sessão
      </button>

      <div className="chat-side-scroll">
        <div className="side-head">
          <span>Pastas</span>
          <button type="button" className="icon-btn" aria-label="Nova pasta" title="Nova pasta" onClick={() => setRenaming(p.onCreateFolder())}>
            <IconPlus />
          </button>
        </div>

        {p.folders.length === 0 && <p className="chat-hint">Crie uma pasta e arraste conversas para ela.</p>}
        {p.folders.map((f) => {
          const items = p.chats.filter((c) => c.folderId === f.id).sort((a, b) => b.updatedAt - a.updatedAt);
          return (
            <div key={f.id} className={dropTarget === f.id ? 'folder is-drop' : 'folder'} {...dropProps(f.id)}>
              <div className="folder-row">
                {renaming === f.id ? (
                  <>
                    <IconFolder />
                    <RenameInput
                      initial={f.name}
                      onDone={(name) => {
                        setRenaming(null);
                        if (name) p.onRenameFolder(f.id, name);
                      }}
                    />
                  </>
                ) : (
                  <button
                    type="button"
                    className="folder-name"
                    aria-expanded={!f.collapsed}
                    onClick={() => p.onToggleFolder(f.id)}
                    onDoubleClick={() => setRenaming(f.id)}
                    title="Clique para abrir ou fechar; duplo clique para renomear"
                  >
                    <IconChevron open={!f.collapsed} />
                    <IconFolder />
                    <span className="folder-label">{f.name}</span>
                    <span className="count">{items.length}</span>
                  </button>
                )}
                <span className="row-actions">
                  <button type="button" className="icon-btn" aria-label={`Renomear a pasta ${f.name}`} onClick={() => setRenaming(f.id)}>
                    <IconPencil />
                  </button>
                  <button type="button" className="icon-btn danger" aria-label={`Excluir a pasta ${f.name}`} onClick={() => p.onDeleteFolder(f.id)}>
                    <IconTrash />
                  </button>
                </span>
              </div>
              {!f.collapsed && <div className="folder-items">{items.length > 0 ? items.map(chatRow) : <p className="chat-hint">Arraste conversas para cá.</p>}</div>}
            </div>
          );
        })}

        <div className={dropTarget === 'history' ? 'chat-history is-drop' : 'chat-history'} {...dropProps('history')}>
          {groups.length === 0 && <p className="chat-hint">Sem conversas ainda. Faça uma pergunta para começar.</p>}
          {groups.map((g) => {
            const open = !closedDays.has(g.key);
            return (
              <section key={g.key}>
                <button
                  type="button"
                  className="day-head"
                  aria-expanded={open}
                  onClick={() =>
                    setClosedDays((s) => {
                      const n = new Set(s);
                      if (n.has(g.key)) n.delete(g.key);
                      else n.add(g.key);
                      return n;
                    })
                  }
                >
                  <IconChevron open={open} />
                  {g.label}
                </button>
                {open && g.chats.map(chatRow)}
              </section>
            );
          })}
        </div>
      </div>
    </aside>
  );
}
