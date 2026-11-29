import { useEffect, useState } from 'react';
import { Select } from './ui/Select';
import { BridgePanel } from './BridgePanel';
import { ObsChecklist } from './ObsChecklist';
import { TRANSPORT_BRIDGE, TRANSPORT_OSC, TRANSPORT_USB } from '../types/mixer';
import type { ClientCommand, ConsoleStatus, HostInfo, MixerState } from '../types/mixer';

interface Props {
  mixer: MixerState;
  hostInfo: HostInfo | null;
  onCommand: (cmd: ClientCommand) => void;
}

const STATUS: Record<ConsoleStatus, { text: string; tone: string }> = {
  idle: { text: 'Não testada', tone: '' },
  checking: { text: 'Conectando…', tone: 'busy' },
  ok: { text: 'Conectada', tone: 'ok' },
  unreachable: { text: 'Sem resposta da mesa', tone: 'warn' },
  invalid_ip: { text: 'IP inválido', tone: 'warn' },
  not_used: { text: 'USB local: sem OSC', tone: '' },
};

/** Cabos virtuais comuns: o OBS os enxerga como microfone, sem precisar do plugin ASIO. */
const VIRTUAL_CABLE = /cable|vb-audio|voicemeeter|virtual/i;

const TRANSPORTS = [
  { value: TRANSPORT_USB, label: 'USB local (X-USB no computador da live)' },
  { value: TRANSPORT_OSC, label: 'OSC na X32 + captura L-R' },
  { value: TRANSPORT_BRIDGE, label: 'Laive Bridge (2 máquinas na rede local)' },
];

/** `navigator.clipboard` não existe em http na rede local (contexto inseguro): cai no execCommand. */
async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const ta = document.createElement('textarea');
    ta.value = text;
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand('copy');
    ta.remove();
    return ok;
  }
}

export function ConnectionView({ mixer, hostInfo, onCommand }: Props) {
  const c = mixer.connection;
  const [ip, setIp] = useState(c.console_ip);
  const [bridge, setBridge] = useState(c.bridge_mode);
  const [copied, setCopied] = useState(false);

  // Outro cliente (celular) pode mudar a configuração: acompanha o servidor.
  useEffect(() => setIp(c.console_ip), [c.console_ip]);
  useEffect(() => setBridge(c.bridge_mode), [c.bridge_mode]);

  const usesOsc = bridge === TRANSPORT_OSC;
  const usesBridge = bridge === TRANSPORT_BRIDGE;
  const checking = c.console_status === 'checking';
  // `?? 'idle'`: servidor antigo (ainda não reiniciado) não envia console_status.
  const status = STATUS[c.console_status ?? 'idle'];
  const programOutput = VIRTUAL_CABLE.test(c.output_device) || c.output_device === c.available_outputs[0];
  const delay = mixer.master.lip_sync_delay_ms;
  const remoteUrl = hostInfo?.lan_url;
  const noLan = !remoteUrl?.startsWith('https://');

  const setDevices = (input_device: string, output_device: string) =>
    onCommand({ type: 'set_audio_devices', input_device, output_device });

  const copyUrl = async () => {
    if (!remoteUrl || !(await copyText(remoteUrl))) return;
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  };

  return (
    <div className="view">
      <div className="cols">
        <section className="section">
          <h2 className="section-title">Áudio</h2>
          <label className="field">
            Entrada (mesa / interface)
            <Select ariaLabel="Entrada" value={c.input_device} onChange={(v) => setDevices(v, c.output_device)} options={c.available_inputs.map((d) => ({ value: d, label: d }))} />
            {c.input_error && <span role="status" className="micro warn-text">{c.input_error}</span>}
            {(c.input_channels ?? 0) > 0 && (
              <span className={`micro ${c.input_channels < 32 ? 'warn-text' : ''}`}>
                {c.input_channels} canais disponíveis
                {c.input_channels < 32 && ' · menos que os 32 da mesa: os demais ficam mudos. Para os 32 canais use o driver da X-USB (ASIO) ou o modo de 32 canais do Windows.'}
              </span>
            )}
          </label>
          <label className="field">
            Saída local (fone / monitor / cabo virtual)
            <Select ariaLabel="Saída" value={c.output_device} onChange={(v) => setDevices(c.input_device, v)} options={c.available_outputs.map((d) => ({ value: d, label: d }))} />
            {c.output_error && <span role="status" className="micro warn-text">{c.output_error}</span>}
            {c.available_outputs.some((d) => VIRTUAL_CABLE.test(d)) && (
              <span className="micro">Cabo virtual detectado: escolha-o aqui e, no OBS, use "Captura de entrada de áudio" nele. Funciona sem plugin ASIO.</span>
            )}
          </label>

          <div className="field">
            <span className="row between">
              <span>Fone local acompanha Solo / PFL</span>
              <button
                type="button"
                className={`btn ${(c.local_monitor_follow_solo && !programOutput) ? 'btn-accent' : ''}`}
                aria-pressed={c.local_monitor_follow_solo && !programOutput}
                disabled={programOutput}
                onClick={() =>
                  onCommand({
                    type: 'set_local_monitor_follow_solo',
                    enabled: !(c.local_monitor_follow_solo && !programOutput),
                  })
                }
              >
                {(c.local_monitor_follow_solo && !programOutput) ? 'Ativo' : 'Desligado'}
              </button>
            </span>
            <span className="micro">
              {programOutput
                ? 'A saída padrão e os cabos virtuais recebem o Master ST. Escolha um fone dedicado ou use o monitor web para ouvir o Solo/PFL.'
                : 'Ao clicar em Solo em qualquer canal, o fone local toca o Cue/PFL sem afetar o Master enviado ao OBS/vMix.'}
            </span>
          </div>

          <ObsChecklist connection={c} os={hostInfo?.os} onCommand={onCommand} />

          {c.recording_error && <p role="alert" className="micro warn-text">{c.recording_error}</p>}
          {c.recording_file && <p className="micro muted recording-file">Backup WAV: {c.recording_file}</p>}

          <div className="field">
            <span className="row between">
              <label htmlFor="engine-latency">Latência do motor de mixagem</label>
              <b className="mono value">{c.engine_block_ms ?? 20} ms</b>
            </span>
            <div className="seg" role="group" aria-label="Latência do motor">
              <button type="button" id="engine-latency" aria-pressed={(c.engine_block_ms ?? 20) > 5} onClick={() => onCommand({ type: 'set_engine_latency', low_latency: false })}>
                Transmissão (20 ms)
              </button>
              <button type="button" aria-pressed={(c.engine_block_ms ?? 20) <= 5} onClick={() => onCommand({ type: 'set_engine_latency', low_latency: true })}>
                Baixa latência (5 ms)
              </button>
            </div>
            <span className="micro">5 ms reduz o atraso do motor para monitoração, com mais uso de CPU. A saída final também depende do buffer da placa.</span>
          </div>

          <div className="field">
            <span className="row between">
              <label htmlFor="lip-sync">Delay de sincronia com o vídeo</label>
              <b className="mono value">{delay.toFixed(0)} ms</b>
            </span>
            <input
              id="lip-sync"
              className="range"
              type="range"
              min={0}
              max={300}
              step={5}
              value={delay}
              aria-valuetext={`${delay.toFixed(0)} milissegundos`}
              title="Duplo clique para zerar"
              onChange={(e) => onCommand({ type: 'set_lip_sync_delay', ms: Number(e.target.value) })}
              onDoubleClick={() => onCommand({ type: 'set_lip_sync_delay', ms: 0 })}
            />
            <span className="row between micro" aria-hidden="true">
              <span>0 ms</span>
              <span>300 ms</span>
            </span>
          </div>
        </section>

        <section className="section">
          <h2 className="section-title">Behringer X32 e rede</h2>
          <label className="field">
            Transporte
            <Select ariaLabel="Transporte" value={bridge} onChange={setBridge} options={TRANSPORTS} />
          </label>
          {usesBridge ? (
            <BridgePanel status={c.bridge} onCommand={onCommand} />
          ) : (
            <>
              <label className="field">
                IP da X32 (OSC UDP 10023)
                <input className="input" value={ip} placeholder="192.168.1.50" disabled={!usesOsc} inputMode="decimal" onChange={(e) => setIp(e.target.value)} />
                {usesOsc && <span className="micro">O OSC verifica a conexão da mesa. Selecione a entrada L/R no painel Áudio.</span>}
              </label>
              <div className="row">
                <button
                  type="button"
                  className="btn btn-accent"
                  disabled={checking}
                  onClick={() => onCommand({ type: 'connect_console', console_ip: ip.trim(), bridge_mode: bridge })}
                >
                  {checking ? 'Conectando…' : usesOsc ? 'Testar e conectar' : 'Aplicar'}
                </button>
                <span className={`status ${status.tone ? `status-${status.tone}` : ''}`} role="status">
                  {status.text}
                </span>
              </div>
            </>
          )}

          <div className="field remote">
            Perfil desta máquina
            <div className="seg" role="group" aria-label="Perfil desta máquina">
              <button
                type="button"
                aria-pressed={(c.machine_profile ?? 'mixer') === 'mixer'}
                onClick={() => onCommand({ type: 'set_machine_profile', profile: 'mixer' })}
              >
                Estação de Mixagem
              </button>
              <button
                type="button"
                aria-pressed={c.machine_profile === 'receiver'}
                onClick={() => onCommand({ type: 'set_machine_profile', profile: 'receiver' })}
              >
                Receptor OBS / vMix
              </button>
            </div>
            <span className="micro">Use "Receptor OBS / vMix" no computador dedicado à transmissão para uma tela limpa estilo DVS.</span>
          </div>

          <div className="field remote">
            Painel remoto (celular / tablet / Mac na mesma rede)
            {noLan ? (
              <span className="micro">Acesso local. Ative HTTPS e WorkOS no host para usar o painel remoto.</span>
            ) : (
              <span className="row">
                <a className="remote-url" href={remoteUrl} target="_blank" rel="noreferrer">
                  {remoteUrl}
                </a>
                <button type="button" className="btn btn-ghost" onClick={copyUrl}>
                  {copied ? 'Copiado' : 'Copiar'}
                </button>
              </span>
            )}
          </div>
        </section>
      </div>
    </div>
  );
}
