use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use chrono::Utc;
use uuid::Uuid;

use crate::{
    auth::{generate_token, AuthUser},
    error::{AppError, AppResult},
    markdown::{extract_attachment_ids, extract_drive_file_ids},
    models::{CreateShareRequest, NoteShareDto, OkResponse, PublicShareNoteDto},
    routes::{
        attachments::serve_attachment_response,
        drive::{stream_drive_file_response, DriveContentQuery},
    },
    state::AppState,
};

#[derive(sqlx::FromRow)]
struct ShareRow {
    id: String,
    note_id: String,
    share_token: String,
    expires_at: Option<i64>,
    created_at: i64,
}

impl From<ShareRow> for NoteShareDto {
    fn from(r: ShareRow) -> Self {
        Self {
            id: r.id,
            note_id: r.note_id,
            share_token: r.share_token,
            expires_at: r.expires_at,
            created_at: r.created_at,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/notes/{id}/share",
    params(("id" = String, Path, description = "Note ID")),
    responses((status = 200, body = Option<NoteShareDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Shares"
)]
pub async fn get_note_share(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(note_id): Path<String>,
) -> AppResult<Json<Option<NoteShareDto>>> {
    let exists: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM notes WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(&note_id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?;
    if exists.is_none() {
        return Err(AppError::not_found("Note not found"));
    }

    let row: Option<ShareRow> = sqlx::query_as(
        "SELECT id, note_id, share_token, expires_at, created_at
         FROM note_shares WHERE note_id = ? AND user_id = ?",
    )
    .bind(&note_id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?;

    Ok(Json(row.map(Into::into)))
}

#[utoipa::path(
    post,
    path = "/api/v1/notes/{id}/share",
    params(("id" = String, Path, description = "Note ID")),
    request_body = CreateShareRequest,
    responses((status = 200, body = NoteShareDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Shares"
)]
pub async fn create_or_update_note_share(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(note_id): Path<String>,
    Json(req): Json<CreateShareRequest>,
) -> AppResult<(StatusCode, Json<NoteShareDto>)> {
    let exists: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM notes WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(&note_id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?;
    if exists.is_none() {
        return Err(AppError::not_found("Note not found"));
    }

    let existing: Option<ShareRow> = sqlx::query_as(
        "SELECT id, note_id, share_token, expires_at, created_at
         FROM note_shares WHERE note_id = ? AND user_id = ?",
    )
    .bind(&note_id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?;

    let now = Utc::now().timestamp_millis();
    if let Some(prev) = existing {
        let new_token = if req.regenerate.unwrap_or(false) {
            generate_token()
        } else {
            prev.share_token
        };
        sqlx::query("UPDATE note_shares SET share_token = ?, expires_at = ? WHERE id = ?")
            .bind(&new_token)
            .bind(req.expires_at)
            .bind(&prev.id)
            .execute(&state.pool)
            .await?;

        return Ok((
            StatusCode::OK,
            Json(NoteShareDto {
                id: prev.id,
                note_id,
                share_token: new_token,
                expires_at: req.expires_at,
                created_at: prev.created_at,
            }),
        ));
    }

    let id = Uuid::new_v4().to_string();
    let share_token = generate_token();
    sqlx::query(
        "INSERT INTO note_shares (id, user_id, note_id, share_token, expires_at, created_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .bind(&note_id)
    .bind(&share_token)
    .bind(req.expires_at)
    .bind(now)
    .execute(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(NoteShareDto {
            id,
            note_id,
            share_token,
            expires_at: req.expires_at,
            created_at: now,
        }),
    ))
}

#[utoipa::path(
    delete,
    path = "/api/v1/notes/{id}/share",
    params(("id" = String, Path, description = "Note ID")),
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Shares"
)]
pub async fn revoke_note_share(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(note_id): Path<String>,
) -> AppResult<Json<OkResponse>> {
    sqlx::query("DELETE FROM note_shares WHERE note_id = ? AND user_id = ?")
        .bind(&note_id)
        .bind(&auth_user.user_id)
        .execute(&state.pool)
        .await?;

    Ok(Json(OkResponse { ok: true }))
}

async fn resolve_valid_share(
    state: &AppState,
    token: &str,
) -> AppResult<(String, String, String, String, i64, Option<i64>)> {
    let now = Utc::now().timestamp_millis();
    let row: Option<(String, String, String, String, i64, Option<i64>)> = sqlx::query_as(
        "SELECT s.user_id, n.id, n.title, n.content_md, n.updated_at, s.expires_at
         FROM note_shares s
         JOIN notes n ON n.id = s.note_id
         WHERE s.share_token = ? AND n.deleted_at IS NULL
           AND (s.expires_at IS NULL OR s.expires_at > ?)",
    )
    .bind(token)
    .bind(now)
    .fetch_optional(&state.pool)
    .await?;

    row.ok_or_else(|| AppError::not_found("Share link is invalid or expired"))
}

#[utoipa::path(
    get,
    path = "/api/v1/public/shares/{token}",
    params(("token" = String, Path, description = "Share token")),
    responses((status = 200, body = PublicShareNoteDto)),
    tag = "Shares"
)]
pub async fn get_public_share(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> AppResult<Json<PublicShareNoteDto>> {
    let (_user_id, _note_id, title, content_md, updated_at, expires_at) =
        resolve_valid_share(&state, &token).await?;

    let rewritten_md = content_md
        .replace(
            "/api/v1/attachments/",
            &format!("/api/v1/public/shares/{token}/attachments/"),
        )
        .replace(
            "/api/v1/drive/files/",
            &format!("/api/v1/public/shares/{token}/drive-files/"),
        );

    Ok(Json(PublicShareNoteDto {
        title: if title.is_empty() {
            "无标题笔记".to_string()
        } else {
            title
        },
        content_md: rewritten_md,
        updated_at,
        expires_at,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/public/shares/{token}/attachments/{att_id}",
    params(
        ("token" = String, Path, description = "Share token"),
        ("att_id" = String, Path, description = "Attachment ID")
    ),
    responses((status = 200, description = "Shared note attachment stream")),
    tag = "Shares"
)]
pub async fn get_public_share_attachment(
    State(state): State<AppState>,
    Path((token, att_id)): Path<(String, String)>,
) -> AppResult<Response> {
    let (user_id, _note_id, _title, content_md, _updated_at, _expires_at) =
        resolve_valid_share(&state, &token).await?;

    let referenced_ids = extract_attachment_ids(&content_md);
    if !referenced_ids.contains(&att_id) {
        return Err(AppError::not_found("Attachment not referenced by shared note"));
    }

    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT filename, storage_path, mime_type FROM attachments WHERE id = ? AND user_id = ?",
    )
    .bind(&att_id)
    .bind(&user_id)
    .fetch_optional(&state.pool)
    .await?;

    let (filename, storage_path, mime_type) =
        row.ok_or_else(|| AppError::not_found("Attachment not found"))?;

    serve_attachment_response(&state, &filename, &storage_path, &mime_type).await
}

#[utoipa::path(
    get,
    path = "/api/v1/public/shares/{token}/drive-files/{file_id}/content",
    params(
        ("token" = String, Path, description = "Share token"),
        ("file_id" = String, Path, description = "Drive file ID"),
        DriveContentQuery
    ),
    responses((status = 200, description = "Shared note referenced drive file stream")),
    tag = "Shares"
)]
pub async fn get_public_share_drive_file(
    State(state): State<AppState>,
    Path((token, file_id)): Path<(String, String)>,
    Query(query): Query<DriveContentQuery>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let (user_id, _note_id, _title, content_md, _updated_at, _expires_at) =
        resolve_valid_share(&state, &token).await?;

    let referenced_ids = extract_drive_file_ids(&content_md);
    if !referenced_ids.contains(&file_id) {
        return Err(AppError::not_found(
            "Drive file not referenced by shared note",
        ));
    }

    let row: Option<(String, String, Option<String>, String, String)> = sqlx::query_as(
        "SELECT item_type, name, storage_path, mime_type, sha256
         FROM drive_items WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(&file_id)
    .bind(&user_id)
    .fetch_optional(&state.pool)
    .await?;

    let (item_type, name, storage_path, mime_type, sha256) =
        row.ok_or_else(|| AppError::not_found("Drive file not found"))?;
    if item_type != "file" {
        return Err(AppError::bad_request("Cannot stream a folder"));
    }
    let storage_path =
        storage_path.ok_or_else(|| AppError::not_found("Drive file storage missing"))?;

    stream_drive_file_response(
        &state,
        &name,
        &storage_path,
        &mime_type,
        &sha256,
        &headers,
        query.disposition.as_deref(),
        query.preview.as_deref(),
    )
    .await
}
