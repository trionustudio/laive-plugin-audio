import { Fragment, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { createPortal } from 'react-dom';

export interface SelectOption {
  value: string;
  label: string;
  /** Cor (CSS) do marcador à esquerda, opcional. */
  dot?: string;
  /** Título de seção exibido acima da primeira opção do grupo. */
  section?: string;
  /** Opção visível mas não selecionável (recurso ainda não implementado). */
  disabled?: boolean;
}

interface Props {
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
  ariaLabel: string;
  /** field = largura total (formulários); inline = texto simples; chip = botão compacto. */
  variant?: 'field' | 'inline' | 'chip';
  /** Linha extra no fim da lista (ex.: "+ Nova cena"). */
  footer?: { label: ReactNode; onClick: () => void };
  /** Conteúdo do botão; padrão = rótulo da opção atual. */
  display?: ReactNode;
  /** Alinha a lista à direita do botão. */
  alignEnd?: boolean;
}

interface Pos {
  left: number;
  top?: number;
  bottom?: number;
  minWidth: number;
  maxHeight: number;
}

/** Lista de opções no padrão visual do app (substitui <select> nativo, com alvos de toque grandes). */
export function Select({ value, options, onChange, ariaLabel, variant = 'field', footer, display, alignEnd }: Props) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<Pos | null>(null);
  const btn = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const current = options.find((o) => o.value === value);
  const hasDots = options.some((o) => o.dot);

  useLayoutEffect(() => {
    if (!open || !btn.current) return;
    const r = btn.current.getBoundingClientRect();
    const below = window.innerHeight - r.bottom - 12;
    const above = r.top - 12;
    const up = below < 220 && above > below;
    const width = Math.max(r.width, 190);
    const left = alignEnd ? Math.max(8, r.right - width) : Math.max(8, Math.min(r.left, window.innerWidth - width - 8));
    setPos({
      left,
      minWidth: r.width,
      maxHeight: Math.min(360, up ? above : below),
      ...(up ? { bottom: window.innerHeight - r.top + 4 } : { top: r.bottom + 4 }),
    });
  }, [open, alignEnd]);

  useEffect(() => {
    if (!open) return;
    const close = (e: Event) => {
      const t = e.target as Node;
      if (!list.current?.contains(t) && !btn.current?.contains(t)) setOpen(false);
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setOpen(false);
        btn.current?.focus();
      }
    };
    const shut = () => setOpen(false);
    document.addEventListener('pointerdown', close);
    window.addEventListener('keydown', key);
    window.addEventListener('resize', shut);
    list.current?.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
    return () => {
      document.removeEventListener('pointerdown', close);
      window.removeEventListener('keydown', key);
      window.removeEventListener('resize', shut);
    };
  }, [open, pos]);

  const move = (e: React.KeyboardEvent) => {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    if (!open) return setOpen(true);
    const items = [...(list.current?.querySelectorAll<HTMLElement>('[role="option"]') ?? [])];
    const i = items.indexOf(document.activeElement as HTMLElement);
    items[Math.max(0, Math.min(items.length - 1, i + (e.key === 'ArrowDown' ? 1 : -1)))]?.focus();
  };

  return (
    <>
      <button
        ref={btn}
        type="button"
        className={`sel sel-${variant}`}
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
        onKeyDown={move}
      >
        {current?.dot && <i className="sel-dot" style={{ background: current.dot }} />}
        <span className="sel-text">{display ?? current?.label ?? '—'}</span>
        <svg width="10" height="6" viewBox="0 0 10 6" aria-hidden="true">
          <path d="m1 1 4 4 4-4" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>
      {open &&
        pos &&
        createPortal(
          <div ref={list} className="sel-list" role="listbox" aria-label={ariaLabel} style={pos} onKeyDown={move}>
            {options.map((o, i) => (
              <Fragment key={o.value}>
                {o.section && o.section !== options[i - 1]?.section && <div className="sel-section">{o.section}</div>}
              <button
                type="button"
                role="option"
                aria-selected={o.value === value}
                aria-disabled={o.disabled}
                disabled={o.disabled}
                className="sel-opt"
                onClick={() => {
                  onChange(o.value);
                  setOpen(false);
                  btn.current?.focus();
                }}
              >
                {hasDots && <i className={o.dot ? 'sel-dot' : 'sel-dot sel-dot-empty'} style={o.dot ? { background: o.dot } : undefined} />}
                <span className="sel-text">{o.label}</span>
                {o.value === value && <span className="sel-check">✓</span>}
              </button>
              </Fragment>
            ))}
            {footer && (
              <button
                type="button"
                className="sel-opt sel-footer"
                onClick={() => {
                  setOpen(false);
                  footer.onClick();
                }}
              >
                {footer.label}
              </button>
            )}
          </div>,
          document.body
        )}
    </>
  );
}
