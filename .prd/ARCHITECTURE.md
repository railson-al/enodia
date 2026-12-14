# Enodia — Architecture

**Versão:** 0.1 · **Status:** arquitetura proposta · **Data:** 2026-12-14

## 1. Contexto e decisões fundamentais

Cliente desktop Rust + Tauri 2 + React/TypeScript; servidor Rust opcional. Monorepo com Cargo Workspace; monólito modular por processo distribuído, sem microsserviços. SQLite em cada dispositivo; servidor próprio armazena operações criptografadas. O core não depende de Tauri, React ou Axum. Nenhum cadastro central ou telemetria obrigatória. O escopo funcional é definido em [PRD.md](PRD.md).

```mermaid
flowchart TB
    UI[React / TypeScript / xterm.js] <-->|Tauri IPC| DESK[Desktop composition root]
    DESK --> CORE[Enodia Core / use cases / ports]
    CORE --- AD[Adapters: SSH / PTY / SFTP / storage / vault / sync]
    AD --> DB[(Local SQLite)]
    AD --> KEY[OS key store]
    AD <-->|SSH direto| HOST[Hosts remotos]
    AD <-->|HTTPS / WSS| SERVER[Enodia Server opcional]
    AD <-->|QUIC / Iroh| PEER[Outro dispositivo]
    SERVER --> SDB[(Ciphertext SQLite)]
    SERVER <-->|Relay ou SSH gerenciado| HOST
```

## 2. Stack e validação de dependências

| Camada | Escolha proposta |
|---|---|
| Desktop | Tauri 2, React, TypeScript, Vite, Tailwind, shadcn/ui + Radix |
| UI state | Zustand (estado de apresentação), react-resizable-panels, TanStack Virtual, Lucide |
| Terminal | @xterm/xterm + fit; renderer acelerado opcional com fallback |
| Runtime | Rust stable, Tokio, tokio-util CancellationToken, Serde, thiserror, tracing |
| SSH/SFTP | russh, russh-sftp; geração/parsing de chave via bibliotecas compatíveis (ex. ssh-key) |
| PTY | portable-pty; ConPTY no Windows, PTY Unix nos demais |
| Persistência | SQLx + SQLite, migrations, WAL e foreign_keys |
| Segurança | keyring, argon2, chacha20poly1305, zeroize, getrandom/rand compatíveis |
| P2P | Iroh/QUIC, descoberta e relay configurados explicitamente |
| Server | Axum, Tokio, SQLite, TLS via proxy ou configuração suportada, WebSocket |
| Qualidade | rustfmt, Clippy, nextest, cargo-audit, cargo-deny, Vitest, Playwright |

Pin de versões e MSRV definidos no spike inicial. Verificar APIs, licenças, manutenção, suporte por plataforma e interoperabilidade antes de adicionar crates. Não presumir que bibliotecas foram integradas ou testadas. Não introduzir Redis/Postgres/filas externas no MVP.

Referências técnicas oficiais para a validação: [Tauri](https://v2.tauri.app/), [Tauri IPC](https://v2.tauri.app/develop/calling-rust/), [Russh](https://github.com/Eugeny/russh), [xterm.js](https://xtermjs.org/), [portable-pty](https://docs.rs/portable-pty/), [Iroh](https://docs.rs/iroh/), [Axum](https://docs.rs/axum/), [SQLx](https://docs.rs/sqlx/), [tmux](https://github.com/tmux/tmux/wiki), [Argon2 RFC](https://www.rfc-editor.org/rfc/rfc9106). Essas referências são pontos de partida, não atestados de compatibilidade de versões.

## 3. Monorepo e responsabilidades

```text
enodia/
├── apps/
│   ├── desktop/
│   │   ├── src/
│   │   │   ├── app/             # bootstrap, shell, providers
│   │   │   ├── features/        # hosts, terminal, sftp, identities, snippets, sync, settings
│   │   │   ├── components/      # UI compartilhada
│   │   │   ├── layouts/
│   │   │   ├── services/        # adaptador IPC tipado
│   │   │   ├── stores/
│   │   │   ├── styles/
│   │   │   └── types/           # contratos gerados/validados
│   │   ├── src-tauri/           # composition root e commands
│   │   └── package.json
│   └── server/                 # Axum, autenticação, sync, gateway e deployment
│       ├── src/
│       ├── Cargo.toml
│       ├── Dockerfile
│       └── compose.yaml
├── crates/
│   ├── enodia-core/             # domínio, use cases, ports
│   ├── enodia-ssh/              # transporte SSH e verificação
│   ├── enodia-terminal/         # PTY local, fluxos
│   ├── enodia-session/          # lifecycle, session supervisor
│   ├── enodia-sftp/             # adaptador e jobs de arquivos
│   ├── enodia-vault/            # criptografia, key store, recuperação
│   ├── enodia-storage/          # SQLite, migrations, repositories
│   ├── enodia-sync/             # change log, conflitos e replicação
│   ├── enodia-p2p/              # transporte Iroh
│   ├── enodia-monitor/          # coleta remota
│   └── enodia-protocol/         # DTOs, envelopes e versões
├── docs/                       # arquitetura, segurança, ADRs, self-hosting
├── tests/                      # fixtures e integração entre processos
├── scripts/
├── .github/workflows/
├── Cargo.toml
├── Cargo.lock
├── AGENTS.md
├── CONTRIBUTING.md
├── SECURITY.md
├── README.md
└── LICENSE                     # após decisão formal
```

Criar crates sob demanda, não esqueletos vazios. Features de hosts, grupos, snippets e workspaces permanecem no core enquanto não exigirem separação. O layout de documentação pode evoluir; manter AGENTS.md na raiz.

### Direção de dependências

- `enodia-core` contém entidades, invariantes, casos de uso e traits; não importa infraestrutura.
- `enodia-protocol` possui DTOs serializáveis/versionados, sem dependência dos apps; mapeamento de domínio ocorre nas bordas.
- Adapters dependem dos ports do core e, quando necessário, dos contratos; nenhum adapter importa um app.
- Session supervisor recebe transportes por traits; SSH, local PTY e gateway implementam o mesmo contrato de I/O/cancelamento sem dependência circular.
- Desktop/server são composition roots, responsáveis por instanciar implementações, autorização e configuração. Frontend comunica-se apenas via API IPC; não lê SQLite diretamente.
- `enodia-monitor` e `enodia-sftp` usam canais próprios sobre transporte autorizado; não digitam comandos no terminal interativo.

```text
enodia-core/src/
  domain/{hosts,identities,sessions,groups,snippets,workspaces}/
  application/{hosts,sessions,workspaces,sync}/
  ports/{storage,transport,vault,sync}.rs
  error.rs
  lib.rs
```

## 4. Contratos e lifecycle do terminal

### IPC (proposta inicial)

| Command | Entrada / retorno resumidos |
|---|---|
| `host_list`, `host_save`, `host_delete` | DTO validado / entidade sem segredo |
| `vault_unlock`, `vault_lock` | mecanismo de desbloqueio / status |
| `session_open` | host_id, mode, cols, rows / session_id + estado |
| `session_subscribe` | session_id, cursor, channel / stream de frames |
| `session_write` | session_id, bytes / confirmação ou backpressure |
| `session_resize` | session_id, cols, rows / confirmação |
| `session_close`, `session_detach`, `session_attach` | session_id / resultado |
| `sftp_list`, `sftp_transfer`, `sftp_cancel` | IDs, caminhos e opções / dados ou job_id |
| `sync_status`, `sync_pair`, `sync_revoke` | dados de operação / estado |

Nomes ilustram contratos, não API existente. Usar DTOs tipados e erros estáveis (code, message segura, retryable, correlation_id); evitar stack traces e secrets no IPC. Senha/passphrase só transita na operação de desbloqueio/autenticação, nunca no Zustand/localStorage; limpar campos após uso. Autorizar comandos por janela/capability e sessão. Utilizar canais para fluxo de saída; testar payload binário suportado na versão Tauri escolhida e batching eficiente se necessário.

```mermaid
sequenceDiagram
    participant X as xterm.js
    participant B as Tauri bridge
    participant S as Session supervisor
    participant H as SSH host / PTY
    X->>B: open(host_id, cols, rows)
    B->>S: authorize + open
    S->>H: connect + verify + authenticate + PTY
    S-->>X: session state via bridge
    X->>B: input / resize
    B->>S: bounded queue
    S->>H: bytes / window change
    H-->>S: output bytes
    S-->>X: ordered frames via IPC channel
```

- Um supervisor por sessão (task owner), filas limitadas e cancelamento explícito. Proibir lock global mantido durante I/O assíncrono; PTY bloqueante em workers dedicados.
- Estados: Created → Connecting → VerifyingHost → Authenticating → Connected; Connected → Detached (quando gerenciado) / Reconnecting / Disconnected / Closing → Closed. Falha pode ocorrer em qualquer etapa; mostrar causa segura.
- Keepalive, timeout, retry com backoff e jitter, cancelamento pelo usuário. Nunca reenviar comandos automaticamente após reconexão. SSH convencional reconectado é uma nova sessão, salvo reanexação tmux/gerenciada.
- Frames numerados e buffer circular limitado (proposta: 2 MiB por sessão, configurável sob teto global). Backpressure em entrada/saída; quando replay insuficiente sinalizar gap e solicitar redraw, sem prometer reconstrução perfeita do estado VT. Não acumular bytes em React nem persistir histórico por padrão.
- Reanexar sessão gerenciada: cliente recebe snapshot/replay disponível com cursor; servidor estabelece regra de controlador único por padrão e observadores autorizados; mudança de foco/size não redimensiona sessão de outro controlador sem acordo.
- tmux: integração opt-in, verificar disponibilidade; IDs gerados pelo app e argumentos tratados sem interpolação insegura. Não instalar automaticamente. Processo continua no host enquanto tmux estiver vivo.

## 5. SSH, SFTP e monitoramento

SSH usa host/port/user, identity reference e política de known_hosts. Validar fingerprint antes de enviar credenciais. Primeira conexão exige aprovação (TOFU informado); mudança posterior bloqueia. Importar known_hosts apenas com parsing validado; padrões de OpenSSH não suportados devem ser explícitos. Não habilitar algoritmos obsoletos por padrão. Testar password, Ed25519, chaves protegidas, RSA moderno e erros reais de autenticação.

SFTP: canais separados, streaming com buffers limitados, progresso por job, cancelamento e limpeza de arquivos temporários. Validar permissões e caminhos locais escolhidos pelo usuário; prevenir traversal e tratamento inadvertido de symlinks, não assumir que caminho remoto é confiável. Upload/download atômico quando suportado, com aviso de fallback. Monitor: coletores Linux fixos, sem concatenação de dados do usuário em shell; CPU por deltas, RAM via MemAvailable quando disponível, disco por filesystem, RTT rotulado como RTT SSH. Polling apenas enquanto visível/opt-in, intervalo inicial 5 s e orçamento por host; indisponível não significa zero.

## 6. Persistência local

SQLite com foreign_keys, transações, WAL, busy timeout e migrations monotônicas. Arquivos no app data directory com permissões restritas. Não compartilhar arquivo SQLite por rede; sincronizar operações. Metadados sensíveis (hosts, nomes, notas, snippets, fingerprints) devem ser criptografados no payload local, não só senhas. Manter apenas índices técnicos mínimos em claro (IDs, versões, relacionamentos necessários); documentar vazamento de estrutura/contagens. Busca local após desbloqueio em memória ou índice criptografado; nunca criar FTS em claro para conteúdo sensível.

| Tabela | Campos lógicos principais (não DDL definitivo) |
|---|---|
| hosts | id, group_id, identity_id, encrypted_payload, revision |
| groups / tags / host_tags | ids, relações, encrypted_payload, revision |
| identities / vault_entries | id, tipo, ciphertext, nonce, key_version, revision |
| known_hosts | id, host_id, ciphertext, revision |
| snippets | id, ciphertext, revision |
| workspaces / workspace_layouts | id, ciphertext, revision |
| session_metadata | id, host_id, mode, status, timestamp; sem output |
| devices | id, public_key, status, key_epoch |
| sync_changes | op_id, device_id, sequence, envelope, acknowledged |
| sync_state | peer/server cursor, schema_version, epoch |
| settings | chave, valor (criptografado quando sensível) |

UUIDs para entidades/ops; versionamento de schema e payload; outbox na mesma transação da alteração. Sessões ativas e filas são memória, metadados são persistentes. Backup consistente via SQLite backup API ou equivalente, não cópia isolada do arquivo com WAL ativo. Testar migrations sobre fixture anterior e restauração em perfil limpo.

## 7. Modelo de segurança e cofre

### Fronteiras de confiança

| Ameaça | Controle / limite |
|---|---|
| Disco/backup roubado | Criptografia de payloads, cofre, passphrase, permissões |
| Host SSH falso | Fingerprint verificada antes da autenticação; mudança bloqueada |
| Servidor sync comprometido | E2EE; assinaturas e proteção contra replay; pode negar serviço, observar metadados e tentar rollback |
| Relay comprometido | SSH fim a fim cliente-host; metadados de conexão ainda visíveis |
| Servidor gerenciado comprometido | Acesso potencial a terminal e credenciais da sessão; modo explicitamente confiável |
| Frontend/terminal malicioso | CSP, sem conteúdo remoto, capabilities mínimas, sanitização de links/OSC e confirmação de clipboard |
| Dispositivo desbloqueado comprometido | Cofre não protege plenamente contra malware ativo; documentar limite |

### Hierarquia proposta de chaves

- Vault Master Key aleatória de 256 bits, criada com CSPRNG; proteção por OS key store ou KEK derivada com Argon2id, salt aleatório e parâmetros calibrados, versionados (referência RFC 9106; medir em máquinas reais).
- XChaCha20-Poly1305 para payloads, nonces aleatórios exclusivos por chave e AAD vinculando ID/tipo/versão/contexto. Não implementar primitivas próprias; avaliar envelope encryption e separação de chaves por finalidade.
- Chave de sincronização separada do desbloqueio local; identidade de dispositivo para assinatura e pareamento. Compartilhar material de sync somente em canal autenticado com aprovação explícita. O servidor Sync Only não possui chave de conteúdo.
- Reautenticação para exportação sensível; zeroize onde possível (não é garantia de eliminação de todas as cópias). Cofre bloqueado impede novas autenticações e operações sensíveis; sessões existentes podem continuar por padrão com aviso; opção para encerrá-las.
- Sem fallback para segredos em texto puro se key store indisponível; exigir senha mestra ou modo efêmero. Backup criptografado com material de recuperação independente do keychain; perda de ambos pode ser irrecuperável.
- Revogação remove acessos futuros e exige rotação do epoch/chave de sync para dados futuros; não apaga cópias antigas já baixadas. Procedimento de re-envelopamento e recuperação deve ser testado.
- Logs estruturados allowlist, sem comandos, output, senhas, chaves ou URLs com tokens. Segredos nunca em build, env frontend ou fixtures reais. TLS obrigatório fora de loopback de desenvolvimento.

Crypto, pareamento e recuperação exigem ADR específico e revisão independente antes da publicação. Não inventar protocolo criptográfico: usar construções e bibliotecas revisadas, incluindo mecanismo autenticado de troca de chaves (a selecionar no spike).

## 8. Sincronização e P2P

```mermaid
flowchart LR
    L[(SQLite)] <--> E[Sync engine / merge / outbox]
    E <--> C[Authenticated encrypted envelopes]
    C <--> S[HTTPS / WSS]
    C <--> P[Iroh / QUIC]
    S <--> V[(User server)]
    P <--> D[Authorized peer]
```

Protocolo lógico v1: `op_id`, `entity_id`, `entity_type`, `device_id`, `sequence`, `logical_version` (causal context), `key_epoch`, `schema_version`, `nonce`, `ciphertext`, `signature`. Campos de negócio criptografados; assinar envelope canônico e contexto. Definir codificação canônica e limites em ADR; o server só valida autenticação, assinatura e estrutura/quotas, nunca resolve conflito de conteúdo.

- Commit local + outbox atômicos, envio idempotente, dedup por op_id, cursor de pull, ACK após persistência, retry com backoff. Mudanças offline disponíveis sem rede.
- Ordenação determinística com relógio lógico/contexto causal (não relógio de parede). Alterações em entidades independentes convergem; concorrência no mesmo registro mantém ambas versões e UI de resolução; alterações de segurança nunca são sobrescritas silenciosamente. Tombstones e política de retenção impedem ressurreição; compactação só após ACK de dispositivos ativos ou procedimento de novo snapshot.
- Pareamento por código/QR de curta validade e confirmação de fingerprint; token de convite de uso único, limite de tentativas, verificação mútua. Revogação e epoch são eventos autenticados. Guardar checkpoints locais para detectar regressão conhecida; servidor malicioso pode omitir alterações, e um dispositivo novo sem checkpoint não tem garantia absoluta de detectar rollback.
- P2P reutiliza engine e envelopes. Configurar Iroh sem descoberta/relay públicos por padrão; LAN/discovery local explícita ou endereço/convite; relay próprio opcional. Sem conectividade direta/relay não há garantia de sync WAN; status deve informar isso. Dispositivos offline dependem de outro peer posteriormente ou servidor persistente.

## 9. Enodia Server

Um processo Axum/Tokio com módulos auth, devices, sync, relay, managed sessions e storage. SQLite com volume persistente, quotas, rate limits, limites de conexões e TTLs. Admin inicial por bootstrap token de uso único, sem senha padrão; autenticação por dispositivo, tokens escopados/expiráveis e revogáveis. Pareamento requer ação autorizada.

| Modo | Responsabilidade | Confiança |
|---|---|---|
| Sync Only (default) | Armazenar envelopes, devolver alterações e notificar | Não decifra conteúdo |
| Relay Gateway (opt-in) | Encaminhar fluxo TCP/SSH via túnel autenticado para destinos autorizados | SSH termina no desktop e host |
| Managed Sessions (opt-in) | Servidor inicia SSH e mantém PTY/canal ativo | Pode ver terminal e material de autenticação |

Gateway não é proxy público: validar destinos, portas, DNS e IP após resolução; allowlist de hosts explicitamente autorizada, bloquear acesso à metadata cloud/loopback/serviços administrativos por padrão, redes privadas somente com configuração deliberada e testes SSRF. Limitar conexões, bytes, idle e autenticar antes de criar upstream. Managed session recebe credencial estritamente necessária, preferir efêmera e não persistir por padrão; validar host no servidor e confirmar fingerprint pelo cliente; desligar sessão libera credencial. TTL inicial proposto: 24 h desconectado, configurável e com teto; shutdown e perda upstream encerram sessão salvo reanexação tmux. Não garantir replay integral nem sobrevivência a reboot.

### API lógica v1

| Endpoint | Finalidade |
|---|---|
| GET /healthz, /readyz | Saúde sem dados sensíveis |
| POST /v1/pairing/invites, /v1/pairing/claim | Convite e pareamento |
| GET /v1/devices, POST /v1/devices/{id}/revoke | Dispositivos e revogação |
| POST /v1/sync/push, GET /v1/sync/pull?cursor=... | Replicação idempotente |
| GET /v1/sync/events (WSS) | Notificação de mudanças |
| POST /v1/relay, WSS /v1/relay/{id} | Túnel autenticado e autorizado |
| POST /v1/sessions, WSS /v1/sessions/{id} | Sessões gerenciadas, attach/stream |
| DELETE /v1/sessions/{id} | Encerramento autorizado |

Contratos indicativos; versionar e documentar autenticação, autorização, tamanho, errors, timeouts e cursor antes de implementação. WebSocket não leva token em query string. TLS via reverse proxy confiável, validar Origin quando aplicável e autorização por recurso em cada operação. Não confiar em headers de proxy fora de origem configurada.

### Deployment

Imagem OCI multi-stage, usuário não root, root filesystem read-only quando possível, volume `/data`, configuração por env/arquivo sem segredos embutidos, healthcheck, porta local atrás de TLS, sem Docker socket. Compose documentado, backup e restore, migração antes de upgrade e rollback compatível. Sem infraestrutura de controle Enodia. Distribuir binário Linux opcional após validação.

## 10. Testes, desempenho e distribuição

Unit: domínio, state machines, merge, parsing, erros. Integração: OpenSSH descartável em Docker, SFTP, SQLite, dois dispositivos, server relay, tmux, revogação, backup. Propriedades: convergência/idempotência, parser, envelopes inválidos; fuzz de fronteiras quando viável. Frontend: Vitest e Playwright para UI mockada; smoke nativo Tauri por SO, sem supor que browser tests validam IPC real. Testar resize/Unicode/ANSI, burst de output, cancelamento e memória, Windows ConPTY/macOS/Linux PTY.

Metas de PRD: <2s startup, <150MB RAM ociosa (árvore de processos), p95 <16ms overhead terminal no laboratório, >=20 sessões. Registrar hardware, SO, build release, método, p50/p95 e limites; não publicar como medidos sem evidência. CI GitHub Actions: fmt, clippy, tests, TS lint/typecheck, audit/deny, build e smoke matrix. Releases com SBOM, checksum, assinatura e notarização quando aplicável; credenciais de assinatura em secrets CI; atualizações opcionais e verificadas criptograficamente.

## 11. ADRs e decisões em aberto

| ADR | Tema | Estado |
|---|---|---|
| 001 | Rust/Tauri/React + monorepo modular | Direção definida |
| 002 | Russh / PTY / IPC e compatibilidade | Spike necessário |
| 003 | Cofre, key hierarchy, recovery, ameaça local | Proposta; revisão obrigatória |
| 004 | E2EE, pareamento, causalidade, revogação | Proposta; revisão obrigatória |
| 005 | Relay e managed sessions / fronteira de confiança | Direção definida; detalhar |
| 006 | Iroh sem infraestrutura pública default | Proposta; teste WAN/LAN |
| 007 | AGPL-3.0 e direitos de contribuição | A decidir antes de publicar |
| 008 | Targets, assinatura, atualização e release | A validar |

Open source Community + Enterprise/Cloud futuros são direções de produto, não garantia jurídica. Revisar licenças de dependências e direitos de contribuição antes de dual licensing. Evitar arquitetura de plugins, microserviços e abstrações empresariais prematuras.
