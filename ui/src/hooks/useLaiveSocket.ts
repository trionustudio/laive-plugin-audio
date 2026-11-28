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

      socket.onopen = () => {
        // Com login ligado, a 1ª mensagem é o token; o servidor só responde depois de validar.
        void authRef.current
          .getToken()
          .then((token) => {
            if (token && socket.readyState === WebSocket.OPEN) {
              socket.send(JSON.stringify({ type: 'auth', token }));
            }
          })
          .catch(() => setError('Não foi possível obter o token de acesso.'));
      };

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
            setError(payload.message);
            if (payload.message === 'unauthorized') {
              disposed = true; // não adianta reconectar com o mesmo token
              socket.close();
              authRef.current.onUnauthorized();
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

  return { mixer, meters, alerts, hostInfo, connected, error, sendCommand };
}
