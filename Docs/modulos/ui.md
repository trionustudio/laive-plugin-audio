# Módulo `ui` (`ui/`) — Interface Web, Desktop e PWA

Frontend em **React 19 + TypeScript + Vite**, implementado segundo o padrão **LADS v2 ("Slate & Signal")**. É compilado para `ui/dist/` e servido diretamente pelo `laive-server` tanto no `laive-desktop` (WebView2) quanto em navegadores/tablets/celulares na rede local.

## Stack e Dependências (`ui/package.json`)
- `react` / `react-dom` `^19.0.0`, `typescript` `^5.7.3`, `vite` `^6.1.0`.
- `@workos-inc/authkit-js` — autenticação WorkOS AuthKit conforme a configuração de runtime do servidor.
- `@fontsource-variable/inter` e `@fontsource-variable/jetbrains-mono` — fontes embarcadas offline.
- `react-markdown` + `remark-gfm` — renderização formatada das respostas do Co-piloto IA.

---

## Estrutura de Arquivos (`ui/src/`)

### 1. Núcleo, Hooks e Estado
- **`App.tsx`:** gerencia gate de login (`useAuth`), conexão WebSocket (`useLaiveSocket`), canal em foco (`focus_channel`), atalhos de teclado `1`–`9` para troca rápida de cenas e roteamento entre as 5 abas (`mixer`, `scenes`, `assistant`, `connection`, `account`).
- **`hooks/useLaiveSocket.ts`:** conexão WebSocket com reconexão, envio tipado de `ClientCommand`, recepção de `MixerState`, `MeterFrame`, `Alert[]` e `HostInfo`.
- **`types/mixer.ts`:** espelho TypeScript dos tipos de `laive-core`.
- **`lib/eq.ts`, `lib/format.ts`, `lib/chatStore.ts`:** cálculo da curva de resposta do EQ, formatação numérica (`dB`, `LUFS`, `Hz`) e persistência local do histórico do Co-piloto.
- **`auth/AuthProvider.tsx` & `auth/LoginScreen.tsx`:** integração com WorkOS AuthKit (quando configurado).

### 2. Componentes de Layout e Telas
- **`Sidebar.tsx`:** barra lateral de navegação entre `Mixer`, `Cenas`, `Assistente`, `Conexão` e `Conta`.
- **`Header.tsx` & `WindowControls.tsx`:** barra superior com `SceneBar`, status da X32/WebSocket, leitura de Loudness, botão de gravação WAV e controles nativos de janela (IPC para `laive-desktop`).
- **`AlertsBar.tsx`:** exibe alertas ativos do `Monitor` com clique para navegar direto ao canal em alerta.
- **`ScenesView.tsx` & `SceneBar.tsx`:** gerenciamento completo de cenas (criar, editar, excluir, definir escopo parcial e tempo de fade).
- **`CopilotView.tsx` & `ChatSidebar.tsx`:** interface de chat com o Co-piloto de Mixagem (renderização Markdown com badges de status `CRÍTICO`, `ATENÇÃO`, `OK`).
- **`ConnectionView.tsx` & `BridgePanel.tsx`:** seleção de dispositivos CPAL, IP da X32, exibição da URL LAN/QR para acesso remoto e configuração completa do *Laive Bridge* (Fonte/Destino, código de pareamento, descoberta automática de streams e telemetria).
- **`AccountView.tsx`:** detalhes da sessão autenticada e logout.
- **`ErrorBoundary.tsx`:** captura falhas de renderização na UI sem derrubar o motor de áudio.

### 3. Componentes do Workspace Mixer
- **`EqStage.tsx` & `EqPresetsModal.tsx`:** palco gráfico de EQ com espectro FFT em tempo real, curva amarela interativa, nós arrastáveis (`HPF`, `Low`, `Mid`, `High`) e CRUD de presets do usuário.
- **`ChannelParams.tsx`:** controles do canal selecionado (`Trim`, `Pan`, `Compressor`, `Gate`, envios `Reverb`/`Delay`, `Subgrupo`, papel e cor).
- **`LoudnessBars.tsx`:** barras e leituras de Loudness (`Momentâneo`, `Curto Prazo`, `Integrado`, `LRA`, `True Peak`, `Correlação`), botão `Zerar I` e toggles das 4 automações.
- **`Console.tsx` & `BanksModal.tsx`:** console de faders verticais com seleção de bancos customizáveis (`1–8`, etc.), `M`/`S`, medidores VU e retornos `FX1 Reverb` / `FX2 Delay`.
- **`MasterRail.tsx`:** strip fixa à direita com fader Master `ST`, Limiter (`Bypass` e teto `dBTP`), Delay de Lip-Sync e medidores de saída.
- **`components/ui/`:** primitivos reutilizáveis `Knob.tsx`, `VFader.tsx`, `Modal.tsx`, `Select.tsx`, `Switch.tsx`.
