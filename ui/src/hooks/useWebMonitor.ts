import { useCallback, useEffect, useRef, useState } from 'react';

export type WebMonitorMode = 'auto' | 'master' | 'cue';

const FLAG_SOLO_ACTIVE = 0x01;
const FLAG_IS_CUE = 0x02;
const FLAG_UNAVAILABLE = 0x04;
const HEADER_BYTES = 8;

interface Options {
  getToken: () => Promise<string | null>;
}

export interface WebMonitorState {
  active: boolean;
  mode: WebMonitorMode;
  volume: number;
  soloActive: boolean;
  playingCue: boolean;
  unavailable: boolean;
  bufferMs: number;
  error: string | null;
  toggle: () => void;
  setMode: (mode: WebMonitorMode) => void;
  setVolume: (vol: number) => void;
}

/**
 * Retorno de áudio em tempo real no navegador (`/ws/monitor`).
 * Usa `AudioWorklet` quando disponível e cai automaticamente para `AudioBufferSourceNode`
 * agendado em HTTP na rede local (funciona em Chrome, Edge, Safari macOS e iPad/Android).
 */
export function useWebMonitor({ getToken }: Options): WebMonitorState {
  const [active, setActive] = useState(false);
  const [mode, setModeState] = useState<WebMonitorMode>('auto');
  const [volume, setVolumeState] = useState(0.85);
  const [soloActive, setSoloActive] = useState(false);
  const [playingCue, setPlayingCue] = useState(false);
  const [unavailable, setUnavailable] = useState(false);
  const [bufferMs, setBufferMs] = useState(0);
  const [error, setError] = useState<string | null>(null);

  const wsRef = useRef<WebSocket | null>(null);
  const ctxRef = useRef<AudioContext | null>(null);
  const gainRef = useRef<GainNode | null>(null);
  const workletRef = useRef<AudioWorkletNode | null>(null);
  const nextTimeRef = useRef(0);
  const modeRef = useRef<WebMonitorMode>('auto');
  const getTokenRef = useRef(getToken);
  getTokenRef.current = getToken;

  const stop = useCallback(() => {
    wsRef.current?.close();
    wsRef.current = null;
    workletRef.current?.disconnect();
    workletRef.current = null;
    gainRef.current?.disconnect();
    gainRef.current = null;
    if (ctxRef.current) {
      void ctxRef.current.close().catch(() => {});
      ctxRef.current = null;
    }
    nextTimeRef.current = 0;
    setActive(false);
    setBufferMs(0);
    setSoloActive(false);
    setPlayingCue(false);
    setUnavailable(false);
  }, []);

  const start = useCallback(async () => {
    setError(null);
    const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) {
      setError('Navegador sem suporte a WebAudio.');
      return;
    }

    try {
      const ctx = new AudioCtx({ latencyHint: 'interactive', sampleRate: 48000 });
      if (ctx.state === 'suspended') {
        await ctx.resume();
      }
      const gain = ctx.createGain();
      gain.gain.value = volume;
      gain.connect(ctx.destination);

      let workletNode: AudioWorkletNode | null = null;
      if (ctx.audioWorklet) {
        try {
          await ctx.audioWorklet.addModule('/monitor-worklet.js');
          workletNode = new AudioWorkletNode(ctx, 'laive-monitor-processor', {
            numberOfInputs: 0,
            numberOfOutputs: 1,
            outputChannelCount: [2],
          });
          workletNode.connect(gain);
          workletNode.port.onmessage = (e: MessageEvent<{ bufferMs?: number }>) => {
            if (typeof e.data?.bufferMs === 'number') setBufferMs(e.data.bufferMs);
          };
        } catch {
          workletNode = null;
        }
      }

      ctxRef.current = ctx;
      gainRef.current = gain;
      workletRef.current = workletNode;
      nextTimeRef.current = ctx.currentTime + 0.04;

      const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
      const socket = new WebSocket(`${protocol}//${window.location.host}/ws/monitor`);
      socket.binaryType = 'arraybuffer';
      wsRef.current = socket;

      const sendToken = (renewal: boolean) => {
        void getTokenRef.current()
          .then((token) => {
            if (socket.readyState !== WebSocket.OPEN) return;
            if (token) {
              socket.send(JSON.stringify({ type: 'auth', token }));
            } else if (renewal) {
              stop();
              return;
            }
            if (!renewal) {
              socket.send(JSON.stringify({ mode: modeRef.current }));
              setActive(true);
            }
          })
          .catch(() => {
            setError('Falha ao autenticar retorno de áudio.');
            stop();
          });
      };
      socket.onopen = () => sendToken(false);

      socket.onmessage = (event: MessageEvent<ArrayBuffer | string>) => {
        if (typeof event.data === 'string') {
          if (event.data.includes('unauthorized')) {
            setError('Sessão sem permissão para monitoração.');
            stop();
          } else if (event.data.includes('session_expired')) {
            sendToken(true);
          } else if (event.data.includes('session_renewed')) {
            socket.send(JSON.stringify({ mode: modeRef.current }));
          }
          return;
        }
        const buf = event.data;
        if (buf.byteLength <= HEADER_BYTES) return;
        const view = new DataView(buf);
        const flags = view.getUint8(0);
        const sampleRate = view.getUint32(2, true) || 48000;
        const pcmBytes = buf.byteLength - HEADER_BYTES;
        const totalSamples = pcmBytes >> 1;
        const frames = totalSamples >> 1;
        if (frames <= 0) return;

        setSoloActive((flags & FLAG_SOLO_ACTIVE) !== 0);
        setPlayingCue((flags & FLAG_IS_CUE) !== 0);
        setUnavailable((flags & FLAG_UNAVAILABLE) !== 0);

        const left = new Float32Array(frames);
        const right = new Float32Array(frames);
        const scale = 1 / 32768;
        let offset = HEADER_BYTES;
        for (let i = 0; i < frames; i++) {
          left[i] = view.getInt16(offset, true) * scale;
          right[i] = view.getInt16(offset + 2, true) * scale;
          offset += 4;
        }

        if (workletRef.current && ctxRef.current?.sampleRate === sampleRate) {
          workletRef.current.port.postMessage({ left, right }, [left.buffer, right.buffer]);
          return;
        }

        // AudioBufferSourceNode converte a taxa do PCM quando ela difere da taxa do contexto.
        const audioCtx = ctxRef.current;
        const gainNode = gainRef.current;
        if (!audioCtx || !gainNode) return;
        const audioBuf = audioCtx.createBuffer(2, frames, sampleRate);
        audioBuf.copyToChannel(left, 0);
        audioBuf.copyToChannel(right, 1);

        const now = audioCtx.currentTime;
        if (nextTimeRef.current < now + 0.005 || nextTimeRef.current > now + 0.16) {
          nextTimeRef.current = now + 0.035;
        }
        const src = audioCtx.createBufferSource();
        src.buffer = audioBuf;
        src.connect(gainNode);
        src.start(nextTimeRef.current);
        nextTimeRef.current += audioBuf.duration;
        setBufferMs(Math.max(0, Math.round((nextTimeRef.current - now) * 1000)));
      };

      socket.onerror = () => {
        setError('Conexão de retorno interrompida.');
      };

      socket.onclose = () => {
        if (wsRef.current === socket) {
          stop();
        }
      };
    } catch {
      setError('Não foi possível iniciar o áudio no navegador.');
      stop();
    }
  }, [stop, volume]);

  const toggle = useCallback(() => {
    if (active) {
      stop();
    } else {
      void start();
    }
  }, [active, start, stop]);

  const setMode = useCallback((next: WebMonitorMode) => {
    modeRef.current = next;
    setModeState(next);
    if (wsRef.current && wsRef.current.readyState === WebSocket.OPEN) {
      wsRef.current.send(JSON.stringify({ mode: next }));
    }
  }, []);

  const setVolume = useCallback((vol: number) => {
    const clamped = Math.max(0, Math.min(1, vol));
    setVolumeState(clamped);
    if (gainRef.current) {
      gainRef.current.gain.value = clamped;
    }
  }, []);

  useEffect(() => stop, [stop]);

  return { active, mode, volume, soloActive, playingCue, unavailable, bufferMs, error, toggle, setMode, setVolume };
}
