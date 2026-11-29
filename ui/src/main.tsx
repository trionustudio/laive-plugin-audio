import '@fontsource-variable/inter';
import '@fontsource-variable/jetbrains-mono';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { AuthProvider } from './auth/AuthProvider';
import { ErrorBoundary } from './components/ErrorBoundary';
import './styles/app.css';

// Mantém a tela acesa durante o show; o lock é liberado quando a aba fica oculta.
let wakeLock: WakeLockSentinel | null = null;
const keepAwake = () => {
  if (document.visibilityState !== 'visible') return;
  navigator.wakeLock?.request('screen').then((l) => { wakeLock = l; }).catch(() => {});
};
keepAwake();
document.addEventListener('visibilitychange', () => { if (!wakeLock || wakeLock.released) keepAwake(); });

const rootEl =document.getElementById('root');
if (!rootEl) {
  throw new Error('Elemento #root não encontrado.');
}

createRoot(rootEl).render(
  <StrictMode>
    <ErrorBoundary>
      <AuthProvider>
        <App />
      </AuthProvider>
    </ErrorBoundary>
  </StrictMode>
);
