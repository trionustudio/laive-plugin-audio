# 04 — Design System, Tipografia e Padrão UI/UX (LADS v2)

Este documento define o padrão visual, tipográfico, de tokens e de interação vigente (**Laive Audio Design System v2 — "Slate & Signal"**), implementado em [`ui/src/styles/app.css`](../ui/src/styles/app.css) e [`ui/src/components/`](../ui/src/components/).

> **Nota de evolução:** Na v1 o sistema usava fundo obsidiana (`#0b0c0e`) e separação *Modo Voluntário / Modo Técnico*. Na **v2**, a interface adota perfil único direto, base grafite (`#2a2d2f`) com divisórias *hairline* e tipografia *Inter Variable* peso 300 (referência Slate + Ash), palco de EQ interativo com nós arrastáveis e curva amarela (referência Krawller), e medidores calibrados com gradiente verde→âmbar→vermelho.

---

## 1. Filosofia Visual e Princípios de UX

1. **Precision Graphite (Conforto em Cabine Escura):** superfície grafite neutra (`#2a2d2f`) com profundidade sutil (`#1e2022` / `#323638`), evitando cansaço visual sem perder contraste de leitura.
2. **Divisórias Hairline:** separação estrutural por linhas de `1px` (`rgba(255, 255, 255, 0.1)`) em vez de cartões pesados com sombras.
3. **Perfil Único Direto:** todas as ferramentas essenciais ficam acessíveis sem alternar modos, mantendo controles densos organizados em um palco claro (`EqStage` + `ChannelParams` + `Console` + `MasterRail`).
4. **Legibilidade Numérica Instantânea:** `font-variant-numeric: tabular-nums` global no `body` e família monoespaçada para valores em `dB`, `Hz`, `LUFS` e `ms`.

---

## 2. Design Tokens Vigentes (`ui/src/styles/app.css`)

### 2.1. Superfícies e Bordas
```css
:root {
  --bg: #2a2d2f;          /* Canvas principal */
  --bg-deep: #1e2022;     /* Áreas recuadas (tracks, palco EQ, gráficos) */
  --bg-raise: #323638;    /* Superfícies elevadas, modais, controles */
  --line: rgba(255, 255, 255, 0.1);
  --line-strong: rgba(255, 255, 255, 0.22);
}
```

### 2.2. Tipografia e Hierarquia de Texto
```css
:root {
  --text: #eceeed;        /* Texto principal e valores ativos */
  --text-2: #9aa0a3;      /* Labels secundários (.muted) */
  --text-3: #62686b;      /* Escalas e placeholders */

  --font-sans: 'Inter Variable', 'Inter', system-ui, -apple-system, 'Segoe UI', sans-serif;
  --font-mono: 'JetBrains Mono Variable', 'JetBrains Mono', ui-monospace, Consolas, monospace;
}
```
- Peso padrão do `body`: `300`, tamanho `15px`, `line-height: 1.4`, `letter-spacing: 0.005em`.
- Valores `.mono` usam `--font-mono` com peso `500`.

### 2.3. Paleta Semântica e Acentos
```css
:root {
  --c-coral: #ec5f4a;     /* Acento principal (--accent): marca, foco, ativo */
  --c-teal: #7fd1b9;      /* Telemetria digital / destaques */
  --c-amber: #e0a43a;     /* Atenção, Solo (S), avisos */
  --c-yellow: #dff22b;    /* Curva de resposta do EQ no EqStage */
  --c-olive: #a9a24a;
  --c-mauve: #9a6b8f;     /* Envios / efeitos */
  --c-blue: #3f62d8;
  --c-green: #3fc77a;     /* Sinal nominal / OK */
  --c-red: #ef4444;       /* Clipping / Crítico / Mute / Gravação */

  --accent: var(--c-coral);
  --gutter: 40px;
}
```

---

## 3. Arquitetura de Layout (Shell)

1. **Sidebar (`Sidebar.tsx`):** navegação principal lateral entre `Mixer`, `Cenas`, `Assistente`, `Conexão` e `Conta`.
2. **Header (`Header.tsx`):**
   - À esquerda: `SceneBar` (na aba *Mixer*, com troca rápida de cena e indicador de cena alterada) ou título da página nas demais abas.
   - À direita: badges de status (`X32`, conexão WebSocket, LUFS), botão `Gravar WAV` e `WindowControls` (minimizar, maximizar, fechar e arrastar janela no `laive-desktop`).
3. **AlertsBar (`AlertsBar.tsx`):** faixa no topo exibindo alertas ativos do `Monitor` (`CRÍTICO`, `ATENÇÃO`, `INFO`) com ação rápida para focar o canal.
4. **Workspace do Mixer (`App.tsx`):**
   - **Coluna Principal (`.main-col`):** `EqStage` → `ChannelParams` → `LoudnessBars` → `Console`.
   - **Rail Direito (`MasterRail.tsx`):** strip dedicada ao Master `ST`, Limiter (`ceiling_dbtp`, `bypass`), Lip-Sync Delay e medidores de saída.

---

## 4. Componentes e Padrões de Interação

- **Palco de EQ (`EqStage.tsx`):** gráfico interativo com espectro FFT de 96 bandas ao fundo, curva de resposta somada em `--c-yellow` e nós arrastáveis (`HPF`, `Low`, `Mid`, `High`), além de seleção/salvamento de presets (`EqPresetsModal.tsx`).
- **Controles Táteis (`ui/src/components/ui/`):**
  - `Knob.tsx`: controle rotativo por arraste vertical, com suporte a precisão fina (`Shift`) e reset por duplo-clique.
  - `VFader.tsx`: fader vertical de canal/subgrupo/master com leitura numérica em dB.
  - `Switch.tsx`, `Select.tsx`, `Modal.tsx`: primitivos padronizados com suporte a acessibilidade (`:focus-visible` com outline de `1px`).
- **Atalhos de Teclado:** teclas `1` a `9` acionam diretamente as cenas correspondentes quando nenhum input ou modal está focado.
- **PWA / Mobile:** layout responsivo servindo o mesmo bundle Vite em dispositivos Android/iOS na rede local (`http://<ip>:7320`).
