# Enodia — Design System

**Versão:** 0.1 · **Status:** proposta visual inicial · **Data:** 2026-12-14

## 1. Direção visual

Inspirado no Zed: interface de ferramenta profissional, compacta, silenciosa, com forte hierarquia de informação. Não copiar identidade visual, logotipo, fontes proprietárias ou assets de Zed/Termius. Enodia terá identidade própria; logotipo e branding final estão em aberto. Prioridade: espaço útil para o terminal, velocidade, legibilidade e fluidez.

Princípios: superfícies discretas; bordas finas em vez de sombras pesadas; cor de destaque moderada; densidade configurável futuramente; interação por teclado e mouse; nenhuma decoração que concorra com o terminal. Evitar cards gigantes, gradientes, glassmorphism e excesso de arredondamento.

## 2. Tokens de cor

Paleta proposta, não branding aprovado. Dark é referência inicial, light e system também são requisitos. Valores a validar com contraste em contexto. Usar variáveis semânticas (não hex diretamente em features).

| Token CSS | Dark | Light | Uso |
|---|---|---|---|
| `--bg` | #15181E | #F8FAFC | canvas / terminal externo |
| `--surface` | #1C2029 | #FFFFFF | sidebar / painel |
| `--surface-raised` | #242A35 | #F1F5F9 | menus / hover |
| `--surface-selected` | #303B4E | #DBEAFE | seleção |
| `--border` | #343C49 | #CBD5E1 | divisores decorativos |
| `--control-border` | #657387 | #64748B | borda de controle quando necessária para identificação |
| `--text` | #E2E8F0 | #172033 | texto principal |
| `--text-muted` | #A3AFBF | #475569 | texto secundário |
| `--text-subtle` | #8895A7 | #526276 | labels auxiliares |
| `--accent` | #93B4F3 | #1D4ED8 | links, foco, aba ativa |
| `--accent-solid` | #315FA8 | #1D4ED8 | botão primário |
| `--on-accent` | #FFFFFF | #FFFFFF | texto sobre botão |
| `--success` | #86CBA0 | #166534 | conectado / concluído |
| `--warning` | #F0C47B | #92400E | atenção / conflito |
| `--danger` | #F3A0A6 | #B91C1C | erro / ação destrutiva |
| `--focus` | #A6C5FF | #1D4ED8 | focus ring |

Exemplo de implementação (subset):

```css
:root, [data-theme="dark"] {
  --bg: #15181e;
  --surface: #1c2029;
  --text: #e2e8f0;
  --border: #343c49;
  --control-border: #657387;
  --accent: #93b4f3;
  --focus: #a6c5ff;
}
[data-theme="light"] {
  --bg: #f8fafc;
  --surface: #ffffff;
  --text: #172033;
  --border: #cbd5e1;
  --control-border: #64748b;
  --accent: #1d4ed8;
  --focus: #1d4ed8;
}
:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
```

Resolver `system` com `prefers-color-scheme`, atualizar tema sem reiniciar sessões. O tema do terminal é independente e pode ser escolhido pelo usuário. Não usar somente cor para comunicar status.

## 3. Tipografia, medidas e movimento

- Interface: system-ui, -apple-system, Segoe UI, sans-serif; opcional fonte local com licença compatível.
- Terminal: JetBrains Mono se distribuída com licença adequada, ou SF Mono / Cascadia Mono / monospace local; ligatures opt-in e fallback Unicode.
- Escala: 11px metadados; 12px labels; 13px corpo compacto; 14px campos e listas; 16px títulos de painel; 20px títulos de tela. Terminal padrão 13px, configurável 10–24px. Line-height UI 1.4–1.5; terminal inicial 1.2 a validar.
- Espaçamento base 4px: 4, 8, 12, 16, 24, 32. Raios 4px controls, 6px menus, 8px dialogs. Bordas 1px; sombras reservadas a overlays.
- Ícones Tabler (ADR-009) 16px padrão, 18–20px activity bar, 24px empty states. Ícone funcional tem nome acessível e tooltip.
- Transições 100–180ms para hover/menu; sem animação de terminal, layout animado pesado ou flash. Respeitar `prefers-reduced-motion`.

## 4. App shell e layout

```text
┌───────────────────────────────────────────────────────────────────────┐
│ Title bar / workspace name                 search / window controls │
├────┬─────────────────┬────────────────────────────────────────────────┤
│    │ HOSTS       +   │  api-prod  × │ db-prod  × │ +                  │
│ H  │ Search hosts    ├────────────────────────┬───────────────────────┤
│ S  │ ▾ Production     │ api-prod   SSH         │ db-prod  SSH          │
│ K  │   api-prod       │                        │                       │
│ N  │   db-prod        │ $ docker ps            │ $ df -h               │
│    │ ▾ Development    │ ...                    │ ...                   │
│    │   staging        │                        │                       │
│    │                  ├────────────────────────┴───────────────────────┤
│ ⚙  │                  │ Monitor │ Transfers │ Logs     CPU  RAM  DISK │
├────┴─────────────────┴────────────────────────────────────────────────┤
│ 2 active sessions           Local mode · Vault unlocked · SSH        │
└───────────────────────────────────────────────────────────────────────┘
```

| Região | Tamanho inicial / regra |
|---|---|
| Title bar | 38px, desenhada pela aplicação (`TitleBar.tsx`) e contínua com sidebar e abas: controles da janela no lado configurado no sistema, alternar sidebar, abas. macOS mantém os controles nativos; área livre arrasta a janela |
| Activity bar | 44px; Hosts, Sessions, SFTP, Identities, Snippets, Settings |
| Sidebar | 240px inicial, 180–380px ajustável; recolhível |
| Tab bar | dentro da title bar; overflow com scroll/menu; estado de conexão |
| Workspace | flexível, min pane 180×100px (ajustar em teste); split horizontal/vertical |
| Bottom panel | 180px inicial, ajustável/recolhível; oculto por padrão até uso |
| Status bar | 24px; informações compactas, sem dados secretos |

Janela desktop de referência 1280×800; mínima proposta 800×500, a validar. Em largura reduzida, recolher sidebar e mover ações secundárias a menus. Terminal recebe prioridade. Respeitar scale factor, HiDPI, controles macOS/Windows/Linux e resize. Não desenvolver layout mobile no MVP.

## 5. Componentes e estados

| Componente | Padrão |
|---|---|
| Button | 28–32px de altura; primary/secondary/ghost/destructive; loading impede double submit |
| IconButton | 28–32px de área clicável, tooltip e aria-label; alvos maiores quando necessário |
| Input / Select | 32px, label persistente, erro abaixo; não depender de placeholder |
| Input × Select | input é rebaixado (`--bg`); Select é elevado (`--surface-raised`), com ícone da opção e seta separada por divisor, para reconhecer o seletor sem ler |
| Segmented | 2–3 opções que mudam o restante do formulário (ex.: senha ou chave) |
| Menu / lista suspensa | aparência única (`menuStyles.ts`) para menu de ações, menu de contexto e Select; linha com menu de ações abre os mesmos itens no clique direito; não usar `<select>` nativo |
| HostRow | 28–32px, indentação de árvore, ícone e cor escolhidos pelo usuário (`hostIcons.ts`, tokens `--host-*`), nome truncado, ações no hover/foco |
| Tab | nome, estado, close; seleção com cor + borda; drag com alternativa por teclado |
| SplitPane | divider 1px, hit area maior; teclado para resize e troca de foco |
| CommandPalette | modal ~560px, busca fuzzy, categorias, atalho, lista virtual se necessário |
| Dialog | 400–520px padrão; até 800px em duas colunas com seções quando o formulário é longo (New host); título, consequência, ação primária e cancelamento |
| Toast | mensagens transitórias não críticas; persistir falhas importantes no painel/contexto |
| StatusDot | ícone + texto acessível: connected, connecting, offline, error, detached |
| TransferRow | nome, progresso, tamanho, velocidade quando disponível, pause/cancel conforme suporte |
| MetricTile | CPU/RAM/disco com valor, unidade, atualização e estado indisponível |

Implementar em shadcn/ui/Radix e wrappers próprios; centralizar tokens e variants. Estados: default, hover, active, selected, focus-visible, disabled, pending, error. Não esconder ação exclusiva no hover sem acesso via teclado. Botão destrutivo não deve receber foco inicial em confirmação.

## 6. Telas e fluxos

### Onboarding
Local mode como CTA principal. Explicar ausência de conta; opção de configurar self-hosted/P2P posteriormente. Desbloqueio, configuração de recuperação e importação opcional. Não bloquear uso por cadastro, newsletter ou analytics.

### Hosts
Árvore de grupos, tags e busca. Enter no host selecionado abre conexão; clique duplo configurável/convencional. Formulário: alias, endereço, porta, usuário, identidade, grupo, tags e notas. Credencial via referência; não exibir senha/chave. Mostrar fingerprint antes da autenticação quando desconhecida, com ações Cancel / Trust and Connect, algoritmo e SHA-256 copiável. Host key alterada: aviso bloqueante, comparar antigo/novo e revisão explícita, sem botão de bypass silencioso.

### Workspace / Terminal
Abas independentes, split, foco claro. Cada instância xterm é mantida fora do ciclo de renderização de texto React; trocar abas não encerra sessão. Mostrar barra de estado no painel para host, modo e reconexão. Estado disconnected oferece reconnect (nova sessão) ou attach (somente quando disponível). Se output replay incompleto, informar e não simular histórico. Paste multilinha pode exigir confirmação; OSC clipboard e links remotos não executam ação silenciosa. Textos de terminal não são tratados como HTML.

### SFTP
Painel ou aba com breadcrumb, listagem, seleção, menu de contexto e fila de transferências. Download/upload por diálogo nativo; drag-and-drop como melhoria, não requisito exclusivo. Confirmação de sobrescrita/exclusão e feedback por arquivo. Permissões e symlinks claramente identificados; não seguir links silenciosamente em operação perigosa.

### Identities e Vault
Lista de identidades sem material privado visível; tipo, fingerprint, hosts associados. Gerar/importar, copiar pública e exportar privada com desbloqueio + confirmação. Estados locked/unlocked; bloqueio e recuperação claros. Sessões existentes podem continuar após lock, conforme política visível. Nunca mostrar segredo em toast, preview ou log.

### Snippets
Busca por título/tag, editor monoespaçado com preview; ação Insert insere texto sem execução automática; ação Run separada e explícita quando suportada, com confirmação de multiline/perigo. Identificar host/painel de destino.

### Monitoring
Bottom panel, dados Linux sob demanda. CPU por delta, RAM/disco com unidades e timestamp. Sem dado mostrar `—` / Unavailable, não 0%. Gráfico leve com janela limitada, texto alternativo e sem depender de cor.

### Sync & Devices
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
| Alternar sidebar | Mod+B fora do terminal |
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
  components/shared/    # StatusDot, EmptyState, ErrorState, SecretField
  layouts/              # AppShell, Sidebar, Workspace, BottomPanel
  features/             # telas e componentes específicos
```

Critérios de aceite: temas completos, teclado/foco, resize/HiDPI, UI sem scroll horizontal não intencional, estados de erro/offline, terminal sem re-render por frame, nenhum recurso visual remoto obrigatório. Capturar screenshots reais de builds em macOS/Windows/Linux e revisar regressões. Paleta, atalhos, tamanhos mínimos e fontes são propostas a validar no spike; não representam design já testado.
