# Laive Áudio Driver

**Mixagem de transmissão ao vivo, do console ao OBS Studio e ao vMix, em um único aplicativo para Windows e macOS.**

O Laive Áudio Driver pega o áudio da sua mesa **Behringer X32**, mixa tudo de forma independente da sala (PA) e entrega o resultado como uma placa de áudio virtual para o **OBS Studio**, o **vMix** ou o **Reaper**. Ele substitui a combinação Dante + DAW externa, que costuma ser cara e difícil de operar por equipes de voluntários.

> O Laive é o mixer da **transmissão**. Ele é independente da mixagem da sala e nunca controla os faders da X32.

---

## Sumário

- [O que ele faz](#o-que-ele-faz)
- [Como funciona](#como-funciona)
- [Requisitos](#requisitos)
- [Instalação](#instalação)
- [Primeira configuração](#primeira-configuração)
- [Configurar o OBS Studio e o vMix](#configurar-o-obs-studio-e-o-vmix)
- [Operar com duas máquinas (Laive Bridge)](#operar-com-duas-máquinas-laive-bridge)
- [Controlar pelo celular ou tablet](#controlar-pelo-celular-ou-tablet)
- [Co-piloto de mixagem (IA)](#co-piloto-de-mixagem-ia)
- [Acesso remoto com login (WorkOS)](#acesso-remoto-com-login-workos)
- [Portas e firewall](#portas-e-firewall)
- [Onde ficam seus dados](#onde-ficam-seus-dados)
- [Solução de problemas](#solução-de-problemas)
- [Para desenvolvedores](#para-desenvolvedores)
- [Documentação técnica](#documentação-técnica)

---

## O que ele faz

- **Driver de áudio virtual.** Aparece como dispositivo de áudio no OBS, no vMix e no Reaper: `Laive Audio ASIO` no Windows e `Laive Audio` (CoreAudio HAL) no macOS.
- **Mixagem individual de até 32 canais.** Faders, EQ de 3 bandas com presets, compressor, gate, efeitos (reverb e delay), subgrupos, delay de sincronia com o vídeo (lip-sync) e limiter.
- **Cenas rápidas.** Troque o estado do culto ou do evento com um clique ou com as teclas `1` a `9`, com transição suave (fade).
- **Loudness e proteção.** Medição BS.1770-4 (LUFS e True Peak), limiter com lookahead e alvo de `-14 LUFS`.
- **Automação.** Assistente de nível, automixer de fala e auto-ducking.
- **Monitor de áudio.** Alertas para clipping, true peak acima do teto, desvio de loudness, silêncio prolongado e fase invertida.
- **Monitoramento independente (Cue/PFL).** O técnico ouve o Solo no fone sem que o áudio vaze para a transmissão.
- **Co-piloto de mixagem (IA).** Um assistente que lê o estado do mix e as medições e dá conselhos. Ele nunca altera o mix sozinho.
- **Painel em qualquer tela.** Aplicativo desktop, ou navegador/PWA no celular e no tablet, pela rede local.
- **Gravação local** do Master em WAV.

O áudio **nunca depende de login nem de internet**. Se a conexão externa cair, o Master continua chegando ao OBS ou ao vMix.

---

## Como funciona

```
Behringer X32 ──USB──► Laive (motor DSP) ──► Laive Audio ASIO / CoreAudio ──► OBS Studio / vMix
                           ▲
         Painel (desktop, celular, tablet) ── http://localhost:7320
```

Há quatro formas de operar, conforme a distância entre a mesa e o computador da transmissão:

| Cenário | Quando usar | Como |
| --- | --- | --- |
| **A. Máquina única** | A mesa fica a até ~5 m do computador da live | X32 conectada por USB (placa X-USB) ao computador que roda o Laive e o OBS ou vMix |
| **B. Duas máquinas (Laive Bridge)** | A mesa fica longe do computador da live | Uma máquina **Fonte** junto da mesa envia o áudio pela rede cabeada para uma máquina **Destino**, que roda o OBS ou o vMix |
| **C. Operador e técnico** | Duas pessoas operam ao mesmo tempo | O técnico controla o painel de outro notebook, tablet ou celular, pela rede local |
| **D. Mixagem na X32 (OSC)** | A mixagem da live já é feita num bus estéreo da X32 | O Laive se conecta por OSC à mesa, captura o estéreo e aplica o acabamento (loudness, limiter, lip-sync) |

---

## Requisitos

| Item | Requisito |
| --- | --- |
| Windows | Windows 10 ou 11 (x64) |
| macOS | Apple Silicon ou Intel (instalador universal) |
| CPU | Intel Core i3 recente, Apple M1 ou equivalente. A mixagem de 32 canais a 48 kHz consome em geral de 5% a 10% de CPU. |
| Áudio | 48 kHz. Fontes em 44,1 kHz são reamostradas automaticamente no Bridge. |
| Rede (Bridge) | Cabo Ethernet **Gigabit**. O Wi-Fi serve apenas para controlar o painel. |
| Mesa | Behringer X32 (outros consoles virão pela camada de adaptadores) |
| Windows (recomendado) | Plano de energia *Alto desempenho* e suspensão seletiva de USB desativada |

---

## Instalação

Baixe o instalador mais recente na página de **[Releases](https://github.com/trionustudio/laive-plugin-audio/releases)**.

> Se ainda não houver uma release publicada, baixe o instalador do último build em **Actions → Build e release dos instaladores → Artifacts**. Esses builds não são assinados e o sistema vai exibir um aviso de segurança. Veja as orientações abaixo.

### Windows

1. Baixe `LaiveAudioDriver-Setup-<versão>-x64.exe`.
2. Execute o instalador. Ele copia os arquivos para `Program Files`, registra o driver `Laive Audio ASIO` e cria os atalhos do aplicativo.
3. Abra o **Laive Audio Driver** pelo atalho. O aplicativo inicia o motor de áudio e abre o painel.

**Atualizando de uma versão antiga** (que ficava em Local AppData): feche o motor e desinstale a versão anterior em *Configurações → Aplicativos → Aplicativos instalados* antes de instalar a nova.

**Aviso do SmartScreen:** builds sem assinatura mostram "O Windows protegeu o computador". Clique em *Mais informações → Executar assim mesmo*. Releases assinadas não exibem esse aviso.

### macOS

1. Baixe `LaiveAudioDriver-<versão>-macOS.pkg`.
2. Abra o `.pkg` e siga o instalador. Ele instala:
   - `/Applications/Laive Audio Driver.app`
   - `/Library/Audio/Plug-Ins/HAL/LaiveAudio.driver`
3. Ao final, o instalador reinicia o `coreaudiod` para o macOS reconhecer o novo dispositivo de áudio.
4. Abra o **Laive Audio Driver** na pasta Aplicativos. O app inicia o motor e abre o painel em uma janela própria. Se o painel remoto HTTPS estiver configurado, ele abre no navegador, para o login funcionar.

**Aviso do Gatekeeper:** se o `.pkg` não for de uma release assinada e notarizada, o macOS bloqueia a abertura. Clique com o botão direito no arquivo e escolha **Abrir**, ou libere em *Ajustes do Sistema → Privacidade e Segurança → Abrir mesmo assim*.

**Permissão de microfone:** na primeira execução, autorize o acesso ao áudio quando o macOS pedir. Sem essa permissão, o Laive não captura a X32.

---

## Primeira configuração

Abra o painel (`http://localhost:7320`, ou o próprio aplicativo desktop) e vá para a tela **Conexão**.

### 1. Escolha como o áudio chega ao Laive

No campo de transporte, selecione uma das opções:

| Opção | Use quando |
| --- | --- |
| **USB local (X-USB no computador da live)** | A X32 está ligada por USB neste computador (cenário A) |
| **OSC na X32 + captura L-R** | Você mixa a live num bus estéreo da X32 e o Laive captura esse par (cenário D) |
| **Laive Bridge (2 máquinas na rede local)** | A mesa está longe e o áudio vem pela rede (cenário B) |

### 2. Escolha os dispositivos de áudio

Em **Áudio**, selecione a **Entrada** (a X32 ou a placa X-USB) e, se quiser ouvir o Solo/PFL no fone, a **Saída** local.

### 3. Informe o IP da X32 (modo OSC)

Em **Behringer X32 e rede**, digite o IP da mesa, por exemplo `192.168.1.50`. Você encontra o IP no menu *Setup → Network* da X32. O computador e a mesa precisam estar na mesma rede.

### 4. Ajuste a latência e o lip-sync

- **Latência do motor de mixagem:** use o valor mais baixo que fique estável no seu computador.
- **Delay de sincronia com o vídeo:** compense o atraso da câmera para a voz e a imagem ficarem em sincronia.

### 5. Monte seus canais e cenas

Organize os bancos de canais, crie subgrupos, ajuste EQ e dinâmica e salve cenas. Tudo é gravado automaticamente no disco.

---

## Configurar o OBS Studio e o vMix

O Laive entrega o **Master estéreo (ST)** a 48 kHz.

### OBS Studio

**Windows:** o OBS usa o driver ASIO pelo plugin `obs-asio`.

1. Instale o plugin [obs-asio](https://github.com/Andersama/obs-asio).
2. No OBS, adicione uma fonte **Captura de entrada de áudio ASIO**.
3. Em *Dispositivo*, selecione **Laive Audio ASIO** e atribua os canais 1 e 2 (esquerdo e direito).

**macOS:** o dispositivo do Laive aparece como entrada de áudio comum.

1. No OBS, adicione uma fonte **Captura de entrada de áudio**.
2. Selecione o dispositivo **Laive Audio** na lista.

Dica: no OBS, em *Configurações → Áudio*, use **48 kHz**.

### vMix (Windows)

1. Abra *Settings → Audio*.
2. Em *Audio Input*, adicione uma entrada **ASIO** e selecione **Laive Audio ASIO**.
3. Defina a taxa de amostragem em **48 kHz**.

> Mantenha o Laive aberto durante a transmissão. O driver só recebe áudio enquanto o motor está rodando.

---

## Operar com duas máquinas (Laive Bridge)

Use quando a mesa fica longe do computador da live. O **Laive Bridge** envia o áudio por UDP, com cifragem autenticada (ChaCha20-Poly1305), compensação de jitter e reamostragem automática.

1. Conecte as duas máquinas por **cabo Ethernet Gigabit**, na mesma rede.
2. **Máquina junto da mesa (Fonte):** em *Conexão*, escolha o transporte **USB local** e, no painel do Bridge, selecione o perfil **Fonte (junto da mesa)**. Ela publica o Master na rede com um nome de stream.
3. **Máquina da live (Destino):** instale o Laive, escolha o perfil **Destino (PC do OBS / vMix)** e inicie o pareamento. Confira o PIN de quatro dígitos nas duas telas e aceite o pedido na Fonte. Para configurar manualmente, informe no Destino o código de rede da Fonte e selecione o stream.
4. Configure o OBS ou o vMix no Destino, como na seção anterior.
5. Libere UDP `7321` para áudio, `7322` para descoberta e `7323` para pareamento no firewall das duas máquinas. Veja [Portas e firewall](#portas-e-firewall).

O painel do Bridge mostra o par conectado, a latência e as perdas de pacotes.

---

## Controlar pelo celular ou tablet

O painel é uma página web responsiva que também funciona como PWA em Android e iOS.

- **Na própria máquina do Laive:** abra `http://localhost:7320`.
- **Em outro aparelho:** por padrão, o servidor escuta apenas em loopback (`127.0.0.1`) por segurança. Para operar de outro dispositivo, use um proxy HTTPS com login, conforme [Acesso remoto com login (WorkOS)](#acesso-remoto-com-login-workos).

---

## Co-piloto de mixagem (IA)

O Co-piloto fica na aba **Assistente**. Ele lê o estado do mix e as medições em tempo real e explica problemas, como voz abafada, loudness fora do alvo ou clipping. **Ele nunca altera o mix.**

Para ativá-lo, defina a variável de ambiente `ANTHROPIC_API_KEY` com a sua chave da API da Anthropic antes de iniciar o Laive. Para trocar o modelo, defina `LAIVE_COPILOT_MODEL`.

No Windows, a chave também pode vir do ambiente do usuário:

```powershell
setx ANTHROPIC_API_KEY "sua-chave-aqui"
```

Reinicie o Laive depois de definir a variável. Sem a chave, o restante do aplicativo funciona normalmente.

---

## Acesso remoto com login (WorkOS)

Para operar de outros aparelhos, publique o painel atrás de um proxy reverso HTTPS na mesma máquina do Laive e proteja o acesso com **WorkOS AuthKit**. O proxy deve encaminhar HTTP e WebSocket para `http://127.0.0.1:7320`. Mantenha a porta `7320` em loopback e nunca a exponha diretamente.

Variáveis de ambiente do processo do Laive:

| Variável | Para que serve |
| --- | --- |
| `LAIVE_PUBLIC_ORIGIN` | Origem HTTPS pública do painel, por exemplo `https://laive.example.com` |
| `WORKOS_CLIENT_ID` | Client ID do WorkOS |
| `WORKOS_ISSUER` | Valor exato de `issuer` do seu ambiente WorkOS |
| `WORKOS_API_HOSTNAME` | Domínio da Authentication API |
| `WORKOS_PERMISSION` | (Opcional) Permissão exigida. O padrão é `audio:operate`. |
| `WORKOS_AUDIENCE` | (Opcional) Necessária apenas se o template JWT adicionar a claim `aud` |

O guia completo, com exemplos, está em [Docs/05-workos-login.md](Docs/05-workos-login.md).

---

## Portas e firewall

| Porta | Protocolo | Uso | Exposição |
| --- | --- | --- | --- |
| `7320` | TCP | Painel HTTP e WebSocket | Apenas loopback (`127.0.0.1`) |
| `7321`, `7322` | UDP | Laive Bridge (áudio e descoberta) | Libere só na rede e nas máquinas do Bridge |
| `7323` | UDP | Pareamento do Laive Bridge | Libere só na rede e nas máquinas que serão pareadas |
| `10023` | UDP | OSC da Behringer X32 | Rede local da mesa |

O instalador do Windows **não** cria regras amplas de firewall. Crie regras limitadas às portas e às redes que você usa.

---

## Onde ficam seus dados

O Laive grava presets de EQ, layout de bancos e canais, cenas e a configuração do Bridge em disco, de forma atômica, para não corromper arquivos se a energia cair.

| Sistema | Pasta |
| --- | --- |
| Windows | `%APPDATA%\LaiveAudioDriver` |
| macOS e Linux | `~/.local/share/laive-audio-driver` |

Faça backup dessa pasta antes de reinstalar ou de trocar de computador.

---

## Solução de problemas

| Sintoma | O que verificar |
| --- | --- |
| O painel não abre | Confirme que o Laive está em execução e que nenhum outro programa usa a porta `7320`. |
| O OBS ou o vMix não enxerga o dispositivo | No Windows, reinstale o Laive como administrador para registrar o driver ASIO. No macOS, reinstale o `.pkg` ou reinicie o computador. |
| Sem áudio no OBS ou vMix | Confirme que o Laive está aberto, que a entrada correta está selecionada em *Conexão* e que o medidor do Master mostra sinal. |
| Estalos ou falhas no áudio | Aumente a latência do motor, use o plano de energia *Alto desempenho* e feche programas pesados. |
| Sem áudio da X32 no macOS | Autorize o acesso ao microfone em *Ajustes do Sistema → Privacidade e Segurança → Microfone*. |
| O Bridge não conecta | Confira o cabo Gigabit, o firewall (UDP `7321` e `7322`, mais `7323` se usar pareamento) e se as duas máquinas estão na mesma rede. |
| O macOS bloqueia o instalador | Use o botão direito → **Abrir** ou libere em *Privacidade e Segurança*. |
| Co-piloto indisponível | Verifique se `ANTHROPIC_API_KEY` está definida no ambiente do processo e reinicie o Laive. |

---

## Para desenvolvedores

### Estrutura do projeto

| Caminho | Conteúdo |
| --- | --- |
| `crates/laive-core` | Modelo de estado do mixer, protocolo Laive Bridge e contratos WebSocket |
| `crates/laive-dsp` | Motor DSP em tempo real: HPF, EQ, compressor, gate, efeitos, subgrupos, loudness, limiter, lip-sync, automixer e auto-ducking |
| `crates/laive-x32` | Trait `MixerAdapter` e cliente OSC da X32 (UDP `10023`) |
| `crates/laive-server` | Host principal: motor de áudio, HTTP/WebSocket, Bridge, Co-piloto e persistência |
| `crates/laive-asio-win` | Driver ASIO (COM DLL) para Windows |
| `crates/laive-desktop` | Janela desktop do Windows (WebView2) |
| `crates/laive-installer` | Empacotamento do instalador do Windows |
| `ui/` | Interface React 19 + TypeScript + Vite (desktop e PWA) |
| `drivers/macos-coreaudio` | Driver virtual CoreAudio HAL (`LaiveAudio.driver`) |
| `drivers/windows-asio` | Contratos do driver ASIO |
| `installer/` | Scripts e definições dos instaladores (Windows e macOS) |
| `Docs/` | Documentação técnica e especificação |

### Executar localmente

Na raiz do repositório, compile a interface com o lockfile usado no CI e inicie o motor:

```sh
npm --prefix ui ci
npm --prefix ui run build
cargo run --locked -p laive-server
```

O painel fica em `http://localhost:7320`. Para desenvolver a interface com recarga automática, rode `npm --prefix ui run dev` e abra `http://127.0.0.1:5173/`.

### Testes

```sh
cargo test --workspace --all-targets --locked
```

### Gerar instaladores

| Sistema | Comando na raiz do repositório | Saída |
| --- | --- | --- |
| Windows x64 | `./installer/build-installer.ps1` (exige Rust MSVC, Node.js e Inno Setup 6.3 ou mais recente) | `dist/windows/LaiveAudioDriver-Setup-<versão>-x64.exe` |
| macOS | `bash installer/build-macos-pkg.sh` (exige Xcode, Node.js e os targets Rust `aarch64-apple-darwin` e `x86_64-apple-darwin`) | `dist/macos/LaiveAudioDriver-<versão>-macOS.pkg` |

O script do macOS só funciona em um Mac. Sem um Mac, use o GitHub Actions.

### Build e release no GitHub Actions

O [workflow de release](.github/workflows/release-macos.yml) roda a cada push na `main`, em pull requests e em tags `v*`. Ele executa os testes e gera os dois instaladores.

- **Push ou execução manual:** gera instaladores **sem assinatura**, disponíveis em *Actions → run → Artifacts*.
- **Tag `v<versão>`:** gera instaladores **assinados**, notariza o do macOS e publica ambos em uma release do GitHub. A tag deve coincidir com a versão do workspace Rust.

Para publicar uma release:

```sh
git tag v0.1.0
git push origin v0.1.0
```

Secrets exigidos para releases por tag:

- **Windows:** `LAIVE_WINDOWS_PFX_BASE64` e `LAIVE_WINDOWS_PFX_PASSWORD`. Localmente, `-RequireSigning` usa `LAIVE_WINDOWS_CERT_THUMBPRINT`, que aponta para uma identidade de assinatura em `CurrentUser\My`.
- **macOS:** `LAIVE_MACOS_APP_IDENTITY`, `LAIVE_MACOS_INSTALLER_IDENTITY`, `LAIVE_MACOS_P12_BASE64`, `LAIVE_MACOS_P12_PASSWORD`, `LAIVE_NOTARY_KEY_BASE64`, `LAIVE_NOTARY_KEY_ID` e `LAIVE_NOTARY_ISSUER`. O P12 deve conter os certificados Developer ID Application e Installer com as respectivas chaves privadas. Isso exige uma conta Apple Developer.

---

## Documentação técnica

Toda a documentação detalhada está em [`Docs/`](Docs/README.md):

- [**Manual de operação**](Docs/MANUAL-OPERACAO.md): instalação com dois Macs, configuração, mixagem, rotina de culto e solução de problemas
- [Documento institucional](Docs/00-documento-institucional.md)
- [Visão geral, topologias e requisitos](Docs/01-visao-geral-e-requisitos.md)
- [Arquitetura de driver, motor de áudio e rede](Docs/02-arquitetura-driver-e-rede.md)
- [Cadeia DSP, automação e interface](Docs/03-dsp-automacao-e-ui.md)
- [Design system (LADS v2)](Docs/04-design-system-ui-ux.md)
- [Login com WorkOS](Docs/05-workos-login.md)
- [Documentação por módulo](Docs/README.md#documentação-detalhada-por-módulo-docsmodulos)
