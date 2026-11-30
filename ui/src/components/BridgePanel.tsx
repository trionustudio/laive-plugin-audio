import { useEffect, useState } from 'react';
import type { BridgeContent, BridgeRole, BridgeState, BridgeStatus, ClientCommand } from '../types/mixer';

interface Props {
  status: BridgeStatus | undefined;
  onCommand: (cmd: ClientCommand) => void;
}

const DEFAULT_PORT = 7321;
const STREAM_NAMES: Record<BridgeContent, string> = { master: 'Master ST', inputs: 'Entradas X32', cue: 'Cue Técnico' };

/** Código aleatório de 16 caracteres (sem os que se confundem na leitura: 0/O, 1/l/I). */
function generateCode(): string {
  const alphabet = 'abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789';
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return Array.from(bytes, (b) => alphabet[b % alphabet.length]).join('');
}
const MIN_CODE = 16;
const MAX_CODE = 128;

const ROLES: { value: BridgeRole; label: string; hint: string }[] = [
  { value: 'source', label: 'Fonte (junto da mesa)', hint: 'Publica o Master desta máquina na rede. Os destinos escolhem o stream pelo nome.' },
  { value: 'destination', label: 'Destino (PC do OBS / vMix)', hint: 'Escolhe um stream da lista e o entrega ao driver Laive Audio ASIO desta máquina.' },
];

const CONTENTS: { value: BridgeContent; label: string; hint: string }[] = [
  { value: 'master', label: 'Áudio final (estéreo)', hint: 'O mix pronto. O destino só entrega ao driver (OBS / vMix).' },
  { value: 'inputs', label: 'Entradas da mesa (32 canais)', hint: 'Motor remoto: a fonte só captura; o destino mixa com o motor e o painel dele.' },
  { value: 'cue', label: 'Cue / PFL (fone do técnico)', hint: 'O Solo da mesa toca na saída de áudio do destino, em baixa latência. Use com a latência do motor em 5 ms.' },
];

const STATE_TONE: Record<BridgeState, string> = {
  off: '',
  waiting: 'busy',
  streaming: 'ok',
  error: 'warn',
};

function stateText(role: BridgeRole | null, state: BridgeState, subscribed: string | null): string {
  switch (state) {
    case 'streaming':
      return role === 'source' ? 'Transmitindo' : 'Recebendo';
    case 'waiting':
      if (role === 'source') return 'Publicando · aguardando um destino';
      return subscribed ? `Aguardando "${subscribed}"` : 'Escolha um stream abaixo';
    case 'error':
      return 'Erro';
    default:
      return 'Desligado';
  }
}

const EMPTY: BridgeStatus = {
  role: null, content: 'master', state: 'off', peer: '', port: DEFAULT_PORT, error: '', loss_percent: 0, buffer_ms: 0,
  latency_ms: 0, drift_ppm: 0, packets: 0, lost: 0, underruns: 0, stream_name: '', subscribers: 0,
  streams: [], subscribed: null, paths: 0,
};

export function BridgePanel({ status, onCommand }: Props) {
  const s: BridgeStatus = { ...EMPTY, ...status };
  const running = s.role !== null && s.state !== 'off' && s.state !== 'error';
  const [role, setRole] = useState<BridgeRole>(s.role ?? 'source');
  const [content, setContent] = useState<BridgeContent>(s.role ? s.content : 'master');
  const [streamName, setStreamName] = useState(s.stream_name || STREAM_NAMES.master);
  const [peer, setPeer] = useState(s.role === 'source' ? s.peer : '');
  const [peerB, setPeerB] = useState('');
  const [port, setPort] = useState(String(s.port || DEFAULT_PORT));
  const [code, setCode] = useState('');

  // Outro cliente (celular) pode ligar ou parar a ponte: acompanha o servidor.
  useEffect(() => {
    if (s.role) {
      setRole(s.role);
      setContent(s.content);
    }
    if (s.role === 'source') {
      if (s.stream_name) setStreamName(s.stream_name);
      setPeer(s.peer);
    }
    if (s.port) setPort(String(s.port));
  }, [s.role, s.content, s.stream_name, s.peer, s.port]);

  const codeLength = Array.from(code.trim()).length;
  const portNum = Number(port);
  const portOk = Number.isInteger(portNum) && portNum >= 1024 && portNum <= 65535;
  const codeOk = codeLength >= MIN_CODE && codeLength <= MAX_CODE;
  const nameOk = role === 'destination' || (streamName.trim().length > 0 && streamName.trim().length <= 48);
  // Fonte sem código: o servidor cria um e os receptores o recebem pelo pareamento.
  const canStart = portOk && (codeOk || (role === 'source' && codeLength === 0)) && nameOk;
  const hint = ROLES.find((r) => r.value === role)?.hint;
  const contentHint = CONTENTS.find((c) => c.value === content)?.hint;
  const pickContent = (c: BridgeContent) => {
    setContent(c);
    // Troca o nome padrão junto, mas respeita um nome que o usuário digitou.
    if (Object.values(STREAM_NAMES).includes(streamName)) setStreamName(STREAM_NAMES[c]);
  };
  // O destino só lista streams do tipo que escolheu (estéreo ou 32 canais).
  const visibleStreams = s.streams.filter((st) => st.content === content);
  const showStats = s.state === 'streaming' || (s.role === 'destination' && s.packets > 0);

  const start = () =>
    onCommand({
      type: 'start_bridge',
      role,
      content,
      peer_ip: role === 'source' ? peer.trim() : '',
      peer_ip_b: role === 'source' ? peerB.trim() : '',
      port: portNum,
      code: code.trim(),
      stream_name: streamName.trim(),
    });

  const pairRequest = s.pair_request;

  return (
    <>
      <div className="field">
        Função desta máquina
        <div className="seg" role="group" aria-label="Função desta máquina">
          {ROLES.map((r) => (
            <button key={r.value} type="button" aria-pressed={role === r.value} disabled={running} onClick={() => setRole(r.value)}>
              {r.label}
            </button>
          ))}
        </div>
        <span className="micro">{hint}</span>
      </div>

      <div className="field">
        O que enviar / receber
        <div className="seg" role="group" aria-label="Conteúdo">
          {CONTENTS.map((c) => (
            <button key={c.value} type="button" aria-pressed={content === c.value} disabled={running} onClick={() => pickContent(c.value)}>
              {c.label}
            </button>
          ))}
        </div>
        <span className="micro">{contentHint}</span>
      </div>

      {role === 'source' && (
        <>
          <label className="field">
            Nome do stream
            <input className="input" value={streamName} maxLength={48} disabled={running} onChange={(e) => setStreamName(e.target.value)} />
          </label>
          <label className="field">
            IP fixo do destino (opcional)
            <input className="input" value={peer} placeholder="só se o destino não aparecer sozinho" disabled={running} inputMode="decimal" onChange={(e) => setPeer(e.target.value)} />
          </label>
          <label className="field">
            IP do destino na 2ª rede (redundância, opcional)
            <input className="input" value={peerB} placeholder="ex.: 10.0.1.20: cada pacote vai pelas duas redes" disabled={running} inputMode="decimal" onChange={(e) => setPeerB(e.target.value)} />
          </label>
        </>
      )}

      {s.role === 'source' && pairRequest && (
        <div className="field" role="alert">
          <strong>
            “{pairRequest.name}” ({pairRequest.ip}) quer receber o áudio. Aceitar este receptor?
          </strong>
          <span className="mono" style={{ fontSize: '1.8rem', letterSpacing: '0.25em' }}>{pairRequest.pin}</span>
          <span className="micro">Aceite só se o receptor mostrar exatamente este número.</span>
          <div className="row">
            <button type="button" className="btn btn-accent" onClick={() => onCommand({ type: 'pair_answer', request_id: pairRequest.request_id, accept: true })}>
              Aceitar
            </button>
            <button type="button" className="btn" onClick={() => onCommand({ type: 'pair_answer', request_id: pairRequest.request_id, accept: false })}>
              Recusar
            </button>
          </div>
        </div>
      )}

      <div className="row">
        <label className="field">
          Código da rede
          <input
            className="input"
            type="password"
            autoComplete="off"
            value={code}
            disabled={running}
            placeholder={running ? 'em uso' : role === 'source' ? 'vazio = automático (receptores pareiam com 1 clique)' : `mínimo ${MIN_CODE} caracteres`}
            onChange={(e) => setCode(e.target.value)}
          />
          {!running && (
            <button type="button" className="btn btn-ghost" onClick={() => setCode(generateCode())}>
              Gerar código
            </button>
          )}
        </label>
        <label className="field">
          Porta de áudio (UDP)
          <input className="input" value={port} disabled={running} inputMode="numeric" onChange={(e) => setPort(e.target.value)} />
        </label>
      </div>
      <span className="micro">O mesmo código em todas as máquinas Laive do local. Ele cifra o áudio: sem ele ninguém vê os streams, ouve ou injeta áudio. Anote o código ao gerar: ele não é mostrado de novo.</span>

      <div className="row">
        {running ? (
          <button type="button" className="btn" onClick={() => onCommand({ type: 'stop_bridge' })}>
            Parar Bridge
          </button>
        ) : (
          <button type="button" className="btn btn-accent" disabled={!canStart} onClick={start}>
            Iniciar Bridge
          </button>
        )}
        <span className={`status ${STATE_TONE[s.state] ? `status-${STATE_TONE[s.state]}` : ''}`} role="status">
          {stateText(s.role, s.state, s.subscribed)}
        </span>
      </div>

      {s.error && <p className="micro" role="alert">{s.error}</p>}

      {running && s.role === 'destination' && (
        <div className="field">
          Streams na rede
          {visibleStreams.length === 0 ? (
            <span className="micro">Nenhum stream encontrado. Confira se a fonte está ligada, no mesmo código e na mesma rede.</span>
          ) : (
            <ul className="stream-list">
              {visibleStreams.map((st) => {
                const on = s.subscribed === st.name;
                return (
                  <li key={st.stream_id} className={on ? 'on' : ''}>
                    <span className="stream-name">{st.name}</span>
                    <span className="micro mono">{st.channels} canais · {st.host}</span>
                    <button
                      type="button"
                      className={`btn ${on ? '' : 'btn-accent'}`}
                      onClick={() => onCommand({ type: 'set_subscription', name: on ? null : st.name })}
                    >
                      {on ? 'Parar' : 'Receber'}
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      )}

      {showStats && (
        <dl className="bridge-stats">
          <div><dt>{s.role === 'source' ? 'Destino' : 'Fonte'}</dt><dd className="mono">{s.peer || '—'}</dd></div>
          <div><dt>Redes ativas</dt><dd className="mono">{s.paths}{s.paths > 1 ? ' (redundante)' : ''}</dd></div>
          <div><dt>Perda</dt><dd className="mono">{s.loss_percent.toFixed(1)} %</dd></div>
          {s.role === 'destination' && (
            <>
              <div><dt>Latência até o driver</dt><dd className="mono">{s.latency_ms.toFixed(0)} ms</dd></div>
              <div><dt>Deriva dos relógios</dt><dd className="mono">{s.drift_ppm.toFixed(0)} ppm</dd></div>
              <div><dt>Quedas de buffer</dt><dd className="mono">{s.underruns}</dd></div>
            </>
          )}
          {s.role === 'source' && (
            <>
              <div><dt>Destinos</dt><dd className="mono">{s.subscribers}</dd></div>
              <div><dt>Buffer no destino</dt><dd className="mono">{s.buffer_ms.toFixed(0)} ms</dd></div>
            </>
          )}
          <div><dt>Pacotes</dt><dd className="mono">{s.packets.toLocaleString('pt-BR')}</dd></div>
        </dl>
      )}
    </>
  );
}
