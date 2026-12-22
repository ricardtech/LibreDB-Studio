# 📘 Documentação Oficial Completa — LibreDB Studio (Ecossistema Ricard Tech)

> **Versão Documentada**: **`v3.0.2`** (Backend **Rust `Axum`** + Export Estático 1:1 da UI Original React, `pt-BR` padrão)  
> **Imagem Docker Oficial**: `alaxricard/libredb-studio:3.0.2` (`alaxricard/libredb-studio:latest` via `Dockerfile.rust-vue`)  
> **Stack Legada Preservada**: Next.js (App Router, `src/app/`) + React (`v2.0.5-ricardtech`)  
> **Última Atualização**: 22/12/2026

---

## 1. Arquitetura Geral & Estrutura de Diretórios
- `src/app/`: Rotas Next.js (`layout.tsx`, `admin/layout.tsx`, `settings/layout.tsx`, API routes).
- `src/components/`: Componentes de interface, editor SQL, visualização de schemas e `pwa/PwaRegister.tsx`.
- `public/`: Assets estáticos, ícones (`web-app-icon-192x192.png`, `web-app-icon-512x512.png`, `apple-touch-icon.png`), `site.webmanifest` e `sw.js`.
- `desktop/`, `charts/`, `deploy/`, `packaging/`, `docker/`: Empacotamento desktop, Helm charts e deploys cloud.

## 2. Sistema PWA & Identidade Visual (Correção `v2.0.5-ricardtech`)
- **Causa Raiz**: Embora `public/site.webmanifest` e os ícones `192x192` e `512x512` já existissem, não havia Service Worker (`public/sw.js`) nem registro ativo no ciclo de vida React/Next.js, impedindo o navegador de habilitar o botão de instalação PWA. Além disso, `site.webmanifest` usava `start_url: "."` e caminhos relativos sem `id` e `scope`.
- **Arquivos Criados/Alterados**:
  - `public/sw.js`: Service Worker com precache de manifest/ícones e bypass de `/api/`.
  - `src/components/pwa/PwaRegister.tsx`: Client Component que registra `withBasePath("/sw.js")` no `load`.
  - `src/app/layout.tsx`: Montagem do componente `<PwaRegister />` no `RootLayout`.
  - `public/site.webmanifest`: Adicionados `id: "/"`, `start_url: "/"`, `scope: "/"`, e entradas `any` e `maskable` para `192x192` e `512x512`.

## 3. Build, Deploy & Métricas
- **Build Next.js**: `bun install && bun run build`
- **Métricas de Código (Legado `v2.0.5-ricardtech`)**: **1.684.468 linhas** de código em **4.848 arquivos-fonte** (`4.278` `.ts` · `345` `.tsx` · `142` `.js` · `52` `.sql` · `12` `.py`).

---

## 4. Nova Arquitetura `v3.0.0` — Rust (`backend_rust/`) + Vue 3 (`frontend_vue/`)

### 4.1 Motivação & Ganho de Memória
O servidor Next.js/Node.js consumia **`~142 MB` contínuos** no `SRV01BR` mesmo em ociosidade. A migração para binário único **Rust (`Axum 0.8 + Tokio + Mimalloc`)** servindo a SPA estática **Vue 3 + Tailwind CSS v4** elimina o runtime Node.js em produção, reduzindo o consumo para **`~15–25 MB RAM`**.

### 4.2 Módulos do `backend_rust/`
- `src/main.rs`: Alocador global `mimalloc`, `worker_threads = 2`, binding `HOST:PORT` (padrão `0.0.0.0:3000`) e *graceful shutdown*.
- `src/auth.rs`: Autenticação `ADMIN_EMAIL` / `ADMIN_PASSWORD` em tempo constante (`subtle::ConstantTimeEq`), assinatura HMAC-SHA256 com `JWT_SECRET` e cookie `HttpOnly` `libredb_session`.
- `src/models.rs`: Estruturas `DatabaseConnection`, `SavedQuery`, `QueryHistoryItem`, `QueryRequest`, `QueryResult`, `DatabaseObject`, `ColumnSchema`, `RedisKeyInfo`.
- `src/storage.rs`: Banco SQLite WAL (`STORAGE_SQLITE_PATH`, padrão `./data/libredb.sqlite`) para `connections`, `saved_queries`, `query_history` e `settings`.
- `src/db_engine.rs`: Drivers nativos para **PostgreSQL** (`tokio-postgres`), **MySQL / MariaDB** (`mysql_async`), **SQLite** (`rusqlite`), **ClickHouse** (`reqwest` HTTP JSON/TabSeparated) e **Redis** (`redis` + `SCAN`).
- `src/routes.rs`: Rotas `/health`, `/api/health`, `/api/ready`, `/api/auth/*`, `/api/storage/*`, `/api/db/*` e fallback SPA (`ServeDir`).

### 4.3 Módulos do `frontend_vue/` (100% `pt-BR`)
- `src/api.ts`, `src/types.ts`, `src/i18n.ts`: Cliente HTTP tipado, modelos e dicionário completo `pt-BR` / `en`.
- `src/App.vue`: Layout IDE de 3 painéis (Header, Sidebar de Conexões/Objetos/Redis, Abas SQL com `Ctrl+Enter`, Grade de Resultados com exportação CSV/JSON/SQL INSERT, Histórico e Consultas Salvas).
- `src/components/LoginView.vue`, `ConnectionModal.vue`, `MonitoringView.vue`, `ErdView.vue`.
- **Métricas de Código (`v3.0.0` Rust + Vue 3)**: **4.214 linhas** de código em **17 arquivos-fonte** (`6` `.rs` · `5` `.vue` · `5` `.ts` · `1` `.css`).
