use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use sqlx::{QueryBuilder, Sqlite, Transaction};
use utoipa::IntoParams;
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    markdown::{extract_drive_file_ids, extract_wiki_links, parse_tasks},
    models::{
        CreateNoteRequest, LinkedDriveItemSummary, LinkedNoteSummary, LinkedTodoSummary, NoteDto,
        NoteLinksResponse, OkResponse, TagDto, UpdateNoteRequest,
    },
    routes::{load_tags_map, sync_entity_tags},
    search::{delete_fts_tx, upsert_fts_tx},
    state::AppState,
};

#[derive(Debug, Deserialize, IntoParams)]
pub struct NotesQuery {
    pub folder_id: Option<String>,
    pub tag_id: Option<String>,
    pub archived: Option<bool>,
    pub q: Option<String>,
    pub sort: Option<String>,
}

#[derive(sqlx::FromRow)]
struct NoteRow {
    id: String,
    title: String,
    content_md: String,
    folder_id: Option<String>,
    is_pinned: i64,
    is_archived: i64,
    version: i64,
    deleted_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
}

impl NoteRow {
    fn into_dto(self, tags: Vec<TagDto>) -> NoteDto {
        NoteDto {
            id: self.id,
            title: self.title,
            content_md: self.content_md,
            folder_id: self.folder_id,
            is_pinned: self.is_pinned != 0,
            is_archived: self.is_archived != 0,
            version: self.version,
            deleted_at: self.deleted_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
            tags,
        }
    }
}

pub(crate) async fn sync_note_derived_data(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    note_id: &str,
    title: &str,
    content_md: &str,
    is_deleted: bool,
) -> AppResult<()> {
    sqlx::query("DELETE FROM note_tasks WHERE note_id = ?")
        .bind(note_id)
        .execute(&mut **tx)
        .await?;

    sqlx::query("DELETE FROM note_links WHERE source_note_id = ?")
        .bind(note_id)
        .execute(&mut **tx)
        .await?;

    sqlx::query("DELETE FROM note_todo_links WHERE note_id = ? AND link_type = 'note_mention'")
        .bind(note_id)
        .execute(&mut **tx)
        .await?;

    sqlx::query("DELETE FROM note_drive_links WHERE note_id = ?")
        .bind(note_id)
        .execute(&mut **tx)
        .await?;

    if is_deleted {
        sqlx::query("DELETE FROM note_shares WHERE note_id = ?")
            .bind(note_id)
            .execute(&mut **tx)
            .await?;
        delete_fts_tx(tx, "note", note_id).await?;
        return Ok(());
    }

    let now = Utc::now().timestamp_millis();

    // 1. Sync Markdown `- [ ]` tasks
    for task in parse_tasks(content_md) {
        sqlx::query(
            "INSERT INTO note_tasks (id, user_id, note_id, line_number, task_hash, content, is_done, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(user_id)
        .bind(note_id)
        .bind(task.line_number as i64)
        .bind(&task.task_hash)
        .bind(&task.content)
        .bind(if task.is_done { 1 } else { 0 })
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }

    // 2. Sync `[[note]]` and `[[todo:title]]` bidirectional links
    let (note_titles, todo_titles) = extract_wiki_links(content_md);

    for target_title in note_titles {
        let target: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM notes WHERE user_id = ? AND deleted_at IS NULL AND id != ? AND title = ? COLLATE NOCASE LIMIT 1",
        )
        .bind(user_id)
        .bind(note_id)
        .bind(&target_title)
        .fetch_optional(&mut **tx)
        .await?;

        if let Some((target_id,)) = target {
            sqlx::query(
                "INSERT OR IGNORE INTO note_links (user_id, source_note_id, target_note_id, created_at)
                 VALUES (?, ?, ?, ?)",
            )
            .bind(user_id)
            .bind(note_id)
            .bind(target_id)
            .bind(now)
            .execute(&mut **tx)
            .await?;
        }
    }

    for target_todo in todo_titles {
        let target: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM todos WHERE user_id = ? AND deleted_at IS NULL AND title = ? COLLATE NOCASE LIMIT 1",
        )
        .bind(user_id)
        .bind(&target_todo)
        .fetch_optional(&mut **tx)
        .await?;

        if let Some((todo_id,)) = target {
            sqlx::query(
                "INSERT OR IGNORE INTO note_todo_links (id, user_id, note_id, todo_id, link_type, created_at)
                 VALUES (?, ?, ?, ?, 'note_mention', ?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(user_id)
            .bind(note_id)
            .bind(todo_id)
            .bind(now)
            .execute(&mut **tx)
            .await?;
        }
    }

    // 2.5 Sync `/api/v1/drive/files/{id}` links
    for drive_id in extract_drive_file_ids(content_md) {
        let target: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM drive_items WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
        )
        .bind(&drive_id)
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some((valid_id,)) = target {
            sqlx::query(
                "INSERT OR IGNORE INTO note_drive_links (user_id, note_id, drive_item_id, created_at)
                 VALUES (?, ?, ?, ?)",
            )
            .bind(user_id)
            .bind(note_id)
            .bind(valid_id)
            .bind(now)
            .execute(&mut **tx)
            .await?;
        }
    }

    // 3. Sync FTS5 search index
    upsert_fts_tx(tx, "note", note_id, user_id, title, content_md).await?;

    Ok(())
}

async fn fetch_note_dto(pool: &sqlx::SqlitePool, user_id: &str, note_id: &str) -> AppResult<NoteDto> {
    let row: NoteRow = sqlx::query_as(
        "SELECT id, title, content_md, folder_id, is_pinned, is_archived, version, deleted_at, created_at, updated_at
         FROM notes WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(note_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::not_found("Note not found"))?;

    let mut tags_map = load_tags_map(pool, "note_tags", "note_id", &[row.id.clone()]).await?;
    let tags = tags_map.remove(&row.id).unwrap_or_default();
    Ok(row.into_dto(tags))
}

#[utoipa::path(
    get,
    path = "/api/v1/notes",
    params(NotesQuery),
    responses((status = 200, body = Vec<NoteDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Notes"
)]
pub async fn list_notes(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Query(query): Query<NotesQuery>,
) -> AppResult<Json<Vec<NoteDto>>> {
    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT n.id, n.title, n.content_md, n.folder_id, n.is_pinned, n.is_archived, n.version, n.deleted_at, n.created_at, n.updated_at
         FROM notes n WHERE n.user_id = ",
    );
    qb.push_bind(&auth_user.user_id);
    qb.push(" AND n.deleted_at IS NULL");

    let archived_flag = if query.archived.unwrap_or(false) { 1 } else { 0 };
    qb.push(" AND n.is_archived = ");
    qb.push_bind(archived_flag);

    if let Some(ref fid) = query.folder_id {
        if fid == "__none__" {
            qb.push(" AND n.folder_id IS NULL");
        } else if !fid.trim().is_empty() {
            qb.push(" AND n.folder_id = ");
            qb.push_bind(fid.trim());
        }
    }

    if let Some(ref tid) = query.tag_id {
        if !tid.trim().is_empty() {
            qb.push(" AND EXISTS (SELECT 1 FROM note_tags nt WHERE nt.note_id = n.id AND nt.tag_id = ");
            qb.push_bind(tid.trim());
            qb.push(")");
        }
    }

    if let Some(ref q) = query.q {
        let trimmed = q.trim();
        if !trimmed.is_empty() {
            let pattern = format!("%{trimmed}%");
            qb.push(" AND (n.title LIKE ");
            qb.push_bind(pattern.clone());
            qb.push(" OR n.content_md LIKE ");
            qb.push_bind(pattern);
            qb.push(")");
        }
    }

    match query.sort.as_deref() {
        Some("created") => qb.push(" ORDER BY n.is_pinned DESC, n.created_at DESC"),
        _ => qb.push(" ORDER BY n.is_pinned DESC, n.updated_at DESC"),
    };

    let rows: Vec<NoteRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    let ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let mut tags_map = load_tags_map(&state.pool, "note_tags", "note_id", &ids).await?;

    let result = rows
        .into_iter()
        .map(|row| {
            let tags = tags_map.remove(&row.id).unwrap_or_default();
            row.into_dto(tags)
        })
        .collect();

    Ok(Json(result))
}

#[utoipa::path(
    post,
    path = "/api/v1/notes",
    request_body = CreateNoteRequest,
    responses((status = 201, body = NoteDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Notes"
)]
pub async fn create_note(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<CreateNoteRequest>,
) -> AppResult<(StatusCode, Json<NoteDto>)> {
    if let Some(ref fid) = req.folder_id {
        let exists: Option<(String,)> =
            sqlx::query_as("SELECT id FROM folders WHERE id = ? AND user_id = ?")
                .bind(fid)
                .bind(&auth_user.user_id)
                .fetch_optional(&state.pool)
                .await?;
        if exists.is_none() {
            return Err(AppError::bad_request("Folder not found"));
        }
    }

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().timestamp_millis();
    let title = req.title.unwrap_or_default();
    let content_md = req.content_md.unwrap_or_default();
    let is_pinned = if req.is_pinned.unwrap_or(false) { 1 } else { 0 };

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO notes (id, user_id, title, content_md, folder_id, is_pinned, is_archived, version, deleted_at, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, 0, 1, NULL, ?, ?)",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .bind(&title)
    .bind(&content_md)
    .bind(&req.folder_id)
    .bind(is_pinned)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    if let Some(ref tag_ids) = req.tag_ids {
        sync_entity_tags(
            &mut tx,
            "note_tags",
            "note_id",
            &id,
            &auth_user.user_id,
            tag_ids,
        )
        .await?;
    }

    sync_note_derived_data(&mut tx, &auth_user.user_id, &id, &title, &content_md, false).await?;
    tx.commit().await?;

    let dto = fetch_note_dto(&state.pool, &auth_user.user_id, &id).await?;
    Ok((StatusCode::CREATED, Json(dto)))
}

#[utoipa::path(
    get,
    path = "/api/v1/notes/{id}",
    params(("id" = String, Path, description = "Note ID")),
    responses((status = 200, body = NoteDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Notes"
)]
pub async fn get_note(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<NoteDto>> {
    let dto = fetch_note_dto(&state.pool, &auth_user.user_id, &id).await?;
    Ok(Json(dto))
}

#[utoipa::path(
    patch,
    path = "/api/v1/notes/{id}",
    params(("id" = String, Path, description = "Note ID")),
    request_body = UpdateNoteRequest,
    responses((status = 200, body = NoteDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Notes"
)]
pub async fn update_note(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateNoteRequest>,
) -> AppResult<Json<NoteDto>> {
    let existing: NoteRow = sqlx::query_as(
        "SELECT id, title, content_md, folder_id, is_pinned, is_archived, version, deleted_at, created_at, updated_at
         FROM notes WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Note not found"))?;

    if let Some(expected_ver) = req.expected_version {
        if expected_ver != existing.version {
            return Err(AppError::conflict(format!(
                "Note version conflict: expected {}, current {}",
                expected_ver, existing.version
            )));
        }
    }

    let new_folder_id = match req.folder_id {
        Some(Some(fid)) => {
            let exists: Option<(String,)> =
                sqlx::query_as("SELECT id FROM folders WHERE id = ? AND user_id = ?")
                    .bind(&fid)
                    .bind(&auth_user.user_id)
                    .fetch_optional(&state.pool)
                    .await?;
            if exists.is_none() {
                return Err(AppError::bad_request("Folder not found"));
            }
            Some(fid)
        }
        Some(None) => None,
        None => existing.folder_id,
    };

    let new_title = req.title.unwrap_or(existing.title);
    let new_content = req.content_md.unwrap_or(existing.content_md);
    let new_pinned = req
        .is_pinned
        .map(|b| if b { 1 } else { 0 })
        .unwrap_or(existing.is_pinned);
    let new_archived = req
        .is_archived
        .map(|b| if b { 1 } else { 0 })
        .unwrap_or(existing.is_archived);
    let now = Utc::now().timestamp_millis();

    let mut tx = state.pool.begin().await?;
    let res = sqlx::query(
        "UPDATE notes
         SET title = ?, content_md = ?, folder_id = ?, is_pinned = ?, is_archived = ?, version = version + 1, updated_at = ?
         WHERE id = ? AND user_id = ? AND deleted_at IS NULL AND version = ?",
    )
    .bind(&new_title)
    .bind(&new_content)
    .bind(&new_folder_id)
    .bind(new_pinned)
    .bind(new_archived)
    .bind(now)
    .bind(&id)
    .bind(&auth_user.user_id)
    .bind(existing.version)
    .execute(&mut *tx)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::conflict("Note was modified concurrently"));
    }

    if let Some(ref tag_ids) = req.tag_ids {
        sync_entity_tags(
            &mut tx,
            "note_tags",
            "note_id",
            &id,
            &auth_user.user_id,
            tag_ids,
        )
        .await?;
    }

    sync_note_derived_data(&mut tx, &auth_user.user_id, &id, &new_title, &new_content, false)
        .await?;
    tx.commit().await?;

    let dto = fetch_note_dto(&state.pool, &auth_user.user_id, &id).await?;
    Ok(Json(dto))
}

#[utoipa::path(
    delete,
    path = "/api/v1/notes/{id}",
    params(("id" = String, Path, description = "Note ID")),
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Notes"
)]
pub async fn delete_note(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<OkResponse>> {
    let now = Utc::now().timestamp_millis();
    let mut tx = state.pool.begin().await?;
    let res = sqlx::query(
        "UPDATE notes SET deleted_at = ?, updated_at = ? WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(now)
    .bind(now)
    .bind(&id)
    .bind(&auth_user.user_id)
    .execute(&mut *tx)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::not_found("Note not found"));
    }

    sync_note_derived_data(&mut tx, &auth_user.user_id, &id, "", "", true).await?;
    tx.commit().await?;

    Ok(Json(OkResponse { ok: true }))
}

#[utoipa::path(
    get,
    path = "/api/v1/notes/{id}/links",
    params(("id" = String, Path, description = "Note ID")),
    responses((status = 200, body = NoteLinksResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Notes"
)]
pub async fn get_note_links(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<NoteLinksResponse>> {
    let exists: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM notes WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?;
    if exists.is_none() {
        return Err(AppError::not_found("Note not found"));
    }

    let outgoing_rows: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT n.id, n.title, n.updated_at
         FROM note_links l
         JOIN notes n ON n.id = l.target_note_id
         WHERE l.source_note_id = ? AND n.user_id = ? AND n.deleted_at IS NULL
         ORDER BY n.updated_at DESC",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    let incoming_rows: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT n.id, n.title, n.updated_at
         FROM note_links l
         JOIN notes n ON n.id = l.source_note_id
         WHERE l.target_note_id = ? AND n.user_id = ? AND n.deleted_at IS NULL
         ORDER BY n.updated_at DESC",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    let todo_rows: Vec<(String, String, String, i64, Option<i64>)> = sqlx::query_as(
        "SELECT DISTINCT t.id, t.title, t.status, t.priority, t.due_at
         FROM note_todo_links l
         JOIN todos t ON t.id = l.todo_id
         WHERE l.note_id = ? AND t.user_id = ? AND t.deleted_at IS NULL
         ORDER BY CASE WHEN t.status = 'pending' THEN 0 ELSE 1 END ASC, t.updated_at DESC",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    let drive_rows: Vec<(String, Option<String>, String, String, String, i64, i64)> = sqlx::query_as(
        "SELECT d.id, d.parent_id, d.item_type, d.name, d.mime_type, d.size, d.updated_at
         FROM note_drive_links l
         JOIN drive_items d ON d.id = l.drive_item_id
         WHERE l.note_id = ? AND d.user_id = ? AND d.deleted_at IS NULL
         ORDER BY d.name COLLATE NOCASE ASC",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(NoteLinksResponse {
        outgoing_notes: outgoing_rows
            .into_iter()
            .map(|(id, title, updated_at)| LinkedNoteSummary {
                id,
                title,
                updated_at,
            })
            .collect(),
        incoming_notes: incoming_rows
            .into_iter()
            .map(|(id, title, updated_at)| LinkedNoteSummary {
                id,
                title,
                updated_at,
            })
            .collect(),
        linked_todos: todo_rows
            .into_iter()
            .map(|(id, title, status, priority, due_at)| LinkedTodoSummary {
                id,
                title,
                status,
                priority,
                due_at,
            })
            .collect(),
        linked_drive_items: drive_rows
            .into_iter()
            .map(
                |(id, parent_id, item_type, name, mime_type, size, updated_at)| {
                    LinkedDriveItemSummary {
                        id,
                        parent_id,
                        item_type,
                        name,
                        mime_type,
                        size,
                        updated_at,
                    }
                },
            )
            .collect(),
    }))
}
