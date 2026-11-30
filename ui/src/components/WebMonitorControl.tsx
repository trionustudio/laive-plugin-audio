import type { WebMonitorMode, WebMonitorState } from '../hooks/useWebMonitor';

interface Props {
  monitor: WebMonitorState;
}

const MODES: { value: WebMonitorMode; label: string }[] = [
  { value: 'auto', label: 'Auto' },
  { value: 'master', label: 'ST' },
  { value: 'cue', label: 'Cue' },
];

export function WebMonitorControl({ monitor }: Props) {
  const { active, mode, volume, playingCue, unavailable, bufferMs, error, toggle, setMode, setVolume } = monitor;

  return (
    <div className="web-mon" role="group" aria-label="Retorno de áudio no fone (navegador)">
      <button
        type="button"
        className={`btn web-mon-btn ${active ? (playingCue ? 'web-mon-cue' : 'web-mon-on') : ''}`}
        aria-pressed={active}
        title={error ?? (active ? 'Desligar retorno no fone deste aparelho' : 'Ouvir retorno da mixagem neste aparelho')}
        onClick={toggle}
      >
        <span aria-hidden="true">🎧</span>
        <span>{active ? (playingCue ? 'SOLO' : 'Fone') : 'Fone'}</span>
        {active && !unavailable && bufferMs > 0 && <span className="mono micro web-mon-ms">{bufferMs}ms</span>}
      </button>

      {active && (
        <div className="web-mon-pop">
          <div className="seg web-mon-seg" role="group" aria-label="Fonte do fone">
            {MODES.map((m) => (
              <button
                key={m.value}
                type="button"
                aria-pressed={mode === m.value}
                onClick={() => setMode(m.value)}
              >
                {m.label}
              </button>
            ))}
          </div>
          {unavailable && <span className="micro" role="status">Fonte de áudio indisponível</span>}
          <input
            type="range"
            className="range web-mon-vol"
            aria-label="Volume do fone"
            min={0}
            max={1}
            step={0.02}
            value={volume}
            onChange={(e) => setVolume(Number(e.target.value))}
          />
        </div>
      )}
    </div>
  );
}
