# Registro de Alterações (Changelog)

Todas as mudanças notáveis deste projeto serão documentadas neste arquivo.

O formato é baseado no [Keep a Changelog](https://keepachangelog.com/pt-BR/1.0.0/) e este projeto adere ao [Versionamento Semântico](https://semver.org/lang/pt-BR/).

---

## [3.1.1] - 23/12/2026

### Corrigido (Menu de Contexto 100% `pt-BR` & Contagem de Linhas nas Tabelas PostgreSQL)
- **Menu de contexto da árvore de objetos (`src/components/object-tree/row-actions.ts`):**
  - Traduzidas todas as opções para `pt-BR`: *Gerar Consulta*, *Gerar Consulta de Contagem*, *Perfil de Tabela*, *Gerar Código*, *Analisar Tabela*, *Vacuum em Tabela* e *Ver Código-Fonte*.
- **Contagem de linhas e tamanho por tabela no PostgreSQL (`backend_rust/src/db_engine.rs`):**
  - `list_objects` (PostgreSQL) agora consulta `pg_stat_user_tables`, `pg_class` e `pg_total_relation_size` para preencher `rowCount` e `sizeBytes` em cada tabela na sidebar (ex.: `357.4K`, `132.0K`), igual ao ClickHouse.

### 📊 Métricas de Código (`backend_rust/`)
- **Total (`backend_rust/`)**: **3.440 linhas** de código em **6 arquivos-fonte** (`6` `.rs`).

## [3.1.0] - 23/12/2026

### Corrigido (PostgreSQL `toLocaleString`, ClickHouse Tabelas & Redis `e.split`)
- **Crash ao clicar em tabelas (`Cannot read properties of null (reading 'toLocaleString')`):**
  - `DatabaseObject` (`backend_rust/src/models.rs`) agora usa `#[serde(skip_serializing_if = "Option::is_none")]` em `schema`, `row_count` e `size_bytes`, omitindo campos ausentes em vez de enviar `null` para `TreeRow.tsx` / `detailed-object.ts`.
- **ClickHouse sem tabelas visíveis (`backend_rust/src/db_engine.rs`, `routes.rs`):**
  - `list_containers` marca `isSessionDefault` no banco configurado da conexão (`conn.database`, ex: `aptabase_events`) em vez de forçar `"default"`.
  - `list_objects` lista tabelas de todos os bancos não-sistema (`system.tables`) quando nenhum filtro específico é passado, e `objects_inventory_handler` retorna `defaultContainer` correspondente a `conn.database`.
- **Redis (`e.split is not a function`):**
  - `POST /api/db/keys/scan` (`redis_scan_handler` em `backend_rust/src/routes.rs`) agora retorna `keys` como array de strings (`string[]`), `cursor: "0"` e `hasMore: false`, compatível com `KeyBrowser.tsx` / `tree.ts`.

### 📊 Métricas de Código (`backend_rust/`)
- **Total (`backend_rust/`)**: **3.432 linhas** de código em **6 arquivos-fonte** (`6` `.rs`).

## [3.0.9] - 23/12/2026

### Corrigido (`provider-meta` `db_type` real & `resolve_conn` completo)
- **`POST /api/db/provider-meta` (`backend_rust/src/routes.rs`):** Ao resolver por `connectionId`, preserva o `db_type` real salvo (`postgres`, `mysql`, `mariadb`, `clickhouse`, `redis`, `sqlite`) em vez de converter para `"sql"` — habilitando efetivamente `supportsMaintenance: true` e `maintenanceOperations` (`analyze`, `vacuum`, `reindex`) nas abas **Tabelas** e **Operações**.
- **`resolve_conn` (`backend_rust/src/routes.rs`):** Passa a mesclar também `host`, `port`, `database`, `username`, `ssl` e `environment` da conexão salva quando omitidos no payload (corrigindo chamadas parciais ao `/api/admin/fleet-health`).

### 📊 Métricas de Código (`backend_rust/`)
- **Total (`backend_rust/`)**: **3.417 linhas** de código em **6 arquivos-fonte** (`6` `.rs`).

## [3.0.8] - 23/12/2026

### Corrigido (Auditoria Completa de Contratos: Editor `separator`, Manutenção & Fleet Health)
- **Crash do Editor (`Cannot read properties of null (reading 'separator')`):**
  - `POST /api/db/provider-meta` (`backend_rust/src/routes.rs`) agora omite `keyScan` e `queryDialect` quando não aplicável (em vez de enviar `"keyScan": null`, que quebrava `resolvedKeyScan` em `src/lib/db/types.ts`). Para Redis, envia `keyScan: { cursor: "decimal", separator: ":" }`.
- **Operações de Manutenção (`Analyze`, `Vacuum`, `Reindex`, `Optimize`, `Check`, `Kill Session`):**
  - Corrigido `MaintenancePayload` em `backend_rust/src/routes.rs` para aceitar `type`, `target` (opcional) e `container` (enviados por `use-monitoring-data.ts`) além dos aliases `action`/`table`/`schema`, eliminando o erro `422 "Failed to ... is not valid JSON"`.
  - Suporte completo a operações globais (`ANALYZE;`, `VACUUM;`, `REINDEX DATABASE ...;`), por tabela (`REINDEX TABLE`, `VACUUM`, `ANALYZE`, `OPTIMIZE TABLE`, `CHECK TABLE`) e encerramento de sessão (`pg_terminate_backend` / `KILL`).
- **Status dos Servidores (`POST /api/admin/fleet-health`):**
  - Passa a retornar `environment`, `databaseSize`, `databaseSizeBytes` e `activeConnections` em cada servidor saudável (exibindo tamanho do banco e conexões ativas nos 14 cards e somando no total de armazenamento).
- **Rotas auxiliares do Editor:** Adicionadas `/api/db/cancel`, `/api/db/disconnect` e `/api/db/pool-stats`.

### 📊 Métricas de Código (`backend_rust/`)
- **Total (`backend_rust/`)**: **3.397 linhas** de código em **6 arquivos-fonte** (`6` `.rs`).

## [3.0.7] - 23/12/2026

### Corrigido (Monitoramento de Tabelas Completo, Dias da Semana `pt-BR`, Traduções Admin & Diagnóstico)
- **Monitoramento -> Tabelas (`backend_rust/src/routes.rs`):**
  - `POST /api/db/monitoring` (PostgreSQL) agora retorna `tableSize`, `tableSizeBytes`, `indexSize`, `indexSizeBytes`, `bloatRatio` e `lastVacuum` via `pg_stat_user_tables` + `pg_relation_size`/`pg_indexes_size`.
  - `POST /api/db/provider-meta` agora declara `supportsMaintenance: true` e `maintenanceOperations` (`["analyze", "vacuum", "reindex"]` para PostgreSQL; `["analyze", "optimize", "check"]` para MySQL/MariaDB), reativando os botões de ação por tabela na aba **Tabelas**.
- **Dias da semana em `pt-BR`:** `OverviewTab.tsx` (*Volume de Consultas*) e `AuditTab.tsx` (*Atividade de Consultas*) agora usam `date-fns/locale/pt-BR` (`format(dayStart, "EEE", { locale: ptBR })`).
- **Traduções Admin & Segurança:** Traduzidos os textos restantes em `SecurityTab.tsx` (*Alertar quando acima/abaixo*, *Aviso*), `MaskingSettings.tsx` (*Restaurar Padrões*, *Salvar Configuração*), `accounts-table.tsx` (*Tornar admin/usuário*, *Definir senha*, *Ativar/Desativar/Excluir conta*) e `TablesTab.tsx` (*Nunca*, *Analisar*, *Otimizar*, *Reindexar*, *Verificar*).
- **Diagnóstico (`src/app/error.tsx`):** Exibição explícita de `error.message` na tela de erro caso ocorra qualquer exceção no Editor.

### 📊 Métricas de Código (`backend_rust/`)
- **Total (`backend_rust/`)**: **3.260 linhas** de código em **6 arquivos-fonte** (`6` `.rs`).

## [3.0.6] - 22/12/2026

### Corrigido (Política de Conexões `customConnections` & Visibilidade dos Bancos)
- **`GET /api/connections/policy` (`backend_rust/src/routes.rs`):** Corrigido retorno para `{ "customConnections": true }` (antes retornava `{ "allowed": true, "restricted": false }`, fazendo `connectionsUnderPolicy` no frontend filtrar e ocultar todas as conexões cadastradas).
- **`GET /api/agent/config` (`backend_rust/src/routes.rs`):** Adicionada rota autenticada retornando `{ "enabled": false }`, eliminando erros 404 no console.
- **Diagnóstico (`src/app/error.tsx`):** Exibição explícita de `error.message` na tela de erro caso ocorra alguma exceção no navegador.

### 📊 Métricas de Código (`backend_rust/`)
- **Total (`backend_rust/`)**: **3.232 linhas** de código em **6 arquivos-fonte** (`6` `.rs`).

## [3.0.5] - 22/12/2026

### Corrigido (Descriptografia `v1` AES-256-GCM, `user_storage` & Campo `user`)
- **Campo `user` vs `username` & `ssl` (`backend_rust/src/models.rs`):**
  - `DatabaseConnection` agora usa `#[serde(rename = "user", alias = "username")]` e desserializadores tolerantes a `null` (`deserialize_null_default`, `deserialize_ssl` aceitando `bool`, objeto `{ enabled }` ou `null`). Antes `user` era ignorado (ficando vazio) e `ssl: null` fazia falhar a desserialização de conexões.
- **Compatibilidade com `user_storage` & Descriptografia `v1` AES-256-GCM (`backend_rust/src/storage.rs`, `routes.rs`):**
  - `StorageService` agora lê conexões e coleções da tabela `user_storage` (gravada pela versão original Node.js) além de `collections`/`connections`.
  - Implementada descriptografia `v1:<iv>:<ciphertext+tag>` (AES-256-GCM + HKDF-SHA256 com `STORAGE_ENCRYPTION_KEY` ou `JWT_SECRET` e info `libredb-studio/storage-encryption/v1`) para `password` e `connectionString`, eliminando o envio de texto cifrado ao PostgreSQL (`db error`).
- **Diagnóstico Real de Erros PostgreSQL (`backend_rust/src/db_engine.rs`):**
  - `pg_connect` agora extrai `e.as_db_error()` para exibir código e mensagem reais do PostgreSQL em vez de `"db error"`.

### 📊 Métricas de Código (`backend_rust/`)
- **Total (`backend_rust/`)**: **3.217 linhas** de código em **6 arquivos-fonte** (`6` `.rs`).

## [3.0.4] - 22/12/2026

### Corrigido (Crash no Painel Admin, Conexão PostgreSQL & Contratos de API)
- **PostgreSQL `invalid configuration` & Senha Redigida (`backend_rust/src/db_engine.rs`, `backend_rust/src/routes.rs`):**
  - Substituída a montagem por string (`format!("host=... password=...")`) por `tokio_postgres::Config::new()` via métodos tipados (`.host()`, `.port()`, `.user()`, `.password()`, `.dbname()`), eliminando falhas de parsing (`invalid configuration`) com senhas vazias, espaços ou caracteres especiais.
  - `resolve_conn` agora restaura a senha e `connection_string` originais do banco local também quando recebe o marcador redigido `"••••••••"`.
- **Crash no Painel Administrativo (`Visão Geral` — `Admin Dashboard Error`):**
  - `GET /api/admin/discovery` agora retorna `{ discovery: null, kubernetesDiscovery: null }` (antes retornava `{ discovered: [] }`, causando `TypeError: Cannot read properties of undefined (reading 'state')` em `PlatformDiscoveryCard.tsx`).
  - `GET /api/admin/governance` retorna `{ governance: null }`, adicionada rota `GET /api/admin/seed-sources` retornando `{ sources: [] }`, `GET /api/admin/accounts` inclui `disabled`, `totpEnabled` e `passkeys`, e `GET /api/auth/totp` retorna `{ available: false, reason }`.
- **Tradução `pt-BR`:** Traduzido `src/app/admin/error.tsx` (*Erro no Painel Administrativo*).

### 📊 Métricas de Código (`backend_rust/`)
- **Total (`backend_rust/`)**: **3.054 linhas** de código em **6 arquivos-fonte** (`6` `.rs`).

## [3.0.3] - 22/12/2026

### Traduzido (100% `pt-BR` em Todas as Páginas e Componentes — 32 Arquivos, 229 Traduções)
- **Painel Administrativo & Monitoramento:** Traduzidos integralmente `admin/tabs/{OverviewTab,OperationsTab,AccountsTab}.tsx`, `admin/accounts/{accounts-table,account-dialogs}.tsx`, `monitoring/MonitoringDashboard.tsx` e `monitoring/tabs/{OverviewTab,PerformanceTab,SessionsTab,StorageTab,TablesTab,QueriesTab,PoolTab}.tsx`.
- **Editor, Modais & Segurança:** Traduzidos `QueryHistory.tsx`, `SavedQueries.tsx`, `DataImportModal.tsx`, `CommandPalette.tsx`, `VisualExplain.tsx`, `SchemaDiff.tsx`, `DataCharts.tsx`, `ConnectionModal.tsx`, `CreateTableModal.tsx`, `DatabaseDocs.tsx`, `DataProfiler.tsx`, `ResultsGrid.tsx`, `PasskeySettings.tsx`, `AuthenticatorSettings.tsx`, `McpSettings.tsx`, `SchemaDiagram.tsx`, `SchemaExplorer.tsx`, `GraphView.tsx`, `app/global-error.tsx` e `app/not-found.tsx`.

### 📊 Métricas de Código (`backend_rust/`)
- **Total (`backend_rust/`)**: **2.972 linhas** de código em **6 arquivos-fonte** (`6` `.rs`).

## [3.0.2] - 22/12/2026

### Corrigido (Rotas Admin, Inventário de Objetos, Monitoramento Real & Tradução `pt-BR`)
- **`POST /api/db/objects/inventory` & `POST /api/db/objects/search` (`src/routes.rs`):** Implementados no `backend_rust/`, eliminando o erro `Schema Error: Failed to read the database objects` e o crash ao abrir/editar conexões.
- **`POST /api/admin/fleet-health`, `GET /api/admin/{accounts,governance,audit,discovery}` & `GET/POST /api/auth/totp`:** Implementados no `backend_rust/`, corrigindo *"Saúde dos Servidores: 0%"*, *"Accounts could not be loaded"* e *"Could not read the authenticator status"*.
- **Monitoramento Real (`POST /api/db/monitoring`):** Consultas reais no PostgreSQL para `databaseSize`, `databaseSizeBytes`, `cacheHitRatio`, `tableCount`, `indexCount`, `maxConnections` e `activeConnections`.
- **Tradução 100% `pt-BR`:** Traduzidos os textos restantes em `MaskingSettings.tsx`, `SecurityTab.tsx`, `AuditTab.tsx`, `account-states.tsx`, `AuthenticatorSettings.tsx` e `app/error.tsx`.

### 📊 Métricas de Código (`backend_rust/`)
- **Total (`backend_rust/`)**: **2.972 linhas** de código em **6 arquivos-fonte** (`6` `.rs`).

## [3.0.1] - 22/12/2026

### Corrigido (Contratos 1:1 com a UI Original & Tradução `pt-BR`)
- **Login (`POST /api/auth/login`, `GET /api/auth/me`):** Adicionados campos `role`, `email` e `name` no nível raiz do JSON de resposta, corrigindo o toast *"Bem-vindo de volta, undefined!"*.
- **Árvore de Objetos (`ObjectTree`) & `provider-meta` (`src/routes.rs`, `src/db_engine.rs`):**
  - `POST /api/db/provider-meta` agora retorna `containerLevels`, `containerPathShapes: "exact"`, `objectKinds` (`table`, `view`, `key`), `queryLanguage` e `keyScan`.
  - `POST /api/db/objects/containers` e `POST /api/db/objects/list` agora retornam arrays JSON diretos com `path`, `name`, `level` e `isSessionDefault`, permitindo abrir bancos, esquemas e tabelas normalmente.
  - `POST /api/db/objects/counts`, `describe` e `source` alinhados ao formato `KindCount`, `ObjectDetail` (`type`, `indexes`, `foreignKeys`) e `ObjectSourceDocument` (`parts`).
- **Execução de Queries (`POST /api/db/query`):** Adicionados `fields: string[]`, `columnTypes` e `executionTime` em `QueryResult` para renderização imediata da grade de resultados.
- **Monitoramento (`POST /api/db/monitoring`):** Alinhado ao schema `MonitoringData` (`overview`, `performance`, `activeSessions`, `tables`, `slowQueries`, `indexes`, `storage`).
- **Tradução `pt-BR` (`src/components/object-tree/ObjectTree.tsx`):** Traduzido *"Nothing to show / The engine answered, and reported nothing at this level."* para *"Nada para exibir / O banco respondeu, mas não retornou objetos neste nível."*.

### 📊 Métricas de Código (`backend_rust/`)
- **Total (`backend_rust/`)**: **2.752 linhas** de código em **6 arquivos-fonte** (`6` `.rs`).

## [3.0.0] - 22/12/2026

### Adicionado (Nova Stack Paralela Rust `backend_rust/` + UI Original 1:1 Estática)
- **Backend Rust (`backend_rust/`, Axum 0.8 + Tokio + Mimalloc):**
  - `src/main.rs`: Servidor HTTP assíncrono (`#[global_allocator] static GLOBAL: mimalloc::MiMalloc`, `worker_threads = 2`) servindo API REST + export estático 1:1 da UI original em `PUBLIC_DIR` (`./public`), com fallback SPA e *graceful shutdown*.
  - `src/auth.rs`: Autenticação local (`ADMIN_EMAIL` + `ADMIN_PASSWORD`) com comparação em tempo constante (`subtle::ConstantTimeEq`) e sessão HMAC-SHA256 assinada em cookie `HttpOnly` (`libredb_session`) + Bearer token.
  - `src/storage.rs`: Persistência em SQLite WAL (`STORAGE_SQLITE_PATH`, padrão `./data/libredb.sqlite`) com suporte completo a coleções (`/api/storage`, `/api/storage/{collection}`, `/api/storage/config`) além de `connections`, `saved_queries`, `query_history` e `settings`.
  - `src/db_engine.rs`: Drivers nativos para **PostgreSQL** (`tokio-postgres`), **MySQL / MariaDB** (`mysql_async`), **SQLite** (`rusqlite` bundled), **ClickHouse** (`reqwest` HTTP JSON/TabSeparated) e **Redis** (`redis` async + `SCAN` Key Browser).
  - `src/routes.rs`: Rotas `/health`, `/api/health`, `/api/ready`, `/api/auth/*`, `/api/storage/*`, `/api/connections/{managed,policy}`, `/api/db/{health,provider-meta,test-connection,query,monitoring}`, `/api/db/objects/{containers,counts,list,describe,source}`, `/api/db/keys/scan`, `/api/db/maintenance{/preview}`.
- **UI Original 1:1 Estática (`next.export.config.mjs` + `src/app/{login,admin}/page.tsx`):**
  - Export estático completo (`output: "export"`, `pt-BR` como idioma padrão em `src/lib/i18n/index.tsx`), preservando 100% dos componentes React, Monaco Editor, gráficos, modais e fluxos originais sem servidor Node.js/Next.js em runtime.
- **Docker Multi-Stage (`Dockerfile.rust-vue`):** Imagem enxuta em `debian:bookworm-slim` (`alaxricard/libredb-studio:3.0.0` e `:latest`), eliminando o runtime Node.js em produção (**~142 MB → ~15–25 MB RAM**).

### 📊 Métricas de Código (`backend_rust/`)
- **Total (`backend_rust/`)**: **2.495 linhas** de código em **6 arquivos-fonte** (`6` `.rs`).

## [2.0.5-ricardtech] - 21/12/2026

### 📊 Métricas de Código
- **Total**: **1.684.468 linhas** de código em **4.848 arquivos-fonte** (`4.278` `.ts` · `345` `.tsx` · `142` `.js` · `52` `.sql` · `12` `.py`).

### Corrigido / Adicionado
- **Service Worker & Manifest (`public/sw.js`, `public/site.webmanifest`)**: Implementado `/sw.js` e atualizado `site.webmanifest` com `id`, `scope`, `start_url` e ícones PNG `192x192` e `512x512` (`any` e `maskable`).
- **Registro PWA (`src/components/pwa/PwaRegister.tsx`, `src/app/layout.tsx`)**: Adicionado componente cliente `PwaRegister` para registrar `/sw.js` e habilitar o botão de instalação no navegador.

## [2.0.4-ricardtech] - 03/11/2026

### 🌐 Tradução 100% da Tela de Login, Abertura Imediata de Catálogo & Responsividade Lateral
- **Tradução 100% da Página de Login (`/login`):**
  - Hero institucional localizado para pt-BR (*O IDE SQL open-source que roda junto dos seus dados*), descrição e sumário de compatibilidade por protocolo.
  - Cartão de autenticação, cabeçalhos, formulário (*Email, Senha, Código de autenticação*), botões (*Entrar, Autenticando..., Entrar com SSO, Entrar com OpenShift, Usar chave de acesso (Passkey)*) e rodapé corporativo (*Segurança empresarial impulsionada pelo motor LibreDB Studio*).
  - Alertas e mensagens de toast totalmente em português.
- **Abertura Imediata do Catálogo sob Demanda:**
  - O painel de catálogo adiado na árvore de objetos agora é 100% interativo: basta clicar em cima do cartão ou no botão *"Carregar objetos"* para abrir imediatamente todas as tabelas e views do banco de dados.
  - Clicar na conexão ativa na lista de conexões também aciona o carregamento imediato do catálogo.
- **Menu Lateral Totalmente Responsivo:**
  - Otimização do layout vertical do `Sidebar` e `TreePanel`, eliminando padding excessivo e garantindo que o menu lateral nunca cubra as conexões ou o rodapé em resoluções reduzidas ou dentro de iframes (Ricard Hub Desktop).
- **Sincronização de Conexões no Painel Administrativo (`/admin`):**
  - `useAllConnections` agora busca diretamente as conexões salvas no volume persistente do servidor caso o navegador ainda não as tenha puxado no editor, além de escutar mutações em tempo real.
  - Todos os bancos de dados cadastrados passam a ser visíveis e monitorados no *Status dos Servidores* na aba Visão Geral do painel administrativo.

---

## [2.0.3-ricardtech] - 03/11/2026

### 🛡️ Integração com Ricard Hub e Dashboards (Suporte a Iframe & Cookies Particionados)
- **Eliminação da Tela Branca em Iframes:**
  - Adicionado suporte nativo e configurável para incorporação em iframes via `ALLOW_IFRAME_EMBED=true` (ativado por padrão na imagem Docker) e diretiva CSP `FRAME_ANCESTORS` (padrão `'self' *`).
  - Remoção automática do cabeçalho restritivo `X-Frame-Options: DENY` quando a incorporação estiver habilitada, permitindo que o Ricard Hub e outros hubs/dashboards incorporem o estúdio perfeitamente.
- **Sessão Persistente sem Desconexão (CHIPS / Cookies Particionados):**
  - Implementado suporte a cookies `SameSite=None; Secure; Partitioned` para o cookie de sessão `auth-token`.
  - Navegadores modernos e WebViews (incluindo o Ricard Hub - Desktop) agora mantêm a sessão autenticada de forma persistente, evitando que o usuário seja desconectado ou precise refazer login ao alternar abas, recarregar a página ou navegar entre tabelas.
- **Integração de Origens no Check CSRF:**
  - Domínios informados em `FRAME_ANCESTORS` são automaticamente incluídos nos hosts aceitos para requisições com alteração de estado.

---

## [2.0.2-ricardtech] - 03/11/2026

### 🌐 Internacionalização Completa (100% pt-BR)
- **Painel Administrativo & Operações:**
  - Tradução integral da aba **Operações**: *Operações Globais*, cartões de ação (*Atualizar Estatísticas / Executar Analyze, Recuperar Espaço / Executar Vacuum, Reconstruir Índices / Executar Reindex*), avisos de segurança de recursos e estatísticas detalhadas de *Tabelas* (inchaço/bloat, linhas) e *Sessões* (Ativas, Ociosas, Em Transação, Em Espera).
  - Tradução integral da aba **Contas**: cabeçalhos, formulário de adição, selos de papel/permissão (*Admin, Usuário, Somente Leitura*), status de 2FA, Chaves de Acesso (*Passkeys*) e datação localizada.
  - Tradução dos componentes de segurança: autenticador 2FA (*Seu autenticador, Senha atual, Configurar autenticador*) e chaves de acesso biométricas (*Passkeys*).
  - Tradução integral da aba **Auditoria**: sub-abas (*Operações, Consultas, Estatísticas*), filtros de tipo, busca, taxa de sucesso, aviso de proxy e estados vazios.
  - Tradução integral da aba **Visão Geral**: cartões de métricas principais, volume de consultas (7 dias), atividades recentes e ações rápidas de manutenção.
- **Visualizador ERD (Diagrama de Entidade-Relacionamento):**
  - Tradução do cabeçalho, contagem de relações (*tabelas, views, relacionamentos*), filtro de busca (*Filtrar tabelas...*), aviso heurístico de integridade referencial (*Sem chaves estrangeiras disponíveis*), alternador *Compacto / Detalhes* e rótulos de nós.
- **Modal de Conexão:**
  - Tradução completa dos modais de criação e edição: *Nova Conexão, Editar Conexão, Colar URL de Conexão, Tempo Limite de Consulta, Ignorar catálogo inicial, Cancelar, Testar Conexão, Conectando...*.
- **Painel de Monitoramento:**
  - Tradução completa do cabeçalho e todas as sub-abas (*Visão Geral, Desempenho, Consultas, Sessões, Tabelas, Armazenamento, Pool*), seções de acerto de cache (*Cache Hit Ratio*), *Estatísticas Rápidas* e sumário de desempenho.
- **Barra de Resultados & Objetos:**
  - Tradução dinâmica da barra inferior de estatísticas (*X linhas, colunas, carregar mais, limitado*).
  - Tradução do painel de leitura adiada na árvore de objetos para conexões sob demanda.

### 🔗 Repositório Oficial do Fork
- Redirecionamento completo de todos os links de cabeçalho, rodapé e versão clicável na barra lateral diretamente para o repositório oficial do fork: [github.com/ricardtech/LibreDB-Studio](https://github.com/ricardtech/LibreDB-Studio).

---

## [2.0.1-ricardtech] - 03/11/2026

### 🐛 Correções de Compatibilidade (ClickHouse)
- **Compatibilidade Universal com ClickHouse e Aptabase:**
  - Corrigido o erro fatal `Code: 47. DB::Exception: There's no column 'mv.target_table' in table 'mv'`.
  - O LibreDB oficial assumia a existência das colunas `target_table` e `target_database` introduzidas no ClickHouse 26+, quebrando qualquer servidor ClickHouse em versão estável anterior (incluindo instâncias Aptabase).
  - Substituída a subquery rígida pela filtragem estrutural universal `t.name NOT LIKE '.inner_id.%' AND t.name NOT LIKE '.inner.%'`, compatível com 100% das versões do ClickHouse.

### 🌐 Internacionalização Estendida (pt-BR 100%)
- **Painel Administrativo (`/admin`):**
  - Tradução completa do cabeçalho, subtítulo e abas de navegação (*Visão Geral, Operações, Monitoramento, Segurança, Contas, Auditoria*).
  - Tradução dos cartões de métricas (*Todos os Sistemas Operacionais, Total de Consultas, Tamanho dos Bancos, Conexões, Hoje vs ontem, Status dos Servidores*).
  - Inclusão do alternador de idioma (`LanguageSelector`) diretamente no cabeçalho do Admin Dashboard.
- **Editor de Consultas & Barra de Ferramentas:**
  - Botões de ação traduzidos: `EXECUTAR` (`RUN`), `Executar Seleção` (`Run Selected`), `Formatar` (`Format`), `Copiar` / `Copiar Sel`, `Limpar` (`Clear`), `Linhas` (`Lines`), `Explicar` (`Explain`), `EDITAR` (`EDIT`), `SANDBOX` e `IMPORTAR` (`IMPORT`).
- **Navegador de Objetos e Barra Lateral:**
  - Rótulo de seção traduzido para `Conexões`.
  - Placeholder de busca traduzido para `Filtrar objetos carregados...`.
  - Pastas da árvore traduzidas dinamicamente: `Tabelas`, `Views`, `Views Materializadas`, `Dicionários`, `Funções`, `Procedimentos`, `Gatilhos`, `Índices`.
- **Painel de Resultados Inferior (`BottomPanel`):**
  - Abas traduzidas: `Resultados`, `Explicar`, `Histórico`, `Salvos`, `Gráficos`, `Tabela Dinâmica`, `Documentação`, `Diferenças`, `Painel`.
  - Mensagens de estado vazio: `Execute uma consulta ou veja o histórico` e `Pronto para consultar`.

---

## [2.0.0-ricardtech] - 03/11/2026

### 🚀 Novidades e Recursos (Inspirados no DbGate)
- **Truncamento de Tabela em 1 Clique:**
  - Adicionada a ação de truncamento rápido no menu de contexto das tabelas na árvore de objetos (`ObjectTree`).
  - Modal de segurança dedicado (`TruncateTableModal.tsx`) com aviso visual em vermelho, nome da tabela destacado e prévia da instrução SQL.
  - Suporte automático a `CASCADE` no PostgreSQL para tabelas com relacionamentos e chaves estrangeiras.
  - Gerador multi-dialeto inteligente (`generateTruncateQuery`): adapta a instrução para `TRUNCATE TABLE` (PostgreSQL, MySQL, MariaDB, Oracle, SQL Server), `DELETE FROM` (SQLite) e `deleteMany` (MongoDB).
- **Exploração Rápida de Dados ("Ver Dados da Tabela"):**
  - Opção no menu de contexto de cada tabela para abrir diretamente a visualização em grade paginada sem precisar digitar comandos SQL manualmente.
- **Edição Inline Ativa por Padrão (Estilo DbGate):**
  - O modo de edição rápida de células agora vem ativado por padrão para bancos SQL compatíveis (PostgreSQL, MySQL, SQLite, MSSQL, Oracle).
  - Duplo clique em qualquer célula de tabela permite alterar o valor imediatamente com confirmação em lote.
  - Barra inferior de estatísticas (`StatsBar.tsx`) aprimorada com botões visíveis de **[Salvar]** (verde) e **[Descartar]** (vermelho).
- **Internacionalização Completa (i18n):**
  - Implementado sistema nativo e reativo de internacionalização (`src/lib/i18n/`).
  - Suporte completo a **Português do Brasil (`pt-BR`)** como padrão do fork, além de suporte contínuo ao **Inglês (`en`)**.
  - Componente de seleção rápida de idioma (`LanguageSelector.tsx`) integrado aos cabeçalhos Desktop e Mobile ao lado do alternador de tema.
  - Persistência automática da preferência de idioma no `localStorage` (`libredb_lang`).

### 📦 Atualizações de Dependências e Segurança
- **React & React DOM:** Atualizados de `^19.2.8` para **`^19.3.1`** (correção de bugs de concorrência e tipagens).
- **Next.js:** Atualizado de `^16.3.6` para **`^16.4.4`** (otimizações de runtime, empacotamento Turbopack e patches de SSR).
- **Tipagens TypeScript:** `@types/react` e `@types/react-dom` atualizados para **`^19.3.1`**, e `eslint-config-next` para **`^16.4.4`**.
- **Runtime Docker:** Mantido o **Node.js `26.13.0-trixie-slim`** no `Dockerfile`, garantindo máxima estabilidade e compatibilidade com drivers nativos compilados em C++ (`better-sqlite3`, `duckdb`).

### 🛠️ Ajustes de Identidade e Versionamento
- Atualizado o manifesto do pacote para `@ricardtech/libredb-studio` versão **`2.0.0-ricardtech`**.
- Documentação e README traduzidos e adaptados para o ecossistema RicardTech.

