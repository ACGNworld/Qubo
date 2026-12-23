use axum::{
    extract::{Path, State},
    Json,
};

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    models::{OkResponse, TrashItemDto, TrashRestoreRequest},
    routes::{
        drive::{purge_all_trashed_drive_items, purge_drive_item_and_files, restore_drive_item_tx},
        notes::sync_note_derived_data,
        todos::refresh_todo_fts_tx,
    },
    state::AppState,
};

#[utoipa::path(
    get,
    path = "/api/v1/trash",
    responses((status = 200, body = Vec<TrashItemDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Trash"
)]
pub async fn list_trash(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<Vec<TrashItemDto>>> {
    let notes: Vec<(String, String, String, i64, i64)> = sqlx::query_as(
        "SELECT id, title, content_md, deleted_at, updated_at
         FROM notes WHERE user_id = ? AND deleted_at IS NOT NULL",
    )
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    let todos: Vec<(String, String, String, i64, i64)> = sqlx::query_as(
        "SELECT id, title, description, deleted_at, updated_at
         FROM todos WHERE user_id = ? AND deleted_at IS NOT NULL",
    )
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    let drive_items: Vec<(String, String, String, String, i64, i64, i64)> = sqlx::query_as(
        "SELECT id, item_type, name, mime_type, size, deleted_at, updated_at
         FROM drive_items
         WHERE user_id = ? AND deleted_at IS NOT NULL AND deleted_root_id IS NULL",
    )
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    let mut items: Vec<TrashItemDto> = notes
        .into_iter()
        .map(|(id, title, body, deleted_at, updated_at)| TrashItemDto {
            entity_type: "note".to_string(),
            id,
            title: if title.is_empty() {
                "无标题笔记".to_string()
            } else {
                title
            },
            snippet: body.chars().take(100).collect(),
            deleted_at,
            updated_at,
            item_type: None,
            mime_type: None,
            size: None,
        })
        .chain(
            todos
                .into_iter()
                .map(|(id, title, body, deleted_at, updated_at)| TrashItemDto {
                    entity_type: "todo".to_string(),
                    id,
                    title,
                    snippet: body.chars().take(100).collect(),
                    deleted_at,
                    updated_at,
                    item_type: None,
                    mime_type: None,
                    size: None,
                }),
        )
        .chain(
            drive_items
                .into_iter()
                .map(|(id, item_type, name, mime_type, size, deleted_at, updated_at)| {
                    let snippet = if item_type == "folder" {
                        "云盘文件夹".to_string()
                    } else if mime_type.is_empty() {
                        "云盘文件".to_string()
                    } else {
                        mime_type.clone()
                    };
                    TrashItemDto {
                        entity_type: "drive".to_string(),
                        id,
                        title: name,
                        snippet,
                        deleted_at,
                        updated_at,
                        item_type: Some(item_type),
                        mime_type: Some(mime_type),
                        size: Some(size),
                    }
                }),
        )
        .collect();

    items.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
    Ok(Json(items))
}

#[utoipa::path(
    post,
    path = "/api/v1/trash/restore",
    request_body = TrashRestoreRequest,
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Trash"
)]
pub async fn restore_trash_item(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<TrashRestoreRequest>,
) -> AppResult<Json<OkResponse>> {
    let mut tx = state.pool.begin().await?;

    match req.entity_type.as_str() {
        "note" => {
            let row: Option<(String, String)> = sqlx::query_as(
                "SELECT title, content_md FROM notes WHERE id = ? AND user_id = ? AND deleted_at IS NOT NULL",
            )
            .bind(&req.id)
            .bind(&auth_user.user_id)
            .fetch_optional(&mut *tx)
            .await?;

            let (title, content_md) = row.ok_or_else(|| AppError::not_found("Note not in trash"))?;
            sqlx::query("UPDATE notes SET deleted_at = NULL WHERE id = ? AND user_id = ?")
                .bind(&req.id)
                .bind(&auth_user.user_id)
                .execute(&mut *tx)
                .await?;

            sync_note_derived_data(&mut tx, &auth_user.user_id, &req.id, &title, &content_md, false)
                .await?;
        }
        "todo" => {
            let exists: Option<(String,)> = sqlx::query_as(
                "SELECT id FROM todos WHERE id = ? AND user_id = ? AND deleted_at IS NOT NULL",
            )
            .bind(&req.id)
            .bind(&auth_user.user_id)
            .fetch_optional(&mut *tx)
            .await?;

            if exists.is_none() {
                return Err(AppError::not_found("Todo not in trash"));
            }
            sqlx::query("UPDATE todos SET deleted_at = NULL WHERE id = ? AND user_id = ?")
                .bind(&req.id)
                .bind(&auth_user.user_id)
                .execute(&mut *tx)
                .await?;

            refresh_todo_fts_tx(&mut tx, &auth_user.user_id, &req.id).await?;
        }
        "drive" => {
            restore_drive_item_tx(&mut tx, &auth_user.user_id, &req.id).await?;
        }
        _ => {
            return Err(AppError::bad_request(
                "entity_type must be 'note', 'todo', or 'drive'",
            ));
        }
    }

    tx.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}

#[utoipa::path(
    delete,
    path = "/api/v1/trash/{entity_type}/{id}",
    params(
        ("entity_type" = String, Path, description = "note | todo"),
        ("id" = String, Path, description = "Entity ID")
    ),
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Trash"
)]
pub async fn purge_trash_item(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path((entity_type, id)): Path<(String, String)>,
) -> AppResult<Json<OkResponse>> {
    let rows = match entity_type.as_str() {
        "note" => {
            sqlx::query("DELETE FROM notes WHERE id = ? AND user_id = ? AND deleted_at IS NOT NULL")
                .bind(&id)
                .bind(&auth_user.user_id)
                .execute(&state.pool)
                .await?
                .rows_affected()
        }
        "todo" => {
            sqlx::query("DELETE FROM todos WHERE id = ? AND user_id = ? AND deleted_at IS NOT NULL")
                .bind(&id)
                .bind(&auth_user.user_id)
                .execute(&state.pool)
                .await?
                .rows_affected()
        }
        "drive" => purge_drive_item_and_files(&state, &auth_user.user_id, &id).await?,
        _ => {
            return Err(AppError::bad_request(
                "entity_type must be 'note', 'todo', or 'drive'",
            ));
        }
    };

    if rows == 0 {
        return Err(AppError::not_found("Trash item not found"));
    }

    Ok(Json(OkResponse { ok: true }))
}

#[utoipa::path(
    delete,
    path = "/api/v1/trash",
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Trash"
)]
pub async fn empty_trash(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<OkResponse>> {
    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM notes WHERE user_id = ? AND deleted_at IS NOT NULL")
        .bind(&auth_user.user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM todos WHERE user_id = ? AND deleted_at IS NOT NULL")
        .bind(&auth_user.user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    purge_all_trashed_drive_items(&state, &auth_user.user_id).await?;

    Ok(Json(OkResponse { ok: true }))
}
