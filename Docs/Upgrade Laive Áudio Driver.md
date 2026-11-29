<img src="https://r2cdn.perplexity.ai/pplx-full-logo-primary-dark%402x.png" style="height:64px;margin-right:32px"/>

# estou criando um audio driver que vai substituir o uso do Dante para transmissões ao vivo (lives). O audio vem da mesa Behringer x32 e uso o OBS Studio/VMix Studio para transmissão, logo, este driver deve se comunicar com estes studios de transmissão. Logo, não quero um drive complexo, mas com tudo o que é necessário para o áudio ser transmitido de forma limpa e com alta qualidade. quais todos os recursos e funcionalidades que este driver precisa ter? veja em anexo o que eu já estruturei.

Seu projeto já está bem encaminhado: a separação entre **motor de áudio**, **driver virtual**, **bridge de rede** e **painel de controle** é a arquitetura correta. Para substituir Dante em lives com X32 + OBS/vMix, porém, o driver precisa ir além de “capturar e mixar”: ele precisa ser **estável ao vivo, previsível, recuperável após falhas e simples de operar por voluntários**. A X32 entrega até 32 canais de entrada e saída por USB a 24 bits/48 kHz, e o vMix aceita fontes ASIO multicanal — o que valida a base técnica escolhida.[^1_1][^1_2][^1_3]

## Recursos essenciais — MVP

Estes são os itens que eu consideraria obrigatórios para a primeira versão realmente usável em uma live:


| Área | Recursos necessários |
| :-- | :-- |
| Captura da X32 | Captura de 32 canais via X-USB a 48 kHz/24 bits; detecção de conexão/desconexão USB; seleção de canais ativos; rótulos e cores importados da X32. [^1_4][^1_2] |
| Driver virtual | Dispositivo estéreo `Laive Audio` visível no OBS/vMix; pelo menos 2 canais de saída para transmissão; latência estável; reinício seguro sem fechar o OBS. [^1_1][^1_4] |
| Mixagem | Faders, mute, solo/PFL, pan/balance, stereo-link, ganho/trim e medidores por canal; subgrupos para Vozes, Banda, Pregação e Ambiência. [^1_1] |
| Processamento | HPF, EQ básico, compressor, gate/expander e limitador no master; presets por tipo de fonte, como fala, louvor, bateria e ambiência. [^1_1] |
| Saída para live | Master estéreo com limiter de segurança, normalização para aproximadamente -14 LUFS e controle de delay para sincronia com vídeo. [^1_1][^1_4] |
| Monitoração | Barramento Cue/PFL separado do Master; fone local no host; solo nunca deve ir para a transmissão. [^1_4] |
| Controle remoto | Painel desktop e web/PWA via WebSocket; perfis “Voluntário” e “Técnico”; medidores, faders, mute, cenas e status de conexão. [^1_1][^1_4] |
| Cenas | Cenas nomeadas, por exemplo “Abertura”, “Louvor”, “Palavra”, “Oração” e “Encerramento”; transições suaves de níveis, mutes e processamento. [^1_1] |
| Segurança | Proteção contra clipping, limitador sempre ativo, mute de emergência, retorno ao último estado válido e registro de falhas. |
| Diagnóstico | Status da X32, USB, rede, driver, buffer, perda de pacotes, CPU, latência e medidores; logs técnicos sem expor detalhes ao voluntário. |

## O que falta na sua estrutura

Seus dois documentos cobrem bem a visão de produto e a arquitetura, mas há algumas lacunas importantes para um produto de missão crítica em live:

- **Failover e resiliência**: o que acontece se a X-USB cair, o Bridge perde rede, o computador reinicia ou o OBS/vMix fecha? O sistema precisa reconectar automaticamente, manter o último mix e alertar o operador.
- **Clock e sincronia**: falta definir explicitamente quem é o *clock master* — a X32, o Bridge ou o host do driver — e como evitar drift entre os canais.
- **Política de buffer**: o documento cita 128–256 samples, mas o padrão deve ser adaptativo: começar seguro, medir instabilidade e ajustar sem interromper o áudio.
- **Roteamento flexível**: além de 32 entradas, o produto precisa permitir escolher quais canais vão para quais subgrupos, quais ficam apenas no PA e quais entram na live.
- **Talkback e retorno**: em muitas igrejas, o técnico precisa falar com o palco, ouvir retorno de câmeras ou receber áudio de um segundo local. Isso pode ser v2, mas a arquitetura deve prever.
- **Backup de cena/configuração**: exportação/importação de cenas, presets e configurações de rede, com versionamento simples.
- **Permissões e segurança**: senha ou PIN para o modo técnico, bloqueio de alterações críticas no modo voluntário e identificação de quem fez cada mudança.
- **Teste pré-live**: um modo “Check” que valida X32, canais, níveis, rede, driver, medidores e latência antes do culto.


## Arquitetura recomendada

Mantenha a separação que você já propôs, mas trate o **driver virtual** como uma fina “porta de saída”, não como o cérebro do produto:

```text
X32 (X-USB)
   |
Laive Bridge / Captura local
   |
Motor de áudio em tempo real
   |-- Mixagem, DSP, cenas, medidores
   |-- Master ST -> Driver virtual -> OBS / vMix
   |-- Cue/PFL  -> Fone local ou técnico remoto
   |
Servidor WebSocket + HTTP
   |
Painel desktop, navegador, celular/tablet
```

No Windows, o ASIO é a escolha correta para o vMix porque ele suporta dispositivos ASIO e entradas multicanal; no macOS, o dispositivo virtual CoreAudio/HAL é o caminho adequado para aparecer como fonte de áudio nativa no OBS.[^1_3][^1_4][^1_5]

Uma recomendação prática: para o MVP, foque em **Master estéreo + Cue estéreo**, ou seja, 2 canais para transmissão e 2 canais de monitoração. Deixe o roteamento multicanal avançado para depois; isso reduz complexidade sem prejudicar a maioria dos cenários de live.

## DSP mínimo, mas profissional

Não tente replicar uma DAW. Para uma live limpa, estes processos já resolvem a maior parte dos problemas:

- **HPF** em fala e instrumentos para remover ruído de baixa frequência.
- **Compressor suave** para manter voz e instrumentos consistentes.
- **Gate/expander** para reduzir ruído entre falas e microfones abertos.
- **EQ corretivo simples** para remover ressonâncias e melhorar inteligibilidade.
- **Limiter de segurança** no master, sempre ativo, para evitar saturação em picos.
- **Loudness alvo configurável**, com -14 LUFS como padrão para streaming.
- **Delay de áudio ajustável**, necessário para alinhar o áudio ao vídeo processado pelo OBS/vMix.
- **Crossfade/automation** ao trocar cenas, evitando saltos bruscos de volume.

O ponto mais importante: o **limiter e o controle de loudness devem funcionar mesmo se a interface ou o técnico perderem conexão**. A cadeia de segurança não pode depender do painel.

## Rede e Laive Bridge

A escolha de UDP faz sentido para áudio em tempo real, mas ela exige recursos que ainda não estão explícitos no seu documento:

- **Sequenciamento e detecção de perda** por número de sequência.
- **Jitter buffer adaptativo**, com limite máximo configurável e indicador visual de latência.
- **Packet loss concealment**, como repetição suave do último bloco ou atenuação gradual — nunca silêncio abrupto ou estouro de buffer.
- **Timestamps e controle de drift**, para evitar que canais saiam de sincronia após minutos de transmissão.
- **Redundância opcional**, por exemplo dois cabos/rede ou um caminho de fallback, para ambientes críticos.
- **QoS na rede**, priorizando tráfego de áudio quando o switch suportar.
- **Diagnóstico visual**: perda de pacotes, jitter, buffer atual, latência e reconexões.

A rede cabeada Gigabit deve ser exigida para áudio; Wi-Fi pode ficar apenas para controle remoto, como você já definiu.[^1_1]

## Integração com OBS e vMix

O driver deve ser pensado para os dois fluxos de trabalho:


| Necessidade | OBS Studio | vMix |
| :-- | :-- | :-- |
| Entrada do áudio final | Selecionar `Laive Audio` como fonte de captura de áudio | Adicionar `Laive Audio ASIO` como entrada de áudio |
| Monitoração | Saída separada ou monitoração pelo próprio painel | Saída ASIO/monitoração separada |
| Sincronia | Ajuste de delay de áudio | Delay por fonte no Audio Mixer |
| Controle durante a live | Painel Laive independente do OBS | Painel Laive independente do vMix |

O vMix já oferece mixer interno, suporte a ASIO multicanal, delay por fonte e múltiplos mixes de áudio; portanto, o Laive não precisa duplicar todas essas funções, mas deve entregar um sinal limpo, estável e corretamente roteado.[^1_6][^1_7][^1_3]

## Experiência do operador

Para não virar “outro Dante complicado”, o produto precisa ter uma interface orientada à rotina da igreja:

- Tela inicial com **status verde/amarelo/vermelho**: X32, rede, driver, OBS/vMix e níveis.
- Botões grandes para **Iniciar live**, **Testar áudio**, **Mudo geral** e **Voltar à cena anterior**.
- Cenas prontas, em vez de exigir que o voluntário configure 32 faders.
- Medidores simples: verde, amarelo e vermelho; alerta antes do clipping.
- Modo técnico oculto atrás de senha, com EQ, compressor, gate, roteamento e rede.
- Histórico de eventos: “X32 desconectada”, “pacotes perdidos”, “limiter atuou”, “cena alterada”.
- Possibilidade de salvar uma “foto” do mix antes do culto e restaurá-la em um clique.


## Roadmap sugerido

**Fase 1 — MVP de live estável**

- Captura X32 via X-USB.
- Driver estéreo para OBS/vMix.
- Mixagem básica, subgrupos, mute, solo e medidores.
- HPF, EQ, compressor, limiter e loudness.
- Cue/PFL local.
- Cenas, painel local e controle remoto básico.
- Diagnóstico e logs.

**Fase 2 — Operação em rede**

- Laive Bridge UDP com jitter buffer e reconexão.
- Monitoração remota de baixa latência.
- Perfis de usuário e permissões.
- Backup/restauração de cenas.
- Modo Check pré-live.

**Fase 3 — Automação e expansão**

- Automação de fala, ambiência e loudness.
- Talkback/retorno.
- Roteamento multicanal avançado.
- Suporte a outras mesas via MixerAdapter.
- Integrações com OBS/vMix por OSC, WebSocket ou comandos externos.


## Critério de sucesso

Antes de chamar o produto de substituto do Dante, ele deveria passar por estes testes:

- 2 horas contínuas de live sem clique, dropou ou reinício do áudio.
- Reconexão automática após desconexão momentânea de USB ou Ethernet.
- Solo/PFL nunca aparecendo na transmissão.
- Latência de controle perceptivelmente baixa, idealmente abaixo de 50 ms na rede local.
- Limiter impedindo clipping mesmo com picos inesperados.
- Voluntário conseguindo operar apenas com cenas e faders de grupo.
- OBS e vMix reconhecendo o driver sem configuração manual avançada.

Em resumo: seu núcleo está certo. O diferencial do Laive deve ser **confiabilidade de transmissão + simplicidade para voluntários + segurança automática de áudio**, e não tentar competir com uma DAW completa.[^1_4][^1_1]

<span style="display:none">[^1_10][^1_11][^1_12][^1_13][^1_14][^1_15][^1_16][^1_17][^1_8][^1_9]</span>

<div align="center">⁂</div>

[^1_1]: 01-visao-geral-e-requisitos.md

[^1_2]: https://behringer.com/en/products/0603-ACE

[^1_3]: https://www.vmix.com/knowledgebase/article.aspx/68/asio-audio-support-in-vmix

[^1_4]: 02-arquitetura-driver-e-rede.md

[^1_5]: https://www.vmix.com/help27/AudioInput.html

[^1_6]: https://www.vmix.com/software/features.aspx

[^1_7]: https://www.vmix.com/help28/

[^1_8]: https://www.vmix.com/help28/AudioInput.html

[^1_9]: https://www.vmix.com/help21/AudioInput.html

[^1_10]: https://www.behringer.com/de/products/0603-ACZ

[^1_11]: https://behringer.com/en/products/0603-ADP

[^1_12]: https://www.vmix.com/help29/AudioInput.html

[^1_13]: https://www.vmix.com/help26/vMixUserGuide.pdf

[^1_14]: https://behringer.com/en/products/0604-AAA

[^1_15]: https://www.vmix.com/help26/AudioInput.html

[^1_16]: https://www.vmix.com/help21/Introduction.html

[^1_17]: https://www.farnell.com/datasheets/1784825.pdf


---

# Também, não precisa criar os perfis voluntário e técnico, é perfil único. As cenas não devem ser fixas em “Abertura”, “Louvor”, “Palavra”, “Oração” e “Encerramento”.... o usuário deve ter a liberdade para criar, editar e excluir quantas cenas forem necessárias. E também, é preciso ter um painel de conta/login, para o usuário entrar com seu login e senha.

Perfeito — essas mudanças deixam o produto mais simples e mais flexível. O **Laive Áudio Driver** deve ter **um único perfil de usuário**, cenas **totalmente criadas e gerenciadas pelo usuário** e uma **tela de login** para proteger o acesso ao painel e às configurações.[^2_1]

## Ajustes no produto

### Perfil único

Remova a divisão entre “Modo Voluntário” e “Modo Técnico”. O usuário autenticado deve ter acesso a todos os recursos disponíveis na interface, sem menus ou permissões diferenciadas.

O painel pode continuar sendo organizado por níveis de complexidade visual — por exemplo, uma tela principal com cenas, subgrupos, master e medidores, e uma área avançada com os 32 canais, EQ, compressor, gate e rede — mas **não como perfis de acesso separados**. Isso preserva a simplicidade sem restringir artificialmente o operador.[^2_1]

### Cenas personalizáveis

As cenas não devem vir com nomes fixos. O usuário precisa poder criar, renomear, duplicar, editar, reordenar e excluir quantas cenas quiser.

Cada cena pode conter, por exemplo:

- Níveis e mute/solo dos canais ou subgrupos.
- Configurações de HPF, EQ, compressor e gate.
- Estado do master, limiter, loudness e delay.
- Roteamento de canais para subgrupos.
- Configurações de monitoração Cue/PFL.
- Nome, cor e ordem de exibição da cena.

O sistema deve permitir criar uma cena do zero, duplicar uma existente como base e restaurar a última cena utilizada caso o aplicativo ou o computador reinicie durante a live.

### Login e conta

Inclua uma tela inicial de autenticação antes de abrir o painel de mixagem. O login deve proteger o acesso ao aplicativo, às cenas, às configurações de rede e ao controle remoto.

Recursos recomendados:

- Cadastro de conta com nome, e-mail e senha.
- Login com e-mail e senha.
- Recuperação de senha por e-mail.
- Opção de manter a sessão aberta no computador da live, com logout manual.
- Alteração de senha e dados da conta.
- Sessão encerrada automaticamente após inatividade configurável, sem interromper o áudio que já está sendo transmitido.
- Proteção do painel web/celular pelo mesmo login.

Importante: o login deve controlar o **acesso ao painel e às configurações**, mas não pode depender da internet para manter o áudio fluindo para o OBS/vMix. Se a conexão com o servidor de contas cair durante uma transmissão, o motor de áudio e a cena ativa devem continuar funcionando localmente.

## Estrutura de contas

Para começar, uma conta por instalação é suficiente:

```text
Conta do usuário
├── Dados de login
├── Configurações do driver
├── Cenas criadas pelo usuário
├── Presets de canais/subgrupos
├── Configurações de X32 e Laive Bridge
└── Histórico e logs
```

Mais adiante, se o produto for vendido para várias igrejas ou equipes, a estrutura pode evoluir para organizações e membros, mas isso não precisa fazer parte do MVP.

## Como isso muda os requisitos

| Item anterior | Nova definição |
| :-- | :-- |
| Perfis “Voluntário” e “Técnico” | **Perfil único**, com acesso completo após login. |
| Cenas fixas de culto | **Cenas ilimitadas**, criadas, editadas, duplicadas, reordenadas e excluídas pelo usuário. |
| Painel aberto diretamente | **Tela de login** antes do acesso ao painel. |
| Controle remoto livre | Controle remoto também exige autenticação. |
| Configurações críticas | Acessíveis ao usuário autenticado, mas protegidas contra alterações acidentais por confirmação ou bloqueio de interface. |

## Fluxo recomendado

1. O usuário abre o Laive Áudio Driver.
2. Aparece a tela de login.
3. Após autenticar, o sistema carrega as cenas, presets e configurações da conta.
4. O usuário seleciona ou cria uma cena.
5. O motor de áudio aplica a cena à mixagem da X32.
6. O áudio final é entregue ao OBS Studio ou vMix pelo driver virtual.
7. O usuário pode ajustar qualquer parâmetro durante a live, criar novas cenas ou voltar a uma cena anterior.

A recomendação é tratar o login como uma **camada de acesso e sincronização**, e o motor de áudio como um serviço local resiliente. Assim, você ganha segurança e personalização sem transformar a autenticação em um ponto único de falha para a transmissão.[^2_1]

<div align="center">⁂</div>

[^2_1]: 01-visao-geral-e-requisitos.md


---

# Laive Áudio Driver

## Documento completo de produto, requisitos e arquitetura

O **Laive Áudio Driver** é um sistema de áudio em rede para transmissões ao vivo que substitui o uso tradicional de Dante e DAWs externas em fluxos com a mesa Behringer X32, OBS Studio e vMix. Ele captura o áudio da X32, permite mixagem dedicada para a live, aplica processamento essencial e entrega um sinal estéreo limpo e estável diretamente ao software de transmissão.[^3_1][^3_2]

O produto deve ser simples o suficiente para ser operado por uma única pessoa autenticada, mas completo o suficiente para oferecer mixagem profissional, monitoração independente, cenas personalizáveis, controle remoto e segurança contra falhas durante a transmissão.

## 1. Objetivo do produto

Em igrejas, eventos e produções ao vivo, a mixagem feita para o som da sala frequentemente não é adequada para a transmissão. Instrumentos acústicos podem ficar baixos, microfones de ambiência podem prejudicar a inteligibilidade da fala e o operador precisa de um mix independente da mixagem do PA.

O Laive Áudio Driver resolve esse problema oferecendo:

- Captura multicanal da Behringer X32.
- Mixagem dedicada para transmissão.
- Processamento de áudio essencial para live.
- Entrega de áudio final ao OBS Studio e vMix.
- Monitoração Cue/PFL separada da transmissão.
- Operação local ou em rede.
- Cenas ilimitadas criadas e gerenciadas pelo usuário.
- Painel protegido por login e senha.
- Recursos de segurança para evitar clipping, falhas e perda de áudio.

O objetivo central é permitir que uma equipe produza uma live com áudio limpo, consistente e profissional sem precisar instalar Dante, configurar uma DAW externa ou depender de conhecimentos avançados de rede e roteamento.

## 2. Princípios do produto

O Laive Áudio Driver deve seguir estes princípios:

- **Simplicidade operacional:** o usuário deve conseguir operar a live por meio de cenas, faders, medidores e controles claros.
- **Qualidade de áudio:** o sistema deve preservar qualidade, evitar ruído, cliques, dessincronia e clipping.
- **Estabilidade em tempo real:** o áudio não pode depender da interface gráfica, do navegador ou da conexão de controle remoto.
- **Liberdade do usuário:** cenas, grupos, roteamentos e presets devem ser criados, editados, duplicados e excluídos livremente.
- **Segurança automática:** limitador, proteção contra clipping e recuperação de falhas devem funcionar mesmo sem intervenção do operador.
- **Compatibilidade:** o produto deve funcionar com OBS Studio no macOS e Windows e com vMix no Windows.
- **Expansibilidade:** a arquitetura deve permitir futuramente suportar outras mesas, além da Behringer X32.


## 3. Usuário e autenticação

O Laive Áudio Driver deve ter um **perfil único de usuário**. Não haverá separação entre perfil “voluntário” e perfil “técnico”.

Após realizar login, o usuário terá acesso completo às funcionalidades disponíveis na interface. A organização da tela pode separar visualmente recursos básicos e avançados, mas não deve restringir funcionalidades por tipo de perfil.

### 3.1 Tela de login

Antes de acessar o painel de mixagem, o usuário deve passar pela tela de autenticação.

A tela de login deve permitir:

- Entrar com e-mail e senha.
- Recuperar senha por e-mail.
- Alterar senha.
- Manter a sessão aberta no computador da live, se o usuário escolher essa opção.
- Encerrar sessão manualmente.
- Visualizar mensagens claras de erro, como senha incorreta, conta inexistente ou falta de conexão.

O login deve proteger:

- Acesso ao painel de mixagem.
- Criação, edição e exclusão de cenas.
- Configurações da X32.
- Configurações do Laive Bridge.
- Configurações de rede e driver.
- Controle remoto por navegador, celular ou tablet.
- Presets, roteamentos e configurações de áudio.


### 3.2 Conta do usuário

Cada instalação deve estar associada a uma conta de usuário. A conta deve armazenar:

- Nome do usuário.
- E-mail.
- Senha criptografada.
- Preferências de interface.
- Cenas criadas.
- Presets de canais e subgrupos.
- Configurações da X32.
- Configurações do Laive Bridge.
- Configurações de rede.
- Histórico de eventos e diagnósticos.

A conta não deve depender da internet para manter o áudio da live funcionando. Caso a conexão com o serviço de autenticação caia durante uma transmissão, o motor de áudio, a cena ativa e a entrega ao OBS/vMix devem continuar operando localmente.

### 3.3 Sessão e segurança

O sistema deve implementar:

- Senhas armazenadas com hash seguro.
- Sessão autenticada por token seguro.
- Logout manual.
- Expiração opcional de sessão por inatividade.
- Bloqueio da interface após logout.
- Proteção do painel web e do controle remoto por autenticação.
- Registro de eventos de login, logout e alterações importantes.

O logout ou a perda de conexão de controle não deve interromper o áudio que está sendo enviado ao OBS/vMix.

## 4. Cenas personalizáveis

As cenas são o principal recurso de operação rápida durante a live. Elas não devem ser fixas nem limitadas a nomes pré-definidos.

O usuário deve poder criar, renomear, duplicar, editar, reordenar e excluir quantas cenas desejar.

Exemplos de cenas que o usuário pode criar livremente:

- Culto de domingo.
- Culto de quarta-feira.
- Louvor.
- Palavra.
- Oração.
- Reunião de jovens.
- Ensaio.
- Evento especial.
- Conferência.
- Transmissão externa.
- Qualquer outro nome definido pelo usuário.


### 4.1 O que cada cena deve armazenar

Cada cena deve salvar um conjunto completo de parâmetros de mixagem, incluindo:

- Níveis de cada canal.
- Mute e solo de cada canal.
- Pan/balance.
- Stereo-link.
- Roteamento para subgrupos.
- Níveis dos subgrupos.
- Configurações de HPF.
- Configurações de EQ.
- Compressor.
- Gate ou expander.
- Configurações de envio para efeitos, quando aplicável.
- Nível do master.
- Estado do limiter.
- Alvo de loudness.
- Delay de áudio para sincronia com vídeo.
- Configurações de monitoração Cue/PFL.
- Nome, cor, ícone e ordem da cena.


### 4.2 Operações de cena

O usuário deve poder:

- Criar uma nova cena.
- Renomear uma cena.
- Duplicar uma cena existente.
- Editar qualquer parâmetro de uma cena.
- Excluir uma cena.
- Reordenar cenas.
- Definir uma cena como ativa.
- Salvar alterações na cena atual.
- Criar uma nova cena a partir da configuração atual.
- Restaurar a última cena utilizada após reinício do aplicativo ou do computador.
- Exportar e importar cenas.

A troca de cena deve ser suave, evitando saltos bruscos de volume. O sistema deve aplicar transições curtas e controladas nos parâmetros alterados.

## 5. Topologias de operação

### 5.1 Cenário A — Máquina única

A Behringer X32 é conectada diretamente ao computador da transmissão por meio da placa X-USB.

Nesse cenário:

- A X32 envia até 32 canais ao Laive Áudio Driver.
- O motor de áudio aplica mixagem e processamento.
- O driver virtual entrega o master estéreo ao OBS Studio ou vMix.
- O usuário opera tudo no mesmo computador.

Esse modo é indicado quando a mesa está fisicamente próxima ao computador da live.

A X32 suporta interface USB de 32 entradas e 32 saídas, com operação em 44,1 kHz ou 48 kHz a 24 bits.[^3_3][^3_4][^3_5]

### 5.2 Cenário B — Laive Bridge em rede

Quando a X32 está distante do computador da transmissão, um módulo chamado **Laive Bridge** roda em um computador ou mini-PC próximo à mesa.

Nesse cenário:

- A X32 é conectada ao Laive Bridge via X-USB.
- O Laive Bridge envia o áudio pela rede Ethernet Gigabit.
- O computador da live recebe o áudio pelo Laive Áudio Driver.
- O OBS Studio ou vMix recebe o master estéreo processado.

Esse modo substitui o Dante usando a infraestrutura de rede Ethernet já existente, sem exigir placa X-Dante ou licença Dante Virtual Soundcard.

A rede cabeada Gigabit deve ser obrigatória para o transporte de áudio. O Wi-Fi pode ser usado apenas para controle remoto, painel web e dispositivos móveis.

### 5.3 Cenário C — Operação com controle remoto

O computador da live executa o motor principal do Laive Áudio Driver, o driver virtual e o OBS Studio ou vMix.

Outro dispositivo — notebook, Mac, PC, tablet ou celular — pode acessar o painel pela rede local para:

- Ajustar faders.
- Ativar ou desativar mute.
- Usar solo/PFL.
- Alterar EQ, compressor e gate.
- Trocar cenas.
- Visualizar medidores.
- Acompanhar status da X32, da rede e do driver.

O dispositivo remoto não precisa receber os 32 canais brutos. Ele recebe apenas os comandos de controle e, quando necessário, o fluxo de monitoração Cue/PFL em baixa latência.

### 5.4 Cenário D — Mixagem na própria X32

A mixagem pode ser feita diretamente na X32, em um Mix Bus estéreo ou Matrix.

Nesse modo:

- O Laive Áudio Driver atua como controlador remoto simplificado via OSC.
- O sistema captura o sinal estéreo já mixado pela X32.
- O Laive aplica controle final de loudness, limiter e delay.
- O áudio é entregue ao OBS Studio ou vMix.

Esse modo é útil quando o técnico prefere mixar na própria mesa e o Laive serve como camada de proteção e preparação do sinal para transmissão.

## 6. Requisitos funcionais

### 6.1 Captura da X32

O Laive Áudio Driver deve suportar:

- Captura de até 32 canais via X-USB.
- Operação em 48 kHz.
- Entrada de 24 bits.
- Detecção automática da X32.
- Detecção de conexão e desconexão USB.
- Reconexão automática após falha temporária.
- Importação de nomes, cores e links estéreo da X32.
- Seleção de canais ativos.
- Identificação visual de cada canal.
- Medidores de entrada por canal.
- Indicação de clipping na entrada.

A X32 oferece 32 canais de áudio via USB e frequência de resposta de 10 Hz a 22 kHz a 48 kHz.[^3_6][^3_3]

### 6.2 Mixagem

O painel deve permitir mixagem individual dos canais da X32.

Recursos obrigatórios:

- Fader por canal.
- Fader por subgrupo.
- Fader master.
- Mute por canal e por subgrupo.
- Solo/PFL por canal.
- Pan ou balance.
- Stereo-link.
- Ganho ou trim.
- Agrupamento de canais.
- Renomeação de canais.
- Cores personalizadas por canal.
- Medidores por canal, subgrupo e master.
- Indicação de pico e clipping.

O usuário deve poder criar subgrupos livremente, como:

- Vozes.
- Banda.
- Pregação.
- Ambiência.
- Bateria.
- Cordas.
- Metais.
- Retorno.
- Qualquer outro grupo necessário.

Os subgrupos não devem ser fixos. O usuário deve poder criar, renomear, editar, duplicar e excluir quantos grupos desejar.

### 6.3 Processamento de áudio

O motor deve incluir processamento essencial para transmissão ao vivo.

Recursos obrigatórios:

- HPF por canal.
- EQ por canal.
- Compressor por canal.
- Gate ou expander por canal.
- Limiter no master.
- Controle de loudness.
- Delay de áudio ajustável.
- Medição de loudness.
- Medição de pico.
- Proteção contra clipping.

O processamento deve ser suficiente para melhorar fala, música e ambiência, sem transformar o Laive em uma DAW complexa.

### 6.4 Master de transmissão

O master de transmissão, chamado `ST`, deve ser o barramento enviado ao OBS Studio ou vMix.

Ele deve incluir:

- Mixagem final estéreo.
- Limiter de segurança.
- Controle de loudness.
- Delay ajustável para sincronia com vídeo.
- Medidor estéreo.
- Medidor de loudness.
- Indicação de clipping.
- Mute geral.
- Proteção contra sobrecarga.

O alvo padrão de loudness deve ser configurável, com sugestão inicial de -14 LUFS para streaming.

### 6.5 Monitoração Cue/PFL

O sistema deve manter um barramento de monitoração separado do master de transmissão.

O barramento Cue/PFL deve permitir:

- Escutar um canal isolado.
- Escutar um subgrupo isolado.
- Escutar o master.
- Enviar o áudio para fone local.
- Enviar o áudio para um dispositivo remoto na rede local.
- Controlar volume de monitoração.
- Garantir que solo/PFL nunca seja enviado à transmissão.

Essa separação é fundamental para que o operador possa diagnosticar um canal durante a live sem afetar o áudio enviado ao público.

### 6.6 Roteamento

O usuário deve poder definir quais canais entram na mixagem da live.

Recursos necessários:

- Ativar ou desativar canais.
- Enviar canais para subgrupos.
- Enviar subgrupos para o master.
- Enviar canais diretamente ao master.
- Excluir canais da transmissão.
- Definir canais apenas para monitoração.
- Salvar roteamentos dentro das cenas.

O roteamento deve ser visual, simples e reversível.

### 6.7 Presets

Além das cenas, o sistema deve permitir presets reutilizáveis.

O usuário deve poder criar presets para:

- Voz falada.
- Canto.
- Bateria.
- Baixo.
- Guitarra.
- Teclado.
- Ambiência.
- Pregação.
- Master.
- Subgrupos.
- Qualquer outra finalidade definida pelo usuário.

Um preset pode ser aplicado a um canal, subgrupo ou master, preservando a liberdade de ajuste posterior.

## 7. Painel de controle

O painel deve ser acessível por:

- Aplicativo desktop no Windows.
- Aplicativo desktop no macOS.
- Navegador no mesmo computador.
- Navegador em outro computador da rede local.
- Navegador ou PWA em celular Android.
- Navegador ou PWA em iPhone ou iPad.

O painel deve ser protegido por login.

### 7.1 Tela principal

A tela principal deve mostrar:

- Status da X32.
- Status do driver virtual.
- Status do Laive Bridge, quando aplicável.
- Status da rede.
- Latência.
- Medidores.
- Master.
- Cenas.
- Subgrupos.
- Canais.
- Botões de mute, solo e cena.
- Alertas de clipping, perda de pacotes e falhas.


### 7.2 Visualização de canais

O usuário deve poder visualizar:

- Nome do canal.
- Cor do canal.
- Nível de entrada.
- Fader.
- Mute.
- Solo.
- Pan.
- HPF.
- EQ.
- Compressor.
- Gate.
- Medidor.
- Indicação de clipping.
- Subgrupo atribuído.


### 7.3 Visualização de subgrupos

Cada subgrupo deve mostrar:

- Nome.
- Cor.
- Fader.
- Mute.
- Solo.
- Medidor.
- Canais atribuídos.
- Processamento aplicado.
- Envio ao master.


### 7.4 Controles rápidos

A interface deve oferecer controles grandes e imediatos para:

- Trocar cena.
- Ativar mute geral.
- Retornar à cena anterior.
- Ativar ou desativar limiter.
- Ajustar master.
- Visualizar loudness.
- Ver alertas.
- Testar áudio.


### 7.5 Área avançada

A área avançada deve reunir:

- Configuração dos 32 canais.
- Trim.
- HPF.
- EQ.
- Compressor.
- Gate.
- Roteamento.
- Envios para efeitos.
- Configuração de rede.
- Configuração do driver.
- Configuração do Laive Bridge.
- Diagnóstico técnico.
- Logs.

Essa área não deve exigir um segundo perfil de acesso. Ela deve estar disponível para o usuário autenticado.

## 8. Driver virtual

O driver virtual é a interface entre o motor de áudio do Laive e o OBS Studio ou vMix.

### 8.1 macOS

No macOS, o driver deve ser implementado como um dispositivo virtual CoreAudio/HAL.

Ele deve aparecer como:

```text
Laive Audio
```

No OBS Studio, o usuário deve poder selecionar esse dispositivo como fonte de áudio.

O driver deve receber o master estéreo do motor de áudio por meio de memória compartilhada ou outro mecanismo de baixa latência.

A distribuição pública no macOS deve considerar assinatura e notarização da Apple para evitar bloqueios do Gatekeeper.

### 8.2 Windows

No Windows, o driver principal deve ser implementado como ASIO.

Ele deve aparecer como:

```text
Laive Audio ASIO
```

O vMix deve reconhecer o driver como entrada ASIO. O OBS Studio pode utilizar o driver por meio de plugin ASIO compatível.

O vMix suporta dispositivos ASIO e entradas multicanal, além de mixer interno, delay por fonte e múltiplos mixes de áudio.[^3_7][^3_8][^3_9][^3_10]

### 8.3 WASAPI opcional

Uma versão futura pode incluir um driver virtual WDM/WASAPI para Windows.

Esse modo permitiria que o OBS reconhecesse o Laive como um dispositivo de gravação padrão do sistema, sem plugin adicional.

Porém, essa implementação exige driver baseado em WDK e assinatura EV, portanto deve ser tratada como evolução posterior.

### 8.4 Canais do driver

Para o MVP, o driver virtual deve entregar:

- 2 canais de Master `ST`.
- 2 canais de Monitoração `Cue/PFL`.

A estrutura deve ser preparada para expansão futura para mais canais, caso o produto passe a oferecer stems, retornos ou roteamento multicanal avançado.

## 9. Motor de áudio

O motor de áudio é o núcleo do Laive Áudio Driver.

Ele deve ser responsável por:

- Receber áudio da X32 ou do Laive Bridge.
- Aplicar mixagem.
- Aplicar DSP.
- Gerenciar cenas.
- Gerar o master de transmissão.
- Gerar o barramento de monitoração.
- Enviar áudio ao driver virtual.
- Enviar áudio de monitoração pela rede, quando necessário.
- Manter medidores e diagnósticos.
- Garantir continuidade do áudio.


### 9.1 Requisitos de tempo real

O motor deve operar com prioridade de tempo real.

No Windows:

- A thread de áudio deve ser registrada no MMCSS com perfil `Pro Audio`.

No macOS:

- O motor deve utilizar recursos de thread de tempo real e Audio Workgroup quando disponíveis.


### 9.2 Regras do callback de áudio

Dentro do callback de áudio, o sistema não deve:

- Alocar ou liberar memória.
- Acessar disco.
- Escrever logs.
- Fazer chamadas de rede bloqueantes.
- Usar mutex bloqueante.
- Depender da interface gráfica.
- Depender de conexão com servidor externo.

Toda comunicação entre o motor de áudio, a interface e a rede deve utilizar:

- Lock-free ring buffers.
- Filas circulares sem bloqueio.
- Variáveis atômicas.
- Mensagens assíncronas.


### 9.3 Isolamento da interface

Se o painel travar, fechar, perder conexão Wi-Fi ou reiniciar, o áudio enviado ao OBS/vMix deve continuar intacto.

A interface é apenas uma camada de controle. Ela não pode ser um ponto único de falha para a transmissão.

## 10. Laive Bridge e transporte em rede

O Laive Bridge é o módulo responsável por capturar o áudio da X32 e enviá-lo pela rede quando a mesa está distante do computador da live.

### 10.1 Protocolo de transporte

O transporte deve usar UDP, pois evita bloqueios causados por retransmissão do TCP.

O pacote deve conter:

- Identificador do protocolo.
- Número de sequência.
- Taxa de amostragem.
- Quantidade de canais.
- Timestamp.
- Payload de áudio.
- Checksum ou mecanismo de integridade.

O formato recomendado é:

```text
[Magic (2B)]
[SeqNumber (4B)]
[SampleRate (4B)]
[Channels (1B)]
[Timestamp (8B)]
[Payload...]
```

Os blocos de áudio devem ter tamanho fixo, por exemplo 64 ou 128 samples, a 48 kHz.

O formato pode ser `float32` ou `int24`, desde que o tamanho do pacote permaneça abaixo do MTU Ethernet de 1.500 bytes para evitar fragmentação.

### 10.2 Jitter buffer

O receptor deve implementar um jitter buffer adaptativo.

Recursos necessários:

- Buffer circular.
- Margem inicial de 2 a 4 blocos.
- Ajuste dinâmico conforme a estabilidade da rede.
- Detecção de perda de pacotes.
- Detecção de pacotes fora de ordem.
- Detecção de duplicação.
- Packet loss concealment.
- Atenuação suave em caso de falha.
- Retomada gradual após reconexão.

O buffer deve evitar tanto estouro quanto silêncio abrupto.

### 10.3 Sincronia e clock

O sistema deve definir claramente qual dispositivo é o clock master.

Recomendação:

- A X32 deve ser o clock master quando conectada diretamente.
- O Laive Bridge deve seguir o clock da X32.
- O receptor deve sincronizar-se ao fluxo recebido.
- O sistema deve corrigir drift gradualmente, sem causar cliques.


### 10.4 Diagnóstico de rede

O painel deve mostrar:

- Latência.
- Jitter.
- Perda de pacotes.
- Buffer atual.
- Reconexões.
- Pacotes fora de ordem.
- Taxa de amostragem.
- Canais ativos.
- Status do Bridge.
- Status do receptor.


## 11. Integração com OBS Studio e vMix

### 11.1 OBS Studio

No OBS Studio, o usuário deve poder selecionar o Laive como fonte de áudio.

No macOS:

```text
Laive Audio
```

No Windows:

```text
Laive Audio ASIO
```

O OBS deve receber apenas o master estéreo processado, a menos que o usuário configure uma expansão futura para stems ou canais adicionais.

### 11.2 vMix

No vMix, o usuário deve poder adicionar o Laive como entrada de áudio ASIO.

O vMix deve receber o master estéreo processado e permitir ajustes adicionais no mixer interno, se o usuário desejar.

O vMix oferece mixer de áudio, suporte a ASIO, entradas multicanal, delay por fonte e múltiplos mixes de áudio.[^3_8][^3_9][^3_10]

### 11.3 Sincronia com vídeo

O Laive deve oferecer delay de áudio ajustável para alinhar o áudio ao vídeo processado pelo OBS ou vMix.

O ajuste deve ser:

- Salvo por cena.
- Aplicado de forma suave.
- Visível em milissegundos.
- Testável antes da live.


## 12. Segurança e resiliência

O Laive Áudio Driver deve ser projetado para falhar de forma segura.

### 12.1 Proteção contra clipping

O sistema deve incluir:

- Medidores de pico.
- Indicação visual de clipping.
- Limiter no master.
- Proteção contra sobrecarga.
- Alertas antes de saturação.
- Registro de eventos de clipping.


### 12.2 Recuperação de falhas

O sistema deve suportar:

- Reconexão automática da X32.
- Reconexão automática do Laive Bridge.
- Reconexão automática do driver virtual.
- Retorno ao último estado válido.
- Retorno à última cena ativa.
- Retomada do áudio sem intervenção do usuário, quando possível.
- Alerta visual em caso de falha crítica.


### 12.3 Fail-safe

Se ocorrer falha grave, o sistema deve priorizar:

1. Manter o áudio da transmissão.
2. Evitar clipping.
3. Evitar ruído ou estouro.
4. Alertar o operador.
5. Registrar o evento.
6. Permitir recuperação rápida.

### 12.4 Logs e diagnóstico

O sistema deve registrar:

- Conexões e desconexões.
- Falhas de USB.
- Falhas de rede.
- Perda de pacotes.
- Reconexões.
- Alterações de cena.
- Ativação do limiter.
- Eventos de clipping.
- Erros do driver.
- Versão do software.
- Configurações relevantes.

Os logs devem estar disponíveis para suporte técnico, mas não devem exigir que o usuário comum entenda detalhes técnicos.

## 13. Requisitos de hardware e sistema

### 13.1 Sistemas operacionais

O Laive Áudio Driver deve suportar:

- macOS com Apple Silicon e Intel.
- Windows 10 e Windows 11, arquitetura x64.


### 13.2 Computador da live

Requisitos recomendados:

- Processador moderno de entrada ou intermediário.
- Intel Core i3 recente, Apple M1 ou equivalente.
- 8 GB de RAM ou mais.
- SSD.
- Porta USB estável.
- Placa de rede Gigabit.
- Sistema operacional atualizado.


### 13.3 Rede

Para transporte de áudio entre máquinas:

- Cabo Ethernet Gigabit é obrigatório.
- Switch Gigabit recomendado.
- Wi-Fi permitido apenas para controle remoto.
- IP fixo ou reserva de DHCP recomendada.
- Priorização de tráfego de áudio recomendada, quando o equipamento de rede suportar.


### 13.4 Buffer de áudio

O buffer deve começar em um valor seguro e ser ajustável.

Faixa recomendada:

- 128 samples: aproximadamente 2,6 ms a 48 kHz.
- 256 samples: aproximadamente 5,3 ms a 48 kHz.

O sistema deve oferecer modo automático e manual.

### 13.5 Ajustes do sistema

No Windows:

- Usar plano de energia Alto Desempenho.
- Desativar suspensão seletiva de USB.
- Evitar suspensão durante a live.
- Manter drivers USB e rede atualizados.

No macOS:

- Evitar economia de energia agressiva em portas USB e rede.
- Manter o computador conectado à energia.
- Evitar suspensão durante a transmissão.


## 14. Arquitetura do sistema

A arquitetura deve separar claramente as responsabilidades:

```text
Behringer X32
      |
      | X-USB
      |
Laive Bridge / Captura local
      |
      | UDP / Ethernet Gigabit
      |
Motor de Áudio Laive
      |
      |-- Mixagem
      |-- DSP
      |-- Cenas
      |-- Medidores
      |-- Master ST
      |-- Cue/PFL
      |
      |-- Driver Virtual --> OBS Studio / vMix
      |
      |-- Servidor HTTP + WebSocket
              |
              |-- Painel Desktop
              |-- Painel Web
              |-- Celular / Tablet
```


### 14.1 Módulos principais

| Módulo | Responsabilidade |
| :-- | :-- |
| X32 Adapter | Comunicação OSC e controle da Behringer X32 |
| Captura de áudio | Recebimento via X-USB |
| Laive Bridge | Captura local e transporte UDP em rede |
| Motor de áudio | Mixagem, DSP, cenas, master e monitoração |
| Driver virtual | Entrega do áudio ao OBS/vMix |
| Servidor de controle | HTTP e WebSocket para painéis |
| Painel desktop | Interface principal no Windows e macOS |
| Painel web | Acesso por navegador, celular e tablet |
| Serviço de contas | Login, senha, sessão e recuperação de acesso |
| Armazenamento local | Cenas, presets e configurações |
| Diagnóstico | Logs, status e monitoramento |

### 14.2 Camada de abstração de mesas

O sistema deve usar uma camada chamada `MixerAdapter` para permitir expansão futura.


| Mesa | Protocolo de controle | Captura de áudio | Keep-alive |
| :-- | :-- | :-- | :-- |
| Behringer X32 | OSC sobre UDP, porta 10023 | X-USB 32x32 a 48 kHz | Comando `/xremote` |
| Soundcraft Ui24R, futuro | WebSocket HTTP | USB-B DAW | Mensagem `ALIVE` |
| Outras mesas, futuro | Adapter específico | Interface própria | Definido por adapter |

Essa arquitetura permite adicionar novas mesas sem reescrever o motor de áudio, o painel ou o driver virtual.

## 15. Requisitos não funcionais

### 15.1 Desempenho

O sistema deve processar 32 canais a 48 kHz com uso de CPU controlado.

A meta inicial é que a mixagem e o DSP não consumam recursos excessivos em um computador de entrada ou intermediário.

### 15.2 Latência

A latência deve ser baixa o suficiente para monitoração e operação ao vivo.

Metas iniciais:

- Buffer local: 128 a 256 samples.
- Latência de rede local: idealmente abaixo de 10 ms.
- Latência de controle remoto: idealmente abaixo de 50 ms.
- Monitoração remota: idealmente abaixo de 20 ms em rede local cabeada.


### 15.3 Confiabilidade

O sistema deve operar por várias horas sem falhas de áudio.

Critérios de aceitação:

- Transmissão contínua por pelo menos 2 horas sem cliques ou dropouts.
- Reconexão automática após falha breve de USB ou rede.
- Solo/PFL nunca enviado ao master.
- Limiter impedindo clipping em picos inesperados.
- Interface podendo ser fechada sem interromper o áudio.
- OBS/vMix reconhecendo o driver de forma estável.


### 15.4 Usabilidade

A interface deve ser clara, responsiva e adequada para uso durante uma live.

Ela deve permitir operação rápida por:

- Mouse.
- Teclado.
- Touchscreen.
- Celular.
- Tablet.
- Notebook remoto.


### 15.5 Privacidade e segurança

O sistema deve proteger:

- Senhas.
- Tokens de sessão.
- Configurações da conta.
- Cenas e presets.
- Comunicação do painel remoto.
- Logs sensíveis.


## 16. Roadmap de desenvolvimento

### Fase 1 — MVP de transmissão estável

- Tela de login.
- Conta de usuário.
- Captura da X32 via X-USB.
- Driver virtual estéreo para OBS e vMix.
- Mixagem básica de 32 canais.
- Subgrupos personalizáveis.
- Mute, solo, pan e medidores.
- HPF, EQ, compressor, gate e limiter.
- Master estéreo.
- Loudness configurável.
- Delay de áudio.
- Cue/PFL local.
- Cenas ilimitadas.
- Painel desktop.
- Diagnóstico básico.
- Logs.


### Fase 2 — Operação em rede

- Laive Bridge.
- Transporte UDP.
- Jitter buffer adaptativo.
- Reconexão automática.
- Monitoração remota.
- Painel web.
- Controle por celular e tablet.
- Backup e restauração de cenas.
- Modo de teste pré-live.
- Diagnóstico avançado de rede.


### Fase 3 — Automação e expansão

- Automação de fala e ambiência.
- Automação de loudness.
- Talkback.
- Retorno de áudio.
- Roteamento multicanal avançado.
- Stems.
- Suporte a outras mesas.
- Integrações adicionais com OBS e vMix.
- Sincronização em nuvem.
- Gestão de múltiplas instalações.


## 17. Critérios de sucesso

O Laive Áudio Driver será considerado pronto para uso em produção quando atender aos seguintes critérios:

- O usuário consegue criar uma conta e entrar no painel.
- O usuário consegue criar, editar, duplicar e excluir cenas livremente.
- O sistema captura os canais da X32 corretamente.
- O master estéreo aparece no OBS Studio e no vMix.
- O áudio é transmitido sem clipping, ruído, cliques ou dessincronia.
- O solo/PFL permanece separado da transmissão.
- O limiter protege o sinal em picos inesperados.
- O sistema se recupera de falhas temporárias de USB, rede ou interface.
- O painel remoto funciona pela rede local.
- O usuário consegue operar a live com cenas e faders sem depender de configurações técnicas complexas.
- O áudio continua funcionando mesmo se o painel ou a conexão de controle falhar.

<div align="center">⁂</div>

[^3_1]: 01-visao-geral-e-requisitos.md

[^3_2]: 02-arquitetura-driver-e-rede.md

[^3_3]: https://behringer.com/en/products/0603-ACE

[^3_4]: https://www.behringer.com/de/products/0603-ACZ

[^3_5]: https://behringer.com/en/products/0603-ADP

[^3_6]: https://behringer.com/en/products/0604-AAA

[^3_7]: https://www.vmix.com/help27/AudioInput.html

[^3_8]: https://www.vmix.com/software/features.aspx

[^3_9]: https://www.vmix.com/help28/

[^3_10]: https://www.vmix.com/knowledgebase/article.aspx/68/asio-audio-support-in-vmix

