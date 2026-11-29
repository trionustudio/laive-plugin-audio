import { useCallback, useEffect, useRef, useState } from 'react';
import type { Alert, ClientCommand, HostInfo, MeterFrame, MixerState, ServerEvent } from '../types/mixer';

interface UseLaiveSocketResult {
  mixer: MixerState | null;
  meters: MeterFrame | null;
  alerts: Alert[];
  hostInfo: HostInfo | null;
  /** true só depois que o servidor aceitou a conexão e mandou o estado inicial. */
  connected: boolean;
  error: string | null;
  commandError: string | null;
  dismissCommandError: () => void;
  sendCommand: (cmd: ClientCommand) => void;
}

interface Options {
  /** Token do WorkOS para o servidor validar; null quando o login está desligado (dev). */
  getToken: () => Promise<string | null>;
  /** Chamado se o servidor recusar o token (sessão inválida ou sem permissão). */
  onUnauthorized: () => void;
}

export function useLaiveSocket({ getToken, onUnauthorized }: Options): UseLaiveSocketResult {
  const [mixer, setMixer] = useState<MixerState | null>(null);
  const [meters, setMeters] = useState<MeterFrame | null>(null);
  const [alerts, setAlerts] = useState<Alert[]>([]);
  const [hostInfo, setHostInfo] = useState<HostInfo | null>(null);
  const [connected, setConnected] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [commandError, setCommandError] = useState<string | null>(null);
  const dismissCommandError = useCallback(() => setCommandError(null), []);
  const wsRef = useRef<WebSocket | null>(null);
  const readyRef = useRef(false);
  const authRef = useRef({ getToken, onUnauthorized });
  authRef.current = { getToken, onUnauthorized };

  useEffect(() => {
    let active = true;
    const loadInfo = async () => {
      try {
        const res = await fetch('/api/info');
        if (!res.ok) return;
        const data = (await res.json()) as HostInfo;
        if (active) setHostInfo(data);
      } catch {
        // Fallback silencioso caso o endpoint /api/info ainda esteja subindo
      }
    };
    void loadInfo();
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    let disposed = false;
    let reconnectTimer: number | undefined;

    const connect = () => {
      if (disposed) return;
      const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
      const socket = new WebSocket(`${protocol}//${window.location.host}/ws`);
      wsRef.current = socket;
      readyRef.current = false;

      const sendToken = (renewal: boolean) => {
        void authRef.current
          .getToken()
          .then((token) => {
            if (token && socket.readyState === WebSocket.OPEN) {
              socket.send(JSON.stringify({ type: 'auth', token }));
            } else if (renewal) {
              socket.close();
            }
          })
          .catch(() => {
            setError('Não foi possível obter o token de acesso.');
            socket.close();
          });
      };

      socket.onopen = () => sendToken(false);

      socket.onmessage = (event: MessageEvent<string>) => {
        try {
          const payload = JSON.parse(event.data) as ServerEvent;
          if (payload.type === 'full_state') {
            readyRef.current = true;
            setConnected(true);
            setError(null);
            setMixer(payload.state);
          } else if (payload.type === 'meters') {
            setMeters(payload.frame);
          } else if (payload.type === 'alerts') {
            setAlerts(payload.alerts);
          } else if (payload.type === 'error') {
            if (payload.message === 'session_expired') {
              readyRef.current = false;
              setConnected(false);
              sendToken(true);
              return;
            }
            if (payload.message === 'session_renewed') {
              readyRef.current = true;
              setConnected(true);
              setError(null);
              return;
            }
            if (payload.message === 'unauthorized') {
              setError(payload.message);
              disposed = true;
              socket.close();
              authRef.current.onUnauthorized();
            } else {
              setCommandError(payload.message);
            }
          }
        } catch {
          setError('Falha ao decodificar mensagem do servidor de áudio.');
        }
      };

      socket.onclose = () => {
        readyRef.current = false;
        setConnected(false);
        setAlerts([]); // o servidor reenvia os ativos ao reconectar
        if (!disposed) {
          reconnectTimer = window.setTimeout(connect, 1500);
        }
      };

      socket.onerror = () => {
        setError('Reconectando ao motor do Laive Áudio Driver...');
      };
    };

    connect();
    return () => {
      disposed = true;
      if (reconnectTimer !== undefined) {
        window.clearTimeout(reconnectTimer);
      }
      wsRef.current?.close();
    };
  }, []);

  const sendCommand = useCallback((cmd: ClientCommand) => {
    const socket = wsRef.current;
    if (socket && socket.readyState === WebSocket.OPEN && readyRef.current) {
      socket.send(JSON.stringify(cmd));
    }
  }, []);

  return { mixer, meters, alerts, hostInfo, connected, error, commandError, dismissCommandError, sendCommand };
}
