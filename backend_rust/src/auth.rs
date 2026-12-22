use axum::http::{header, HeaderMap, StatusCode};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

pub const SESSION_COOKIE: &str = "libredb_session";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthUser {
    pub email: String,
    pub role: String,
}

#[derive(Clone)]
pub struct AuthConfig {
    pub admin_email: String,
    pub admin_password: String,
    pub jwt_secret: String,
}

impl AuthConfig {
    pub fn from_env() -> Self {
        let admin_email = std::env::var("ADMIN_EMAIL")
            .unwrap_or_else(|_| "admin@libredb.local".to_string())
            .trim()
            .to_lowercase();
        let admin_password = std::env::var("ADMIN_PASSWORD").unwrap_or_default();
        let jwt_secret = std::env::var("JWT_SECRET")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "libredb-rust-default-secret-change-me".to_string());
        Self {
            admin_email,
            admin_password,
            jwt_secret,
        }
    }

    pub fn verify_credentials(&self, email: &str, password: &str) -> bool {
        if self.admin_password.is_empty() {
            return false;
        }
        let email_ok: bool = email
            .trim()
            .to_lowercase()
            .as_bytes()
            .ct_eq(self.admin_email.as_bytes())
            .into();
        let pass_ok: bool = password
            .as_bytes()
            .ct_eq(self.admin_password.as_bytes())
            .into();
        email_ok && pass_ok
    }

    pub fn sign_session(&self, email: &str) -> String {
        let exp = chrono::Utc::now().timestamp() + 7 * 24 * 3600;
        let payload = format!("{email}|{exp}");
        let mut mac = HmacSha256::new_from_slice(self.jwt_secret.as_bytes())
            .expect("HMAC aceita qualquer tamanho de chave");
        mac.update(payload.as_bytes());
        let sig = hex::encode(mac.finalize().into_bytes());
        format!("{payload}|{sig}")
    }

    pub fn verify_session_token(&self, token: &str) -> Option<AuthUser> {
        let parts: Vec<&str> = token.split('|').collect();
        if parts.len() != 3 {
            return None;
        }
        let email = parts[0];
        let exp: i64 = parts[1].parse().ok()?;
        if chrono::Utc::now().timestamp() > exp {
            return None;
        }
        let payload = format!("{email}|{exp}");
        let mut mac = HmacSha256::new_from_slice(self.jwt_secret.as_bytes()).ok()?;
        mac.update(payload.as_bytes());
        let expected = hex::encode(mac.finalize().into_bytes());
        let valid: bool = expected.as_bytes().ct_eq(parts[2].as_bytes()).into();
        if valid {
            Some(AuthUser {
                email: email.to_string(),
                role: "admin".to_string(),
            })
        } else {
            None
        }
    }

    pub fn extract_user(&self, headers: &HeaderMap) -> Result<AuthUser, StatusCode> {
        if let Some(auth) = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
        {
            if let Some(tok) = auth.strip_prefix("Bearer ").map(str::trim) {
                if let Some(user) = self.verify_session_token(tok) {
                    return Ok(user);
                }
            }
        }

        if let Some(cookie_hdr) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
            for part in cookie_hdr.split(';') {
                let kv = part.trim();
                if let Some(val) = kv.strip_prefix(&format!("{SESSION_COOKIE}=")) {
                    if let Some(user) = self.verify_session_token(val.trim()) {
                        return Ok(user);
                    }
                }
            }
        }

        Err(StatusCode::UNAUTHORIZED)
    }
}
