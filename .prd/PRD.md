# Enodia — Product Requirements Document

> A modern, open-source SSH client built with Rust.

**Versão:** 0.1 · **Status:** proposta para implementação · **Data:** 2026-12-14

## 1. Visão

Enodia é um cliente SSH desktop open source, inspirado na produtividade do Termius e na experiência visual do Zed. Permite organizar infraestrutura, acessar terminais, manipular arquivos e acompanhar servidores sem depender de conta ou nuvem proprietária. O usuário mantém o controle de seus dados e pode conectar dispositivos através de uma instância própria ou P2P.

### Objetivos
- Proporcionar uma experiência de terminal rápida, estável e agradável.
- Centralizar hosts, identidades, snippets, arquivos e sessões em um workspace.
- Funcionar localmente, inclusive sem internet para operações locais.
- Permitir sincronização criptografada e acesso opcional por servidor próprio.
- Estabelecer uma base reutilizável para mobile, CLI e recursos empresariais.

### Público e plataformas
Desenvolvedores, administradores de sistemas, profissionais DevOps e usuários com múltiplos servidores. O MVP é individual, para macOS, Windows e Linux. Equipes e mobile ficam para depois do MVP; o servidor e protocolo já devem permitir futuros clientes.

### Fora do escopo
Aplicativo web/mobile, gestão de equipes, SSO, RBAC empresarial, IA, plugins, gestão Docker, automações, alertas contínuos, port forwarding configurável pelo usuário, suporte completo a ProxyJump/ProxyCommand e hospedagem gerenciada. Nenhum recurso futuro deve bloquear as entregas atuais.

## 2. Modos de uso

| Modo | Comportamento | Dependência |
|---|---|---|
| Local (padrão) | Hosts e cofre locais; SSH direto | Nenhuma conta/servidor |
| Self-hosted | Réplicas locais + sincronização através de VPS própria | Enodia Server opcional |
| P2P | Pareamento entre dispositivos e troca criptografada de alterações | Dispositivos acessíveis simultaneamente ou relay escolhido |

Os modos de sincronização e de conexão SSH são independentes. Um usuário pode sincronizar via servidor e conectar diretamente ao host. No servidor próprio, os recursos gateway e sessões gerenciadas são opt-in separados. O modo relay encaminha bytes SSH sem terminar o protocolo; o modo gerenciado termina o SSH no servidor e requer confiança explícita.

## 3. Jornada principal

1. Instalar e abrir o aplicativo sem cadastro.
2. Desbloquear/configurar o cofre local (chave do sistema ou senha mestra).
3. Criar um host ou importar configuração OpenSSH, revisando os itens encontrados.
4. Selecionar identidade de autenticação e validar a fingerprint do host.
5. Abrir sessão, organizar abas e painéis, usar SFTP/snippets/monitoramento.
6. Opcionalmente ativar persistência via tmux ou servidor próprio.
7. Opcionalmente conectar outro dispositivo por self-hosted ou P2P.

## 4. Requisitos funcionais do MVP

Todos os requisitos abaixo são obrigatórios para o MVP público. As fases em ROADMAP.md permitem entregar subconjuntos antes dele.

| ID | Funcionalidade | Comportamento e critérios de aceite |
|---|---|---|
| FR-01 | Hosts | CRUD de nome, endereço, porta, usuário, identidade, notas e grupo; busca por nome/endereço/tag; duplicar; validação de porta e endereço; excluir com confirmação; segredos nunca no cadastro em texto puro. |
| FR-02 | Grupos e tags | Grupos hierárquicos sem ciclos; tags múltiplas; mover host e filtrar; excluir grupo sem apagar hosts por padrão; persistir ordenação. |
| FR-03 | SSH | Autenticação por senha e chave privada (incluindo chave protegida por passphrase); shell interativo com PTY, resize, Ctrl+C, Unicode, cores ANSI; estados conectando/autenticando/conectado/reconectando/desconectado; erros claros; validação de identidade antes da autenticação. |
| FR-04 | Abas | Múltiplas sessões independentes, renomear/reordenar/fechar; abrir mesmo host em abas distintas; confirmar fechamento de sessão ativa; trocar aba sem interromper conexão. |
| FR-05 | Split View | Divisão horizontal/vertical, redimensionamento, foco por teclado, fechar painel sem encerrar outros; restaurar layout sem fingir que antigas conexões estão ativas. |
| FR-06 | Terminal local | Shell padrão ou selecionado pelo usuário; PTY nativo/ConPTY; entrada/saída e resize; ambiente local separado do remoto; sessão encerrada com cleanup. |
| FR-07 | Chaves e identidades | Gerar Ed25519, importar chave compatível, associar identidade a vários hosts, copiar chave pública, exportar privado somente após confirmação e desbloqueio; passphrases e senhas protegidas pelo cofre. |
| FR-08 | SFTP | Navegar pastas, visualizar nome/tamanho/data/permissões, criar pasta, renomear, excluir com confirmação, upload/download com progresso, cancelamento e erros por arquivo; sobrescrita nunca silenciosa; falha de SFTP não encerra shell. |
| FR-09 | Snippets | CRUD, título, descrição, tags, busca e inserção no terminal focado; executar apenas após ação explícita; multiline e comandos potencialmente perigosos exigem revisão; nada roda automaticamente ao conectar. |
| FR-10 | Importação OpenSSH | Selecionar ~/.ssh/config ou arquivo manual; prévia de hosts, usuário, porta e IdentityFile; tratar Include com limites e autorização; ignorar ou sinalizar diretivas não suportadas; nunca executar ProxyCommand ou Match exec durante importação. |
| FR-11 | Monitoramento | Linux remoto: CPU, RAM, disco, uptime, load e RTT SSH quando disponível; coleta sob demanda em canal separado; apresentar indisponível/desatualizado corretamente; nenhum agente obrigatório. |
| FR-12 | Persistência | SSH direto convencional não sobrevive ao encerramento do processo; tmux opcional permite reanexar sessão no host; sessões gerenciadas permanecem ativas no Enodia Server após desconexão do cliente, dentro de TTL/limites; reanexar e encerrar explicitamente. |
| FR-13 | Self-hosted sync | Configurar URL HTTPS própria, parear/revogar dispositivos, enviar/receber alterações criptografadas, mostrar status e erros; operar offline; sincronizar após reconexão sem duplicação; servidor não decifra cofre no modo Sync Only. |
| FR-14 | Gateway opcional | Usuário habilita gateway e escolhe hosts autorizados; relay transporta SSH sem terminar criptografia; validação de fingerprint continua no desktop; conexões diretas continuam disponíveis. |
| FR-15 | P2P sync | Pareamento autenticado, troca de registros criptografados usando a mesma engine do self-hosted; teste LAN e WAN quando alcançável; relay próprio opcional; sem infraestrutura de descoberta/relay de terceiros por padrão; indisponibilidade não bloqueia uso local. |
| FR-16 | Cofre e recuperação | Criptografia autenticada, desbloqueio, bloqueio manual/automático, integração com cofre do SO quando disponível, senha mestra alternativa, backup/export criptografado e teste de restauração; aviso de perda irrecuperável sem material de recuperação. |
| FR-17 | Preferências | Tema dark/light/system, fonte e tamanho do terminal, shell, atalhos, política de reconexão, sincronização, timeout do cofre, ajustes de monitoramento; persistir localmente. |
| FR-18 | Command Palette | Cmd/Ctrl+K abre busca por hosts e ações; suporte a teclado e foco restaurado; não interceptar atalhos do terminal indevidamente. |

### Detalhes de aceite transversais
- Primeiro contato com host desconhecido exibe algoritmo e fingerprint SHA-256, com opção de verificar fora do Enodia antes de aceitar. Mudança inesperada bloqueia conexão até revisão explícita.
- Em modo local, nenhuma requisição a serviços Enodia ou de terceiros é necessária para iniciar, cadastrar ou acessar hosts; atualização é uma ação explícita ou configuração opt-in.
- Backup restaurado em perfil limpo reproduz hosts e credenciais protegidas; não restaura conexões de rede antigas como ativas.
- Sincronização: duas máquinas editando offline convergem para alterações não conflitantes; conflitos no mesmo registro são preservados e exibidos; conflitos de credenciais e fingerprints exigem revisão.
- Sessões gerenciadas: cliente A desconecta e cliente B autorizado reanexa; revogação remove autorização futura e encerra canais de acesso revogados; queda do servidor não é apresentada como sessão recuperável sem tmux.
- Recursos bloqueados exibem motivo e caminho para resolução, sem vazar informações sensíveis.

## 5. Telas e navegação

| Tela | Conteúdo |
|---|---|
| Onboarding | Escolher modo local, desbloqueio/cofre e importação opcional |
| Hosts | Hosts por grupo, busca ou conexão direta por endereço, formulário e ações rápidas |
| Terminal | Árvore de hosts, abas, terminais divididos e painel inferior |
| Files | SFTP e transferências |
| Monitor | Métricas do host conectado |
| Keys | Chaves públicas, identidades, importação/geração e associações |
| Snippets | Biblioteca, filtros e envio para terminal focado |
| Sync | Modos, URL do servidor, pareamento, revogação, conflitos |
| Settings | Aparência, terminal, segurança, rede, backups e informações do app |

Estados obrigatórios: vazio, carregando, erro, desconectado, offline, bloqueado, sucesso e conflito (quando aplicável). Consulte DESIGN_SYSTEM.md.

## 6. Requisitos não funcionais

| ID | Meta / critério |
|---|---|
| NFR-01 | Sem credenciais persistidas em texto puro, sem segredos nos logs ou no estado global React. |
| NFR-02 | Sem dependência obrigatória de serviços externos proprietários; nenhuma telemetria por padrão. |
| NFR-03 | Meta inicial: abertura < 2 s até interface utilizável; RAM ociosa < 250 MB no Linux (WebKitGTK; macOS e Windows a definir após medição) considerando processos filhos; medir por SO/hardware de referência. |
| NFR-04 | Meta inicial: latência adicional de entrada/saída p95 < 16 ms em benchmark local controlado, excluindo latência de rede; 20 sessões simultâneas com buffers limitados e sem travar interface. |
| NFR-05 | Builds, smoke tests e instaladores para macOS, Windows e Linux em arquiteturas publicadas; assinaturas e instruções de verificação. |
| NFR-06 | Acessibilidade: navegação por teclado, foco visível, contraste WCAG 2.2 AA como alvo e rótulos de leitores de tela fora do emulador; validar limitações do terminal. |
| NFR-07 | Migrações versionadas, backup antes de operações destrutivas, recuperação de falhas e compatibilidade de protocolo explícita. |
| NFR-08 | Canais e filas limitados; cancelar transferências, tarefas e conexões; evitar consumo ilimitado de CPU/memória/disco. |

Metas de performance são objetivos, não resultados medidos. Falhas de segurança críticas impedem a release.

## 7. Distribuição e modelo de negócio

- Community: cliente e servidor self-hosted com todos os requisitos do MVP; repositório público e documentação.
- Enterprise (futuro): equipes, SSO, auditoria e controles organizacionais.
- Cloud (futuro): hospedagem gerenciada opcional, nunca requisito do cliente local.
- Licença proposta: AGPL-3.0, sujeita a decisão formal e análise de compatibilidade e direitos de contribuição antes da publicação. Nenhuma edição comercial será presumida como implementada.

## 8. Métricas de produto e lançamento

Sem telemetria por padrão: medir desempenho em CI/laboratório, validar tarefas com usuários voluntários e usar feedback opt-in. Acompanhar sucesso de primeira conexão, reanexação, sincronização, transferências, crash-free em testes e tempos de resposta. Publicar matriz de compatibilidade SSH/SFTP e plataformas efetivamente testadas.

## 9. Dependências e riscos

- WebViews diferentes por plataforma podem afetar renderização e atalhos.
- SSH moderno não garante compatibilidade com todo servidor legado; algoritmos inseguros não serão habilitados automaticamente.
- P2P WAN não é garantido sem infraestrutura de relay; apresentar diagnóstico e fallback explícito.
- Sessões gerenciadas aumentam a superfície de confiança do servidor.

## 10. Aprovação do MVP

Todos os FR-01 a FR-18 demonstrados em ambiente de teste; NFR avaliados e resultados registrados; segurança revisada; instalação local e self-hosted reproduzíveis; backup/restauração e migrações testados; documentação e limitações públicas. Decisões de detalhamento (licença, plataformas de assinatura, protocolos e limites) são propostas a validar, não compromissos já aprovados.

Documentos relacionados: [Arquitetura](ARCHITECTURE.md), [Design](DESIGN_SYSTEM.md), [Agentes](AGENTS.md), [Roadmap](ROADMAP.md).
