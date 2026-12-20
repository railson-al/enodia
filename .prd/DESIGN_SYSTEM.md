# Enodia — Design System

**Versão:** 0.2 · **Status:** implementado (ADR-010) · **Data:** 2026-12-20

## 1. Direção visual

Calma e legível: um fundo lateral, um único painel arredondado com a tela atual e muito texto, pouca caixa. Verde como única cor de destaque; vermelho só para produção, erro e ação destrutiva. Não copiar identidade visual de Zed/Termius.

Princípios: listas em vez de cards; bordas finas; sombra só em overlays; cor nunca é a única informação; interação por teclado e mouse; nada concorre com o terminal.

## 2. Tokens de cor

Fonte da verdade: `apps/desktop/src/styles/tokens.css`. Features usam os nomes semânticos, nunca hex.

| Token CSS | Dark | Light | Uso |
|---|---|---|---|
| `--side` | #151718 | #F1F3F3 | janela, navegação |
| `--pane` | #1D2021 | #FCFDFD | painel, campos, menus, terminal |
| `--text` | #ECEFEF | #1A1D1E | texto principal |
| `--text-muted` | #A2A9AB | #5C6366 | texto secundário |
| `--line` | #303537 | #E1E5E6 | divisores e bordas |
| `--control` | #495053 | #C6CBCD | borda da busca, scrollbar |
| `--hover` / `--selected` | #272B2C / #2B3031 | #E6E9EA / #E1E5E6 | estados |
| `--track` | #2A2E30 | #E9ECED | fundo do segmented |
| `--idle` | #6A7275 | #9DA4A7 | ponto de host desconectado |
| `--accent` / `--on-accent` | #4CC5A5 / #08251D | #0B7560 / #FFFFFF | ação primária, foco, conectado |
| `--accent-soft` | #1C3830 | #E0F1EB | destaque de fundo |
| `--warning` | #E2B266 | #80530A | atenção, conflito |
| `--danger` / `--on-danger` | #FF9C92 / #2C0B07 | #B3261E / #FFFFFF | produção, erro, destrutivo |
| `--danger-soft` | #3B2422 | #FAE9E7 | fundo de aviso |

`system` segue `prefers-color-scheme` sem reiniciar sessões. O tema do terminal é independente; por padrão acompanha a interface.

## 3. Tipografia, medidas e movimento

- Interface em Geist, endereços e código em Geist Mono, terminal em JetBrains Mono; todas empacotadas (OFL), nenhuma fonte remota.
- Escala: 12 meta, 13 label, 14 corpo, 15 seção e busca, 20 título de diálogo, 24 título de tela.
- Raios: 8 linha, 10 controle, 14 painel e diálogo. Espaçamento base 4.
- Ícones Tabler (ADR-009), traço 1.7: 18 navegação e ações, 16 dentro de botões, 28 em estado vazio.
- Transições de 150ms; folha lateral entra em 280ms. `prefers-reduced-motion` desliga todas.

## 4. App shell e layout

```text
┌──────────────┬───────────────────────────────────────────────────────┐
│ Enodia       │ (barra da tela)                              – □ ✕   │
│ Hosts        │ Hosts                     Import SSH config  New host │
│ Terminal   2 │ 7 hosts in 2 groups, 2 connected now.                 │
│ Files        │ [ Search, or type user@address to connect           ] │
│ Monitor      │ Production                                            │
│ Keys         │  ● api-01 Production     key   Connected    ▢ ∿ ⋮ Open│
│ Snippets     │  ○ api-02 Production     key   3 days ago   Connect   │
│ Sync         │                                                       │
│ Settings     │                                                       │
│ Lock vault   │                                                       │
└──────────────┴───────────────────────────────────────────────────────┘
```

| Região | Regra |
|---|---|
| Navegação | 248px; só ícones quando recolhida (Mod+B) ou em janela estreita. O número no Terminal conta sessões; o ícone em Sync avisa problema |
| Painel | margem de 8px, raio 14; a faixa do topo arrasta a janela e contém os controles no lado configurado no sistema. macOS mantém os nativos |
| Tela | coluna de até 1120px, ou 760px para formulários; Files usa a largura toda |
| Terminal | faixa do topo com abas; lista de hosts 180–380px recolhível (Mod+Shift+B); painéis divididos; painel inferior com Monitor, Transfers e Logs |

Janela de referência 1280×800, mínima 800×500. As sessões continuam montadas ao visitar outras telas.

## 5. Componentes e estados

| Componente | Padrão |
|---|---|
| Button | 40px, 36px em linha, 32px em faixas densas; primary/secondary/ghost/destructive; loading impede double submit |
| IconButton | 32px, 28px em faixas densas; tooltip e aria-label |
| Input / Select | 40px, label persistente, erro abaixo; não depender de placeholder |
| Segmented | 2–3 opções que mudam o restante do formulário (ex.: senha ou chave) |
| Menu / lista suspensa | aparência única (`menuStyles.ts`) para menu de ações, menu de contexto e Select; linha com menu de ações abre os mesmos itens no clique direito; não usar `<select>` nativo |
| HostRow | 52px: ponto de conexão, nome, ambiente, endereço, credencial, última conexão, ações e Connect/Open. Na árvore do Terminal, 32px. Ícone e cor só quando escolhidos (`hostIcons.ts`, tokens `--host-*`) |
| Tab | pílula com estado, nome e close; seleção com fundo e peso; drag com alternativa por teclado |
| SplitPane | divider 1px, hit area maior; teclado para resize e troca de foco |
| CommandPalette | modal ~560px, busca fuzzy, categorias, atalho, lista virtual se necessário |
| Dialog | 480px centralizado; folha de 440px à direita para formulários longos (host, snippet); título, consequência, ação primária e cancelamento |
| Toast | mensagens transitórias não críticas; persistir falhas importantes no painel/contexto |
| StatusDot | ícone + texto acessível: connected, connecting, offline, error, detached |
| TransferRow | nome, progresso, tamanho, velocidade quando disponível, pause/cancel conforme suporte |
| MetricTile | CPU/RAM/disco com valor, unidade, atualização e estado indisponível |

Implementar em shadcn/ui/Radix e wrappers próprios; centralizar tokens e variants. Estados: default, hover, active, selected, focus-visible, disabled, pending, error. Não esconder ação exclusiva no hover sem acesso via teclado. Botão destrutivo não deve receber foco inicial em confirmação.

## 6. Telas e fluxos

### Onboarding
Local mode como CTA principal. Explicar ausência de conta; opção de configurar self-hosted/P2P posteriormente. Desbloqueio, configuração de recuperação e importação opcional. Não bloquear uso por cadastro, newsletter ou analytics.

### Hosts
Uma seção por grupo. A busca também conecta em `user@address` sem salvar. Open volta ao terminal já conectado. Formulário: nome, endereço, porta, usuário, credencial, grupo e ambiente; sessão, ícone, tags e notas em More options. Test connection não salva nem confia em fingerprint. Credencial via referência; não exibir senha/chave. Mostrar fingerprint antes da autenticação quando desconhecida, com ações Cancel / Trust and Connect, algoritmo e SHA-256 copiável. Host key alterada: aviso bloqueante, comparar antigo/novo e revisão explícita, sem botão de bypass silencioso.

### Workspace / Terminal
Abas independentes, split, foco claro. Cada instância xterm é mantida fora do ciclo de renderização de texto React; trocar abas não encerra sessão. Mostrar barra de estado no painel para host, modo e reconexão. Estado disconnected oferece reconnect (nova sessão) ou attach (somente quando disponível). Se output replay incompleto, informar e não simular histórico. Paste multilinha pode exigir confirmação; OSC clipboard e links remotos não executam ação silenciosa. Textos de terminal não são tratados como HTML.

### Files
Tela com breadcrumb, listagem, seleção, menu de contexto e fila de transferências. Download/upload por diálogo nativo; drag-and-drop como melhoria, não requisito exclusivo. Confirmação de sobrescrita/exclusão e feedback por arquivo. Permissões e symlinks claramente identificados; não seguir links silenciosamente em operação perigosa.

### Keys e Vault
Lista de identidades sem material privado visível; tipo, fingerprint, hosts associados. Gerar/importar, copiar pública e exportar privada com desbloqueio + confirmação. Estados locked/unlocked; bloqueio e recuperação claros. Sessões existentes podem continuar após lock, conforme política visível. Nunca mostrar segredo em toast, preview ou log.

### Snippets
Busca por título/tag, editor monoespaçado com preview; ação Insert insere texto sem execução automática; ação Run separada e explícita quando suportada, com confirmação de multiline/perigo e sempre em host de produção. Identificar host/painel de destino.

### Monitor
Tela própria e bottom panel, dados Linux sob demanda. CPU por delta, RAM/disco com unidades e timestamp. Sem dado mostrar `—` / Unavailable, não 0%. Gráfico leve com janela limitada, texto alternativo e sem depender de cor.

### Sync
Opções Local / Self-hosted / P2P; status e última sincronização, pareamento, lista de dispositivos, revogação e conflitos. Explicar diferenças de Sync Only / Relay / Managed Sessions em texto simples. Confirmação específica ao habilitar servidor confiável. Indicar relay de terceiro se deliberadamente configurado; indisponibilidade P2P oferece diagnóstico, não muda modo sem consentimento. Resolver versões concorrentes com comparação e confirmação.

### Settings
Appearance, Terminal, Keybindings, Security, Sync & Network, Backup, About. Preferências com valores padrão e reset por seção. Atualizações e diagnósticos opt-in; sem links externos automáticos. Backup/restore explicam recuperação e dados afetados.

## 7. Atalhos de teclado propostos

Validar colisões em cada SO e permitir remapeamento. `Mod` = Cmd no macOS, Ctrl nos demais. Quando terminal tem foco, reservar atalhos de shell (Ctrl+C, Ctrl+D, Ctrl+Z, Ctrl+L etc.). Não capturar texto/teclas de terminal por listener global indiscriminado.

| Ação | Atalho inicial |
|---|---|
| Command Palette | Mod+K fora do terminal; Mod+Shift+P alternativa global (a validar) |
| Novo terminal / conexão | Mod+Shift+T |
| Fechar aba | Mod+Shift+W |
| Alternar aba | Mod+PageUp / PageDown |
| Split vertical / horizontal | Mod+Shift+\\ / Mod+Shift+- (validar teclado/layout) |
| Nomes na navegação | Mod+B fora do terminal |
| Lista de hosts do Terminal | Mod+Shift+B |
| Buscar hosts | Mod+Shift+F |
| Copy / paste terminal | Cmd+C/V no macOS; Ctrl+Shift+C/V no Windows/Linux |
| Cancelar modal | Esc (não interceptar dentro do terminal quando nenhum modal ativo) |

Command Palette mostra atalhos efetivos. Nenhuma ação precisa exclusivamente de mouse; foco retorna ao elemento de origem após fechar overlay.

## 8. Conteúdo e acessibilidade

UI padrão em inglês, textos curtos e acionáveis. Preparar dicionário de traduções para futuro pt-BR, sem exigir framework complexo no MVP.

| Situação | Exemplo de microcopy |
|---|---|
| Empty hosts | No hosts yet. Add a host or import your SSH config. |
| Disconnected | Connection lost. Reconnect to start a new session. |
| Managed session | Session detached. It remains active on your server. |
| Host key changed | Host identity changed. Verify the new fingerprint before connecting. |
| P2P unavailable | Peer unreachable. Local changes are saved and will sync when connected. |
| Vault locked | Unlock your vault to access credentials. |
| Conflict | This record changed on another device. Review both versions. |

WCAG 2.2 AA como alvo: texto normal ≥4.5:1, texto grande e indicadores essenciais ≥3:1, foco visível, nomes acessíveis, labels associados, navegação lógica, sem informação exclusiva por cor. Validar temas, zoom/scale 200% quando suportado e leitores de tela por plataforma; terminal screen-reader mode e limitações documentadas. Não declarar conformidade sem auditoria.

## 9. Implementação e validação visual

```text
apps/desktop/src/
  styles/{tokens.css,globals.css,terminal-themes.ts}
  components/ui/        # primitives + variants
  components/shared/    # Page, Section, StatusDot, EmptyState, SearchInput
  layouts/              # AppShell, Sidebar, WindowControls, ResizeHandle
  features/             # telas e componentes específicos
```

Critérios de aceite: temas completos, teclado/foco, resize/HiDPI, UI sem scroll horizontal não intencional, estados de erro/offline, terminal sem re-render por frame, nenhum recurso visual remoto obrigatório. Capturar screenshots reais de builds em macOS/Windows/Linux e revisar regressões. Paleta, atalhos, tamanhos mínimos e fontes são propostas a validar no spike; não representam design já testado.
