use axum::body::Bytes;
use axum::extract::{Multipart, Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use chrono::{Local, Utc};
use regex::Regex;
use rusqlite::params;
use serde_json::{json, Value};
use std::fs;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::auth::{
    self, clear_cookie_header_value, criar_sessao, extrair_token_headers, hash_senha,
    normalizar_email, obter_usuario_request, revogar_sessao, set_cookie_header_value,
    tem_migracao_pendente, validar_email, verificar_senha, UserPublic,
};
use crate::config::{obter_ip_rede_local, AppConfig};
use crate::db::{
    self, adicionar_categoria, adicionar_subcategoria, alternar_registro_habito_db,
    atualizar_compartilhamento_db, buscar_usuarios_compartilhamento_db, editar_categoria,
    editar_subcategoria, excluir_categoria, excluir_habito_db, excluir_midia_db,
    excluir_subcategoria, gerar_id_unico, get_config, get_connection, get_dashboard,
    get_grafo_conhecimento, get_habitos_dados, get_todas_categorias, get_todas_midias,
    get_todas_subcategorias, is_quadrante_eisenhower, json_i64, json_opt_str, json_str,
    listar_compartilhamentos_db, obter_categorias_dono_db, obter_itens_acessiveis_generic,
    obter_permissoes_recurso, pode_criar_no_espaco, remover_compartilhamentos_do_item,
    revogar_compartilhamento_db, salvar_compartilhamento_db, salvar_habito_db,
    salvar_meta_leitura_db, salvar_midia_db, seed_usuario_padrao, set_config, val_to_i64,
    val_to_string,
};
use crate::gcalendar_sync::{obter_eventos_google_calendar, sincronizar_tarefas_google_calendar};
use crate::gdrive_sync::{enviar_backup_para_drive, restaurar_backup_do_drive, status_drive};
use crate::google_auth::{concluir_oauth_web, iniciar_oauth_web, processar_callback_oauth_web};
use crate::importer::{exportar_todos_dados, importar_arquivo_json, importar_arquivo_xlsx};
use crate::media_fetcher::buscar_metadados_midia;

pub type SharedState = Arc<AppConfig>;

fn clean_filename_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[^a-zA-Z0-9_.-]").unwrap())
}

fn md_fence_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"```(html|json)?").unwrap())
}

fn json_resp(status: StatusCode, body: Value) -> Response {
    (status, Json(body)).into_response()
}

fn json_resp_with_cookie(status: StatusCode, body: Value, cookie_val: String) -> Response {
    let mut resp = (status, Json(body)).into_response();
    if let Ok(hv) = HeaderValue::from_str(&cookie_val) {
        resp.headers_mut().insert(header::SET_COOKIE, hv);
    }
    resp
}

fn nao_autenticado_response() -> Response {
    json_resp(
        StatusCode::UNAUTHORIZED,
        json!({
            "error": "Não autenticado.",
            "message": "Faça login para continuar.",
            "requireAuth": true,
        }),
    )
}

fn parse_body_obj(bytes: &Bytes) -> Value {
    serde_json::from_slice::<Value>(bytes)
        .ok()
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}))
}

fn salvar_arquivo_base64(cfg: &AppConfig, file_obj: &Value) -> Value {
    let raw_data = json_str(file_obj, "data", "");
    if raw_data.is_empty() {
        return json!({"url": "", "name": "", "directUrl": ""});
    }
    let b64 = raw_data
        .split_once(',')
        .map(|(_, r)| r)
        .unwrap_or(&raw_data)
        .trim();

    let Ok(file_bytes) = BASE64_STD.decode(b64) else {
        return json!({"url": "", "name": "", "directUrl": ""});
    };

    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let original_name = json_opt_str(file_obj, "fileName")
        .unwrap_or_else(|| format!("FILE_{}.dat", ms));
    let clean_name = clean_filename_regex()
        .replace_all(&original_name, "_")
        .to_string();
    let unique_name = format!("{}_{}", ms, clean_name);
    let filepath = cfg.uploads_dir.join(&unique_name);

    let _ = fs::create_dir_all(&cfg.uploads_dir);
    let _ = fs::write(&filepath, &file_bytes);

    let url = format!("/uploads/{}", unique_name);
    json!({
        "url": url,
        "name": original_name,
        "directUrl": url,
    })
}

fn user_agent_from_headers(headers: &HeaderMap) -> String {
    headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string()
}

// ================= ROTAS DE AUTENTICAÇÃO E CONTA =================

pub async fn auth_me(State(cfg): State<SharedState>, headers: HeaderMap) -> Response {
    if let Some(user) = obter_usuario_request(&cfg, &headers) {
        return json_resp(StatusCode::OK, json!({"authenticated": true, "user": user}));
    }
    json_resp(
        StatusCode::OK,
        json!({
            "authenticated": false,
            "hasPendingMigration": tem_migracao_pendente(&cfg),
        }),
    )
}

pub async fn auth_registrar(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    let body = parse_body_obj(&bytes);
    let nome = json_str(&body, "nome", "").trim().to_string();
    let email = normalizar_email(&json_str(&body, "email", ""));
    let senha = json_str(&body, "senha", "");

    if !validar_email(&email) {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "Informe um e-mail válido."}),
        );
    }
    if senha.chars().count() < 6 {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "A senha deve ter pelo menos 6 caracteres."}),
        );
    }

    let Ok(conn) = get_connection(&cfg) else {
        return json_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"success": false, "message": "Erro ao conectar ao banco."}),
        );
    };

    let existente = conn
        .query_row(
            "SELECT id, nome, precisa_definir_senha FROM usuarios WHERE email = ?1",
            params![email],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2).unwrap_or(0),
                ))
            },
        )
        .ok();

    let ua = user_agent_from_headers(&headers);

    if let Some((ex_id, ex_nome, precisa)) = existente {
        if precisa == 1 {
            let nome_final = if nome.is_empty() { ex_nome } else { nome };
            let Ok(hashed) = hash_senha(&senha) else {
                return json_resp(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({"success": false, "message": "Erro ao gerar hash de senha."}),
                );
            };
            let _ = conn.execute(
                "UPDATE usuarios SET nome = ?1, senha_hash = ?2, precisa_definir_senha = 0 WHERE id = ?3",
                params![nome_final, hashed, ex_id],
            );
            let user = conn
                .query_row(
                    "SELECT id, email, nome, is_admin, criado_em FROM usuarios WHERE id = ?1",
                    params![ex_id],
                    |r| {
                        Ok(UserPublic {
                            id: r.get(0)?,
                            email: r.get(1)?,
                            nome: r.get(2)?,
                            is_admin: r.get::<_, i64>(3).unwrap_or(0) != 0,
                            criado_em: r.get(4)?,
                        })
                    },
                )
                .ok();
            drop(conn);
            if let Some(user) = user {
                if let Ok(token) = criar_sessao(&cfg, user.id, &ua) {
                    return json_resp_with_cookie(
                        StatusCode::OK,
                        json!({
                            "success": true,
                            "migrated": true,
                            "user": user,
                            "message": "Conta ativada com sucesso! Todos os seus dados foram carregados.",
                        }),
                        set_cookie_header_value(&token),
                    );
                }
            }
        }
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "Este e-mail já está cadastrado."}),
        );
    }

    if nome.is_empty() {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "Informe seu nome completo."}),
        );
    }

    let is_admin: i64 = if email == cfg.default_owner_email { 1 } else { 0 };
    let agora_iso = Utc::now().to_rfc3339();
    let Ok(hashed) = hash_senha(&senha) else {
        return json_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"success": false, "message": "Erro ao gerar hash de senha."}),
        );
    };

    if let Err(e) = conn.execute(
        "INSERT INTO usuarios (email, nome, senha_hash, precisa_definir_senha, is_admin, criado_em) VALUES (?1, ?2, ?3, 0, ?4, ?5)",
        params![email, nome, hashed, is_admin, agora_iso],
    ) {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": e.to_string()}),
        );
    }
    let new_user_id = conn.last_insert_rowid();
    let _ = seed_usuario_padrao(&conn, new_user_id);

    let user = UserPublic {
        id: new_user_id,
        email,
        nome,
        is_admin: is_admin != 0,
        criado_em: agora_iso,
    };
    drop(conn);

    match criar_sessao(&cfg, user.id, &ua) {
        Ok(token) => json_resp_with_cookie(
            StatusCode::OK,
            json!({
                "success": true,
                "user": user,
                "message": "Conta criada com sucesso!",
            }),
            set_cookie_header_value(&token),
        ),
        Err(e) => json_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"success": false, "message": e}),
        ),
    }
}

pub async fn auth_login(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    let body = parse_body_obj(&bytes);
    let email = normalizar_email(&json_str(&body, "email", ""));
    let senha = json_str(&body, "senha", "");

    if email.is_empty() {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "Informe seu e-mail."}),
        );
    }

    let Ok(conn) = get_connection(&cfg) else {
        return json_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"success": false, "message": "Erro ao conectar ao banco."}),
        );
    };

    let row = conn
        .query_row(
            "SELECT id, email, nome, senha_hash, precisa_definir_senha, is_admin, criado_em FROM usuarios WHERE email = ?1",
            params![email],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    r.get::<_, i64>(4).unwrap_or(0),
                    r.get::<_, i64>(5).unwrap_or(0),
                    r.get::<_, String>(6).unwrap_or_default(),
                ))
            },
        )
        .ok();
    drop(conn);

    let Some((uid, uemail, unome, senha_hash, precisa, is_admin, criado_em)) = row else {
        return json_resp(
            StatusCode::UNAUTHORIZED,
            json!({"success": false, "message": "E-mail ou senha incorretos."}),
        );
    };

    if precisa == 1 {
        return json_resp(
            StatusCode::OK,
            json!({
                "success": false,
                "requirePasswordSetup": true,
                "email": uemail,
                "nome": unome,
                "message": "Conta migrada encontrada! Defina sua senha de primeiro acesso para liberar seus dados.",
            }),
        );
    }

    if !verificar_senha(&senha, &senha_hash) {
        return json_resp(
            StatusCode::UNAUTHORIZED,
            json!({"success": false, "message": "E-mail ou senha incorretos."}),
        );
    }

    let user = UserPublic {
        id: uid,
        email: uemail,
        nome: unome,
        is_admin: is_admin != 0,
        criado_em,
    };
    let ua = user_agent_from_headers(&headers);
    match criar_sessao(&cfg, user.id, &ua) {
        Ok(token) => json_resp_with_cookie(
            StatusCode::OK,
            json!({"success": true, "user": user}),
            set_cookie_header_value(&token),
        ),
        Err(e) => json_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"success": false, "message": e}),
        ),
    }
}

pub async fn auth_definir_senha_inicial(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    let body = parse_body_obj(&bytes);
    let email = normalizar_email(&json_str(&body, "email", ""));
    let senha = json_str(&body, "senha", "");
    let nome = json_str(&body, "nome", "").trim().to_string();

    if !validar_email(&email) {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "Informe um e-mail válido."}),
        );
    }
    if senha.chars().count() < 6 {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "A senha deve ter pelo menos 6 caracteres."}),
        );
    }

    let Ok(conn) = get_connection(&cfg) else {
        return json_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"success": false, "message": "Erro ao conectar ao banco."}),
        );
    };

    let row = conn
        .query_row(
            "SELECT id, nome, precisa_definir_senha, is_admin, criado_em FROM usuarios WHERE email = ?1",
            params![email],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2).unwrap_or(0),
                    r.get::<_, i64>(3).unwrap_or(0),
                    r.get::<_, String>(4).unwrap_or_default(),
                ))
            },
        )
        .ok();

    let Some((uid, old_nome, precisa, is_admin, criado_em)) = row else {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "Esta conta não está pendente de definição inicial de senha."}),
        );
    };
    if precisa != 1 {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "Esta conta não está pendente de definição inicial de senha."}),
        );
    }

    let nome_final = if nome.is_empty() { old_nome } else { nome };
    let Ok(hashed) = hash_senha(&senha) else {
        return json_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"success": false, "message": "Erro ao gerar hash de senha."}),
        );
    };

    let _ = conn.execute(
        "UPDATE usuarios SET nome = ?1, senha_hash = ?2, precisa_definir_senha = 0 WHERE id = ?3",
        params![nome_final, hashed, uid],
    );
    drop(conn);

    let user = UserPublic {
        id: uid,
        email,
        nome: nome_final,
        is_admin: is_admin != 0,
        criado_em,
    };
    let ua = user_agent_from_headers(&headers);
    match criar_sessao(&cfg, user.id, &ua) {
        Ok(token) => json_resp_with_cookie(
            StatusCode::OK,
            json!({
                "success": true,
                "user": user,
                "message": "Senha definida com sucesso! Seus dados estão prontos.",
            }),
            set_cookie_header_value(&token),
        ),
        Err(e) => json_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"success": false, "message": e}),
        ),
    }
}

pub async fn auth_logout(State(cfg): State<SharedState>, headers: HeaderMap) -> Response {
    if let Some(token) = extrair_token_headers(&headers) {
        revogar_sessao(&cfg, &token);
    }
    json_resp_with_cookie(
        StatusCode::OK,
        json!({"success": true}),
        clear_cookie_header_value(),
    )
}

pub async fn auth_alterar_senha(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    let body = parse_body_obj(&bytes);
    let senha_atual = json_str(&body, "senhaAtual", "");
    let nova_senha = json_str(&body, "novaSenha", "");

    if nova_senha.chars().count() < 6 {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "A nova senha deve ter pelo menos 6 caracteres."}),
        );
    }

    let Ok(conn) = get_connection(&cfg) else {
        return json_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"success": false, "message": "Erro ao conectar ao banco."}),
        );
    };

    let senha_hash: Option<String> = conn
        .query_row(
            "SELECT senha_hash FROM usuarios WHERE id = ?1",
            params![user.id],
            |r| r.get(0),
        )
        .ok();

    if !senha_hash
        .as_deref()
        .map(|h| verificar_senha(&senha_atual, h))
        .unwrap_or(false)
    {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "Senha atual incorreta."}),
        );
    }

    let Ok(novo_hash) = hash_senha(&nova_senha) else {
        return json_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"success": false, "message": "Erro ao gerar hash de senha."}),
        );
    };
    let _ = conn.execute(
        "UPDATE usuarios SET senha_hash = ?1 WHERE id = ?2",
        params![novo_hash, user.id],
    );
    json_resp(
        StatusCode::OK,
        json!({"success": true, "message": "Senha alterada com sucesso!"}),
    )
}

pub async fn auth_atualizar_perfil(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    let Some(mut user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    let body = parse_body_obj(&bytes);
    let nome = json_str(&body, "nome", "").trim().to_string();
    if nome.is_empty() {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "Informe um nome válido."}),
        );
    }

    let Ok(conn) = get_connection(&cfg) else {
        return json_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"success": false, "message": "Erro ao conectar ao banco."}),
        );
    };
    let _ = conn.execute(
        "UPDATE usuarios SET nome = ?1 WHERE id = ?2",
        params![nome, user.id],
    );
    user.nome = nome;
    json_resp(
        StatusCode::OK,
        json!({
            "success": true,
            "user": user,
            "message": "Perfil atualizado com sucesso!",
        }),
    )
}

// ================= ROTAS PROTEGIDAS DE ARQUIVOS, IMPORTAÇÃO E BACKUP =================

pub async fn servir_upload(
    State(cfg): State<SharedState>,
    AxumPath(filename): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    if obter_usuario_request(&cfg, &headers).is_none() {
        return nao_autenticado_response();
    }

    let Ok(uploads_real) = fs::canonicalize(&cfg.uploads_dir) else {
        return json_resp(
            StatusCode::NOT_FOUND,
            json!({"error": "Arquivo não encontrado."}),
        );
    };

    let candidate = uploads_real.join(&filename);
    let target_real = match fs::canonicalize(&candidate) {
        Ok(p) => p,
        Err(_) => {
            // Verifica se tentativa de path traversal para diretório fora de uploads
            if filename.contains("..") {
                return json_resp(StatusCode::FORBIDDEN, json!({"error": "Acesso negado."}));
            }
            return json_resp(
                StatusCode::NOT_FOUND,
                json!({"error": "Arquivo não encontrado."}),
            );
        }
    };

    if !target_real.starts_with(&uploads_real) || target_real == uploads_real {
        return json_resp(StatusCode::FORBIDDEN, json!({"error": "Acesso negado."}));
    }
    if !target_real.is_file() {
        return json_resp(
            StatusCode::NOT_FOUND,
            json!({"error": "Arquivo não encontrado."}),
        );
    }

    match fs::read(&target_real) {
        Ok(data) => {
            let mime = mime_guess::from_path(&target_real)
                .first_or_octet_stream()
                .to_string();
            let mut resp = (StatusCode::OK, data).into_response();
            if let Ok(hv) = HeaderValue::from_str(&mime) {
                resp.headers_mut().insert(header::CONTENT_TYPE, hv);
            }
            resp
        }
        Err(_) => json_resp(
            StatusCode::NOT_FOUND,
            json!({"error": "Arquivo não encontrado."}),
        ),
    }
}

pub async fn importar_planilha(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };

    let mut file_name = String::from("import.dat");
    let mut file_bytes: Option<Vec<u8>> = None;

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "arquivo" || file_bytes.is_none() {
            if let Some(fname) = field.file_name() {
                file_name = std::path::Path::new(fname)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("import.dat")
                    .to_string();
            }
            if let Ok(data) = field.bytes().await {
                file_bytes = Some(data.to_vec());
                if name == "arquivo" {
                    break;
                }
            }
        }
    }

    let Some(content) = file_bytes else {
        return json_resp(
            StatusCode::OK,
            json!({"success": false, "message": "Erro ao importar: nenhum arquivo enviado."}),
        );
    };

    let nome_lower = file_name.to_lowercase();
    let temp_path = cfg
        .base_dir
        .join(format!("temp_upload_{}_{}", user.id, file_name));

    if let Err(e) = fs::write(&temp_path, &content) {
        return json_resp(
            StatusCode::OK,
            json!({"success": false, "message": format!("Erro ao importar: {}", e)}),
        );
    }

    let cfg_clone = cfg.clone();
    let tp_clone = temp_path.clone();
    let uid = user.id;

    let res = if nome_lower.ends_with(".xlsx") {
        tokio::task::spawn_blocking(move || importar_arquivo_xlsx(&cfg_clone, &tp_clone, uid))
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
    } else if nome_lower.ends_with(".json") {
        tokio::task::spawn_blocking(move || importar_arquivo_json(&cfg_clone, &tp_clone, uid))
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
    } else {
        let _ = fs::remove_file(&temp_path);
        return json_resp(
            StatusCode::OK,
            json!({"success": false, "message": "Formato inválido. Envie um arquivo .xlsx ou .json."}),
        );
    };

    let _ = fs::remove_file(&temp_path);

    match res {
        Ok(resumo) => {
            let total = resumo.total();
            let msg = format!(
                "Importação concluída com sucesso! Total de {} registos importados (Anotações: {}, Tarefas: {}, Cursos: {}, Flashcards: {}, Pomodoros: {}, Categorias: {}).",
                total,
                resumo.anotacoes,
                resumo.tarefas,
                resumo.cursos,
                resumo.flashcards,
                resumo.pomodoro,
                resumo.categorias
            );
            json_resp(
                StatusCode::OK,
                json!({"success": true, "message": msg, "resumo": resumo}),
            )
        }
        Err(e) => json_resp(
            StatusCode::OK,
            json!({"success": false, "message": format!("Erro ao importar: {}", e)}),
        ),
    }
}

pub async fn exportar_backup(State(cfg): State<SharedState>, headers: HeaderMap) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    let dados = exportar_todos_dados(&cfg, user.id);
    let fname = format!(
        "attachment; filename=study_hub_backup_{}.json",
        Local::now().format("%Y%m%d_%H%M%S")
    );
    let mut resp = (StatusCode::OK, Json(dados)).into_response();
    if let Ok(hv) = HeaderValue::from_str(&fname) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, hv);
    }
    resp
}

pub async fn rota_status_drive(State(cfg): State<SharedState>, headers: HeaderMap) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    let mut res = status_drive(&cfg);
    if let Some(map) = res.as_object_mut() {
        map.insert("isAdmin".to_string(), Value::Bool(user.is_admin));
    }
    json_resp(StatusCode::OK, res)
}

pub async fn rota_sincronizar_drive(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    if !user.is_admin {
        return json_resp(
            StatusCode::FORBIDDEN,
            json!({"success": false, "message": "Apenas o administrador pode executar backup do servidor no Google Drive."}),
        );
    }
    let res = enviar_backup_para_drive(&cfg).await;
    json_resp(StatusCode::OK, res)
}

pub async fn rota_restaurar_drive(State(cfg): State<SharedState>, headers: HeaderMap) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    if !user.is_admin {
        return json_resp(
            StatusCode::FORBIDDEN,
            json!({"success": false, "message": "Apenas o administrador pode restaurar backup do servidor do Google Drive."}),
        );
    }
    let res = restaurar_backup_do_drive(&cfg).await;
    json_resp(StatusCode::OK, res)
}

fn build_info_rede(cfg: &AppConfig) -> Value {
    let ip = obter_ip_rede_local();
    let porta = cfg.port;
    json!({
        "ip": ip,
        "porta": porta,
        "urlRede": format!("http://{}:{}", ip, porta),
        "urlLocal": format!("http://127.0.0.1:{}", porta),
    })
}

pub async fn rota_info_rede(State(cfg): State<SharedState>, headers: HeaderMap) -> Response {
    if obter_usuario_request(&cfg, &headers).is_none() {
        return nao_autenticado_response();
    }
    json_resp(StatusCode::OK, build_info_rede(&cfg))
}

// ================= ROTAS DE CONFIGURAÇÃO DE APIs (AI STUDIO & GOOGLE DRIVE) =================

const DEFAULT_GEMINI_MODEL: &str = "gemini-2.5-flash";

fn gemini_modelos_padrao() -> Value {
    json!([
        {"id": "gemini-2.5-flash", "name": "Gemini 2.5 Flash", "description": "Rápido e equilibrado (recomendado)"},
        {"id": "gemini-2.5-pro", "name": "Gemini 2.5 Pro", "description": "Raciocínio avançado e sínteses profundas"},
        {"id": "gemini-2.5-flash-lite", "name": "Gemini 2.5 Flash-Lite", "description": "Ultra leve e econômico"},
        {"id": "gemini-2.0-flash", "name": "Gemini 2.0 Flash", "description": "Geração anterior rápida e estável"},
        {"id": "gemini-1.5-pro", "name": "Gemini 1.5 Pro", "description": "Contexto longo clássico"},
        {"id": "gemini-1.5-flash", "name": "Gemini 1.5 Flash", "description": "Leve e econômico (legado)"}
    ])
}

fn sanitizar_modelo_gemini(raw: &str) -> String {
    let trimmed = raw.trim();
    let m = trimmed.strip_prefix("models/").unwrap_or(trimmed);
    let valido = m.len() >= 2
        && m.len() <= 100
        && m.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if valido {
        m.to_string()
    } else {
        DEFAULT_GEMINI_MODEL.to_string()
    }
}

fn mascarar_segredo(raw: &str) -> String {
    let v = raw.trim();
    if v.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = v.chars().collect();
    if chars.len() <= 8 {
        return "•".repeat(chars.len());
    }
    let prefix: String = chars[..4].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{}••••••{}", prefix, suffix)
}

fn obter_chave_e_fonte_gemini(cfg: &AppConfig, user_id: i64) -> (String, &'static str) {
    if let Some(db_key) = get_config(cfg, user_id, "GEMINI_API_KEY") {
        let trimmed = db_key.trim().to_string();
        if !trimmed.is_empty() {
            return (trimmed, "db");
        }
    }
    if let Some(env_key) = cfg.gemini_api_key_env() {
        return (env_key, "env");
    }
    (String::new(), "none")
}

fn resumo_config_gemini(cfg: &AppConfig, user_id: i64) -> Value {
    let (key, source) = obter_chave_e_fonte_gemini(cfg, user_id);
    let modelo_raw = get_config(cfg, user_id, "GEMINI_MODEL")
        .filter(|s| !s.trim().is_empty())
        .or_else(|| cfg.gemini_model_env())
        .unwrap_or_else(|| DEFAULT_GEMINI_MODEL.to_string());
    let modelo = sanitizar_modelo_gemini(&modelo_raw);
    json!({
        "hasKey": !key.is_empty(),
        "keySource": source,
        "maskedKey": mascarar_segredo(&key),
        "model": modelo,
        "defaultModel": DEFAULT_GEMINI_MODEL,
        "modelosSugeridos": gemini_modelos_padrao(),
    })
}

fn resumo_config_drive(cfg: &AppConfig) -> Value {
    let st = status_drive(cfg);
    let cred_path = cfg.credentials_path();
    let token_path = cfg.token_path();
    let tem_cred = cred_path.exists();
    let tem_token = token_path.exists();

    let cred_info = if tem_cred {
        let file_name = cred_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("credentials.json")
            .to_string();
        match fs::read_to_string(&cred_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        {
            Some(raw) => {
                let (client_type, sec) = if let Some(inst) = raw.get("installed") {
                    ("installed", inst)
                } else if let Some(web) = raw.get("web") {
                    ("web", web)
                } else {
                    ("desconhecido", &Value::Null)
                };
                let project_id = sec.get("project_id").and_then(|v| v.as_str()).unwrap_or("");
                let client_id = sec.get("client_id").and_then(|v| v.as_str()).unwrap_or("");
                json!({
                    "clientType": client_type,
                    "projectId": project_id,
                    "clientIdMasked": mascarar_segredo(client_id),
                    "fileName": file_name,
                })
            }
            None => json!({
                "clientType": "invalido",
                "projectId": "",
                "clientIdMasked": "",
                "fileName": file_name,
            }),
        }
    } else {
        Value::Null
    };

    let token_info = if tem_token {
        let file_name = token_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("token.json")
            .to_string();
        match fs::read_to_string(&token_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        {
            Some(td) => {
                let scopes = td
                    .get("scopes")
                    .cloned()
                    .unwrap_or_else(|| Value::Array(Vec::new()));
                let expiry = td.get("expiry").and_then(|v| v.as_str()).unwrap_or("");
                let has_refresh = td
                    .get("refresh_token")
                    .and_then(|v| v.as_str())
                    .map(|s| !s.is_empty())
                    .unwrap_or(false);
                json!({
                    "scopes": scopes,
                    "expiry": expiry,
                    "hasRefreshToken": has_refresh,
                    "fileName": file_name,
                })
            }
            None => json!({
                "scopes": [],
                "expiry": "",
                "hasRefreshToken": false,
                "fileName": file_name,
            }),
        }
    } else {
        Value::Null
    };

    json!({
        "status": st.get("status").and_then(|v| v.as_str()).unwrap_or("nao_configurado"),
        "mensagem": st.get("mensagem").and_then(|v| v.as_str()).unwrap_or(""),
        "syncEnabled": cfg.is_drive_sync_enabled(),
        "folderName": cfg.drive_folder_name(),
        "hasCredentials": tem_cred,
        "credentialsInfo": cred_info,
        "hasToken": tem_token,
        "tokenInfo": token_info,
    })
}

pub async fn rota_get_apis_config(State(cfg): State<SharedState>, headers: HeaderMap) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    json_resp(
        StatusCode::OK,
        json!({
            "gemini": resumo_config_gemini(&cfg, user.id),
            "drive": resumo_config_drive(&cfg),
            "isAdmin": user.is_admin,
        }),
    )
}

pub async fn rota_salvar_apis_gemini(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
    body_bytes: Bytes,
) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    let body: Value = serde_json::from_slice(&body_bytes).unwrap_or_else(|_| json!({}));

    if body.get("clearKey").and_then(|v| v.as_bool()).unwrap_or(false) {
        set_config(&cfg, user.id, "GEMINI_API_KEY", "");
    } else if let Some(key) = body.get("apiKey").and_then(|v| v.as_str()) {
        let trimmed = key.trim();
        if !trimmed.is_empty() {
            set_config(&cfg, user.id, "GEMINI_API_KEY", trimmed);
        }
    }

    if let Some(model) = body.get("model").and_then(|v| v.as_str()) {
        if !model.trim().is_empty() {
            let limpo = sanitizar_modelo_gemini(model);
            set_config(&cfg, user.id, "GEMINI_MODEL", &limpo);
        }
    }

    json_resp(
        StatusCode::OK,
        json!({
            "success": true,
            "message": "Configurações do Google AI Studio salvas com sucesso!",
            "gemini": resumo_config_gemini(&cfg, user.id),
        }),
    )
}

pub async fn rota_listar_modelos_gemini(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
    body_bytes: Bytes,
) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    let body: Value = serde_json::from_slice(&body_bytes).unwrap_or_else(|_| json!({}));
    let body_key = body
        .get("apiKey")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    let api_key = if !body_key.is_empty() {
        body_key
    } else {
        obter_chave_e_fonte_gemini(&cfg, user.id).0
    };

    if api_key.is_empty() {
        return json_resp(
            StatusCode::OK,
            json!({
                "success": false,
                "modelos": gemini_modelos_padrao(),
                "message": "Informe ou salve uma API Key do AI Studio para consultar os modelos disponíveis na sua conta.",
            }),
        );
    }

    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models?key={}&pageSize=100",
        api_key
    );
    let resp = match cfg
        .http_client
        .get(&url)
        .timeout(Duration::from_secs(20))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return json_resp(
                StatusCode::OK,
                json!({
                    "success": false,
                    "modelos": gemini_modelos_padrao(),
                    "message": format!("Falha ao listar modelos do AI Studio: {}", e),
                }),
            );
        }
    };

    let data: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if let Some(err) = data.get("error") {
        let msg = err.get("message").and_then(|v| v.as_str()).unwrap_or("");
        return json_resp(
            StatusCode::OK,
            json!({
                "success": false,
                "modelos": gemini_modelos_padrao(),
                "message": format!("Erro ao consultar AI Studio: {}", msg),
            }),
        );
    }

    let mut modelos: Vec<(u8, String, Value)> = Vec::new();
    if let Some(arr) = data.get("models").and_then(|v| v.as_array()) {
        for m in arr {
            let suporta = m
                .get("supportedGenerationMethods")
                .and_then(|v| v.as_array())
                .map(|methods| {
                    methods
                        .iter()
                        .any(|x| x.as_str() == Some("generateContent"))
                })
                .unwrap_or(false);
            if !suporta {
                continue;
            }
            let raw_name = m.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let mid = raw_name.strip_prefix("models/").unwrap_or(raw_name).trim();
            if mid.is_empty() || mid.contains("embedding") || mid.contains("aqa") {
                continue;
            }
            let display_name = m
                .get("displayName")
                .and_then(|v| v.as_str())
                .unwrap_or(mid);
            let desc: String = m
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .chars()
                .take(120)
                .collect();
            let prio = if mid.starts_with("gemini-2.5") {
                0
            } else if mid.starts_with("gemini-2") {
                1
            } else {
                2
            };
            modelos.push((
                prio,
                mid.to_string(),
                json!({"id": mid, "name": display_name, "description": desc}),
            ));
        }
    }
    modelos.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let total = modelos.len();
    let lista_json: Value = if modelos.is_empty() {
        gemini_modelos_padrao()
    } else {
        Value::Array(modelos.into_iter().map(|(_, _, v)| v).collect())
    };

    json_resp(
        StatusCode::OK,
        json!({
            "success": true,
            "modelos": lista_json,
            "message": format!("{} modelos compatíveis carregados do Google AI Studio.", total),
        }),
    )
}

pub async fn rota_testar_gemini(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
    body_bytes: Bytes,
) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    let body: Value = serde_json::from_slice(&body_bytes).unwrap_or_else(|_| json!({}));
    let body_key = body
        .get("apiKey")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    let api_key = if !body_key.is_empty() {
        body_key
    } else {
        obter_chave_e_fonte_gemini(&cfg, user.id).0
    };
    if api_key.is_empty() {
        return json_resp(
            StatusCode::OK,
            json!({"success": false, "message": "Nenhuma API Key configurada para testar."}),
        );
    }

    let modelo_raw = body
        .get("model")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| get_config(&cfg, user.id, "GEMINI_MODEL").filter(|s| !s.trim().is_empty()))
        .or_else(|| cfg.gemini_model_env())
        .unwrap_or_else(|| DEFAULT_GEMINI_MODEL.to_string());
    let modelo = sanitizar_modelo_gemini(&modelo_raw);

    let inicio = Instant::now();
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
        modelo, api_key
    );
    let payload = json!({
        "contents": [{"parts": [{"text": "Responda apenas com a palavra OK."}]}],
        "generationConfig": {"maxOutputTokens": 16}
    });

    let resp = match cfg
        .http_client
        .post(&url)
        .json(&payload)
        .timeout(Duration::from_secs(25))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return json_resp(
                StatusCode::OK,
                json!({"success": false, "model": modelo, "message": format!("Erro ao testar conexão com {}: {}", modelo, e)}),
            );
        }
    };

    let latencia_ms = inicio.elapsed().as_millis() as u64;
    let data: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if let Some(err) = data.get("error") {
        let msg = err.get("message").and_then(|v| v.as_str()).unwrap_or("");
        return json_resp(
            StatusCode::OK,
            json!({
                "success": false,
                "model": modelo,
                "latencyMs": latencia_ms,
                "message": format!("Erro na API Gemini ({}): {}", modelo, msg),
            }),
        );
    }

    let texto = data
        .pointer("/candidates/0/content/parts/0/text")
        .and_then(|v| v.as_str())
        .unwrap_or("OK")
        .trim()
        .to_string();

    json_resp(
        StatusCode::OK,
        json!({
            "success": true,
            "model": modelo,
            "latencyMs": latencia_ms,
            "reply": if texto.is_empty() { "OK".to_string() } else { texto },
            "message": format!("Conexão confirmada com {} ({} ms)!", modelo, latencia_ms),
        }),
    )
}

pub async fn rota_salvar_drive_config(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
    body_bytes: Bytes,
) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    if !user.is_admin {
        return json_resp(
            StatusCode::FORBIDDEN,
            json!({"success": false, "message": "Apenas o administrador pode alterar as configurações da API do Google Drive."}),
        );
    }
    let body: Value = serde_json::from_slice(&body_bytes).unwrap_or_else(|_| json!({}));

    let mut env_updates: Vec<(&str, String)> = Vec::new();
    if let Some(sync_enabled) = body.get("syncEnabled").and_then(|v| v.as_bool()) {
        env_updates.push((
            "GOOGLE_DRIVE_SYNC_ENABLED",
            if sync_enabled { "true" } else { "false" }.to_string(),
        ));
    }
    if let Some(folder) = body.get("folderName").and_then(|v| v.as_str()) {
        let trimmed = folder.trim();
        if !trimmed.is_empty() {
            env_updates.push(("GOOGLE_DRIVE_FOLDER_NAME", trimmed.to_string()));
        }
    }

    if let Some(cred_raw) = body.get("credentialsJson").and_then(|v| v.as_str()) {
        let trimmed = cred_raw.trim();
        if !trimmed.is_empty() {
            let parsed: Value = match serde_json::from_str(trimmed) {
                Ok(v) => v,
                Err(e) => {
                    return json_resp(
                        StatusCode::BAD_REQUEST,
                        json!({"success": false, "message": format!("JSON inválido em credentials.json: {}", e)}),
                    );
                }
            };
            let sec = parsed.get("installed").or_else(|| parsed.get("web"));
            let valido = sec
                .map(|s| {
                    s.get("client_id").and_then(|v| v.as_str()).map(|x| !x.is_empty()).unwrap_or(false)
                        && s.get("client_secret").and_then(|v| v.as_str()).map(|x| !x.is_empty()).unwrap_or(false)
                })
                .unwrap_or(false);
            if !valido {
                return json_resp(
                    StatusCode::BAD_REQUEST,
                    json!({"success": false, "message": "credentials.json inválido: precisa conter a seção 'installed' ou 'web' com client_id e client_secret."}),
                );
            }
            let pretty = serde_json::to_string_pretty(&parsed).unwrap_or_else(|_| trimmed.to_string());
            if let Err(e) = fs::write(cfg.credentials_path(), pretty) {
                return json_resp(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({"success": false, "message": format!("Erro ao gravar credentials.json: {}", e)}),
                );
            }
        }
    }

    if !env_updates.is_empty() {
        if let Err(e) = cfg.atualizar_env_vars(&env_updates) {
            return json_resp(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({"success": false, "message": e}),
            );
        }
    }

    json_resp(
        StatusCode::OK,
        json!({
            "success": true,
            "message": "Configurações do Google Drive salvas com sucesso!",
            "drive": resumo_config_drive(&cfg),
        }),
    )
}

pub async fn rota_autorizar_drive(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
    body_bytes: Bytes,
) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    if !user.is_admin {
        return json_resp(
            StatusCode::FORBIDDEN,
            json!({"success": false, "message": "Apenas o administrador pode autorizar a conta do Google Drive."}),
        );
    }
    let body: Value = serde_json::from_slice(&body_bytes).unwrap_or_else(|_| json!({}));
    let origin = body.get("origin").and_then(|v| v.as_str()).unwrap_or("");

    match iniciar_oauth_web(&cfg, origin) {
        Ok((auth_url, state, redirect_uri, is_auto_callback)) => json_resp(
            StatusCode::OK,
            json!({
                "success": true,
                "authUrl": auth_url,
                "state": state,
                "redirectUri": redirect_uri,
                "isAutoCallback": is_auto_callback,
                "message": "Link de autorização gerado! Conclua o login na aba aberta no seu navegador.",
            }),
        ),
        Err(err) => json_resp(
            StatusCode::OK,
            json!({
                "success": false,
                "message": err,
                "drive": resumo_config_drive(&cfg),
            }),
        ),
    }
}

pub async fn rota_callback_drive(
    State(cfg): State<SharedState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Response {
    if let Some(err_google) = params.get("error").filter(|s| !s.trim().is_empty()) {
        let html = format!(
            "<html><body style='font-family:sans-serif;text-align:center;padding:40px;background:#F6F3EC;color:#1C1917'><h2>Autorização cancelada</h2><p>O Google retornou: {}</p></body></html>",
            err_google
        );
        return (StatusCode::BAD_REQUEST, Html(html)).into_response();
    }

    let code = params.get("code").map(|s| s.trim()).unwrap_or("");
    let state = params.get("state").map(|s| s.trim()).unwrap_or("");
    if code.is_empty() || state.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Html("<html><body style='font-family:sans-serif;text-align:center;padding:40px;background:#F6F3EC;color:#1C1917'><h2>Sessão OAuth inválida ou expirada</h2><p>Volte ao Study Hub e clique em <b>Autorizar / Reconectar</b> novamente.</p></body></html>".to_string()),
        )
            .into_response();
    }

    match processar_callback_oauth_web(&cfg, code, state).await {
        Ok(_) => Html(
            r#"<!DOCTYPE html><html lang="pt"><head><meta charset="UTF-8"><title>Study Hub — Google Conectado</title></head>
            <body style="font-family:system-ui,-apple-system,sans-serif;background:#F6F3EC;color:#1C1917;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0;padding:24px;">
              <div style="background:#FFFEFB;border:1px solid #E4DFD3;border-radius:16px;padding:32px;max-width:420px;text-align:center;box-shadow:0 8px 24px rgba(28,25,23,0.08);">
                <div style="font-size:36px;margin-bottom:10px;">✅</div>
                <h2 style="margin:0 0 8px;font-size:20px;">Google Drive &amp; Agenda conectados!</h2>
                <p style="margin:0 0 18px;font-size:14px;color:#57534E;">A autorização foi concluída com sucesso. Você já pode fechar esta aba e voltar ao Study Hub.</p>
                <button onclick="window.close()" style="background:#B84B28;color:#FFFEFB;border:none;border-radius:10px;padding:10px 18px;font-weight:600;cursor:pointer;">Fechar aba</button>
              </div>
              <script>try { if (window.opener) window.opener.postMessage({ type: 'study_hub_drive_oauth_ok' }, '*'); } catch(e) {}</script>
            </body></html>"#
                .to_string(),
        )
        .into_response(),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Html(format!(
                "<html><body style='font-family:sans-serif;text-align:center;padding:40px;background:#F6F3EC;color:#1C1917'><h2>Erro na autorização</h2><p>{}</p></body></html>",
                msg
            )),
        )
            .into_response(),
    }
}

pub async fn rota_concluir_drive(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
    body_bytes: Bytes,
) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    if !user.is_admin {
        return json_resp(
            StatusCode::FORBIDDEN,
            json!({"success": false, "message": "Apenas o administrador pode concluir a autorização do Google Drive."}),
        );
    }
    let body: Value = serde_json::from_slice(&body_bytes).unwrap_or_else(|_| json!({}));
    let raw = body
        .get("codeOrUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let state_in = body
        .get("state")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if raw.is_empty() {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "Cole a URL completa de redirecionamento ou o código retornado pelo Google."}),
        );
    }

    let mut code = raw.to_string();
    let mut state_found = state_in;
    if raw.contains("code=") {
        let query = raw.split_once('?').map(|(_, q)| q).unwrap_or(raw);
        let query = query.split('#').next().unwrap_or(query);
        code.clear();
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                let decoded = percent_encoding::percent_decode_str(v)
                    .decode_utf8_lossy()
                    .trim()
                    .to_string();
                if k == "code" {
                    code = decoded;
                } else if k == "state" && !decoded.is_empty() {
                    state_found = Some(decoded);
                }
            }
        }
    }

    if code.is_empty() {
        return json_resp(
            StatusCode::BAD_REQUEST,
            json!({"success": false, "message": "Não foi possível encontrar o parâmetro 'code' no texto colado."}),
        );
    }

    match concluir_oauth_web(&cfg, &code, state_found.as_deref()).await {
        Ok(msg) => json_resp(
            StatusCode::OK,
            json!({
                "success": true,
                "message": msg,
                "drive": resumo_config_drive(&cfg),
            }),
        ),
        Err(msg) => json_resp(
            StatusCode::OK,
            json!({
                "success": false,
                "message": msg,
                "drive": resumo_config_drive(&cfg),
            }),
        ),
    }
}

pub async fn rota_desconectar_drive(
    State(cfg): State<SharedState>,
    headers: HeaderMap,
    body_bytes: Bytes,
) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };
    if !user.is_admin {
        return json_resp(
            StatusCode::FORBIDDEN,
            json!({"success": false, "message": "Apenas o administrador pode desconectar o Google Drive."}),
        );
    }
    let body: Value = serde_json::from_slice(&body_bytes).unwrap_or_else(|_| json!({}));
    let token_path = cfg.token_path();
    if token_path.exists() {
        if let Err(e) = fs::remove_file(&token_path) {
            return json_resp(
                StatusCode::OK,
                json!({
                    "success": false,
                    "message": format!("Erro ao remover token.json: {}", e),
                    "drive": resumo_config_drive(&cfg),
                }),
            );
        }
    }
    if body
        .get("removerCredenciais")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        let cred_path = cfg.credentials_path();
        if cred_path.exists() {
            if let Err(e) = fs::remove_file(&cred_path) {
                return json_resp(
                    StatusCode::OK,
                    json!({
                        "success": false,
                        "message": format!("Token removido, mas erro ao remover credentials.json: {}", e),
                        "drive": resumo_config_drive(&cfg),
                    }),
                );
            }
        }
    }

    json_resp(
        StatusCode::OK,
        json!({
            "success": true,
            "message": "Sessão do Google Drive desconectada com sucesso.",
            "drive": resumo_config_drive(&cfg),
        }),
    )
}

fn servir_estatico_publico_impl(cfg: &AppConfig, filename: &str) -> Response {
    let media_type = match filename {
        "favicon.svg" => "image/svg+xml",
        "favicon.ico" => "image/x-icon",
        "apple-touch-icon.png" | "icon-192.png" | "icon-512.png" => "image/png",
        "manifest.webmanifest" => "application/manifest+json",
        "notion_ink.css" => "text/css; charset=utf-8",
        "ink_engine.js" | "notion_editor.js" => "application/javascript; charset=utf-8",
        _ => {
            return json_resp(
                StatusCode::NOT_FOUND,
                json!({"error": "Arquivo não encontrado."}),
            );
        }
    };

    let target = cfg.static_dir.join(filename);
    if !target.is_file() {
        return json_resp(
            StatusCode::NOT_FOUND,
            json!({"error": "Arquivo não encontrado."}),
        );
    }

    match fs::read(&target) {
        Ok(data) => {
            let mut resp = (StatusCode::OK, data).into_response();
            resp.headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(media_type));
            resp.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=86400"),
            );
            resp
        }
        Err(_) => json_resp(
            StatusCode::NOT_FOUND,
            json!({"error": "Arquivo não encontrado."}),
        ),
    }
}

pub async fn favicon_ico(State(cfg): State<SharedState>) -> Response {
    servir_estatico_publico_impl(&cfg, "favicon.ico")
}

pub async fn favicon_svg(State(cfg): State<SharedState>) -> Response {
    servir_estatico_publico_impl(&cfg, "favicon.svg")
}

pub async fn apple_touch_icon(State(cfg): State<SharedState>) -> Response {
    servir_estatico_publico_impl(&cfg, "apple-touch-icon.png")
}

pub async fn manifest_webmanifest(State(cfg): State<SharedState>) -> Response {
    servir_estatico_publico_impl(&cfg, "manifest.webmanifest")
}

pub async fn servir_static_publico(
    State(cfg): State<SharedState>,
    AxumPath(filename): AxumPath<String>,
) -> Response {
    servir_estatico_publico_impl(&cfg, &filename)
}

pub async fn home(State(cfg): State<SharedState>) -> Response {
    let mut index_path = cfg.static_dir.join("index.html");
    if !index_path.exists() {
        index_path = cfg.base_dir.join("Index.html");
    }
    match fs::read_to_string(&index_path) {
        Ok(html) => Html(html).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Erro ao carregar interface: {}", e),
        )
            .into_response(),
    }
}

// ================= HANDLERS CRUD / RPC (/api/:func_name) =================

fn api_get_anotacoes(cfg: &AppConfig, user: &UserPublic) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!([]);
    };
    let itens = obter_itens_acessiveis_generic(&conn, user.id, "anotacao", "", &[], |r| {
        let id: String = r.get("id")?;
        let uid: i64 = r.get("user_id")?;
        let materia: String = r.get::<_, Option<String>>("materia")?.unwrap_or_default();
        let obj = json!({
            "id": id,
            "data": r.get::<_, Option<String>>("data")?.unwrap_or_default(),
            "materia": materia,
            "subcategoria": r.get::<_, Option<String>>("subcategoria")?.unwrap_or_default(),
            "topico": r.get::<_, Option<String>>("topico")?.unwrap_or_default(),
            "conteudo": r.get::<_, Option<String>>("conteudo")?.unwrap_or_default(),
            "tags": r.get::<_, Option<String>>("tags")?.unwrap_or_default(),
            "link": r.get::<_, Option<String>>("link")?.unwrap_or_default(),
            "anexoNome": r.get::<_, Option<String>>("anexo_nome")?.unwrap_or_default(),
            "anexoUrl": r.get::<_, Option<String>>("anexo_url")?.unwrap_or_default(),
            "capaUrl": r.get::<_, Option<String>>("capa_url").ok().flatten().unwrap_or_default(),
            "capaPosicao": r.get::<_, Option<i64>>("capa_posicao").ok().flatten().unwrap_or(50),
            "icone": r.get::<_, Option<String>>("icone").ok().flatten().unwrap_or_default(),
            "blocosJson": r.get::<_, Option<String>>("blocos_json").ok().flatten().unwrap_or_default(),
            "desenhoOverlayJson": r.get::<_, Option<String>>("desenho_overlay_json").ok().flatten().unwrap_or_default(),
            "larguraPagina": r.get::<_, Option<String>>("largura_pagina").ok().flatten().filter(|s| !s.is_empty()).unwrap_or_else(|| "normal".to_string()),
        });
        Ok((obj, id, uid, materia))
    });

    let mut out = Vec::new();
    for (mut obj, perms, owner, shared_count) in itens {
        if let Some(m) = obj.as_object_mut() {
            m.insert("ownerId".into(), json!(owner.id));
            m.insert("ownerNome".into(), json!(owner.nome));
            m.insert("ownerEmail".into(), json!(owner.email));
            m.insert("compartilhado".into(), json!(!perms.is_owner));
            m.insert("compartilhadoComCount".into(), json!(shared_count));
            m.insert("permissoes".into(), json!(perms));
        }
        out.push(obj);
    }
    Value::Array(out)
}

fn api_salvar_anotacao(cfg: &AppConfig, user: &UserPublic, dados: &Value) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let uid = user.id;
    let mut anexo_nome = json_str(dados, "anexoNome", "");
    let mut anexo_url = json_str(dados, "anexoUrl", "");
    let materia = json_str(dados, "materia", "").trim().to_string();
    let subcategoria = json_str(dados, "subcategoria", "").trim().to_string();
    let aid = json_opt_str(dados, "id");

    if let Some(aid) = aid {
        let atual = conn
            .query_row(
                "SELECT user_id, materia, capa_url, capa_posicao, icone, desenho_overlay_json, largura_pagina FROM anotacoes WHERE id = ?1",
                params![aid],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                        r.get::<_, Option<i64>>(3)?.unwrap_or(50),
                        r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(6)?.unwrap_or_else(|| "normal".to_string()),
                    ))
                },
            )
            .ok();
        let Some((
            owner_id,
            old_materia,
            old_capa_url,
            old_capa_pos,
            old_icone,
            old_desenho_overlay,
            old_largura,
        )) = atual
        else {
            return json!({"success": false, "message": "Anotação não encontrada."});
        };

        let perms = obter_permissoes_recurso(&conn, uid, owner_id, "anotacao", &aid, &old_materia);
        let Some(perms) = perms.filter(|p| p.pode_editar) else {
            return json!({"success": false, "forbidden": true, "message": "Você não tem permissão para editar esta anotação."});
        };

        if !perms.is_owner && materia != old_materia {
            let perms_dest =
                obter_permissoes_recurso(&conn, uid, owner_id, "anotacao", &aid, &materia);
            if perms_dest.map(|p| !p.pode_editar).unwrap_or(true) {
                return json!({"success": false, "forbidden": true, "message": "Você não tem permissão para mover esta anotação para esta categoria."});
            }
        }

        if let Some(arq) = dados.get("arquivoData").filter(|v| v.is_object()) {
            let anexo = salvar_arquivo_base64(cfg, arq);
            anexo_nome = json_str(&anexo, "name", "");
            anexo_url = json_str(&anexo, "url", "");
        }

        if !materia.is_empty() && !subcategoria.is_empty() {
            let _ = conn.execute(
                "INSERT OR IGNORE INTO subcategorias (user_id, categoria, nome) VALUES (?1, ?2, ?3)",
                params![owner_id, materia, subcategoria],
            );
        }

        let capa_url = if dados.get("capaUrl").is_some() {
            json_str(dados, "capaUrl", "")
        } else {
            old_capa_url
        };
        let capa_posicao = json_i64(dados, "capaPosicao")
            .unwrap_or(old_capa_pos)
            .clamp(0, 100);
        let icone = if dados.get("icone").is_some() {
            json_str(dados, "icone", "")
        } else {
            old_icone
        };
        let blocos_json = if dados.get("blocosJson").is_some() {
            json_str(dados, "blocosJson", "")
        } else {
            String::new()
        };
        let desenho_overlay_json = if dados.get("desenhoOverlayJson").is_some() {
            json_str(dados, "desenhoOverlayJson", "")
        } else {
            old_desenho_overlay
        };
        let largura_raw = if dados.get("larguraPagina").is_some() {
            json_str(dados, "larguraPagina", "normal")
        } else {
            old_largura
        };
        let largura_pagina = if largura_raw == "wide" { "wide" } else { "normal" };

        if let Err(e) = conn.execute(
            "UPDATE anotacoes SET materia = ?1, subcategoria = ?2, topico = ?3, conteudo = ?4, tags = ?5, link = ?6, anexo_nome = ?7, anexo_url = ?8, capa_url = ?9, capa_posicao = ?10, icone = ?11, blocos_json = ?12, desenho_overlay_json = ?13, largura_pagina = ?14 WHERE id = ?15",
            params![
                materia,
                subcategoria,
                json_str(dados, "topico", ""),
                json_str(dados, "conteudo", ""),
                json_str(dados, "tags", ""),
                json_str(dados, "link", ""),
                anexo_nome,
                anexo_url,
                capa_url,
                capa_posicao,
                icone,
                blocos_json,
                desenho_overlay_json,
                largura_pagina,
                aid
            ],
        ) {
            return json!({"success": false, "message": e.to_string()});
        }
        return json!({"success": true, "message": "Anotação atualizada!", "id": aid});
    }

    let target_owner_id = json_i64(dados, "ownerUserId")
        .filter(|&v| v != 0)
        .unwrap_or(uid);
    if !pode_criar_no_espaco(&conn, uid, target_owner_id, "anotacao", &materia) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão de escrita para criar anotação neste espaço."});
    }

    if let Some(arq) = dados.get("arquivoData").filter(|v| v.is_object()) {
        let anexo = salvar_arquivo_base64(cfg, arq);
        anexo_nome = json_str(&anexo, "name", "");
        anexo_url = json_str(&anexo, "url", "");
    }

    if !materia.is_empty() && !subcategoria.is_empty() {
        let _ = conn.execute(
            "INSERT OR IGNORE INTO subcategorias (user_id, categoria, nome) VALUES (?1, ?2, ?3)",
            params![target_owner_id, materia, subcategoria],
        );
    }

    let novo_id = gerar_id_unico("NOTE");
    let data_atual = Local::now().format("%d/%m/%Y %H:%M").to_string();
    let capa_url = json_str(dados, "capaUrl", "");
    let capa_posicao = json_i64(dados, "capaPosicao").unwrap_or(50).clamp(0, 100);
    let icone = json_str(dados, "icone", "");
    let blocos_json = json_str(dados, "blocosJson", "");
    let desenho_overlay_json = json_str(dados, "desenhoOverlayJson", "");
    let largura_raw = json_str(dados, "larguraPagina", "normal");
    let largura_pagina = if largura_raw == "wide" { "wide" } else { "normal" };

    if let Err(e) = conn.execute(
        "INSERT INTO anotacoes (id, user_id, data, materia, subcategoria, topico, conteudo, tags, link, anexo_nome, anexo_url, capa_url, capa_posicao, icone, blocos_json, desenho_overlay_json, largura_pagina)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        params![
            novo_id,
            target_owner_id,
            data_atual,
            materia,
            subcategoria,
            json_str(dados, "topico", ""),
            json_str(dados, "conteudo", ""),
            json_str(dados, "tags", ""),
            json_str(dados, "link", ""),
            anexo_nome,
            anexo_url,
            capa_url,
            capa_posicao,
            icone,
            blocos_json,
            desenho_overlay_json,
            largura_pagina,
        ],
    ) {
        return json!({"success": false, "message": e.to_string()});
    }
    json!({"success": true, "message": "Anotação salva com sucesso!", "id": novo_id})
}

fn api_excluir_anotacao(cfg: &AppConfig, user: &UserPublic, aid: &str) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let atual = conn
        .query_row(
            "SELECT user_id, materia FROM anotacoes WHERE id = ?1",
            params![aid],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                ))
            },
        )
        .ok();
    let Some((owner_id, materia)) = atual else {
        return json!({"success": false, "message": "Anotação não encontrada."});
    };
    let perms = obter_permissoes_recurso(&conn, user.id, owner_id, "anotacao", aid, &materia);
    if perms.map(|p| !p.pode_excluir).unwrap_or(true) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para excluir esta anotação."});
    }
    let _ = conn.execute("DELETE FROM anotacoes WHERE id = ?1", params![aid]);
    remover_compartilhamentos_do_item(&conn, owner_id, "anotacao", aid);
    json!({"success": true, "message": "Anotação excluída!"})
}

fn api_get_tarefas(cfg: &AppConfig, user: &UserPublic) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!([]);
    };
    let itens = obter_itens_acessiveis_generic(&conn, user.id, "tarefa", "", &[], |r| {
        let id: String = r.get("id")?;
        let uid: i64 = r.get("user_id")?;
        let categoria: String = r.get::<_, Option<String>>("categoria")?.unwrap_or_default();
        let obj = json!({
            "id": id,
            "dataCriacao": r.get::<_, Option<String>>("data_criacao")?.unwrap_or_default(),
            "titulo": r.get::<_, Option<String>>("titulo")?.unwrap_or_default(),
            "categoria": categoria,
            "status": r.get::<_, Option<String>>("status")?.unwrap_or_default(),
            "prazo": r.get::<_, Option<String>>("prazo")?.unwrap_or_default(),
            "prioridade": r.get::<_, Option<String>>("prioridade")?.unwrap_or_default(),
            "descricao": r.get::<_, Option<String>>("descricao")?.unwrap_or_default(),
            "anexoNome": r.get::<_, Option<String>>("anexo_nome")?.unwrap_or_default(),
            "anexoUrl": r.get::<_, Option<String>>("anexo_url")?.unwrap_or_default(),
            "eisenhower": r.get::<_, Option<String>>("eisenhower")?.unwrap_or_default(),
        });
        Ok((obj, id, uid, categoria))
    });

    let mut out = Vec::new();
    for (mut obj, perms, owner, shared_count) in itens {
        if let Some(m) = obj.as_object_mut() {
            m.insert("ownerId".into(), json!(owner.id));
            m.insert("ownerNome".into(), json!(owner.nome));
            m.insert("ownerEmail".into(), json!(owner.email));
            m.insert("compartilhado".into(), json!(!perms.is_owner));
            m.insert("compartilhadoComCount".into(), json!(shared_count));
            m.insert("permissoes".into(), json!(perms));
        }
        out.push(obj);
    }
    Value::Array(out)
}

fn api_salvar_tarefa(cfg: &AppConfig, user: &UserPublic, dados: &Value) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let uid = user.id;
    let mut anexo_nome = json_str(dados, "anexoNome", "");
    let mut anexo_url = json_str(dados, "anexoUrl", "");
    let categoria = json_str(dados, "categoria", "").trim().to_string();
    let mut eisenhower = json_str(dados, "eisenhower", "").trim().to_lowercase();
    if !is_quadrante_eisenhower(&eisenhower) {
        eisenhower.clear();
    }
    let tid = json_opt_str(dados, "id");

    if let Some(tid) = tid {
        let atual = conn
            .query_row(
                "SELECT user_id, categoria FROM tarefas WHERE id = ?1",
                params![tid],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    ))
                },
            )
            .ok();
        let Some((owner_id, old_cat)) = atual else {
            return json!({"success": false, "message": "Tarefa não encontrada."});
        };

        let perms = obter_permissoes_recurso(&conn, uid, owner_id, "tarefa", &tid, &old_cat);
        let Some(perms) = perms.filter(|p| p.pode_editar) else {
            return json!({"success": false, "forbidden": true, "message": "Sem permissão para editar esta tarefa."});
        };

        if !perms.is_owner && categoria != old_cat {
            let perms_dest =
                obter_permissoes_recurso(&conn, uid, owner_id, "tarefa", &tid, &categoria);
            if perms_dest.map(|p| !p.pode_editar).unwrap_or(true) {
                return json!({"success": false, "forbidden": true, "message": "Você não tem permissão para mover esta tarefa para esta categoria."});
            }
        }

        if let Some(arq) = dados.get("arquivoData").filter(|v| v.is_object()) {
            let anexo = salvar_arquivo_base64(cfg, arq);
            anexo_nome = json_str(&anexo, "name", "");
            anexo_url = json_str(&anexo, "url", "");
        }

        if let Err(e) = conn.execute(
            "UPDATE tarefas SET titulo = ?1, categoria = ?2, status = ?3, prazo = ?4, prioridade = ?5, descricao = ?6, anexo_nome = ?7, anexo_url = ?8, eisenhower = ?9 WHERE id = ?10",
            params![
                json_str(dados, "titulo", ""),
                categoria,
                json_str(dados, "status", "Pendente"),
                json_str(dados, "prazo", ""),
                json_str(dados, "prioridade", "Média"),
                json_str(dados, "descricao", ""),
                anexo_nome,
                anexo_url,
                eisenhower,
                tid
            ],
        ) {
            return json!({"success": false, "message": e.to_string()});
        }
        return json!({"success": true, "message": "Tarefa atualizada!", "id": tid});
    }

    let target_owner_id = json_i64(dados, "ownerUserId")
        .filter(|&v| v != 0)
        .unwrap_or(uid);
    if !pode_criar_no_espaco(&conn, uid, target_owner_id, "tarefa", &categoria) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão de escrita para criar tarefa neste espaço."});
    }

    if let Some(arq) = dados.get("arquivoData").filter(|v| v.is_object()) {
        let anexo = salvar_arquivo_base64(cfg, arq);
        anexo_nome = json_str(&anexo, "name", "");
        anexo_url = json_str(&anexo, "url", "");
    }

    let novo_id = gerar_id_unico("TASK");
    let data_atual = Local::now().format("%d/%m/%Y").to_string();
    if let Err(e) = conn.execute(
        "INSERT INTO tarefas (id, user_id, data_criacao, titulo, categoria, status, prazo, prioridade, descricao, anexo_nome, anexo_url, eisenhower)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            novo_id,
            target_owner_id,
            data_atual,
            json_str(dados, "titulo", ""),
            categoria,
            json_str(dados, "status", "Pendente"),
            json_str(dados, "prazo", ""),
            json_str(dados, "prioridade", "Média"),
            json_str(dados, "descricao", ""),
            anexo_nome,
            anexo_url,
            eisenhower,
        ],
    ) {
        return json!({"success": false, "message": e.to_string()});
    }
    json!({"success": true, "message": "Tarefa salva com sucesso!", "id": novo_id})
}

fn api_atualizar_status_tarefa(
    cfg: &AppConfig,
    user: &UserPublic,
    tid: &str,
    novo_status: &str,
) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let atual = conn
        .query_row(
            "SELECT user_id, categoria FROM tarefas WHERE id = ?1",
            params![tid],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                ))
            },
        )
        .ok();
    let Some((owner_id, cat)) = atual else {
        return json!({"success": false, "message": "Tarefa não encontrada."});
    };
    let perms = obter_permissoes_recurso(&conn, user.id, owner_id, "tarefa", tid, &cat);
    if perms.map(|p| !p.pode_editar).unwrap_or(true) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para atualizar esta tarefa."});
    }
    let _ = conn.execute(
        "UPDATE tarefas SET status = ?1 WHERE id = ?2",
        params![novo_status, tid],
    );
    json!({"success": true, "message": "Status atualizado!"})
}

fn api_atualizar_eisenhower_tarefa(
    cfg: &AppConfig,
    user: &UserPublic,
    tid: &str,
    quadrante: &str,
) -> Value {
    let q = quadrante.trim().to_lowercase();
    if !is_quadrante_eisenhower(&q) {
        return json!({"success": false, "message": "Quadrante inválido."});
    }
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let atual = conn
        .query_row(
            "SELECT user_id, categoria FROM tarefas WHERE id = ?1",
            params![tid],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                ))
            },
        )
        .ok();
    let Some((owner_id, cat)) = atual else {
        return json!({"success": false, "message": "Tarefa não encontrada."});
    };
    let perms = obter_permissoes_recurso(&conn, user.id, owner_id, "tarefa", tid, &cat);
    if perms.map(|p| !p.pode_editar).unwrap_or(true) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para atualizar esta tarefa."});
    }
    let _ = conn.execute(
        "UPDATE tarefas SET eisenhower = ?1 WHERE id = ?2",
        params![q, tid],
    );
    json!({"success": true, "message": "Quadrante atualizado!"})
}

fn api_excluir_tarefa(cfg: &AppConfig, user: &UserPublic, tid: &str) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let atual = conn
        .query_row(
            "SELECT user_id, categoria FROM tarefas WHERE id = ?1",
            params![tid],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                ))
            },
        )
        .ok();
    let Some((owner_id, cat)) = atual else {
        return json!({"success": false, "message": "Tarefa não encontrada."});
    };
    let perms = obter_permissoes_recurso(&conn, user.id, owner_id, "tarefa", tid, &cat);
    if perms.map(|p| !p.pode_excluir).unwrap_or(true) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para excluir esta tarefa."});
    }
    let _ = conn.execute("DELETE FROM tarefas WHERE id = ?1", params![tid]);
    remover_compartilhamentos_do_item(&conn, owner_id, "tarefa", tid);
    json!({"success": true, "message": "Tarefa excluída!"})
}

fn api_get_cursos(cfg: &AppConfig, user: &UserPublic) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!([]);
    };
    let itens = obter_itens_acessiveis_generic(&conn, user.id, "curso", "", &[], |r| {
        let id: String = r.get("id")?;
        let uid: i64 = r.get("user_id")?;
        let categoria: String = r.get::<_, Option<String>>("categoria")?.unwrap_or_default();
        let obj = json!({
            "id": id,
            "nome": r.get::<_, Option<String>>("nome")?.unwrap_or_default(),
            "instituicao": r.get::<_, Option<String>>("instituicao")?.unwrap_or_default(),
            "categoria": categoria,
            "cargaHoraria": r.get::<_, Option<String>>("carga_horaria")?.unwrap_or_default(),
            "status": r.get::<_, Option<String>>("status")?.unwrap_or_default(),
            "link": r.get::<_, Option<String>>("link")?.unwrap_or_default(),
        });
        Ok((obj, id, uid, categoria))
    });

    let mut out = Vec::new();
    for (mut obj, perms, owner, shared_count) in itens {
        if let Some(m) = obj.as_object_mut() {
            m.insert("ownerId".into(), json!(owner.id));
            m.insert("ownerNome".into(), json!(owner.nome));
            m.insert("ownerEmail".into(), json!(owner.email));
            m.insert("compartilhado".into(), json!(!perms.is_owner));
            m.insert("compartilhadoComCount".into(), json!(shared_count));
            m.insert("permissoes".into(), json!(perms));
        }
        out.push(obj);
    }
    Value::Array(out)
}

fn api_salvar_curso(cfg: &AppConfig, user: &UserPublic, dados: &Value) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let uid = user.id;
    let categoria = json_str(dados, "categoria", "").trim().to_string();
    let cid = json_opt_str(dados, "id");

    if let Some(cid) = cid {
        let atual = conn
            .query_row(
                "SELECT user_id, categoria FROM cursos WHERE id = ?1",
                params![cid],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    ))
                },
            )
            .ok();
        let Some((owner_id, old_cat)) = atual else {
            return json!({"success": false, "message": "Curso não encontrado."});
        };
        let perms = obter_permissoes_recurso(&conn, uid, owner_id, "curso", &cid, &old_cat);
        let Some(perms) = perms.filter(|p| p.pode_editar) else {
            return json!({"success": false, "forbidden": true, "message": "Sem permissão para editar este curso."});
        };

        if !perms.is_owner && categoria != old_cat {
            let perms_dest =
                obter_permissoes_recurso(&conn, uid, owner_id, "curso", &cid, &categoria);
            if perms_dest.map(|p| !p.pode_editar).unwrap_or(true) {
                return json!({"success": false, "forbidden": true, "message": "Você não tem permissão para mover este curso para esta categoria."});
            }
        }

        if let Err(e) = conn.execute(
            "UPDATE cursos SET nome = ?1, instituicao = ?2, categoria = ?3, carga_horaria = ?4, status = ?5, link = ?6 WHERE id = ?7",
            params![
                json_str(dados, "nome", ""),
                json_str(dados, "instituicao", ""),
                categoria,
                json_str(dados, "cargaHoraria", ""),
                json_str(dados, "status", "Em Andamento"),
                json_str(dados, "link", ""),
                cid
            ],
        ) {
            return json!({"success": false, "message": e.to_string()});
        }
        return json!({"success": true, "message": "Curso atualizado!", "id": cid});
    }

    let target_owner_id = json_i64(dados, "ownerUserId")
        .filter(|&v| v != 0)
        .unwrap_or(uid);
    if !pode_criar_no_espaco(&conn, uid, target_owner_id, "curso", &categoria) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para criar curso neste espaço."});
    }

    let novo_cid = gerar_id_unico("CRS");
    if let Err(e) = conn.execute(
        "INSERT INTO cursos (id, user_id, nome, instituicao, categoria, carga_horaria, status, link) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            novo_cid,
            target_owner_id,
            json_str(dados, "nome", ""),
            json_str(dados, "instituicao", ""),
            categoria,
            json_str(dados, "cargaHoraria", ""),
            json_str(dados, "status", "Em Andamento"),
            json_str(dados, "link", ""),
        ],
    ) {
        return json!({"success": false, "message": e.to_string()});
    }
    json!({"success": true, "message": "Curso salvo!", "id": novo_cid})
}

fn api_excluir_curso(cfg: &AppConfig, user: &UserPublic, cid: &str) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let atual = conn
        .query_row(
            "SELECT user_id, categoria FROM cursos WHERE id = ?1",
            params![cid],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                ))
            },
        )
        .ok();
    let Some((owner_id, cat)) = atual else {
        return json!({"success": false, "message": "Curso não encontrado."});
    };
    let perms = obter_permissoes_recurso(&conn, user.id, owner_id, "curso", cid, &cat);
    if perms.map(|p| !p.pode_excluir).unwrap_or(true) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para excluir este curso."});
    }
    let _ = conn.execute("DELETE FROM cursos WHERE id = ?1", params![cid]);
    remover_compartilhamentos_do_item(&conn, owner_id, "curso", cid);
    json!({"success": true, "message": "Curso excluído!"})
}

fn api_get_flashcards(cfg: &AppConfig, user: &UserPublic) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!([]);
    };
    let itens = obter_itens_acessiveis_generic(&conn, user.id, "flashcard", "", &[], |r| {
        let id: String = r.get("id")?;
        let uid: i64 = r.get("user_id")?;
        let categoria: String = r.get::<_, Option<String>>("categoria")?.unwrap_or_default();
        let nivel = r
            .get::<_, Option<String>>("nivel")?
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Novo".to_string());
        let ultima = r
            .get::<_, Option<String>>("ultima_revisao")?
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Nunca".to_string());
        let obj = json!({
            "id": id,
            "categoria": categoria,
            "frente": r.get::<_, Option<String>>("frente")?.unwrap_or_default(),
            "verso": r.get::<_, Option<String>>("verso")?.unwrap_or_default(),
            "nivel": nivel,
            "ultimaRevisao": ultima,
        });
        Ok((obj, id, uid, categoria))
    });

    let mut out = Vec::new();
    for (mut obj, perms, owner, shared_count) in itens {
        if let Some(m) = obj.as_object_mut() {
            m.insert("ownerId".into(), json!(owner.id));
            m.insert("ownerNome".into(), json!(owner.nome));
            m.insert("ownerEmail".into(), json!(owner.email));
            m.insert("compartilhado".into(), json!(!perms.is_owner));
            m.insert("compartilhadoComCount".into(), json!(shared_count));
            m.insert("permissoes".into(), json!(perms));
        }
        out.push(obj);
    }
    Value::Array(out)
}

fn api_salvar_flashcard(cfg: &AppConfig, user: &UserPublic, dados: &Value) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let uid = user.id;
    let categoria = json_str(dados, "categoria", "").trim().to_string();
    let fid = json_opt_str(dados, "id");

    if let Some(fid) = fid {
        let atual = conn
            .query_row(
                "SELECT user_id, categoria FROM flashcards WHERE id = ?1",
                params![fid],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    ))
                },
            )
            .ok();
        let Some((owner_id, old_cat)) = atual else {
            return json!({"success": false, "message": "Flashcard não encontrado."});
        };
        let perms = obter_permissoes_recurso(&conn, uid, owner_id, "flashcard", &fid, &old_cat);
        let Some(perms) = perms.filter(|p| p.pode_editar) else {
            return json!({"success": false, "forbidden": true, "message": "Sem permissão para editar este flashcard."});
        };

        if !perms.is_owner && categoria != old_cat {
            let perms_dest =
                obter_permissoes_recurso(&conn, uid, owner_id, "flashcard", &fid, &categoria);
            if perms_dest.map(|p| !p.pode_editar).unwrap_or(true) {
                return json!({"success": false, "forbidden": true, "message": "Você não tem permissão para mover este flashcard para esta categoria."});
            }
        }

        if let Err(e) = conn.execute(
            "UPDATE flashcards SET categoria = ?1, frente = ?2, verso = ?3 WHERE id = ?4",
            params![
                categoria,
                json_str(dados, "frente", ""),
                json_str(dados, "verso", ""),
                fid
            ],
        ) {
            return json!({"success": false, "message": e.to_string()});
        }
        return json!({"success": true, "message": "Flashcard atualizado!", "id": fid});
    }

    let target_owner_id = json_i64(dados, "ownerUserId")
        .filter(|&v| v != 0)
        .unwrap_or(uid);
    if !pode_criar_no_espaco(&conn, uid, target_owner_id, "flashcard", &categoria) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para criar flashcard neste espaço."});
    }

    let novo_fid = gerar_id_unico("FC");
    if let Err(e) = conn.execute(
        "INSERT INTO flashcards (id, user_id, categoria, frente, verso, nivel, ultima_revisao) VALUES (?1, ?2, ?3, ?4, ?5, 'Novo', '')",
        params![
            novo_fid,
            target_owner_id,
            categoria,
            json_str(dados, "frente", ""),
            json_str(dados, "verso", ""),
        ],
    ) {
        return json!({"success": false, "message": e.to_string()});
    }
    json!({"success": true, "message": "Flashcard criado!", "id": novo_fid})
}

fn api_atualizar_nivel_flashcard(
    cfg: &AppConfig,
    user: &UserPublic,
    fid: &str,
    nivel: &str,
) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let atual = conn
        .query_row(
            "SELECT user_id, categoria FROM flashcards WHERE id = ?1",
            params![fid],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                ))
            },
        )
        .ok();
    let Some((owner_id, cat)) = atual else {
        return json!({"success": false, "message": "Flashcard não encontrado."});
    };
    let perms = obter_permissoes_recurso(&conn, user.id, owner_id, "flashcard", fid, &cat);
    if perms.map(|p| !p.pode_editar).unwrap_or(true) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para alterar este flashcard."});
    }
    let hoje = Local::now().format("%d/%m/%Y").to_string();
    let _ = conn.execute(
        "UPDATE flashcards SET nivel = ?1, ultima_revisao = ?2 WHERE id = ?3",
        params![nivel, hoje, fid],
    );
    json!({"success": true})
}

fn api_excluir_flashcard(cfg: &AppConfig, user: &UserPublic, fid: &str) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let atual = conn
        .query_row(
            "SELECT user_id, categoria FROM flashcards WHERE id = ?1",
            params![fid],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                ))
            },
        )
        .ok();
    let Some((owner_id, cat)) = atual else {
        return json!({"success": false, "message": "Flashcard não encontrado."});
    };
    let perms = obter_permissoes_recurso(&conn, user.id, owner_id, "flashcard", fid, &cat);
    if perms.map(|p| !p.pode_excluir).unwrap_or(true) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para excluir este flashcard."});
    }
    let _ = conn.execute("DELETE FROM flashcards WHERE id = ?1", params![fid]);
    remover_compartilhamentos_do_item(&conn, owner_id, "flashcard", fid);
    json!({"success": true, "message": "Flashcard excluído!"})
}

fn api_registrar_sessao_pomodoro(
    cfg: &AppConfig,
    user: &UserPublic,
    categoria: &str,
    minutos: i64,
) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let pid = gerar_id_unico("POMO");
    let data_atual = Local::now().format("%d/%m/%Y %H:%M").to_string();
    let cat = if categoria.trim().is_empty() {
        "Geral"
    } else {
        categoria
    };
    let mins = if minutos > 0 { minutos } else { 25 };
    if let Err(e) = conn.execute(
        "INSERT INTO pomodoro (id, user_id, data, categoria, minutos) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![pid, user.id, data_atual, cat, mins],
    ) {
        return json!({"success": false, "message": e.to_string()});
    }
    json!({"success": true, "message": format!("Sessão de {} min registrada com sucesso!", mins)})
}

async fn api_chamar_assistente_ia(
    cfg: &AppConfig,
    user: &UserPublic,
    acao: &str,
    texto_conteudo: &str,
    categoria_atual: &str,
) -> Value {
    let (api_key, _) = obter_chave_e_fonte_gemini(cfg, user.id);

    if api_key.is_empty() {
        return json!({
            "success": false,
            "needKey": true,
            "message": "Configure a sua chave da API do Google AI Studio na aba APIs & Integrações ou no arquivo .env.",
        });
    }

    let modelo_raw = get_config(cfg, user.id, "GEMINI_MODEL")
        .filter(|s| !s.trim().is_empty())
        .or_else(|| cfg.gemini_model_env())
        .unwrap_or_else(|| DEFAULT_GEMINI_MODEL.to_string());
    let modelo = sanitizar_modelo_gemini(&modelo_raw);

    let prompt = match acao {
        "resumir" => format!(
            "Crie um resumo executivo estruturado em HTML (use apenas tags <h3>, <p>, <ul>, <li>, <strong>, sem blocos markdown ```html) destacando os pontos principais do seguinte texto:\n\n{}",
            texto_conteudo
        ),
        "topicos" => format!(
            "Extraia os conceitos-chave, termos técnicos e ideias centrais em formato de lista de revisão em HTML (use <h3>, <ul>, <li>, <strong>, sem markdown ```html) a partir do seguinte texto:\n\n{}",
            texto_conteudo
        ),
        "flashcards" => format!(
            "A partir do texto abaixo, gere exatamente 4 flashcards de estudo com perguntas diretas e respostas claras. Retorne APENAS um JSON válido no formato [{{\"frente\": \"Pergunta?\", \"verso\": \"Resposta\"}}] sem nenhum texto adicional ou formatação markdown:\n\n{}",
            texto_conteudo
        ),
        _ => String::new(),
    };

    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
        modelo, api_key
    );
    let payload = json!({"contents": [{"parts": [{"text": prompt}]}]});

    let resp = match cfg
        .http_client
        .post(&url)
        .json(&payload)
        .timeout(Duration::from_secs(30))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return json!({"success": false, "message": format!("Erro ao processar com IA: {}", e)}),
    };

    let data: Value = match resp.json().await {
        Ok(d) => d,
        Err(e) => return json!({"success": false, "message": format!("Erro ao processar com IA: {}", e)}),
    };

    if let Some(err_obj) = data.get("error") {
        let msg = err_obj
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        return json!({"success": false, "message": format!("Erro na API Gemini: {}", msg)});
    }

    let raw_text = data
        .pointer("/candidates/0/content/parts/0/text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let cleaned = md_fence_regex()
        .replace_all(raw_text, "")
        .replace("```", "")
        .trim()
        .to_string();

    if acao == "flashcards" {
        match serde_json::from_str::<Vec<Value>>(&cleaned) {
            Ok(cards) => {
                let cat = if categoria_atual.trim().is_empty() {
                    "Geral"
                } else {
                    categoria_atual
                };
                let count = cards.len();
                for c in cards {
                    api_salvar_flashcard(
                        cfg,
                        user,
                        &json!({
                            "categoria": cat,
                            "frente": json_str(&c, "frente", ""),
                            "verso": json_str(&c, "verso", ""),
                        }),
                    );
                }
                return json!({
                    "success": true,
                    "isFlashcards": true,
                    "message": format!("{} Flashcards foram gerados e adicionados automaticamente à sua aba de Flashcards!", count),
                });
            }
            Err(e) => {
                return json!({"success": false, "message": format!("Erro ao processar com IA: {}", e)});
            }
        }
    }

    json!({"success": true, "html": cleaned})
}

// ================= DESPACHO GENÉRICO /api/:func_name =================

pub async fn generic_api_endpoint(
    State(cfg): State<SharedState>,
    AxumPath(func_name): AxumPath<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    let Some(user) = obter_usuario_request(&cfg, &headers) else {
        return nao_autenticado_response();
    };

    let args: Vec<Value> = match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Array(arr)) => arr,
        Ok(other) => vec![other],
        Err(_) => Vec::new(),
    };

    let arg_str = |idx: usize| -> String {
        args.get(idx).map(val_to_string).unwrap_or_default()
    };
    let arg_opt_str = |idx: usize| -> Option<String> {
        args.get(idx).and_then(|v| match v {
            Value::Null => None,
            _ => {
                let s = val_to_string(v);
                if s.is_empty() { None } else { Some(s) }
            }
        })
    };
    let arg_obj = |idx: usize| -> Value {
        args.get(idx).cloned().unwrap_or_else(|| json!({}))
    };

    let result: Option<Value> = match func_name.as_str() {
        "getDashboardData" => Some(get_dashboard(&cfg, user.id)),
        "getCategorias" => Some(json!(get_todas_categorias(&cfg, user.id))),
        "salvarCategoria" => {
            let (ok, msg) = adicionar_categoria(&cfg, user.id, &arg_str(0));
            Some(json!({"success": ok, "message": msg}))
        }
        "editarCategoria" => {
            let (ok, msg) = editar_categoria(&cfg, user.id, &arg_str(0), &arg_str(1));
            Some(json!({"success": ok, "message": msg}))
        }
        "excluirCategoria" => {
            let (ok, msg) = excluir_categoria(&cfg, user.id, &arg_str(0));
            Some(json!({"success": ok, "message": msg}))
        }
        "getSubcategorias" => {
            let cat = arg_opt_str(0);
            Some(json!(get_todas_subcategorias(&cfg, user.id, cat.as_deref())))
        }
        "salvarSubcategoria" => {
            let (ok, msg) = adicionar_subcategoria(&cfg, user.id, &arg_str(0), &arg_str(1));
            Some(json!({"success": ok, "message": msg}))
        }
        "editarSubcategoria" => match args.first().and_then(val_to_i64) {
            Some(sub_id) => {
                let (ok, msg) = editar_subcategoria(&cfg, user.id, sub_id, &arg_str(1));
                Some(json!({"success": ok, "message": msg}))
            }
            None => Some(json!({"success": false, "message": "ID de subcategoria inválido."})),
        },
        "excluirSubcategoria" => match args.first().and_then(val_to_i64) {
            Some(sub_id) => {
                let (ok, msg) = excluir_subcategoria(&cfg, user.id, sub_id);
                Some(json!({"success": ok, "message": msg}))
            }
            None => Some(json!({"success": false, "message": "ID de subcategoria inválido."})),
        },
        "getAnotacoes" => Some(api_get_anotacoes(&cfg, &user)),
        "salvarAnotacao" => Some(api_salvar_anotacao(&cfg, &user, &arg_obj(0))),
        "excluirAnotacao" => Some(api_excluir_anotacao(&cfg, &user, &arg_str(0))),
        "getTarefas" => Some(api_get_tarefas(&cfg, &user)),
        "salvarTarefa" => Some(api_salvar_tarefa(&cfg, &user, &arg_obj(0))),
        "atualizarStatusTarefa" => Some(api_atualizar_status_tarefa(
            &cfg,
            &user,
            &arg_str(0),
            &arg_str(1),
        )),
        "atualizarEisenhowerTarefa" => Some(api_atualizar_eisenhower_tarefa(
            &cfg,
            &user,
            &arg_str(0),
            &arg_str(1),
        )),
        "excluirTarefa" => Some(api_excluir_tarefa(&cfg, &user, &arg_str(0))),
        "getCursos" => Some(api_get_cursos(&cfg, &user)),
        "salvarCurso" => Some(api_salvar_curso(&cfg, &user, &arg_obj(0))),
        "excluirCurso" => Some(api_excluir_curso(&cfg, &user, &arg_str(0))),
        "getFlashcards" => Some(api_get_flashcards(&cfg, &user)),
        "salvarFlashcard" => Some(api_salvar_flashcard(&cfg, &user, &arg_obj(0))),
        "atualizarNivelFlashcard" => Some(api_atualizar_nivel_flashcard(
            &cfg,
            &user,
            &arg_str(0),
            &arg_str(1),
        )),
        "excluirFlashcard" => Some(api_excluir_flashcard(&cfg, &user, &arg_str(0))),
        "registrarSessaoPomodoro" => {
            let mins = args.get(1).and_then(val_to_i64).unwrap_or(25);
            Some(api_registrar_sessao_pomodoro(&cfg, &user, &arg_str(0), mins))
        }
        "uploadImagemEditor" => {
            let res = salvar_arquivo_base64(&cfg, &arg_obj(0));
            Some(json!({"directUrl": json_str(&res, "directUrl", "")}))
        }
        "uploadArquivoDrive" => Some(salvar_arquivo_base64(&cfg, &arg_obj(0))),
        "salvarChaveGemini" => {
            set_config(&cfg, user.id, "GEMINI_API_KEY", arg_str(0).trim());
            Some(json!({
                "success": true,
                "message": "Chave da API Gemini guardada com segurança no banco local!"
            }))
        }
        "chamarAssistenteIA" => Some(
            api_chamar_assistente_ia(&cfg, &user, &arg_str(0), &arg_str(1), &arg_str(2)).await,
        ),
        "getMidias" => {
            let tipo = arg_opt_str(0);
            let status = arg_opt_str(1);
            Some(get_todas_midias(
                &cfg,
                user.id,
                tipo.as_deref(),
                status.as_deref(),
            ))
        }
        "salvarMidia" => Some(salvar_midia_db(&cfg, user.id, &arg_obj(0))),
        "excluirMidia" => Some(excluir_midia_db(&cfg, user.id, &arg_str(0))),
        "buscarMetadadosMidia" => {
            Some(buscar_metadados_midia(&cfg.http_client, &arg_str(0), &arg_str(1)).await)
        }
        "sincronizarGoogleCalendar" => {
            if !user.is_admin {
                Some(json!({
                    "success": false,
                    "forbidden": true,
                    "message": "Apenas o administrador pode sincronizar a Google Agenda do servidor."
                }))
            } else {
                Some(sincronizar_tarefas_google_calendar(&cfg, user.id).await)
            }
        }
        "getEventosGoogleCalendar" => {
            if !user.is_admin {
                Some(json!([]))
            } else {
                Some(obter_eventos_google_calendar(&cfg).await)
            }
        }
        "getHabitosDados" => Some(get_habitos_dados(&cfg, user.id)),
        "salvarHabito" => Some(salvar_habito_db(&cfg, user.id, &arg_obj(0))),
        "alternarRegistroHabito" => Some(alternar_registro_habito_db(
            &cfg,
            user.id,
            &arg_str(0),
            &arg_str(1),
        )),
        "excluirHabito" => Some(excluir_habito_db(&cfg, user.id, &arg_str(0))),
        "salvarMetaLeitura" => {
            let meta = args.first().and_then(val_to_i64).unwrap_or(12);
            Some(salvar_meta_leitura_db(&cfg, user.id, meta))
        }
        "getGrafoConhecimento" => Some(get_grafo_conhecimento(&cfg, user.id)),
        "getInfoRede" => Some(build_info_rede(&cfg)),
        "buscarUsuariosCompartilhamento" => {
            Some(buscar_usuarios_compartilhamento_db(&cfg, user.id, &arg_str(0)))
        }
        "criarOuAtualizarCompartilhamento" => {
            Some(salvar_compartilhamento_db(&cfg, user.id, &arg_obj(0)))
        }
        "getCompartilhamentos" => {
            let filtro = args.first().filter(|v| !v.is_null());
            Some(listar_compartilhamentos_db(&cfg, user.id, filtro))
        }
        "atualizarPermissaoCompartilhamento" => match args.first().and_then(val_to_i64) {
            Some(share_id) => Some(atualizar_compartilhamento_db(
                &cfg,
                user.id,
                share_id,
                &arg_obj(1),
            )),
            None => Some(json!({"success": false, "message": "ID de compartilhamento inválido."})),
        },
        "revogarCompartilhamento" => match args.first().and_then(val_to_i64) {
            Some(share_id) => Some(revogar_compartilhamento_db(&cfg, user.id, share_id)),
            None => Some(json!({"success": false, "message": "ID de compartilhamento inválido."})),
        },
        "getCategoriasDono" => match args.first().and_then(val_to_i64) {
            Some(owner_id) => Some(obter_categorias_dono_db(&cfg, user.id, owner_id)),
            None => Some(json!({"success": false, "categorias": [], "subcategorias": []})),
        },
        _ => None,
    };

    match result {
        None => json_resp(
            StatusCode::NOT_FOUND,
            json!({"error": format!("Função '{}' não encontrada.", func_name)}),
        ),
        Some(val) => {
            if val
                .get("forbidden")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                json_resp(StatusCode::FORBIDDEN, val)
            } else {
                json_resp(StatusCode::OK, val)
            }
        }
    }
}

// Re-exporta helper para testes se necessário
#[allow(dead_code)]
pub fn _keep_imports_used() {
    let _ = auth::SESSION_COOKIE_NAME;
    let _ = db::is_escopo_valido;
}
