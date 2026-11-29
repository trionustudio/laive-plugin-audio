# Laive Áudio Driver — Documento Institucional

## 1. Quem Somos e Propósito

O **Laive Áudio Driver** nasce dentro do ecossistema **Laive / Davariam** com um propósito claro: **democratizar o áudio profissional em transmissões ao vivo**, eliminando barreiras técnicas, custos excessivos de licenciamento e fragilidades operacionais enfrentadas por igrejas, produtoras e equipes de eventos.

Acreditamos que excelência técnica e simplicidade operacional não são opostas. Um culto ou evento ao vivo não pode depender de roteamentos frágeis entre múltiplas ferramentas nem perder qualidade quando a equipe é composta por voluntários.

---

## 2. O Desafio do Mercado

Em transmissões ao vivo (YouTube, plataformas próprias, cultos e conferências), o áudio da sala (PA) tem dinâmica e equilíbrio completamente diferentes do áudio de transmissão:
- Instrumentos acústicos e amplificadores sobressaem no ambiente físico, mas somem na captação direta da live.
- Ambientes e microfones de público precisam de dosagem precisa para não comprometer a inteligibilidade da fala.
- A solução convencional exige placas de rede proprietárias (como Dante), licenças de software virtual (DVS), DAWs pesadas (Reaper, Logic Pro) e profissionais dedicados apenas para manter o roteamento estável.

---

## 3. A Solução Laive Áudio Driver

O **Laive Áudio Driver** unifica em uma única plataforma leve, modular e multiplataforma (**Windows** e base **macOS**) tudo o que uma operação de broadcast precisa entre a mesa de som (**Behringer X32** e futuros consoles) e o software de vídeo (**OBS Studio** e **vMix**):

1. **Driver Virtual Nativo (`Laive Audio ASIO` / `CoreAudio HAL`):** conecta o motor de áudio diretamente ao OBS Studio e vMix sem cabos virtuais genéricos de terceiros.
2. **Motor DSP Dedicado para Live (`laive-dsp`):** processamento musical enxuto e eficiente — HPF, EQ de 3 bandas com palco visual interativo, Compressor, Gate, Reverb/Delay, Subgrupos dinâmicos, Limiter Lookahead True Peak, Delay de Lip-Sync e medição **ITU-R BS.1770-4 / EBU R128** calibrada para plataformas de streaming (`-14 LUFS`, `-1,0 dBTP`).
3. **Transporte em Rede *Laive Bridge v3*:** substitui soluções proprietárias como Dante usando a rede Ethernet Gigabit comum da igreja ou evento, com descoberta automática por nome, autenticação criptográfica (**ChaCha20-Poly1305 / PBKDF2-SHA256**), compensação adaptativa de *jitter* e controle de deriva de relógio.
4. **Operação Segura e Resiliente:**
   - O áudio **nunca depende de internet ou login** para continuar no ar.
   - **Monitor de Áudio por Regras:** vigilância contínua com histerese para clipping, true peak, silêncio, loudness e cancelamento de fase.
   - **Co-piloto de Mixagem (IA):** assistência técnica sob demanda em linguagem de cabine, com acesso estritamente somente leitura para diagnosticar problemas sem risco de alterar o mix inadvertidamente.
5. **Controle Desktop e Mobile:** aplicativo nativo **Windows WebView2** (`laive-desktop`) e painel web/PWA acessível por celulares e tablets na rede local.

---

## 4. Pilares Tecnológicos e de Qualidade

- **Confiabilidade em Tempo Real:** núcleo escrito em **Rust**, garantindo baixo consumo de CPU, segurança de memória e isolamento total entre a interface gráfica e o fluxo de áudio.
- **Privacidade e Soberania Local:** configurações, cenas, presets e gravações WAV de segurança permanecem na máquina local do cliente, com persistência atômica contra quedas de energia.
- **Design Centrado na Cabine (*LADS v2 — Slate & Signal*):** interface grafite de alto conforto visual para ambientes escuros, com atalhos rápidos (`1`–`9` para cenas) e telemetria tabular sem trepidação.
- **Arquitetura Aberta a Novos Consoles:** camada de abstração (`MixerAdapter`) preparada para expandir da Behringer X32 para outros consoles digitais do mercado.

---

## 5. Público-Alvo

- **Igrejas e Ministérios de Mídia:** equipes mistas de técnicos e voluntários que precisam de consistência sonora domingo após domingo.
- **Produtoras de Eventos e Broadcast:** operações móveis ou fixas que utilizam **OBS Studio** ou **vMix** e precisam separar a mixagem da sala da mixagem da transmissão.
- **Diretores Técnicos e Integradores:** profissionais que buscam implantar uma arquitetura limpa, documentada, com instalador nativo e baixa manutenção.
