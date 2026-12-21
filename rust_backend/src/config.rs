use std::env;
use std::fs;
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone)]
pub struct AppConfig {
    pub base_dir: PathBuf,
    pub db_path: PathBuf,
    pub uploads_dir: PathBuf,
    pub static_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub default_owner_email: String,
    pub default_owner_name: String,
    pub port: u16,
    pub http_client: reqwest::Client,
}

impl AppConfig {
    pub fn load() -> Self {
        let base_dir = env::var("STUDY_HUB_BASE_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

        // Carrega .env da pasta base (se existir)
        let dotenv_path = base_dir.join(".env");
        if dotenv_path.exists() {
            let _ = dotenvy::from_path(&dotenv_path);
        } else {
            let _ = dotenvy::dotenv();
        }

        let db_path = env::var("STUDY_HUB_DB_PATH")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|p| resolve_path(&base_dir, &p))
            .unwrap_or_else(|| base_dir.join("study_hub.db"));

        let uploads_dir = base_dir.join("uploads");
        let static_dir = base_dir.join("static");
        let backups_dir = base_dir.join("backups");

        let _ = fs::create_dir_all(&uploads_dir);
        let _ = fs::create_dir_all(&static_dir);
        let _ = fs::create_dir_all(&backups_dir);

        let default_owner_email = env::var("DEFAULT_OWNER_EMAIL")
            .unwrap_or_else(|_| "eu.elliasaugusto@gmail.com".to_string())
            .trim()
            .to_lowercase();

        let port = env::var("PORT")
            .ok()
            .and_then(|v| v.trim().parse::<u16>().ok())
            .unwrap_or(8080);

        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .expect("Falha ao criar cliente HTTP reqwest");

        Self {
            base_dir,
            db_path,
            uploads_dir,
            static_dir,
            backups_dir,
            default_owner_email,
            default_owner_name: "Ellias Augusto".to_string(),
            port,
            http_client,
        }
    }

    pub fn is_drive_sync_enabled(&self) -> bool {
        let val = env::var("GOOGLE_DRIVE_SYNC_ENABLED")
            .unwrap_or_else(|_| "true".to_string())
            .trim()
            .to_lowercase();
        matches!(val.as_str(), "true" | "1" | "yes" | "sim")
    }

    pub fn drive_folder_name(&self) -> String {
        env::var("GOOGLE_DRIVE_FOLDER_NAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Study Hub - Backup".to_string())
    }

    pub fn credentials_path(&self) -> PathBuf {
        let f = env::var("GOOGLE_CREDENTIALS_FILE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "credentials.json".to_string());
        resolve_path(&self.base_dir, &f)
    }

    pub fn token_path(&self) -> PathBuf {
        let f = env::var("GOOGLE_TOKEN_FILE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "token.json".to_string());
        resolve_path(&self.base_dir, &f)
    }

    pub fn gemini_api_key_env(&self) -> Option<String> {
        env::var("GEMINI_API_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    pub fn gemini_model_env(&self) -> Option<String> {
        env::var("GEMINI_MODEL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    pub fn atualizar_env_vars(&self, updates: &[(&str, String)]) -> Result<(), String> {
        let env_path = self.base_dir.join(".env");
        let linhas: Vec<String> = if env_path.exists() {
            fs::read_to_string(&env_path)
                .map_err(|e| format!("Erro ao ler .env: {}", e))?
                .lines()
                .map(|l| l.to_string())
                .collect()
        } else {
            Vec::new()
        };

        let mut restantes: Vec<(String, String)> = updates
            .iter()
            .map(|(k, v)| (k.to_string(), v.replace(['\r', '\n'], "")))
            .collect();

        let mut novas_linhas = Vec::with_capacity(linhas.len() + restantes.len());
        for linha in linhas {
            let trimmed = linha.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || !trimmed.contains('=') {
                novas_linhas.push(linha);
                continue;
            }
            let key = trimmed.split_once('=').map(|(k, _)| k.trim()).unwrap_or("");
            if let Some(pos) = restantes.iter().position(|(k, _)| k == key) {
                let (k, v) = restantes.remove(pos);
                novas_linhas.push(format!("{}={}", k, v));
            } else {
                novas_linhas.push(linha);
            }
        }

        for (k, v) in restantes {
            novas_linhas.push(format!("{}={}", k, v));
        }

        let mut conteudo = novas_linhas.join("\n");
        conteudo.push('\n');
        fs::write(&env_path, conteudo).map_err(|e| format!("Erro ao salvar .env: {}", e))?;

        for (k, v) in updates {
            env::set_var(k, v.replace(['\r', '\n'], ""));
        }
        Ok(())
    }
}

pub fn resolve_path(base_dir: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    }
}

pub fn obter_ip_rede_local() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        let _ = sock.set_read_timeout(Some(Duration::from_millis(500)));
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}
