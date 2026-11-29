# Laive Audio Driver — Windows ASIO COM DLL (`Laive Audio ASIO`)

Este diretório armazena o driver **ASIO User-Mode COM DLL** para **Windows 10/11 (x64)**, reconhecido nativamente pelo **vMix**, **Reaper** e **OBS Studio** (via plugin `obs-asio`).

## Como funciona
- Implementa a interface `IASIO` (Steinberg ASIO SDK) em uma DLL COM x64 (`LaiveAudioASIO.dll`).
- Registrado no Windows via `regsvr32 LaiveAudioASIO.dll` sob `HKEY_LOCAL_MACHINE\SOFTWARE\ASIO\Laive Audio ASIO`.
- Consome os blocos PCM estéreo (48 kHz, `float32`) da memória compartilhada `Local\LaiveAudioShmV1` definida em `../shared/laive_shm.h` (no modo 2 máquinas, o *Laive Bridge* do `laive-server` recebe o áudio por UDP e escreve nessa mesma memória; o driver não fala com a rede e publica o `read_index` a cada bloco lido).

## Pré-requisitos de Build no Windows
- Visual Studio 2022 (Desktop development with C++) + CMake.
- Steinberg ASIO SDK (baixado do site da Steinberg e apontado via `-DASIO_SDK_DIR=...`).
