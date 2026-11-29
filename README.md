# Laive Áudio Driver

Solução multiplataforma (**macOS + Windows**) de driver virtual de áudio, mixagem individual e supervisório remoto para integrar a **Behringer X32** (e consoles futuros) ao **OBS Studio** e **vMix** em transmissões ao vivo.

## Estrutura do Projeto

- `Docs/` — Documentação técnica completa e especificação arquitetural.
- `crates/laive-core` — Modelo de estado do mixer, protocolo binário **Laive Bridge** (UDP/PCM) e contratos WebSocket.
- `crates/laive-dsp` — Motor DSP em tempo real: HPF, EQ 3 bandas com presets, Compressor, Gate, FX Reverb/Delay, Subgrupos, Loudness (LUFS/True Peak), Limiter, Delay Lip-Sync, Automixer/Auto-Ducking e barramento duplo (`ST` + `Cue/PFL`).
- `crates/laive-x32` — Trait `MixerAdapter` e cliente OSC para **Behringer X32** (porta UDP `10023`).
- `crates/laive-server` — Host principal: motor de áudio + servidor HTTP/WebSocket para o **Painel Desktop** e **Mobile (Android/iOS)** na rede local.
- `ui/` — Interface **React + TypeScript + Vite** responsiva (Desktop + PWA Mobile).
- `drivers/macos-coreaudio` — Base do driver virtual **CoreAudio HAL (`AudioServerPlugIn`)** para macOS (`LaiveAudio.driver`).
- `drivers/windows-asio` — Base do driver **ASIO COM DLL** (`Laive Audio ASIO`) para Windows (vMix / `obs-asio`).

## Executar localmente

Na raiz do repositório, compile a interface com o lockfile usado no CI e inicie o motor.

```sh
npm --prefix ui ci
npm --prefix ui run build
cargo run --locked -p laive-server
```

O painel local fica em `http://localhost:7320`. O acesso remoto depende de WorkOS e de um proxy HTTPS na mesma máquina. Consulte o [guia de configuração](Docs/05-workos-login.md).

## Gerar instaladores

| Sistema | Comando na raiz do repositório | Saída |
| --- | --- | --- |
| Windows x64 | `./installer/build-installer.ps1` com Rust MSVC, Node.js e Inno Setup 6.3 ou mais recente | `dist/windows/LaiveAudioDriver-Setup-<versão>-x64.exe` |
| macOS | `bash installer/build-macos-pkg.sh` com Xcode, Node.js e os targets Rust `aarch64-apple-darwin` e `x86_64-apple-darwin` | `dist/macos/LaiveAudioDriver-<versão>-macOS.pkg` |

O instalador Windows registra o ASIO a partir de Program Files e cria atalhos para o aplicativo Desktop. Para migrar da instalação antiga em Local AppData, encerre o motor e desinstale a versão anterior em Aplicativos Instalados. O Bridge UDP requer regras de firewall limitadas às portas e às redes da instalação quando usado entre máquinas. A interface local usa loopback.

O [workflow de release](.github/workflows/release-macos.yml) testa e empacota ambos os sistemas a partir da revisão da tag. Uma tag `v<versão>` deve coincidir com a versão do workspace Rust. A publicação exige as credenciais abaixo.

- Windows requer os secrets `LAIVE_WINDOWS_PFX_BASE64` e `LAIVE_WINDOWS_PFX_PASSWORD`. Localmente, `-RequireSigning` usa `LAIVE_WINDOWS_CERT_THUMBPRINT`, apontando para uma identidade de assinatura no repositório `CurrentUser\My`.
- macOS requer `LAIVE_MACOS_APP_IDENTITY`, `LAIVE_MACOS_INSTALLER_IDENTITY`, `LAIVE_MACOS_P12_BASE64`, `LAIVE_MACOS_P12_PASSWORD`, `LAIVE_NOTARY_KEY_BASE64`, `LAIVE_NOTARY_KEY_ID` e `LAIVE_NOTARY_ISSUER`. O P12 deve conter os certificados Developer ID Application e Installer com as respectivas chaves privadas.
