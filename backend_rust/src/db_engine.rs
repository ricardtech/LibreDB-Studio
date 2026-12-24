use std::collections::HashMap;
use std::time::Instant;

use mysql_async::prelude::Queryable;
use serde_json::{Map, Value};
use tokio_postgres::types::Type;

use crate::models::{
    ColumnSchema, ContainerItem, DatabaseConnection, DatabaseObject, QueryColumn, QueryResult,
    RedisKeyInfo,
};

const DEFAULT_ROW_LIMIT: usize = 500;

fn is_read_query(sql: &str) -> bool {
    let trimmed = sql.trim_start().to_uppercase();
    trimmed.starts_with("SELECT")
        || trimmed.starts_with("WITH")
        || trimmed.starts_with("SHOW")
        || trimmed.starts_with("DESCRIBE")
        || trimmed.starts_with("DESC ")
        || trimmed.starts_with("EXPLAIN")
        || trimmed.starts_with("PRAGMA")
}

fn pg_build_config(
    conn: &DatabaseConnection,
    db_override: Option<&str>,
) -> Result<tokio_postgres::Config, String> {
    if let Some(cs) = conn
        .connection_string
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let mut cfg: tokio_postgres::Config = cs
            .parse()
            .map_err(|e| format!("PostgreSQL erro de configuração: {e}"))?;
        if let Some(db) = db_override.map(str::trim).filter(|s| !s.is_empty()) {
            cfg.dbname(db);
        }
        return Ok(cfg);
    }
    let port = if conn.port == 0 { 5432 } else { conn.port };
    let db = db_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(if conn.database.is_empty() {
            "postgres"
        } else {
            &conn.database
        });
    let host = if conn.host.trim().is_empty() {
        "localhost"
    } else {
        conn.host.trim()
    };
    let mut cfg = tokio_postgres::Config::new();
    cfg.host(host);
    cfg.port(port);
    if !conn.username.is_empty() {
        cfg.user(&conn.username);
    }
    if !conn.password.is_empty() {
        cfg.password(&conn.password);
    }
    cfg.dbname(db);
    Ok(cfg)
}

async fn pg_connect(
    conn: &DatabaseConnection,
    db_override: Option<&str>,
) -> Result<tokio_postgres::Client, String> {
    let cfg = pg_build_config(conn, db_override)?;
    let (client, connection) = cfg
        .connect(tokio_postgres::NoTls)
        .await
        .map_err(|e| {
            if let Some(db_err) = e.as_db_error() {
                format!("PostgreSQL erro ({}): {}", db_err.code().code(), db_err.message())
            } else {
                format!("PostgreSQL erro de conexão: {e}")
            }
        })?;
    tokio::spawn(async move {
        if let Err(e) = connection.await {
            tracing::warn!("PostgreSQL connection task ended: {e}");
        }
    });
    Ok(client)
}

fn pg_cell_to_json(row: &tokio_postgres::Row, idx: usize) -> Value {
    let col_type = row.columns()[idx].type_();
    match *col_type {
        Type::BOOL => row
            .try_get::<_, Option<bool>>(idx)
            .ok()
            .flatten()
            .map(Value::Bool)
            .unwrap_or(Value::Null),
        Type::INT2 => row
            .try_get::<_, Option<i16>>(idx)
            .ok()
            .flatten()
            .map(|v| Value::Number(v.into()))
            .unwrap_or(Value::Null),
        Type::INT4 => row
            .try_get::<_, Option<i32>>(idx)
            .ok()
            .flatten()
            .map(|v| Value::Number(v.into()))
            .unwrap_or(Value::Null),
        Type::INT8 | Type::OID => row
            .try_get::<_, Option<i64>>(idx)
            .ok()
            .flatten()
            .map(|v| Value::Number(v.into()))
            .unwrap_or(Value::Null),
        Type::FLOAT4 => row
            .try_get::<_, Option<f32>>(idx)
            .ok()
            .flatten()
            .and_then(|v| serde_json::Number::from_f64(v as f64))
            .map(Value::Number)
            .unwrap_or(Value::Null),
        Type::FLOAT8 => row
            .try_get::<_, Option<f64>>(idx)
            .ok()
            .flatten()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        Type::JSON | Type::JSONB => row
            .try_get::<_, Option<Value>>(idx)
            .ok()
            .flatten()
            .unwrap_or(Value::Null),
        Type::UUID => row
            .try_get::<_, Option<uuid::Uuid>>(idx)
            .ok()
            .flatten()
            .map(|u| Value::String(u.to_string()))
            .unwrap_or(Value::Null),
        _ => {
            if let Ok(Some(s)) = row.try_get::<_, Option<String>>(idx) {
                Value::String(s)
            } else if let Ok(Some(n)) = row.try_get::<_, Option<i64>>(idx) {
                Value::Number(n.into())
            } else if let Ok(Some(f)) = row.try_get::<_, Option<f64>>(idx) {
                serde_json::Number::from_f64(f)
                    .map(Value::Number)
                    .unwrap_or(Value::Null)
            } else if let Ok(Some(b)) = row.try_get::<_, Option<bool>>(idx) {
                Value::Bool(b)
            } else {
                Value::Null
            }
        }
    }
}

fn mysql_url(conn: &DatabaseConnection, db_override: Option<&str>) -> String {
    if let Some(cs) = conn.connection_string.as_deref().filter(|s| !s.trim().is_empty()) {
        return cs.trim().to_string();
    }
    let port = if conn.port == 0 { 3306 } else { conn.port };
    let host = if conn.host.is_empty() { "localhost" } else { &conn.host };
    let db = db_override
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&conn.database);
    format!(
        "mysql://{}:{}@{}:{}/{}",
        conn.username, conn.password, host, port, db
    )
}

fn clickhouse_base_url(conn: &DatabaseConnection) -> String {
    if let Some(cs) = conn.connection_string.as_deref().filter(|s| !s.trim().is_empty()) {
        return cs.trim().trim_end_matches('/').to_string();
    }
    let port = if conn.port == 0 { 8123 } else { conn.port };
    let host = if conn.host.is_empty() { "localhost" } else { &conn.host };
    let scheme = if conn.ssl || port == 8443 || port == 443 {
        "https"
    } else {
        "http"
    };
    format!("{scheme}://{host}:{port}")
}

fn redis_url(conn: &DatabaseConnection) -> String {
    if let Some(cs) = conn.connection_string.as_deref().filter(|s| !s.trim().is_empty()) {
        return cs.trim().to_string();
    }
    let port = if conn.port == 0 { 6379 } else { conn.port };
    let host = if conn.host.is_empty() { "localhost" } else { &conn.host };
    let db = if conn.database.is_empty() { "0" } else { &conn.database };
    if conn.password.is_empty() {
        format!("redis://{host}:{port}/{db}")
    } else if conn.username.is_empty() {
        format!("redis://:{}@{host}:{port}/{db}", conn.password)
    } else {
        format!("redis://{}:{}@{host}:{port}/{db}", conn.username, conn.password)
    }
}

pub async fn test_connection(
    http: &reqwest::Client,
    conn: &DatabaseConnection,
) -> Result<(u64, String), String> {
    let start = Instant::now();
    match conn.db_type.as_str() {
        "postgres" => {
            let client = pg_connect(conn, None).await?;
            let row = client
                .query_one("SELECT version()", &[])
                .await
                .map_err(|e| format!("PostgreSQL erro: {e}"))?;
            let ver: String = row.try_get(0).unwrap_or_else(|_| "PostgreSQL".to_string());
            Ok((start.elapsed().as_millis() as u64, ver))
        }
        "mysql" | "mariadb" => {
            let url = mysql_url(conn, None);
            let pool = mysql_async::Pool::new(url.as_str());
            let mut c = pool
                .get_conn()
                .await
                .map_err(|e| format!("MySQL erro de conexão: {e}"))?;
            let ver: Option<String> = c
                .query_first("SELECT VERSION()")
                .await
                .map_err(|e| format!("MySQL erro: {e}"))?;
            drop(c);
            let _ = pool.disconnect().await;
            Ok((
                start.elapsed().as_millis() as u64,
                ver.unwrap_or_else(|| "MySQL".to_string()),
            ))
        }
        "sqlite" => {
            let path = conn
                .connection_string
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&conn.database)
                .to_string();
            let ver = tokio::task::spawn_blocking(move || -> Result<String, String> {
                let c = rusqlite::Connection::open(&path).map_err(|e| e.to_string())?;
                c.query_row("SELECT sqlite_version()", [], |r| r.get(0))
                    .map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| e.to_string())??;
            Ok((start.elapsed().as_millis() as u64, format!("SQLite {ver}")))
        }
        "clickhouse" => {
            let base = clickhouse_base_url(conn);
            let mut req = http.post(base).body("SELECT version() FORMAT TabSeparated");
            if !conn.username.is_empty() {
                req = req.basic_auth(
                    &conn.username,
                    if conn.password.is_empty() {
                        None
                    } else {
                        Some(&conn.password)
                    },
                );
            }
            let resp = req.send().await.map_err(|e| format!("ClickHouse erro: {e}"))?;
            if !resp.status().is_success() {
                let txt = resp.text().await.unwrap_or_default();
                return Err(format!("ClickHouse erro: {txt}"));
            }
            let ver = resp.text().await.unwrap_or_default().trim().to_string();
            Ok((
                start.elapsed().as_millis() as u64,
                format!("ClickHouse {ver}"),
            ))
        }
        "redis" => {
            let url = redis_url(conn);
            let client =
                redis::Client::open(url.as_str()).map_err(|e| format!("Redis erro: {e}"))?;
            let mut con = client
                .get_multiplexed_async_connection()
                .await
                .map_err(|e| format!("Redis erro de conexão: {e}"))?;
            let pong: String = redis::cmd("PING")
                .query_async(&mut con)
                .await
                .map_err(|e| format!("Redis PING erro: {e}"))?;
            Ok((start.elapsed().as_millis() as u64, format!("Redis ({pong})")))
        }
        other => Err(format!("Tipo de banco não suportado ainda: {other}")),
    }
}

pub async fn execute_query(
    http: &reqwest::Client,
    conn: &DatabaseConnection,
    sql: &str,
    database: Option<&str>,
    limit: Option<usize>,
    explain_mode: Option<&str>,
) -> Result<QueryResult, String> {
    let mut res = execute_query_inner(http, conn, sql, database, limit, explain_mode).await?;
    res.fields = res.columns.iter().map(|c| c.name.clone()).collect();
    res.column_types = res
        .columns
        .iter()
        .map(|c| (c.name.clone(), c.col_type.clone()))
        .collect();
    res.execution_time = res.execution_time_ms;
    Ok(res)
}

async fn execute_query_inner(
    http: &reqwest::Client,
    conn: &DatabaseConnection,
    sql: &str,
    database: Option<&str>,
    limit: Option<usize>,
    explain_mode: Option<&str>,
) -> Result<QueryResult, String> {
    let start = Instant::now();
    let max_rows = limit.unwrap_or(DEFAULT_ROW_LIMIT).clamp(1, 5000);
    let trimmed = sql.trim().trim_end_matches(';').trim();
    if trimmed.is_empty() {
        return Err("Comando SQL vazio".to_string());
    }

    if conn.read_only && !is_read_query(trimmed) && explain_mode.is_none() {
        return Err("Conexão em modo somente leitura (Read-Only): apenas SELECT/SHOW/EXPLAIN são permitidos.".to_string());
    }

    let effective_sql = match explain_mode {
        Some("analyze") if conn.db_type == "postgres" => format!("EXPLAIN ANALYZE {trimmed}"),
        Some(_) => format!("EXPLAIN {trimmed}"),
        None => trimmed.to_string(),
    };

    match conn.db_type.as_str() {
        "postgres" => {
            let client = pg_connect(conn, database).await?;
            if is_read_query(&effective_sql) {
                let rows_raw = client
                    .query(&effective_sql, &[])
                    .await
                    .map_err(|e| format!("PostgreSQL erro: {e}"))?;
                let truncated = rows_raw.len() > max_rows;
                let cols: Vec<QueryColumn> = rows_raw
                    .first()
                    .map(|r| {
                        r.columns()
                            .iter()
                            .map(|c| QueryColumn {
                                name: c.name().to_string(),
                                col_type: c.type_().name().to_string(),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let mut rows = Vec::with_capacity(rows_raw.len().min(max_rows));
                for r in rows_raw.into_iter().take(max_rows) {
                    let mut map = Map::new();
                    for (idx, col) in r.columns().iter().enumerate() {
                        map.insert(col.name().to_string(), pg_cell_to_json(&r, idx));
                    }
                    rows.push(map);
                }
                let row_count = rows.len();
                Ok(QueryResult {
                    columns: cols,
                    rows,
                    row_count,
                    affected_rows: 0,
                    execution_time_ms: start.elapsed().as_millis() as u64,
                    truncated,
                    notice: None,
                    ..Default::default()
                })
            } else {
                let affected = client
                    .execute(&effective_sql, &[])
                    .await
                    .map_err(|e| format!("PostgreSQL erro: {e}"))?;
                Ok(QueryResult {
                    columns: Vec::new(),
                    rows: Vec::new(),
                    row_count: 0,
                    affected_rows: affected,
                    execution_time_ms: start.elapsed().as_millis() as u64,
                    truncated: false,
                    notice: Some(format!("{affected} linha(s) afetada(s).")),
                    ..Default::default()
                })
            }
        }
        "mysql" | "mariadb" => {
            let url = mysql_url(conn, database);
            let pool = mysql_async::Pool::new(url.as_str());
            let mut c = pool
                .get_conn()
                .await
                .map_err(|e| format!("MySQL erro de conexão: {e}"))?;
            if is_read_query(&effective_sql) {
                let raw_rows: Vec<mysql_async::Row> = c
                    .query(&effective_sql)
                    .await
                    .map_err(|e| format!("MySQL erro: {e}"))?;
                let truncated = raw_rows.len() > max_rows;
                let cols: Vec<QueryColumn> = raw_rows
                    .first()
                    .map(|r| {
                        r.columns_ref()
                            .iter()
                            .map(|col| QueryColumn {
                                name: col.name_str().to_string(),
                                col_type: format!("{:?}", col.column_type()),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let mut rows = Vec::with_capacity(raw_rows.len().min(max_rows));
                for r in raw_rows.into_iter().take(max_rows) {
                    let mut map = Map::new();
                    for (idx, col) in r.columns_ref().iter().enumerate() {
                        let val = match r.as_ref(idx) {
                            Some(mysql_async::Value::NULL) | None => Value::Null,
                            Some(mysql_async::Value::Int(i)) => Value::Number((*i).into()),
                            Some(mysql_async::Value::UInt(u)) => Value::Number((*u).into()),
                            Some(mysql_async::Value::Float(f)) => serde_json::Number::from_f64(*f as f64)
                                .map(Value::Number)
                                .unwrap_or(Value::Null),
                            Some(mysql_async::Value::Double(d)) => serde_json::Number::from_f64(*d)
                                .map(Value::Number)
                                .unwrap_or(Value::Null),
                            Some(mysql_async::Value::Bytes(b)) => {
                                Value::String(String::from_utf8_lossy(b).to_string())
                            }
                            Some(other) => Value::String(format!("{other:?}")),
                        };
                        map.insert(col.name_str().to_string(), val);
                    }
                    rows.push(map);
                }
                drop(c);
                let _ = pool.disconnect().await;
                let row_count = rows.len();
                Ok(QueryResult {
                    columns: cols,
                    rows,
                    row_count,
                    affected_rows: 0,
                    execution_time_ms: start.elapsed().as_millis() as u64,
                    truncated,
                    notice: None,
                    ..Default::default()
                })
            } else {
                c.query_drop(&effective_sql)
                    .await
                    .map_err(|e| format!("MySQL erro: {e}"))?;
                let affected = c.affected_rows();
                drop(c);
                let _ = pool.disconnect().await;
                Ok(QueryResult {
                    columns: Vec::new(),
                    rows: Vec::new(),
                    row_count: 0,
                    affected_rows: affected,
                    execution_time_ms: start.elapsed().as_millis() as u64,
                    truncated: false,
                    notice: Some(format!("{affected} linha(s) afetada(s).")),
                    ..Default::default()
                })
            }
        }
        "sqlite" => {
            let path = conn
                .connection_string
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&conn.database)
                .to_string();
            let sql_owned = effective_sql.clone();
            let is_read = is_read_query(&sql_owned);
            let res = tokio::task::spawn_blocking(move || -> Result<QueryResult, String> {
                let c = rusqlite::Connection::open(&path).map_err(|e| e.to_string())?;
                if is_read {
                    let mut stmt = c.prepare(&sql_owned).map_err(|e| e.to_string())?;
                    let cols: Vec<QueryColumn> = stmt
                        .column_names()
                        .map(|n| QueryColumn {
                            name: n.to_string(),
                            col_type: "text".to_string(),
                        })
                        .collect();
                    let col_names: Vec<String> = cols.iter().map(|c| c.name.clone()).collect();
                    let mut rows_iter = stmt.query([]).map_err(|e| e.to_string())?;
                    let mut rows = Vec::new();
                    let mut truncated = false;
                    while let Some(r) = rows_iter.next().map_err(|e| e.to_string())? {
                        if rows.len() >= max_rows {
                            truncated = true;
                            break;
                        }
                        let mut map = Map::new();
                        for (idx, name) in col_names.iter().enumerate() {
                            let val = match r.get_ref(idx) {
                                Ok(rusqlite::types::ValueRef::Null) => Value::Null,
                                Ok(rusqlite::types::ValueRef::Integer(i)) => Value::Number(i.into()),
                                Ok(rusqlite::types::ValueRef::Real(f)) => {
                                    serde_json::Number::from_f64(f)
                                        .map(Value::Number)
                                        .unwrap_or(Value::Null)
                                }
                                Ok(rusqlite::types::ValueRef::Text(t)) => {
                                    Value::String(String::from_utf8_lossy(t).to_string())
                                }
                                Ok(rusqlite::types::ValueRef::Blob(b)) => {
                                    Value::String(format!("<blob {} bytes>", b.len()))
                                }
                                Err(_) => Value::Null,
                            };
                            map.insert(name.clone(), val);
                        }
                        rows.push(map);
                    }
                    let row_count = rows.len();
                    Ok(QueryResult {
                        columns: cols,
                        rows,
                        row_count,
                        affected_rows: 0,
                        execution_time_ms: 0,
                        truncated,
                        notice: None,
                        ..Default::default()
                    })
                } else {
                    let affected = c.execute(&sql_owned, []).map_err(|e| e.to_string())? as u64;
                    Ok(QueryResult {
                        columns: Vec::new(),
                        rows: Vec::new(),
                        row_count: 0,
                        affected_rows: affected,
                        execution_time_ms: 0,
                        truncated: false,
                        notice: Some(format!("{affected} linha(s) afetada(s).")),
                        ..Default::default()
                    })
                }
            })
            .await
            .map_err(|e| e.to_string())??;
            Ok(QueryResult {
                execution_time_ms: start.elapsed().as_millis() as u64,
                ..res
            })
        }
        "clickhouse" => {
            let base = clickhouse_base_url(conn);
            let db = database
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(if conn.database.is_empty() {
                    "default"
                } else {
                    &conn.database
                });
            let query_body = if is_read_query(&effective_sql) && !effective_sql.to_uppercase().contains("FORMAT ") {
                format!("{effective_sql} FORMAT JSON")
            } else {
                effective_sql.clone()
            };
            let mut req = http
                .post(format!("{base}/?database={db}"))
                .body(query_body);
            if !conn.username.is_empty() {
                req = req.basic_auth(
                    &conn.username,
                    if conn.password.is_empty() {
                        None
                    } else {
                        Some(&conn.password)
                    },
                );
            }
            let resp = req.send().await.map_err(|e| format!("ClickHouse erro: {e}"))?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(format!("ClickHouse erro ({status}): {text}"));
            }
            if let Ok(json) = serde_json::from_str::<Value>(&text) {
                let columns: Vec<QueryColumn> = json
                    .get("meta")
                    .and_then(|m| m.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|c| {
                                Some(QueryColumn {
                                    name: c.get("name")?.as_str()?.to_string(),
                                    col_type: c
                                        .get("type")
                                        .and_then(|t| t.as_str())
                                        .unwrap_or("String")
                                        .to_string(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let all_rows = json
                    .get("data")
                    .and_then(|d| d.as_array())
                    .cloned()
                    .unwrap_or_default();
                let truncated = all_rows.len() > max_rows;
                let rows: Vec<Map<String, Value>> = all_rows
                    .into_iter()
                    .take(max_rows)
                    .filter_map(|v| v.as_object().cloned())
                    .collect();
                let row_count = rows.len();
                Ok(QueryResult {
                    columns,
                    rows,
                    row_count,
                    affected_rows: 0,
                    execution_time_ms: start.elapsed().as_millis() as u64,
                    truncated,
                    notice: None,
                    ..Default::default()
                })
            } else {
                Ok(QueryResult {
                    columns: vec![QueryColumn {
                        name: "resultado".to_string(),
                        col_type: "String".to_string(),
                    }],
                    rows: if text.trim().is_empty() {
                        Vec::new()
                    } else {
                        let mut m = Map::new();
                        m.insert("resultado".to_string(), Value::String(text));
                        vec![m]
                    },
                    row_count: 1,
                    affected_rows: 0,
                    execution_time_ms: start.elapsed().as_millis() as u64,
                    truncated: false,
                    notice: Some("Comando executado no ClickHouse.".to_string()),
                    ..Default::default()
                })
            }
        }
        "redis" => {
            let url = redis_url(conn);
            let client =
                redis::Client::open(url.as_str()).map_err(|e| format!("Redis erro: {e}"))?;
            let mut con = client
                .get_multiplexed_async_connection()
                .await
                .map_err(|e| format!("Redis erro: {e}"))?;
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            let cmd_name = parts.first().copied().unwrap_or("PING");
            let mut cmd = redis::cmd(cmd_name);
            for arg in parts.iter().skip(1) {
                cmd.arg(*arg);
            }
            let val: redis::Value = cmd
                .query_async(&mut con)
                .await
                .map_err(|e| format!("Redis erro: {e}"))?;
            let rendered = format!("{val:?}");
            let mut map = Map::new();
            map.insert("comando".to_string(), Value::String(trimmed.to_string()));
            map.insert("resposta".to_string(), Value::String(rendered));
            Ok(QueryResult {
                columns: vec![
                    QueryColumn {
                        name: "comando".to_string(),
                        col_type: "string".to_string(),
                    },
                    QueryColumn {
                        name: "resposta".to_string(),
                        col_type: "string".to_string(),
                    },
                ],
                rows: vec![map],
                row_count: 1,
                affected_rows: 0,
                execution_time_ms: start.elapsed().as_millis() as u64,
                truncated: false,
                notice: None,
                ..Default::default()
            })
        }
        other => Err(format!("Driver não suportado: {other}")),
    }
}

pub async fn list_containers(
    http: &reqwest::Client,
    conn: &DatabaseConnection,
) -> Result<Vec<ContainerItem>, String> {
    match conn.db_type.as_str() {
        "postgres" => {
            let res = execute_query(
                http,
                conn,
                "SELECT schema_name AS name FROM information_schema.schemata WHERE schema_name NOT IN ('pg_catalog', 'information_schema') AND schema_name NOT LIKE 'pg_toast%' ORDER BY (schema_name = 'public') DESC, schema_name",
                None,
                Some(500),
                None,
            )
            .await?;
            Ok(res
                .rows
                .into_iter()
                .filter_map(|r| {
                    let name = r.get("name")?.as_str()?.to_string();
                    Some(ContainerItem {
                        path: vec![name.clone()],
                        is_session_default: if name == "public" { Some(true) } else { None },
                        name,
                        level: 0,
                    })
                })
                .collect())
        }
        "mysql" | "mariadb" => {
            let db = if conn.database.is_empty() { "mysql" } else { &conn.database };
            Ok(vec![ContainerItem {
                path: vec![db.to_string()],
                name: db.to_string(),
                level: 0,
                is_session_default: Some(true),
            }])
        }
        "sqlite" => Ok(vec![ContainerItem {
            path: vec!["main".to_string()],
            name: "main".to_string(),
            level: 0,
            is_session_default: Some(true),
        }]),
        "clickhouse" => {
            let res = execute_query(
                http,
                conn,
                "SELECT name FROM system.databases WHERE name NOT IN ('system', 'INFORMATION_SCHEMA', 'information_schema') ORDER BY (name = 'default') DESC, name",
                None,
                Some(500),
                None,
            )
            .await?;
            let default_db = if conn.database.trim().is_empty() {
                "default"
            } else {
                conn.database.trim()
            };
            let list: Vec<ContainerItem> = res
                .rows
                .into_iter()
                .filter_map(|r| {
                    let name = r.get("name")?.as_str()?.to_string();
                    Some(ContainerItem {
                        path: vec![name.clone()],
                        is_session_default: if name == default_db { Some(true) } else { None },
                        name,
                        level: 0,
                    })
                })
                .collect();
            if list.is_empty() {
                Ok(vec![ContainerItem {
                    path: vec!["default".to_string()],
                    name: "default".to_string(),
                    level: 0,
                    is_session_default: Some(true),
                }])
            } else {
                Ok(list)
            }
        }
        "redis" => Ok(Vec::new()),
        other => Err(format!("Tipo não suportado: {other}")),
    }
}

pub async fn list_objects(
    http: &reqwest::Client,
    conn: &DatabaseConnection,
    database: Option<&str>,
) -> Result<Vec<DatabaseObject>, String> {
    match conn.db_type.as_str() {
        "postgres" => {
            let schema_filter = database
                .filter(|s| !s.trim().is_empty())
                .map(|s| format!("AND t.table_schema = '{}'", s.replace('\'', "")))
                .unwrap_or_default();
            let sql = format!(
                "SELECT t.table_schema, t.table_name, t.table_type,
                        COALESCE(s.n_live_tup, GREATEST(c.reltuples::bigint, 0))::bigint AS row_count,
                        COALESCE(pg_total_relation_size(c.oid), 0)::bigint AS size_bytes
                 FROM information_schema.tables t
                 LEFT JOIN pg_namespace n ON n.nspname = t.table_schema
                 LEFT JOIN pg_class c ON c.relnamespace = n.oid AND c.relname = t.table_name
                 LEFT JOIN pg_stat_user_tables s ON s.relid = c.oid
                 WHERE t.table_schema NOT IN ('pg_catalog', 'information_schema') {schema_filter}
                 ORDER BY t.table_schema, t.table_name"
            );
            let res = execute_query(http, conn, &sql, None, Some(2000), None).await?;
            Ok(res
                .rows
                .into_iter()
                .map(|r| {
                    let kind = match r.get("table_type").and_then(|v| v.as_str()) {
                        Some("VIEW") => "view",
                        _ => "table",
                    };
                    let schema = r
                        .get("table_schema")
                        .and_then(|v| v.as_str())
                        .unwrap_or("public")
                        .to_string();
                    let name = r
                        .get("table_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    DatabaseObject {
                        path: vec![schema.clone(), name.clone()],
                        name,
                        schema: Some(schema),
                        kind: kind.to_string(),
                        row_count: r.get("row_count").and_then(|v| v.as_i64()),
                        size_bytes: r.get("size_bytes").and_then(|v| v.as_i64()),
                    }
                })
                .collect())
        }
        "mysql" | "mariadb" => {
            let res = execute_query(
                http,
                conn,
                "SELECT TABLE_SCHEMA, TABLE_NAME, TABLE_TYPE, TABLE_ROWS, DATA_LENGTH FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() ORDER BY TABLE_NAME",
                database,
                Some(2000),
                None,
            )
            .await?;
            Ok(res
                .rows
                .into_iter()
                .map(|r| {
                    let kind = match r.get("TABLE_TYPE").and_then(|v| v.as_str()) {
                        Some("VIEW") => "view",
                        _ => "table",
                    };
                    let schema = r
                        .get("TABLE_SCHEMA")
                        .and_then(|v| v.as_str())
                        .unwrap_or("mysql")
                        .to_string();
                    let name = r
                        .get("TABLE_NAME")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    DatabaseObject {
                        path: vec![schema.clone(), name.clone()],
                        name,
                        schema: Some(schema),
                        kind: kind.to_string(),
                        row_count: r.get("TABLE_ROWS").and_then(|v| v.as_i64()),
                        size_bytes: r.get("DATA_LENGTH").and_then(|v| v.as_i64()),
                    }
                })
                .collect())
        }
        "sqlite" => {
            let res = execute_query(
                http,
                conn,
                "SELECT name, type FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' ORDER BY type, name",
                database,
                Some(2000),
                None,
            )
            .await?;
            Ok(res
                .rows
                .into_iter()
                .map(|r| {
                    let name = r
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    DatabaseObject {
                        path: vec!["main".to_string(), name.clone()],
                        name,
                        schema: Some("main".to_string()),
                        kind: r
                            .get("type")
                            .and_then(|v| v.as_str())
                            .unwrap_or("table")
                            .to_string(),
                        row_count: None,
                        size_bytes: None,
                    }
                })
                .collect())
        }
        "clickhouse" => {
            let db_filter = database
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let sql = if let Some(db) = db_filter {
                let safe_db = db.replace('\'', "");
                format!(
                    "SELECT database, name, engine, total_rows, total_bytes FROM system.tables WHERE database = '{safe_db}' ORDER BY name"
                )
            } else {
                "SELECT database, name, engine, total_rows, total_bytes FROM system.tables WHERE database NOT IN ('system', 'INFORMATION_SCHEMA', 'information_schema') ORDER BY database, name".to_string()
            };
            let res = execute_query(http, conn, &sql, db_filter, Some(2000), None).await?;
            Ok(res
                .rows
                .into_iter()
                .map(|r| {
                    let engine = r
                        .get("engine")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let kind = if engine.contains("View") { "view" } else { "table" };
                    let schema = r
                        .get("database")
                        .and_then(|v| v.as_str())
                        .unwrap_or("default")
                        .to_string();
                    let name = r
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    DatabaseObject {
                        path: vec![schema.clone(), name.clone()],
                        name,
                        schema: Some(schema),
                        kind: kind.to_string(),
                        row_count: r
                            .get("total_rows")
                            .and_then(|v| v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_i64())),
                        size_bytes: r
                            .get("total_bytes")
                            .and_then(|v| v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_i64())),
                    }
                })
                .collect())
        }
        "redis" => Ok(Vec::new()),
        other => Err(format!("Tipo não suportado: {other}")),
    }
}

pub async fn describe_object(
    http: &reqwest::Client,
    conn: &DatabaseConnection,
    table: &str,
    schema: Option<&str>,
    database: Option<&str>,
) -> Result<Vec<ColumnSchema>, String> {
    let safe_table = table.replace('\'', "");
    let safe_schema = schema.unwrap_or("public").replace('\'', "");
    match conn.db_type.as_str() {
        "postgres" => {
            let sql = format!(
                "SELECT c.column_name, c.data_type, c.is_nullable, c.column_default,
                 EXISTS (
                    SELECT 1 FROM information_schema.table_constraints tc
                    JOIN information_schema.key_column_usage kcu
                      ON tc.constraint_name = kcu.constraint_name AND tc.table_schema = kcu.table_schema
                    WHERE tc.constraint_type = 'PRIMARY KEY'
                      AND tc.table_schema = c.table_schema
                      AND tc.table_name = c.table_name
                      AND kcu.column_name = c.column_name
                 ) AS is_pk
                 FROM information_schema.columns c
                 WHERE c.table_schema = '{safe_schema}' AND c.table_name = '{safe_table}'
                 ORDER BY c.ordinal_position"
            );
            let res = execute_query(http, conn, &sql, database, Some(500), None).await?;
            Ok(res
                .rows
                .into_iter()
                .map(|r| ColumnSchema {
                    name: r
                        .get("column_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    data_type: r
                        .get("data_type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("text")
                        .to_string(),
                    nullable: r.get("is_nullable").and_then(|v| v.as_str()) == Some("YES"),
                    is_primary_key: r.get("is_pk").and_then(|v| v.as_bool()).unwrap_or(false),
                    default_value: r
                        .get("column_default")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                })
                .collect())
        }
        "mysql" | "mariadb" => {
            let sql = format!(
                "SELECT COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, COLUMN_KEY, COLUMN_DEFAULT
                 FROM information_schema.COLUMNS
                 WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = '{safe_table}'
                 ORDER BY ORDINAL_POSITION"
            );
            let res = execute_query(http, conn, &sql, database, Some(500), None).await?;
            Ok(res
                .rows
                .into_iter()
                .map(|r| ColumnSchema {
                    name: r
                        .get("COLUMN_NAME")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    data_type: r
                        .get("COLUMN_TYPE")
                        .and_then(|v| v.as_str())
                        .unwrap_or("varchar")
                        .to_string(),
                    nullable: r.get("IS_NULLABLE").and_then(|v| v.as_str()) == Some("YES"),
                    is_primary_key: r.get("COLUMN_KEY").and_then(|v| v.as_str()) == Some("PRI"),
                    default_value: r
                        .get("COLUMN_DEFAULT")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                })
                .collect())
        }
        "sqlite" => {
            let sql = format!("PRAGMA table_info(\"{}\")", safe_table.replace('"', ""));
            let res = execute_query(http, conn, &sql, database, Some(500), None).await?;
            Ok(res
                .rows
                .into_iter()
                .map(|r| ColumnSchema {
                    name: r
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    data_type: r
                        .get("type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("TEXT")
                        .to_string(),
                    nullable: r.get("notnull").and_then(|v| v.as_i64()).unwrap_or(0) == 0,
                    is_primary_key: r.get("pk").and_then(|v| v.as_i64()).unwrap_or(0) > 0,
                    default_value: r
                        .get("dflt_value")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                })
                .collect())
        }
        "clickhouse" => {
            let db = database
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(if conn.database.is_empty() {
                    "default"
                } else {
                    &conn.database
                })
                .replace('\'', "");
            let sql = format!(
                "SELECT name, type, is_in_primary_key, default_expression FROM system.columns WHERE database = '{db}' AND table = '{safe_table}' ORDER BY position"
            );
            let res = execute_query(http, conn, &sql, Some(&db), Some(500), None).await?;
            Ok(res
                .rows
                .into_iter()
                .map(|r| {
                    let dtype = r
                        .get("type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("String")
                        .to_string();
                    ColumnSchema {
                        name: r
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string(),
                        nullable: dtype.starts_with("Nullable("),
                        data_type: dtype,
                        is_primary_key: r.get("is_in_primary_key").and_then(|v| v.as_u64()).unwrap_or(0) == 1,
                        default_value: r
                            .get("default_expression")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty())
                            .map(ToString::to_string),
                    }
                })
                .collect())
        }
        _ => Ok(Vec::new()),
    }
}

pub async fn get_object_source(
    http: &reqwest::Client,
    conn: &DatabaseConnection,
    table: &str,
    schema: Option<&str>,
    database: Option<&str>,
) -> Result<String, String> {
    let safe_table = table.replace('\'', "").replace('"', "");
    let safe_schema = schema.unwrap_or("public").replace('\'', "").replace('"', "");
    match conn.db_type.as_str() {
        "sqlite" => {
            let sql = format!("SELECT sql FROM sqlite_master WHERE name = '{safe_table}' LIMIT 1");
            let res = execute_query(http, conn, &sql, database, Some(1), None).await?;
            Ok(res
                .rows
                .first()
                .and_then(|r| r.get("sql"))
                .and_then(|v| v.as_str())
                .unwrap_or("-- DDL indisponível")
                .to_string())
        }
        "mysql" | "mariadb" => {
            let sql = format!("SHOW CREATE TABLE `{safe_table}`");
            let res = execute_query(http, conn, &sql, database, Some(1), None).await?;
            let ddl = res
                .rows
                .first()
                .and_then(|r| r.get("Create Table").or_else(|| r.get("Create View")))
                .and_then(|v| v.as_str())
                .unwrap_or("-- DDL indisponível");
            Ok(ddl.to_string())
        }
        "clickhouse" => {
            let db = database
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(if conn.database.is_empty() {
                    "default"
                } else {
                    &conn.database
                })
                .replace('\'', "");
            let sql = format!("SHOW CREATE TABLE `{db}`.`{safe_table}`");
            let res = execute_query(http, conn, &sql, Some(&db), Some(1), None).await?;
            let ddl = res
                .rows
                .first()
                .and_then(|r| r.get("statement"))
                .and_then(|v| v.as_str())
                .unwrap_or("-- DDL indisponível");
            Ok(ddl.to_string())
        }
        "postgres" => {
            let cols = describe_object(http, conn, &safe_table, Some(&safe_schema), database).await?;
            let mut lines = Vec::with_capacity(cols.len());
            for c in cols {
                let null_str = if c.nullable { "" } else { " NOT NULL" };
                let def_str = c
                    .default_value
                    .map(|d| format!(" DEFAULT {d}"))
                    .unwrap_or_default();
                let pk_str = if c.is_primary_key { " PRIMARY KEY" } else { "" };
                lines.push(format!("  \"{}\" {}{}{}{}", c.name, c.data_type, null_str, def_str, pk_str));
            }
            Ok(format!(
                "CREATE TABLE \"{}\".\"{}\" (\n{}\n);",
                safe_schema,
                safe_table,
                lines.join(",\n")
            ))
        }
        _ => Ok("-- DDL não suportada para este tipo de conexão".to_string()),
    }
}

pub async fn scan_redis_keys(
    conn: &DatabaseConnection,
    pattern: &str,
    count: usize,
) -> Result<Vec<RedisKeyInfo>, String> {
    let url = redis_url(conn);
    let client = redis::Client::open(url.as_str()).map_err(|e| format!("Redis erro: {e}"))?;
    let mut con = client
        .get_multiplexed_async_connection()
        .await
        .map_err(|e| format!("Redis erro: {e}"))?;
    let pat = if pattern.trim().is_empty() { "*" } else { pattern.trim() };
    let (_, keys): (u64, Vec<String>) = redis::cmd("SCAN")
        .arg(0)
        .arg("MATCH")
        .arg(pat)
        .arg("COUNT")
        .arg(count.clamp(10, 500))
        .query_async(&mut con)
        .await
        .map_err(|e| format!("Redis SCAN erro: {e}"))?;

    let mut out = Vec::with_capacity(keys.len());
    for k in keys.into_iter().take(100) {
        let ktype: String = redis::cmd("TYPE")
            .arg(&k)
            .query_async(&mut con)
            .await
            .unwrap_or_else(|_| "unknown".to_string());
        let ttl: i64 = redis::cmd("TTL")
            .arg(&k)
            .query_async(&mut con)
            .await
            .unwrap_or(-1);
        let value = if ktype == "string" {
            redis::cmd("GET")
                .arg(&k)
                .query_async::<Option<String>>(&mut con)
                .await
                .ok()
                .flatten()
        } else {
            None
        };
        out.push(RedisKeyInfo {
            key: k,
            key_type: ktype,
            ttl,
            value,
        });
    }
    Ok(out)
}
