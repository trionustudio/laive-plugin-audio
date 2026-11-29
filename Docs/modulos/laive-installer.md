# Módulo `laive-installer`

O comando `cargo run --locked -p laive-installer` executa o empacotador Windows. O crate compila e roda seus testes em um checkout limpo. O empacotamento usa o código da revisão atual e o lockfile npm.

## Windows x64

`installer/build-installer.ps1` compila o servidor, o Desktop, a DLL ASIO e o painel. O Inno Setup registra a DLL durante a instalação e coloca os arquivos em Program Files. O atalho inicializa o Desktop, que verifica a identidade do servidor local antes de abrir o painel. O instalador remove a regra ampla que versões anteriores criavam. O tráfego do Bridge depende das regras UDP da rede onde será usado.

## macOS

`installer/build-macos-pkg.sh` empacota o servidor universal, o launcher, o painel e o driver HAL. O launcher (`installer/LaiveAudioDriverLauncher.m`) inicia o motor e mostra o painel em uma janela nativa com `WKWebView`. Links externos abrem no navegador, e o painel remoto HTTPS também. A geração para release exige as identidades de assinatura e o acesso de notarização da Apple.

## Release

O workflow de release compila os dois instaladores a partir da mesma revisão. Releases por tag exigem as credenciais de assinatura de cada plataforma. Consulte o [README principal](../../README.md) para as variáveis e os comandos.
