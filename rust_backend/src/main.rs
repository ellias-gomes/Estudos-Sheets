mod auth;
mod config;
mod db;
mod gcalendar_sync;
mod gdrive_sync;
mod google_auth;
mod handlers;
mod importer;
mod media_fetcher;

use axum::extract::DefaultBodyLimit;
use axum::http::Method;
use axum::routing::{get, post};
use axum::Router;
use std::env;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tower_http::cors::{Any, CorsLayer};

use crate::config::{obter_ip_rede_local, AppConfig};
use crate::gdrive_sync::{
    criar_pacote_backup_local, enviar_backup_para_drive, restaurar_backup_do_drive, status_drive,
};
use crate::google_auth::get_google_access_token;

fn flag_desativada(nome: &str) -> bool {
    env::var(nome)
        .map(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "yes" | "sim"))
        .unwrap_or(false)
}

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

#[tokio::main]
async fn main() {
    let cfg = Arc::new(AppConfig::load());
    let skip_sync = flag_desativada("STUDY_HUB_NO_SYNC");
    let skip_browser = flag_desativada("STUDY_HUB_NO_BROWSER")
        || env::var("TERMUX_VERSION").is_ok()
        || env::var("SSH_CONNECTION").is_ok();

    let ip_rede = obter_ip_rede_local();
    println!("{}", "=".repeat(65));
    println!("🦀 Study Hub & Life OS - Servidor Rust (Axum) Iniciado");
    println!("🖥️  No Computador:       http://127.0.0.1:{}", cfg.port);
    println!(
        "📱 No Celular / Tablet: http://{}:{}  (Mesma rede Wi-Fi)",
        ip_rede, cfg.port
    );
    println!("⚡ Pressione Ctrl+C para encerrar com backup automático.");
    println!("{}", "=".repeat(65));

    // 1. SINCRONIZAÇÃO AO INICIAR
    if !skip_sync {
        println!("\n🔄 [Inicialização] Verificando conexão com o Google Drive e Google Calendar...");
        let st = status_drive(&cfg);
        let status_str = st.get("status").and_then(|v| v.as_str()).unwrap_or("");
        if status_str == "conectado" {
            println!("☁️ Conta Google conectada. Verificando se há novos dados...");
            let res = restaurar_backup_do_drive(&cfg).await;
            let msg = res
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Sincronizado.");
            println!("📥 {}", msg);
        } else if status_str == "pendente_autorizacao" {
            if skip_browser {
                println!("ℹ️ credentials.json detectado, mas token.json ainda não existe neste servidor (Termux/SSH).");
                println!("   Iniciando servidor normalmente sem bloqueio. Para ativar Google Drive/Calendar, copie o arquivo token.json para esta pasta.");
            } else {
                println!("🔑 credentials.json detectado. Abrindo navegador para autorizar Google Drive e Google Calendar...");
                match get_google_access_token(&cfg, false, true).await {
                    Ok(_) => {
                        println!("✅ Autorizado com sucesso! Google Drive e Google Calendar conectados.")
                    }
                    Err(err) => println!("⚠️ Não foi possível autorizar agora: {}", err),
                }
            }
        } else {
            let msg = st
                .get("mensagem")
                .and_then(|v| v.as_str())
                .unwrap_or("Não configurado.");
            println!("ℹ️ Google Drive / Agenda: {}", msg);
        }
    }

    // 2. INICIALIZAÇÃO DO BANCO SQLITE (com migração automática idempotente)
    if let Err(e) = db::init_db(&cfg) {
        eprintln!("❌ Erro ao inicializar banco de dados SQLite: {}", e);
        std::process::exit(1);
    }

    // 3. ABERTURA AUTOMÁTICA DO NAVEGADOR (apenas desktop local)
    if !skip_browser {
        let port = cfg.port;
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1200)).await;
            let url = format!("http://127.0.0.1:{}", port);
            println!("\n🚀 Abrindo {} no seu navegador...", url);
            let _ = std::process::Command::new("xdg-open").arg(&url).spawn();
        });
    }

    // 4. CONFIGURAÇÃO DO ROUTER AXUM
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::PATCH,
            Method::OPTIONS,
        ])
        .allow_headers(Any);

    let app = Router::new()
        // Autenticação e Conta
        .route("/api/auth/me", get(handlers::auth_me))
        .route("/api/auth/registrar", post(handlers::auth_registrar))
        .route("/api/auth/login", post(handlers::auth_login))
        .route(
            "/api/auth/definirSenhaInicial",
            post(handlers::auth_definir_senha_inicial),
        )
        .route("/api/auth/logout", post(handlers::auth_logout))
        .route("/api/auth/alterarSenha", post(handlers::auth_alterar_senha))
        .route(
            "/api/auth/atualizarPerfil",
            post(handlers::auth_atualizar_perfil),
        )
        // Arquivos, Importação, Backup, Drive e Rede
        .route("/uploads/*filename", get(handlers::servir_upload))
        .route("/api/importarPlanilha", post(handlers::importar_planilha))
        .route("/api/exportarBackup", get(handlers::exportar_backup))
        .route("/api/statusDrive", get(handlers::rota_status_drive))
        .route("/api/sincronizarDrive", post(handlers::rota_sincronizar_drive))
        .route("/api/restaurarDrive", post(handlers::rota_restaurar_drive))
        .route("/api/infoRede", get(handlers::rota_info_rede))
        // Configuração de APIs (AI Studio & Google Drive)
        .route("/api/apis/config", get(handlers::rota_get_apis_config))
        .route("/api/apis/gemini", post(handlers::rota_salvar_apis_gemini))
        .route(
            "/api/apis/gemini/modelos",
            post(handlers::rota_listar_modelos_gemini),
        )
        .route(
            "/api/apis/gemini/testar",
            post(handlers::rota_testar_gemini),
        )
        .route(
            "/api/apis/drive/config",
            post(handlers::rota_salvar_drive_config),
        )
        .route(
            "/api/apis/drive/autorizar",
            post(handlers::rota_autorizar_drive),
        )
        .route(
            "/api/apis/drive/callback",
            get(handlers::rota_callback_drive),
        )
        .route(
            "/api/apis/drive/concluir",
            post(handlers::rota_concluir_drive),
        )
        .route(
            "/api/apis/drive/desconectar",
            post(handlers::rota_desconectar_drive),
        )
        // RPC genérico (48 funções)
        .route("/api/:func_name", post(handlers::generic_api_endpoint))
        // Ícones e manifesto públicos (PWA / favicon)
        .route("/favicon.ico", get(handlers::favicon_ico))
        .route("/favicon.svg", get(handlers::favicon_svg))
        .route("/apple-touch-icon.png", get(handlers::apple_touch_icon))
        .route(
            "/manifest.webmanifest",
            get(handlers::manifest_webmanifest),
        )
        .route("/static/:filename", get(handlers::servir_static_publico))
        // Frontend SPA
        .route("/", get(handlers::home))
        .layer(DefaultBodyLimit::max(50 * 1024 * 1024))
        .layer(cors)
        .with_state(cfg.clone());

    let addr = SocketAddr::from(([0, 0, 0, 0], cfg.port));
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("❌ Falha ao escutar em {}: {}", addr, e);
            std::process::exit(1);
        }
    };
    println!("✅ Servidor Rust escutando em http://0.0.0.0:{}", cfg.port);

    if let Err(e) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        eprintln!("⚠️ Erro no servidor HTTP: {}", e);
    }

    // 5. BACKUP AUTOMÁTICO AO ENCERRAR
    if !skip_sync {
        println!("\n{}", "=".repeat(65));
        println!("💾 [Encerramento] Gravando backup de segurança dos seus dados...");
        let st = status_drive(&cfg);
        let status_str = st.get("status").and_then(|v| v.as_str()).unwrap_or("");
        if status_str == "conectado" {
            println!("☁️ Enviando banco de dados e imagens para o Google Drive...");
            let res = enviar_backup_para_drive(&cfg).await;
            let ok = res
                .get("success")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let msg = res.get("message").and_then(|v| v.as_str()).unwrap_or("");
            if ok {
                println!("✅ {}", msg);
            } else {
                println!("⚠️ {}", msg);
            }
        } else {
            match criar_pacote_backup_local(&cfg) {
                Ok(zip_path) => {
                    let fname = zip_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("backup.zip");
                    println!("📁 Backup local salvo com segurança em: {}", fname);
                    println!("ℹ️ Para ativar o envio automático ao Google Drive, configure o credentials.json.");
                }
                Err(e) => println!("⚠️ Erro ao gerar backup no encerramento: {}", e),
            }
        }
        println!("👋 Servidor encerrado. Bons estudos!");
        println!("{}", "=".repeat(65));
    }
}
