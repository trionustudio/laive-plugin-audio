import { useState, type ReactNode } from 'react';
import type { WebMonitorState } from '../hooks/useWebMonitor';
import { WebMonitorControl } from './WebMonitorControl';
import type { BridgeStatus, ClientCommand, HostInfo, MeterFrame, MixerState } from '../types/mixer';
import { ObsChecklist } from './ObsChecklist';
import { WindowControls, isDesktopShell, winCmd } from './WindowControls';

interface Props {
  mixer: MixerState;
  meters: MeterFrame | null;
  hostInfo: HostInfo | null;
  connected: boolean;
  monitor: WebMonitorState;
  notice: ReactNode;
  onCommand: (cmd: ClientCommand) => void;
}

const DEFAULT_PORT = 7321;
const MIN_CODE = 16;
const MAX_CODE = 128;

const EMPTY_BRIDGE: BridgeStatus = {
  role: null,
  content: 'master',
  state: 'off',
  peer: '',
  port: DEFAULT_PORT,
  error: '',
  loss_percent: 0,
  buffer_ms: 0,
  latency_ms: 0,
  drift_ppm: 0,
  packets: 0,
  lost: 0,
  underruns: 0,
  stream_name: '',
  subscribers: 0,
  streams: [],
  subscribed: null,
  paths: 0,
};

function dbToPercent(db: number): number {
  const clamped = Math.max(-60, Math.min(0, db));
  return ((clamped + 60) / 60) * 100;
}

export function ReceiverView({ mixer, meters, hostInfo, connected, monitor, notice, onCommand }: Props) {
  const c = mixer.connection;
  const b: BridgeStatus = { ...EMPTY_BRIDGE, ...c.bridge };
  const running = b.role === 'destination' && b.state !== 'off' && b.state !== 'error';
  const streaming = running && b.state === 'streaming';
  const [code, setCode] = useState('');
  const [port, setPort] = useState(String(b.port || DEFAULT_PORT));

  const codeLength = Array.from(code.trim()).length;
  const portNum = Number(port);
  const canStart = Number.isInteger(portNum) && portNum >= 1024 && portNum <= 65535 && codeLength >= MIN_CODE && codeLength <= MAX_CODE;
  const masterStreams = b.streams.filter((st) => st.content === 'master');

  const lDb = meters?.master_l_db ?? -90;
  const rDb = meters?.master_r_db ?? -90;

  const startReceiver = () =>
    onCommand({
      type: 'start_bridge',
      role: 'destination',
      content: 'master',
      peer_ip: '',
      peer_ip_b: '',
      port: portNum,
      code: code.trim(),
      stream_name: '',
    });

  return (
    <div className="rx-shell">
      <header
        className="rx-header"
        onMouseDown={
          isDesktopShell()
            ? (e) => {
                if (e.button === 0 && !(e.target as HTMLElement).closest('button,input,a')) winCmd('drag');
              }
            : undefined
        }
      >
        <div className="row">
          <div className="brand">
            <span className="brand-name">Laive</span>
            <span className="brand-sub">Receptor OBS / vMix</span>
          </div>
          <span className={`chip ${streaming ? 'chip-ok' : running ? '' : 'chip-warn'}`}>
            <span className="lead">{streaming ? 'No ar' : running ? 'Aguardando' : 'Desligado'}</span>
            {streaming && b.subscribed && (
              <>
                <span className="sep">/</span>
                {b.subscribed}
              </>
            )}
          </span>
        </div>

        <div className="row">
          <span className={`chip ${connected ? 'chip-ok' : 'chip-warn'}`}>
            {connected ? 'Motor ativo' : 'Reconectando'}
          </span>
          <button
            type="button"
            className="btn btn-ghost"
            onClick={() => onCommand({ type: 'set_machine_profile', profile: 'mixer' })}
          >
            Ir para Estação de Mixagem
          </button>
          <WindowControls />
        </div>
      </header>

      <main className="rx-body">
        {notice}
        <section className="section rx-card">
          <h2 className="section-title">Recepção da Rede Local</h2>

          {!running && (
            <div className="row">
              {b.pairing ? (
                <button type="button" className="btn" onClick={() => onCommand({ type: 'pair_search', enable: false })}>
                  Cancelar
                </button>
              ) : (
                <button type="button" className="btn btn-accent" onClick={() => onCommand({ type: 'pair_search', enable: true })}>
                  Parear com a mesa
                </button>
              )}
              <span className={`status ${b.pairing ? 'status-busy' : ''}`}>
                {b.pairing
                  ? b.pair_pin
                    ? 'Confira o número na mesa e clique em Aceitar só se for igual.'
                    : 'Procurando a mesa… abra o Bridge no PC da mixagem.'
                  : 'Sem digitar nada: aceite este receptor no PC da mixagem.'}
              </span>
              {b.pairing && b.pair_pin && (
                <span className="mono" style={{ fontSize: '1.8rem', letterSpacing: '0.25em' }}>{b.pair_pin}</span>
              )}
            </div>
          )}

          <div className="row">
            <label className="field" style={{ flex: 2 }}>
              Ou digite o código da rede (mesmo do PC de Mixagem)
              <input
                className="input"
                type="password"
                autoComplete="off"
                value={code}
                disabled={running}
                placeholder={running ? 'Conectado com código salvo' : `mínimo ${MIN_CODE} caracteres`}
                onChange={(e) => setCode(e.target.value)}
              />
            </label>
            <label className="field" style={{ flex: 1 }}>
              Porta UDP
              <input
                className="input"
                value={port}
                disabled={running}
                inputMode="numeric"
                onChange={(e) => setPort(e.target.value)}
              />
            </label>
          </div>

          <div className="row">
            {running ? (
              <button type="button" className="btn" onClick={() => onCommand({ type: 'stop_bridge' })}>
                Desconectar Receptor
              </button>
            ) : (
              <button type="button" className="btn btn-accent" disabled={!canStart} onClick={startReceiver}>
                Ativar Receptor
              </button>
            )}
            <span className={`status ${streaming ? 'status-ok' : b.state === 'error' ? 'status-warn' : running ? 'status-busy' : ''}`}>
              {streaming
                ? `Recebendo de ${b.peer}`
                : running
                  ? b.subscribed
                    ? `Procurando "${b.subscribed}"…`
                    : 'Escolha o stream abaixo'
                  : 'Informe o código da rede para conectar'}
            </span>
          </div>

          {b.error && (
            <p className="micro warn-text" role="alert">
              {b.error}
            </p>
          )}

          {running && (
            <div className="field">
              Streams disponíveis na rede
              {masterStreams.length === 0 ? (
                <span className="micro muted">
                  Nenhum stream encontrado ainda. Verifique se o PC da mixagem está com o Laive Bridge ligado e com o mesmo código.
                </span>
              ) : (
                <ul className="stream-list">
                  {masterStreams.map((st) => {
                    const active = b.subscribed === st.name;
                    return (
                      <li key={st.stream_id} className={active ? 'on' : ''}>
                        <span className="stream-name">{st.name}</span>
                        <span className="micro mono muted">{st.host}</span>
                        <button
                          type="button"
                          className={`btn ${active ? '' : 'btn-accent'}`}
                          onClick={() => onCommand({ type: 'set_subscription', name: active ? null : st.name })}
                        >
                          {active ? 'Parar' : 'Receber'}
                        </button>
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>
          )}

          <div className="row">
            <WebMonitorControl monitor={monitor} />
            <button
              type="button"
              className="btn"
              disabled={!connected || (!running && !c.recording)}
              aria-pressed={c.recording}
              onClick={() => onCommand({ type: 'toggle_recording' })}
            >
              {c.recording ? 'Finalizar WAV' : 'Gravar WAV'}
            </button>
          </div>
          {c.recording_error && <p className="micro warn-text" role="alert">{c.recording_error}</p>}
          {c.recording_file && <p className="micro muted">{c.recording_file}</p>}

          <div className="rx-meters" aria-label="Medidor estéreo de entrada">
            <div className="rx-meter-row">
              <span className="mono micro">L</span>
              <div className="rx-meter-track">
                <div className="rx-meter-fill" style={{ width: `${dbToPercent(lDb)}%` }} />
              </div>
              <span className="mono micro rx-meter-db">{lDb > -85 ? `${lDb.toFixed(1)} dB` : '—'}</span>
            </div>
            <div className="rx-meter-row">
              <span className="mono micro">R</span>
              <div className="rx-meter-track">
                <div className="rx-meter-fill" style={{ width: `${dbToPercent(rDb)}%` }} />
              </div>
              <span className="mono micro rx-meter-db">{rDb > -85 ? `${rDb.toFixed(1)} dB` : '—'}</span>
            </div>
          </div>

          {(streaming || b.packets > 0) && (
            <dl className="bridge-stats">
              <div><dt>Latência</dt><dd className="mono">{b.latency_ms.toFixed(0)} ms</dd></div>
              <div><dt>Perda</dt><dd className="mono">{b.loss_percent.toFixed(1)} %</dd></div>
              <div><dt>Redes ativas</dt><dd className="mono">{b.paths}{b.paths > 1 ? ' (redundante)' : ''}</dd></div>
              <div><dt>Quedas de buffer</dt><dd className="mono">{b.underruns}</dd></div>
            </dl>
          )}
        </section>

        <section className="section rx-card">
          <ObsChecklist connection={c} os={hostInfo?.os} onCommand={onCommand} />
        </section>
      </main>
    </div>
  );
}
