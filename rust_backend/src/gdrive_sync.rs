use chrono::{DateTime, Local, Utc};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::PathBuf;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::config::AppConfig;
use crate::google_auth::get_google_access_token;

pub fn status_drive(cfg: &AppConfig) -> Value {
    let tem_cred = cfg.credentials_path().exists();
    let tem_token = cfg.token_path().exists();
    let ativo = cfg.is_drive_sync_enabled();

    if !ativo {
        return json!({
            "status": "desativado",
            "mensagem": "Sincronização desativada nas configurações (.env)."
        });
    }
    if tem_token {
        return json!({
            "status": "conectado",
            "mensagem": "Google Drive conectado e pronto para sincronizar!"
        });
    }
    if tem_cred {
        return json!({
            "status": "pendente_autorizacao",
            "mensagem": "credentials.json detectado. Inicie o programa para autorizar o acesso."
        });
    }
    json!({
        "status": "nao_configurado",
        "mensagem": "credentials.json não encontrado. Veja o arquivo INSTRUCOES_DRIVE.md."
    })
}

pub fn criar_pacote_backup_local(cfg: &AppConfig) -> Result<PathBuf, String> {
    let _ = fs::create_dir_all(&cfg.backups_dir);
    let now = Local::now();
    let timestamp = now.format("%Y%m%d_%H%M%S").to_string();
    let zip_filename = format!("study_hub_backup_{}.zip", timestamp);
    let zip_filepath = cfg.backups_dir.join(&zip_filename);
    let latest_filepath = cfg.backups_dir.join("study_hub_latest_backup.zip");

    let file = File::create(&zip_filepath).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    if cfg.db_path.exists() {
        let db_bytes = fs::read(&cfg.db_path).map_err(|e| e.to_string())?;
        zip.start_file("study_hub.db", options)
            .map_err(|e| e.to_string())?;
        zip.write_all(&db_bytes).map_err(|e| e.to_string())?;
    }

    if cfg.uploads_dir.exists() {
        for entry in WalkDir::new(&cfg.uploads_dir).into_iter().flatten() {
            if entry.file_type().is_file() {
                let fpath = entry.path();
                if let Ok(rel) = fpath.strip_prefix(&cfg.base_dir) {
                    let arcname = rel.to_string_lossy().replace('\\', "/");
                    if let Ok(bytes) = fs::read(fpath) {
                        zip.start_file(arcname, options)
                            .map_err(|e| e.to_string())?;
                        zip.write_all(&bytes).map_err(|e| e.to_string())?;
                    }
                }
            }
        }
    }

    let metadata = json!({
        "geradoEm": now.format("%Y-%m-%dT%H:%M:%S%.6f").to_string(),
        "timestamp": timestamp,
        "versao": "2.0"
    });
    let meta_str = serde_json::to_string_pretty(&metadata).unwrap_or_default();
    zip.start_file("metadata.json", options)
        .map_err(|e| e.to_string())?;
    zip.write_all(meta_str.as_bytes())
        .map_err(|e| e.to_string())?;

    zip.finish().map_err(|e| e.to_string())?;
    let _ = fs::copy(&zip_filepath, &latest_filepath);

    Ok(zip_filepath)
}

async fn get_or_create_drive_folder(cfg: &AppConfig, token: &str) -> Result<String, String> {
    let folder_name = cfg.drive_folder_name();
    let escaped = folder_name.replace('\'', "\\'");
    let query = format!(
        "mimeType='application/vnd.google-apps.folder' and name='{}' and trashed=false",
        escaped
    );

    let resp = cfg
        .http_client
        .get("https://www.googleapis.com/drive/v3/files")
        .bearer_auth(token)
        .query(&[
            ("q", query.as_str()),
            ("spaces", "drive"),
            ("fields", "files(id, name)"),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        let txt = resp.text().await.unwrap_or_default();
        return Err(format!("Erro ao listar pasta no Drive: {}", txt));
    }

    let data: Value = resp.json().await.map_err(|e| e.to_string())?;
    if let Some(id) = data
        .get("files")
        .and_then(|f| f.as_array())
        .and_then(|a| a.first())
        .and_then(|f| f.get("id"))
        .and_then(|v| v.as_str())
    {
        return Ok(id.to_string());
    }

    let create_resp = cfg
        .http_client
        .post("https://www.googleapis.com/drive/v3/files")
        .bearer_auth(token)
        .query(&[("fields", "id")])
        .json(&json!({
            "name": folder_name,
            "mimeType": "application/vnd.google-apps.folder"
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !create_resp.status().is_success() {
        let txt = create_resp.text().await.unwrap_or_default();
        return Err(format!("Erro ao criar pasta no Drive: {}", txt));
    }

    let created: Value = create_resp.json().await.map_err(|e| e.to_string())?;
    created
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "Resposta do Drive sem ID de pasta.".to_string())
}

pub async fn enviar_backup_para_drive(cfg: &AppConfig) -> Value {
    if !cfg.is_drive_sync_enabled() {
        return json!({"success": false, "message": "Sincronização com Google Drive desativada no .env."});
    }

    let token = match get_google_access_token(cfg, false, false).await {
        Ok(t) => t,
        Err(err) => return json!({"success": false, "message": err}),
    };

    let cfg_clone = cfg.clone();
    let zip_path = match tokio::task::spawn_blocking(move || criar_pacote_backup_local(&cfg_clone))
        .await
    {
        Ok(Ok(p)) => p,
        Ok(Err(e)) => {
            return json!({"success": false, "message": format!("Erro no upload para o Google Drive: {}", e)});
        }
        Err(e) => {
            return json!({"success": false, "message": format!("Erro no upload para o Google Drive: {}", e)});
        }
    };

    let folder_id = match get_or_create_drive_folder(cfg, &token).await {
        Ok(id) => id,
        Err(e) => {
            return json!({"success": false, "message": format!("Erro no upload para o Google Drive: {}", e)});
        }
    };

    let filename = "study_hub_latest_backup.zip";
    let query = format!(
        "'{}' in parents and name='{}' and trashed=false",
        folder_id, filename
    );

    let list_resp = match cfg
        .http_client
        .get("https://www.googleapis.com/drive/v3/files")
        .bearer_auth(&token)
        .query(&[
            ("q", query.as_str()),
            ("spaces", "drive"),
            ("fields", "files(id, name)"),
        ])
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return json!({"success": false, "message": format!("Erro no upload para o Google Drive: {}", e)});
        }
    };

    let list_data: Value = list_resp.json().await.unwrap_or_else(|_| json!({}));
    let existing_id = list_data
        .get("files")
        .and_then(|f| f.as_array())
        .and_then(|a| a.first())
        .and_then(|f| f.get("id"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let zip_bytes = match fs::read(&zip_path) {
        Ok(b) => b,
        Err(e) => {
            return json!({"success": false, "message": format!("Erro no upload para o Google Drive: {}", e)});
        }
    };

    let msg = if let Some(file_id) = existing_id {
        let upd_url = format!(
            "https://www.googleapis.com/upload/drive/v3/files/{}?uploadType=media&fields=id,name,modifiedTime",
            file_id
        );
        match cfg
            .http_client
            .patch(&upd_url)
            .bearer_auth(&token)
            .header("Content-Type", "application/zip")
            .body(zip_bytes)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => {
                let d: Value = r.json().await.unwrap_or_else(|_| json!({}));
                let name = d.get("name").and_then(|v| v.as_str()).unwrap_or(filename);
                format!("Backup atualizado no Google Drive com sucesso! ({})", name)
            }
            Ok(r) => {
                let txt = r.text().await.unwrap_or_default();
                return json!({"success": false, "message": format!("Erro no upload para o Google Drive: {}", txt)});
            }
            Err(e) => {
                return json!({"success": false, "message": format!("Erro no upload para o Google Drive: {}", e)});
            }
        }
    } else {
        let boundary = "study_hub_drive_boundary_735323031399963166993862150";
        let metadata_json = serde_json::to_string(&json!({
            "name": filename,
            "parents": [folder_id]
        }))
        .unwrap_or_default();

        let mut body = Vec::new();
        body.extend_from_slice(
            format!(
                "--{}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{}\r\n--{}\r\nContent-Type: application/zip\r\n\r\n",
                boundary, metadata_json, boundary
            )
            .as_bytes(),
        );
        body.extend_from_slice(&zip_bytes);
        body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());

        let create_url = "https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart&fields=id,name,modifiedTime";
        match cfg
            .http_client
            .post(create_url)
            .bearer_auth(&token)
            .header(
                "Content-Type",
                format!("multipart/related; boundary={}", boundary),
            )
            .body(body)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => {
                let d: Value = r.json().await.unwrap_or_else(|_| json!({}));
                let name = d.get("name").and_then(|v| v.as_str()).unwrap_or(filename);
                format!("Backup criado no Google Drive com sucesso! ({})", name)
            }
            Ok(r) => {
                let txt = r.text().await.unwrap_or_default();
                return json!({"success": false, "message": format!("Erro no upload para o Google Drive: {}", txt)});
            }
            Err(e) => {
                return json!({"success": false, "message": format!("Erro no upload para o Google Drive: {}", e)});
            }
        }
    };

    let arquivo = zip_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("study_hub_latest_backup.zip")
        .to_string();

    json!({
        "success": true,
        "message": msg,
        "arquivo": arquivo,
        "data": Local::now().format("%d/%m/%Y %H:%M:%S").to_string(),
    })
}

pub async fn restaurar_backup_do_drive(cfg: &AppConfig) -> Value {
    if !cfg.is_drive_sync_enabled() {
        return json!({"success": false, "message": "Sincronização desativada no .env."});
    }

    let token = match get_google_access_token(cfg, false, false).await {
        Ok(t) => t,
        Err(err) => return json!({"success": false, "message": err}),
    };

    let folder_id = match get_or_create_drive_folder(cfg, &token).await {
        Ok(id) => id,
        Err(e) => {
            return json!({"success": false, "message": format!("Erro ao restaurar do Google Drive: {}", e)});
        }
    };

    let filename = "study_hub_latest_backup.zip";
    let query = format!(
        "'{}' in parents and name='{}' and trashed=false",
        folder_id, filename
    );

    let list_resp = match cfg
        .http_client
        .get("https://www.googleapis.com/drive/v3/files")
        .bearer_auth(&token)
        .query(&[
            ("q", query.as_str()),
            ("spaces", "drive"),
            ("fields", "files(id, name, modifiedTime)"),
        ])
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return json!({"success": false, "message": format!("Erro ao restaurar do Google Drive: {}", e)});
        }
    };

    let list_data: Value = list_resp.json().await.unwrap_or_else(|_| json!({}));
    let Some(file_obj) = list_data
        .get("files")
        .and_then(|f| f.as_array())
        .and_then(|a| a.first())
    else {
        return json!({"success": true, "message": "Nenhum backup encontrado no Google Drive ainda."});
    };

    let Some(file_id) = file_obj.get("id").and_then(|v| v.as_str()) else {
        return json!({"success": true, "message": "Nenhum backup encontrado no Google Drive ainda."});
    };

    if cfg.db_path.exists() {
        if let (Ok(meta), Some(drive_mod_str)) = (
            fs::metadata(&cfg.db_path),
            file_obj.get("modifiedTime").and_then(|v| v.as_str()),
        ) {
            if let (Ok(local_sys), Ok(drive_dt)) = (
                meta.modified(),
                DateTime::parse_from_rfc3339(drive_mod_str),
            ) {
                let local_utc: DateTime<Utc> = local_sys.into();
                if local_utc >= drive_dt.with_timezone(&Utc) {
                    return json!({"success": true, "message": "O banco local já é a versão mais recente."});
                }
            }
        }
    }

    let dl_url = format!(
        "https://www.googleapis.com/drive/v3/files/{}?alt=media",
        file_id
    );
    let dl_resp = match cfg.http_client.get(&dl_url).bearer_auth(&token).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            let txt = r.text().await.unwrap_or_default();
            return json!({"success": false, "message": format!("Erro ao restaurar do Google Drive: {}", txt)});
        }
        Err(e) => {
            return json!({"success": false, "message": format!("Erro ao restaurar do Google Drive: {}", e)});
        }
    };

    let bytes = match dl_resp.bytes().await {
        Ok(b) => b.to_vec(),
        Err(e) => {
            return json!({"success": false, "message": format!("Erro ao restaurar do Google Drive: {}", e)});
        }
    };

    let base_dir = cfg.base_dir.clone();
    let extract_res = tokio::task::spawn_blocking(move || -> Result<(), String> {
        let cursor = Cursor::new(bytes);
        let mut archive = ZipArchive::new(cursor).map_err(|e| e.to_string())?;
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).map_err(|e| e.to_string())?;
            let Some(enclosed) = f.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let outpath = base_dir.join(enclosed);
            if f.is_dir() {
                let _ = fs::create_dir_all(&outpath);
            } else {
                if let Some(parent) = outpath.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let mut content = Vec::new();
                f.read_to_end(&mut content).map_err(|e| e.to_string())?;
                fs::write(&outpath, &content).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })
    .await;

    match extract_res {
        Ok(Ok(())) => {
            json!({"success": true, "message": "Dados e imagens sincronizados do Google Drive com sucesso!"})
        }
        Ok(Err(e)) => {
            json!({"success": false, "message": format!("Erro ao restaurar do Google Drive: {}", e)})
        }
        Err(e) => {
            json!({"success": false, "message": format!("Erro ao restaurar do Google Drive: {}", e)})
        }
    }
}
