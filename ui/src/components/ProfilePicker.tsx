import type { MachineProfile } from '../types/mixer';
import { WindowControls } from './WindowControls';

interface Props {
  onSelect: (profile: MachineProfile) => void;
}

export function ProfilePicker({ onSelect }: Props) {
  return (
    <main className="picker-shell">
      <div className="picker-topbar">
        <WindowControls />
      </div>
      <div className="picker-card">
        <div className="brand">
          <span className="brand-name">Laive</span>
          <span className="brand-sub">Audio Driver</span>
        </div>
        <h1 className="picker-title">Qual é a função deste computador?</h1>
        <p className="muted picker-desc">
          Escolha o perfil operacional desta máquina. Você pode alterar depois na aba <strong>Conexão</strong>.
        </p>

        <div className="picker-grid">
          <button type="button" className="picker-option" onClick={() => onSelect('mixer')}>
            <span className="picker-badge">Técnico de Som</span>
            <strong>Estação de Mixagem</strong>
            <span className="micro muted">
              Conecta à Behringer X32 (USB ou rede), mixa os 32 canais com EQ/FX/Cenas, libera controle via tablet/Mac e publica o áudio final na rede.
            </span>
          </button>

          <button type="button" className="picker-option" onClick={() => onSelect('receiver')}>
            <span className="picker-badge picker-badge-rx">OBS / vMix</span>
            <strong>Receptor de Transmissão</strong>
            <span className="micro muted">
              Interface limpa estilo Dante Virtual Soundcard: recebe o áudio pronto da mixagem pela rede local e entrega ao OBS Studio ou vMix.
            </span>
          </button>
        </div>
      </div>
    </main>
  );
}
