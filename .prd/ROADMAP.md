# Enodia — Roadmap de Desenvolvimento

**Versão:** 0.1 · **Status:** plano incremental proposto · **Data:** 2026-12-14

## 1. Estratégia

O objetivo é disponibilizar um cliente SSH local utilizável cedo, evoluindo até o MVP público completo. O escopo das 12 funcionalidades escolhidas, incluindo os três modos de uso e gateway opcional, permanece intacto. Entregas intermediárias são alphas/betas, não o MVP concluído.

Sprints são pacotes ordenados de trabalho, não estimativas de duração. Dimensionar após spike conforme capacidade, experiência e resultados dos testes. Segurança e critérios de aceite não podem ser descartados para antecipar release. Referências: [PRD](PRD.md), [Arquitetura](ARCHITECTURE.md), [Design](DESIGN_SYSTEM.md), [Agentes](AGENTS.md).

```mermaid
flowchart LR
    F[01 Foundation] --> C[02 SSH Client]
    C --> P[03 Productivity]
    C --> S[04 Server & Persistence]
    S --> N[05 P2P & Monitoring]
    P --> R[06 Public Release]
    N --> R
```

Produtividade e servidor podem avançar em paralelo após contratos de sessão/cofre estabilizados, sem agentes conflitantes em arquivos compartilhados.

## 2. Fase 01 — Foundation

**Resultado:** repositório inicial executável, contratos e riscos técnicos validados.

| Sprint | Entregas | Gate de aceite |
|---|---|---|
| 01.1 | Cargo Workspace, Tauri 2 + React, TypeScript, package manager e lockfiles, CI mínima, docs na raiz | Aplicativo abre nos três SO; fmt/clippy/typecheck/build executados; sem backend externo |
| 01.2 | Design tokens, app shell, sidebar, tabs placeholders, status bar, modo dark/light/system | Layout, teclado, foco e resize aprovados em review visual |
| 01.3 | Spikes: Russh/OpenSSH, xterm IPC burst/resize, portable-pty/ConPTY, SQLx, keyring Linux/macOS/Windows, Iroh LAN/WAN sem relay público | Relatório de compatibilidade e limites; decisões ADR 002/006; escolher versões/MSRV |
| 01.4 | Threat model, ADR cofre/backup, ADR sync/pareamento, migrations, ports e contratos tipados | Revisão de arquitetura; nenhuma persistência sensível antes do desenho do cofre; plano de testes e recuperação |

**Marco:** `v0.1.0-alpha` interno. Sem promessa de cliente funcional nesta fase. Resolver decisão de licença antes de publicar código/release pública.

## 3. Fase 02 — SSH Client

**Resultado:** cliente local funcional para uso diário inicial.

| Sprint | Entregas | Gate de aceite |
|---|---|---|
| 02.1 | Cofre local, key store, senha mestra alternativa, geração/importação de chaves, known_hosts | Backup/restauração em perfil limpo; chave alterada bloqueia antes de autenticação; FR-07/16 parcial |
| 02.2 | CRUD de hosts, grupos, tags, identidades e busca; onboarding local | FR-01/02; restart preserva dados; teste de funcionamento sem rede proprietária |
| 02.3 | Russh, supervisor de sessão, PTY remoto, estados, erros, resize, fluxo IPC xterm | FR-03; OpenSSH real descartável com password/chave; Unicode, ANSI, Ctrl+C; cancelamento e backpressure |
| 02.4 | Abas, split view, PTY local, layout persistido, preferências iniciais | FR-04/05/06; trocar aba não interrompe sessão; split e fechamento independentes; smoke nos três SO |

**Marco:** `v0.2.0-alpha` — Local SSH Client. Testar login, desconexão, mudança de host key, chave protegida e sessões paralelas. Não publicar como seguro/auditado sem revisão.

## 4. Fase 03 — Productivity

**Resultado:** workspace local completo para tarefas comuns.

| Sprint | Entregas | Gate de aceite |
|---|---|---|
| 03.1 | SFTP visual, listagem, upload/download, progresso, cancelamento, confirmação de sobrescrita | FR-08; transferência grande sem memória ilimitada; falha SFTP não encerra shell |
| 03.2 | Snippets, Command Palette, busca e atalhos; workspaces e preferências | FR-09/17/18; snippet não executa sozinho; teclado e foco funcionam |
| 03.3 | Importador OpenSSH, preview, Include limitado, diretivas não suportadas sinalizadas | FR-10; parser e arquivos malformados testados; nenhuma execução de ProxyCommand/Match exec |
| 03.4 | tmux opt-in, reanexação, tratamento de ausência e reconexão convencional | FR-12 parcial; processo continua após desconexão em host com tmux; não confundir nova sessão com attach |

**Marco:** `v0.3.0-alpha` — Productivity. Aplicativo local útil mesmo sem servidor.

## 5. Fase 04 — Server & Persistence

**Resultado:** usuário instala o servidor próprio, sincroniza e mantém sessões gerenciadas opcionalmente.

| Sprint | Entregas | Gate de aceite |
|---|---|---|
| 04.1 | Axum, SQLite, auth/device management, bootstrap, Docker/Compose, TLS, quotas | Instalação limpa documentada; sem senha padrão; tokens revogáveis; serviço não root; backup testado |
| 04.2 | Sync Engine: outbox, E2EE, push/pull, idempotência, versões, tombstones e conflitos | FR-13; dois clientes offline convergem sem perder edições concorrentes; adulteração/replay recusados |
| 04.3 | Pareamento autenticado, dispositivos, revogação/rotação, UI de sync e recuperação | FR-13/16; revogação corta acesso futuro e não promete apagar cópias já baixadas; servidor não decifra payload |
| 04.4 | Relay Gateway opt-in, transporte transparente, allowlist e proteção SSRF | FR-14; SSH host key validada no desktop, destino não autorizado bloqueado; sem proxy aberto |
| 04.5 | Managed Sessions opt-in, autenticação necessária, attach/detach, cursor, TTL, controller, cleanup | FR-12 completo; cliente B reanexa após A sair; revogação e limite testados; queda do servidor documentada |

**Marco:** `v0.4.0-beta` — Self-hosted. Gate especial: revisão independente dos protocolos de segurança e modelo de confiança antes de disponibilizar a beta externamente; se pendente, manter interna.

## 6. Fase 05 — P2P & Monitoring

**Resultado:** todos os requisitos funcionais selecionados implementados.

| Sprint | Entregas | Gate de aceite |
|---|---|---|
| 05.1 | Iroh transport, pareamento entre peers, reutilizar envelopes e merge, descoberta/relay configurável | FR-15; LAN funcional, WAN testada quando alcançável, sem infra pública default; offline local funciona |
| 05.2 | Conflitos UI, sincronização entre transportes, reconciliação, falhas e compactação segura | FR-13/15; alterações concorrentes, deletes, retry, duplicatas e revogação testados |
| 05.3 | Coleta Linux CPU/RAM/disco/uptime/load/RTT, bottom panel e polling limitado | FR-11; dados comparados ao host, indisponibilidade e timeout claros; não interfere com terminal |
| 05.4 | Hardening de buffers, lifecycle, transferências, migrações, backup e acessibilidade | NFR-01/02/06/07/08; matriz de testes negativos e smoke completa; sem regressão crítica |

**Marco:** `v0.5.0-beta` — Feature Complete. Feature complete não significa produção pronta.

## 7. Fase 06 — Public Release

**Resultado:** MVP público open source, instalável, documentado e verificável.

| Sprint | Entregas | Gate de aceite |
|---|---|---|
| 06.1 | Benchmark de startup, RAM, latência terminal e 20 sessões; otimizações baseadas em dados | NFR-03/04 medidos em ambiente documentado; desvios avaliados e aceitos ou corrigidos |
| 06.2 | Auditoria de dependências/licenças, revisão segurança, fuzz/negativos, threat model atualizado | Sem vulnerabilidade crítica/alta sem correção ou decisão formal de risco aceitável (crítica bloqueia release); revisão E2EE e gateway concluída |
| 06.3 | Instaladores macOS/Windows/Linux, assinatura/notarização conforme plataforma, imagem Docker, checksums/SBOM, upgrade/rollback | NFR-05/07; instalação e atualização testadas em máquinas limpas; artefatos assinados/verificáveis |
| 06.4 | README, guias usuário/self-hosting, CONTRIBUTING, SECURITY, licença aprovada, limitações, screenshots reais, release notes | Todos FR/NFR rastreados, documentação reproduzível, licença e direitos de contribuição definidos |

**Marco:** `v1.0.0` — Public MVP. Numeração é proposta; adotar SemVer e definir política de pré-releases antes da publicação.

## 8. Matriz de rastreabilidade

| Requisito | Fase de conclusão |
|---|---|
| FR-01 Hosts / FR-02 grupos e tags | 02 |
| FR-03 SSH / FR-04 abas / FR-05 split / FR-06 terminal local | 02 |
| FR-07 chaves | 02 |
| FR-08 SFTP / FR-09 snippets / FR-10 importação | 03 |
| FR-11 monitoramento | 05 |
| FR-12 sessões persistentes (tmux + servidor) | 04 |
| FR-13 self-hosted / FR-14 gateway | 04 (hardening 05) |
| FR-15 P2P | 05 |
| FR-16 cofre e recovery | 04 (local 02, hardening 05) |
| FR-17 preferências / FR-18 palette | 03 |
| NFR-01/02 segurança e independência | todas; gate 06 |
| NFR-03/04 desempenho / NFR-05 distribuição | 06 |
| NFR-06/07/08 acessibilidade, integridade e limites | todas; gate 06 |

## 9. Organização da execução com coding agents

Quatro responsabilidades, não necessariamente quatro pessoas/agentes permanentes:

| Frente | Ownership |
|---|---|
| Core/SSH | crates core, SSH, sessão, PTY, SFTP e monitoramento |
| Security/Sync/Server | vault, storage, sync, P2P, protocolo e servidor |
| Frontend/Design | React, xterm integration, componentes, acessibilidade e UX |
| Quality/Release | integração, review, threat model, CI, benchmarks, documentação e release |

Planejamento identifica FR e dependências; agente implementador entrega slice vertical; reviewer independente valida riscos; responsável humano aprova decisões de criptografia, licença, release e acesso a produção. Contratos IPC/API e migrations possuem owner único por alteração. Rodar integração após merge. Evitar dezenas de agentes produzindo scaffolding vazio.

### Modelo de tarefa

```text
Title: [FR-xx] short outcome
Phase / sprint:
Goal and out-of-scope:
Dependencies / ADR:
Acceptance criteria:
Affected modules / ownership:
Security and failure cases:
Tests and documentation:
Status: planned | in progress | review | blocked | done
```

### Prioridade de correções
P0: exposição de segredo, bypass de autorização, perda/corrupção de dados — bloquear release. P1: SSH indisponível, falha de recuperação, quebra de sync ou crash comum — corrigir antes de release. P2: degradação funcional com workaround — avaliar release. P3: melhorias visuais e conveniência — backlog. Não classificar bug de segurança apenas por impacto visual.

## 10. Riscos e decisões pendentes

| Risco | Mitigação |
|---|---|
| WebViews e PTY divergentes | spike cedo e CI nativa; fallback renderer |
| Russh incompatível com hosts específicos | matriz OpenSSH e algoritmos modernos; documentar limites |
| Sync/crypto com complexidade excessiva | protocolo versionado, construção revisada, testes adversariais e revisão independente |
| P2P WAN bloqueado por NAT | relay próprio opcional, diagnóstico e fallback manual |
| Gateway acessível a destinos indevidos | allowlist, validação DNS/IP, quotas e testes SSRF |
| Metas de RAM/latência não atingidas | baseline e benchmark por SO, otimização medida |
| Assinatura/notarização indisponível | definir custos, contas e processo cedo; não declarar instalador assinado sem prova |
| Licença incompatível com negócio/dependências | ADR e revisão jurídica antes de release pública |

Decisões propostas a validar: versão de dependências/MSRV, protocolo de pareamento, recuperação e rotação, limites de sessão/buffers, arquitetura de relay, targets de distribuição, assinatura, licença AGPL-3.0 e processo de contribuição, paleta e atalhos finais. Não há orçamento, equipe ou datas de entrega definidos; não inventar cronograma em semanas.

## 11. Pós-MVP (não implementar agora)

| Horizonte | Possibilidades |
|---|---|
| v1.x | compatibilidade SSH adicional, refinamento de SFTP, port forwarding, ProxyJump, melhorias de P2P e acessibilidade |
| v2.x | mobile iOS/Android e CLI reaproveitando core/protocolo |
| Enterprise | equipes, SSO, RBAC, compartilhamento, auditoria e políticas |
| Cloud | hospedagem gerenciada opcional, sem bloquear uso local |
| Plataforma | Docker Manager, observabilidade, automações, IA local/BYOK, SDK de plugins |

Ordem indicativa, sujeita a feedback. O core modular é preparação suficiente; não construir engines futuras antes da demanda.

## 12. Checklist de lançamento

- [ ] Todos FR-01–18 demonstrados e NFR avaliados.
- [ ] Cliente local funciona sem conta, sem servidor e sem telemetria default.
- [ ] Sync, P2P, relay e managed sessions testados e limites comunicados.
- [ ] Cofre, revogação, fingerprint, recuperação e backup revisados/testados.
- [ ] Instalação/upgrade em macOS, Windows e Linux; Docker em VPS limpa.
- [ ] Segurança, licenças, dependências, assinatura e documentação revisadas.
- [ ] Benchmarks publicados com metodologia, não apenas metas.
- [ ] Issues críticas resolvidas e decisão humana de go/no-go registrada.
