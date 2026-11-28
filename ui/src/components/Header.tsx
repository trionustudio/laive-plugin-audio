import { fmtLufs } from '../lib/format';
import type { MouseEvent, ReactNode } from 'react';
import type { WebMonitorState } from '../hooks/useWebMonitor';
import { WebMonitorControl } from './WebMonitorControl';
import { WindowControls, isDesktopShell, winCmd } from './WindowControls';
import type { MeterFrame, MixerState } from '../types/mixer';

interface Props {
  mixer: MixerState;
  meters: MeterFrame | null;
  connected: boolean;
  /** Conteúdo à esquerda (cena atual ou título da seção). */
  left: ReactNode;
  monitor: WebMonitorState;
  onToggleRecord: () => void;
}

export function Header({ mixer, meters, connected, left, monitor, onToggleRecord }: Props) {
  const c = mixer.connection;
  const rec = c.recording;
  // Neutro quando a mesa nunca foi testada ou o transporte é USB: vermelho só para falha real.
  const x32Tone = c.console_connected ? 'chip-ok' : c.console_status === 'unreachable' || c.console_status === 'invalid_ip' ? 'chip-warn' : '';

  // No app desktop (sem barra de título do SO) o header serve de área de arrastar.
  const onDrag = (e: MouseEvent) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest('button,input,select,a,[role="combobox"],[role="listbox"]')) return;
    winCmd('drag');
  };

  return (
    <header className="header" onMouseDown={isDesktopShell() ? onDrag : undefined} onDoubleClick={isDesktopShell() ? () => winCmd('max') : undefined}>
      <div className="header-left">{left}</div>

      <div className="header-right">
        <span className={`chip ${x32Tone}`} title="Mesa Behringer X32">
          <span className="lead">X32</span>
          <span className="sep">/</span>
          {(c.sample_rate_hz / 1000).toFixed(c.sample_rate_hz % 1000 ? 1 : 0)} kHz
        </span>
        <span className={`chip ${connected ? 'chip-ok' : 'chip-warn'}`} title="Conexão com o motor de áudio">
          <span className="lead">{connected ? 'Motor' : 'Reconectando'}</span>
          {connected && (
            <>
              <span className="sep">/</span>
              {c.network_quality}
            </>
          )}
        </span>
        <span className="chip" title="Loudness momentâneo / curto prazo">
          <span className="mono">{fmtLufs(meters?.loudness.momentary_lufs ?? -60)}</span>
          <span className="sep">/</span>
          <span className="mono">{fmtLufs(meters?.loudness.short_term_lufs ?? -60)}</span>
          LUFS
        </span>
        <WebMonitorControl monitor={monitor} />
        <button type="button" className={`btn ${rec ? 'btn-accent' : ''}`} aria-pressed={rec} onClick={onToggleRecord}>
          {rec ? '● Gravando' : '● Gravar'}
        </button>
      </div>
      <WindowControls />
    </header>
  );
}
