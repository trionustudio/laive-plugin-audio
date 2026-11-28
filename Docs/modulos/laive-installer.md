# Módulo `laive-installer` (`crates/laive-installer`), `installer/` e `scripts/`

Responsável pelo empacotamento, instalação, registro do driver ASIO, criação de atalhos e desinstalação no Windows x64.

---

## 1. Instalador Autoextraível (`crates/laive-installer/src/main.rs`)

Binário Rust que embute em tempo de compilação:
- `dist/stage/payload.zip` (via `include_bytes!`)
- `installer/setup.ps1` (via `include_str!`)

Ao ser executado (`LaiveAudioDriver-Setup-0.1.0-x64.exe`):
1. Cria uma pasta temporária `%TEMP%\laive-audio-driver-setup`.
2. Extrai `payload.zip` e `setup.ps1`.
3. Executa `powershell.exe -NoProfile -ExecutionPolicy Bypass -File setup.ps1`.
4. Limpa a pasta temporária ao finalizar.

---

## 2. Scripts de Build e Instalação (`installer/`)

| Arquivo | Função |
| :--- | :--- |
| `build-installer.ps1` | Coleta os artefatos de release (`laive-server.exe`, `LaiveAudioASIO.dll`, `laive-desktop.exe`, `launch-laive.ps1`, `uninstall.ps1`, `ui/dist/*`), gera `dist/stage/payload.zip`, compila `laive-installer` e entrega `dist/LaiveAudioDriver-Setup-0.1.0-x64.exe`. |
| `setup.ps1` | Para eventual processo `laive-server`, instala os arquivos em `%LOCALAPPDATA%\LaiveAudioDriver`, cria pasta `recordings/`, gera `Registrar-Driver-ASIO-Admin.bat`, cria atalhos no Menu Iniciar e Área de Trabalho, registra entrada de desinstalação em `HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\LaiveAudioDriver`, tenta registrar `LaiveAudioASIO.dll` via `regsvr32` (elevado) e inicia o aplicativo. |
| `launch-laive.ps1` | Script de lançamento usado pelos atalhos do Windows. |
| `uninstall.ps1` | Remove atalhos, registro de desinstalação e arquivos instalados. |
| `LaiveAudioDriver.iss` | Script de definição para empacotamento alternativo via Inno Setup. |

---

## 3. Scripts Auxiliares (`scripts/`)
- `install-windows.ps1` — automação de instalação/registro em ambiente de desenvolvimento Windows.
- `testar.ps1` — rotina de execução rápida de testes e verificação local.
