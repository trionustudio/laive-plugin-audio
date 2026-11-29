import type { ReactNode } from 'react';
import type { MainTab } from '../types/mixer';

const ico = (d: ReactNode) => (
  <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {d}
  </svg>
);

const ITEMS: { id: MainTab; label: string; icon: ReactNode; bottom?: boolean }[] = [
  { id: 'mixer', label: 'Mixer', icon: ico(<path d="M5 4v16M12 4v16M19 4v16M3 9h4M10 15h4M17 8h4" />) },
  { id: 'scenes', label: 'Cenas', icon: ico(<path d="M12 3 3 8l9 5 9-5-9-5ZM3 13l9 5 9-5" />) },
  { id: 'assistant', label: 'IA', icon: ico(<path d="M5 5h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-7l-5 4v-4H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2ZM8 11h.01M12 11h.01M16 11h.01" />) },
  { id: 'connection', label: 'Conexão', icon: ico(<path d="M9 3v5M15 3v5M7 8h10v4a5 5 0 0 1-10 0V8ZM12 17v4" />) },
  { id: 'account', label: 'Conta', bottom: true, icon: ico(<path d="M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8ZM4 21a8 8 0 0 1 16 0" />) },
];

interface Props {
  tab: MainTab;
  onTab: (t: MainTab) => void;
}

export function Sidebar({ tab, onTab }: Props) {
  return (
    <nav className="sidebar" aria-label="Seções">
      <div className="side-logo" aria-label="Laive Audio Driver" title="Laive Audio Driver">
        L
      </div>
      {ITEMS.map((it) => (
        <button
          key={it.id}
          type="button"
          className={it.bottom ? 'side-item bottom' : 'side-item'}
          aria-current={tab === it.id ? 'page' : undefined}
          onClick={() => onTab(it.id)}
        >
          {it.icon}
          <span>{it.label}</span>
        </button>
      ))}
    </nav>
  );
}
