import { useAuth } from './AuthProvider';

export function LoginScreen() {
  const { status, error, signIn, signUp } = useAuth();

  return (
    <main className="login">
      <div className="login-card">
        <div className="brand">
          <span className="brand-name">Laive</span>
          <span className="brand-sub">Audio Driver</span>
        </div>

        <hr className="hairline" />

        {status === 'loading' && <p className="muted">Verificando sessão…</p>}

        {status === 'unconfigured' && (
          <div className="login-body">
            <p>Login ainda não configurado.</p>
            <p className="muted">
              Crie <code>ui/.env.local</code> com <code>VITE_WORKOS_CLIENT_ID=client_…</code> (WorkOS
              Dashboard › API Keys) e cadastre <code>{window.location.origin}/</code> em Redirects.
            </p>
          </div>
        )}

        {status === 'error' && (
          <div className="login-body">
            <p>Não foi possível iniciar o login.</p>
            <p className="muted">{error}</p>
          </div>
        )}

        {status === 'signed_out' && (
          <div className="login-body">
            <p className="muted">Entre para acessar o painel de mixagem, cenas e conexões.</p>
            <div className="login-actions">
              <button type="button" className="btn btn-accent" onClick={signIn}>
                Entrar
              </button>
              <button type="button" className="btn" onClick={signUp}>
                Criar conta
              </button>
            </div>
            <p className="micro muted">
              O áudio da live continua ativo mesmo sem login ou sem internet.
            </p>
          </div>
        )}
      </div>
    </main>
  );
}
