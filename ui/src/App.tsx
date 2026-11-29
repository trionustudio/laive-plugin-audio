import { lazy, Suspense, useEffect, useState } from 'react';
import { useAuth } from './auth/AuthProvider';
import { LoginScreen } from './auth/LoginScreen';
import { AccountView } from './components/AccountView';
import { ChannelParams } from './components/ChannelParams';
import { Console } from './components/Console';
import { ConnectionView } from './components/ConnectionView';
import { EqStage } from './components/EqStage';
import { AlertsBar } from './components/AlertsBar';
import { Header } from './components/Header';
import { LoudnessBars } from './components/LoudnessBars';
import { MasterRail } from './components/MasterRail';
import { ProfilePicker } from './components/ProfilePicker';
import { ReceiverView } from './components/ReceiverView';
import { Sidebar } from './components/Sidebar';
import { SceneBar } from './components/SceneBar';
import { ScenesView } from './components/ScenesView';
import { useLaiveSocket } from './hooks/useLaiveSocket';
import { useWebMonitor } from './hooks/useWebMonitor';
import type { MainTab } from './types/mixer';

const CopilotView = lazy(() => import('./components/CopilotView').then(({ CopilotView }) => ({ default: CopilotView })));

export function App() {
  const { status } = useAuth();
  if (status !== 'signed_in') return <LoginScreen />;
  return <Panel />;
}

function Panel() {
  const { getAccessToken, signOut } = useAuth();
  const { mixer, meters, alerts, hostInfo, connected, error, commandError, dismissCommandError, sendCommand } = useLaiveSocket({
    getToken: getAccessToken,
    onUnauthorized: signOut,
  });
  const webMonitor = useWebMonitor({ getToken: getAccessToken });
  const [tab, setTab] = useState<MainTab>('mixer');
  const [selected, setSelected] = useState(1);
  const hasMixer = mixer !== null;

  // Diz ao motor qual canal analisar (reenvia também ao reconectar o WebSocket).
  useEffect(() => {
    if (hasMixer && connected) sendCommand({ type: 'focus_channel', index: selected });
  }, [hasMixer, connected, selected, sendCommand]);

  // Teclas 1–9 trocam de cena (ignoradas ao digitar ou com janela aberta).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey || !mixer) return;
      const t = e.target as HTMLElement | null;
      if (t && (t.closest('input, textarea, select, [contenteditable]') || document.querySelector('.modal'))) return;
      const n = Number(e.key);
      const scene = Number.isInteger(n) && n >= 1 ? mixer.scenes[n - 1] : undefined;
      if (scene) sendCommand({ type: 'recall_scene', scene_id: scene.id });
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [mixer, sendCommand]);

  if (!mixer) {
    return (
      <main className="login">
        <div className="login-card">
          <div className="brand">
            <span className="brand-name">Laive</span>
            <span className="brand-sub">Audio Driver</span>
          </div>
          <hr className="hairline" />
          <p className="muted" style={{ margin: 0 }}>
            {error ?? 'Conectando ao motor de áudio…'}
          </p>
        </div>
      </main>
    );
  }

  const commandNotice = commandError && (
    <div className="row">
      <span className="warn-text" role="alert">{commandError}</span>
      <button type="button" className="btn btn-ghost" onClick={dismissCommandError}>Fechar aviso</button>
    </div>
  );

  // Primeira execução: escolhe se este PC é Estação de Mixagem (técnico) ou Receptor (OBS/vMix).
  if (mixer.connection.machine_profile === null) {
    return (
      <>
        {commandNotice}
        <ProfilePicker onSelect={(profile) => sendCommand({ type: 'set_machine_profile', profile })} />
      </>
    );
  }

  if (mixer.connection.machine_profile === 'receiver') {
    return (
      <ReceiverView
        mixer={mixer}
        meters={meters}
        hostInfo={hostInfo}
        connected={connected}
        monitor={webMonitor}
        notice={commandNotice}
        onCommand={sendCommand}
      />
    );
  }

  const focused = mixer.channels.find((c) => c.index === selected) ?? mixer.channels[0];

  const TITLES: Record<MainTab, string> = { mixer: 'Mixer', scenes: 'Cenas', assistant: 'Assistente', connection: 'Conexão', account: 'Conta' };

  return (
    <div className="shell">
      <Sidebar tab={tab} onTab={setTab} />
      <div className="content">
        <Header
          mixer={mixer}
          meters={meters}
          connected={connected}
          left={tab === 'mixer' ? <SceneBar mixer={mixer} onCommand={sendCommand} /> : <h1 className="page-title">{TITLES[tab]}</h1>}
          monitor={webMonitor}
          onToggleRecord={() => sendCommand({ type: 'toggle_recording' })}
        />
        {commandNotice}
        <AlertsBar
          alerts={alerts}
          onSelectChannel={(i) => {
            setTab('mixer');
            setSelected(i);
          }}
        />

        {tab === 'mixer' && (
          <div className="workspace">
            <div className="main-col">
              <EqStage
                channel={focused}
                userPresets={mixer.eq_presets ?? []}
                spectrum={mixer.spectrum_channel === focused.index ? (meters?.spectrum_db ?? []) : []}
                onCommand={sendCommand}
              />
              <ChannelParams mixer={mixer} channel={focused} onCommand={sendCommand} />
              <LoudnessBars
                loudness={meters?.loudness ?? null}
                automation={mixer.automation}
                onResetIntegrated={() => sendCommand({ type: 'reset_integrated_loudness' })}
              />
              <Console mixer={mixer} meters={meters} selected={focused.index} onSelect={setSelected} onCommand={sendCommand} />
            </div>
            <MasterRail mixer={mixer} meters={meters} onCommand={sendCommand} />
          </div>
        )}
        {tab === 'scenes' && <ScenesView mixer={mixer} onCommand={sendCommand} />}
        {tab === 'assistant' && (
          <Suspense fallback={<p className="muted" role="status">Carregando o assistente…</p>}>
            <CopilotView getToken={getAccessToken} />
          </Suspense>
        )}
        {tab === 'connection' && <ConnectionView mixer={mixer} hostInfo={hostInfo} onCommand={sendCommand} />}
        {tab === 'account' && <AccountView />}
      </div>
    </div>
  );
}
