# Módulo `laive-desktop` (`crates/laive-desktop`)

Aplicativo desktop nativo para Windows (`#![windows_subsystem = "windows"]`) que encapsula a interface web em uma janela **WebView2** sem barra de título do sistema, proporcionando experiência de aplicativo dedicado.

## Dependências Principais
- `tao` — criação e gerenciamento da janela sem decorações (`with_decorations(false)`, maximizada por padrão, tamanho mínimo `900×560`).
- `wry` — hospedagem do WebView2 com contexto persistente em `%LOCALAPPDATA%\LaiveAudioDriver\webview`.

---

## Comportamento (`src/main.rs`)

1. **Inicialização Automática do Backend (`ensure_server`):**
   - Verifica via TCP se `127.0.0.1:7320` já está respondendo.
   - Caso contrário, inicia `laive-server.exe` localizado na mesma pasta do executável com a flag `CREATE_NO_WINDOW` (`0x0800_0000`) para não abrir janela de terminal, aguardando até 8 segundos pela disponibilidade da porta.
2. **Ponte IPC para Controles de Janela:**
   - Expõe comandos via `with_ipc_handler` para o componente `WindowControls` da UI:
     - `"drag"` → `window.drag_window()`
     - `"min"` → `window.set_minimized(true)`
     - `"max"` → alterna `window.set_maximized(...)`
     - `"close"` → encerra o loop de eventos e fecha a janela.
3. **Carregamento da UI:** abre `http://localhost:7320`, mantendo o mesmo código React/TypeScript servido também aos navegadores móveis na rede local.
