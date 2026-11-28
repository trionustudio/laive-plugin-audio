import type { ClientCommand, ConnectionInfo } from '../types/mixer';

interface Props {
  connection: ConnectionInfo;
  os?: string;
  onCommand: (cmd: ClientCommand) => void;
}

const OBS_ASIO_URL = 'https://github.com/Andersama/obs-asio/releases';

export function ObsChecklist({ connection, os, onCommand }: Props) {
  const diag = connection.obs_diagnostics;
  const isMac = os === 'macos';
  const driverLabel = isMac ? 'Laive Audio (CoreAudio HAL)' : 'Laive Audio ASIO (Windows x64)';
  const driverOk = diag ? diag.asio_registered : connection.asio_shm_active;

  return (
    <div className="obs-check">
      <div className="row between">
        <span className="obs-check-title">Integração OBS / vMix</span>
        <button
          type="button"
          className="btn btn-ghost micro"
          onClick={() => onCommand({ type: 'refresh_diagnostics' })}
        >
          Reverificar
        </button>
      </div>

      <ul className="obs-check-list">
        <li className={driverOk ? 'ok' : 'warn'}>
          <span className="obs-dot" aria-hidden="true" />
          <div>
            <strong>{driverLabel}</strong>
            <span className="micro muted">
              {driverOk
                ? 'Registrado e pronto. Selecione-o no vMix ou no OBS.'
                : isMac
                  ? 'Instale drivers/macos-coreaudio/install-macos.sh no Mac.'
                  : 'Não registrado. Execute Registrar-Driver-ASIO-Admin.bat como administrador.'}
            </span>
          </div>
        </li>

        {!isMac && (
          <li className={diag?.obs_asio_installed ? 'ok' : diag?.virtual_cable_detected ? 'ok' : 'warn'}>
            <span className="obs-dot" aria-hidden="true" />
            <div>
              <strong>Plugin obs-asio (para OBS Studio)</strong>
              <span className="micro muted">
                {diag?.obs_asio_installed ? (
                  'Detectado no OBS Studio. Adicione uma fonte "ASIO Input Capture" → Laive Audio ASIO.'
                ) : diag?.virtual_cable_detected ? (
                  `Sem obs-asio, mas cabo virtual detectado (${diag.virtual_cable_name}). Você pode usá-lo no OBS ou instalar o obs-asio.`
                ) : (
                  <>
                    vMix lê ASIO nativo. No OBS Studio, instale o{' '}
                    <a href={OBS_ASIO_URL} target="_blank" rel="noreferrer" className="remote-url">
                      plugin obs-asio
                    </a>{' '}
                    ou use VB-Cable como saída.
                  </>
                )}
              </span>
            </div>
          </li>
        )}

        <li className={connection.asio_shm_active ? 'ok' : 'warn'}>
          <span className="obs-dot" aria-hidden="true" />
          <div>
            <strong>Memória compartilhada de áudio</strong>
            <span className="micro muted">
              {connection.asio_shm_active
                ? 'Ativa (48 kHz · Float32 · baixa latência).'
                : 'Inativa neste sistema.'}
            </span>
          </div>
        </li>
      </ul>

      <div className="row">
        <button
          type="button"
          className={`btn ${connection.test_tone ? 'btn-accent' : ''}`}
          aria-pressed={connection.test_tone}
          onClick={() => onCommand({ type: 'toggle_test_tone' })}
        >
          {connection.test_tone ? 'Parar tom 1 kHz' : 'Enviar tom de teste 1 kHz'}
        </button>
      </div>
    </div>
  );
}
