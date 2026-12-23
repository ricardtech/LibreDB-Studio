use std::path::Path;
use std::sync::Mutex;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hkdf::Hkdf;
use rusqlite::{params, Connection};
use serde_json::Value;
use sha2::Sha256;

use crate::models::{DatabaseConnection, QueryHistoryItem, SavedQuery};

const HKDF_INFO: &[u8] = b"libredb-studio/storage-encryption/v1";

fn derive_storage_key() -> Option<[u8; 32]> {
    let ikm = std::env::var("STORAGE_ENCRYPTION_KEY")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("JWT_SECRET").ok().filter(|s| !s.is_empty()))?;
    let hk = Hkdf::<Sha256>::new(None, ikm.as_bytes());
    let mut okm = [0u8; 32];
    hk.expand(HKDF_INFO, &mut okm).ok()?;
    Some(okm)
}

pub fn decrypt_v1_secret(stored: &str) -> String {
    if !stored.starts_with("v1:") {
        return stored.to_string();
    }
    let parts: Vec<&str> = stored.split(':').collect();
    if parts.len() != 3 || parts[0] != "v1" {
        return String::new();
    }
    let Ok(iv) = URL_SAFE_NO_PAD.decode(parts[1].trim_end_matches('=')) else {
        return String::new();
    };
    let Ok(sealed) = URL_SAFE_NO_PAD.decode(parts[2].trim_end_matches('=')) else {
        return String::new();
    };
    if iv.len() != 12 || sealed.len() < 16 {
        return String::new();
    }
    let Some(key) = derive_storage_key() else {
        return String::new();
    };
    let Ok(cipher) = Aes256Gcm::new_from_slice(&key) else {
        return String::new();
    };
    let Ok(plain) = cipher.decrypt(Nonce::from_slice(&iv), sealed.as_slice()) else {
        return String::new();
    };
    String::from_utf8(plain).unwrap_or_default()
}

pub fn decrypt_connection(mut c: DatabaseConnection) -> DatabaseConnection {
    if c.password.starts_with("v1:") {
        c.password = decrypt_v1_secret(&c.password);
    }
    if let Some(cs) = c.connection_string.as_deref() {
        if cs.starts_with("v1:") {
            let dec = decrypt_v1_secret(cs);
            c.connection_string = if dec.is_empty() { None } else { Some(dec) };
        }
    }
    c
}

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
        let mut by_id: std::collections::HashMap<String, DatabaseConnection> =
            std::collections::HashMap::new();
        if let Some(Value::Array(items)) = self.get_collection("connections") {
            for item in items {
                if let Ok(c) = serde_json::from_value::<DatabaseConnection>(item) {
                    by_id.insert(c.id.clone(), decrypt_connection(c));
                }
            }
        }
        if let Ok(guard) = self.conn.lock() {
            if let Ok(mut stmt) =
                guard.prepare("SELECT payload FROM connections ORDER BY updated_at DESC")
            {
                if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) {
                    for json in rows.flatten() {
                        if let Ok(c) = serde_json::from_str::<DatabaseConnection>(&json) {
                            by_id.insert(c.id.clone(), decrypt_connection(c));
                        }
                    }
                }
            }
        }
        by_id.into_values().collect()
    }

    pub fn get_connection(&self, id: &str) -> Option<DatabaseConnection> {
        if let Some(conns) = self.get_collection("connections").and_then(|v| v.as_array().cloned()) {
            for item in conns {
                if let Ok(c) = serde_json::from_value::<DatabaseConnection>(item) {
                    if c.id == id {
                        return Some(decrypt_connection(c));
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
        serde_json::from_str::<DatabaseConnection>(&json)
            .ok()
            .map(decrypt_connection)
    }

    pub fn get_collection(&self, name: &str) -> Option<Value> {
        let guard = self.conn.lock().ok()?;
        if let Ok(raw) = guard.query_row(
            "SELECT data FROM collections WHERE name = ?1",
            params![name],
            |row| row.get::<_, String>(0),
        ) {
            if let Ok(val) = serde_json::from_str(&raw) {
                return Some(val);
            }
        }
        if let Ok(raw) = guard.query_row(
            "SELECT data FROM user_storage WHERE collection = ?1 ORDER BY updated_at DESC LIMIT 1",
            params![name],
            |row| row.get::<_, String>(0),
        ) {
            if let Ok(val) = serde_json::from_str(&raw) {
                return Some(val);
            }
        }
        None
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
            if let Ok(mut stmt) =
                guard.prepare("SELECT collection, data FROM user_storage ORDER BY updated_at ASC")
            {
                if let Ok(rows) =
                    stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                {
                    for row in rows.flatten() {
                        if let Ok(val) = serde_json::from_str::<Value>(&row.1) {
                            map.insert(row.0, val);
                        }
                    }
                }
            }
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
        if let Some(Value::Array(conns)) = map.get_mut("connections") {
            for item in conns.iter_mut() {
                if let Some(obj) = item.as_object_mut() {
                    if obj
                        .get("password")
                        .and_then(|v| v.as_str())
                        .map(|s| !s.is_empty())
                        .unwrap_or(false)
                    {
                        obj.insert("password".to_string(), Value::String("••••••••".to_string()));
                    }
                    if obj
                        .get("connectionString")
                        .and_then(|v| v.as_str())
                        .map(|s| s.starts_with("v1:"))
                        .unwrap_or(false)
                    {
                        obj.remove("connectionString");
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
