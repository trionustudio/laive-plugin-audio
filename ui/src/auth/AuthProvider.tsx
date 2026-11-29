import type { User } from '@workos-inc/authkit-js';
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';

type AuthStatus = 'loading' | 'signed_out' | 'signed_in' | 'unconfigured' | 'error';
type Client = Awaited<ReturnType<typeof import('@workos-inc/authkit-js').createClient>>;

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

const LOCAL_USER = {
  object: 'user',
  id: 'local',
  email: 'local@localhost',
  emailVerified: false,
  profilePictureUrl: null,
  firstName: 'Operador',
  lastName: 'Local',
  lastSignInAt: null,
  externalId: undefined,
  createdAt: '',
  updatedAt: '',
} satisfies User;

export function AuthProvider({ children }: { children: ReactNode }) {
  const clientRef = useRef<Client | null>(null);
  const [status, setStatus] = useState<AuthStatus>('loading');
  const [user, setUser] = useState<User | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let disposed = false;
    const request = new AbortController();

    async function setup() {
      const response = await fetch('/api/auth/config', {
        cache: 'no-store',
        signal: request.signal,
      });
      if (!response.ok) throw new Error('O motor não liberou o painel. Verifique a configuração do host.');
      const config = (await response.json()) as { clientId: string | null; apiHostname: string | null };
      if (disposed) return;
      const isLocal = ['localhost', '127.0.0.1'].includes(window.location.hostname);
      const devMode = import.meta.env.DEV && isLocal;
      if (!devMode) {
        // Limpa os tokens que versões anteriores do painel gravavam no navegador.
        try {
          for (let index = window.localStorage.length - 1; index >= 0; index -= 1) {
            const key = window.localStorage.key(index);
            if (key === 'workos:refresh-token' || key?.startsWith('workos:refresh-token:')) {
              window.localStorage.removeItem(key);
            }
          }
        } catch {
          // O navegador pode bloquear localStorage. A sessão de produção usa cookie do WorkOS.
        }
      }
      if (config.clientId === null && isLocal) {
        setUser(LOCAL_USER);
        setStatus('signed_in');
        return;
      }
      if (typeof config.clientId !== 'string' || (!isLocal && window.location.protocol !== 'https:')) {
        setStatus('unconfigured');
        return;
      }
      const { createClient } = await import('@workos-inc/authkit-js');
      if (disposed) return;
      const client = await createClient(config.clientId, {
        redirectUri: `${window.location.origin}/`,
        apiHostname: config.apiHostname ?? undefined,
        devMode,
        onRedirectCallback: () => {
          window.history.replaceState({}, '', '/');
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
      });
      if (disposed) {
        client.dispose();
        return;
      }
      clientRef.current = client;
      const current = client.getUser();
      setUser(current);
      setStatus(current ? 'signed_in' : 'signed_out');
    }

    void setup().catch((e: unknown) => {
      if (disposed) return;
      setError(e instanceof Error ? e.message : 'Falha ao iniciar a autenticação.');
      setStatus('error');
    });

    return () => {
      disposed = true;
      request.abort();
      clientRef.current?.dispose();
      clientRef.current = null;
    };
  }, []);

  const signIn = useCallback(() => void clientRef.current?.signIn(), []);
  const signUp = useCallback(() => void clientRef.current?.signUp(), []);
  const signOut = useCallback(() => {
    clientRef.current?.signOut({ returnTo: `${window.location.origin}/` });
  }, []);

  const getAccessToken = useCallback(async () => {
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
