use calamine::{open_workbook, Data, Reader, Xlsx};
use chrono::{Duration, Local, NaiveDate};
use rand::RngCore;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

use crate::config::AppConfig;
use crate::db::{
    gerar_id_unico, get_connection, is_quadrante_eisenhower, json_i64, json_str, json_str_alt,
};

#[derive(Debug, Default, serde::Serialize)]
pub struct ImportResumo {
    pub anotacoes: i64,
    pub tarefas: i64,
    pub cursos: i64,
    pub categorias: i64,
    pub flashcards: i64,
    pub pomodoro: i64,
}

impl ImportResumo {
    pub fn total(&self) -> i64 {
        self.anotacoes
            + self.tarefas
            + self.cursos
            + self.categorias
            + self.flashcards
            + self.pomodoro
    }
}

pub fn normalizar_nome(texto: &str) -> String {
    texto
        .nfkd()
        .filter(|c| c.is_ascii())
        .collect::<String>()
        .trim()
        .to_lowercase()
}

fn cell_is_none(cell: Option<&Data>) -> bool {
    matches!(cell, None | Some(Data::Empty))
}

fn cell_to_string(cell: Option<&Data>) -> String {
    match cell {
        None | Some(Data::Empty) | Some(Data::Error(_)) => String::new(),
        Some(Data::String(s)) => s.clone(),
        Some(Data::Int(i)) => i.to_string(),
        Some(Data::Float(f)) => {
            if f.fract() == 0.0 && *f >= (i64::MIN as f64) && *f <= (i64::MAX as f64) {
                (*f as i64).to_string()
            } else {
                f.to_string()
            }
        }
        Some(Data::Bool(b)) => {
            if *b {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        Some(Data::DateTime(dt)) => format_excel_serial(dt.as_f64(), "%d/%m/%Y"),
        Some(Data::DateTimeIso(s)) | Some(Data::DurationIso(s)) => s.clone(),
    }
}

fn cell_to_trimmed(cell: Option<&Data>) -> String {
    cell_to_string(cell).trim().to_string()
}

fn format_excel_serial(serial: f64, formato: &str) -> String {
    if !serial.is_finite() {
        return String::new();
    }
    let Some(base) = NaiveDate::from_ymd_opt(1899, 12, 30) else {
        return String::new();
    };
    let Some(base_dt) = base.and_hms_opt(0, 0, 0) else {
        return String::new();
    };
    let secs = (serial * 86400.0).round() as i64;
    let dt = base_dt + Duration::seconds(secs);
    dt.format(formato).to_string()
}

fn formatar_data_cell(cell: Option<&Data>, formato: &str) -> String {
    match cell {
        None | Some(Data::Empty) | Some(Data::Error(_)) => String::new(),
        Some(Data::DateTime(dt)) => format_excel_serial(dt.as_f64(), formato),
        _ => cell_to_trimmed(cell),
    }
}

fn cell_to_int(cell: Option<&Data>, default: i64) -> i64 {
    match cell {
        Some(Data::Int(i)) => *i,
        Some(Data::Float(f)) => *f as i64,
        Some(Data::String(s)) => s
            .trim()
            .parse::<i64>()
            .or_else(|_| s.trim().parse::<f64>().map(|f| f as i64))
            .unwrap_or(default),
        _ => default,
    }
}

fn resolver_id_importacao(
    conn: &Connection,
    tabela: &str,
    item_id: &str,
    user_id: i64,
    prefixo: &str,
) -> String {
    let raw_id = item_id.trim();
    if raw_id.is_empty() {
        return gerar_id_unico(prefixo);
    }

    let existing_owner: Option<i64> = conn
        .query_row(
            &format!("SELECT user_id FROM {} WHERE id = ?1", tabela),
            params![raw_id],
            |r| r.get(0),
        )
        .ok();

    match existing_owner {
        None => raw_id.to_string(),
        Some(oid) if oid == user_id => raw_id.to_string(),
        Some(_) => {
            let mut rnd = [0u8; 2];
            rand::thread_rng().fill_bytes(&mut rnd);
            format!("{}-U{}-{}", raw_id, user_id, hex::encode(rnd))
        }
    }
}

pub fn importar_arquivo_xlsx(
    cfg: &AppConfig,
    caminho: &Path,
    user_id: i64,
) -> Result<ImportResumo, String> {
    let mut wb: Xlsx<std::io::BufReader<std::fs::File>> =
        open_workbook(caminho).map_err(|e: calamine::XlsxError| e.to_string())?;
    let mut resumo = ImportResumo::default();

    let mut conn = get_connection(cfg).map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;

    let sheet_names = wb.sheet_names().to_vec();
    for sheet_name in sheet_names {
        let norm = normalizar_nome(&sheet_name);
        let Ok(range) = wb.worksheet_range(&sheet_name) else {
            continue;
        };
        let rows: Vec<&[Data]> = range.rows().collect();
        if rows.len() < 2 {
            continue;
        }
        let dados_linhas = &rows[1..];

        if norm.contains("anotac") {
            for r in dados_linhas {
                if cell_is_none(r.first()) {
                    continue;
                }
                let aid = resolver_id_importacao(&tx, "anotacoes", &cell_to_trimmed(r.first()), user_id, "NOTE");
                let adata = formatar_data_cell(r.get(1), "%d/%m/%Y %H:%M");
                let materia = cell_to_trimmed(r.get(2));
                let topico = cell_to_trimmed(r.get(3));
                let conteudo = cell_to_string(r.get(4));
                let tags = cell_to_trimmed(r.get(5));
                let link = cell_to_trimmed(r.get(6));
                let anexo_nome = cell_to_trimmed(r.get(7));
                let anexo_url = cell_to_trimmed(r.get(8));
                let subcategoria = cell_to_trimmed(r.get(9));

                if !materia.is_empty() && !subcategoria.is_empty() {
                    let _ = tx.execute(
                        "INSERT OR IGNORE INTO subcategorias (user_id, categoria, nome) VALUES (?1, ?2, ?3)",
                        params![user_id, materia, subcategoria],
                    );
                }
                tx.execute(
                    "INSERT OR REPLACE INTO anotacoes (id, user_id, data, materia, subcategoria, topico, conteudo, tags, link, anexo_nome, anexo_url)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![aid, user_id, adata, materia, subcategoria, topico, conteudo, tags, link, anexo_nome, anexo_url],
                ).map_err(|e| e.to_string())?;
                resumo.anotacoes += 1;
            }
        } else if norm.contains("tarefa") {
            for r in dados_linhas {
                if cell_is_none(r.first()) {
                    continue;
                }
                let tid = resolver_id_importacao(&tx, "tarefas", &cell_to_trimmed(r.first()), user_id, "TASK");
                let data_criacao = formatar_data_cell(r.get(1), "%d/%m/%Y");
                let titulo = cell_to_trimmed(r.get(2));
                let categoria = cell_to_trimmed(r.get(3));
                let status = {
                    let s = cell_to_trimmed(r.get(4));
                    if s.is_empty() && cell_is_none(r.get(4)) {
                        "Pendente".to_string()
                    } else {
                        s
                    }
                };
                let prazo = formatar_data_cell(r.get(5), "%Y-%m-%d");
                let prioridade = {
                    let p = cell_to_trimmed(r.get(6));
                    if p.is_empty() && cell_is_none(r.get(6)) {
                        "Média".to_string()
                    } else {
                        p
                    }
                };
                let descricao = cell_to_string(r.get(7));
                let anexo_nome = cell_to_trimmed(r.get(8));
                let anexo_url = cell_to_trimmed(r.get(9));
                let mut eisenhower = cell_to_trimmed(r.get(10)).to_lowercase();
                if !is_quadrante_eisenhower(&eisenhower) {
                    eisenhower.clear();
                }

                tx.execute(
                    "INSERT OR REPLACE INTO tarefas (id, user_id, data_criacao, titulo, categoria, status, prazo, prioridade, descricao, anexo_nome, anexo_url, eisenhower)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![tid, user_id, data_criacao, titulo, categoria, status, prazo, prioridade, descricao, anexo_nome, anexo_url, eisenhower],
                ).map_err(|e| e.to_string())?;
                resumo.tarefas += 1;
            }
        } else if norm.contains("curso") {
            for r in dados_linhas {
                if cell_is_none(r.first()) {
                    continue;
                }
                let cid = resolver_id_importacao(&tx, "cursos", &cell_to_trimmed(r.first()), user_id, "CRS");
                let nome = cell_to_trimmed(r.get(1));
                let instituicao = cell_to_trimmed(r.get(2));
                let categoria = cell_to_trimmed(r.get(3));
                let carga_horaria = cell_to_trimmed(r.get(4));
                let status = {
                    let s = cell_to_trimmed(r.get(5));
                    if s.is_empty() && cell_is_none(r.get(5)) {
                        "Em Andamento".to_string()
                    } else {
                        s
                    }
                };
                let link = cell_to_trimmed(r.get(6));

                tx.execute(
                    "INSERT OR REPLACE INTO cursos (id, user_id, nome, instituicao, categoria, carga_horaria, status, link)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![cid, user_id, nome, instituicao, categoria, carga_horaria, status, link],
                ).map_err(|e| e.to_string())?;
                resumo.cursos += 1;
            }
        } else if norm.contains("subcategoria") {
            for r in dados_linhas {
                if cell_is_none(r.first()) {
                    continue;
                }
                let cat = cell_to_trimmed(r.first());
                let sub = cell_to_trimmed(r.get(1));
                if !cat.is_empty() && !sub.is_empty() {
                    let _ = tx.execute(
                        "INSERT OR IGNORE INTO subcategorias (user_id, categoria, nome) VALUES (?1, ?2, ?3)",
                        params![user_id, cat, sub],
                    );
                }
            }
        } else if norm.contains("categoria") {
            for r in dados_linhas {
                if cell_is_none(r.first()) {
                    continue;
                }
                let nome = cell_to_trimmed(r.first());
                if !nome.is_empty() {
                    let _ = tx.execute(
                        "INSERT OR IGNORE INTO categorias (user_id, nome) VALUES (?1, ?2)",
                        params![user_id, nome],
                    );
                    resumo.categorias += 1;
                }
            }
        } else if norm.contains("flashcard") {
            for r in dados_linhas {
                if cell_is_none(r.first()) {
                    continue;
                }
                let fid = resolver_id_importacao(&tx, "flashcards", &cell_to_trimmed(r.first()), user_id, "FC");
                let categoria = cell_to_trimmed(r.get(1));
                let frente = cell_to_trimmed(r.get(2));
                let verso = cell_to_trimmed(r.get(3));
                let nivel = {
                    let n = cell_to_trimmed(r.get(4));
                    if n.is_empty() && cell_is_none(r.get(4)) {
                        "Novo".to_string()
                    } else {
                        n
                    }
                };
                let mut ultima = formatar_data_cell(r.get(5), "%d/%m/%Y");
                if ultima.is_empty() {
                    ultima = "Nunca".to_string();
                }

                tx.execute(
                    "INSERT OR REPLACE INTO flashcards (id, user_id, categoria, frente, verso, nivel, ultima_revisao)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![fid, user_id, categoria, frente, verso, nivel, ultima],
                ).map_err(|e| e.to_string())?;
                resumo.flashcards += 1;
            }
        } else if norm.contains("pomo") {
            for r in dados_linhas {
                if cell_is_none(r.first()) {
                    continue;
                }
                let pid = resolver_id_importacao(&tx, "pomodoro", &cell_to_trimmed(r.first()), user_id, "POMO");
                let pdata = formatar_data_cell(r.get(1), "%d/%m/%Y %H:%M");
                let categoria = {
                    let c = cell_to_trimmed(r.get(2));
                    if c.is_empty() && cell_is_none(r.get(2)) {
                        "Geral".to_string()
                    } else {
                        c
                    }
                };
                let minutos = cell_to_int(r.get(3), 25);

                tx.execute(
                    "INSERT OR REPLACE INTO pomodoro (id, user_id, data, categoria, minutos)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![pid, user_id, pdata, categoria, minutos],
                ).map_err(|e| e.to_string())?;
                resumo.pomodoro += 1;
            }
        }
    }

    tx.commit().map_err(|e| e.to_string())?;
    Ok(resumo)
}

pub fn importar_arquivo_json(
    cfg: &AppConfig,
    caminho: &Path,
    user_id: i64,
) -> Result<ImportResumo, String> {
    let raw = fs::read_to_string(caminho).map_err(|e| e.to_string())?;
    let dados: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let mut resumo = ImportResumo::default();

    let mut conn = get_connection(cfg).map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;

    if let Some(arr) = dados.get("categorias").and_then(|v| v.as_array()) {
        for c in arr {
            let nome = if let Some(s) = c.as_str() {
                s.trim().to_string()
            } else {
                json_str(c, "nome", "").trim().to_string()
            };
            if !nome.is_empty() {
                let _ = tx.execute(
                    "INSERT OR IGNORE INTO categorias (user_id, nome) VALUES (?1, ?2)",
                    params![user_id, nome],
                );
                resumo.categorias += 1;
            }
        }
    }

    if let Some(arr) = dados.get("subcategorias").and_then(|v| v.as_array()) {
        for s in arr {
            if s.is_object() {
                let cat = json_str(s, "categoria", "").trim().to_string();
                let nome = json_str(s, "nome", "").trim().to_string();
                if !cat.is_empty() && !nome.is_empty() {
                    let _ = tx.execute(
                        "INSERT OR IGNORE INTO subcategorias (user_id, categoria, nome) VALUES (?1, ?2, ?3)",
                        params![user_id, cat, nome],
                    );
                }
            }
        }
    }

    if let Some(arr) = dados.get("anotacoes").and_then(|v| v.as_array()) {
        for a in arr {
            let aid = resolver_id_importacao(&tx, "anotacoes", &json_str(a, "id", ""), user_id, "NOTE");
            let materia = json_str(a, "materia", "").trim().to_string();
            let subcategoria = json_str(a, "subcategoria", "").trim().to_string();
            if !materia.is_empty() && !subcategoria.is_empty() {
                let _ = tx.execute(
                    "INSERT OR IGNORE INTO subcategorias (user_id, categoria, nome) VALUES (?1, ?2, ?3)",
                    params![user_id, materia, subcategoria],
                );
            }
            let capa_pos = a
                .get("capaPosicao")
                .or_else(|| a.get("capa_posicao"))
                .and_then(|v| v.as_i64())
                .unwrap_or(50)
                .clamp(0, 100);
            let largura = json_str_alt(a, "larguraPagina", "largura_pagina", "normal");
            tx.execute(
                "INSERT OR REPLACE INTO anotacoes (id, user_id, data, materia, subcategoria, topico, conteudo, tags, link, anexo_nome, anexo_url, capa_url, capa_posicao, icone, blocos_json, desenho_overlay_json, largura_pagina)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
                params![
                    aid,
                    user_id,
                    json_str(a, "data", ""),
                    materia,
                    subcategoria,
                    json_str(a, "topico", ""),
                    json_str(a, "conteudo", ""),
                    json_str(a, "tags", ""),
                    json_str(a, "link", ""),
                    json_str_alt(a, "anexoNome", "anexo_nome", ""),
                    json_str_alt(a, "anexoUrl", "anexo_url", ""),
                    json_str_alt(a, "capaUrl", "capa_url", ""),
                    capa_pos,
                    json_str(a, "icone", ""),
                    json_str_alt(a, "blocosJson", "blocos_json", ""),
                    json_str_alt(a, "desenhoOverlayJson", "desenho_overlay_json", ""),
                    if largura == "wide" { "wide" } else { "normal" },
                ],
            )
            .map_err(|e| e.to_string())?;
            resumo.anotacoes += 1;
        }
    }

    if let Some(arr) = dados.get("tarefas").and_then(|v| v.as_array()) {
        for t in arr {
            let tid = resolver_id_importacao(&tx, "tarefas", &json_str(t, "id", ""), user_id, "TASK");
            let mut eisenhower = json_str(t, "eisenhower", "").trim().to_lowercase();
            if !is_quadrante_eisenhower(&eisenhower) {
                eisenhower.clear();
            }
            tx.execute(
                "INSERT OR REPLACE INTO tarefas (id, user_id, data_criacao, titulo, categoria, status, prazo, prioridade, descricao, anexo_nome, anexo_url, eisenhower)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    tid,
                    user_id,
                    json_str_alt(t, "dataCriacao", "data_criacao", ""),
                    json_str(t, "titulo", ""),
                    json_str(t, "categoria", ""),
                    json_str(t, "status", "Pendente"),
                    json_str(t, "prazo", ""),
                    json_str(t, "prioridade", "Média"),
                    json_str(t, "descricao", ""),
                    json_str_alt(t, "anexoNome", "anexo_nome", ""),
                    json_str_alt(t, "anexoUrl", "anexo_url", ""),
                    eisenhower,
                ],
            )
            .map_err(|e| e.to_string())?;
            resumo.tarefas += 1;
        }
    }

    if let Some(arr) = dados.get("cursos").and_then(|v| v.as_array()) {
        for c in arr {
            let cid = resolver_id_importacao(&tx, "cursos", &json_str(c, "id", ""), user_id, "CRS");
            tx.execute(
                "INSERT OR REPLACE INTO cursos (id, user_id, nome, instituicao, categoria, carga_horaria, status, link)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    cid,
                    user_id,
                    json_str(c, "nome", ""),
                    json_str(c, "instituicao", ""),
                    json_str(c, "categoria", ""),
                    json_str_alt(c, "cargaHoraria", "carga_horaria", ""),
                    json_str(c, "status", "Em Andamento"),
                    json_str(c, "link", ""),
                ],
            )
            .map_err(|e| e.to_string())?;
            resumo.cursos += 1;
        }
    }

    if let Some(arr) = dados.get("flashcards").and_then(|v| v.as_array()) {
        for fc in arr {
            let fid = resolver_id_importacao(&tx, "flashcards", &json_str(fc, "id", ""), user_id, "FC");
            tx.execute(
                "INSERT OR REPLACE INTO flashcards (id, user_id, categoria, frente, verso, nivel, ultima_revisao)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    fid,
                    user_id,
                    json_str(fc, "categoria", ""),
                    json_str(fc, "frente", ""),
                    json_str(fc, "verso", ""),
                    json_str(fc, "nivel", "Novo"),
                    json_str_alt(fc, "ultimaRevisao", "ultima_revisao", "Nunca"),
                ],
            )
            .map_err(|e| e.to_string())?;
            resumo.flashcards += 1;
        }
    }

    if let Some(arr) = dados.get("pomodoro").and_then(|v| v.as_array()) {
        for p in arr {
            let pid = resolver_id_importacao(&tx, "pomodoro", &json_str(p, "id", ""), user_id, "POMO");
            tx.execute(
                "INSERT OR REPLACE INTO pomodoro (id, user_id, data, categoria, minutos)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    pid,
                    user_id,
                    json_str(p, "data", ""),
                    json_str(p, "categoria", "Geral"),
                    json_i64(p, "minutos").unwrap_or(25),
                ],
            )
            .map_err(|e| e.to_string())?;
            resumo.pomodoro += 1;
        }
    }

    if let Some(arr) = dados.get("midias").and_then(|v| v.as_array()) {
        for m in arr {
            let mid = resolver_id_importacao(&tx, "midias", &json_str(m, "id", ""), user_id, "MID");
            tx.execute(
                "INSERT OR REPLACE INTO midias (
                    id, user_id, tipo, titulo, autor_diretor, ano, categoria, status,
                    nota, capa_url, link, resenha, citacoes, data_criacao, data_conclusao
                )
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                params![
                    mid,
                    user_id,
                    json_str(m, "tipo", "Livro"),
                    json_str(m, "titulo", ""),
                    json_str_alt(m, "autorDiretor", "autor_diretor", ""),
                    json_str(m, "ano", ""),
                    json_str(m, "categoria", ""),
                    json_str(m, "status", "Quero Ler/Ver"),
                    json_i64(m, "nota").unwrap_or(0),
                    json_str_alt(m, "capaUrl", "capa_url", ""),
                    json_str(m, "link", ""),
                    json_str(m, "resenha", ""),
                    json_str(m, "citacoes", ""),
                    json_str_alt(m, "dataCriacao", "data_criacao", ""),
                    json_str_alt(m, "dataConclusao", "data_conclusao", ""),
                ],
            )
            .map_err(|e| e.to_string())?;
        }
    }

    let mut habito_id_map: HashMap<String, String> = HashMap::new();
    if let Some(arr) = dados.get("habitos").and_then(|v| v.as_array()) {
        for h in arr {
            let old_hid = json_str(h, "id", "");
            let hid = resolver_id_importacao(&tx, "habitos", &old_hid, user_id, "HAB");
            if !old_hid.is_empty() {
                habito_id_map.insert(old_hid, hid.clone());
            }
            let meta = json_i64(h, "metaSemanal")
                .or_else(|| json_i64(h, "meta_semanal"))
                .filter(|&v| v > 0)
                .unwrap_or(7);
            tx.execute(
                "INSERT OR REPLACE INTO habitos (id, user_id, nome, icone, cor, meta_semanal)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    hid,
                    user_id,
                    json_str(h, "nome", ""),
                    json_str(h, "icone", "fa-solid fa-fire"),
                    json_str(h, "cor", "#10b981"),
                    meta,
                ],
            )
            .map_err(|e| e.to_string())?;
        }
    }

    if let Some(arr) = dados.get("habitosRegistros").and_then(|v| v.as_array()) {
        for hr in arr {
            let raw_hid = json_str_alt(hr, "habitoId", "habito_id", "").trim().to_string();
            let dt = json_str(hr, "data", "").trim().to_string();
            if raw_hid.is_empty() || dt.is_empty() {
                continue;
            }
            let target_hid = habito_id_map
                .get(&raw_hid)
                .cloned()
                .unwrap_or(raw_hid);
            let owner: Option<i64> = tx
                .query_row(
                    "SELECT user_id FROM habitos WHERE id = ?1",
                    params![target_hid],
                    |r| r.get(0),
                )
                .ok();
            if owner == Some(user_id) {
                let _ = tx.execute(
                    "INSERT OR IGNORE INTO habitos_registros (habito_id, data, user_id) VALUES (?1, ?2, ?3)",
                    params![target_hid, dt, user_id],
                );
            }
        }
    }

    tx.commit().map_err(|e| e.to_string())?;
    Ok(resumo)
}

pub fn exportar_todos_dados(cfg: &AppConfig, user_id: i64) -> Value {
    let Ok(conn) = get_connection(cfg) else {
        return json!({});
    };

    let mut categorias = Vec::new();
    if let Ok(mut stmt) = conn.prepare("SELECT nome FROM categorias WHERE user_id = ?1 ORDER BY id ASC") {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| r.get::<_, String>(0)) {
            for c in rows.flatten() {
                categorias.push(c);
            }
        }
    }

    let mut subcategorias = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, categoria, nome FROM subcategorias WHERE user_id = ?1 ORDER BY categoria ASC, nome ASC",
    ) {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| {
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

    let mut anotacoes = Vec::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT * FROM anotacoes WHERE user_id = ?1 ORDER BY rowid DESC")
    {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| {
            Ok(json!({
                "id": r.get::<_, String>("id")?,
                "data": r.get::<_, Option<String>>("data")?.unwrap_or_default(),
                "materia": r.get::<_, Option<String>>("materia")?.unwrap_or_default(),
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
            }))
        }) {
            for a in rows.flatten() {
                anotacoes.push(a);
            }
        }
    }

    let mut tarefas = Vec::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT * FROM tarefas WHERE user_id = ?1 ORDER BY rowid DESC")
    {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| {
            Ok(json!({
                "id": r.get::<_, String>("id")?,
                "dataCriacao": r.get::<_, Option<String>>("data_criacao")?.unwrap_or_default(),
                "titulo": r.get::<_, Option<String>>("titulo")?.unwrap_or_default(),
                "categoria": r.get::<_, Option<String>>("categoria")?.unwrap_or_default(),
                "status": r.get::<_, Option<String>>("status")?.unwrap_or_default(),
                "prazo": r.get::<_, Option<String>>("prazo")?.unwrap_or_default(),
                "prioridade": r.get::<_, Option<String>>("prioridade")?.unwrap_or_default(),
                "descricao": r.get::<_, Option<String>>("descricao")?.unwrap_or_default(),
                "anexoNome": r.get::<_, Option<String>>("anexo_nome")?.unwrap_or_default(),
                "anexoUrl": r.get::<_, Option<String>>("anexo_url")?.unwrap_or_default(),
                "eisenhower": r.get::<_, Option<String>>("eisenhower")?.unwrap_or_default(),
            }))
        }) {
            for t in rows.flatten() {
                tarefas.push(t);
            }
        }
    }

    let mut cursos = Vec::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT * FROM cursos WHERE user_id = ?1 ORDER BY rowid DESC")
    {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| {
            Ok(json!({
                "id": r.get::<_, String>("id")?,
                "nome": r.get::<_, Option<String>>("nome")?.unwrap_or_default(),
                "instituicao": r.get::<_, Option<String>>("instituicao")?.unwrap_or_default(),
                "categoria": r.get::<_, Option<String>>("categoria")?.unwrap_or_default(),
                "cargaHoraria": r.get::<_, Option<String>>("carga_horaria")?.unwrap_or_default(),
                "status": r.get::<_, Option<String>>("status")?.unwrap_or_default(),
                "link": r.get::<_, Option<String>>("link")?.unwrap_or_default(),
            }))
        }) {
            for c in rows.flatten() {
                cursos.push(c);
            }
        }
    }

    let mut flashcards = Vec::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT * FROM flashcards WHERE user_id = ?1 ORDER BY rowid DESC")
    {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| {
            Ok(json!({
                "id": r.get::<_, String>("id")?,
                "categoria": r.get::<_, Option<String>>("categoria")?.unwrap_or_default(),
                "frente": r.get::<_, Option<String>>("frente")?.unwrap_or_default(),
                "verso": r.get::<_, Option<String>>("verso")?.unwrap_or_default(),
                "nivel": r.get::<_, Option<String>>("nivel")?.unwrap_or_default(),
                "ultimaRevisao": r.get::<_, Option<String>>("ultima_revisao")?.unwrap_or_default(),
            }))
        }) {
            for f in rows.flatten() {
                flashcards.push(f);
            }
        }
    }

    let mut pomodoro = Vec::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT * FROM pomodoro WHERE user_id = ?1 ORDER BY rowid DESC")
    {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| {
            Ok(json!({
                "id": r.get::<_, String>("id")?,
                "data": r.get::<_, Option<String>>("data")?.unwrap_or_default(),
                "categoria": r.get::<_, Option<String>>("categoria")?.unwrap_or_default(),
                "minutos": r.get::<_, Option<i64>>("minutos")?.unwrap_or(25),
            }))
        }) {
            for p in rows.flatten() {
                pomodoro.push(p);
            }
        }
    }

    let mut midias = Vec::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT * FROM midias WHERE user_id = ?1 ORDER BY rowid DESC")
    {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| {
            Ok(json!({
                "id": r.get::<_, String>("id")?,
                "tipo": r.get::<_, Option<String>>("tipo")?.unwrap_or_default(),
                "titulo": r.get::<_, Option<String>>("titulo")?.unwrap_or_default(),
                "autorDiretor": r.get::<_, Option<String>>("autor_diretor")?.unwrap_or_default(),
                "ano": r.get::<_, Option<String>>("ano")?.unwrap_or_default(),
                "categoria": r.get::<_, Option<String>>("categoria")?.unwrap_or_default(),
                "status": r.get::<_, Option<String>>("status")?.unwrap_or_default(),
                "nota": r.get::<_, Option<i64>>("nota")?.unwrap_or(0),
                "capaUrl": r.get::<_, Option<String>>("capa_url")?.unwrap_or_default(),
                "link": r.get::<_, Option<String>>("link")?.unwrap_or_default(),
                "resenha": r.get::<_, Option<String>>("resenha")?.unwrap_or_default(),
                "citacoes": r.get::<_, Option<String>>("citacoes")?.unwrap_or_default(),
                "dataCriacao": r.get::<_, Option<String>>("data_criacao")?.unwrap_or_default(),
                "dataConclusao": r.get::<_, Option<String>>("data_conclusao")?.unwrap_or_default(),
            }))
        }) {
            for m in rows.flatten() {
                midias.push(m);
            }
        }
    }

    let mut habitos = Vec::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT * FROM habitos WHERE user_id = ?1 ORDER BY rowid ASC")
    {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| {
            Ok(json!({
                "id": r.get::<_, String>("id")?,
                "nome": r.get::<_, Option<String>>("nome")?.unwrap_or_default(),
                "icone": r.get::<_, Option<String>>("icone")?.unwrap_or_default(),
                "cor": r.get::<_, Option<String>>("cor")?.unwrap_or_default(),
                "metaSemanal": r.get::<_, Option<i64>>("meta_semanal")?.unwrap_or(7),
            }))
        }) {
            for h in rows.flatten() {
                habitos.push(h);
            }
        }
    }

    let mut habitos_registros = Vec::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT habito_id, data FROM habitos_registros WHERE user_id = ?1")
    {
        if let Ok(rows) = stmt.query_map(params![user_id], |r| {
            Ok(json!({
                "habitoId": r.get::<_, String>(0)?,
                "data": r.get::<_, String>(1)?,
            }))
        }) {
            for hr in rows.flatten() {
                habitos_registros.push(hr);
            }
        }
    }

    json!({
        "versao": "4.0",
        "geradoEm": Local::now().format("%Y-%m-%dT%H:%M:%S%.6f").to_string(),
        "categorias": categorias,
        "subcategorias": subcategorias,
        "anotacoes": anotacoes,
        "tarefas": tarefas,
        "cursos": cursos,
        "flashcards": flashcards,
        "pomodoro": pomodoro,
        "midias": midias,
        "habitos": habitos,
        "habitosRegistros": habitos_registros,
    })
}
