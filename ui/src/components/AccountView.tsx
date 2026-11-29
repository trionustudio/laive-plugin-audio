import { useAuth } from '../auth/AuthProvider';

export function AccountView() {
  const { user, signOut } = useAuth();
  const fullName = [user?.firstName, user?.lastName].filter(Boolean).join(' ');
  const initial = (fullName || user?.email || '?').charAt(0).toUpperCase();
  const lastAccess = user?.lastSignInAt ? new Date(user.lastSignInAt).toLocaleString('pt-BR') : '—';

  return (
    <div className="view account">
      <section className="section">
        <h2 className="section-title">Perfil</h2>
        <div className="account-card">
          {user?.profilePictureUrl ? (
            <img className="account-avatar" src={user.profilePictureUrl} alt="" />
          ) : (
            <div className="account-avatar" aria-hidden="true">{initial}</div>
          )}
          <div className="account-id">
            <strong>{fullName || 'Sem nome'}</strong>
            <span className="muted">{user?.email ?? '—'}</span>
          </div>
        </div>
        <dl className="kv account-kv">
          <dt>Último acesso</dt>
          <dd>{lastAccess}</dd>
        </dl>
      </section>

      <section className="section">
        <h2 className="section-title">Sessão</h2>
        <div className="account-session">
          {user?.id === 'local' ? (
            <p className="muted">Modo local. O painel está disponível nesta máquina.</p>
          ) : (
            <>
              <p className="muted">
                Sair encerra o acesso ao painel neste navegador. O áudio que já está indo para o OBS/vMix continua ativo.
              </p>
              <button type="button" className="btn btn-danger" onClick={signOut}>
                Sair da conta
              </button>
            </>
          )}
        </div>
      </section>
    </div>
  );
}
