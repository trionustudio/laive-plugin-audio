# Manual de Operação do Laive Áudio Driver

Manual de consulta para a equipe que instala, configura e opera o Laive em transmissões ao vivo. Ele cobre a topologia de dois Macs (mesa em um, OBS no outro), a mixagem, o monitoramento, a rotina de culto e a solução de problemas.

> **Escopo e limites deste manual.** Os nomes de telas e botões foram conferidos no código da interface (versão 0.1.x). O fluxo com dois Macs **ainda não foi validado em Macs reais pela equipe de desenvolvimento**. Itens marcados com **[a validar]** devem ser confirmados no primeiro ensaio e corrigidos aqui.

---

## Sumário

1. [Visão geral e papéis](#1-visão-geral-e-papéis)
2. [Topologia recomendada: dois Macs](#2-topologia-recomendada-dois-macs)
3. [Antes de começar: requisitos e rede](#3-antes-de-começar-requisitos-e-rede)
4. [Instalação nos dois Macs](#4-instalação-nos-dois-macs)
5. [Configurar o Mac da mesa (Estação de Mixagem)](#5-configurar-o-mac-da-mesa-estação-de-mixagem)
6. [Configurar o Mac do OBS (Receptor)](#6-configurar-o-mac-do-obs-receptor)
7. [Configurar o OBS Studio](#7-configurar-o-obs-studio)
8. [Operação: a tela de mixagem](#8-operação-a-tela-de-mixagem)
9. [Cadeia de processamento por canal](#9-cadeia-de-processamento-por-canal)
10. [Master, loudness e proteção](#10-master-loudness-e-proteção)
11. [Cenas](#11-cenas)
12. [Automações](#12-automações)
13. [Alertas do monitor](#13-alertas-do-monitor)
14. [Monitoramento no fone (Solo/PFL e Cue)](#14-monitoramento-no-fone-solopfl-e-cue)
15. [Gravação e backup](#15-gravação-e-backup)
16. [Co-piloto de mixagem (IA)](#16-co-piloto-de-mixagem-ia)
17. [Rotina de culto: checklists](#17-rotina-de-culto-checklists)
18. [Rede avançada: redundância, latência e segurança](#18-rede-avançada-redundância-latência-e-segurança)
19. [Outras topologias](#19-outras-topologias)
20. [Solução de problemas](#20-solução-de-problemas)
21. [Referência rápida](#21-referência-rápida)
22. [Glossário](#22-glossário)

---

## 1. Visão geral e papéis

O Laive é o **mixer da transmissão**. Ele recebe os canais da Behringer X32, mixa de forma independente da sala (PA) e entrega o resultado como placa de áudio virtual ao OBS Studio. Ele **nunca controla os faders da X32**: o que o técnico muda no Laive afeta só a live, e a mixagem da sala segue na mesa.

Cada computador que roda o Laive tem **um perfil**, escolhido na primeira execução na tela *Qual é a função deste computador?*:

| Perfil | Nome na tela | Quando usar |
| --- | --- | --- |
| Mixagem | **Técnico de Som, Estação de Mixagem** | O computador em que o técnico mixa. É o que está ligado à X32 por USB. |
| Receptor | **OBS / vMix, Receptor de Transmissão** | O computador que roda o OBS e só recebe o áudio pronto, com tela limpa. |

É possível trocar de perfil depois. No Receptor, use o botão **Ir para Estação de Mixagem**.

**Princípio de segurança:** o áudio nunca depende de login nem de internet. Se o painel travar ou a rede externa cair, o Master continua sendo entregue.

---

## 2. Topologia recomendada: dois Macs

```
                         cabo Ethernet Gigabit
X32 ──USB──► Mac A  ─────────────────────────────►  Mac B ──► driver "Laive Audio" ──► OBS Studio
          (Estação de Mixagem)                     (Receptor)
          técnico mixa aqui                        só recebe o Master pronto
          ouve Solo/PFL no fone
```

| Máquina | Perfil | Papel no Bridge | Conteúdo |
| --- | --- | --- | --- |
| **Mac A** (ligado à X32) | Técnico de Som | **Fonte (junto da mesa)** | **Áudio final (estéreo)** |
| **Mac B** (roda o OBS) | OBS / vMix | **Destino** | recebe o stream da Fonte |

**Como funciona o tempo real:** o técnico mexe no Mac A e o resultado chega ao Mac B como um fluxo contínuo. Qualquer ajuste, como fader, EQ ou troca de cena, vai ao ar com o atraso do Bridge, na casa de dezenas de milissegundos (reserva de jitter de no mínimo 8 ms mais a rede e o buffer da placa). Esse valor não foi medido em Macs reais **[a validar]**.

**O que o Mac B não faz:** ele recebe só o estéreo final. Ele não mexe em canais individuais.

---

## 3. Antes de começar: requisitos e rede

### Equipamentos

- Dois Macs (Apple Silicon ou Intel, macOS 12 ou mais novo, pois o instalador é universal com alvo mínimo 12.0).
- Behringer X32 com a placa **X-USB** (32 canais), ligada ao Mac A por cabo USB de boa qualidade, de até cerca de 5 m.
- **Cabo Ethernet Gigabit** entre os Macs, direto ou por switch Gigabit. Não use Wi-Fi para o áudio.
- Fone de ouvido para o técnico, ligado ao Mac A.

### Rede

| Item | Valor |
| --- | --- |
| Porta de áudio do Bridge | **UDP 7321** (padrão) |
| Porta de descoberta | **UDP 7322** |
| Porta de pareamento | **UDP 7323** |
| Painel local | TCP 7320, **só em `127.0.0.1`** (não é exposto na rede) |
| Banda das 32 entradas | cerca de 37 Mbps (só no modo de motor remoto, seção 19) |
| Banda do Master estéreo | muito baixa, bem abaixo de 5 Mbps |

Recomendações:

- Use **IPs fixos** (ou reservas no roteador) nos dois Macs, na mesma sub-rede, por exemplo `192.168.1.10` (Mac A) e `192.168.1.20` (Mac B).
- Se a rede tiver VLANs que bloqueiam broadcast, a descoberta automática de streams não funciona. Nesse caso informe o IP do destino na Fonte (seção 18).
- Desative a suspensão do Mac durante a transmissão (*Ajustes do Sistema, Bateria ou Economia de Energia*, e *Impedir repouso automático*).

### Áudio

- Taxa de amostragem de **48 kHz** em todo lugar (Laive, OBS e dispositivos).

---

## 4. Instalação nos dois Macs

Repita em **cada Mac**.

1. Baixe `LaiveAudioDriver-<versão>-macOS.pkg` em **Releases** do repositório: https://github.com/trionustudio/laive-plugin-audio/releases
2. Abra o `.pkg` e conclua o instalador. Ele instala:
   - `/Applications/Laive Audio Driver.app`
   - `/Library/Audio/Plug-Ins/HAL/LaiveAudio.driver` (dispositivo **Laive Audio**)
3. Ao final o instalador reinicia o `coreaudiod`. Se o dispositivo **Laive Audio** não aparecer no OBS, reinicie o Mac.
4. Abra **Laive Audio Driver** na pasta Aplicativos. O app abre em uma janela própria.

### Aviso do Gatekeeper (instaladores sem assinatura)

Enquanto os instaladores não forem assinados e notarizados pela Apple, o macOS bloqueia a abertura. Clique com o botão direito no `.pkg`, escolha **Abrir** e confirme. Se for necessário, libere em *Ajustes do Sistema, Privacidade e Segurança, Abrir mesmo assim*. A mesma liberação pode ser pedida para o app na primeira abertura.

### Permissões do macOS

- **Microfone:** autorize quando o macOS pedir. Sem essa permissão o Laive não captura a X32 (o macOS trata a entrada USB como microfone). Se negou por engano, ajuste em *Privacidade e Segurança, Microfone*.
- **Rede local e firewall:** se o macOS perguntar sobre conexões de entrada para o `laive-server`, clique em **Permitir** em **ambos** os Macs. Sem isso o Bridge não conecta.

### Diagnóstico da instalação

Em *Conexão*, o quadro **Integração OBS / vMix** mostra se o driver **Laive Audio (CoreAudio HAL)** está registrado, e se a **Memória compartilhada de áudio** está ativa (48 kHz, Float32, baixa latência). Use-o para conferir a instalação antes da live.

### Logs

O motor grava o log em `~/Library/Logs/LaiveAudioDriver/server.log`. Consulte esse arquivo ao diagnosticar falhas de inicialização.

---

## 5. Configurar o Mac da mesa (Estação de Mixagem)

### 5.1 Escolher o perfil

Na primeira execução, escolha **Técnico de Som, Estação de Mixagem**.

### 5.2 Conectar a X32 por USB

1. Ligue a X32 e conecte o USB ao Mac A.
2. Abra **Conexão**.
3. No transporte, escolha **USB local (X-USB no computador da live)**.
4. Em **Áudio**, selecione a **Entrada**: o dispositivo da X32 (X-USB).
5. A tela mostra quantos canais a entrada entrega. **Confirme que são 32.** Se aparecer menos, os demais canais ficam mudos (indicado em destaque). Nesse caso confira o cabo, a configuração da X-USB na mesa e a taxa de 48 kHz **[a validar no macOS]**.
6. Em **Saída**, escolha um **fone dedicado**: uma interface ou saída que **não seja** a saída padrão do sistema nem um cabo virtual. A saída padrão e os cabos virtuais recebem o **Master ST**, e nesse caso o botão do próximo passo fica desabilitado.
7. Ative **Fone local acompanha Solo / PFL** (o botão passa de *Desligado* para *Ativo*). Ao clicar em Solo em qualquer canal, o fone local toca o Cue/PFL sem afetar o Master enviado ao OBS.

> **Roteamento na X32:** no menu de roteamento da mesa, a placa X-USB deve receber os canais que você quer mixar na transmissão. Essa configuração é feita na X32, não no Laive. Defina com o responsável pela mesa quais canais (por exemplo, entradas diretas, pré-fader) vão para a X-USB.

### 5.3 Ajustes de áudio

| Ajuste | Onde | Recomendação |
| --- | --- | --- |
| Latência do motor de mixagem | *Conexão, Latência do motor* | **20 ms** para a transmissão (padrão). Use **5 ms** só para monitoração em fone, com mais carga de CPU. |
| Delay de sincronia com o vídeo | *Conexão, Delay de sincronia com o vídeo* (`0` a `300 ms`) | Ajuste até o áudio casar com a imagem da câmera. Duplo clique zera. |

### 5.4 Ligar o Bridge como Fonte

1. Em **Conexão**, abra o painel **Laive Bridge**.
2. **Função desta máquina:** **Fonte (junto da mesa)**.
3. **Conteúdo:** **Áudio final (estéreo)**.
4. **Nome do stream:** um nome claro, por exemplo `Master ST`.
5. **Código da rede:** clique em **Gerar código** (16 caracteres aleatórios) e **anote**. O mesmo código vai nos dois Macs. Regras: de 16 a 128 caracteres.
6. **Porta de áudio (UDP):** deixe o padrão `7321`.
7. Clique em **Iniciar Bridge**.

Para parear, inicie a busca no Destino e confira o mesmo PIN de quatro dígitos nas duas telas antes de aceitar na Fonte. Se UDP 7323 estiver indisponível, use a configuração manual com o código de rede e o stream da Fonte.

A Fonte só envia áudio a quem se inscrever. O Mac A continua entregando ao driver, à saída local e à gravação.

> **Código da rede é segredo.** Ele cifra o áudio. Não o publique, não o envie por canais abertos e troque-o se alguém que o conhecia sair da equipe. No macOS ele fica salvo em texto no arquivo de configuração do Bridge (somente no Windows há proteção por DPAPI). Proteja o Mac com senha de usuário.

---

## 6. Configurar o Mac do OBS (Receptor)

### 6.1 Escolher o perfil

Na primeira execução, escolha **OBS / vMix, Receptor de Transmissão**. A tela **Receptor OBS / vMix** é limpa, pensada para ficar aberta durante a live.

### 6.2 Receber o stream

1. Em **Recepção da Rede Local**, digite o **Código da rede** (o mesmo do Mac A).
2. Confira a **Porta UDP** (`7321`).
3. Aguarde a lista de streams. O stream do Mac A (`Master ST`) aparece sozinho. Se não aparecer, a tela informa: *Nenhum stream encontrado. Confira se a fonte está ligada, no mesmo código e na mesma rede.*
4. Clique em **Receber** no stream desejado.

### 6.3 Ler o status

| Indicação | Significado |
| --- | --- |
| **No ar** com o nome do stream | Recebendo e entregando ao driver. |
| **Aguardando** | Bridge ligado, sem stream assinado ainda. |
| **Desligado** | Bridge parado. |
| **Motor ativo / Reconectando** | Estado do motor local. |

A tela mostra ainda **Latência**, **Perda**, **Redes ativas** e **Quedas de buffer** (seção 18 explica cada um).

Para parar, use **Parar** no stream ou **Desconectar Receptor**.

> A assinatura é feita pelo **nome** do stream. Se o Mac A reiniciar, o Mac B reassina sozinho.

---

## 7. Configurar o OBS Studio

1. Em *Configurações, Áudio*, defina **Taxa de amostragem: 48 kHz**.
2. Adicione uma fonte **Captura de entrada de áudio**.
3. Em *Dispositivo*, selecione **Laive Audio**.
4. Confirme que o medidor da fonte se mexe quando há som na mesa. Para testar sem a mesa, use no Laive, em *Conexão, Integração OBS / vMix*, o botão **Enviar tom de teste 1 kHz** (e **Parar tom 1 kHz** depois).
5. Se o OBS tiver outras fontes de áudio (microfone do próprio Mac, áudio da área de trabalho), **desative-as** para não duplicar o som.

**Mantenha o Laive aberto no Mac B durante toda a transmissão.** O driver só recebe áudio enquanto o motor está rodando.

---

## 8. Operação: a tela de mixagem

Na Estação de Mixagem a barra lateral tem cinco áreas: **Mixer**, **Cenas**, **Assistente**, **Conexão** e **Conta**.

### Cabeçalho

- **Barra de cenas** com atalhos `1` a `9`.
- Status do motor (**WebSocket**) e da **X32**.
- Leitura de **loudness** momentâneo e de curto prazo.
- Botão **Gravar WAV**.
- **Faixa de alertas** logo abaixo, com os avisos ativos. Clique no alerta para ir ao canal em questão.

### Área do Mixer

1. **Palco de EQ:** curva de resposta, nós arrastáveis (`HPF`, `Low`, `Mid`, `High`) e espectro em tempo real do canal em foco.
2. **Parâmetros do canal:** `Trim`, `Pan`, `Compressor`, `Gate`, envios de `Reverb` e `Delay`, `Grupo`, nome, cor e papel.
3. **Barras de loudness:** leituras LUFS e as chaves de automação.
4. **Console:** faders verticais com medidores, botões `M` (mute) e `S` (solo/PFL), bancos de canais e retornos `FX1 Reverb` e `FX2 Delay`.
5. **Master ST:** faixa fixa à direita com fader Master, limiter, delay de sincronia e medidores de saída.

### Bancos de canais

Para não rolar 32 faders, agrupe em **bancos** (por exemplo `Bateria`, `Vozes`, `Coral`). Use o botão de bancos para criar, renomear, reordenar e escolher os canais de cada banco. A organização é salva em disco.

### Nome, cor e papel do canal

Clique no nome do canal para renomear e escolher a cor. O **papel** (Pregador, Voz, Playback, Instrumento, Ambiente) define o alvo de nível da automação (seção 12).

---

## 9. Cadeia de processamento por canal

A ordem do sinal em cada canal:

| Etapa | Faixa e comportamento |
| --- | --- |
| **Trim** | Ganho digital de entrada, `-18` a `+18 dB`. |
| **HPF** | Filtro passa-altas, desligado ou de `20` a `400 Hz`. Típico: 80 a 120 Hz para voz. |
| **EQ de 3 bandas** | `Low` (shelf em 120 Hz), `Mid` (sino em 1,5 kHz, Q 0,9) e `High` (shelf em 7 kHz). |
| **Compressor** | `Off` (desligado), `Suave` (~2:1 acima de −7 dBFS), `Médio` (~3,5:1 acima de −11 dBFS), `Forte` (~6:1 acima de −16 dBFS). |
| **Gate** | Fixo, em torno de −38 dBFS: abaixo disso atenua 20 dB, para limpar microfones parados. |
| **Fader, Mute, Solo/PFL, Pan** | Controle de nível e posição (`L-C-R`). |
| **Envios de FX** | `FX1 Reverb` e `FX2 Delay`, com retornos estéreo próprios. |

### Presets de EQ

De fábrica: *Flat, Voz masculina, Voz feminina, Pregação, Violão, Teclado, Bateria*. Você pode criar **presets próprios** no gerenciador de presets de EQ (salvos em disco).

### Subgrupos

Crie grupos livres (por exemplo *Vozes, Banda, Pregação, Ambiência*), cada um com fader e mute próprios. Atribua o canal ao grupo no campo **Grupo** dos parâmetros.

### Boas práticas de ganho

1. Ajuste o **Trim** para o sinal ficar forte sem acender o alerta de clipping no canal.
2. Corte graves desnecessários com o **HPF** antes de mexer no EQ.
3. Use o **compressor** `Suave` em vozes como ponto de partida.
4. Use o **gate** para silenciar microfones ociosos, não como efeito.
5. Evite somar o mesmo instrumento em dois canais sem verificar a fase (alerta de fase na seção 13).

---

## 10. Master, loudness e proteção

### Master ST

Recebe a mixagem final, passa pelo **Limiter** e pelo **Delay de sincronia**, e alimenta o driver, a saída local, o gravador WAV e o Bridge.

### Limiter

*Brickwall* estéreo com detecção de true peak (4×), ataque de 1,5 ms e release de 50 ms. O **teto** padrão é **−1,0 dBTP**. Há botão de bypass. Mantenha ligado durante a live.

### Medidores de loudness (ITU-R BS.1770-4 / EBU R128)

| Medida | O que mostra |
| --- | --- |
| **Momentâneo** | Janela de 400 ms. |
| **Curto prazo** | Janela de 3 s. É a referência para o alvo. |
| **Integrado** | Média desde o último reset, com gating. Use **Zerar I** para reiniciar. |
| **LRA** | Variação de loudness (faixa dinâmica). |
| **True Peak** | Pico real, em dBTP. |
| **Correlação L/R** | Compatibilidade mono. Valores muito negativos indicam risco de cancelamento. |

### Alvo recomendado

**−14 LUFS** de curto prazo para streaming, com true peak abaixo de **−1 dBTP**. O alvo é configurável (aparece em *Cenas, Alvo de loudness*).

---

## 11. Cenas

Uma **cena** é uma foto do estado do mix que você chama com um clique ou com as teclas `1` a `9`. Exemplos: *Louvor*, *Pregação*, *Oração*, *Entrada*.

### Criar e atualizar

- **Nova cena do mix atual:** na barra de cenas, use **+ Nova cena do mix atual**. A cena guarda o que está no mix agora.
- Quando o mix difere da cena ativa, a interface marca **alterada**. Salvar por cima pede confirmação (*Sobrescrever a cena?*).
- Há botões para **cena anterior**, **próxima cena** e **voltar para a cena anterior**.
- Em *Cenas* você renomeia, descreve, reordena, exclui, **exporta** e **importa** cenas de um arquivo.

### O que a cena restaura (escopo)

Em *O que esta cena restaura*, marque só o necessário. Assim uma troca de cena não desfaz ajustes que você quer manter.

| Item | O que restaura |
| --- | --- |
| **Faders** | Volume, trim e pan dos canais. |
| **Mutes** | Canais mutados. |
| **EQ** | HPF e bandas. |
| **Dinâmica** | Compressor e gate. |
| **Envios e FX** | Reverb, delay e retornos. |
| **Grupos** | Grupos e seus níveis. |
| **Master** | Fader, limiter e sincronia. |
| **Automação** | Estado das automações (assistente, automixer, ducking, correção de loudness) e o alvo de loudness. |

### Transição

**Transição ao entrar** define a duração do fade entre cenas (de instantânea até alguns segundos). Use fades curtos para evitar saltos de volume.

### Dica de operação

Monte as cenas **no ensaio**, nunca durante a live. Durante o culto, prefira trocar de cena em vez de mexer em vários faders ao mesmo tempo.

---

## 12. Automações

Ficam nas barras de loudness e podem ser incluídas nas cenas. Todas são opcionais. **Comece com tudo desligado e ligue uma por vez no ensaio.**

| Automação | O que faz |
| --- | --- |
| **Assistente de nível** | Sugere e puxa devagar cada canal ativo para o nível-alvo do seu papel. |
| **Automixer de fala** | Divide o ganho entre os microfones de fala ativos, priorizando quem fala. |
| **Auto-ducking** | Abaixa a banda e o playback (cerca de 8,4 dB) enquanto o **Pregador** fala. |
| **Correção de loudness** | Ajusta o Master devagar (constante de cerca de 6 s, limitado a ±6 dB) para manter o alvo de LUFS. |

Níveis-alvo por papel (RMS): Pregador ≈ −13 dBFS, Voz ≈ −15, Playback ≈ −16, Instrumento ≈ −17, Ambiente ≈ −23.

> **Atenção:** a correção de loudness compensa um mix mal ajustado, mas não substitui um bom ganho. Se ela vive no limite de ±6 dB, revise o mix.

---

## 13. Alertas do monitor

O monitor avalia o áudio continuamente, com atraso de confirmação para não piscar. Os alertas aparecem na faixa abaixo do cabeçalho.

| Alerta | Gravidade | Condição | Ação |
| --- | --- | --- | --- |
| **True peak em clipping** (`tp_clip`) | Crítico | True peak acima de `0,0 dBTP` | Abaixe o Master ou os canais mais altos. Verifique o limiter. |
| **True peak alto** (`tp_hot`) | Aviso | Acima do teto (padrão −1 dBTP) por 0,5 s | Reduza o nível geral. |
| **Loudness alto / baixo** (`loudness_high`, `loudness_low`) | Aviso / Info | Curto prazo fora de ±3 LU do alvo por 10 a 15 s | Ajuste o Master ou ligue a correção de loudness. |
| **Silêncio** (`silence`) | Aviso | Master em silêncio (≤ −60 LUFS) por mais de 10 s depois de já ter tido programa | Verifique mutes, a Fonte, o cabo e o Bridge. |
| **Fase** (`phase`) | Aviso | Correlação L/R abaixo de −0,3 por 5 s | Verifique polaridade e microfones duplicados. |
| **Canal em clipping** (`ch_clip_N`) | Aviso | Canal acima de −1,0 dBFS por 0,3 s | Reduza o Trim ou o fader do canal. Clique no alerta para focar. |

---

## 14. Monitoramento no fone (Solo/PFL e Cue)

O Laive tem **dois barramentos**: o **Master ST** (vai para a transmissão) e o **Cue/PFL** (só para o fone do técnico). Apertar `S` num canal envia o som para o **Cue**, **sem vazar para a live**.

### No Mac A (técnico ao lado da mesa)

- Escolha em **Saída** um fone dedicado (não a saída padrão do sistema nem um cabo virtual) e ative **Fone local acompanha Solo / PFL** em *Conexão*. Ao clicar em Solo em qualquer canal, o fone toca o Cue/PFL sem afetar o Master enviado ao OBS.
- Se a saída escolhida for a padrão do sistema ou um cabo virtual, ela recebe o **Master ST** e o botão fica desabilitado. Nesse caso use o monitor web para ouvir o Solo.

### Fone no navegador (monitor web)

O painel tem um controle de **retorno de áudio no fone** com **Fonte do fone** (`Auto`, `ST` ou `Cue`), **volume** e botão liga/desliga. Serve para ouvir o Master ou o Cue pelo navegador, útil em uma estação remota. **[a validar o uso em Mac]**

### Cue por rede (técnico em outro computador)

Em outra topologia, o Cue pode ser publicado como stream próprio (**Cue / PFL (fone do técnico)**) e tocado no fone de outro Laive. Use com latência do motor em **5 ms**. Detalhes na seção 19.

---

## 15. Gravação e backup

### Gravar WAV

O botão **Gravar WAV** no cabeçalho grava o Master. Os arquivos ficam na pasta `recordings` dentro do diretório de dados do Laive e se chamam `laive-live-<id>.wav`.

### Onde ficam os dados

| Sistema | Pasta |
| --- | --- |
| macOS | `~/.local/share/laive-audio-driver` |
| Windows | `%APPDATA%\LaiveAudioDriver` |

Nessa pasta ficam presets de EQ, bancos e layout de canais, cenas, a configuração do Bridge e as gravações.

### Backup

Antes de atualizar o Laive, trocar de Mac ou formatar, **copie essa pasta inteira**. Para restaurar, feche o Laive e coloque a pasta de volta. Faça uma cópia depois de montar as cenas e presets do ensaio.

---

## 16. Co-piloto de mixagem (IA)

Aba **Assistente**. É um conselheiro técnico que **lê** o estado do mix e as medições e responde com diagnóstico e sugestões de ajuste. Ele **não ouve o áudio** e **nunca altera o mix**.

- Responde com veredito (`CRÍTICO`, `ATENÇÃO`, `OK`), evidências e uma lista priorizada de ajustes (de → para).
- Exige a variável de ambiente `ANTHROPIC_API_KEY` no processo do Laive e acesso à internet. Sem ela o restante do Laive funciona normalmente.
- O histórico do chat fica salvo localmente.

Use o Co-piloto no **ensaio** para revisar o mix. Durante a live, não dependa dele.

---

## 17. Rotina de culto: checklists

### Antes (30 a 60 min antes)

- [ ] X32 ligada, USB conectado ao Mac A, cabo Ethernet nos dois Macs.
- [ ] Os dois Macs com suspensão desativada e carregadores ligados.
- [ ] Abrir o Laive no **Mac A**, depois no **Mac B**.
- [ ] Mac A: *Conexão* mostra **32 canais** na entrada e a X32 como conectada.
- [ ] Mac A: **Bridge** mostrando **Transmitindo** (estado de streaming).
- [ ] Mac B: status **No ar** com o nome do stream, **Perda** em 0 e **Quedas de buffer** estáveis.
- [ ] OBS: fonte **Laive Audio** com medidor se movendo.
- [ ] Passagem de som: ajustar Trim canal a canal; conferir alertas de clipping.
- [ ] Escolher a cena inicial; conferir loudness de curto prazo perto de **−14 LUFS**.
- [ ] Confirmar o **delay de sincronia** com a imagem da câmera.
- [ ] Iniciar a **gravação WAV** como reserva, se desejado.

### Durante

- Olhe a **faixa de alertas** e o **loudness de curto prazo**.
- Troque de cena com `1` a `9` em vez de mexer em muitos faders.
- Use Solo (`S`) no fone para checar um canal, sem vazar para a live.
- Não feche o Laive no Mac B.

### Depois

- [ ] Parar a gravação WAV e copiar o arquivo.
- [ ] Salvar as cenas alteradas que valem a pena manter.
- [ ] Fechar o OBS, depois o Laive no Mac B, depois o Laive no Mac A.
- [ ] Anotar problemas para o próximo ensaio.

---

## 18. Rede avançada: redundância, latência e segurança

### Telemetria do Bridge

| Campo | Significado |
| --- | --- |
| **Perda** | Percentual de pacotes perdidos. Deve ficar perto de 0. |
| **Latência até o driver** | Atraso total do stream até o driver. |
| **Deriva dos relógios** | Diferença entre os relógios das duas máquinas, em ppm. O Laive compensa por reamostragem. |
| **Quedas de buffer** | Quantas vezes o buffer esvaziou. Aumentando, há problema de rede ou de CPU. |
| **Destinos** (na Fonte) | Quantos destinos estão inscritos. |
| **Buffer no destino** | Quanto áudio o destino mantém em reserva. |
| **Pacotes** | Contador de pacotes. |
| **Redes ativas** | `1` ou `2`. Com `2`, a redundância está ativa. |

### Redundância de rede (duas redes)

Para culto ao vivo, o Laive envia **cada pacote duas vezes**, uma por rede, quando a Fonte e o Destino têm um IP em cada rede. Se uma rede cai, a outra segue sem corte e sem reconfigurar. A tela mostra **Redes ativas: 2**.

Para usar: dê ao Mac A e ao Mac B uma segunda conexão em outra rede (por exemplo, Ethernet em um switch e um adaptador USB-Ethernet em outro). A descoberta é automática. Se não achar o caminho, preencha o campo **IP do destino na 2ª rede** (por exemplo, `10.0.1.20`). O custo é o dobro de banda na Fonte.

### IP fixo do destino

Se a descoberta por broadcast não atravessa a rede (VLANs), preencha **IP do destino** na Fonte (campo *só se o destino não aparecer sozinho*).

### Latência

A latência total inclui a **latência do motor** (20 ou 5 ms), a **rede** (reserva mínima de jitter de 8 ms) e o **buffer da placa de som**. No fone o total fica na casa de **20 a 30 ms, nunca abaixo de cerca de 10 ms**.

### Segurança do Bridge

- O áudio é cifrado com **ChaCha20-Poly1305**, com a chave derivada do código da rede (PBKDF2-SHA256, 200.000 iterações). Quem não tem o código não vê os streams, não ouve e não injeta pacotes.
- O código é **compartilhado** por toda a rede. Use um código longo e aleatório (o botão **Gerar código** faz isso) e troque-o quando alguém sair da equipe.
- Não há proteção contra repetição de pacote capturado além da janela de sequência. Use uma rede de produção separada da rede de visitantes.

---

## 19. Outras topologias

### A. Máquina única

X32 por USB no mesmo Mac que roda o OBS. Perfil **Técnico de Som**, transporte **USB local**. O OBS captura **Laive Audio**. Sem Bridge.

### B. Dois Macs com Master pronto (a deste manual)

Seções 5 e 6.

### C. Motor remoto (mixar no Mac do OBS)

Use quando quiser mixar no Mac B e ter a mesa só como captura no Mac A.

- **Mac A:** Fonte, conteúdo **Entradas da mesa (32 canais)**. Ele só captura a X-USB e publica `Entradas X32`.
- **Mac B:** Destino, com o mesmo conteúdo. Ele recebe os 32 canais, mixa com o próprio painel e entrega o Master ao driver.
- Os 32 canais viajam como 4 fluxos de 8 canais em `int24`, cerca de 37 Mbps, sem canais faltando (se um fluxo se perde, o bloco inteiro é ocultado).
- **Limitação:** cada instância tem **uma única ponte**. O Mac B não pode, ao mesmo tempo, receber entradas e reenviar o Master para um terceiro computador. Também por isso o fluxo "Mac da mesa, Mac do técnico, Mac do OBS" **não é suportado**.
- Para o técnico mixar do Mac B sem estar nele, é preciso o **painel remoto** (HTTPS com WorkOS, em `Docs/05-workos-login.md`). **[Não validado]**

### D. Mixagem na própria X32 (OSC)

Transporte **OSC na X32 + captura L-R**. Digite o IP da X32 (menu *Setup, Network* da mesa; exemplo `192.168.1.50`). O Laive consulta a mesa por OSC (porta UDP `10023`, apenas leitura) para mostrar o status, e captura o estéreo da entrada L/R que você selecionar. O Laive aplica o acabamento (loudness, limiter, lip-sync). **O Laive não altera nada na X32.**

### E. Cue por rede

Fonte com conteúdo **Cue / PFL (fone do técnico)** e Destino na máquina do fone. Use com latência do motor em 5 ms.

---

## 20. Solução de problemas

| Sintoma | Causa provável | O que fazer |
| --- | --- | --- |
| O app abre e fecha ou mostra erro de motor | Porta 7320 ocupada ou falha de inicialização | Feche outras cópias do Laive. Veja `~/Library/Logs/LaiveAudioDriver/server.log`. |
| A entrada mostra menos de 32 canais | Roteamento da X-USB ou taxa de amostragem | Revise o roteamento na X32 e a taxa de 48 kHz. Reconecte o USB. |
| Sem sinal da X32 | Permissão de microfone negada | *Ajustes do Sistema, Privacidade e Segurança, Microfone*: autorize o Laive. |
| **Nenhum stream encontrado** no Mac B | Código diferente, Fonte desligada, firewall ou rede | Confira o código nos dois Macs, que a Fonte está em *Transmitindo*, as permissões de rede e o cabo. Tente o **IP do destino** na Fonte. |
| Fonte em *Aguardando* e nunca em *Transmitindo* | Nenhum destino inscrito | Clique em **Receber** no Mac B. |
| **Perda** acima de 0% | Cabo ruim, switch sobrecarregado, Wi-Fi | Use cabo Gigabit, evite Wi-Fi, reduza o tráfego da rede. Considere a segunda rede. |
| **Quedas de buffer** subindo | Rede instável ou CPU saturada | Feche programas pesados no Mac. Verifique a rede. |
| Estalos no áudio | Latência do motor baixa demais ou CPU alta | Volte a latência para **20 ms**. Feche apps pesados. |
| O OBS não vê **Laive Audio** | Driver não carregou | Reinstale o `.pkg` e reinicie o Mac. |
| OBS sem som, mas o Mac B mostra *No ar* | Fonte errada no OBS | Selecione **Laive Audio** e 48 kHz no OBS. |
| Áudio e vídeo fora de sincronia | Delay de sincronia | Ajuste **Delay de sincronia com o vídeo** no Mac A (`0` a `300 ms`). |
| Som distorcido | Clipping de canal ou do Master | Veja a faixa de alertas. Reduza o Trim ou o Master. |
| Som "fino" ou sumindo em mono | Fase invertida | Verifique microfones duplicados e polaridade (alerta de fase). |
| Co-piloto indisponível | `ANTHROPIC_API_KEY` ausente ou sem internet | Defina a variável e reinicie o Laive. |
| Aviso de segurança ao abrir o app | Instalador sem assinatura | Botão direito, **Abrir**, ou *Privacidade e Segurança, Abrir mesmo assim*. |

### Plano B durante a live

1. Se o Bridge cair, o Mac B reconecta sozinho quando a Fonte voltar (a assinatura é pelo nome). Se não voltar, clique em **Receber** de novo.
2. Se a rede cair e o Master parar, tenha uma **segunda rede** (seção 18) ou um plano de contingência: na impossibilidade, ligue a X32 por USB diretamente ao Mac do OBS (topologia A).
3. Mantenha a **gravação WAV** rodando como reserva do áudio.

---

## 21. Referência rápida

### Teclas

| Tecla | Ação |
| --- | --- |
| `1` a `9` | Chama a cena correspondente. |
| `⌘Q` | Encerra o Laive. |
| `⌘M` | Minimiza a janela. |
| `⌘W` | Fecha a janela e encerra o app (o motor continua rodando em segundo plano). |

### Valores padrão

| Item | Valor |
| --- | --- |
| Taxa de amostragem | 48 kHz |
| Alvo de loudness | −14 LUFS (curto prazo) |
| Teto do limiter | −1,0 dBTP |
| Latência do motor | 20 ms (ou 5 ms) |
| Porta do painel | TCP 7320 (somente local) |
| Portas do Bridge | UDP 7321 (áudio), 7322 (descoberta) e 7323 (pareamento) |
| Porta OSC da X32 | UDP 10023 |
| Código do Bridge | 16 a 128 caracteres |
| Delay de sincronia | 0 a 300 ms |
| Trim | −18 a +18 dB |

### Locais

| O quê | Onde |
| --- | --- |
| Aplicativo | `/Applications/Laive Audio Driver.app` |
| Driver | `/Library/Audio/Plug-Ins/HAL/LaiveAudio.driver` |
| Dados e gravações | `~/.local/share/laive-audio-driver` |
| Log | `~/Library/Logs/LaiveAudioDriver/server.log` |

---

## 22. Glossário

- **Bridge:** transporte de áudio entre duas máquinas pela rede local, cifrado.
- **Fonte / Destino:** quem envia e quem recebe no Bridge.
- **Master ST:** barramento estéreo final, que vai para a transmissão.
- **Cue / PFL:** barramento de escuta (solo), só para o fone do técnico.
- **Motor remoto:** modo em que a mixagem roda no destino, com as 32 entradas vindas pela rede.
- **LUFS:** unidade de loudness. Mede o volume percebido.
- **dBTP:** decibéis de true peak, o pico real do sinal.
- **LRA:** faixa de variação de loudness.
- **Trim:** ganho de entrada do canal.
- **HPF:** filtro passa-altas, corta os graves.
- **Gate:** silencia um canal abaixo de um nível.
- **PFL:** escuta pré-fader.
- **Jitter:** variação no tempo de chegada dos pacotes de rede.
- **Deriva de relógio (drift):** diferença de velocidade entre os relógios de duas placas.
- **ppm:** partes por milhão, unidade da deriva.
- **Lip-sync:** alinhamento do áudio com a imagem.
- **HAL:** camada de driver de áudio do macOS (CoreAudio).
