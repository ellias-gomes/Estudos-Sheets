use chrono::{Datelike, Duration, Local, Utc};
use rand::RngCore;
use regex::Regex;
use rusqlite::{params, params_from_iter, Connection, Error as SqlError, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::OnceLock;
use std::time::{Duration as StdDuration, SystemTime, UNIX_EPOCH};

use crate::config::AppConfig;

pub fn get_connection(cfg: &AppConfig) -> Result<Connection, SqlError> {
    let conn = Connection::open(&cfg.db_path)?;
    conn.busy_timeout(StdDuration::from_secs(15))?;
    Ok(conn)
}

pub fn gerar_id_unico(prefixo: &str) -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut rnd = [0u8; 3];
    rand::thread_rng().fill_bytes(&mut rnd);
    format!("{}-{}-{}", prefixo, ms, hex::encode(rnd))
}

pub fn json_str(obj: &Value, key: &str, default: &str) -> String {
    match obj.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => default.to_string(),
    }
}

pub fn json_str_alt(obj: &Value, key1: &str, key2: &str, default: &str) -> String {
    if let Some(v) = obj.get(key1) {
        if !v.is_null() {
            return match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => default.to_string(),
            };
        }
    }
    json_str(obj, key2, default)
}

pub fn json_opt_str(obj: &Value, key: &str) -> Option<String> {
    match obj.get(key) {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

pub fn json_i64(obj: &Value, key: &str) -> Option<i64> {
    match obj.get(key) {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                t.parse::<i64>()
                    .ok()
                    .or_else(|| t.parse::<f64>().ok().map(|f| f as i64))
            }
        }
        _ => None,
    }
}

pub fn json_opt_bool(obj: &Value, key: &str) -> Option<bool> {
    match obj.get(key) {
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::Number(n)) => Some(n.as_i64().unwrap_or(0) != 0),
        Some(Value::String(s)) => match s.trim().to_lowercase().as_str() {
            "" | "false" | "0" => Some(false),
            _ => Some(true),
        },
        _ => None,
    }
}

pub fn val_to_i64(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

pub fn val_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

pub fn tabela_por_tipo(tipo: &str) -> Option<(&'static str, &'static str, Option<&'static str>)> {
    match tipo {
        "anotacao" => Some(("anotacoes", "topico", Some("materia"))),
        "tarefa" => Some(("tarefas", "titulo", Some("categoria"))),
        "curso" => Some(("cursos", "nome", Some("categoria"))),
        "midia" => Some(("midias", "titulo", Some("categoria"))),
        "flashcard" => Some(("flashcards", "frente", Some("categoria"))),
        "habito" => Some(("habitos", "nome", None)),
        _ => None,
    }
}

pub fn is_escopo_valido(s: &str) -> bool {
    matches!(s, "item" | "modulo" | "categoria")
}

pub fn is_tipo_recurso_item(s: &str) -> bool {
    matches!(
        s,
        "anotacao" | "tarefa" | "curso" | "midia" | "flashcard" | "habito"
    )
}

pub fn is_tipo_recurso_valido(s: &str) -> bool {
    is_tipo_recurso_item(s) || s == "todos"
}

pub fn is_quadrante_eisenhower(s: &str) -> bool {
    matches!(s, "" | "fazer" | "agendar" | "delegar" | "eliminar")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Permissoes {
    #[serde(rename = "isOwner")]
    pub is_owner: bool,
    pub nivel: String,
    #[serde(rename = "podeVisualizar")]
    pub pode_visualizar: bool,
    #[serde(rename = "podeEditar")]
    pub pode_editar: bool,
    #[serde(rename = "podeCriar")]
    pub pode_criar: bool,
    #[serde(rename = "podeExcluir")]
    pub pode_excluir: bool,
}

#[derive(Debug, Clone)]
pub struct OwnerInfo {
    pub id: i64,
    pub nome: String,
    pub email: String,
}

#[derive(Debug, Clone)]
pub struct ShareRow {
    pub id: i64,
    pub owner_user_id: i64,
    pub target_user_id: i64,
    pub escopo: String,
    pub recurso_tipo: String,
    pub recurso_id: String,
    pub nivel: String,
    pub pode_visualizar: i64,
    pub pode_editar: i64,
    pub pode_criar: i64,
    pub pode_excluir: i64,
    pub criado_em: String,
}

impl ShareRow {
    fn from_row(r: &Row) -> Result<Self, SqlError> {
        Ok(Self {
            id: r.get("id")?,
            owner_user_id: r.get("owner_user_id")?,
            target_user_id: r.get("target_user_id")?,
            escopo: r.get::<_, String>("escopo").unwrap_or_default(),
            recurso_tipo: r.get::<_, String>("recurso_tipo").unwrap_or_default(),
            recurso_id: r.get::<_, Option<String>>("recurso_id")?.unwrap_or_default(),
            nivel: r.get::<_, String>("nivel").unwrap_or_default(),
            pode_visualizar: r.get::<_, i64>("pode_visualizar").unwrap_or(1),
            pode_editar: r.get::<_, i64>("pode_editar").unwrap_or(0),
            pode_criar: r.get::<_, i64>("pode_criar").unwrap_or(0),
            pode_excluir: r.get::<_, i64>("pode_excluir").unwrap_or(0),
            criado_em: r.get::<_, String>("criado_em").unwrap_or_default(),
        })
    }
}

pub fn seed_usuario_padrao(conn: &Connection, user_id: i64) -> Result<(), SqlError> {
    let cat_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM categorias WHERE user_id = ?1",
        params![user_id],
        |r| r.get(0),
    )?;
    if cat_count == 0 {
        let padrao = [
            "Engenharia de Computação (UNIVESP)",
            "DevOps / Cloud (Alura)",
            "Desenvolvimento de Software / Projetos",
            "Conhecimentos Gerais / Leituras",
            "Autoescola / DETRAN",
            "Atividade Física / Jiu-Jitsu",
            "Outros",
        ];
        for cat in padrao {
            conn.execute(
                "INSERT OR IGNORE INTO categorias (user_id, nome) VALUES (?1, ?2)",
                params![user_id, cat],
            )?;
        }
    }

    let hab_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM habitos WHERE user_id = ?1",
        params![user_id],
        |r| r.get(0),
    )?;
    if hab_count == 0 {
        let habitos_padrao = [
            (
                format!("HAB-{}-01", user_id),
                "Leitura Diária (20 pág.)",
                "fa-solid fa-book-open",
                "#f43f5e",
                7i64,
            ),
            (
                format!("HAB-{}-02", user_id),
                "Sessão de Foco (Pomodoro)",
                "fa-solid fa-stopwatch",
                "#6366f1",
                5,
            ),
            (
                format!("HAB-{}-03", user_id),
                "Revisar Flashcards",
                "fa-solid fa-layer-group",
                "#f59e0b",
                5,
            ),
            (
                format!("HAB-{}-04", user_id),
                "Estudo / Programação",
                "fa-solid fa-laptop-code",
                "#10b981",
                5,
            ),
            (
                format!("HAB-{}-05", user_id),
                "Atividade Física / Jiu-Jitsu",
                "fa-solid fa-dumbbell",
                "#0ea5e9",
                4,
            ),
        ];
        for (hid, hnome, hicone, hcor, hmeta) in habitos_padrao {
            conn.execute(
                "INSERT OR IGNORE INTO habitos (id, user_id, nome, icone, cor, meta_semanal) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![hid, user_id, hnome, hicone, hcor, hmeta],
            )?;
        }
    }
    Ok(())
}

fn garantir_owner_migracao(
    conn: &Connection,
    cfg: &AppConfig,
    has_legacy_data_tables: bool,
) -> Result<i64, SqlError> {
    if let Ok(id) = conn.query_row(
        "SELECT id FROM usuarios WHERE email = ?1",
        params![cfg.default_owner_email],
        |r| r.get::<_, i64>(0),
    ) {
        return Ok(id);
    }

    let total_usuarios: i64 =
        conn.query_row("SELECT COUNT(*) FROM usuarios", [], |r| r.get(0))?;
    if has_legacy_data_tables || total_usuarios == 0 {
        let agora_iso = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO usuarios (email, nome, senha_hash, precisa_definir_senha, is_admin, criado_em) VALUES (?1, ?2, '', 1, 1, ?3)",
            params![cfg.default_owner_email, cfg.default_owner_name, agora_iso],
        )?;
        return Ok(conn.last_insert_rowid());
    }

    let fallback = conn
        .query_row(
            "SELECT id FROM usuarios ORDER BY is_admin DESC, id ASC LIMIT 1",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(1);
    Ok(fallback)
}

fn colunas_tabela(conn: &Connection, tabela: &str) -> Result<HashSet<String>, SqlError> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({})", tabela))?;
    let cols = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .filter_map(Result::ok)
        .collect();
    Ok(cols)
}

pub fn init_db(cfg: &AppConfig) -> Result<(), String> {
    let mut has_legacy_data_tables = false;
    if cfg.db_path.exists() {
        if let Ok(meta) = fs::metadata(&cfg.db_path) {
            if meta.len() > 0 {
                let tmp_conn = get_connection(cfg).map_err(|e| e.to_string())?;
                let mut stmt = tmp_conn
                    .prepare("SELECT name FROM sqlite_master WHERE type='table'")
                    .map_err(|e| e.to_string())?;
                let existing_tables: HashSet<String> = stmt
                    .query_map([], |r| r.get::<_, String>(0))
                    .map_err(|e| e.to_string())?
                    .filter_map(Result::ok)
                    .collect();
                drop(stmt);
                drop(tmp_conn);

                let legacy_names = [
                    "anotacoes",
                    "tarefas",
                    "cursos",
                    "flashcards",
                    "pomodoro",
                    "midias",
                    "habitos",
                    "categorias",
                    "config",
                ];
                has_legacy_data_tables = legacy_names.iter().any(|t| existing_tables.contains(*t));
                if has_legacy_data_tables && !existing_tables.contains("usuarios") {
                    let bak_path = format!("{}.pre_multiuser.bak", cfg.db_path.display());
                    if !std::path::Path::new(&bak_path).exists() {
                        let _ = fs::copy(&cfg.db_path, &bak_path);
                    }
                }
            }
        }
    }

    let conn = get_connection(cfg).map_err(|e| e.to_string())?;

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS usuarios (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            email TEXT UNIQUE NOT NULL,
            nome TEXT NOT NULL,
            senha_hash TEXT DEFAULT '',
            precisa_definir_senha INTEGER DEFAULT 0,
            is_admin INTEGER DEFAULT 0,
            criado_em TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS sessoes (
            token_hash TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL,
            criado_em TEXT NOT NULL,
            expira_em TEXT NOT NULL,
            user_agent TEXT DEFAULT ''
        );

        CREATE TABLE IF NOT EXISTS compartilhamentos (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            owner_user_id INTEGER NOT NULL,
            target_user_id INTEGER NOT NULL,
            escopo TEXT NOT NULL,
            recurso_tipo TEXT NOT NULL,
            recurso_id TEXT NOT NULL DEFAULT '',
            nivel TEXT NOT NULL,
            pode_visualizar INTEGER NOT NULL DEFAULT 1,
            pode_editar INTEGER NOT NULL DEFAULT 0,
            pode_criar INTEGER NOT NULL DEFAULT 0,
            pode_excluir INTEGER NOT NULL DEFAULT 0,
            criado_em TEXT NOT NULL,
            UNIQUE(owner_user_id, target_user_id, escopo, recurso_tipo, recurso_id)
        );

        CREATE TABLE IF NOT EXISTS config (
            user_id INTEGER NOT NULL,
            chave TEXT NOT NULL,
            valor TEXT,
            PRIMARY KEY (user_id, chave)
        );

        CREATE TABLE IF NOT EXISTS categorias (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL,
            nome TEXT NOT NULL,
            UNIQUE(user_id, nome)
        );

        CREATE TABLE IF NOT EXISTS subcategorias (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL,
            categoria TEXT NOT NULL,
            nome TEXT NOT NULL,
            UNIQUE(user_id, categoria, nome)
        );

        CREATE TABLE IF NOT EXISTS anotacoes (
            id TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL DEFAULT 1,
            data TEXT,
            materia TEXT,
            subcategoria TEXT DEFAULT '',
            topico TEXT,
            conteudo TEXT,
            tags TEXT,
            link TEXT,
            anexo_nome TEXT,
            anexo_url TEXT,
            capa_url TEXT DEFAULT '',
            capa_posicao INTEGER DEFAULT 50,
            icone TEXT DEFAULT '',
            blocos_json TEXT DEFAULT '',
            desenho_overlay_json TEXT DEFAULT '',
            largura_pagina TEXT DEFAULT 'normal'
        );

        CREATE TABLE IF NOT EXISTS tarefas (
            id TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL DEFAULT 1,
            data_criacao TEXT,
            titulo TEXT,
            categoria TEXT,
            status TEXT,
            prazo TEXT,
            prioridade TEXT,
            descricao TEXT,
            anexo_nome TEXT,
            anexo_url TEXT,
            eisenhower TEXT DEFAULT ''
        );

        CREATE TABLE IF NOT EXISTS cursos (
            id TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL DEFAULT 1,
            nome TEXT,
            instituicao TEXT,
            categoria TEXT,
            carga_horaria TEXT,
            status TEXT,
            link TEXT
        );

        CREATE TABLE IF NOT EXISTS flashcards (
            id TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL DEFAULT 1,
            categoria TEXT,
            frente TEXT,
            verso TEXT,
            nivel TEXT DEFAULT 'Novo',
            ultima_revisao TEXT DEFAULT 'Nunca'
        );

        CREATE TABLE IF NOT EXISTS pomodoro (
            id TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL DEFAULT 1,
            data TEXT,
            categoria TEXT,
            minutos INTEGER DEFAULT 25
        );

        CREATE TABLE IF NOT EXISTS midias (
            id TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL DEFAULT 1,
            tipo TEXT,
            titulo TEXT,
            autor_diretor TEXT,
            ano TEXT,
            categoria TEXT,
            status TEXT DEFAULT 'Quero Ler/Ver',
            nota INTEGER DEFAULT 0,
            capa_url TEXT,
            link TEXT,
            resenha TEXT,
            citacoes TEXT,
            data_criacao TEXT,
            data_conclusao TEXT
        );

        CREATE TABLE IF NOT EXISTS habitos (
            id TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL DEFAULT 1,
            nome TEXT NOT NULL,
            icone TEXT DEFAULT 'fa-solid fa-fire',
            cor TEXT DEFAULT '#10b981',
            meta_semanal INTEGER DEFAULT 7
        );

        CREATE TABLE IF NOT EXISTS habitos_registros (
            habito_id TEXT NOT NULL,
            data TEXT NOT NULL,
            user_id INTEGER NOT NULL DEFAULT 1,
            PRIMARY KEY (habito_id, data)
        );
        ",
    )
    .map_err(|e| e.to_string())?;

    let owner_id =
        garantir_owner_migracao(&conn, cfg, has_legacy_data_tables).map_err(|e| e.to_string())?;

    let anot_cols = colunas_tabela(&conn, "anotacoes").map_err(|e| e.to_string())?;
    if !anot_cols.contains("subcategoria") {
        conn.execute(
            "ALTER TABLE anotacoes ADD COLUMN subcategoria TEXT DEFAULT ''",
            [],
        )
        .map_err(|e| e.to_string())?;
    }
    if !anot_cols.contains("capa_url") {
        conn.execute(
            "ALTER TABLE anotacoes ADD COLUMN capa_url TEXT DEFAULT ''",
            [],
        )
        .map_err(|e| e.to_string())?;
    }
    if !anot_cols.contains("capa_posicao") {
        conn.execute(
            "ALTER TABLE anotacoes ADD COLUMN capa_posicao INTEGER DEFAULT 50",
            [],
        )
        .map_err(|e| e.to_string())?;
    }
    if !anot_cols.contains("icone") {
        conn.execute(
            "ALTER TABLE anotacoes ADD COLUMN icone TEXT DEFAULT ''",
            [],
        )
        .map_err(|e| e.to_string())?;
    }
    if !anot_cols.contains("blocos_json") {
        conn.execute(
            "ALTER TABLE anotacoes ADD COLUMN blocos_json TEXT DEFAULT ''",
            [],
        )
        .map_err(|e| e.to_string())?;
    }
    if !anot_cols.contains("desenho_overlay_json") {
        conn.execute(
            "ALTER TABLE anotacoes ADD COLUMN desenho_overlay_json TEXT DEFAULT ''",
            [],
        )
        .map_err(|e| e.to_string())?;
    }
    if !anot_cols.contains("largura_pagina") {
        conn.execute(
            "ALTER TABLE anotacoes ADD COLUMN largura_pagina TEXT DEFAULT 'normal'",
            [],
        )
        .map_err(|e| e.to_string())?;
    }

    if !colunas_tabela(&conn, "tarefas")
        .map_err(|e| e.to_string())?
        .contains("eisenhower")
    {
        conn.execute(
            "ALTER TABLE tarefas ADD COLUMN eisenhower TEXT DEFAULT ''",
            [],
        )
        .map_err(|e| e.to_string())?;
    }

    if !colunas_tabela(&conn, "config")
        .map_err(|e| e.to_string())?
        .contains("user_id")
    {
        conn.execute_batch(
            "CREATE TABLE config_new (
                user_id INTEGER NOT NULL,
                chave TEXT NOT NULL,
                valor TEXT,
                PRIMARY KEY (user_id, chave)
            );",
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO config_new (user_id, chave, valor) SELECT ?1, chave, valor FROM config",
            params![owner_id],
        )
        .map_err(|e| e.to_string())?;
        conn.execute_batch("DROP TABLE config; ALTER TABLE config_new RENAME TO config;")
            .map_err(|e| e.to_string())?;
    }

    if !colunas_tabela(&conn, "categorias")
        .map_err(|e| e.to_string())?
        .contains("user_id")
    {
        conn.execute_batch(
            "CREATE TABLE categorias_new (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id INTEGER NOT NULL,
                nome TEXT NOT NULL,
                UNIQUE(user_id, nome)
            );",
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO categorias_new (id, user_id, nome) SELECT id, ?1, nome FROM categorias",
            params![owner_id],
        )
        .map_err(|e| e.to_string())?;
        conn.execute_batch("DROP TABLE categorias; ALTER TABLE categorias_new RENAME TO categorias;")
            .map_err(|e| e.to_string())?;
    }

    if !colunas_tabela(&conn, "subcategorias")
        .map_err(|e| e.to_string())?
        .contains("user_id")
    {
        conn.execute_batch(
            "CREATE TABLE subcategorias_new (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id INTEGER NOT NULL,
                categoria TEXT NOT NULL,
                nome TEXT NOT NULL,
                UNIQUE(user_id, categoria, nome)
            );",
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO subcategorias_new (id, user_id, categoria, nome) SELECT id, ?1, categoria, nome FROM subcategorias",
            params![owner_id],
        )
        .map_err(|e| e.to_string())?;
        conn.execute_batch(
            "DROP TABLE subcategorias; ALTER TABLE subcategorias_new RENAME TO subcategorias;",
        )
        .map_err(|e| e.to_string())?;
    }

    for tabela in [
        "anotacoes",
        "tarefas",
        "cursos",
        "flashcards",
        "pomodoro",
        "midias",
        "habitos",
    ] {
        if !colunas_tabela(&conn, tabela)
            .map_err(|e| e.to_string())?
            .contains("user_id")
        {
            conn.execute(&format!("ALTER TABLE {} ADD COLUMN user_id INTEGER", tabela), [])
                .map_err(|e| e.to_string())?;
        }
        conn.execute(
            &format!("UPDATE {} SET user_id = ?1 WHERE user_id IS NULL", tabela),
            params![owner_id],
        )
        .map_err(|e| e.to_string())?;
    }

    if !colunas_tabela(&conn, "habitos_registros")
        .map_err(|e| e.to_string())?
        .contains("user_id")
    {
        conn.execute("ALTER TABLE habitos_registros ADD COLUMN user_id INTEGER", [])
            .map_err(|e| e.to_string())?;
    }
    conn.execute(
        "UPDATE habitos_registros
         SET user_id = COALESCE(
             (SELECT h.user_id FROM habitos h WHERE h.id = habitos_registros.habito_id),
             ?1
         )
         WHERE user_id IS NULL",
        params![owner_id],
    )
    .map_err(|e| e.to_string())?;

    for tabela in [
        "config",
        "categorias",
        "subcategorias",
        "anotacoes",
        "tarefas",
        "cursos",
        "flashcards",
        "pomodoro",
        "midias",
        "habitos",
        "habitos_registros",
    ] {
        conn.execute(
            &format!(
                "CREATE INDEX IF NOT EXISTS idx_{}_user_id ON {}(user_id)",
                tabela, tabela
            ),
            [],
        )
        .map_err(|e| e.to_string())?;
    }
    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_compart_target ON compartilhamentos(target_user_id, escopo, recurso_tipo);
        CREATE INDEX IF NOT EXISTS idx_compart_owner ON compartilhamentos(owner_user_id);
        CREATE INDEX IF NOT EXISTS idx_sessoes_user ON sessoes(user_id);
        ",
    )
    .map_err(|e| e.to_string())?;

    seed_usuario_padrao(&conn, owner_id).map_err(|e| e.to_string())?;
    Ok(())
}

// ================= MOTOR DE PERMISSÕES E COMPARTILHAMENTO =================

fn preset_permissao(nivel: &str) -> Option<(i64, i64, i64, i64)> {
    match nivel {
        "visualizar" => Some((1, 0, 0, 0)),
        "editar" => Some((1, 1, 0, 0)),
        "escrever" => Some((1, 1, 1, 0)),
        "admin" => Some((1, 1, 1, 1)),
        _ => None,
    }
}

fn classificar_nivel(pode_editar: bool, pode_criar: bool, pode_excluir: bool) -> String {
    match (pode_editar, pode_criar, pode_excluir) {
        (false, false, false) => "visualizar".to_string(),
        (true, false, false) => "editar".to_string(),
        (true, true, false) => "escrever".to_string(),
        (true, true, true) => "admin".to_string(),
        _ => "personalizado".to_string(),
    }
}

pub fn resolver_flags_permissao(
    nivel: &str,
    pode_editar: Option<bool>,
    pode_criar: Option<bool>,
    pode_excluir: Option<bool>,
) -> (String, i64, i64, i64, i64) {
    let nivel_norm = if nivel.trim().is_empty() {
        "visualizar".to_string()
    } else {
        nivel.trim().to_lowercase()
    };
    let base = preset_permissao(&nivel_norm).unwrap_or((1, 0, 0, 0));

    if preset_permissao(&nivel_norm).is_some()
        && pode_editar.is_none()
        && pode_criar.is_none()
        && pode_excluir.is_none()
    {
        return (nivel_norm, base.0, base.1, base.2, base.3);
    }

    let ed = pode_editar.map(|b| if b { 1 } else { 0 }).unwrap_or(base.1);
    let cr = pode_criar.map(|b| if b { 1 } else { 0 }).unwrap_or(base.2);
    let ex = pode_excluir
        .map(|b| if b { 1 } else { 0 })
        .unwrap_or(base.3);
    let nivel_final = classificar_nivel(ed != 0, cr != 0, ex != 0);
    (nivel_final, 1, ed, cr, ex)
}

pub fn avaliar_permissoes_shares(
    shares_do_owner: &[ShareRow],
    user_id: i64,
    owner_id: i64,
    tipo: &str,
    recurso_id: &str,
    categoria: &str,
) -> Option<Permissoes> {
    if user_id == owner_id {
        return Some(Permissoes {
            is_owner: true,
            nivel: "dono".to_string(),
            pode_visualizar: true,
            pode_editar: true,
            pode_criar: true,
            pode_excluir: true,
        });
    }

    let cat_limpa = categoria.trim();
    let aplicaveis: Vec<&ShareRow> = shares_do_owner
        .iter()
        .filter(|s| {
            let escopo = s.escopo.as_str();
            let rtipo = s.recurso_tipo.as_str();
            let rid = s.recurso_id.as_str();
            if escopo == "item" && rtipo == tipo && rid == recurso_id {
                true
            } else if escopo == "modulo" && (rtipo == tipo || rtipo == "todos") {
                true
            } else {
                escopo == "categoria"
                    && (rtipo == tipo || rtipo == "todos")
                    && !cat_limpa.is_empty()
                    && rid == cat_limpa
            }
        })
        .collect();

    if aplicaveis.is_empty() {
        return None;
    }

    let vis = aplicaveis.iter().any(|r| r.pode_visualizar != 0);
    if !vis {
        return None;
    }

    let ed = aplicaveis.iter().any(|r| r.pode_editar != 0);
    let cr = aplicaveis.iter().any(|r| r.pode_criar != 0);
    let ex = aplicaveis.iter().any(|r| r.pode_excluir != 0);

    Some(Permissoes {
        is_owner: false,
        nivel: classificar_nivel(ed, cr, ex),
        pode_visualizar: true,
        pode_editar: ed,
        pode_criar: cr,
        pode_excluir: ex,
    })
}

pub fn obter_permissoes_recurso(
    conn: &Connection,
    user_id: i64,
    owner_id: i64,
    tipo: &str,
    recurso_id: &str,
    categoria: &str,
) -> Option<Permissoes> {
    if user_id == owner_id {
        return Some(Permissoes {
            is_owner: true,
            nivel: "dono".to_string(),
            pode_visualizar: true,
            pode_editar: true,
            pode_criar: true,
            pode_excluir: true,
        });
    }

    let cat_limpa = categoria.trim();
    let rows: Vec<ShareRow> = if !cat_limpa.is_empty() {
        let mut stmt = conn
            .prepare(
                "SELECT * FROM compartilhamentos
                 WHERE owner_user_id = ?1 AND target_user_id = ?2
                   AND (
                     (escopo = 'item' AND recurso_tipo = ?3 AND recurso_id = ?4)
                     OR (escopo = 'modulo' AND recurso_tipo IN (?5, 'todos'))
                     OR (escopo = 'categoria' AND recurso_tipo IN (?6, 'todos') AND recurso_id = ?7)
                   )",
            )
            .ok()?;
        let res = stmt
            .query_map(
                params![owner_id, user_id, tipo, recurso_id, tipo, tipo, cat_limpa],
                ShareRow::from_row,
            )
            .ok()?
            .filter_map(Result::ok)
            .collect();
        res
    } else {
        let mut stmt = conn
            .prepare(
                "SELECT * FROM compartilhamentos
                 WHERE owner_user_id = ?1 AND target_user_id = ?2
                   AND (
                     (escopo = 'item' AND recurso_tipo = ?3 AND recurso_id = ?4)
                     OR (escopo = 'modulo' AND recurso_tipo IN (?5, 'todos'))
                   )",
            )
            .ok()?;
        let res = stmt
            .query_map(
                params![owner_id, user_id, tipo, recurso_id, tipo],
                ShareRow::from_row,
            )
            .ok()?
            .filter_map(Result::ok)
            .collect();
        res
    };

    avaliar_permissoes_shares(&rows, user_id, owner_id, tipo, recurso_id, cat_limpa)
}

pub fn pode_criar_no_espaco(
    conn: &Connection,
    user_id: i64,
    owner_id: i64,
    tipo: &str,
    categoria: &str,
) -> bool {
    if user_id == owner_id {
        return true;
    }
    let cat_limpa = categoria.trim();
    if !cat_limpa.is_empty() {
        conn.query_row(
            "SELECT 1 FROM compartilhamentos
             WHERE owner_user_id = ?1 AND target_user_id = ?2 AND pode_visualizar = 1 AND pode_criar = 1
               AND (
                 (escopo = 'modulo' AND recurso_tipo IN (?3, 'todos'))
                 OR (escopo = 'categoria' AND recurso_tipo IN (?4, 'todos') AND recurso_id = ?5)
               )
             LIMIT 1",
            params![owner_id, user_id, tipo, tipo, cat_limpa],
            |_| Ok(()),
        )
        .is_ok()
    } else {
        conn.query_row(
            "SELECT 1 FROM compartilhamentos
             WHERE owner_user_id = ?1 AND target_user_id = ?2 AND pode_visualizar = 1 AND pode_criar = 1
               AND escopo = 'modulo' AND recurso_tipo IN (?3, 'todos')
             LIMIT 1",
            params![owner_id, user_id, tipo],
            |_| Ok(()),
        )
        .is_ok()
    }
}

pub fn carregar_usuarios_mapa(conn: &Connection, user_ids: &HashSet<i64>) -> HashMap<i64, OwnerInfo> {
    let mut ids: Vec<i64> = user_ids.iter().copied().collect();
    ids.sort_unstable();
    if ids.is_empty() {
        return HashMap::new();
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let sql = format!(
        "SELECT id, nome, email FROM usuarios WHERE id IN ({})",
        placeholders
    );
    let mut mapa = HashMap::new();
    if let Ok(mut stmt) = conn.prepare(&sql) {
        if let Ok(rows) = stmt.query_map(params_from_iter(ids.iter()), |r| {
            Ok(OwnerInfo {
                id: r.get(0)?,
                nome: r.get(1)?,
                email: r.get(2)?,
            })
        }) {
            for info in rows.flatten() {
                mapa.insert(info.id, info);
            }
        }
    }
    mapa
}

pub fn contar_compartilhamentos_enviados(
    conn: &Connection,
    owner_user_id: i64,
    tipo: &str,
) -> HashMap<String, i64> {
    let mut mapa = HashMap::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT recurso_id, COUNT(DISTINCT target_user_id) AS total
         FROM compartilhamentos
         WHERE owner_user_id = ?1 AND escopo = 'item' AND recurso_tipo = ?2
         GROUP BY recurso_id",
    ) {
        if let Ok(rows) = stmt.query_map(params![owner_user_id, tipo], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        }) {
            for (rid, total) in rows.flatten() {
                mapa.insert(rid, total);
            }
        }
    }
    mapa
}

pub fn obter_shares_por_owner(
    conn: &Connection,
    user_id: i64,
    tipo: &str,
) -> HashMap<i64, Vec<ShareRow>> {
    let mut shares_por_owner: HashMap<i64, Vec<ShareRow>> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT * FROM compartilhamentos
         WHERE target_user_id = ?1 AND pode_visualizar = 1
           AND (recurso_tipo = ?2 OR recurso_tipo = 'todos')",
    ) {
        if let Ok(rows) = stmt.query_map(params![user_id, tipo], ShareRow::from_row) {
            for s in rows.flatten() {
                shares_por_owner.entry(s.owner_user_id).or_default().push(s);
            }
        }
    }
    shares_por_owner
}

/// Busca registros acessíveis (próprios + compartilhados) de uma tabela, retornando cada linha como JSON Map
/// junto com suas permissões, informações do dono e contagem de compartilhamentos enviados.
pub fn obter_itens_acessiveis_generic<T, F>(
    conn: &Connection,
    user_id: i64,
    tipo: &str,
    extra_where: &str,
    extra_params: &[String],
    extract_meta: F,
) -> Vec<(T, Permissoes, OwnerInfo, i64)>
where
    F: Fn(&Row) -> Result<(T, String, i64, String), SqlError>,
{
    let Some((tabela, _, _)) = tabela_por_tipo(tipo) else {
        return Vec::new();
    };
    let shares_por_owner = obter_shares_por_owner(conn, user_id, tipo);

    let mut owners_consulta: Vec<i64> = vec![user_id];
    for &oid in shares_por_owner.keys() {
        if oid != user_id {
            owners_consulta.push(oid);
        }
    }

    let placeholders = vec!["?"; owners_consulta.len()].join(",");
    let mut where_sql = format!("user_id IN ({})", placeholders);
    if !extra_where.is_empty() {
        where_sql.push_str(&format!(" AND ({})", extra_where));
    }
    let order_sql = if tipo == "habito" {
        "rowid ASC"
    } else {
        "rowid DESC"
    };
    let sql = format!(
        "SELECT * FROM {} WHERE {} ORDER BY {}",
        tabela, where_sql, order_sql
    );

    let mut dyn_params: Vec<rusqlite::types::Value> = owners_consulta
        .iter()
        .map(|&id| rusqlite::types::Value::Integer(id))
        .collect();
    for p in extra_params {
        dyn_params.push(rusqlite::types::Value::Text(p.clone()));
    }

    let mut candidatos = Vec::new();
    if let Ok(mut stmt) = conn.prepare(&sql) {
        if let Ok(rows) = stmt.query_map(params_from_iter(dyn_params.iter()), |r| extract_meta(r)) {
            for item in rows.flatten() {
                candidatos.push(item);
            }
        }
    }

    let mut uids_needed: HashSet<i64> = HashSet::new();
    uids_needed.insert(user_id);
    for (_, _, oid, _) in &candidatos {
        uids_needed.insert(*oid);
    }
    let usuarios_map = carregar_usuarios_mapa(conn, &uids_needed);
    let shared_counts = contar_compartilhamentos_enviados(conn, user_id, tipo);

    let mut itens = Vec::new();
    for (item, rid, oid, cat_val) in candidatos {
        let empty = Vec::new();
        let owner_shares = shares_por_owner.get(&oid).unwrap_or(&empty);
        if let Some(perms) =
            avaliar_permissoes_shares(owner_shares, user_id, oid, tipo, &rid, &cat_val)
        {
            let owner_info = usuarios_map.get(&oid).cloned().unwrap_or(OwnerInfo {
                id: oid,
                nome: "Usuário".to_string(),
                email: String::new(),
            });
            let count_item = if oid == user_id {
                *shared_counts.get(&rid).unwrap_or(&0)
            } else {
                0
            };
            itens.push((item, perms, owner_info, count_item));
        }
    }

    itens
}

pub fn remover_compartilhamentos_do_item(
    conn: &Connection,
    owner_user_id: i64,
    recurso_tipo: &str,
    recurso_id: &str,
) {
    let _ = conn.execute(
        "DELETE FROM compartilhamentos
         WHERE owner_user_id = ?1 AND escopo = 'item' AND recurso_tipo = ?2 AND recurso_id = ?3",
        params![owner_user_id, recurso_tipo, recurso_id],
    );
}

pub fn buscar_usuarios_compartilhamento_db(
    cfg: &AppConfig,
    current_user_id: i64,
    termo: &str,
) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!([]);
    };
    let q = format!("%{}%", termo.trim().to_lowercase());
    let mut rows_out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, nome, email
         FROM usuarios
         WHERE id != ?1 AND (LOWER(email) LIKE ?2 OR LOWER(nome) LIKE ?3)
         ORDER BY nome ASC
         LIMIT 20",
    ) {
        if let Ok(rows) = stmt.query_map(params![current_user_id, q, q], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "nome": r.get::<_, String>(1)?,
                "email": r.get::<_, String>(2)?
            }))
        }) {
            for item in rows.flatten() {
                rows_out.push(item);
            }
        }
    }
    Value::Array(rows_out)
}

pub fn salvar_compartilhamento_db(cfg: &AppConfig, owner_user_id: i64, dados: &Value) -> Value {
    let escopo = json_str(dados, "escopo", "").trim().to_lowercase();
    let recurso_tipo = json_str(dados, "recursoTipo", "").trim().to_lowercase();
    let mut recurso_id = json_str(dados, "recursoId", "").trim().to_string();

    if !is_escopo_valido(&escopo) {
        return json!({"success": false, "message": "Escopo de compartilhamento inválido."});
    }
    if !is_tipo_recurso_valido(&recurso_tipo) {
        return json!({"success": false, "message": "Tipo de recurso inválido."});
    }
    if escopo == "item" && !is_tipo_recurso_item(&recurso_tipo) {
        return json!({"success": false, "message": "Compartilhamento de item exige um tipo de item específico."});
    }
    if escopo == "item" && recurso_id.is_empty() {
        return json!({"success": false, "message": "ID do item não informado."});
    }
    if escopo == "categoria" {
        if recurso_tipo == "habito" {
            return json!({"success": false, "message": "Hábitos não possuem categoria; compartilhe o módulo ou o hábito específico."});
        }
        if recurso_id.is_empty() {
            return json!({"success": false, "message": "Selecione uma categoria para compartilhar."});
        }
    }
    if escopo == "modulo" {
        recurso_id.clear();
    }

    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco de dados."});
    };

    if escopo == "item" {
        let Some((tabela, _, _)) = tabela_por_tipo(&recurso_tipo) else {
            return json!({"success": false, "message": "Tipo de recurso inválido."});
        };
        let item_owner: Option<i64> = conn
            .query_row(
                &format!("SELECT user_id FROM {} WHERE id = ?1", tabela),
                params![recurso_id],
                |r| r.get(0),
            )
            .ok();
        let Some(item_owner_id) = item_owner else {
            return json!({"success": false, "message": "Item não encontrado para compartilhamento."});
        };
        if item_owner_id != owner_user_id {
            return json!({
                "success": false,
                "forbidden": true,
                "message": "Você só pode compartilhar itens que pertencem à sua conta."
            });
        }
    }

    let target_id = json_i64(dados, "targetUserId");
    let email_dest = json_str_alt(dados, "emailDestinatario", "targetEmail", "")
        .trim()
        .to_lowercase();

    let dest_row: Option<(i64, String, String)> = if let Some(tid) = target_id {
        conn.query_row(
            "SELECT id, email, nome FROM usuarios WHERE id = ?1",
            params![tid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok()
    } else {
        if email_dest.is_empty() {
            return json!({"success": false, "message": "Informe o e-mail do usuário destinatário."});
        }
        conn.query_row(
            "SELECT id, email, nome FROM usuarios WHERE email = ?1",
            params![email_dest],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok()
    };

    let Some((dest_user_id, dest_email, dest_nome)) = dest_row else {
        return json!({
            "success": false,
            "message": format!("Nenhum usuário encontrado com o e-mail '{}'.", email_dest)
        });
    };

    if dest_user_id == owner_user_id {
        return json!({"success": false, "message": "Você não pode compartilhar recursos consigo mesmo."});
    }

    let (nivel, vis, ed, cr, ex) = resolver_flags_permissao(
        &json_str(dados, "nivel", "visualizar"),
        json_opt_bool(dados, "podeEditar"),
        json_opt_bool(dados, "podeCriar"),
        json_opt_bool(dados, "podeExcluir"),
    );
    let agora_iso = Utc::now().to_rfc3339();

    if let Err(e) = conn.execute(
        "INSERT INTO compartilhamentos (
            owner_user_id, target_user_id, escopo, recurso_tipo, recurso_id,
            nivel, pode_visualizar, pode_editar, pode_criar, pode_excluir, criado_em
        )
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
        ON CONFLICT(owner_user_id, target_user_id, escopo, recurso_tipo, recurso_id)
        DO UPDATE SET
            nivel = excluded.nivel,
            pode_visualizar = excluded.pode_visualizar,
            pode_editar = excluded.pode_editar,
            pode_criar = excluded.pode_criar,
            pode_excluir = excluded.pode_excluir",
        params![
            owner_user_id,
            dest_user_id,
            escopo,
            recurso_tipo,
            recurso_id,
            nivel,
            vis,
            ed,
            cr,
            ex,
            agora_iso
        ],
    ) {
        return json!({"success": false, "message": e.to_string()});
    }

    let share_id: i64 = conn
        .query_row(
            "SELECT id FROM compartilhamentos
             WHERE owner_user_id = ?1 AND target_user_id = ?2 AND escopo = ?3 AND recurso_tipo = ?4 AND recurso_id = ?5",
            params![owner_user_id, dest_user_id, escopo, recurso_tipo, recurso_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    json!({
        "success": true,
        "id": share_id,
        "message": format!("Compartilhado com {} ({})!", dest_nome, dest_email)
    })
}

fn resolver_titulos_itens(
    conn: &Connection,
    share_rows: &[ShareRow],
) -> HashMap<(String, String), String> {
    let mut titulos = HashMap::new();
    let mut agrupado: HashMap<String, HashSet<String>> = HashMap::new();
    for s in share_rows {
        if s.escopo == "item"
            && tabela_por_tipo(&s.recurso_tipo).is_some()
            && !s.recurso_id.is_empty()
        {
            agrupado
                .entry(s.recurso_tipo.clone())
                .or_default()
                .insert(s.recurso_id.clone());
        }
    }

    for (rtipo, rids) in agrupado {
        if let Some((tabela, title_col, _)) = tabela_por_tipo(&rtipo) {
            let ids_list: Vec<String> = rids.into_iter().collect();
            let placeholders = vec!["?"; ids_list.len()].join(",");
            let sql = format!(
                "SELECT id, {} AS titulo FROM {} WHERE id IN ({})",
                title_col, tabela, placeholders
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(params_from_iter(ids_list.iter()), |r| {
                    let id: String = r.get(0)?;
                    let titulo: Option<String> = r.get(1)?;
                    Ok((id, titulo))
                }) {
                    for (id, titulo) in rows.flatten() {
                        let val = titulo.filter(|t| !t.is_empty()).unwrap_or_else(|| id.clone());
                        titulos.insert((rtipo.clone(), id), val);
                    }
                }
            }
        }
    }
    titulos
}

fn formatar_compartilhamento_row(
    row: &ShareRow,
    usuarios_map: &HashMap<i64, OwnerInfo>,
    titulos_map: &HashMap<(String, String), String>,
) -> Value {
    let owner = usuarios_map.get(&row.owner_user_id);
    let target = usuarios_map.get(&row.target_user_id);

    let recurso_titulo = if row.escopo == "item" {
        titulos_map
            .get(&(row.recurso_tipo.clone(), row.recurso_id.clone()))
            .cloned()
            .unwrap_or_else(|| row.recurso_id.clone())
    } else if row.escopo == "categoria" {
        row.recurso_id.clone()
    } else {
        "Módulo Completo".to_string()
    };

    json!({
        "id": row.id,
        "ownerId": row.owner_user_id,
        "ownerNome": owner.map(|o| o.nome.as_str()).unwrap_or("Usuário"),
        "ownerEmail": owner.map(|o| o.email.as_str()).unwrap_or(""),
        "targetUserId": row.target_user_id,
        "targetNome": target.map(|t| t.nome.as_str()).unwrap_or("Usuário"),
        "targetEmail": target.map(|t| t.email.as_str()).unwrap_or(""),
        "escopo": row.escopo,
        "recursoTipo": row.recurso_tipo,
        "recursoId": row.recurso_id,
        "recursoTitulo": recurso_titulo,
        "nivel": row.nivel,
        "podeVisualizar": row.pode_visualizar != 0,
        "podeEditar": row.pode_editar != 0,
        "podeCriar": row.pode_criar != 0,
        "podeExcluir": row.pode_excluir != 0,
        "criadoEm": row.criado_em,
    })
}

pub fn obter_espacos_escrita_conn(conn: &Connection, user_id: i64) -> Vec<Value> {
    let mut resultado = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT c.id, c.owner_user_id, u.nome AS owner_nome, u.email AS owner_email,
                c.escopo, c.recurso_tipo, c.recurso_id, c.nivel
         FROM compartilhamentos c
         JOIN usuarios u ON u.id = c.owner_user_id
         WHERE c.target_user_id = ?1
           AND c.pode_visualizar = 1
           AND c.pode_criar = 1
           AND c.escopo IN ('modulo', 'categoria')
         ORDER BY u.nome ASC, c.escopo ASC, c.recurso_id ASC",
    ) {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "ownerId": r.get::<_, i64>(1)?,
                "ownerNome": r.get::<_, String>(2)?,
                "ownerEmail": r.get::<_, String>(3)?,
                "escopo": r.get::<_, String>(4)?,
                "recursoTipo": r.get::<_, String>(5)?,
                "recursoId": r.get::<_, Option<String>>(6)?.unwrap_or_default(),
                "nivel": r.get::<_, String>(7)?,
            }))
        }) {
            for item in rows.flatten() {
                resultado.push(item);
            }
        }
    }
    resultado
}

pub fn listar_compartilhamentos_db(cfg: &AppConfig, user_id: i64, filtro: Option<&Value>) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"enviados": [], "recebidos": [], "espacosEscrita": []});
    };

    if let Some(f) = filtro {
        if f.is_object() {
            let rid = json_str(f, "recursoId", "").trim().to_string();
            let rtipo = json_str(f, "recursoTipo", "").trim().to_lowercase();
            if !rid.is_empty() && !rtipo.is_empty() {
                let escopo = {
                    let e = json_str(f, "escopo", "item").trim().to_lowercase();
                    if e.is_empty() { "item".to_string() } else { e }
                };
                let mut rows = Vec::new();
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT * FROM compartilhamentos
                     WHERE owner_user_id = ?1 AND escopo = ?2 AND recurso_tipo = ?3 AND recurso_id = ?4
                     ORDER BY id DESC",
                ) {
                    if let Ok(iter) =
                        stmt.query_map(params![user_id, escopo, rtipo, rid], ShareRow::from_row)
                    {
                        for s in iter.flatten() {
                            rows.push(s);
                        }
                    }
                }
                let mut uids = HashSet::new();
                for r in &rows {
                    uids.insert(r.owner_user_id);
                    uids.insert(r.target_user_id);
                }
                let usuarios_map = carregar_usuarios_mapa(&conn, &uids);
                let titulos_map = resolver_titulos_itens(&conn, &rows);
                let lista: Vec<Value> = rows
                    .iter()
                    .map(|r| formatar_compartilhamento_row(r, &usuarios_map, &titulos_map))
                    .collect();
                return Value::Array(lista);
            }
        }
    }

    let mut todos = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT * FROM compartilhamentos
         WHERE owner_user_id = ?1 OR target_user_id = ?2
         ORDER BY id DESC",
    ) {
        if let Ok(iter) = stmt.query_map(params![user_id, user_id], ShareRow::from_row) {
            for s in iter.flatten() {
                todos.push(s);
            }
        }
    }

    let mut uids = HashSet::new();
    for r in &todos {
        uids.insert(r.owner_user_id);
        uids.insert(r.target_user_id);
    }
    let usuarios_map = carregar_usuarios_mapa(&conn, &uids);
    let titulos_map = resolver_titulos_itens(&conn, &todos);

    let mut enviados = Vec::new();
    let mut recebidos = Vec::new();
    for r in &todos {
        let fmt = formatar_compartilhamento_row(r, &usuarios_map, &titulos_map);
        if r.owner_user_id == user_id {
            enviados.push(fmt.clone());
        }
        if r.target_user_id == user_id {
            recebidos.push(fmt);
        }
    }

    let espacos_escrita = obter_espacos_escrita_conn(&conn, user_id);
    json!({
        "enviados": enviados,
        "recebidos": recebidos,
        "espacosEscrita": espacos_escrita,
    })
}

pub fn atualizar_compartilhamento_db(
    cfg: &AppConfig,
    owner_user_id: i64,
    share_id: i64,
    dados: &Value,
) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let row = conn
        .query_row(
            "SELECT * FROM compartilhamentos WHERE id = ?1",
            params![share_id],
            ShareRow::from_row,
        )
        .ok();
    let Some(row) = row else {
        return json!({"success": false, "message": "Compartilhamento não encontrado."});
    };
    if row.owner_user_id != owner_user_id {
        return json!({
            "success": false,
            "forbidden": true,
            "message": "Apenas o dono pode alterar as permissões deste compartilhamento."
        });
    }

    let nivel_in = json_opt_str(dados, "nivel").unwrap_or_else(|| row.nivel.clone());
    let (nivel, vis, ed, cr, ex) = resolver_flags_permissao(
        &nivel_in,
        json_opt_bool(dados, "podeEditar"),
        json_opt_bool(dados, "podeCriar"),
        json_opt_bool(dados, "podeExcluir"),
    );

    if let Err(e) = conn.execute(
        "UPDATE compartilhamentos
         SET nivel = ?1, pode_visualizar = ?2, pode_editar = ?3, pode_criar = ?4, pode_excluir = ?5
         WHERE id = ?6",
        params![nivel, vis, ed, cr, ex, share_id],
    ) {
        return json!({"success": false, "message": e.to_string()});
    }
    json!({"success": true, "message": "Permissões atualizadas com sucesso!"})
}

pub fn revogar_compartilhamento_db(cfg: &AppConfig, user_id: i64, share_id: i64) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let row = conn
        .query_row(
            "SELECT owner_user_id, target_user_id FROM compartilhamentos WHERE id = ?1",
            params![share_id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .ok();
    let Some((owner_uid, target_uid)) = row else {
        return json!({"success": false, "message": "Compartilhamento não encontrado."});
    };
    if owner_uid != user_id && target_uid != user_id {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para revogar este compartilhamento."});
    }

    let _ = conn.execute(
        "DELETE FROM compartilhamentos WHERE id = ?1",
        params![share_id],
    );
    json!({"success": true, "message": "Compartilhamento removido com sucesso!"})
}

pub fn obter_categorias_dono_db(cfg: &AppConfig, current_user_id: i64, owner_id: i64) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "categorias": [], "subcategorias": []});
    };
    if current_user_id != owner_id {
        let tem_acesso = conn
            .query_row(
                "SELECT 1 FROM compartilhamentos WHERE owner_user_id = ?1 AND target_user_id = ?2 AND pode_visualizar = 1 LIMIT 1",
                params![owner_id, current_user_id],
                |_| Ok(()),
            )
            .is_ok();
        if !tem_acesso {
            return json!({"success": false, "forbidden": true, "categorias": [], "subcategorias": []});
        }
    }

    let mut categorias = Vec::new();
    if let Ok(mut stmt) = conn.prepare("SELECT nome FROM categorias WHERE user_id = ?1 ORDER BY id ASC") {
        if let Ok(rows) = stmt.query_map(params![owner_id], |r| r.get::<_, String>(0)) {
            for c in rows.flatten() {
                categorias.push(c);
            }
        }
    }

    let mut subcategorias = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, categoria, nome FROM subcategorias WHERE user_id = ?1 ORDER BY categoria ASC, nome ASC",
    ) {
        if let Ok(rows) = stmt.query_map(params![owner_id], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "categoria": r.get::<_, String>(1)?,
                "nome": r.get::<_, String>(2)?,
            }))
        }) {
            for s in rows.flatten() {
                subcategorias.push(s);
            }
        }
    }

    json!({"success": true, "categorias": categorias, "subcategorias": subcategorias})
}

// ================= HELPERS POR USUÁRIO =================

pub fn get_config(cfg: &AppConfig, user_id: i64, chave: &str) -> Option<String> {
    let conn = get_connection(cfg).ok()?;
    conn.query_row(
        "SELECT valor FROM config WHERE user_id = ?1 AND chave = ?2",
        params![user_id, chave],
        |r| r.get::<_, Option<String>>(0),
    )
    .ok()
    .flatten()
}

pub fn set_config(cfg: &AppConfig, user_id: i64, chave: &str, valor: &str) {
    if let Ok(conn) = get_connection(cfg) {
        let _ = conn.execute(
            "INSERT OR REPLACE INTO config (user_id, chave, valor) VALUES (?1, ?2, ?3)",
            params![user_id, chave, valor],
        );
    }
}

pub fn get_todas_categorias(cfg: &AppConfig, user_id: i64) -> Vec<String> {
    let Ok(conn) = get_connection(cfg) else {
        return Vec::new();
    };
    let mut rows_out = Vec::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT nome FROM categorias WHERE user_id = ?1 ORDER BY id ASC")
    {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| r.get::<_, String>(0)) {
            for c in rows.flatten() {
                rows_out.push(c);
            }
        }
    }
    rows_out
}

pub fn adicionar_categoria(cfg: &AppConfig, user_id: i64, nome: &str) -> (bool, String) {
    let n = nome.trim();
    if n.is_empty() {
        return (false, "Nome inválido.".to_string());
    }
    let Ok(conn) = get_connection(cfg) else {
        return (false, "Erro ao conectar ao banco.".to_string());
    };
    match conn.execute(
        "INSERT INTO categorias (user_id, nome) VALUES (?1, ?2)",
        params![user_id, n],
    ) {
        Ok(_) => (true, "Categoria criada com sucesso!".to_string()),
        Err(_) => (false, "Esta categoria já existe!".to_string()),
    }
}

pub fn editar_categoria(
    cfg: &AppConfig,
    user_id: i64,
    nome_antigo: &str,
    nome_novo: &str,
) -> (bool, String) {
    let antigo = nome_antigo.trim();
    let novo = nome_novo.trim();
    if antigo.is_empty() || novo.is_empty() {
        return (false, "Nome de categoria inválido.".to_string());
    }
    if antigo == novo {
        return (true, "Nenhuma alteração realizada.".to_string());
    }
    let Ok(mut conn) = get_connection(cfg) else {
        return (false, "Erro ao conectar ao banco.".to_string());
    };
    let exists_old = conn
        .query_row(
            "SELECT id FROM categorias WHERE user_id = ?1 AND nome = ?2",
            params![user_id, antigo],
            |r| r.get::<_, i64>(0),
        )
        .is_ok();
    if !exists_old {
        return (false, "Categoria não encontrada.".to_string());
    }
    let exists_new = conn
        .query_row(
            "SELECT id FROM categorias WHERE user_id = ?1 AND nome = ?2",
            params![user_id, novo],
            |r| r.get::<_, i64>(0),
        )
        .is_ok();
    if exists_new {
        return (false, "Já existe uma categoria com esse nome!".to_string());
    }

    let Ok(tx) = conn.transaction() else {
        return (false, "Erro ao iniciar transação.".to_string());
    };
    let run = (|| -> Result<(), SqlError> {
        tx.execute(
            "UPDATE categorias SET nome = ?1 WHERE user_id = ?2 AND nome = ?3",
            params![novo, user_id, antigo],
        )?;
        tx.execute(
            "UPDATE anotacoes SET materia = ?1 WHERE user_id = ?2 AND materia = ?3",
            params![novo, user_id, antigo],
        )?;
        for tabela in ["tarefas", "cursos", "midias", "flashcards", "pomodoro"] {
            tx.execute(
                &format!(
                    "UPDATE {} SET categoria = ?1 WHERE user_id = ?2 AND categoria = ?3",
                    tabela
                ),
                params![novo, user_id, antigo],
            )?;
        }
        tx.execute(
            "UPDATE subcategorias SET categoria = ?1 WHERE user_id = ?2 AND categoria = ?3",
            params![novo, user_id, antigo],
        )?;
        tx.execute(
            "UPDATE compartilhamentos SET recurso_id = ?1 WHERE owner_user_id = ?2 AND escopo = 'categoria' AND recurso_id = ?3",
            params![novo, user_id, antigo],
        )?;
        Ok(())
    })();

    match run {
        Ok(()) => {
            if tx.commit().is_ok() {
                (true, "Categoria atualizada com sucesso!".to_string())
            } else {
                (false, "Já existe uma categoria com esse nome!".to_string())
            }
        }
        Err(_) => (false, "Já existe uma categoria com esse nome!".to_string()),
    }
}

pub fn excluir_categoria(cfg: &AppConfig, user_id: i64, nome: &str) -> (bool, String) {
    let alvo = nome.trim();
    if alvo.is_empty() {
        return (false, "Categoria inválida.".to_string());
    }
    let Ok(mut conn) = get_connection(cfg) else {
        return (false, "Erro ao conectar ao banco.".to_string());
    };
    let exists = conn
        .query_row(
            "SELECT id FROM categorias WHERE user_id = ?1 AND nome = ?2",
            params![user_id, alvo],
            |r| r.get::<_, i64>(0),
        )
        .is_ok();
    if !exists {
        return (false, "Categoria não encontrada.".to_string());
    }

    let mut restantes = Vec::new();
    if let Ok(mut stmt) = conn
        .prepare("SELECT nome FROM categorias WHERE user_id = ?1 AND nome != ?2 ORDER BY id ASC")
    {
        if let Ok(rows) = stmt.query_map(params![user_id, alvo], |r| r.get::<_, String>(0)) {
            for r in rows.flatten() {
                restantes.push(r);
            }
        }
    }

    let mut criar_destino = false;
    let destino = if restantes.iter().any(|r| r == "Outros") {
        "Outros".to_string()
    } else if restantes.iter().any(|r| r == "Geral") {
        "Geral".to_string()
    } else if let Some(first) = restantes.first() {
        first.clone()
    } else {
        criar_destino = true;
        if alvo == "Outros" {
            "Geral".to_string()
        } else {
            "Outros".to_string()
        }
    };

    let Ok(tx) = conn.transaction() else {
        return (false, "Erro ao iniciar transação.".to_string());
    };
    let run = (|| -> Result<(), SqlError> {
        if criar_destino {
            tx.execute(
                "INSERT INTO categorias (user_id, nome) VALUES (?1, ?2)",
                params![user_id, destino],
            )?;
        }
        tx.execute(
            "UPDATE anotacoes SET materia = ?1, subcategoria = '' WHERE user_id = ?2 AND materia = ?3",
            params![destino, user_id, alvo],
        )?;
        for tabela in ["tarefas", "cursos", "midias", "flashcards", "pomodoro"] {
            tx.execute(
                &format!(
                    "UPDATE {} SET categoria = ?1 WHERE user_id = ?2 AND categoria = ?3",
                    tabela
                ),
                params![destino, user_id, alvo],
            )?;
        }
        tx.execute(
            "DELETE FROM subcategorias WHERE user_id = ?1 AND categoria = ?2",
            params![user_id, alvo],
        )?;
        tx.execute(
            "DELETE FROM compartilhamentos WHERE owner_user_id = ?1 AND escopo = 'categoria' AND recurso_id = ?2",
            params![user_id, alvo],
        )?;
        tx.execute(
            "DELETE FROM categorias WHERE user_id = ?1 AND nome = ?2",
            params![user_id, alvo],
        )?;
        Ok(())
    })();

    if run.is_ok() && tx.commit().is_ok() {
        (
            true,
            format!(
                "Categoria removida! Registros vinculados movidos para '{}'.",
                destino
            ),
        )
    } else {
        (false, "Erro ao excluir categoria.".to_string())
    }
}

pub fn get_todas_subcategorias(
    cfg: &AppConfig,
    user_id: i64,
    categoria: Option<&str>,
) -> Vec<Value> {
    let Ok(conn) = get_connection(cfg) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let cat_trim = categoria.map(|s| s.trim()).filter(|s| !s.is_empty());
    if let Some(cat) = cat_trim {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT id, categoria, nome FROM subcategorias WHERE user_id = ?1 AND categoria = ?2 ORDER BY nome ASC",
        ) {
            if let Ok(rows) = stmt.query_map(params![user_id, cat], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "categoria": r.get::<_, String>(1)?,
                    "nome": r.get::<_, String>(2)?,
                }))
            }) {
                for item in rows.flatten() {
                    out.push(item);
                }
            }
        }
    } else if let Ok(mut stmt) = conn.prepare(
        "SELECT id, categoria, nome FROM subcategorias WHERE user_id = ?1 ORDER BY categoria ASC, nome ASC",
    ) {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "categoria": r.get::<_, String>(1)?,
                "nome": r.get::<_, String>(2)?,
            }))
        }) {
            for item in rows.flatten() {
                out.push(item);
            }
        }
    }
    out
}

pub fn adicionar_subcategoria(
    cfg: &AppConfig,
    user_id: i64,
    categoria: &str,
    nome: &str,
) -> (bool, String) {
    let cat = categoria.trim();
    let sub = nome.trim();
    if cat.is_empty() {
        return (false, "Categoria inválida.".to_string());
    }
    if sub.is_empty() {
        return (false, "Nome de subcategoria inválido.".to_string());
    }
    let Ok(conn) = get_connection(cfg) else {
        return (false, "Erro ao conectar ao banco.".to_string());
    };
    match conn.execute(
        "INSERT INTO subcategorias (user_id, categoria, nome) VALUES (?1, ?2, ?3)",
        params![user_id, cat, sub],
    ) {
        Ok(_) => (true, "Subcategoria criada com sucesso!".to_string()),
        Err(_) => (
            false,
            "Esta subcategoria já existe nesta categoria!".to_string(),
        ),
    }
}

pub fn excluir_subcategoria(cfg: &AppConfig, user_id: i64, sub_id: i64) -> (bool, String) {
    let Ok(conn) = get_connection(cfg) else {
        return (false, "Erro ao conectar ao banco.".to_string());
    };
    let row = conn
        .query_row(
            "SELECT categoria, nome FROM subcategorias WHERE id = ?1 AND user_id = ?2",
            params![sub_id, user_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .ok();
    let Some((cat, nome)) = row else {
        return (false, "Subcategoria não encontrada.".to_string());
    };
    let _ = conn.execute(
        "UPDATE anotacoes SET subcategoria = '' WHERE user_id = ?1 AND materia = ?2 AND subcategoria = ?3",
        params![user_id, cat, nome],
    );
    let _ = conn.execute(
        "DELETE FROM subcategorias WHERE id = ?1 AND user_id = ?2",
        params![sub_id, user_id],
    );
    (true, "Subcategoria removida com sucesso!".to_string())
}

pub fn editar_subcategoria(
    cfg: &AppConfig,
    user_id: i64,
    sub_id: i64,
    novo_nome: &str,
) -> (bool, String) {
    let novo = novo_nome.trim();
    if novo.is_empty() {
        return (false, "Nome de subcategoria inválido.".to_string());
    }
    let Ok(mut conn) = get_connection(cfg) else {
        return (false, "Erro ao conectar ao banco.".to_string());
    };
    let row = conn
        .query_row(
            "SELECT categoria, nome FROM subcategorias WHERE id = ?1 AND user_id = ?2",
            params![sub_id, user_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .ok();
    let Some((cat, antigo)) = row else {
        return (false, "Subcategoria não encontrada.".to_string());
    };
    if antigo == novo {
        return (true, "Nenhuma alteração realizada.".to_string());
    }
    let dup = conn
        .query_row(
            "SELECT id FROM subcategorias WHERE user_id = ?1 AND categoria = ?2 AND nome = ?3",
            params![user_id, cat, novo],
            |r| r.get::<_, i64>(0),
        )
        .is_ok();
    if dup {
        return (
            false,
            "Esta subcategoria já existe nesta categoria!".to_string(),
        );
    }

    let Ok(tx) = conn.transaction() else {
        return (false, "Erro ao iniciar transação.".to_string());
    };
    let res = (|| -> Result<(), SqlError> {
        tx.execute(
            "UPDATE subcategorias SET nome = ?1 WHERE id = ?2 AND user_id = ?3",
            params![novo, sub_id, user_id],
        )?;
        tx.execute(
            "UPDATE anotacoes SET subcategoria = ?1 WHERE user_id = ?2 AND materia = ?3 AND subcategoria = ?4",
            params![novo, user_id, cat, antigo],
        )?;
        Ok(())
    })();

    if res.is_ok() && tx.commit().is_ok() {
        (true, "Subcategoria atualizada com sucesso!".to_string())
    } else {
        (
            false,
            "Esta subcategoria já existe nesta categoria!".to_string(),
        )
    }
}

pub fn get_dashboard(cfg: &AppConfig, user_id: i64) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({});
    };

    let total_anotacoes: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM anotacoes WHERE user_id = ?1",
            params![user_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let mut pendentes: i64 = 0;
    let mut concluidas: i64 = 0;
    let mut categorias_map: HashMap<String, i64> = HashMap::new();
    let mut categorias_order: Vec<String> = Vec::new();

    if let Ok(mut stmt) = conn.prepare(
        "SELECT status, categoria, COUNT(*) FROM tarefas WHERE user_id = ?1 GROUP BY status, categoria",
    ) {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                r.get::<_, i64>(2)?,
            ))
        }) {
            for (status, cat, count) in rows.flatten() {
                if status == "Pendente" || status == "Em Andamento" {
                    pendentes += count;
                } else if status == "Concluído" {
                    concluidas += count;
                }
                if !cat.is_empty() {
                    if !categorias_map.contains_key(&cat) {
                        categorias_order.push(cat.clone());
                    }
                    *categorias_map.entry(cat).or_insert(0) += count;
                }
            }
        }
    }

    let cursos_andamento: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cursos WHERE user_id = ?1 AND status = 'Em Andamento'",
            params![user_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let minutos_estudo: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(minutos), 0) FROM pomodoro WHERE user_id = ?1",
            params![user_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let total_midias: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM midias WHERE user_id = ?1",
            params![user_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let midias_concluidas: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM midias WHERE user_id = ?1 AND status = 'Concluído'",
            params![user_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let compartilhados_comigo: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM compartilhamentos WHERE target_user_id = ?1 AND pode_visualizar = 1",
            params![user_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let grafico: Vec<Value> = categorias_order
        .into_iter()
        .map(|k| {
            let v = categorias_map.get(&k).copied().unwrap_or(0);
            json!({"nome": k, "valor": v})
        })
        .collect();

    json!({
        "anotacoes": total_anotacoes,
        "pendentes": pendentes,
        "concluidas": concluidas,
        "cursosAndamento": cursos_andamento,
        "minutosEstudo": minutos_estudo,
        "totalMidias": total_midias,
        "midiasConcluidas": midias_concluidas,
        "compartilhadosComigo": compartilhados_comigo,
        "graficoCategorias": grafico,
    })
}

pub fn get_todas_midias(
    cfg: &AppConfig,
    user_id: i64,
    tipo_filtro: Option<&str>,
    status_filtro: Option<&str>,
) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!([]);
    };
    let mut clauses = Vec::new();
    let mut params_vec = Vec::new();
    if let Some(t) = tipo_filtro.filter(|s| !s.is_empty()) {
        clauses.push("tipo = ?");
        params_vec.push(t.to_string());
    }
    if let Some(s) = status_filtro.filter(|s| !s.is_empty()) {
        clauses.push("status = ?");
        params_vec.push(s.to_string());
    }
    let extra_where = clauses.join(" AND ");

    let itens = obter_itens_acessiveis_generic(
        &conn,
        user_id,
        "midia",
        &extra_where,
        &params_vec,
        |r| {
            let id: String = r.get("id")?;
            let uid: i64 = r.get("user_id")?;
            let cat: String = r.get::<_, Option<String>>("categoria")?.unwrap_or_default();
            let obj = json!({
                "id": id,
                "tipo": r.get::<_, Option<String>>("tipo")?.unwrap_or_default(),
                "titulo": r.get::<_, Option<String>>("titulo")?.unwrap_or_default(),
                "autorDiretor": r.get::<_, Option<String>>("autor_diretor")?.unwrap_or_default(),
                "ano": r.get::<_, Option<String>>("ano")?.unwrap_or_default(),
                "categoria": cat,
                "status": r.get::<_, Option<String>>("status")?.filter(|s| !s.is_empty()).unwrap_or_else(|| "Quero Ler/Ver".to_string()),
                "nota": r.get::<_, Option<i64>>("nota")?.unwrap_or(0),
                "capaUrl": r.get::<_, Option<String>>("capa_url")?.unwrap_or_default(),
                "link": r.get::<_, Option<String>>("link")?.unwrap_or_default(),
                "resenha": r.get::<_, Option<String>>("resenha")?.unwrap_or_default(),
                "citacoes": r.get::<_, Option<String>>("citacoes")?.unwrap_or_default(),
                "dataCriacao": r.get::<_, Option<String>>("data_criacao")?.unwrap_or_default(),
                "dataConclusao": r.get::<_, Option<String>>("data_conclusao")?.unwrap_or_default(),
            });
            Ok((obj, id, uid, cat))
        },
    );

    let mut out = Vec::new();
    for (mut obj, perms, owner, shared_count) in itens {
        if let Some(map) = obj.as_object_mut() {
            map.insert("ownerId".into(), json!(owner.id));
            map.insert("ownerNome".into(), json!(owner.nome));
            map.insert("ownerEmail".into(), json!(owner.email));
            map.insert("compartilhado".into(), json!(!perms.is_owner));
            map.insert("compartilhadoComCount".into(), json!(shared_count));
            map.insert("permissoes".into(), json!(perms));
        }
        out.push(obj);
    }
    Value::Array(out)
}

pub fn salvar_midia_db(cfg: &AppConfig, user_id: i64, dados: &Value) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let mid = json_opt_str(dados, "id");
    let hoje = Local::now().format("%d/%m/%Y").to_string();

    if let Some(mid) = mid {
        let cat = json_str(dados, "categoria", "").trim().to_string();
        let atual = conn
            .query_row(
                "SELECT user_id, categoria FROM midias WHERE id = ?1",
                params![mid],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    ))
                },
            )
            .ok();
        let Some((owner_id, old_cat)) = atual else {
            return json!({"success": false, "message": "Obra não encontrada."});
        };

        let perms = obter_permissoes_recurso(&conn, user_id, owner_id, "midia", &mid, &old_cat);
        let Some(perms) = perms.filter(|p| p.pode_editar) else {
            return json!({"success": false, "forbidden": true, "message": "Sem permissão para editar esta obra."});
        };

        if !perms.is_owner && cat != old_cat {
            let perms_dest = obter_permissoes_recurso(&conn, user_id, owner_id, "midia", &mid, &cat);
            if perms_dest.map(|p| !p.pode_editar).unwrap_or(true) {
                return json!({
                    "success": false,
                    "forbidden": true,
                    "message": "Você não tem permissão para mover esta obra para esta categoria."
                });
            }
        }

        let status = json_str(dados, "status", "Quero Ler/Ver");
        let default_concl = if status == "Concluído" {
            hoje.as_str()
        } else {
            ""
        };
        let data_conclusao = json_str(dados, "dataConclusao", default_concl);

        if let Err(e) = conn.execute(
            "UPDATE midias
             SET tipo = ?1, titulo = ?2, autor_diretor = ?3, ano = ?4, categoria = ?5,
                 status = ?6, nota = ?7, capa_url = ?8, link = ?9, resenha = ?10, citacoes = ?11,
                 data_conclusao = ?12
             WHERE id = ?13",
            params![
                json_str(dados, "tipo", "Livro"),
                json_str(dados, "titulo", ""),
                json_str(dados, "autorDiretor", ""),
                json_str(dados, "ano", ""),
                cat,
                status,
                json_i64(dados, "nota").unwrap_or(0),
                json_str(dados, "capaUrl", ""),
                json_str(dados, "link", ""),
                json_str(dados, "resenha", ""),
                json_str(dados, "citacoes", ""),
                data_conclusao,
                mid
            ],
        ) {
            return json!({"success": false, "message": e.to_string()});
        }
        return json!({"success": true, "message": "Item atualizado com sucesso!", "id": mid});
    }

    let target_owner_id = json_i64(dados, "ownerUserId")
        .filter(|&v| v != 0)
        .unwrap_or(user_id);
    let cat = json_str(dados, "categoria", "").trim().to_string();
    if !pode_criar_no_espaco(&conn, user_id, target_owner_id, "midia", &cat) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para criar obra neste espaço."});
    }

    let novo_id = gerar_id_unico("MID");
    let status = json_str(dados, "status", "Quero Ler/Ver");
    let data_conclusao = if status == "Concluído" {
        hoje.clone()
    } else {
        String::new()
    };

    if let Err(e) = conn.execute(
        "INSERT INTO midias (
            id, user_id, tipo, titulo, autor_diretor, ano, categoria, status,
            nota, capa_url, link, resenha, citacoes, data_criacao, data_conclusao
        )
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            novo_id,
            target_owner_id,
            json_str(dados, "tipo", "Livro"),
            json_str(dados, "titulo", ""),
            json_str(dados, "autorDiretor", ""),
            json_str(dados, "ano", ""),
            cat,
            status,
            json_i64(dados, "nota").unwrap_or(0),
            json_str(dados, "capaUrl", ""),
            json_str(dados, "link", ""),
            json_str(dados, "resenha", ""),
            json_str(dados, "citacoes", ""),
            hoje,
            data_conclusao
        ],
    ) {
        return json!({"success": false, "message": e.to_string()});
    }
    json!({"success": true, "message": "Item adicionado ao seu acervo!", "id": novo_id})
}

pub fn excluir_midia_db(cfg: &AppConfig, user_id: i64, mid: &str) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let atual = conn
        .query_row(
            "SELECT user_id, categoria FROM midias WHERE id = ?1",
            params![mid],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                ))
            },
        )
        .ok();
    let Some((owner_id, cat)) = atual else {
        return json!({"success": false, "message": "Obra não encontrada."});
    };
    let perms = obter_permissoes_recurso(&conn, user_id, owner_id, "midia", mid, &cat);
    if perms.map(|p| !p.pode_excluir).unwrap_or(true) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para excluir esta obra."});
    }

    let _ = conn.execute("DELETE FROM midias WHERE id = ?1", params![mid]);
    remover_compartilhamentos_do_item(&conn, owner_id, "midia", mid);
    json!({"success": true, "message": "Item removido com sucesso!"})
}

// ================= RASTREADOR DE HÁBITOS & GAMIFICAÇÃO =================

struct HabitoMeta {
    id: String,
    user_id: i64,
    nome: String,
    icone: String,
    cor: String,
    meta_semanal: i64,
}

fn registrar_data_br_em_contagem(data_val: &str, contagem: &mut HashMap<String, i64>) {
    let dt_str = data_val.split(' ').next().unwrap_or("");
    if dt_str.len() == 10 && dt_str.contains('/') {
        let partes: Vec<&str> = dt_str.split('/').collect();
        if partes.len() == 3 {
            let dt_iso = format!("{}-{}-{}", partes[2], partes[1], partes[0]);
            *contagem.entry(dt_iso).or_insert(0) += 1;
        }
    }
}

pub fn get_habitos_dados(cfg: &AppConfig, user_id: i64) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({});
    };

    let habitos_acessiveis =
        obter_itens_acessiveis_generic(&conn, user_id, "habito", "", &[], |r| {
            let id: String = r.get("id")?;
            let uid: i64 = r.get("user_id")?;
            let meta = HabitoMeta {
                id: id.clone(),
                user_id: uid,
                nome: r.get::<_, String>("nome").unwrap_or_default(),
                icone: r
                    .get::<_, Option<String>>("icone")?
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "fa-solid fa-fire".to_string()),
                cor: r
                    .get::<_, Option<String>>("cor")?
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "#10b981".to_string()),
                meta_semanal: r
                    .get::<_, Option<i64>>("meta_semanal")?
                    .filter(|&m| m > 0)
                    .unwrap_or(7),
            };
            Ok((meta, id, uid, String::new()))
        });

    let visiveis_ids: Vec<String> = habitos_acessiveis
        .iter()
        .map(|(h, _, _, _)| h.id.clone())
        .collect();

    let mut registros_por_habito: HashMap<String, HashSet<String>> = HashMap::new();
    if !visiveis_ids.is_empty() {
        let placeholders = vec!["?"; visiveis_ids.len()].join(",");
        let sql = format!(
            "SELECT habito_id, data FROM habitos_registros WHERE habito_id IN ({})",
            placeholders
        );
        if let Ok(mut stmt) = conn.prepare(&sql) {
            if let Ok(rows) = stmt.query_map(params_from_iter(visiveis_ids.iter()), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            }) {
                for (hid, dt) in rows.flatten() {
                    registros_por_habito.entry(hid).or_default().insert(dt);
                }
            }
        }
    }

    let mut contagem_por_data: HashMap<String, i64> = HashMap::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT data FROM habitos_registros WHERE user_id = ?1")
    {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| r.get::<_, String>(0)) {
            for dt in rows.flatten() {
                *contagem_por_data.entry(dt).or_insert(0) += 1;
            }
        }
    }
    if let Ok(mut stmt) = conn.prepare("SELECT data FROM pomodoro WHERE user_id = ?1") {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| r.get::<_, Option<String>>(0)) {
            for dt in rows.flatten().flatten() {
                registrar_data_br_em_contagem(&dt, &mut contagem_por_data);
            }
        }
    }
    if let Ok(mut stmt) = conn.prepare("SELECT data FROM anotacoes WHERE user_id = ?1") {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| r.get::<_, Option<String>>(0)) {
            for dt in rows.flatten().flatten() {
                registrar_data_br_em_contagem(&dt, &mut contagem_por_data);
            }
        }
    }

    let hoje = Local::now().date_naive();
    let hoje_str = hoje.format("%Y-%m-%d").to_string();

    let nomes_dias = ["Seg", "Ter", "Qua", "Qui", "Sex", "Sáb", "Dom"];
    let mut ultimos_7_dias = Vec::with_capacity(7);
    let mut ultimos_7_datas = Vec::with_capacity(7);
    for i in (0..=6).rev() {
        let d = hoje - Duration::days(i);
        let d_str = d.format("%Y-%m-%d").to_string();
        let dia_semana = if i == 0 {
            "Hoje"
        } else {
            nomes_dias[d.weekday().num_days_from_monday() as usize]
        };
        ultimos_7_datas.push(d_str.clone());
        ultimos_7_dias.push(json!({
            "data": d_str,
            "diaMes": d.format("%d/%m").to_string(),
            "diaSemana": dia_semana,
        }));
    }

    let mut habitos_lista = Vec::new();
    let mut concluidos_hoje: i64 = 0;
    let mut total_proprios: i64 = 0;

    let empty_set: HashSet<String> = HashSet::new();
    for (h, perms, owner_info, shared_count) in habitos_acessiveis {
        let datas_feitas = registros_por_habito.get(&h.id).unwrap_or(&empty_set);
        if h.user_id == user_id {
            total_proprios += 1;
            if datas_feitas.contains(&hoje_str) {
                concluidos_hoje += 1;
            }
        }

        let mut streak: i64 = 0;
        let mut dia_check = hoje;
        if !datas_feitas.contains(&dia_check.format("%Y-%m-%d").to_string()) {
            dia_check -= Duration::days(1);
        }
        while datas_feitas.contains(&dia_check.format("%Y-%m-%d").to_string()) {
            streak += 1;
            dia_check -= Duration::days(1);
        }

        let mut historico_7d = Map::new();
        for d_str in &ultimos_7_datas {
            historico_7d.insert(d_str.clone(), Value::Bool(datas_feitas.contains(d_str)));
        }

        habitos_lista.push(json!({
            "id": h.id,
            "nome": h.nome,
            "icone": h.icone,
            "cor": h.cor,
            "metaSemanal": h.meta_semanal,
            "streak": streak,
            "historico7d": Value::Object(historico_7d),
            "ownerId": owner_info.id,
            "ownerNome": owner_info.nome,
            "ownerEmail": owner_info.email,
            "compartilhado": !perms.is_owner,
            "compartilhadoComCount": shared_count,
            "permissoes": perms,
        }));
    }

    let mut streak_global: i64 = 0;
    let mut dia_g = hoje;
    if contagem_por_data
        .get(&dia_g.format("%Y-%m-%d").to_string())
        .copied()
        .unwrap_or(0)
        == 0
    {
        dia_g -= Duration::days(1);
    }
    while contagem_por_data
        .get(&dia_g.format("%Y-%m-%d").to_string())
        .copied()
        .unwrap_or(0)
        > 0
    {
        streak_global += 1;
        dia_g -= Duration::days(1);
    }

    let mut heatmap = Vec::with_capacity(140);
    for i in (0..=139).rev() {
        let d = hoje - Duration::days(i);
        let d_str = d.format("%Y-%m-%d").to_string();
        let count = contagem_por_data.get(&d_str).copied().unwrap_or(0);
        heatmap.push(json!({
            "data": d_str,
            "dataFmt": d.format("%d/%m/%Y").to_string(),
            "count": count,
        }));
    }

    let livros_concluidos: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM midias WHERE user_id = ?1 AND tipo = 'Livro' AND status = 'Concluído'",
            params![user_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let midias_concluidas: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM midias WHERE user_id = ?1 AND status = 'Concluído'",
            params![user_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    drop(conn);
    let meta_livros: i64 = get_config(cfg, user_id, "META_LIVROS_ANO")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(12);

    json!({
        "habitos": habitos_lista,
        "diasSemana": ultimos_7_dias,
        "concluidosHoje": concluidos_hoje,
        "totalHabitos": total_proprios,
        "streakGlobal": streak_global,
        "heatmap": heatmap,
        "livrosConcluidos": livros_concluidos,
        "midiasConcluidas": midias_concluidas,
        "metaLivrosAno": meta_livros,
    })
}

pub fn salvar_habito_db(cfg: &AppConfig, user_id: i64, dados: &Value) -> Value {
    let nome = json_str(dados, "nome", "").trim().to_string();
    if nome.is_empty() {
        return json!({"success": false, "message": "Informe o nome do hábito."});
    }
    let icone = {
        let v = json_str(dados, "icone", "");
        if v.is_empty() {
            "fa-solid fa-fire".to_string()
        } else {
            v
        }
    };
    let cor = {
        let v = json_str(dados, "cor", "");
        if v.is_empty() {
            "#10b981".to_string()
        } else {
            v
        }
    };
    let meta = json_i64(dados, "metaSemanal").filter(|&m| m > 0).unwrap_or(7);
    let hid = json_opt_str(dados, "id");

    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };

    if let Some(hid) = hid {
        let owner_id: Option<i64> = conn
            .query_row(
                "SELECT user_id FROM habitos WHERE id = ?1",
                params![hid],
                |r| r.get(0),
            )
            .ok();
        let Some(owner_id) = owner_id else {
            return json!({"success": false, "message": "Hábito não encontrado."});
        };
        let perms = obter_permissoes_recurso(&conn, user_id, owner_id, "habito", &hid, "");
        if perms.map(|p| !p.pode_editar).unwrap_or(true) {
            return json!({"success": false, "forbidden": true, "message": "Sem permissão para editar este hábito."});
        }
        if let Err(e) = conn.execute(
            "UPDATE habitos SET nome = ?1, icone = ?2, cor = ?3, meta_semanal = ?4 WHERE id = ?5",
            params![nome, icone, cor, meta, hid],
        ) {
            return json!({"success": false, "message": e.to_string()});
        }
        return json!({"success": true, "message": "Hábito atualizado com sucesso!", "id": hid});
    }

    let target_owner_id = json_i64(dados, "ownerUserId")
        .filter(|&v| v != 0)
        .unwrap_or(user_id);
    if !pode_criar_no_espaco(&conn, user_id, target_owner_id, "habito", "") {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para criar hábito neste espaço."});
    }

    let novo_id = gerar_id_unico("HAB");
    if let Err(e) = conn.execute(
        "INSERT INTO habitos (id, user_id, nome, icone, cor, meta_semanal) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![novo_id, target_owner_id, nome, icone, cor, meta],
    ) {
        return json!({"success": false, "message": e.to_string()});
    }
    json!({"success": true, "message": "Hábito salvo com sucesso!", "id": novo_id})
}

pub fn alternar_registro_habito_db(
    cfg: &AppConfig,
    user_id: i64,
    habito_id: &str,
    data_str: &str,
) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let owner_id: Option<i64> = conn
        .query_row(
            "SELECT user_id FROM habitos WHERE id = ?1",
            params![habito_id],
            |r| r.get(0),
        )
        .ok();
    let Some(owner_id) = owner_id else {
        return json!({"success": false, "message": "Hábito não encontrado."});
    };
    let perms = obter_permissoes_recurso(&conn, user_id, owner_id, "habito", habito_id, "");
    if perms.map(|p| !p.pode_editar).unwrap_or(true) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para alterar este hábito."});
    }

    let existe = conn
        .query_row(
            "SELECT 1 FROM habitos_registros WHERE habito_id = ?1 AND data = ?2",
            params![habito_id, data_str],
            |_| Ok(()),
        )
        .is_ok();

    let marcado = if existe {
        let _ = conn.execute(
            "DELETE FROM habitos_registros WHERE habito_id = ?1 AND data = ?2",
            params![habito_id, data_str],
        );
        false
    } else {
        let _ = conn.execute(
            "INSERT INTO habitos_registros (habito_id, data, user_id) VALUES (?1, ?2, ?3)",
            params![habito_id, data_str, owner_id],
        );
        true
    };
    json!({"success": true, "marcado": marcado})
}

pub fn excluir_habito_db(cfg: &AppConfig, user_id: i64, habito_id: &str) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"success": false, "message": "Erro ao conectar ao banco."});
    };
    let owner_id: Option<i64> = conn
        .query_row(
            "SELECT user_id FROM habitos WHERE id = ?1",
            params![habito_id],
            |r| r.get(0),
        )
        .ok();
    let Some(owner_id) = owner_id else {
        return json!({"success": false, "message": "Hábito não encontrado."});
    };
    let perms = obter_permissoes_recurso(&conn, user_id, owner_id, "habito", habito_id, "");
    if perms.map(|p| !p.pode_excluir).unwrap_or(true) {
        return json!({"success": false, "forbidden": true, "message": "Sem permissão para excluir este hábito."});
    }

    let _ = conn.execute("DELETE FROM habitos WHERE id = ?1", params![habito_id]);
    let _ = conn.execute(
        "DELETE FROM habitos_registros WHERE habito_id = ?1",
        params![habito_id],
    );
    remover_compartilhamentos_do_item(&conn, owner_id, "habito", habito_id);
    json!({"success": true, "message": "Hábito removido!"})
}

pub fn salvar_meta_leitura_db(cfg: &AppConfig, user_id: i64, meta: i64) -> Value {
    let v = meta.max(1).to_string();
    set_config(cfg, user_id, "META_LIVROS_ANO", &v);
    json!({"success": true, "message": "Meta anual de leitura atualizada!"})
}

// ================= GRAFO DE CONHECIMENTO & BACKLINKS =================

fn backlink_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\[\[([^\]]+)\]\]").unwrap())
}

struct GraphAnot {
    id: String,
    topico: String,
    materia: String,
    subcategoria: String,
    conteudo: String,
    tags: String,
}

struct GraphMidia {
    id: String,
    tipo: String,
    titulo: String,
    categoria: String,
    resenha: String,
}

struct GraphCurso {
    id: String,
    nome: String,
    categoria: String,
}

fn garantir_no_categoria(
    nodes: &mut Vec<Value>,
    node_ids: &mut HashSet<String>,
    cat_nome: &str,
) -> String {
    let cat_limpa = {
        let t = cat_nome.trim();
        if t.is_empty() { "Outros" } else { t }
    };
    let nid = format!("CAT:{}", cat_limpa);
    if node_ids.insert(nid.clone()) {
        nodes.push(json!({
            "id": nid,
            "label": cat_limpa,
            "group": "categoria",
            "val": 18,
        }));
    }
    nid
}

pub fn get_grafo_conhecimento(cfg: &AppConfig, user_id: i64) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({"nodes": [], "edges": []});
    };

    let mut nodes: Vec<Value> = Vec::new();
    let mut edges: Vec<Value> = Vec::new();
    let mut node_ids: HashSet<String> = HashSet::new();

    if let Ok(mut stmt) = conn.prepare("SELECT nome FROM categorias WHERE user_id = ?1") {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| r.get::<_, String>(0)) {
            for nome in rows.flatten() {
                garantir_no_categoria(&mut nodes, &mut node_ids, &nome);
            }
        }
    }

    let mut titulo_para_id: HashMap<String, String> = HashMap::new();

    // 2. Anotações acessíveis
    let anotacoes_acessiveis =
        obter_itens_acessiveis_generic(&conn, user_id, "anotacao", "", &[], |r| {
            let id: String = r.get("id")?;
            let uid: i64 = r.get("user_id")?;
            let materia = r
                .get::<_, Option<String>>("materia")?
                .unwrap_or_default();
            let item = GraphAnot {
                id: id.clone(),
                topico: r.get::<_, Option<String>>("topico")?.unwrap_or_default(),
                materia: materia.clone(),
                subcategoria: r
                    .get::<_, Option<String>>("subcategoria")?
                    .unwrap_or_default(),
                conteudo: r.get::<_, Option<String>>("conteudo")?.unwrap_or_default(),
                tags: r.get::<_, Option<String>>("tags")?.unwrap_or_default(),
            };
            Ok((item, id, uid, materia))
        });

    let mut anotacoes_rows = Vec::new();
    for (a, perms, _, _) in anotacoes_acessiveis {
        let topico = if a.topico.is_empty() {
            "Sem título".to_string()
        } else {
            a.topico.clone()
        };
        let materia = if a.materia.is_empty() {
            "Outros".to_string()
        } else {
            a.materia.clone()
        };
        let subcat = a.subcategoria.trim().to_string();

        node_ids.insert(a.id.clone());
        titulo_para_id.insert(topico.trim().to_lowercase(), a.id.clone());
        nodes.push(json!({
            "id": a.id,
            "label": topico,
            "group": "anotacao",
            "categoria": materia,
            "subcategoria": subcat,
            "rawId": a.id,
            "compartilhado": !perms.is_owner,
            "val": 11,
        }));
        let cat_id = garantir_no_categoria(&mut nodes, &mut node_ids, &materia);
        if !subcat.is_empty() {
            let sub_id = format!("SUB:{}::{}", materia, subcat);
            if node_ids.insert(sub_id.clone()) {
                nodes.push(json!({
                    "id": sub_id,
                    "label": subcat,
                    "group": "subcategoria",
                    "categoria": materia,
                    "val": 14,
                }));
                edges.push(json!({"from": sub_id, "to": cat_id, "type": "subcategoria"}));
            }
            edges.push(json!({"from": a.id, "to": sub_id, "type": "categoria"}));
        } else {
            edges.push(json!({"from": a.id, "to": cat_id, "type": "categoria"}));
        }
        anotacoes_rows.push(a);
    }

    // 3. Mídias acessíveis
    let midias_acessiveis =
        obter_itens_acessiveis_generic(&conn, user_id, "midia", "", &[], |r| {
            let id: String = r.get("id")?;
            let uid: i64 = r.get("user_id")?;
            let cat = r.get::<_, Option<String>>("categoria")?.unwrap_or_default();
            let item = GraphMidia {
                id: id.clone(),
                tipo: r.get::<_, Option<String>>("tipo")?.unwrap_or_default(),
                titulo: r.get::<_, Option<String>>("titulo")?.unwrap_or_default(),
                categoria: cat.clone(),
                resenha: r.get::<_, Option<String>>("resenha")?.unwrap_or_default(),
            };
            Ok((item, id, uid, cat))
        });

    let mut midias_rows = Vec::new();
    for (m, perms, _, _) in midias_acessiveis {
        let titulo = if m.titulo.is_empty() {
            "Obra".to_string()
        } else {
            m.titulo.clone()
        };
        let cat = if m.categoria.is_empty() {
            "Outros".to_string()
        } else {
            m.categoria.clone()
        };
        node_ids.insert(m.id.clone());
        titulo_para_id.insert(titulo.trim().to_lowercase(), m.id.clone());
        let label = if m.tipo == "Livro" {
            format!("📚 {}", titulo)
        } else {
            format!("🎬 {}", titulo)
        };
        nodes.push(json!({
            "id": m.id,
            "label": label,
            "group": "midia",
            "categoria": cat,
            "rawId": m.id,
            "compartilhado": !perms.is_owner,
            "val": 12,
        }));
        let cat_id = garantir_no_categoria(&mut nodes, &mut node_ids, &cat);
        edges.push(json!({"from": m.id, "to": cat_id, "type": "categoria"}));
        midias_rows.push(m);
    }

    // 4. Cursos acessíveis
    let cursos_acessiveis =
        obter_itens_acessiveis_generic(&conn, user_id, "curso", "", &[], |r| {
            let id: String = r.get("id")?;
            let uid: i64 = r.get("user_id")?;
            let cat = r.get::<_, Option<String>>("categoria")?.unwrap_or_default();
            let item = GraphCurso {
                id: id.clone(),
                nome: r.get::<_, Option<String>>("nome")?.unwrap_or_default(),
                categoria: cat.clone(),
            };
            Ok((item, id, uid, cat))
        });

    for (c, perms, _, _) in cursos_acessiveis {
        let nome = if c.nome.is_empty() {
            "Curso".to_string()
        } else {
            c.nome.clone()
        };
        let cat = if c.categoria.is_empty() {
            "Outros".to_string()
        } else {
            c.categoria.clone()
        };
        node_ids.insert(c.id.clone());
        titulo_para_id.insert(nome.trim().to_lowercase(), c.id.clone());
        nodes.push(json!({
            "id": c.id,
            "label": format!("🎓 {}", nome),
            "group": "curso",
            "categoria": cat,
            "rawId": c.id,
            "compartilhado": !perms.is_owner,
            "val": 11,
        }));
        let cat_id = garantir_no_categoria(&mut nodes, &mut node_ids, &cat);
        edges.push(json!({"from": c.id, "to": cat_id, "type": "categoria"}));
    }

    // 5. Backlinks [[...]] e Tags compartilhadas
    let re = backlink_regex();
    let mut tags_map: HashMap<String, Vec<String>> = HashMap::new();

    for a in &anotacoes_rows {
        for cap in re.captures_iter(&a.conteudo) {
            if let Some(m) = cap.get(1) {
                let chave = m.as_str().trim().to_lowercase();
                if let Some(alvo_id) = titulo_para_id.get(&chave) {
                    if alvo_id != &a.id {
                        edges.push(json!({
                            "from": a.id,
                            "to": alvo_id,
                            "type": "backlink",
                            "label": "cita",
                        }));
                    }
                }
            }
        }
        for t in a.tags.split(',') {
            let t_clean = t.trim().to_lowercase();
            if !t_clean.is_empty() {
                tags_map.entry(t_clean).or_default().push(a.id.clone());
            }
        }
    }

    for m in &midias_rows {
        for cap in re.captures_iter(&m.resenha) {
            if let Some(mat) = cap.get(1) {
                let chave = mat.as_str().trim().to_lowercase();
                if let Some(alvo_id) = titulo_para_id.get(&chave) {
                    if alvo_id != &m.id {
                        edges.push(json!({
                            "from": m.id,
                            "to": alvo_id,
                            "type": "backlink",
                            "label": "cita",
                        }));
                    }
                }
            }
        }
    }

    for (tag, ids) in tags_map {
        if ids.len() > 1 {
            for i in 0..ids.len() {
                for j in (i + 1)..ids.len() {
                    edges.push(json!({
                        "from": ids[i],
                        "to": ids[j],
                        "type": "tag",
                        "label": format!("#{}", tag),
                    }));
                }
            }
        }
    }

    json!({"nodes": nodes, "edges": edges})
}
