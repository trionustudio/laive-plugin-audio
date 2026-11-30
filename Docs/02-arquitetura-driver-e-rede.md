# 02 — Arquitetura de Driver, Motor de Áudio e Rede

## 1. Visão Modular do Workspace

O sistema é construído como um *workspace* Rust (`edition = "2024"`) integrado a um frontend React/TypeScript:

| Módulo / Diretório | Responsabilidade Principal |
| :--- | :--- |
| [`crates/laive-core`](modulos/laive-core.md) | Modelo de estado (`MixerState`), contratos WebSocket (`ClientCommand` / `ServerEvent`), Monitor de Áudio por regras e protocolo **Laive Bridge v3** (`codec`, `jitter`, `resample`, `receiver`). |
| [`crates/laive-dsp`](modulos/laive-dsp.md) | Motor DSP em tempo real (`LiveAudioEngine`): HPF + EQ 3 bandas, compressor, gate, reverb/delay, automações, medição ITU-R BS.1770-4 / EBU R128, limiter lookahead 4x e FFT 2048 pontos. |
| [`crates/laive-x32`](modulos/laive-x32.md) | Camada de abstração `MixerAdapter` e cliente OSC UDP (porta `10023`) para **Behringer X32**. |
| [`crates/laive-server`](modulos/laive-server.md) | Host principal: laço de áudio (CPAL/WASAPI + simulação), memória compartilhada, servidor HTTP/WebSocket (`:7320`), Bridge LAN, WorkOS Auth, Co-piloto IA, gravador WAV e persistência em disco. |
| [`crates/laive-asio-win`](modulos/laive-asio-win.md) | Driver **ASIO 2.3 COM DLL** nativo em Rust (`LaiveAudioASIO.dll`) para Windows x64. |
| [`crates/laive-desktop`](modulos/laive-desktop.md) | Janela desktop Windows sem bordas (`tao` + `wry` WebView2) que sobe o `laive-server` automaticamente. |
| [`crates/laive-installer`](modulos/laive-installer.md) | Instalador executável autoextraível para Windows x64 (`LaiveAudioDriver-Setup-0.1.0-x64.exe`). |
| [`ui/`](modulos/ui.md) | Interface **React 19 + TypeScript + Vite** (LADS v2) servida como painel Desktop e PWA Mobile. |

---

## 2. Estratégia Multiplataforma de Driver Virtual

O **Laive Áudio Driver** separa o **Motor de Áudio (`laive-server` + `laive-dsp`)** dos **Drivers Virtuais de cada SO**, comunicando-se via **Memória Compartilhada (*Lock-Free Ring Buffer*)** definida em `drivers/shared/laive_shm.h`:

```c
#define LAIVE_SHM_MAGIC 0x4C415645u /* "LAVE" */
#define LAIVE_SHM_VERSION 1u
#define LAIVE_RING_FRAMES 4096u
#define LAIVE_CHANNELS 2u
```

| Plataforma | Tecnologia do Driver | Nome no OBS / vMix | Implementação e Observações |
| :--- | :--- | :--- | :--- |
| **Windows (Pro / Baixa Latência)** | **ASIO 2.3 (User-Mode COM DLL x64)** | `Laive Audio ASIO` | Implementado em Rust (`crates/laive-asio-win`, CLSID `{7B92D4E1-4A12-4F8E-9C31-6A55D821E401}`). Lê `Local\LaiveAudioShmV1` em `Float32LSB` @ 48 kHz e publica `read_index` a cada bloco lido. Registrado via `regsvr32`. |
| **macOS** | **CoreAudio `AudioServerPlugIn` (HAL)** | `Laive Audio` | Base em `drivers/macos-coreaudio`. Roda no espaço do `coreaudiod` lendo `/laive_audio_pcm_v2` (POSIX Shared Memory). |
| **Windows (Padrão Sistema — Fallback)** | **CPAL / WASAPI Output** | Dispositivo de saída selecionado | O `laive-server` também entrega o Master simultaneamente para a saída CPAL configurada (ex.: fone local ou cabo virtual). |

---

## 3. Isolamento do Motor de Áudio e Barramento Duplo

1. **Desacoplamento da Interface:** o servidor HTTP/WebSocket (`axum`, porta `7320`) roda de forma assíncrona e envia atualizações de medidores (`MeterFrame`) e alertas para o Desktop e dispositivos móveis. Se a interface fechar, travar ou perder Wi-Fi, o fluxo de áudio para o OBS/vMix e para o gravador WAV **continua intacto**.
2. **Persistência Atômica:** presets de EQ, layout de bancos/canais, cenas e configuração do Bridge são salvos em arquivos `.json.tmp` e renomeados atomicamente para evitar corrupção em quedas de energia (`%APPDATA%\LaiveAudioDriver` no Windows, `~/.local/share/laive-audio-driver` no Linux/macOS).
3. **Barramento Duplo:**
   - **Master (`ST`):** recebe a mixagem final processada (Limiter lookahead + Loudness `-14 LUFS` + Delay Lip-Sync) e alimenta a memória compartilhada do driver, a saída CPAL, o gravador WAV e o transmissor do *Laive Bridge*.
   - **Monitor (`Cue / PFL`):** quando `solo_pfl` está ativo em canais ou retornos de FX (`FX1 Reverb`, `FX2 Delay`), apenas os canais solados alimentam o barramento `Cue` sem afetar o `ST` enviado à transmissão.

---

## 4. Transporte em Rede (*Laive Bridge* v3 — Modo 2 Máquinas, perfil LAN)

**Status: implementado.** Mesa e OBS/vMix em máquinas diferentes, na mesma rede local (Gigabit). O driver ASIO **não fala com a rede**: ele sempre lê a memória compartilhada local. Quem usa a rede é o `laive-server`, em um de dois papéis (aba *Conexão → Laive Bridge*):

| Papel | Onde roda | O que faz |
| :--- | :--- | :--- |
| **Fonte** | Junto da mesa (X-USB) | Publica um stream com nome (ex.: `Master ST`): o Master, já com limiter e delay de sincronia. Só envia a quem assinou. Continua entregando ao driver, WASAPI e WAV locais. |
| **Destino** | PC do OBS/vMix | Escolhe um stream da lista pelo nome, recebe, compensa jitter e deriva e escreve em `Local\LaiveAudioShmV1`. O laço de mixagem local fica parado (só medidores). |

Fluxo: `X32 → [Fonte] → UDP → [Destino] → memória compartilhada → driver ASIO → OBS/vMix`.

### Pacote v3 (`laive_core::bridge::codec`)
Little-endian, 42 B de cabeçalho + payload cifrado + 16 B de tag (ChaCha20-Poly1305):
`[Magic "LA" (2)] [Versão=3 (1)] [Tipo (1)] [StreamId (4)] [Fluxo (1)] [Canais (1)] [Formato (1)] [0 (1)] [Seq (4)] [SampleRate (4)] [Timestamp µs (8)] [Tamanho payload (2)] [Nonce (12)] [Payload cifrado] [Tag (16)]`

- **Áudio (`Audio`, tipo 0):** até 8 canais por fluxo, `float32` (padrão em LAN, 120 frames = 2,5 ms) ou `int24` (25 % menos banda, 50 frames ≈ 1 ms para 8 canais).
- **Relatório (`Report`, tipo 1):** o destino devolve 1×/s `{recebidos, perdidos, atrasados, latência}`; é o que faz a fonte mostrar "Transmitindo".
- **Anúncio (`Announce`, tipo 2):** nome do stream (até 48 bytes), total de canais, de fluxos e o tipo (Master, Entradas, Cue), para a lista de seleção.
- **Inscrição (`Subscribe`, tipo 3):** assinatura periódica do destino; leva a porta de áudio e os outros IPv4 dele (para o caminho redundante automático).
- **Cifra e autenticação:** a chave deriva do **código da rede** (16 a 128 caracteres para novos pareamentos; o botão *Gerar código* cria 16 caracteres aleatórios) via **PBKDF2-SHA256** (200.000 iterações). O payload é cifrado e o cabeçalho inteiro é autenticado (AEAD): quem não tem o código não lê o áudio, não vê os streams e não injeta pacotes; mexer em qualquer campo invalida o pacote. O nonce é `sender aleatório (4 B) + contador (8 B)`: o contador evita repetição no mesmo emissor enquanto a chave está em uso. Pacote sem tag válida é descartado antes de qualquer interpretação.
- **Limites da segurança:** o código é compartilhado por toda a rede (sem chave por aparelho) e não há proteção contra repetição de pacote capturado além da janela de sequência. Código fraco continua sujeito a força bruta offline sobre uma captura.
- **Portas padrão:** **UDP 7321** (áudio) e **UDP 7322** (descoberta).

### Descoberta e Inscrição por Nome
- A **fonte anuncia** o stream a cada 2 s por broadcast: o global e o de cada placa, **calculado pela máscara real** dela (não presume `/24`).
- O **destino lista** os streams autenticados pelo mesmo código e, ao escolher um nome, envia `Subscribe` a cada segundo (estado "mole": expira em 5 s sem renovação).
- A inscrição é **pelo nome**, não pelo `StreamId` efêmero: se a fonte reinicia, o destino reassina automaticamente.
- **IP fixo (opcional):** para redes onde broadcast não atravessa (VLANs), a fonte envia diretamente ao IP configurado.

### Motor Remoto (32 canais)
O motor de mixagem pode rodar em **outra máquina** que a da mesa. Em *Conexão → Laive Bridge*, o campo *O que enviar / receber* escolhe o conteúdo:
- **Áudio final (estéreo):** o Master mixado vai ao driver do destino.
- **Entradas da mesa (32 canais):** a **fonte** (junto da X32) só captura a X-USB e publica `Entradas X32`. O **destino** recebe os 32 canais, os entrega às **entradas do motor local** e mixa ali, com o painel, as cenas e o EQ dele; o Master sai pelo driver ASIO desse PC. Enquanto recebe, a placa local fica desligada (não mistura com a rede) e volta ao parar.
- Na rede os 32 canais viajam como **4 fluxos de 8 canais em `int24`** (~37 Mbps, 50 frames ≈ 1 ms por pacote) com o mesmo número de sequência. O destino junta os fluxos antes do jitter buffer; se um se perde, o bloco inteiro é tratado como perdido e ocultado (nunca entra áudio com canais faltando).
- A fonte continua mixando localmente. Cada ponte publica um tipo por vez.

### Redundância (duas redes)
Para culto ao vivo, uma rede caída não pode derrubar a transmissão. O caminho extra é **automático**: o destino anuncia na inscrição todos os seus IPv4, e a fonte usa os que ela alcança diretamente (estão na sub-rede de alguma placa dela). Cada pacote é então enviado **duas vezes**, uma por rede. O campo *IP do destino na 2ª rede* continua existindo para forçar um caminho que a descoberta não achou. O destino descarta a cópia que chega depois, por número de sequência (janela de 1024 por fluxo): a cópia não conta como recebida nem como atrasada, e não aumenta o buffer. Se uma rede cai, a outra segue sem corte e sem reconfigurar. O destino devolve o relatório por todas as redes ativas, e a interface mostra *Redes ativas* (2 = redundante). Custo: o dobro de banda na fonte.
Requisito de rede: o destino precisa ter um IP em cada rede e a fonte, uma placa em cada uma. Não há comutação a fazer: os dois caminhos estão sempre ativos.

### Cue / PFL pela rede e latência do motor
- **Cue:** a fonte publica o barramento de monitoração (`Cue Técnico`, estéreo). O destino o toca na **saída de áudio escolhida nele** (fone do técnico). O motor segue o relógio da placa de som: enche a fila só até um bloco de 5 ms mais folga e reamostra a deriva.
- **Latência do motor:** *Conexão → Latência do motor de mixagem*: 20 ms (transmissão, padrão) ou **5 ms** (monitoração, mais CPU). A latência total ainda inclui a rede (reserva de jitter, mínimo 8 ms) e o buffer da placa de som, então o fone fica na casa de 20 a 30 ms, não menos de 10 ms.

### Segredo em disco, firewall e canais da placa
- O código da rede é gravado em `%APPDATA%\LaiveAudioDriverridge.json` **protegido por DPAPI** do Windows: só o mesmo usuário, nesta máquina, abre. Em outro sistema fica em texto.
- O instalador cria a regra de firewall *Laive Audio Driver* (entrada, redes privadas e de domínio, para o `laive-server.exe`) e o desinstalador a remove. Sem permissão de administrador o Windows pergunta na primeira execução.
- A tela mostra quantos canais a placa de entrada entrega. Se forem menos que os 32 da mesa, avisa que os demais ficam mudos (o modo compartilhado do Windows costuma limitar; use o driver ASIO da X-USB).

### Saída sem plugin ASIO (cabo virtual)
Um dispositivo de áudio WDM próprio exige um driver de kernel (WDK, assinatura EV, modo de teste) e **não foi feito**. Enquanto isso, o OBS sem plugin ASIO funciona escolhendo um cabo virtual (VB-Cable, Voicemeeter) como *Saída master* do Laive e capturando esse cabo no OBS como entrada de áudio. A tela detecta o cabo e mostra a dica.

### Jitter Buffer, Deriva de Relógio e Entrega
1. **Jitter buffer (`jitter.rs`):** reordena por sequência (com virada de 32 bits), oculta perda (mantém o último frame em decaimento suave; próximo bloco entra com fade-in) e dimensiona a reserva pela variação de atraso dos últimos 10 s (alvo = variação + 6 ms, entre 8 e 150 ms).
2. **Deriva de relógio (`resample.rs`):** reamostrador cúbico com controle PI mantém o nível do buffer no alvo, compensando diferenças de clock (ppm) e convertendo fontes em 44,1 kHz para 48 kHz.
3. **Entrega sincronizada (`shm.rs`):** lê `read_index` publicado pelo driver ASIO para deduzir o tamanho do buffer ativo (64–1024 frames) e manter a memória compartilhada preenchida com folga controlada. Em queda de rede, aplica rampa de silêncio (~2,7 ms) sem cliques e retoma automaticamente.

---

## 5. Camada de Abstração de Consoles (`MixerAdapter`) e Autenticação

- **Consoles (`laive-x32`):** o trait `MixerAdapter` isola o protocolo de controle da mesa. A implementação atual `X32OscAdapter` conecta na **Behringer X32** via OSC/UDP (porta `10023`), enviando `/xinfo`, `/xremote` (keep-alive), faders (`/ch/{n}/mix/fader`) e mutes (`/ch/{n}/mix/on`). Se a mesa não responder, o sistema entra automaticamente em modo simulação/local sem travar.
- **Autenticação (`auth.rs`):** validação opcional de tokens JWT do **WorkOS AuthKit** (RS256 via JWKS em cache local `workos-jwks.json`) tanto no handshake WebSocket quanto nas rotas HTTP do Co-piloto. Quando `WORKOS_CLIENT_ID` não está definido, o servidor opera em modo local aberto.
