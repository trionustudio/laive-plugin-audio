# Histórico de mudanças

Todas as mudanças relevantes do Laive Áudio Driver. O formato segue o [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/) e as versões seguem o [versionamento semântico](https://semver.org/lang/pt-BR/).

## [0.1.0] - 2026-11-29

Primeira pré-release pública, com instaladores sem assinatura de código.

### Adicionado
- Motor de áudio com mixagem de até 32 canais, EQ de 3 bandas, compressor, gate, efeitos, subgrupos, limiter e medição de loudness BS.1770-4.
- Automação: assistente de nível, automixer de fala e auto-ducking.
- Monitor de áudio por regras e Co-piloto de mixagem (IA) somente leitura.
- Integração com a Behringer X32 por OSC e por USB.
- Laive Bridge: transporte de áudio entre duas máquinas por UDP, com cifragem autenticada.
- Painel web e desktop (React + TypeScript), com acesso remoto opcional por WorkOS.
- Driver virtual `Laive Audio ASIO` para Windows e driver CoreAudio HAL `Laive Audio` para macOS.
- Instalador Windows x64 (`.exe`) e instalador macOS universal (`.pkg`).

### Observações
- Os instaladores desta versão não têm assinatura de código. O Windows (SmartScreen) e o macOS (Gatekeeper) exibem um aviso na primeira execução. As instruções estão no [README](README.md#instalação).
