# Módulo `laive-server` (`crates/laive-server`)

Host central da aplicação. Coordena captura/reprodução de áudio local, processamento DSP em blocos de 20 ms, memória compartilhada para o driver virtual, transporte em rede (*Laive Bridge*), servidor HTTP/WebSocket, autenticação WorkOS, Co-piloto IA, gravação WAV e persistência em disco.

## Dependências Principais
- `axum` (HTTP + WebSocket na porta `7320`), `tower-http` (`ServeDir` para `ui/dist`).
- `cpal` (captura/saída WASAPI/CoreAudio), `hound` (gravação WAV).
- `laive-core`, `laive-dsp`, `laive-x32`.
- `jsonwebtoken` + `reqwest` (validação JWKS WorkOS e API Anthropic do Co-piloto).
- `socket2` + `local-ip-address` (descoberta UDP e exibição do IP LAN).
- `windows-sys` (criação da memória compartilhada `Local\LaiveAudioShmV1` no Windows).

---

## Submódulos (`crates/laive-server/src/`)

| Arquivo | Responsabilidade |
| :--- | :--- |
| `main.rs` | Inicialização do `AppState`, loop de áudio (`20 ms`), handshake WebSocket, roteamento de `ClientCommand`, fade suave de cenas (`scene_gen`), broadcast de `MeterFrame` e `Alert`s, rotas HTTP (`/api/info`, `/api/copilot`, `/ws`). |
| `audio_io.rs` | Gerencia dispositivos CPAL, converte para 48 kHz e tenta reabrir dispositivos após falha. Uma entrada física indisponível fica em silêncio e exibe aviso. A simulação exige seleção explícita. |
| `shm.rs` | `ShmAudioWriter`: cria/abre a memória compartilhada `Local\LaiveAudioShmV1` (4096 frames estéreo @ 48 kHz) e lê `read_index` do driver ASIO para manter sincronia sem bloqueios. |
| `net_bridge.rs` | Executa os papéis **Fonte** e **Destino** do *Laive Bridge v2* sobre UDP `7321`, enviando pacotes no ritmo do áudio (2,5 ms / 120 frames) e alimentando o `Receiver` no destino. |
| `discovery.rs` | Serviço de descoberta e inscrição por nome na porta UDP `7322` (`Announce` a cada 2 s por broadcast e `Subscribe` a cada 1 s com expiração em 5 s). |
| `auth.rs` | Validador opcional de JWT **WorkOS AuthKit** (`WORKOS_CLIENT_ID`). Mantém cache local em `workos-jwks.json`. Se a variável não estiver definida, roda sem exigência de login. |
| `copilot.rs` & `copilot_prompt.md` | Co-piloto de mixagem (Anthropic Messages API, `claude-sonnet-5-5` por padrão). Lê `ANTHROPIC_API_KEY` (ambiente ou registro `HKCU\Environment` no Windows). Expõe apenas ferramentas de leitura (`get_mix_state`, `get_metrics`) com limite de histórico e semáforo de concorrência (`chat_slots`). |
| `store.rs` | Persistência atômica (`.json.tmp` → rename) em `%APPDATA%\LaiveAudioDriver` (Windows) ou `~/.local/share/laive-audio-driver`: `eq-presets.json`, layout de bancos/canais, cenas e `bridge.json`. |

---

## Endpoints principais em `127.0.0.1:7320`

Para acesso remoto, configure o [proxy HTTPS e o WorkOS](../05-workos-login.md).
- `GET /` — serve a interface compilada (`ui/dist`).
- `GET /ws` — WebSocket bidirecional (`ClientCommand` ↔ `ServerEvent`), protegido por token WorkOS quando ativo.
- `GET /api/info` — retorna `HostInfo` (`name`, `version`, `lan_url`, `ws_path`, `os`).
- `POST /api/copilot` — envia mensagens ao Co-piloto IA com contexto atual do `MixerState`, `MeterFrame` e `Alert`s.
