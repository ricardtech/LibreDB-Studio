use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection};
use serde_json::Value;

use crate::models::{DatabaseConnection, QueryHistoryItem, SavedQuery};

pub struct StorageService {
    conn: Mutex<Connection>,
}

impl StorageService {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Erro ao criar diretório: {e}"))?;
        }
        let conn = Connection::open(path).map_err(|e| format!("Erro ao abrir SQLite: {e}"))?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            CREATE TABLE IF NOT EXISTS connections (
                id TEXT PRIMARY KEY,
                payload TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS saved_queries (
                id TEXT PRIMARY KEY,
                payload TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS query_history (
                id TEXT PRIMARY KEY,
                payload TEXT NOT NULL,
                executed_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS collections (
                name TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            ",
        )
        .map_err(|e| format!("Erro ao inicializar tabelas SQLite: {e}"))?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn list_connections(&self) -> Vec<DatabaseConnection> {
        let Ok(guard) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = guard.prepare("SELECT payload FROM connections ORDER BY updated_at DESC")
        else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) else {
            return Vec::new();
        };
        rows.filter_map(|r| r.ok())
            .filter_map(|json| serde_json::from_str::<DatabaseConnection>(&json).ok())
            .collect()
    }

    pub fn get_connection(&self, id: &str) -> Option<DatabaseConnection> {
        if let Some(conns) = self.get_collection("connections").and_then(|v| v.as_array().cloned()) {
            for item in conns {
                if let Ok(c) = serde_json::from_value::<DatabaseConnection>(item) {
                    if c.id == id {
                        return Some(c);
                    }
                }
            }
        }
        let guard = self.conn.lock().ok()?;
        let json: String = guard
            .query_row(
                "SELECT payload FROM connections WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .ok()?;
        serde_json::from_str(&json).ok()
    }

    pub fn get_collection(&self, name: &str) -> Option<Value> {
        let guard = self.conn.lock().ok()?;
        let raw: String = guard
            .query_row(
                "SELECT data FROM collections WHERE name = ?1",
                params![name],
                |row| row.get(0),
            )
            .ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn set_collection(&self, name: &str, data: &Value) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "lock error".to_string())?;
        let raw = serde_json::to_string(data).map_err(|e| e.to_string())?;
        let now = chrono::Utc::now().to_rfc3339();
        guard
            .execute(
                "INSERT INTO collections (name, data, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(name) DO UPDATE SET data = excluded.data, updated_at = excluded.updated_at",
                params![name, raw, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_all_collections(&self) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("connections".to_string(), Value::Array(Vec::new()));
        map.insert("history".to_string(), Value::Array(Vec::new()));
        map.insert("saved_queries".to_string(), Value::Array(Vec::new()));
        map.insert("schema_snapshots".to_string(), Value::Array(Vec::new()));
        map.insert("saved_charts".to_string(), Value::Array(Vec::new()));
        map.insert("active_connection_id".to_string(), Value::Null);
        map.insert("audit_log".to_string(), Value::Array(Vec::new()));
        map.insert("dismissed_seeds".to_string(), Value::Array(Vec::new()));
        map.insert("favorite_connections".to_string(), Value::Array(Vec::new()));
        map.insert("connection_order".to_string(), Value::Array(Vec::new()));
        map.insert("connection_groups".to_string(), Value::Array(Vec::new()));
        if let Ok(guard) = self.conn.lock() {
            if let Ok(mut stmt) = guard.prepare("SELECT name, data FROM collections") {
                if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                    for row in rows.flatten() {
                        if let Ok(val) = serde_json::from_str::<Value>(&row.1) {
                            map.insert(row.0, val);
                        }
                    }
                }
            }
        }
        Value::Object(map)
    }

    pub fn upsert_connection(&self, mut item: DatabaseConnection) -> Result<DatabaseConnection, String> {
        if item.id.trim().is_empty() {
            item.id = uuid::Uuid::new_v4().to_string();
        }
        let now = chrono::Utc::now().to_rfc3339();
        if item.created_at.is_none() {
            item.created_at = Some(now.clone());
        }
        let payload = serde_json::to_string(&item).map_err(|e| e.to_string())?;
        let guard = self.conn.lock().map_err(|_| "lock error".to_string())?;
        guard
            .execute(
                "INSERT INTO connections (id, payload, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(id) DO UPDATE SET payload = excluded.payload, updated_at = excluded.updated_at",
                params![item.id, payload, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(item)
    }

    pub fn delete_connection(&self, id: &str) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "lock error".to_string())?;
        guard
            .execute("DELETE FROM connections WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_saved_queries(&self) -> Vec<SavedQuery> {
        let Ok(guard) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = guard.prepare("SELECT payload FROM saved_queries ORDER BY updated_at DESC")
        else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) else {
            return Vec::new();
        };
        rows.filter_map(|r| r.ok())
            .filter_map(|json| serde_json::from_str::<SavedQuery>(&json).ok())
            .collect()
    }

    pub fn upsert_saved_query(&self, mut item: SavedQuery) -> Result<SavedQuery, String> {
        if item.id.trim().is_empty() {
            item.id = uuid::Uuid::new_v4().to_string();
        }
        let now = chrono::Utc::now().to_rfc3339();
        if item.created_at.is_empty() {
            item.created_at = now.clone();
        }
        item.updated_at = now.clone();
        let payload = serde_json::to_string(&item).map_err(|e| e.to_string())?;
        let guard = self.conn.lock().map_err(|_| "lock error".to_string())?;
        guard
            .execute(
                "INSERT INTO saved_queries (id, payload, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(id) DO UPDATE SET payload = excluded.payload, updated_at = excluded.updated_at",
                params![item.id, payload, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(item)
    }

    pub fn delete_saved_query(&self, id: &str) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "lock error".to_string())?;
        guard
            .execute("DELETE FROM saved_queries WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_history(&self) -> Vec<QueryHistoryItem> {
        let Ok(guard) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) =
            guard.prepare("SELECT payload FROM query_history ORDER BY executed_at DESC LIMIT 200")
        else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) else {
            return Vec::new();
        };
        rows.filter_map(|r| r.ok())
            .filter_map(|json| serde_json::from_str::<QueryHistoryItem>(&json).ok())
            .collect()
    }

    pub fn push_history(&self, item: &QueryHistoryItem) {
        let Ok(payload) = serde_json::to_string(item) else {
            return;
        };
        let Ok(guard) = self.conn.lock() else {
            return;
        };
        let _ = guard.execute(
            "INSERT OR REPLACE INTO query_history (id, payload, executed_at) VALUES (?1, ?2, ?3)",
            params![item.id, payload, item.executed_at],
        );
        let _ = guard.execute(
            "DELETE FROM query_history WHERE id NOT IN (SELECT id FROM query_history ORDER BY executed_at DESC LIMIT 200)",
            [],
        );
    }

    pub fn clear_history(&self) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "lock error".to_string())?;
        guard
            .execute("DELETE FROM query_history", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Option<Value> {
        let guard = self.conn.lock().ok()?;
        let val: String = guard
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .ok()?;
        serde_json::from_str(&val).ok()
    }

    pub fn set_setting(&self, key: &str, value: &Value) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "lock error".to_string())?;
        let raw = serde_json::to_string(value).map_err(|e| e.to_string())?;
        guard
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, raw],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}
