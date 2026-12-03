use chrono::{Duration, Utc};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use rusqlite::params;
use serde_json::{json, Value};
use std::fs;

use crate::config::AppConfig;
use crate::db::get_connection;
use crate::google_auth::get_google_access_token;

async fn get_or_create_study_calendar(cfg: &AppConfig, token: &str) -> String {
    let nome_agenda = "Study Hub - Prazos & Estudos";

    if let Ok(resp) = cfg
        .http_client
        .get("https://www.googleapis.com/calendar/v3/users/me/calendarList")
        .bearer_auth(token)
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(data) = resp.json::<Value>().await {
                if let Some(items) = data.get("items").and_then(|v| v.as_array()) {
                    for cal in items {
                        if cal.get("summary").and_then(|v| v.as_str()) == Some(nome_agenda) {
                            if let Some(id) = cal.get("id").and_then(|v| v.as_str()) {
                                return id.to_string();
                            }
                        }
                    }
                }
            }
        }
    }

    if let Ok(resp) = cfg
        .http_client
        .post("https://www.googleapis.com/calendar/v3/calendars")
        .bearer_auth(token)
        .json(&json!({
            "summary": nome_agenda,
            "timeZone": "America/Sao_Paulo",
            "description": "Agenda sincronizada automaticamente pelo Study Hub PRO"
        }))
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(created) = resp.json::<Value>().await {
                if let Some(id) = created.get("id").and_then(|v| v.as_str()) {
                    return id.to_string();
                }
            }
        }
    }

    "primary".to_string()
}

struct TarefaSync {
    id: String,
    titulo: String,
    categoria: String,
    status: String,
    prazo: String,
    prioridade: String,
    descricao: String,
}

pub async fn sincronizar_tarefas_google_calendar(cfg: &AppConfig, user_id: i64) -> Value {
    let token = match get_google_access_token(cfg, false, false).await {
        Ok(t) => t,
        Err(err) => return json!({"success": false, "message": err}),
    };

    let tarefas: Vec<TarefaSync> = {
        let Ok(conn) = get_connection(cfg) else {
            return json!({"success": false, "message": "Erro ao conectar ao banco de dados."});
        };
        let mut stmt = match conn.prepare(
            "SELECT id, titulo, categoria, status, prazo, prioridade, descricao
             FROM tarefas
             WHERE user_id = ?1 AND prazo IS NOT NULL AND prazo != '' AND status != 'Concluído'",
        ) {
            Ok(s) => s,
            Err(e) => return json!({"success": false, "message": e.to_string()}),
        };
        let iter = match stmt.query_map(params![user_id], |r| {
            Ok(TarefaSync {
                id: r.get(0)?,
                titulo: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                categoria: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                status: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                prazo: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                prioridade: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                descricao: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
            })
        }) {
            Ok(i) => i,
            Err(e) => return json!({"success": false, "message": e.to_string()}),
        };
        iter.filter_map(Result::ok).collect()
    };

    if tarefas.is_empty() {
        return json!({
            "success": true,
            "message": "Nenhuma tarefa pendente com prazo para sincronizar.",
            "total": 0
        });
    }

    let cal_id = get_or_create_study_calendar(cfg, &token).await;
    let cal_enc = utf8_percent_encode(&cal_id, NON_ALPHANUMERIC).to_string();
    let agora = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();

    let events_url = format!(
        "https://www.googleapis.com/calendar/v3/calendars/{}/events",
        cal_enc
    );
    let list_resp = match cfg
        .http_client
        .get(&events_url)
        .bearer_auth(&token)
        .query(&[
            ("timeMin", agora.as_str()),
            ("maxResults", "250"),
            ("singleEvents", "true"),
        ])
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return json!({"success": false, "message": format!("Erro na sincronização da agenda: {}", e)});
        }
    };

    if !list_resp.status().is_success() {
        let status_code = list_resp.status().as_u16();
        let body = list_resp.text().await.unwrap_or_default();
        if status_code == 403 || body.to_lowercase().contains("insufficient") {
            let _ = fs::remove_file(cfg.token_path());
            return json!({
                "success": false,
                "message": "Permissão do Google Calendar ausente no token antigo. O token desatualizado foi removido automaticamente! Execute './iniciar.sh' ou clique em sincronizar novamente para conceder acesso à sua Google Agenda no navegador."
            });
        }
        return json!({"success": false, "message": format!("Erro na sincronização da agenda: {}", body)});
    }

    let list_data: Value = list_resp.json().await.unwrap_or_else(|_| json!({}));
    let existing_descriptions: Vec<String> = list_data
        .get("items")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|ev| ev.get("description").and_then(|d| d.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default();

    let mut sincronizados = 0i64;
    for t in tarefas {
        let marcador_id = format!("[ID:{}]", t.id);
        if existing_descriptions.iter().any(|d| d.contains(&marcador_id)) {
            continue;
        }

        let event_body = json!({
            "summary": format!("📌 [{}] {}", t.prioridade, t.titulo),
            "description": format!("{}\nCategoria: {}\nStatus: {}\n\n{}", marcador_id, t.categoria, t.status, t.descricao),
            "start": {"date": t.prazo},
            "end": {"date": t.prazo},
            "reminders": {
                "useDefault": false,
                "overrides": [
                    {"method": "popup", "minutes": 24 * 60},
                    {"method": "popup", "minutes": 60}
                ]
            }
        });

        match cfg
            .http_client
            .post(&events_url)
            .bearer_auth(&token)
            .json(&event_body)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => {
                sincronizados += 1;
            }
            Ok(r) => {
                let code = r.status().as_u16();
                let body = r.text().await.unwrap_or_default();
                if code == 403 || body.to_lowercase().contains("insufficient") {
                    let _ = fs::remove_file(cfg.token_path());
                    return json!({
                        "success": false,
                        "message": "Permissão do Google Calendar ausente no token antigo. O token desatualizado foi removido automaticamente! Execute './iniciar.sh' ou clique em sincronizar novamente para conceder acesso à sua Google Agenda no navegador."
                    });
                }
                return json!({"success": false, "message": format!("Erro na sincronização da agenda: {}", body)});
            }
            Err(e) => {
                return json!({"success": false, "message": format!("Erro na sincronização da agenda: {}", e)});
            }
        }
    }

    json!({
        "success": true,
        "message": format!("Sincronização concluída! {} nova(s) tarefa(s) enviada(s) para sua Google Agenda.", sincronizados),
        "total": sincronizados
    })
}

pub async fn obter_eventos_google_calendar(cfg: &AppConfig) -> Value {
    let Ok(token) = get_google_access_token(cfg, false, false).await else {
        return json!([]);
    };

    let cal_id = get_or_create_study_calendar(cfg, &token).await;
    let cal_enc = utf8_percent_encode(&cal_id, NON_ALPHANUMERIC).to_string();
    let inicio = (Utc::now() - Duration::days(30))
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string();
    let fim = (Utc::now() + Duration::days(90))
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string();

    let events_url = format!(
        "https://www.googleapis.com/calendar/v3/calendars/{}/events",
        cal_enc
    );
    let Ok(resp) = cfg
        .http_client
        .get(&events_url)
        .bearer_auth(&token)
        .query(&[
            ("timeMin", inicio.as_str()),
            ("timeMax", fim.as_str()),
            ("singleEvents", "true"),
            ("orderBy", "startTime"),
        ])
        .send()
        .await
    else {
        return json!([]);
    };

    if !resp.status().is_success() {
        return json!([]);
    }

    let Ok(data) = resp.json::<Value>().await else {
        return json!([]);
    };

    let mut eventos = Vec::new();
    if let Some(items) = data.get("items").and_then(|v| v.as_array()) {
        for ev in items {
            let start_raw = ev
                .get("start")
                .and_then(|s| s.get("date").or_else(|| s.get("dateTime")))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let start = start_raw.split('T').next().unwrap_or("").to_string();
            let summary = ev
                .get("summary")
                .and_then(|v| v.as_str())
                .unwrap_or("Compromisso");
            let id = ev.get("id").and_then(|v| v.as_str()).unwrap_or("");

            eventos.push(json!({
                "id": id,
                "title": format!("🗓️ {}", summary),
                "start": start,
                "backgroundColor": "#0284c7",
                "borderColor": "#0284c7",
                "origem": "google"
            }));
        }
    }

    Value::Array(eventos)
}
