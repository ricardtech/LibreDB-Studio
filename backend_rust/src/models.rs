use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    let opt = Option::deserialize(deserializer)?;
    Ok(opt.unwrap_or_default())
}

fn deserialize_ssl<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let opt = Option::<Value>::deserialize(deserializer)?;
    Ok(match opt {
        Some(Value::Bool(b)) => b,
        Some(Value::Object(map)) => map
            .get("enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        _ => false,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseConnection {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub db_type: String, // postgres | mysql | mariadb | sqlite | clickhouse | redis
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub host: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub port: u16,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub database: String,
    #[serde(
        rename = "user",
        alias = "username",
        default,
        deserialize_with = "deserialize_null_default"
    )]
    pub username: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub password: String,
    #[serde(default, deserialize_with = "deserialize_ssl")]
    pub ssl: bool,
    #[serde(default)]
    pub connection_string: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub environment: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub read_only: bool,
    #[serde(default)]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedQuery {
    pub id: String,
    pub name: String,
    pub sql: String,
    pub connection_id: Option<String>,
    pub db_type: Option<String>,
    pub folder: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryHistoryItem {
    pub id: String,
    pub connection_id: String,
    pub connection_name: String,
    pub sql: String,
    pub status: String, // success | error
    pub execution_time_ms: u64,
    pub row_count: usize,
    pub error: Option<String>,
    pub executed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryRequest {
    pub connection: Option<DatabaseConnection>,
    pub connection_id: Option<String>,
    pub sql: String,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub explain: Option<ExplainOptions>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainOptions {
    pub mode: String, // estimate | analyze
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryColumn {
    pub name: String,
    #[serde(rename = "type")]
    pub col_type: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    pub columns: Vec<QueryColumn>,
    pub fields: Vec<String>,
    pub column_types: std::collections::HashMap<String, String>,
    pub rows: Vec<serde_json::Map<String, Value>>,
    pub row_count: usize,
    pub affected_rows: u64,
    pub execution_time: u64,
    pub execution_time_ms: u64,
    pub truncated: bool,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContainerItem {
    pub path: Vec<String>,
    pub name: String,
    pub level: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_session_default: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseObject {
    pub path: Vec<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub kind: String, // table | view | database | schema | function
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnSchema {
    pub name: String,
    #[serde(rename = "type")]
    pub data_type: String,
    pub nullable: bool,
    pub is_primary_key: bool,
    pub default_value: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisKeyInfo {
    pub key: String,
    #[serde(rename = "type")]
    pub key_type: String,
    pub ttl: i64,
    pub value: Option<String>,
}
