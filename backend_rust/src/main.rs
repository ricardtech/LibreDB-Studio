mod auth;
mod db_engine;
mod models;
mod routes;
mod storage;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tracing_subscriber::EnvFilter;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use crate::auth::AuthConfig;
use crate::routes::{build_router, AppState};
use crate::storage::StorageService;

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3000);
    let host = std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
    let sqlite_path = PathBuf::from(
        std::env::var("STORAGE_SQLITE_PATH")
            .unwrap_or_else(|_| "./data/libredb.sqlite".to_string()),
    );
    let public_dir =
        PathBuf::from(std::env::var("PUBLIC_DIR").unwrap_or_else(|_| "./public".to_string()));

    let storage = Arc::new(
        StorageService::open(&sqlite_path).expect("Falha ao inicializar armazenamento SQLite"),
    );

    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .pool_max_idle_per_host(4)
        .build()
        .expect("Falha ao criar Reqwest client");

    let state = AppState {
        storage,
        auth: AuthConfig::from_env(),
        http,
        public_dir,
        started_at: Instant::now(),
    };

    let app = build_router(state);
    let addr = format!("{host}:{port}");
    tracing::info!("LibreDB Studio Rust Backend escutando em http://{addr}");

    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("Falha ao fazer bind na porta configurada");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("Erro no servidor HTTP");
}

#[cfg(test)]
mod tests {
    use super::auth::AuthConfig;

    #[test]
    fn session_token_roundtrip() {
        let auth = AuthConfig {
            admin_email: "admin@libredb.local".to_string(),
            admin_password: "secret".to_string(),
            jwt_secret: "unit-test-secret".to_string(),
        };
        assert!(auth.verify_credentials("admin@libredb.local", "secret"));
        assert!(!auth.verify_credentials("admin@libredb.local", "wrong"));
        let tok = auth.sign_session("admin@libredb.local");
        let user = auth.verify_session_token(&tok).expect("valid token");
        assert_eq!(user.email, "admin@libredb.local");
    }
}
