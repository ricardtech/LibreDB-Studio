use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

use crate::auth::{AuthConfig, SESSION_COOKIE};
use crate::db_engine;
use crate::models::{DatabaseConnection, QueryHistoryItem, QueryRequest, SavedQuery};
use crate::storage::StorageService;

#[derive(Clone)]
pub struct AppState {
    pub storage: Arc<StorageService>,
    pub auth: AuthConfig,
    pub http: reqwest::Client,
    pub public_dir: PathBuf,
    pub started_at: Instant,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginPayload {
    email: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionPayload {
    connection: Option<DatabaseConnection>,
    connection_id: Option<String>,
    database: Option<String>,
    container: Option<Vec<String>>,
    kind: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DescribePayload {
    connection: Option<DatabaseConnection>,
    connection_id: Option<String>,
    #[serde(default)]
    table: String,
    schema: Option<String>,
    database: Option<String>,
    path: Option<Vec<String>>,
    kind: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RedisScanPayload {
    connection: Option<DatabaseConnection>,
    connection_id: Option<String>,
    pattern: Option<String>,
    count: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MaintenancePayload {
    connection: Option<DatabaseConnection>,
    connection_id: Option<String>,
    #[serde(rename = "type", alias = "action", default)]
    action: String, // analyze | vacuum | reindex | optimize | check | kill | truncate
    #[serde(alias = "table", default)]
    target: Option<String>,
    #[serde(alias = "schema", default)]
    container: Option<String>,
    cascade: Option<bool>,
    database: Option<String>,
}

fn resolve_conn(
    state: &AppState,
    conn: Option<DatabaseConnection>,
    conn_id: Option<&str>,
) -> Result<DatabaseConnection, (StatusCode, Json<Value>)> {
    if let Some(mut c) = conn {
        if c.password.starts_with("v1:") {
            c.password = crate::storage::decrypt_v1_secret(&c.password);
        }
        if let Some(cs) = c.connection_string.as_deref() {
            if cs.starts_with("v1:") {
                let dec = crate::storage::decrypt_v1_secret(cs);
                c.connection_string = if dec.is_empty() { None } else { Some(dec) };
            }
        }
        if (c.password.is_empty() || c.password == "••••••••" || c.host.is_empty())
            && !c.id.is_empty()
        {
            if let Some(saved) = state.storage.get_connection(&c.id) {
                let mut merged = c;
                if merged.password.is_empty() || merged.password == "••••••••" {
                    merged.password = saved.password;
                }
                if merged.host.is_empty() {
                    merged.host = saved.host;
                    if merged.port == 0 {
                        merged.port = saved.port;
                    }
                    if merged.database.is_empty() {
                        merged.database = saved.database;
                    }
                    if merged.username.is_empty() {
                        merged.username = saved.username;
                    }
                    merged.ssl = merged.ssl || saved.ssl;
                }
                if merged.environment.is_none() {
                    merged.environment = saved.environment;
                }
                if merged.connection_string.as_deref().unwrap_or("").is_empty() {
                    merged.connection_string = saved.connection_string;
                }
                return Ok(merged);
            }
        }
        return Ok(c);
    }
    if let Some(id) = conn_id {
        if let Some(saved) = state.storage.get_connection(id) {
            return Ok(saved);
        }
    }
    Err((
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": "Conexão não informada ou não encontrada." })),
    ))
}

fn redact_connection(mut c: DatabaseConnection) -> DatabaseConnection {
    if !c.password.is_empty() {
        c.password = "••••••••".to_string();
    }
    c
}

async fn health_handler(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "runtime": "Rust (Axum)",
        "version": env!("CARGO_PKG_VERSION"),
        "uptime": state.started_at.elapsed().as_secs_f64()
    }))
}

async fn auth_me_handler(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    match state.auth.extract_user(&headers) {
        Ok(user) => (
            StatusCode::OK,
            Json(json!({
                "authenticated": true,
                "email": user.email,
                "name": user.email,
                "role": user.role,
                "user": { "email": user.email, "name": user.email, "role": user.role }
            })),
        ),
        Err(_) => (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "authenticated": false })),
        ),
    }
}

async fn storage_config_handler() -> impl IntoResponse {
    Json(json!({
        "enabled": true,
        "provider": "sqlite"
    }))
}

async fn storage_all_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    Json(state.storage.get_all_collections()).into_response()
}

#[derive(Deserialize)]
struct CollectionPutPayload {
    data: Value,
}

async fn storage_put_collection_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(collection): Path<String>,
    Json(body): Json<CollectionPutPayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    match state.storage.set_collection(&collection, &body.data) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": err }))).into_response(),
    }
}

async fn connections_managed_handler() -> impl IntoResponse {
    Json(json!({ "connections": [] }))
}

async fn connections_policy_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    Json(json!({ "customConnections": true })).into_response()
}

async fn agent_config_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    Json(json!({ "enabled": false })).into_response()
}

async fn db_health_post_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConnectionPayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let conn = match resolve_conn(&state, body.connection, body.connection_id.as_deref()) {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    match db_engine::test_connection(&state.http, &conn).await {
        Ok((latency_ms, version)) => Json(json!({
            "status": "healthy",
            "latencyMs": latency_ms,
            "version": version
        }))
        .into_response(),
        Err(err) => Json(json!({
            "status": "error",
            "error": err
        }))
        .into_response(),
    }
}

async fn provider_meta_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConnectionPayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let saved_db_type = body
        .connection_id
        .as_deref()
        .and_then(|id| state.storage.get_connection(id))
        .map(|c| c.db_type);
    let db_type = body
        .connection
        .as_ref()
        .map(|c| c.db_type.as_str())
        .or(saved_db_type.as_deref())
        .unwrap_or("postgres");
    let is_kv = db_type == "redis";
    let container_label = match db_type {
        "postgres" => ("Esquema", "Esquemas"),
        "clickhouse" | "mysql" | "mariadb" => ("Banco", "Bancos"),
        _ => ("Esquema", "Esquemas"),
    };
    let mut caps = serde_json::Map::new();
    caps.insert("queryLanguage".to_string(), json!(if is_kv { "json" } else { "sql" }));
    if is_kv {
        caps.insert("queryDialect".to_string(), json!("redis"));
        caps.insert(
            "keyScan".to_string(),
            json!({ "cursor": "decimal", "separator": ":" }),
        );
    } else {
        caps.insert("explainFormat".to_string(), json!("text"));
    }
    caps.insert("supportsExplain".to_string(), json!(!is_kv));
    caps.insert("supportsConnectionString".to_string(), json!(true));
    caps.insert("supportsInlineRowEdit".to_string(), json!(!is_kv));
    caps.insert("supportsResultPagination".to_string(), json!(!is_kv));
    caps.insert(
        "supportsTransactions".to_string(),
        json!(db_type == "postgres" || db_type == "mysql" || db_type == "mariadb"),
    );
    caps.insert("supportsQueryCancel".to_string(), json!(false));
    caps.insert("supportsMonitoring".to_string(), json!(true));
    caps.insert(
        "supportsMaintenance".to_string(),
        json!(db_type == "postgres" || db_type == "mysql" || db_type == "mariadb"),
    );
    caps.insert(
        "maintenanceOperations".to_string(),
        if db_type == "postgres" {
            json!(["analyze", "vacuum", "reindex"])
        } else if db_type == "mysql" || db_type == "mariadb" {
            json!(["analyze", "optimize", "check"])
        } else {
            json!([])
        },
    );
    caps.insert(
        "supportedOperations".to_string(),
        json!(["select", "insert", "update", "delete"]),
    );
    caps.insert(
        "containerLevels".to_string(),
        if is_kv {
            json!([])
        } else {
            json!([{ "id": "schema", "label": container_label.0, "labelPlural": container_label.1 }])
        },
    );
    caps.insert("containerPathShapes".to_string(), json!("exact"));
    caps.insert(
        "objectKinds".to_string(),
        if is_kv {
            json!([{
                "id": "key",
                "role": "config",
                "label": "Chave",
                "labelPlural": "Chaves",
                "hasSource": true,
                "sourceLanguage": "json",
                "enumeratedBy": "key-browser"
            }])
        } else {
            json!([
                {
                    "id": "table",
                    "role": "relation",
                    "label": "Tabela",
                    "labelPlural": "Tabelas",
                    "hasColumns": true,
                    "hasSource": true,
                    "sourceLanguage": "sql"
                },
                {
                    "id": "view",
                    "role": "relation",
                    "label": "View",
                    "labelPlural": "Views",
                    "hasColumns": true,
                    "hasSource": true,
                    "sourceLanguage": "sql"
                }
            ])
        },
    );

    Json(json!({
        "capabilities": Value::Object(caps),
        "labels": {
            "container": container_label.0,
            "object": if is_kv { "Chave" } else { "Tabela" }
        }
    }))
    .into_response()
}

async fn objects_containers_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConnectionPayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let conn = match resolve_conn(&state, body.connection, body.connection_id.as_deref()) {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    match db_engine::list_containers(&state.http, &conn).await {
        Ok(containers) => Json(containers).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn objects_counts_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConnectionPayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let conn = match resolve_conn(&state, body.connection, body.connection_id.as_deref()) {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    let db_arg = body
        .container
        .as_ref()
        .and_then(|c| c.first())
        .map(String::as_str)
        .or(body.database.as_deref());
    match db_engine::list_objects(&state.http, &conn, db_arg).await {
        Ok(items) => {
            let table_count = items.iter().filter(|i| i.kind == "table").count();
            let view_count = items.iter().filter(|i| i.kind == "view").count();
            Json(json!({
                "table": { "count": table_count },
                "view": { "count": view_count }
            }))
            .into_response()
        }
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn auth_login_handler(
    State(state): State<AppState>,
    Json(body): Json<LoginPayload>,
) -> Response {
    if !state.auth.verify_credentials(&body.email, &body.password) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "success": false, "message": "E-mail ou senha inválidos." })),
        )
            .into_response();
    }
    let email_lower = body.email.trim().to_lowercase();
    let token = state.auth.sign_session(&email_lower);
    let cookie = format!("{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=604800");
    let mut resp = (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "token": token,
            "email": email_lower,
            "name": email_lower,
            "role": "admin",
            "user": { "email": email_lower, "name": email_lower, "role": "admin" }
        })),
    )
        .into_response();
    if let Ok(hv) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, hv);
    }
    resp
}

async fn auth_logout_handler() -> Response {
    let cookie = format!("{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0");
    let mut resp = (StatusCode::OK, Json(json!({ "success": true }))).into_response();
    if let Ok(hv) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, hv);
    }
    resp
}

async fn list_connections_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let list: Vec<DatabaseConnection> = state
        .storage
        .list_connections()
        .into_iter()
        .map(redact_connection)
        .collect();
    Json(list).into_response()
}

async fn upsert_connection_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut conn): Json<DatabaseConnection>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    if conn.password == "••••••••" && !conn.id.is_empty() {
        if let Some(existing) = state.storage.get_connection(&conn.id) {
            conn.password = existing.password;
        }
    }
    match state.storage.upsert_connection(conn) {
        Ok(saved) => (StatusCode::OK, Json(redact_connection(saved))).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": err }))).into_response(),
    }
}

async fn delete_connection_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    match state.storage.delete_connection(&id) {
        Ok(()) => Json(json!({ "success": true })).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": err }))).into_response(),
    }
}

async fn list_saved_queries_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    Json(state.storage.list_saved_queries()).into_response()
}

async fn upsert_saved_query_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(item): Json<SavedQuery>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    match state.storage.upsert_saved_query(item) {
        Ok(saved) => Json(saved).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": err }))).into_response(),
    }
}

async fn delete_saved_query_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    match state.storage.delete_saved_query(&id) {
        Ok(()) => Json(json!({ "success": true })).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": err }))).into_response(),
    }
}

async fn list_history_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    Json(state.storage.list_history()).into_response()
}

async fn clear_history_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    match state.storage.clear_history() {
        Ok(()) => Json(json!({ "success": true })).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": err }))).into_response(),
    }
}

async fn test_connection_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConnectionPayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let conn = match resolve_conn(&state, body.connection, body.connection_id.as_deref()) {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    match db_engine::test_connection(&state.http, &conn).await {
        Ok((latency_ms, version)) => Json(json!({
            "ok": true,
            "latencyMs": latency_ms,
            "version": version
        }))
        .into_response(),
        Err(err) => (
            StatusCode::OK,
            Json(json!({
                "ok": false,
                "error": err
            })),
        )
            .into_response(),
    }
}

async fn query_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<QueryRequest>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let conn = match resolve_conn(&state, body.connection, body.connection_id.as_deref()) {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    let explain_mode = body.explain.as_ref().map(|e| e.mode.as_str());
    match db_engine::execute_query(
        &state.http,
        &conn,
        &body.sql,
        body.database.as_deref(),
        body.limit,
        explain_mode,
    )
    .await
    {
        Ok(res) => {
            state.storage.push_history(&QueryHistoryItem {
                id: uuid::Uuid::new_v4().to_string(),
                connection_id: conn.id.clone(),
                connection_name: conn.name.clone(),
                sql: body.sql.clone(),
                status: "success".to_string(),
                execution_time_ms: res.execution_time_ms,
                row_count: res.row_count,
                error: None,
                executed_at: chrono::Utc::now().to_rfc3339(),
            });
            Json(res).into_response()
        }
        Err(err) => {
            state.storage.push_history(&QueryHistoryItem {
                id: uuid::Uuid::new_v4().to_string(),
                connection_id: conn.id.clone(),
                connection_name: conn.name.clone(),
                sql: body.sql.clone(),
                status: "error".to_string(),
                execution_time_ms: 0,
                row_count: 0,
                error: Some(err.clone()),
                executed_at: chrono::Utc::now().to_rfc3339(),
            });
            (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response()
        }
    }
}

async fn objects_list_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConnectionPayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let conn = match resolve_conn(&state, body.connection, body.connection_id.as_deref()) {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    let db_arg = body
        .container
        .as_ref()
        .and_then(|c| c.first())
        .map(String::as_str)
        .or(body.database.as_deref());
    match db_engine::list_objects(&state.http, &conn, db_arg).await {
        Ok(items) => {
            let filtered: Vec<_> = if let Some(ref k) = body.kind {
                items.into_iter().filter(|i| &i.kind == k).collect()
            } else {
                items
            };
            Json(filtered).into_response()
        }
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn objects_describe_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DescribePayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let conn = match resolve_conn(&state, body.connection, body.connection_id.as_deref()) {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    let (schema_owned, table_owned) = if let Some(ref p) = body.path {
        if p.len() >= 2 {
            (Some(p[0].clone()), p[p.len() - 1].clone())
        } else {
            (body.schema.clone(), p.first().cloned().unwrap_or_else(|| body.table.clone()))
        }
    } else {
        (body.schema.clone(), body.table.clone())
    };
    match db_engine::describe_object(
        &state.http,
        &conn,
        &table_owned,
        schema_owned.as_deref(),
        body.database.as_deref(),
    )
    .await
    {
        Ok(cols) => Json(json!({
            "path": body.path.unwrap_or_else(|| vec![schema_owned.unwrap_or_else(|| "public".to_string()), table_owned]),
            "columns": cols,
            "indexes": [],
            "foreignKeys": []
        }))
        .into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn objects_source_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DescribePayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let conn = match resolve_conn(&state, body.connection, body.connection_id.as_deref()) {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    let (schema_owned, table_owned) = if let Some(ref p) = body.path {
        if p.len() >= 2 {
            (Some(p[0].clone()), p[p.len() - 1].clone())
        } else {
            (body.schema.clone(), p.first().cloned().unwrap_or_else(|| body.table.clone()))
        }
    } else {
        (body.schema.clone(), body.table.clone())
    };
    match db_engine::get_object_source(
        &state.http,
        &conn,
        &table_owned,
        schema_owned.as_deref(),
        body.database.as_deref(),
    )
    .await
    {
        Ok(source) => Json(json!({
            "kind": body.kind.unwrap_or_else(|| "table".to_string()),
            "path": body.path.unwrap_or_else(|| vec![schema_owned.unwrap_or_else(|| "public".to_string()), table_owned]),
            "parts": [{ "kind": "complete", "title": "DDL", "language": "sql", "text": source }],
            "source": source
        }))
        .into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn redis_scan_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RedisScanPayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let conn = match resolve_conn(&state, body.connection, body.connection_id.as_deref()) {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    match db_engine::scan_redis_keys(
        &conn,
        body.pattern.as_deref().unwrap_or("*"),
        body.count.unwrap_or(100),
    )
    .await
    {
        Ok(keys) => {
            let key_names: Vec<String> = keys.into_iter().map(|k| k.key).collect();
            Json(json!({ "keys": key_names, "cursor": "0", "hasMore": false })).into_response()
        }
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn monitoring_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConnectionPayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let conn = match resolve_conn(&state, body.connection, body.connection_id.as_deref()) {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    let db_arg = body.database.as_deref();
    let (sessions_sql, tables_sql) = match conn.db_type.as_str() {
        "postgres" => (
            "SELECT pid, usename AS user, datname AS database, state, left(query, 120) AS query, now() - query_start AS duration FROM pg_stat_activity WHERE state IS NOT NULL ORDER BY query_start DESC LIMIT 30",
            "SELECT schemaname AS schema, relname AS table_name, n_live_tup AS estimated_rows, pg_size_pretty(pg_relation_size(relid)) AS table_size, pg_relation_size(relid)::bigint AS table_size_bytes, pg_size_pretty(pg_indexes_size(relid)) AS index_size, pg_indexes_size(relid)::bigint AS index_size_bytes, COALESCE(ROUND((n_dead_tup::numeric / NULLIF(n_live_tup + n_dead_tup, 0)) * 100, 1)::float8, 0.0) AS bloat_ratio, COALESCE(last_vacuum, last_autovacuum)::text AS last_vacuum FROM pg_stat_user_tables ORDER BY pg_total_relation_size(relid) DESC LIMIT 30",
        ),
        "mysql" | "mariadb" => (
            "SHOW PROCESSLIST",
            "SELECT TABLE_SCHEMA AS schema, TABLE_NAME AS table_name, TABLE_ROWS AS estimated_rows, ROUND((DATA_LENGTH + INDEX_LENGTH)/1024/1024, 2) AS size_mb FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() ORDER BY (DATA_LENGTH + INDEX_LENGTH) DESC LIMIT 20",
        ),
        "clickhouse" => (
            "SELECT query_id, user, elapsed, read_rows, left(query, 120) AS query FROM system.processes LIMIT 30",
            "SELECT database AS schema, name AS table_name, total_rows AS estimated_rows, formatReadableSize(total_bytes) AS total_size FROM system.tables WHERE database != 'system' ORDER BY total_bytes DESC LIMIT 20",
        ),
        "sqlite" => (
            "SELECT 'sqlite' AS engine, 'local' AS state",
            "SELECT name AS table_name, type FROM sqlite_master WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' LIMIT 50",
        ),
        _ => ("INFO", ""),
    };

    let sessions = db_engine::execute_query(&state.http, &conn, sessions_sql, db_arg, Some(50), None)
        .await
        .ok();
    let tables = if tables_sql.is_empty() {
        None
    } else {
        db_engine::execute_query(&state.http, &conn, tables_sql, db_arg, Some(50), None)
            .await
            .ok()
    };
    let active_sessions: Vec<Value> = sessions
        .as_ref()
        .map(|s| {
            s.rows
                .iter()
                .map(|r| {
                    json!({
                        "pid": r.get("pid").or_else(|| r.get("Id")).or_else(|| r.get("query_id")).cloned().unwrap_or(json!(0)),
                        "user": r.get("user").or_else(|| r.get("User")).cloned().unwrap_or(json!("")),
                        "database": r.get("database").or_else(|| r.get("db")).cloned().unwrap_or(json!("")),
                        "state": r.get("state").or_else(|| r.get("State")).cloned().unwrap_or(json!("active")),
                        "query": r.get("query").or_else(|| r.get("Info")).cloned().unwrap_or(json!("")),
                        "duration": r.get("duration").or_else(|| r.get("elapsed")).cloned().unwrap_or(json!("0s"))
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let table_stats: Vec<Value> = tables
        .as_ref()
        .map(|t| {
            t.rows
                .iter()
                .map(|r| {
                    let mut obj = serde_json::Map::new();
                    obj.insert("schemaName".to_string(), r.get("schema").cloned().unwrap_or(json!("public")));
                    obj.insert("tableName".to_string(), r.get("table_name").cloned().unwrap_or(json!("")));
                    obj.insert("rowCount".to_string(), r.get("estimated_rows").cloned().unwrap_or(json!(0)));
                    if let Some(ts) = r.get("table_size").or_else(|| r.get("total_size")).or_else(|| r.get("size_mb")) {
                        obj.insert("tableSize".to_string(), ts.clone());
                    }
                    if let Some(tsb) = r.get("table_size_bytes").filter(|v| !v.is_null()) {
                        obj.insert("tableSizeBytes".to_string(), tsb.clone());
                    }
                    if let Some(is) = r.get("index_size").filter(|v| !v.is_null()) {
                        obj.insert("indexSize".to_string(), is.clone());
                    }
                    if let Some(isb) = r.get("index_size_bytes").filter(|v| !v.is_null()) {
                        obj.insert("indexSizeBytes".to_string(), isb.clone());
                    }
                    if let Some(br) = r.get("bloat_ratio").filter(|v| !v.is_null()) {
                        obj.insert("bloatRatio".to_string(), br.clone());
                    }
                    if let Some(lv) = r.get("last_vacuum").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                        obj.insert("lastVacuum".to_string(), json!(lv));
                    }
                    Value::Object(obj)
                })
                .collect()
        })
        .unwrap_or_default();
    let overview_extra = if conn.db_type == "postgres" {
        let stats_res = db_engine::execute_query(
            &state.http,
            &conn,
            "SELECT pg_database_size(current_database())::bigint AS db_bytes,
                    pg_size_pretty(pg_database_size(current_database())) AS db_size,
                    (SELECT count(*)::bigint FROM pg_stat_activity) AS active_conns,
                    current_setting('max_connections')::bigint AS max_conns,
                    (SELECT count(*)::bigint FROM pg_stat_user_tables) AS tbl_count,
                    (SELECT count(*)::bigint FROM pg_stat_user_indexes) AS idx_count,
                    (SELECT COALESCE(round((sum(blks_hit) * 100.0 / NULLIF(sum(blks_hit) + sum(blks_read), 0))::numeric, 2), 100)::float8 FROM pg_stat_database WHERE datname = current_database()) AS cache_ratio",
            db_arg,
            Some(1),
            None,
        )
        .await
        .ok();
        stats_res.and_then(|r| r.rows.into_iter().next())
    } else {
        None
    };

    let db_bytes = overview_extra
        .as_ref()
        .and_then(|r| r.get("db_bytes"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let db_size = overview_extra
        .as_ref()
        .and_then(|r| r.get("db_size"))
        .and_then(|v| v.as_str())
        .unwrap_or("0 B")
        .to_string();
    let active_conns = overview_extra
        .as_ref()
        .and_then(|r| r.get("active_conns"))
        .and_then(|v| v.as_i64())
        .unwrap_or(active_sessions.len() as i64);
    let max_conns = overview_extra
        .as_ref()
        .and_then(|r| r.get("max_conns"))
        .and_then(|v| v.as_i64())
        .unwrap_or(100);
    let tbl_count = overview_extra
        .as_ref()
        .and_then(|r| r.get("tbl_count"))
        .and_then(|v| v.as_i64())
        .unwrap_or(table_stats.len() as i64);
    let idx_count = overview_extra
        .as_ref()
        .and_then(|r| r.get("idx_count"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let cache_ratio = overview_extra
        .as_ref()
        .and_then(|r| r.get("cache_ratio"))
        .and_then(|v| v.as_f64())
        .unwrap_or(99.0);

    Json(json!({
        "timestamp": chrono::Utc::now().to_rfc3339(),
        "overview": {
            "activeConnections": active_conns,
            "maxConnections": max_conns,
            "databaseSize": db_size,
            "databaseSizeBytes": db_bytes,
            "tableCount": tbl_count,
            "indexCount": idx_count,
            "version": conn.db_type
        },
        "performance": {
            "cacheHitRatio": cache_ratio,
            "bufferPoolUsage": cache_ratio,
            "deadlocks": 0
        },
        "activeSessions": active_sessions,
        "tables": table_stats,
        "slowQueries": [],
        "indexes": [],
        "storage": []
    }))
    .into_response()
}

fn build_maintenance_sql(conn: &DatabaseConnection, body: &MaintenancePayload) -> Result<String, String> {
    let raw_target = body.target.as_deref().unwrap_or("").trim();
    let action = body.action.trim().to_lowercase();
    if action == "kill" {
        let pid: i64 = raw_target
            .parse()
            .map_err(|_| "PID da sessão inválido.".to_string())?;
        return match conn.db_type.as_str() {
            "postgres" => Ok(format!("SELECT pg_terminate_backend({pid});")),
            "mysql" | "mariadb" => Ok(format!("KILL {pid};")),
            _ => Err("Encerramento de sessão não suportado para este banco.".to_string()),
        };
    }

    if raw_target.is_empty() {
        return match action.as_str() {
            "analyze" => Ok("ANALYZE;".to_string()),
            "vacuum" => {
                if conn.db_type == "postgres" || conn.db_type == "sqlite" {
                    Ok("VACUUM;".to_string())
                } else {
                    Err("VACUUM global não suportado para este banco.".to_string())
                }
            }
            "reindex" => {
                if conn.db_type == "postgres" {
                    let db = if conn.database.is_empty() {
                        "postgres"
                    } else {
                        &conn.database
                    };
                    let safe_db = db.replace('"', "");
                    Ok(format!("REINDEX DATABASE \"{safe_db}\";"))
                } else if conn.db_type == "sqlite" {
                    Ok("REINDEX;".to_string())
                } else {
                    Err("REINDEX não suportado para este banco.".to_string())
                }
            }
            other => Err(format!("Ação de manutenção inválida ou tabela não informada: {other}")),
        };
    }

    let (schema_part, table_part) = if let Some((s, t)) = raw_target.split_once('.') {
        (s.to_string(), t.to_string())
    } else {
        (
            body.container.as_deref().unwrap_or("public").to_string(),
            raw_target.to_string(),
        )
    };
    let table = table_part.replace('"', "").replace('`', "");
    let schema = schema_part.replace('"', "").replace('`', "");
    let qualified = match conn.db_type.as_str() {
        "postgres" => format!("\"{schema}\".\"{table}\""),
        "mysql" | "mariadb" | "clickhouse" => format!("`{table}`"),
        _ => format!("\"{table}\""),
    };
    match action.as_str() {
        "truncate" => {
            if conn.db_type == "sqlite" {
                Ok(format!("DELETE FROM {qualified};"))
            } else if conn.db_type == "postgres" && body.cascade.unwrap_or(false) {
                Ok(format!("TRUNCATE TABLE {qualified} CASCADE;"))
            } else {
                Ok(format!("TRUNCATE TABLE {qualified};"))
            }
        }
        "analyze" => Ok(format!("ANALYZE {qualified};")),
        "vacuum" => {
            if conn.db_type == "postgres" || conn.db_type == "sqlite" {
                Ok(format!("VACUUM {qualified};"))
            } else if conn.db_type == "mysql" || conn.db_type == "mariadb" {
                Ok(format!("OPTIMIZE TABLE {qualified};"))
            } else {
                Err("VACUUM não suportado para este banco.".to_string())
            }
        }
        "reindex" => {
            if conn.db_type == "postgres" {
                Ok(format!("REINDEX TABLE {qualified};"))
            } else if conn.db_type == "sqlite" {
                Ok(format!("REINDEX {qualified};"))
            } else {
                Err("REINDEX não suportado para este banco.".to_string())
            }
        }
        "optimize" => Ok(format!("OPTIMIZE TABLE {qualified};")),
        "check" => Ok(format!("CHECK TABLE {qualified};")),
        other => Err(format!("Ação de manutenção inválida: {other}")),
    }
}

async fn maintenance_preview_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<MaintenancePayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let conn = match resolve_conn(&state, body.connection.clone(), body.connection_id.as_deref()) {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    match build_maintenance_sql(&conn, &body) {
        Ok(sql) => Json(json!({ "sql": sql })).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn maintenance_exec_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<MaintenancePayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let conn = match resolve_conn(&state, body.connection.clone(), body.connection_id.as_deref()) {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    let sql = match build_maintenance_sql(&conn, &body) {
        Ok(s) => s,
        Err(err) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    };
    match db_engine::execute_query(&state.http, &conn, &sql, body.database.as_deref(), Some(100), None)
        .await
    {
        Ok(res) => Json(json!({
            "success": true,
            "executionTime": res.execution_time,
            "message": format!("Operação '{}' concluída com sucesso.", body.action),
            "sql": sql,
            "result": res
        }))
        .into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InventoryPayload {
    connection: Option<DatabaseConnection>,
    connection_id: Option<String>,
    kinds: Option<Vec<String>>,
    containers: Option<Vec<Vec<String>>>,
    term: Option<String>,
}

async fn objects_inventory_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<InventoryPayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let conn = match resolve_conn(&state, body.connection, body.connection_id.as_deref()) {
        Ok(c) => c,
        Err(resp) => return resp.into_response(),
    };
    let db_arg = body
        .containers
        .as_ref()
        .and_then(|cs| cs.first())
        .and_then(|c| c.first())
        .map(String::as_str);
    match db_engine::list_objects(&state.http, &conn, db_arg).await {
        Ok(items) => {
            let objects: Vec<_> = items
                .into_iter()
                .filter(|item| {
                    body.kinds
                        .as_ref()
                        .map(|ks| ks.contains(&item.kind))
                        .unwrap_or(true)
                })
                .filter(|item| {
                    body.term
                        .as_deref()
                        .map(|q| item.name.to_lowercase().contains(&q.to_lowercase()))
                        .unwrap_or(true)
                })
                .collect();
            let default_container = match conn.db_type.as_str() {
                "postgres" => vec!["public"],
                "clickhouse" => vec![if conn.database.is_empty() {
                    "default"
                } else {
                    conn.database.as_str()
                }],
                "sqlite" => vec!["main"],
                _ => vec![conn.database.as_str()],
            };
            Json(json!({
                "objects": objects,
                "details": [],
                "defaultContainer": default_container
            }))
            .into_response()
        }
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

#[derive(Deserialize)]
struct FleetHealthPayload {
    connections: Vec<DatabaseConnection>,
}

async fn admin_fleet_health_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<FleetHealthPayload>,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    let mut results = Vec::with_capacity(body.connections.len());
    for c in body.connections {
        let resolved = resolve_conn(&state, Some(c.clone()), Some(&c.id)).unwrap_or(c.clone());
        match db_engine::test_connection(&state.http, &resolved).await {
            Ok((latency_ms, _)) => {
                let mut item = json!({
                    "connectionId": c.id,
                    "connectionName": c.name,
                    "type": c.db_type,
                    "environment": resolved.environment,
                    "status": if latency_ms > 5000 { "degraded" } else { "healthy" },
                    "latencyMs": latency_ms
                });
                if resolved.db_type == "postgres" {
                    if let Ok(qr) = db_engine::execute_query(
                        &state.http,
                        &resolved,
                        "SELECT pg_size_pretty(pg_database_size(current_database())) AS db_size, pg_database_size(current_database())::bigint AS db_bytes, (SELECT count(*)::int FROM pg_stat_activity WHERE datname = current_database()) AS active_conns",
                        None,
                        Some(1),
                        None,
                    )
                    .await
                    {
                        if let Some(row) = qr.rows.first() {
                            if let Some(sz) = row.get("db_size").and_then(|v| v.as_str()) {
                                item["databaseSize"] = json!(sz);
                            }
                            if let Some(bytes) = row.get("db_bytes").and_then(|v| v.as_i64()) {
                                item["databaseSizeBytes"] = json!(bytes);
                            }
                            if let Some(ac) = row.get("active_conns").and_then(|v| v.as_i64()) {
                                item["activeConnections"] = json!(ac);
                            }
                        }
                    }
                }
                results.push(item);
            }
            Err(err) => results.push(json!({
                "connectionId": c.id,
                "connectionName": c.name,
                "type": c.db_type,
                "environment": resolved.environment,
                "status": "error",
                "latencyMs": 0,
                "error": err
            })),
        }
    }
    Json(json!({ "results": results })).into_response()
}

async fn admin_accounts_get_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    Json(json!({
        "accounts": [{
            "email": state.auth.admin_email,
            "name": state.auth.admin_email,
            "role": "admin",
            "disabled": false,
            "totpEnabled": false,
            "passkeys": 0,
            "source": "env",
            "createdAt": "2026-01-01T00:00:00Z"
        }]
    }))
    .into_response()
}

async fn auth_totp_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(code) = state.auth.extract_user(&headers) {
        return (code, Json(json!({ "error": "Não autenticado" }))).into_response();
    }
    Json(json!({
        "available": false,
        "reason": "A autenticação de dois fatores é gerenciada pelas variáveis de ambiente do servidor (ADMIN_TOTP_SECRET / USER_TOTP_SECRET)."
    }))
    .into_response()
}

async fn cancel_handler() -> impl IntoResponse {
    Json(json!({ "cancelled": true }))
}

async fn disconnect_handler() -> impl IntoResponse {
    Json(json!({ "success": true }))
}

async fn pool_stats_handler() -> impl IntoResponse {
    Json(json!({ "total": 1, "active": 0, "idle": 1, "waiting": 0 }))
}

async fn admin_governance_handler() -> impl IntoResponse {
    Json(json!({ "governance": null }))
}

async fn admin_audit_handler() -> impl IntoResponse {
    Json(json!({ "events": [] }))
}

async fn admin_discovery_handler() -> impl IntoResponse {
    Json(json!({
        "discovery": null,
        "kubernetesDiscovery": null
    }))
}

async fn admin_seed_sources_handler() -> impl IntoResponse {
    Json(json!({ "sources": [] }))
}

pub fn build_router(state: AppState) -> Router {
    let public_dir = state.public_dir.clone();
    let index_file = public_dir.join("index.html");
    Router::new()
        .route("/health", get(health_handler))
        .route("/api/health", get(health_handler))
        .route("/api/ready", get(health_handler))
        .route("/api/auth/me", get(auth_me_handler))
        .route("/api/auth/login", post(auth_login_handler))
        .route("/api/auth/logout", post(auth_logout_handler))
        .route("/api/auth/totp", get(auth_totp_handler).post(auth_totp_handler))
        .route("/api/admin/fleet-health", post(admin_fleet_health_handler))
        .route("/api/admin/accounts", get(admin_accounts_get_handler))
        .route("/api/admin/governance", get(admin_governance_handler))
        .route("/api/admin/audit", get(admin_audit_handler))
        .route("/api/admin/discovery", get(admin_discovery_handler))
        .route("/api/admin/seed-sources", get(admin_seed_sources_handler))
        .route("/api/storage/config", get(storage_config_handler))
        .route("/api/storage", get(storage_all_handler))
        .route("/api/storage/connections", get(list_connections_handler).post(upsert_connection_handler))
        .route("/api/storage/connections/{id}", delete(delete_connection_handler))
        .route("/api/storage/saved-queries", get(list_saved_queries_handler).post(upsert_saved_query_handler))
        .route("/api/storage/saved-queries/{id}", delete(delete_saved_query_handler))
        .route("/api/storage/history", get(list_history_handler).delete(clear_history_handler))
        .route("/api/storage/{collection}", put(storage_put_collection_handler))
        .route("/api/connections/managed", get(connections_managed_handler))
        .route("/api/connections/policy", get(connections_policy_handler))
        .route("/api/agent/config", get(agent_config_handler))
        .route("/api/db/health", get(health_handler).post(db_health_post_handler))
        .route("/api/db/provider-meta", post(provider_meta_handler))
        .route("/api/db/test-connection", post(test_connection_handler))
        .route("/api/db/query", post(query_handler))
        .route("/api/db/cancel", post(cancel_handler))
        .route("/api/db/disconnect", post(disconnect_handler))
        .route("/api/db/pool-stats", get(pool_stats_handler).post(pool_stats_handler))
        .route("/api/db/objects/containers", post(objects_containers_handler))
        .route("/api/db/objects/counts", post(objects_counts_handler))
        .route("/api/db/objects/inventory", post(objects_inventory_handler))
        .route("/api/db/objects/search", post(objects_inventory_handler))
        .route("/api/db/objects/list", post(objects_list_handler))
        .route("/api/db/objects/describe", post(objects_describe_handler))
        .route("/api/db/objects/source", post(objects_source_handler))
        .route("/api/db/keys/scan", post(redis_scan_handler))
        .route("/api/db/monitoring", post(monitoring_handler))
        .route("/api/db/maintenance/preview", post(maintenance_preview_handler))
        .route("/api/db/maintenance", post(maintenance_exec_handler))
        .fallback_service(
            ServeDir::new(&public_dir).not_found_service(ServeFile::new(index_file)),
        )
        .layer(CompressionLayer::new())
        .layer(CorsLayer::permissive())
        .with_state(state)
}
