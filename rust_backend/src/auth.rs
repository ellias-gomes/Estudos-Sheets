use axum::http::{header, HeaderMap};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use rand::RngCore;
use regex::Regex;
use rusqlite::params;
use scrypt::Params as ScryptParams;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;
use subtle::ConstantTimeEq;

use crate::config::AppConfig;
use crate::db;

pub const SESSION_COOKIE_NAME: &str = "study_hub_session";
pub const SESSION_DURATION_DAYS: i64 = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPublic {
    pub id: i64,
    pub email: String,
    pub nome: String,
    #[serde(rename = "isAdmin")]
    pub is_admin: bool,
    #[serde(rename = "criadoEm")]
    pub criado_em: String,
}

fn email_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[^@\s]+@[^@\s]+\.[^@\s]+$").unwrap())
}

pub fn normalizar_email(email: &str) -> String {
    email.trim().to_lowercase()
}

pub fn validar_email(email: &str) -> bool {
    let norm = normalizar_email(email);
    email_regex().is_match(&norm)
}

pub fn hash_senha(senha: &str) -> Result<String, String> {
    if senha.is_empty() {
        return Err("A senha não pode ser vazia.".to_string());
    }
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);

    if let Ok(params) = ScryptParams::new(14, 8, 1, 32) {
        let mut dk = [0u8; 32];
        if scrypt::scrypt(senha.as_bytes(), &salt, &params, &mut dk).is_ok() {
            return Ok(format!("scrypt${}${}", hex::encode(salt), hex::encode(dk)));
        }
    }

    let mut dk = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(senha.as_bytes(), &salt, 200_000, &mut dk);
    Ok(format!("pbkdf2${}${}", hex::encode(salt), hex::encode(dk)))
}

pub fn verificar_senha(senha: &str, senha_hash: &str) -> bool {
    if senha.is_empty() || senha_hash.is_empty() || !senha_hash.contains('$') {
        return false;
    }
    let partes: Vec<&str> = senha_hash.split('$').collect();
    if partes.len() != 3 {
        return false;
    }
    let (algo, salt_hex, hash_hex) = (partes[0], partes[1], partes[2]);
    let Ok(salt) = hex::decode(salt_hex) else {
        return false;
    };
    let Ok(expected) = hex::decode(hash_hex) else {
        return false;
    };
    if expected.is_empty() {
        return false;
    }

    match algo {
        "scrypt" => {
            let Ok(params) = ScryptParams::new(14, 8, 1, expected.len()) else {
                return false;
            };
            let mut dk = vec![0u8; expected.len()];
            if scrypt::scrypt(senha.as_bytes(), &salt, &params, &mut dk).is_err() {
                return false;
            }
            dk.ct_eq(&expected).into()
        }
        "pbkdf2" => {
            let mut dk = vec![0u8; expected.len()];
            pbkdf2::pbkdf2_hmac::<Sha256>(senha.as_bytes(), &salt, 200_000, &mut dk);
            dk.ct_eq(&expected).into()
        }
        _ => false,
    }
}

pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

fn esta_expirada(expira_em_str: &str, agora: DateTime<Utc>) -> bool {
    if expira_em_str.trim().is_empty() {
        return true;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(expira_em_str.trim()) {
        return dt.with_timezone(&Utc) <= agora;
    }
    // Fallback para formatos ISO gerados pelo Python sem timezone explícito
    let formatos = [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S",
    ];
    for fmt in formatos {
        if let Ok(naive) = NaiveDateTime::parse_from_str(expira_em_str.trim(), fmt) {
            let dt = DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc);
            return dt <= agora;
        }
    }
    true
}

pub fn criar_sessao(cfg: &AppConfig, user_id: i64, user_agent: &str) -> Result<String, String> {
    let mut raw = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw);
    let token = URL_SAFE_NO_PAD.encode(raw);
    let token_h = hash_token(&token);

    let agora = Utc::now();
    let expira = agora + Duration::days(SESSION_DURATION_DAYS);
    let agora_iso = agora.to_rfc3339();
    let expira_iso = expira.to_rfc3339();
    let ua: String = user_agent.chars().take(255).collect();

    let conn = db::get_connection(cfg).map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM sessoes WHERE user_id = ?1 AND expira_em <= ?2",
        params![user_id, agora_iso],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO sessoes (token_hash, user_id, criado_em, expira_em, user_agent) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![token_h, user_id, agora_iso, expira_iso, ua],
    )
    .map_err(|e| e.to_string())?;

    Ok(token)
}

pub fn obter_usuario_por_token(cfg: &AppConfig, token: &str) -> Option<UserPublic> {
    if token.is_empty() {
        return None;
    }
    let token_h = hash_token(token);
    let conn = db::get_connection(cfg).ok()?;

    let mut stmt = conn
        .prepare(
            "SELECT s.token_hash, s.expira_em, u.id, u.email, u.nome, u.is_admin, u.criado_em, u.precisa_definir_senha \
             FROM sessoes s \
             JOIN usuarios u ON u.id = s.user_id \
             WHERE s.token_hash = ?1",
        )
        .ok()?;

    let row_res = stmt.query_row(params![token_h], |r| {
        Ok((
            r.get::<_, String>(1).unwrap_or_default(),
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, i64>(5).unwrap_or(0),
            r.get::<_, String>(6).unwrap_or_default(),
            r.get::<_, i64>(7).unwrap_or(0),
        ))
    });

    let (expira_em, id, email, nome, is_admin, criado_em, precisa_definir_senha) = match row_res {
        Ok(v) => v,
        Err(_) => return None,
    };

    if esta_expirada(&expira_em, Utc::now()) || precisa_definir_senha == 1 {
        let _ = conn.execute("DELETE FROM sessoes WHERE token_hash = ?1", params![token_h]);
        return None;
    }

    Some(UserPublic {
        id,
        email,
        nome,
        is_admin: is_admin != 0,
        criado_em,
    })
}

pub fn revogar_sessao(cfg: &AppConfig, token: &str) {
    if token.is_empty() {
        return;
    }
    let token_h = hash_token(token);
    if let Ok(conn) = db::get_connection(cfg) {
        let _ = conn.execute("DELETE FROM sessoes WHERE token_hash = ?1", params![token_h]);
    }
}

pub fn extrair_token_headers(headers: &HeaderMap) -> Option<String> {
    for val in headers.get_all(header::COOKIE) {
        if let Ok(cookie_str) = val.to_str() {
            for part in cookie_str.split(';') {
                let trimmed = part.trim();
                if let Some((k, v)) = trimmed.split_once('=') {
                    if k.trim() == SESSION_COOKIE_NAME {
                        let tok = v.trim().trim_matches('"').to_string();
                        if !tok.is_empty() {
                            return Some(tok);
                        }
                    }
                }
            }
        }
    }

    if let Some(auth_val) = headers.get(header::AUTHORIZATION) {
        if let Ok(auth_str) = auth_val.to_str() {
            let trimmed = auth_str.trim();
            if trimmed.len() > 7 && trimmed[..7].eq_ignore_ascii_case("bearer ") {
                let tok = trimmed[7..].trim().to_string();
                if !tok.is_empty() {
                    return Some(tok);
                }
            }
        }
    }

    None
}

pub fn obter_usuario_request(cfg: &AppConfig, headers: &HeaderMap) -> Option<UserPublic> {
    let token = extrair_token_headers(headers)?;
    obter_usuario_por_token(cfg, &token)
}

pub fn set_cookie_header_value(token: &str) -> String {
    format!(
        "{}={}; HttpOnly; SameSite=Lax; Path=/; Max-Age={}",
        SESSION_COOKIE_NAME,
        token,
        SESSION_DURATION_DAYS * 86400
    )
}

pub fn clear_cookie_header_value() -> String {
    format!(
        "{}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
        SESSION_COOKIE_NAME
    )
}

pub fn tem_migracao_pendente(cfg: &AppConfig) -> bool {
    let Ok(conn) = db::get_connection(cfg) else {
        return false;
    };
    conn.query_row(
        "SELECT 1 FROM usuarios WHERE precisa_definir_senha = 1 LIMIT 1",
        [],
        |_| Ok(()),
    )
    .is_ok()
}
