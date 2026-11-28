import { createClient, type User } from '@workos-inc/authkit-js';
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';

type AuthStatus = 'loading' | 'signed_out' | 'signed_in' | 'unconfigured' | 'error';
type Client = Awaited<ReturnType<typeof createClient>>;

interface AuthContextValue {
  status: AuthStatus;
  user: User | null;
  error: string | null;
  signIn: () => void;
  signUp: () => void;
  signOut: () => void;
  /** Token de acesso atual (renovado se preciso); null quando o login está desligado. */
  getAccessToken: () => Promise<string | null>;
}

const AuthContext = createContext<AuthContextValue | null>(null);

const CLIENT_ID = import.meta.env.VITE_WORKOS_CLIENT_ID as string | undefined;
// O bypass só existe em `vite dev`; no build de produção import.meta.env.DEV é false.
// Sem Client ID o painel abre sem login (o servidor também fica aberto sem WORKOS_CLIENT_ID).
const BYPASS = !CLIENT_ID || (import.meta.env.DEV && import.meta.env.VITE_AUTH_BYPASS === '1');

const DEV_USER = {
  object: 'user',
  id: 'dev',
  email: 'dev@localhost',
  emailVerified: true,
  profilePictureUrl: null,
  firstName: 'Dev',
  lastName: 'Local',
  lastSignInAt: null,
  externalId: undefined,
  createdAt: '',
  updatedAt: '',
} satisfies User;

export function AuthProvider({ children }: { children: ReactNode }) {
  const clientRef = useRef<Client | null>(null);
  const [status, setStatus] = useState<AuthStatus>(
    BYPASS ? 'signed_in' : 'loading'
  );
  const [user, setUser] = useState<User | null>(BYPASS ? DEV_USER : null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (BYPASS || !CLIENT_ID) return;
    let disposed = false;

    createClient(CLIENT_ID, {
      redirectUri: `${window.location.origin}/`,
      // Painel local: guarda o refresh token no navegador (não há domínio de auth próprio).
      devMode: true,
      onRedirectCallback: () => {
        // Remove ?code=...&state=... da URL depois do retorno do WorkOS.
        window.history.replaceState({}, '', window.location.pathname);
      },
      onRefresh: (res) => {
        if (!disposed) setUser(res.user);
      },
      onRefreshFailure: () => {
        if (!disposed) {
          setUser(null);
          setStatus('signed_out');
        }
      },
    })
      .then((client) => {
        if (disposed) {
          client.dispose();
          return;
        }
        clientRef.current = client;
        const current = client.getUser();
        setUser(current);
        setStatus(current ? 'signed_in' : 'signed_out');
      })
      .catch((e: unknown) => {
        if (disposed) return;
        setError(e instanceof Error ? e.message : 'Falha ao iniciar a autenticação.');
        setStatus('error');
      });

    return () => {
      disposed = true;
      clientRef.current?.dispose();
      clientRef.current = null;
    };
  }, []);

  const signIn = useCallback(() => void clientRef.current?.signIn(), []);
  const signUp = useCallback(() => void clientRef.current?.signUp(), []);
  const signOut = useCallback(() => {
    if (BYPASS) return; // modo aberto: não há sessão para encerrar
    clientRef.current?.signOut({ returnTo: `${window.location.origin}/` });
  }, []);

  const getAccessToken = useCallback(async () => {
    if (BYPASS) return null;
    return (await clientRef.current?.getAccessToken()) ?? null;
  }, []);

  const value = useMemo(
    () => ({ status, user, error, signIn, signUp, signOut, getAccessToken }),
    [status, user, error, signIn, signUp, signOut, getAccessToken]
  );

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

export function useAuth(): AuthContextValue {
  const ctx = useContext(AuthContext);
  if (!ctx) throw new Error('useAuth precisa estar dentro de <AuthProvider>.');
  return ctx;
}
