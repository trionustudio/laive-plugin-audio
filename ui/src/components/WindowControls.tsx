/** Controles da janela do app desktop (wry expõe `window.ipc`); no navegador/celular não renderiza. */
const ipc = (): { postMessage: (m: string) => void } | undefined =>
  (window as unknown as { ipc?: { postMessage: (m: string) => void } }).ipc;

export const isDesktopShell = () => !!ipc();
export const winCmd = (c: 'drag' | 'min' | 'max' | 'close') => ipc()?.postMessage(c);

export function WindowControls() {
  if (!isDesktopShell()) return null;
  return (
    <div className="win-controls">
      <button type="button" aria-label="Minimizar" title="Minimizar" onClick={() => winCmd('min')}>
        <svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 5h10" stroke="currentColor" /></svg>
      </button>
      <button type="button" aria-label="Maximizar" title="Maximizar" onClick={() => winCmd('max')}>
        <svg width="10" height="10" viewBox="0 0 10 10"><rect x=".5" y=".5" width="9" height="9" fill="none" stroke="currentColor" /></svg>
      </button>
      <button type="button" className="win-close" aria-label="Fechar" title="Fechar" onClick={() => winCmd('close')}>
        <svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 0l10 10M10 0L0 10" stroke="currentColor" /></svg>
      </button>
    </div>
  );
}
