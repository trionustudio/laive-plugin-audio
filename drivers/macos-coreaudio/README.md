# Laive Audio Driver — macOS CoreAudio HAL (`AudioServerPlugIn`)

Este diretório armazena o driver virtual nativo para **macOS** (`LaiveAudio.driver`), que expõe a saída `ST Master` do **Laive Áudio Driver** diretamente como dispositivo de áudio nativo para o **OBS Studio**, Logic e demais apps do macOS.

## Como funciona
- Implementa a interface `AudioServerPlugInDriverInterface` do CoreAudio (sem necessidade de kext / extensão de kernel).
- Lê os blocos PCM estéreo (48 kHz, `float32`) do *Lock-Free Ring Buffer* definido em `../shared/laive_shm.h` via POSIX Shared Memory (`/laive_audio_v1`).
- Instalado em `/Library/Audio/Plug-Ins/HAL/LaiveAudio.driver`.

## Compilação e Instalação no Mac
No macOS (com Xcode Command Line Tools):
1. Compilar o bundle `LaiveAudio.driver` apontando para o framework `CoreAudio` e `CoreFoundation`.
2. Copiar para `/Library/Audio/Plug-Ins/HAL/`.
3. Reiniciar o serviço de áudio do sistema:
   ```bash
   sudo killall -9 coreaudiod
   ```
4. Abrir o **OBS Studio** e selecionar **Laive Audio (48 kHz)** como fonte de Captura de Entrada de Áudio.
