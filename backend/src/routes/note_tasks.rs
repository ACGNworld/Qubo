use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use utoipa::IntoParams;

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    markdown::toggle_task_in_markdown,
    models::{NoteTaskDto, UpdateNoteTaskRequest},
    routes::notes::sync_note_derived_data,
    state::AppState,
};

#[derive(Debug, Deserialize, IntoParams)]
pub struct NoteTasksQuery {
    pub is_done: Option<bool>,
}

#[utoipa::path(
    get,
    path = "/api/v1/note-tasks",
    params(NoteTasksQuery),
    responses((status = 200, body = Vec<NoteTaskDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Notes"
)]
pub async fn list_note_tasks(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Query(query): Query<NoteTasksQuery>,
) -> AppResult<Json<Vec<NoteTaskDto>>> {
    let rows: Vec<(String, String, String, i64, String, String, i64, i64)> =
        if let Some(done) = query.is_done {
            sqlx::query_as(
                "SELECT nt.id, nt.note_id, n.title, nt.line_number, nt.task_hash, nt.content, nt.is_done, nt.updated_at
                 FROM note_tasks nt
                 JOIN notes n ON n.id = nt.note_id
                 WHERE nt.user_id = ? AND n.deleted_at IS NULL AND nt.is_done = ?
                 ORDER BY nt.is_done ASC, n.updated_at DESC, nt.line_number ASC",
            )
            .bind(&auth_user.user_id)
            .bind(if done { 1 } else { 0 })
            .fetch_all(&state.pool)
            .await?
        } else {
            sqlx::query_as(
                "SELECT nt.id, nt.note_id, n.title, nt.line_number, nt.task_hash, nt.content, nt.is_done, nt.updated_at
                 FROM note_tasks nt
                 JOIN notes n ON n.id = nt.note_id
                 WHERE nt.user_id = ? AND n.deleted_at IS NULL
                 ORDER BY nt.is_done ASC, n.updated_at DESC, nt.line_number ASC",
            )
            .bind(&auth_user.user_id)
            .fetch_all(&state.pool)
            .await?
        };

    let list = rows
        .into_iter()
        .map(
            |(id, note_id, note_title, line_number, task_hash, content, is_done, updated_at)| {
                NoteTaskDto {
                    id,
                    note_id,
                    note_title,
                    line_number,
                    task_hash,
                    content,
                    is_done: is_done != 0,
                    updated_at,
                }
            },
        )
        .collect();

    Ok(Json(list))
}

#[utoipa::path(
    patch,
    path = "/api/v1/note-tasks/{id}",
    params(("id" = String, Path, description = "NoteTask ID")),
    request_body = UpdateNoteTaskRequest,
    responses((status = 200, body = NoteTaskDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Notes"
)]
pub async fn update_note_task(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateNoteTaskRequest>,
) -> AppResult<Json<NoteTaskDto>> {
    let row: Option<(String, i64, String, String, String, String, i64)> = sqlx::query_as(
        "SELECT nt.note_id, nt.line_number, nt.task_hash, nt.content, n.title, n.content_md, n.version
         FROM note_tasks nt
         JOIN notes n ON n.id = nt.note_id
         WHERE nt.id = ? AND nt.user_id = ? AND n.deleted_at IS NULL",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?;

    let (note_id, line_number, task_hash, content, note_title, content_md, version) =
        row.ok_or_else(|| AppError::not_found("Note task not found"))?;

    let new_md = toggle_task_in_markdown(&content_md, line_number as usize, &task_hash, req.is_done)
        .ok_or_else(|| AppError::conflict("Task line no longer matches source note"))?;

    let now = Utc::now().timestamp_millis();
    let mut tx = state.pool.begin().await?;
    let res = sqlx::query(
        "UPDATE notes SET content_md = ?, version = version + 1, updated_at = ?
         WHERE id = ? AND user_id = ? AND deleted_at IS NULL AND version = ?",
    )
    .bind(&new_md)
    .bind(now)
    .bind(&note_id)
    .bind(&auth_user.user_id)
    .bind(version)
    .execute(&mut *tx)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::conflict("Source note was modified concurrently"));
    }

    sync_note_derived_data(&mut tx, &auth_user.user_id, &note_id, &note_title, &new_md, false)
        .await?;
    tx.commit().await?;

    // Find the refreshed note_task row so the returned ID stays accurate
    let updated: Option<(String, i64)> = sqlx::query_as(
        "SELECT id, updated_at FROM note_tasks WHERE note_id = ? AND task_hash = ? ORDER BY ABS(line_number - ?) ASC LIMIT 1",
    )
    .bind(&note_id)
    .bind(&task_hash)
    .bind(line_number)
    .fetch_optional(&state.pool)
    .await?;

    let (new_id, updated_at) = updated.unwrap_or((id, now));
    Ok(Json(NoteTaskDto {
        id: new_id,
        note_id,
        note_title,
        line_number,
        task_hash,
        content,
        is_done: req.is_done,
        updated_at,
    }))
}
