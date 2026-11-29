import { Children, isValidElement, useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import Markdown, { type Components } from 'react-markdown';
import remarkGfm from 'remark-gfm';
import {
  EMPTY_HISTORY,
  loadHistory,
  newId,
  saveHistory,
  titleOf,
  type ChatHistory,
  type ChatMsg,
} from '../lib/chatStore';
import { ChatSidebar } from './ChatSidebar';

const EMPTY_MSGS: ChatMsg[] = [];

const withMessages = (h: ChatHistory, id: string, messages: ChatMsg[], ts: number): ChatHistory => ({
  ...h,
  chats: h.chats.map((c) => (c.id === id ? { ...c, messages, updatedAt: ts } : c)),
});

interface Props {
  getToken: () => Promise<string | null>;
}

const SUGGESTIONS = [
  'Como está meu mix agora?',
  'Estou dentro do alvo do YouTube?',
  'Algum canal está estourando ou muito baixo?',
];

const TICK_MS = 25;
/** Quantos "passos" a digitação leva no total: ~6,5 s para qualquer tamanho de resposta. */
const TYPING_STEPS = 260;

type Tone = 'crit' | 'warn' | 'ok';

/** Marcadores de status que a IA escreve em negrito; a cor vem daqui, o texto continua dizendo o estado. */
const TONES: Record<string, Tone> = { CRÍTICO: 'crit', CRITICO: 'crit', ATENÇÃO: 'warn', ATENCAO: 'warn', OK: 'ok' };

function textOf(n: ReactNode): string {
  if (typeof n === 'string' || typeof n === 'number') return String(n);
  if (Array.isArray(n)) return n.map(textOf).join('');
  if (isValidElement(n)) return textOf((n.props as { children?: ReactNode }).children);
  return '';
}

const arrows = (s: string): ReactNode[] =>
  s.split('→').flatMap((part, i, all) => (i < all.length - 1 ? [part, <span key={i} className="ln-arrow">→</span>] : [part]));

/** Bloco de código: "#1" na cor da plataforma e setas de "de → para" destacadas. */
function CodeLines({ text }: { text: string }) {
  return (
    <>
      {text
        .replace(/\n$/, '')
        .split('\n')
        .map((line, i) => {
          const m = /^(\s*)(#\d+)(.*)$/.exec(line);
          return (
            <span key={i} className="ln">
              {m ? (
                <>
                  {m[1]}
                  <span className="ln-id">{m[2]}</span>
                  {arrows(m[3])}
                </>
              ) : (
                arrows(line)
              )}
              {'\n'}
            </span>
          );
        })}
    </>
  );
}

const MD_COMPONENTS: Components = {
  table: ({ node, ...props }) => (
    <div className="md-table">
      <table {...props} />
    </div>
  ),
  strong: ({ node, children, ...props }) => {
    const tone = TONES[textOf(children).trim().toUpperCase()];
    return tone ? (
      <strong {...props} className={`tag tag-${tone}`}>
        {children}
      </strong>
    ) : (
      <strong {...props}>{children}</strong>
    );
  },
  blockquote: ({ node, children, ...props }) => {
    const first = /^\s*(CRÍTICO|CRITICO|ATENÇÃO|ATENCAO|OK)\b/i.exec(textOf(Children.toArray(children)));
    const tone = first ? TONES[first[1].toUpperCase()] : undefined;
    return (
      <blockquote {...props} className={tone ? `callout callout-${tone}` : undefined}>
        {children}
      </blockquote>
    );
  },
  code: ({ node, className, children, ...props }) => {
    const text = textOf(children);
    const block = /language-/.test(className ?? '') || text.includes('\n');
    return block ? (
      <code {...props} className={className}>
        <CodeLines text={text} />
      </code>
    ) : (
      <code {...props} className={className}>
        {children}
      </code>
    );
  },
};

/** Resposta da IA em Markdown; quando `animate`, aparece como numa digitação (clique para mostrar tudo). */
function Reply({ text, animate, onGrow }: { text: string; animate: boolean; onGrow: () => void }) {
  const [shown, setShown] = useState(animate ? 0 : text.length);
  const [skip, setSkip] = useState(false);

  useEffect(() => {
    if (!animate || skip) {
      setShown(text.length);
      return;
    }
    const step = Math.max(3, Math.ceil(text.length / TYPING_STEPS));
    let n = 0;
    const id = window.setInterval(() => {
      n = Math.min(text.length, n + step);
      setShown(n);
      if (n >= text.length) window.clearInterval(id);
    }, TICK_MS);
    return () => window.clearInterval(id);
  }, [text, animate, skip]);

  useEffect(() => {
    if (animate) onGrow();
  }, [shown, animate, onGrow]);

  const typing = shown < text.length;
  return (
    <div
      className={`copilot-msg copilot-assistant${typing ? ' is-typing' : ''}`}
      onClick={typing ? () => setSkip(true) : undefined}
      title={typing ? 'Clique para mostrar tudo' : undefined}
    >
      <div className="md">
        <Markdown remarkPlugins={[remarkGfm]} components={MD_COMPONENTS}>
          {text.slice(0, shown)}
        </Markdown>
      </div>
    </div>
  );
}

export function CopilotView({ getToken }: Props) {
  const [history, setHistory] = useState<ChatHistory>(EMPTY_HISTORY);
  const [loaded, setLoaded] = useState(false);
  const [syncError, setSyncError] = useState<'load' | 'save' | 'conflict' | null>(null);
  const [loadAttempt, setLoadAttempt] = useState(0);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [input, setInput] = useState('');
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<{ chatId: string; msg: string } | null>(null);
  /** Resposta recém-chegada, a única que é digitada. */
  const [typing, setTyping] = useState<{ chatId: string; index: number } | null>(null);
  const [sideOpen, setSideOpen] = useState(false);
  const endRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const tokenRef = useRef(getToken);
  tokenRef.current = getToken;
  const historyRef = useRef(history);
  const savedRef = useRef(history);
  const revisionRef = useRef<string | null | undefined>(undefined);
  const syncInProgress = useRef(false);
  const conflicted = useRef(false);
  const mounted = useRef(false);

  const token = useCallback(() => tokenRef.current(), []);
  const update = (fn: (h: ChatHistory) => ChatHistory) => {
    historyRef.current = fn(historyRef.current);
    setHistory(historyRef.current);
  };

  // Somente a sessão desta conta pode ler e substituir seu histórico no host.
  useEffect(() => {
    let alive = true;
    void loadHistory(token).then((snapshot) => {
      if (!alive) return;
      if (!snapshot) {
        setSyncError('load');
        return;
      }
      historyRef.current = snapshot.history;
      savedRef.current = snapshot.history;
      revisionRef.current = snapshot.revision;
      setHistory(snapshot.history);
      setSyncError(null);
      setLoaded(true);
    });
    return () => {
      alive = false;
    };
  }, [loadAttempt, token]);

  const flush = useCallback(async () => {
    if (syncInProgress.current || conflicted.current || revisionRef.current === undefined) return;
    syncInProgress.current = true;
    try {
      while (historyRef.current !== savedRef.current) {
        const history = historyRef.current;
        const result = await saveHistory(token, { history, revision: revisionRef.current });
        if (result.status !== 'saved') {
          conflicted.current = result.status === 'conflict';
          if (mounted.current) setSyncError(conflicted.current ? 'conflict' : 'save');
          return;
        }
        revisionRef.current = result.revision;
        savedRef.current = history;
        if (mounted.current) setSyncError(null);
      }
    } finally {
      syncInProgress.current = false;
    }
  }, [token]);

  useEffect(() => {
    if (!loaded || history === savedRef.current) return;
    const t = window.setTimeout(() => void flush(), 700);
    return () => window.clearTimeout(t);
  }, [history, loaded, flush]);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      void flush();
    };
  }, [flush]);

  const exportDraft = () => {
    const url = URL.createObjectURL(new Blob([JSON.stringify(historyRef.current, null, 2)], { type: 'application/json' }));
    const link = Object.assign(document.createElement('a'), { href: url, download: 'historico-laive.json' });
    link.click();
    window.setTimeout(() => URL.revokeObjectURL(url), 0);
  };

  const chat = history.chats.find((c) => c.id === activeId) ?? null;
  const msgs = chat?.messages ?? EMPTY_MSGS;
  const busyHere = busyId !== null && busyId === activeId;
  const errorHere = error && error.chatId === activeId ? error.msg : null;

  const scrollEnd = useCallback(() => {
    endRef.current?.scrollIntoView({ block: 'end' });
  }, []);

  // Chaves de propósito: o efeito não pode devolver nada (o React trata o retorno como função de limpeza).
  useEffect(() => {
    scrollEnd();
  }, [msgs, busyHere, errorHere, activeId, scrollEnd]);

  const send = async (text: string) => {
    const content = text.trim();
    if (!content || busyId || !loaded) return;
    const now = Date.now();
    const id = chat?.id ?? newId();
    const next: ChatMsg[] = [...(chat?.messages ?? []), { role: 'user', content }];
    if (chat) {
      update((h) => withMessages(h, id, next, now));
    } else {
      update((h) => ({
        ...h,
        chats: [{ id, title: titleOf(content), folderId: null, createdAt: now, updatedAt: now, messages: next }, ...h.chats],
      }));
      setActiveId(id);
    }
    setTyping(null);
    setError(null);
    setInput('');
    setBusyId(id);
    try {
      const t = await getToken();
      const res = await fetch('/api/copilot/chat', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', ...(t ? { Authorization: `Bearer ${t}` } : {}) },
        body: JSON.stringify({ messages: next.slice(-20) }),
      });
      const data = (await res.json().catch(() => ({}))) as { reply?: string; error?: string };
      if (!res.ok || !data.reply) throw new Error(data.error ?? `Erro ${res.status}`);
      const withReply: ChatMsg[] = [...next, { role: 'assistant', content: data.reply }];
      update((h) => withMessages(h, id, withReply, Date.now()));
      setTyping({ chatId: id, index: withReply.length - 1 });
    } catch (e) {
      setError({ chatId: id, msg: e instanceof Error ? e.message : 'Falha ao falar com a IA.' });
    } finally {
      setBusyId(null);
    }
  };

  const newSession = () => {
    setActiveId(null);
    setError(null);
    setTyping(null);
    setSideOpen(false);
    inputRef.current?.focus();
  };
  const openChat = (id: string) => {
    setActiveId(id);
    setError(null);
    setTyping(null);
    setSideOpen(false);
  };
  const deleteChat = (id: string) => {
    if (!window.confirm('Excluir esta conversa?')) return;
    update((h) => ({ ...h, chats: h.chats.filter((c) => c.id !== id) }));
    if (activeId === id) setActiveId(null);
  };
  const moveChat = (id: string, folderId: string | null) =>
    update((h) => ({
      folders: folderId ? h.folders.map((f) => (f.id === folderId ? { ...f, collapsed: false } : f)) : h.folders,
      chats: h.chats.map((c) => (c.id === id ? { ...c, folderId } : c)),
    }));
  const createFolder = (): string => {
    const id = newId();
    update((h) => ({ ...h, folders: [...h.folders, { id, name: 'Nova pasta', collapsed: false }] }));
    return id;
  };
  const renameFolder = (id: string, name: string) =>
    update((h) => ({ ...h, folders: h.folders.map((f) => (f.id === id ? { ...f, name } : f)) }));
  const deleteFolder = (id: string) => {
    const f = history.folders.find((x) => x.id === id);
    if (!f || !window.confirm(`Excluir a pasta "${f.name}"? As conversas dela voltam para o histórico.`)) return;
    update((h) => ({
      folders: h.folders.filter((x) => x.id !== id),
      chats: h.chats.map((c) => (c.folderId === id ? { ...c, folderId: null } : c)),
    }));
  };
  const toggleFolder = (id: string) =>
    update((h) => ({ ...h, folders: h.folders.map((f) => (f.id === id ? { ...f, collapsed: !f.collapsed } : f)) }));

  return (
    <section className={sideOpen ? 'copilot side-open' : 'copilot'} aria-label="Assistente de mixagem">
      <ChatSidebar
        folders={history.folders}
        chats={history.chats}
        activeId={activeId}
        onNew={newSession}
        onOpen={openChat}
        onDeleteChat={deleteChat}
        onMoveChat={moveChat}
        onCreateFolder={createFolder}
        onRenameFolder={renameFolder}
        onDeleteFolder={deleteFolder}
        onToggleFolder={toggleFolder}
      />
      {sideOpen && <div className="side-scrim" onClick={() => setSideOpen(false)} />}

      <div className="copilot-main">
        <div className="copilot-bar">
          <button type="button" className="text-btn side-toggle" aria-expanded={sideOpen} onClick={() => setSideOpen((o) => !o)}>
            Histórico
          </button>
          <span className="copilot-title">{chat?.title ?? 'Nova sessão'}</span>
          {syncError === 'load' && (
            <button type="button" className="text-btn copilot-warn" onClick={() => setLoadAttempt((n) => n + 1)}>
              Falha ao carregar · Tentar novamente
            </button>
          )}
          {syncError === 'save' && (
            <button type="button" className="text-btn copilot-warn" onClick={() => void flush()}>
              Histórico não salvo · Tentar novamente
            </button>
          )}
          {syncError === 'conflict' && (
            <button type="button" className="text-btn copilot-warn" onClick={exportDraft}>
              Histórico alterado em outra sessão · Baixar rascunho
            </button>
          )}
        </div>

        <div className="copilot-log" aria-live="polite">
          {msgs.length === 0 && !busyHere && (
            <div className="copilot-empty">
              <p className="muted">
                Pergunte sobre o seu mix. A IA lê o estado do console e as medições, mas não ouve o áudio e não altera nada: ela aconselha, você aplica.
              </p>
              <div className="copilot-chips">
                {SUGGESTIONS.map((s) => (
                  <button key={s} type="button" className="text-btn" onClick={() => void send(s)} disabled={!!busyId || !loaded}>
                    {s}
                  </button>
                ))}
              </div>
            </div>
          )}
          {msgs.map((m, i) =>
            m.role === 'assistant' ? (
              <Reply
                key={`${activeId}:${i}`}
                text={m.content}
                animate={typing?.chatId === activeId && typing?.index === i}
                onGrow={scrollEnd}
              />
            ) : (
              <div key={`${activeId}:${i}`} className="copilot-msg copilot-user">
                {m.content}
              </div>
            ),
          )}
          {busyHere && (
            <div className="copilot-msg copilot-assistant" role="status" aria-label="A IA está analisando o mix">
              <span className="typing-dots" aria-hidden="true">
                <span />
                <span />
                <span />
              </span>
            </div>
          )}
          {errorHere && (
            <div className="copilot-msg copilot-error" role="alert">
              {errorHere}
            </div>
          )}
          <div ref={endRef} />
        </div>

        <form
          className="copilot-form"
          onSubmit={(e) => {
            e.preventDefault();
            void send(input);
          }}
        >
          <input
            ref={inputRef}
            value={input}
            onChange={(e) => setInput(e.target.value)}
            maxLength={4000}
            placeholder="Pergunte algo sobre o mix…"
            aria-label="Pergunta para a IA"
            disabled={!!busyId || !loaded}
          />
          <button type="submit" className="text-btn" disabled={!!busyId || !loaded || !input.trim()}>
            Enviar
          </button>
        </form>
      </div>
    </section>
  );
}
