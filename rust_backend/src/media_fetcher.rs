use regex::Regex;
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;

fn youtube_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?:v=|/)([0-9A-Za-z_-]{11})").unwrap())
}

pub async fn buscar_metadados_livro(client: &reqwest::Client, query: &str) -> Value {
    let resp = client
        .get("https://openlibrary.org/search.json")
        .query(&[("q", query), ("limit", "1")])
        .header("User-Agent", "StudyHubApp/1.0")
        .timeout(Duration::from_secs(10))
        .send()
        .await;

    match resp {
        Ok(r) if r.status().is_success() => {
            if let Ok(data) = r.json::<Value>().await {
                if let Some(doc) = data
                    .get("docs")
                    .and_then(|d| d.as_array())
                    .and_then(|a| a.first())
                {
                    let titulo = doc
                        .get("title")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let autores = doc
                        .get("author_name")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    let ano = doc
                        .get("first_publish_year")
                        .map(|v| match v {
                            Value::Number(n) => n.to_string(),
                            Value::String(s) => s.clone(),
                            _ => String::new(),
                        })
                        .unwrap_or_default();
                    let capa = doc
                        .get("cover_i")
                        .and_then(|v| v.as_i64())
                        .map(|id| format!("https://covers.openlibrary.org/b/id/{}-L.jpg", id))
                        .unwrap_or_default();
                    let categoria = doc
                        .get("subject")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first())
                        .and_then(|s| s.as_str())
                        .unwrap_or("Livros")
                        .to_string();
                    let link = doc
                        .get("key")
                        .and_then(|v| v.as_str())
                        .map(|k| format!("https://openlibrary.org{}", k))
                        .unwrap_or_default();

                    return json!({
                        "success": true,
                        "titulo": titulo,
                        "autorDiretor": autores,
                        "ano": ano,
                        "categoria": categoria,
                        "capaUrl": capa,
                        "link": link,
                        "tipo": "Livro"
                    });
                }
            }
            json!({"success": false, "message": "Nenhum livro encontrado com este termo."})
        }
        Ok(_) => json!({"success": false, "message": "Nenhum livro encontrado com este termo."}),
        Err(e) => json!({"success": false, "message": format!("Erro ao buscar livro: {}", e)}),
    }
}

pub async fn buscar_metadados_youtube(client: &reqwest::Client, url: &str) -> Value {
    let video_id = youtube_regex()
        .captures(url)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string());

    let mut titulo = String::new();
    let mut autor = String::new();

    if let Ok(resp) = client
        .get("https://www.youtube.com/oembed")
        .query(&[("url", url), ("format", "json")])
        .timeout(Duration::from_secs(5))
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(data) = resp.json::<Value>().await {
                titulo = data
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                autor = data
                    .get("author_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
            }
        }
    }

    let capa = video_id
        .map(|id| format!("https://img.youtube.com/vi/{}/hqdefault.jpg", id))
        .unwrap_or_default();

    json!({
        "success": true,
        "titulo": if titulo.is_empty() { "Vídeo do YouTube".to_string() } else { titulo },
        "autorDiretor": if autor.is_empty() { "Canal YouTube".to_string() } else { autor },
        "capaUrl": capa,
        "link": url,
        "tipo": "Vídeo"
    })
}

pub async fn buscar_metadados_midia(client: &reqwest::Client, tipo: &str, termo: &str) -> Value {
    let termo = termo.trim();
    if termo.is_empty() {
        return json!({"success": false, "message": "Termo de busca vazio."});
    }

    if termo.contains("youtube.com") || termo.contains("youtu.be") {
        buscar_metadados_youtube(client, termo).await
    } else if tipo == "Livro"
        || tipo == "Artigo"
        || (!termo.contains("http://") && !termo.contains("https://"))
    {
        buscar_metadados_livro(client, termo).await
    } else {
        json!({
            "success": true,
            "titulo": termo,
            "link": termo,
            "autorDiretor": "",
            "capaUrl": "",
            "tipo": if tipo.is_empty() { "Geral" } else { tipo }
        })
    }
}
