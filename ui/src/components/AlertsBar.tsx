import { useEffect, useRef, useState } from 'react';
import type { Alert } from '../types/mixer';

interface Props {
  alerts: Alert[];
  /** Foca o canal citado no alerta. */
  onSelectChannel: (index: number) => void;
}

const LABEL = { critical: 'Crítico', warn: 'Atenção', info: 'Aviso' } as const;
/** Avisos e atenções somem sozinhos; críticos ficam até fechar ou até o problema acabar. */
const AUTO_HIDE_MS = 10_000;

/** Pop-ups flutuantes dos alertas do monitor de áudio. */
export function AlertsBar({ alerts, onSelectChannel }: Props) {
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  const timers = useRef(new Map<string, number>());

  const hide = (key: string) => setHidden((h) => new Set(h).add(key));

  useEffect(() => {
    const live = new Set(alerts.map((a) => a.key));
    // O alerta acabou: esquece o "fechado" e o timer, para reaparecer se voltar.
    setHidden((h) => {
      const kept = [...h].filter((k) => live.has(k));
      return kept.length === h.size ? h : new Set(kept);
    });
    for (const [key, id] of timers.current) {
      if (!live.has(key)) {
        window.clearTimeout(id);
        timers.current.delete(key);
      }
    }
    for (const a of alerts) {
      if (a.severity !== 'critical' && !timers.current.has(a.key)) {
        timers.current.set(a.key, window.setTimeout(() => hide(a.key), AUTO_HIDE_MS));
      }
    }
  }, [alerts]);

  useEffect(() => {
    const t = timers.current;
    return () => t.forEach((id) => window.clearTimeout(id));
  }, []);

  const shown = alerts.filter((a) => !hidden.has(a.key));
  if (shown.length === 0) return null;
  return (
    <div className="alerts" aria-label="Alertas de áudio">
      {shown.map((a) => {
        const channel = a.channel ?? null;
        return (
          <div key={a.key} className={`alert alert-${a.severity}`} role={a.severity === 'critical' ? 'alert' : 'status'}>
            <div
              className={channel ? 'alert-text is-link' : 'alert-text'}
              onClick={channel ? () => onSelectChannel(channel) : undefined}
              title={channel ? `Ir para o canal ${channel}` : undefined}
            >
              <b>{LABEL[a.severity]}</b> {a.message}
            </div>
            <button type="button" className="alert-close" aria-label="Fechar aviso" onClick={() => hide(a.key)}>
              ×
            </button>
          </div>
        );
      })}
    </div>
  );
}
