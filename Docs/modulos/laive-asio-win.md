# Módulo `laive-asio-win` (`crates/laive-asio-win`) e Drivers Nativos (`drivers/`)

Implementação do driver virtual **ASIO 2.3 COM DLL (x64)** em Rust para Windows (`LaiveAudioASIO.dll`), além das bases multiplataforma em `drivers/`.

---

## 1. Driver Windows ASIO em Rust (`crates/laive-asio-win/src/lib.rs`)

- **Identidade COM:**
  - **CLSID:** `{7B92D4E1-4A12-4F8E-9C31-6A55D821E401}`
  - **Nome registrado:** `Laive Audio ASIO`
  - **Registro:** `HKLM\SOFTWARE\ASIO\Laive Audio ASIO` e `HKCR\CLSID\{...}` via `regsvr32 LaiveAudioASIO.dll`.
- **Formato de Áudio:**
  - 2 canais de entrada virtual para o host (vMix, Reaper, OBS via `obs-asio`).
  - **48 kHz**, `ASIOSTFloat32LSB` (`19`). Configure o aplicativo de captura para 48 kHz.
  - Buffers de 128 a 1.024 frames em passos de 64. A DLL seleciona o canal pelo índice solicitado pelo aplicativo e usa temporização por prazo e contagem de amostras.
- **Contrato de Memória Compartilhada (`Local\LaiveAudioShmV1`):**
  - Mapeia `LaiveSharedAudioRing` (`magic = 0x4C415645`, `version = 1`, `4096` frames estéreo intercalados).
  - A cada bloco lido e entregue ao callback `buffer_switch` do host ASIO, o driver **publica `read_index` atomicamente** para que o `laive-server` (e o receptor do *Laive Bridge*) sincronize a cadência de escrita para limitar o acúmulo de latência. Quando a fila esvazia, a DLL produz silêncio e volta a encher o buffer.
- **Vantagem:** por ser uma DLL COM em *user-mode*, não exige assinatura EV de driver de kernel nem *Test Mode* do Windows.

---

## 2. Diretório `drivers/`

Contém os contratos compartilhados e as bases de drivers nativos C/C++:
- **`drivers/shared/laive_shm.h`:** cabeçalho C definindo a struct `LaiveSharedAudioRing`, constantes (`LAIVE_SHM_MAGIC`, `LAIVE_RING_FRAMES = 4096`, `LAIVE_CHANNELS = 2`) e regras do consumidor/produtor.
- **`drivers/macos-coreaudio/`:** base e instruções do plugin **CoreAudio HAL (`AudioServerPlugIn`)** para macOS (`LaiveAudio.driver` em `/Library/Audio/Plug-Ins/HAL/`), consumindo `/laive_audio_pcm_v2`.
- **`drivers/windows-asio/`:** base CMake/C++ alternativa com Steinberg ASIO SDK (substituída na distribuição Windows atual pela implementação nativa em Rust `laive-asio-win`).
