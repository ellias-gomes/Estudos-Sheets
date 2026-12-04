use chrono::{DateTime, Duration, Utc};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::config::AppConfig;

pub const SCOPES: &[&str] = &[
    "https://www.googleapis.com/auth/drive.file",
    "https://www.googleapis.com/auth/calendar.events",
    "https://www.googleapis.com/auth/calendar",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleTokenData {
    pub token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default = "default_token_uri")]
    pub token_uri: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default = "default_universe")]
    pub universe_domain: String,
    #[serde(default)]
    pub account: String,
    #[serde(default)]
    pub expiry: Option<String>,
}

fn default_token_uri() -> String {
    "https://oauth2.googleapis.com/token".to_string()
}

fn default_universe() -> String {
    "googleapis.com".to_string()
}

#[derive(Debug, Clone, Deserialize)]
struct ClientSecretSection {
    client_id: String,
    client_secret: String,
    #[serde(default = "default_auth_uri")]
    auth_uri: String,
    #[serde(default = "default_token_uri")]
    token_uri: String,
}

fn default_auth_uri() -> String {
    "https://accounts.google.com/o/oauth2/auth".to_string()
}

fn ler_client_secret(cred_path: &std::path::Path) -> Result<ClientSecretSection, String> {
    let raw = fs::read_to_string(cred_path).map_err(|e| e.to_string())?;
    let val: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let section = val
        .get("installed")
        .or_else(|| val.get("web"))
        .ok_or_else(|| {
            "Formato de credentials.json inválido (seção 'installed' ou 'web' ausente).".to_string()
        })?;
    serde_json::from_value::<ClientSecretSection>(section.clone()).map_err(|e| e.to_string())
}

fn token_esta_valido(td: &GoogleTokenData) -> bool {
    if td.token.trim().is_empty() {
        return false;
    }
    let Some(exp_str) = td.expiry.as_deref() else {
        return true;
    };
    let normalized = if exp_str.ends_with('Z') || exp_str.contains('+') {
        exp_str.to_string()
    } else {
        format!("{}Z", exp_str)
    };
    match DateTime::parse_from_rfc3339(&normalized) {
        Ok(dt) => dt.with_timezone(&Utc) > Utc::now() + Duration::seconds(60),
        Err(_) => false,
    }
}

async fn refresh_token_google(
    client: &reqwest::Client,
    td: &mut GoogleTokenData,
) -> Result<(), String> {
    let refresh = td
        .refresh_token
        .clone()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "refresh_token ausente.".to_string())?;

    let token_uri = if td.token_uri.is_empty() {
        default_token_uri()
    } else {
        td.token_uri.clone()
    };

    let form = [
        ("client_id", td.client_id.as_str()),
        ("client_secret", td.client_secret.as_str()),
        ("refresh_token", refresh.as_str()),
        ("grant_type", "refresh_token"),
    ];

    let resp = client
        .post(&token_uri)
        .form(&form)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Falha ao atualizar token OAuth2: {}", body));
    }

    let data: Value = resp.json().await.map_err(|e| e.to_string())?;
    let new_token = data
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Resposta OAuth2 sem access_token.".to_string())?;

    let expires_in = data
        .get("expires_in")
        .and_then(|v| v.as_i64())
        .unwrap_or(3600);
    let expiry_dt = Utc::now() + Duration::seconds(expires_in);

    td.token = new_token.to_string();
    td.expiry = Some(expiry_dt.format("%Y-%m-%dT%H:%M:%S%.6fZ").to_string());
    Ok(())
}

async fn executar_oauth_interativo(
    cfg: &AppConfig,
    cred_path: &std::path::Path,
) -> Result<GoogleTokenData, String> {
    let cs = ler_client_secret(cred_path)?;
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect_uri = format!("http://localhost:{}/", port);
    let scope_str = SCOPES.join(" ");

    let auth_url = format!(
        "{}?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent",
        cs.auth_uri,
        utf8_percent_encode(&cs.client_id, NON_ALPHANUMERIC),
        utf8_percent_encode(&redirect_uri, NON_ALPHANUMERIC),
        utf8_percent_encode(&scope_str, NON_ALPHANUMERIC),
    );

    println!("\n🌐 Abrindo navegador para autorizar acesso ao Google Drive e Google Calendar...");
    println!(
        "👉 Caso o navegador não abra automaticamente, acesse (timeout 120s):\n   {}\n",
        auth_url
    );

    let _ = std::process::Command::new("xdg-open")
        .arg(&auth_url)
        .spawn()
        .or_else(|_| {
            std::process::Command::new("termux-open-url")
                .arg(&auth_url)
                .spawn()
        });

    let accept_res = tokio::time::timeout(
        std::time::Duration::from_secs(120),
        listener.accept(),
    )
    .await
    .map_err(|_| "Tempo limite (120s) aguardando autorização no navegador. Iniciando servidor mesmo assim.".to_string())?;

    let (mut stream, _) = accept_res.map_err(|e| e.to_string())?;
    let mut buf = [0u8; 4096];
    let n = stream.read(&mut buf).await.map_err(|e| e.to_string())?;
    let req_str = String::from_utf8_lossy(&buf[..n]);
    let first_line = req_str.lines().next().unwrap_or("");
    let path_part = first_line.split_whitespace().nth(1).unwrap_or("");
    let query = path_part.split_once('?').map(|(_, q)| q).unwrap_or("");

    let mut code_found = None;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "code" {
                let decoded = percent_encoding::percent_decode_str(v)
                    .decode_utf8_lossy()
                    .to_string();
                code_found = Some(decoded);
                break;
            }
        }
    }

    let html = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<html><body style='font-family:sans-serif;text-align:center;padding:40px'><h2>✅ Autorização concluída!</h2><p>Você já pode fechar esta aba e voltar ao Study Hub.</p></body></html>";
    let _ = stream.write_all(html.as_bytes()).await;
    let _ = stream.flush().await;

    let code = code_found
        .ok_or_else(|| "Código de autorização não recebido no callback OAuth2.".to_string())?;

    let form = [
        ("code", code.as_str()),
        ("client_id", cs.client_id.as_str()),
        ("client_secret", cs.client_secret.as_str()),
        ("redirect_uri", redirect_uri.as_str()),
        ("grant_type", "authorization_code"),
    ];

    let resp = cfg
        .http_client
        .post(&cs.token_uri)
        .form(&form)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Falha ao trocar código OAuth2: {}", body));
    }

    let data: Value = resp.json().await.map_err(|e| e.to_string())?;
    let access_token = data
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Resposta OAuth2 sem access_token.".to_string())?
        .to_string();
    let refresh_token = data
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let expires_in = data
        .get("expires_in")
        .and_then(|v| v.as_i64())
        .unwrap_or(3600);
    let expiry_dt = Utc::now() + Duration::seconds(expires_in);

    Ok(GoogleTokenData {
        token: access_token,
        refresh_token,
        token_uri: cs.token_uri,
        client_id: cs.client_id,
        client_secret: cs.client_secret,
        scopes: SCOPES.iter().map(|s| s.to_string()).collect(),
        universe_domain: default_universe(),
        account: String::new(),
        expiry: Some(expiry_dt.format("%Y-%m-%dT%H:%M:%S%.6fZ").to_string()),
    })
}

pub async fn get_google_access_token(
    cfg: &AppConfig,
    force_reauth: bool,
    interactive: bool,
) -> Result<String, String> {
    let cred_path = cfg.credentials_path();
    let token_path = cfg.token_path();

    if !cred_path.exists() && !token_path.exists() {
        return Err(
            "Arquivo credentials.json não encontrado. Veja o guia INSTRUCOES_DRIVE.md.".to_string(),
        );
    }

    let mut token_data: Option<GoogleTokenData> = None;

    if token_path.exists() && !force_reauth {
        match fs::read_to_string(&token_path)
            .ok()
            .and_then(|s| serde_json::from_str::<GoogleTokenData>(&s).ok())
        {
            Some(td) => {
                let tem_calendar = td.scopes.iter().any(|s| s.contains("calendar"));
                if !tem_calendar {
                    println!("⚠️ O token.json atual possui apenas permissões do Drive. Atualizando para incluir Google Calendar...");
                    let _ = fs::remove_file(&token_path);
                    token_data = None;
                } else {
                    token_data = Some(td);
                }
            }
            None => {
                token_data = None;
            }
        }
    }

    let mut precisa_salvar = false;
    if let Some(ref mut td) = token_data {
        if !token_esta_valido(td) {
            if td
                .refresh_token
                .as_deref()
                .map(|s| !s.is_empty())
                .unwrap_or(false)
            {
                if refresh_token_google(&cfg.http_client, td).await.is_ok() {
                    precisa_salvar = true;
                } else {
                    token_data = None;
                }
            } else {
                token_data = None;
            }
        }
    }

    if token_data.is_none() {
        if !cred_path.exists() {
            let fname = cred_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("credentials.json");
            return Err(format!(
                "Arquivo {} necessário para gerar nova autorização.",
                fname
            ));
        }
        if !interactive {
            return Err("Autorização pendente. Inicie o programa via './iniciar.sh' no terminal para autorizar o Google Drive e o Google Calendar no seu navegador.".to_string());
        }
        let td = executar_oauth_interativo(cfg, &cred_path).await?;
        token_data = Some(td);
        precisa_salvar = true;
    }

    let td = token_data.unwrap();
    if precisa_salvar {
        if let Ok(json_str) = serde_json::to_string_pretty(&td) {
            let _ = fs::write(&token_path, json_str);
            println!("✅ Novo token.json gerado com sucesso com permissões completas!");
        }
    }

    Ok(td.token)
}
