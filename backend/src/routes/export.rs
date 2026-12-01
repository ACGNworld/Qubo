use std::{collections::HashMap, io::Write};

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderValue, StatusCode},
    response::Response,
};
use chrono::Utc;
use zip::{write::SimpleFileOptions, ZipWriter};

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    state::AppState,
};

fn safe_entry_name(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            _ => c,
        })
        .collect();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned.chars().take(80).collect()
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/export",
    responses((status = 200, description = "ZIP archive of notes, attachments, and todos")),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Export"
)]
pub async fn export_zip(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Response> {
    let folders: Vec<(String, String)> =
        sqlx::query_as("SELECT id, name FROM folders WHERE user_id = ?")
            .bind(&auth_user.user_id)
            .fetch_all(&state.pool)
            .await?;
    let folder_map: HashMap<String, String> = folders.into_iter().collect();

    let notes: Vec<(String, String, String, Option<String>, i64, i64)> = sqlx::query_as(
        "SELECT id, title, content_md, folder_id, is_archived, updated_at
         FROM notes WHERE user_id = ? AND deleted_at IS NULL ORDER BY updated_at DESC",
    )
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    let todos: Vec<(String, String, String, String, i64, Option<i64>, Option<String>, Option<String>, i64)> =
        sqlx::query_as(
            "SELECT id, title, description, status, priority, due_at, repeat_rule, group_id, updated_at
             FROM todos WHERE user_id = ? AND deleted_at IS NULL ORDER BY created_at DESC",
        )
        .bind(&auth_user.user_id)
        .fetch_all(&state.pool)
        .await?;

    let todo_ids: Vec<String> = todos.iter().map(|t| t.0.clone()).collect();
    let steps_map = crate::routes::todos::load_steps_map(&state.pool, &todo_ids).await?;

    let attachments: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT id, filename, storage_path FROM attachments WHERE user_id = ?",
    )
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buffer);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        let mut used_paths = std::collections::HashSet::new();
        for (id, title, content_md, folder_id, is_archived, _) in &notes {
            let folder_seg = folder_id
                .as_ref()
                .and_then(|fid| folder_map.get(fid))
                .map(|name| safe_entry_name(name, "folder"))
                .unwrap_or_else(|| {
                    if *is_archived != 0 {
                        "_archived".to_string()
                    } else {
                        "unfiled".to_string()
                    }
                });

            let base_name = safe_entry_name(title, &id[..8]);
            let mut candidate = format!("notes/{folder_seg}/{base_name}.md");
            if !used_paths.insert(candidate.clone()) {
                candidate = format!("notes/{folder_seg}/{base_name}_{}.md", &id[..6]);
                used_paths.insert(candidate.clone());
            }

            zip.start_file(candidate, opts)
                .map_err(|e| AppError::internal(format!("Zip write error: {e}")))?;
            let body = if title.trim().is_empty() {
                content_md.clone()
            } else {
                format!("# {title}\n\n{content_md}")
            };
            zip.write_all(body.as_bytes())
                .map_err(|e| AppError::internal(format!("Zip write error: {e}")))?;
        }

        // Todos JSON + Markdown summary
        let todos_json_items: Vec<serde_json::Value> = todos
            .iter()
            .map(
                |(id, title, description, status, priority, due_at, repeat_rule, group_id, updated_at)| {
                    let steps = steps_map.get(id).cloned().unwrap_or_default();
                    serde_json::json!({
                        "id": id,
                        "title": title,
                        "description": description,
                        "status": status,
                        "priority": priority,
                        "due_at": due_at,
                        "repeat_rule": repeat_rule,
                        "group_id": group_id,
                        "steps": steps,
                        "updated_at": updated_at,
                    })
                },
            )
            .collect();
        let todos_json = serde_json::to_string_pretty(&todos_json_items)
            .map_err(|e| AppError::internal(e.to_string()))?;
        zip.start_file("todos/todos.json", opts)
            .map_err(|e| AppError::internal(format!("Zip write error: {e}")))?;
        zip.write_all(todos_json.as_bytes())
            .map_err(|e| AppError::internal(format!("Zip write error: {e}")))?;

        let mut todos_md = String::from("# 待办导出\n\n");
        for (id, title, description, status, priority, _, _, _, _) in &todos {
            let mark = if status == "done" { "x" } else { " " };
            todos_md.push_str(&format!("- [{mark}] {title} (P{priority})\n"));
            if !description.trim().is_empty() {
                todos_md.push_str(&format!("  > {}\n", description.replace('\n', " ")));
            }
            if let Some(steps) = steps_map.get(id) {
                for step in steps {
                    let s_mark = if step.is_done { "x" } else { " " };
                    todos_md.push_str(&format!("  - [{s_mark}] {}\n", step.title));
                }
            }
        }
        zip.start_file("todos/todos.md", opts)
            .map_err(|e| AppError::internal(format!("Zip write error: {e}")))?;
        zip.write_all(todos_md.as_bytes())
            .map_err(|e| AppError::internal(format!("Zip write error: {e}")))?;

        for (att_id, filename, storage_path) in attachments {
            let full_path = state.config.uploads_dir().join(&storage_path);
            if let Ok(bytes) = tokio::fs::read(&full_path).await {
                let safe_name = safe_entry_name(&filename, "file");
                let entry_path = format!("attachments/{att_id}_{safe_name}");
                zip.start_file(entry_path, opts)
                    .map_err(|e| AppError::internal(format!("Zip write error: {e}")))?;
                zip.write_all(&bytes)
                    .map_err(|e| AppError::internal(format!("Zip write error: {e}")))?;
            }
        }

        zip.finish()
            .map_err(|e| AppError::internal(format!("Zip finish error: {e}")))?;
    }

    let bytes = buffer.into_inner();
    let filename = format!("mytodo-export-{}.zip", Utc::now().format("%Y%m%d"));
    let mut resp = Response::new(Body::from(bytes));
    *resp.status_mut() = StatusCode::OK;
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    if let Ok(val) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, val);
    }

    Ok(resp)
}
