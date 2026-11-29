// Histórico de conversas com a IA: tipos, agrupamento por data e sincronização com o servidor.

export interface ChatMsg {
  role: 'user' | 'assistant';
  content: string;
}

export interface ChatFolder {
  id: string;
  name: string;
  collapsed: boolean;
}

export interface SavedChat {
  id: string;
  title: string;
  /** null = fora de pastas (aparece no histórico por data). */
  folderId: string | null;
  createdAt: number;
  updatedAt: number;
  messages: ChatMsg[];
}

export interface ChatHistory {
  folders: ChatFolder[];
  chats: SavedChat[];
}

export const EMPTY_HISTORY: ChatHistory = { folders: [], chats: [] };

export const newId = (): string => crypto.randomUUID();

export function titleOf(text: string): string {
  const t = text.replace(/\s+/g, ' ').trim();
  if (!t) return 'Nova conversa';
  return t.length > 48 ? `${t.slice(0, 47)}…` : t;
}

const MONTHS = ['JAN', 'FEV', 'MAR', 'ABR', 'MAI', 'JUN', 'JUL', 'AGO', 'SET', 'OUT', 'NOV', 'DEZ'];

const startOfDay = (t: number): number => {
  const d = new Date(t);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
};

export interface DayGroup {
  key: string;
  label: string;
  chats: SavedChat[];
}

/** HOJE, ONTEM e depois uma seção por dia ("NOV 22"), do mais recente ao mais antigo. */
export function groupByDay(chats: SavedChat[], now: number = Date.now()): DayGroup[] {
  const today = startOfDay(now);
  const yesterdayDate = new Date(today);
  yesterdayDate.setDate(yesterdayDate.getDate() - 1);
  const yesterday = yesterdayDate.getTime();
  const thisYear = new Date(now).getFullYear();

  const byDay = new Map<number, SavedChat[]>();
  for (const c of chats) {
    const k = startOfDay(c.updatedAt);
    byDay.set(k, [...(byDay.get(k) ?? []), c]);
  }
  return [...byDay.entries()]
    .sort((a, b) => b[0] - a[0])
    .map(([k, list]) => {
      const d = new Date(k);
      const label =
        k === today
          ? 'HOJE'
          : k === yesterday
            ? 'ONTEM'
            : `${MONTHS[d.getMonth()]} ${d.getDate()}${d.getFullYear() === thisYear ? '' : ` ${d.getFullYear()}`}`;
      return { key: String(k), label, chats: [...list].sort((a, b) => b.updatedAt - a.updatedAt) };
    });
}

/** Idade curta: agora, 5m, 2h, 3d. */
export function ageLabel(ts: number, now: number = Date.now()): string {
  const s = Math.max(0, Math.floor((now - ts) / 1000));
  if (s < 60) return 'agora';
  if (s < 3600) return `${Math.floor(s / 60)}m`;
  if (s < 86_400) return `${Math.floor(s / 3600)}h`;
  return `${Math.floor(s / 86_400)}d`;
}

const MAX_BYTES = 1_800_000; // o servidor aceita até 2 MB por gravação
const MAX_CHATS = 500;

/** Cabe no limite do servidor: descarta as conversas mais antigas (fora de pastas primeiro). */
export function prune(h: ChatHistory): ChatHistory {
  let chats = h.chats;
  const encoder = new TextEncoder();
  const size = (list: SavedChat[]) => encoder.encode(JSON.stringify({ folders: h.folders, chats: list })).byteLength;
  while (chats.length > 0 && (chats.length > MAX_CHATS || size(chats) > MAX_BYTES)) {
    const oldest = [...chats].sort((a, b) => (a.folderId ? 1 : 0) - (b.folderId ? 1 : 0) || a.updatedAt - b.updatedAt)[0];
    chats = chats.filter((c) => c !== oldest);
  }
  return chats === h.chats ? h : { folders: h.folders, chats };
}

/** Aceita só o que tem a forma esperada; conversa apontando para pasta que não existe volta ao histórico. */
export function sanitize(raw: unknown): ChatHistory {
  const r = (raw ?? {}) as { folders?: unknown; chats?: unknown };
  const folders: ChatFolder[] = (Array.isArray(r.folders) ? r.folders : [])
    .filter((f): f is { id: string; name: string; collapsed?: boolean } => typeof f?.id === 'string' && typeof f?.name === 'string')
    .map((f) => ({ id: f.id, name: f.name, collapsed: !!f.collapsed }));
  const ids = new Set(folders.map((f) => f.id));
  const chats: SavedChat[] = (Array.isArray(r.chats) ? r.chats : [])
    .filter((c) => typeof c?.id === 'string' && Array.isArray(c?.messages))
    .map((c) => ({
      id: c.id as string,
      title: typeof c.title === 'string' ? c.title : 'Conversa',
      folderId: typeof c.folderId === 'string' && ids.has(c.folderId) ? c.folderId : null,
      createdAt: Number(c.createdAt) || Date.now(),
      updatedAt: Number(c.updatedAt) || Date.now(),
      messages: (c.messages as ChatMsg[]).filter((m) => (m?.role === 'user' || m?.role === 'assistant') && typeof m.content === 'string'),
    }));
  return { folders, chats };
}

type GetToken = () => Promise<string | null>;

async function headers(getToken: GetToken): Promise<Record<string, string>> {
  const token = await getToken().catch(() => null);
  return token ? { Authorization: `Bearer ${token}` } : {};
}

export interface HistorySnapshot {
  history: ChatHistory;
  revision: string | null;
}

export async function loadHistory(getToken: GetToken): Promise<HistorySnapshot | null> {
  try {
    const res = await fetch('/api/copilot/history', { cache: 'no-store', headers: await headers(getToken) });
    if (!res.ok) return null;
    const snapshot = await res.json();
    if (snapshot.revision !== null && typeof snapshot.revision !== 'string') return null;
    return { history: sanitize(snapshot), revision: snapshot.revision };
  } catch {
    return null;
  }
}

type SaveResult = { status: 'saved'; revision: string } | { status: 'conflict' | 'failed' };

export async function saveHistory(getToken: GetToken, snapshot: HistorySnapshot): Promise<SaveResult> {
  try {
    const res = await fetch('/api/copilot/history', {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json', ...(await headers(getToken)) },
      body: JSON.stringify({ revision: snapshot.revision, ...prune(snapshot.history) }),
    });
    if (res.status === 409) return { status: 'conflict' };
    if (!res.ok) return { status: 'failed' };
    const { revision } = await res.json();
    return typeof revision === 'string' ? { status: 'saved', revision } : { status: 'failed' };
  } catch {
    return { status: 'failed' };
  }
}
