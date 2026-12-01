use std::{collections::HashSet, path::Path as StdPath};

use axum::{
    body::Body,
    extract::{Multipart, Path, State},
    http::{header, HeaderValue, StatusCode},
    response::Response,
    Json,
};
use chrono::Utc;
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    markdown::extract_attachment_ids,
    models::{AttachmentDto, OkResponse, OrphanCleanupResponse},
    state::AppState,
};

fn is_inline_safe_image(mime: &str) -> bool {
    matches!(
        mime,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/avif"
    )
}

fn sanitize_filename(name: &str) -> String {
    let base = StdPath::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let cleaned: String = base
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | '\0' | '\r' | '\n' | '"'))
        .collect();
    if cleaned.is_empty() {
        "file".to_string()
    } else {
        cleaned.chars().take(180).collect()
    }
}

pub(crate) async fn serve_attachment_response(
    state: &AppState,
    filename: &str,
    storage_path: &str,
    mime_type: &str,
) -> AppResult<Response> {
    let full_path = state.config.uploads_dir().join(storage_path);
    let data = tokio::fs::read(&full_path)
        .await
        .map_err(|_| AppError::not_found("Attachment file missing on disk"))?;

    let disposition = if is_inline_safe_image(mime_type) {
        format!("inline; filename=\"{}\"", sanitize_filename(filename))
    } else {
        format!("attachment; filename=\"{}\"", sanitize_filename(filename))
    };

    let mut resp = Response::new(Body::from(data));
    *resp.status_mut() = StatusCode::OK;
    let headers = resp.headers_mut();
    if let Ok(val) = HeaderValue::from_str(mime_type) {
        headers.insert(header::CONTENT_TYPE, val);
    }
    if let Ok(val) = HeaderValue::from_str(&disposition) {
        headers.insert(header::CONTENT_DISPOSITION, val);
    }
    headers.insert(
        header::HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );

    Ok(resp)
}

#[utoipa::path(
    post,
    path = "/api/v1/attachments",
    responses((status = 201, body = AttachmentDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Attachments"
)]
pub async fn upload_attachment(
    State(state): State<AppState>,
    auth_user: AuthUser,
    mut multipart: Multipart,
) -> AppResult<(StatusCode, Json<AttachmentDto>)> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::bad_request(format!("Invalid multipart payload: {e}")))?
    {
        if field.name() != Some("file") {
            continue;
        }

        let original_name = sanitize_filename(field.file_name().unwrap_or("upload.bin"));
        let guessed_mime = mime_guess::from_path(&original_name)
            .first_or_octet_stream()
            .essence_str()
            .to_string();
        let content_type = field
            .content_type()
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty() && s != "application/octet-stream")
            .unwrap_or(guessed_mime);

        let bytes = field
            .bytes()
            .await
            .map_err(|e| AppError::bad_request(format!("Failed to read uploaded file: {e}")))?;

        if bytes.is_empty() {
            return Err(AppError::bad_request("Uploaded file is empty"));
        }
        if bytes.len() > state.config.max_upload_bytes {
            return Err(AppError::PayloadTooLarge(format!(
                "File exceeds maximum allowed size ({} MB)",
                state.config.max_upload_bytes / (1024 * 1024)
            )));
        }

        let id = Uuid::new_v4().to_string();
        let ext = StdPath::new(&original_name)
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| !e.is_empty() && e.len() <= 12 && e.chars().all(|c| c.is_ascii_alphanumeric()))
            .map(|e| format!(".{e}"))
            .unwrap_or_default();

        let relative_path = format!("{}/{}{}", auth_user.user_id, id, ext);
        let full_path = state.config.uploads_dir().join(&relative_path);
        if let Some(parent) = full_path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| AppError::internal(format!("Failed to create upload dir: {e}")))?;
        }

        tokio::fs::write(&full_path, &bytes)
            .await
            .map_err(|e| AppError::internal(format!("Failed to save upload: {e}")))?;

        let now = Utc::now().timestamp_millis();
        let size = bytes.len() as i64;

        sqlx::query(
            "INSERT INTO attachments (id, user_id, filename, storage_path, mime_type, size, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(&auth_user.user_id)
        .bind(&original_name)
        .bind(&relative_path)
        .bind(&content_type)
        .bind(size)
        .bind(now)
        .execute(&state.pool)
        .await?;

        return Ok((
            StatusCode::CREATED,
            Json(AttachmentDto {
                url: format!("/api/v1/attachments/{id}"),
                id,
                filename: original_name,
                mime_type: content_type,
                size,
                created_at: now,
            }),
        ));
    }

    Err(AppError::bad_request("Missing 'file' field in multipart upload"))
}

#[utoipa::path(
    get,
    path = "/api/v1/attachments/{id}",
    params(("id" = String, Path, description = "Attachment ID")),
    responses((status = 200, description = "Attachment file stream")),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Attachments"
)]
pub async fn get_attachment(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Response> {
    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT filename, storage_path, mime_type FROM attachments WHERE id = ? AND user_id = ?",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?;

    let (filename, storage_path, mime_type) =
        row.ok_or_else(|| AppError::not_found("Attachment not found"))?;

    serve_attachment_response(&state, &filename, &storage_path, &mime_type).await
}

#[utoipa::path(
    delete,
    path = "/api/v1/attachments/{id}",
    params(("id" = String, Path, description = "Attachment ID")),
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Attachments"
)]
pub async fn delete_attachment(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<OkResponse>> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT storage_path FROM attachments WHERE id = ? AND user_id = ?")
            .bind(&id)
            .bind(&auth_user.user_id)
            .fetch_optional(&state.pool)
            .await?;

    let (storage_path,) = row.ok_or_else(|| AppError::not_found("Attachment not found"))?;

    sqlx::query("DELETE FROM attachments WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&auth_user.user_id)
        .execute(&state.pool)
        .await?;

    let full_path = state.config.uploads_dir().join(&storage_path);
    let _ = tokio::fs::remove_file(full_path).await;

    Ok(Json(OkResponse { ok: true }))
}

async fn find_orphan_rows(
    state: &AppState,
    user_id: &str,
    min_age_ms: i64,
) -> AppResult<Vec<(String, String, String, String, i64, i64)>> {
    let notes_md: Vec<(String,)> =
        sqlx::query_as("SELECT content_md FROM notes WHERE user_id = ?")
            .bind(user_id)
            .fetch_all(&state.pool)
            .await?;

    let mut referenced = HashSet::new();
    for (md,) in notes_md {
        referenced.extend(extract_attachment_ids(&md));
    }

    let cutoff = Utc::now().timestamp_millis() - min_age_ms;
    let all_atts: Vec<(String, String, String, String, i64, i64)> = sqlx::query_as(
        "SELECT id, filename, storage_path, mime_type, size, created_at
         FROM attachments WHERE user_id = ? AND created_at <= ? ORDER BY created_at DESC",
    )
    .bind(user_id)
    .bind(cutoff)
    .fetch_all(&state.pool)
    .await?;

    Ok(all_atts
        .into_iter()
        .filter(|(id, ..)| !referenced.contains(id))
        .collect())
}

#[utoipa::path(
    get,
    path = "/api/v1/attachments/orphans",
    responses((status = 200, body = Vec<AttachmentDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Attachments"
)]
pub async fn list_orphan_attachments(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<Vec<AttachmentDto>>> {
    let rows = find_orphan_rows(&state, &auth_user.user_id, 5 * 60 * 1000).await?;
    let list = rows
        .into_iter()
        .map(|(id, filename, _, mime_type, size, created_at)| AttachmentDto {
            url: format!("/api/v1/attachments/{id}"),
            id,
            filename,
            mime_type,
            size,
            created_at,
        })
        .collect();
    Ok(Json(list))
}

#[utoipa::path(
    post,
    path = "/api/v1/attachments/orphans/cleanup",
    responses((status = 200, body = OrphanCleanupResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Attachments"
)]
pub async fn cleanup_orphan_attachments(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<OrphanCleanupResponse>> {
    let rows = find_orphan_rows(&state, &auth_user.user_id, 5 * 60 * 1000).await?;
    let mut deleted_count = 0usize;
    let mut freed_bytes = 0i64;

    for (id, _, storage_path, _, size, _) in rows {
        let res = sqlx::query("DELETE FROM attachments WHERE id = ? AND user_id = ?")
            .bind(&id)
            .bind(&auth_user.user_id)
            .execute(&state.pool)
            .await?;
        if res.rows_affected() > 0 {
            let full_path = state.config.uploads_dir().join(&storage_path);
            let _ = tokio::fs::remove_file(full_path).await;
            deleted_count += 1;
            freed_bytes += size;
        }
    }

    Ok(Json(OrphanCleanupResponse {
        deleted_count,
        freed_bytes,
    }))
}
