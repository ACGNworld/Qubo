use axum::{
    extract::{Path, State},
    Json,
};

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    models::{OkResponse, TrashItemDto, TrashRestoreRequest},
    routes::notes::sync_note_derived_data,
    search::upsert_fts_tx,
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
            let row: Option<(String, String)> = sqlx::query_as(
                "SELECT title, description FROM todos WHERE id = ? AND user_id = ? AND deleted_at IS NOT NULL",
            )
            .bind(&req.id)
            .bind(&auth_user.user_id)
            .fetch_optional(&mut *tx)
            .await?;

            let (title, description) =
                row.ok_or_else(|| AppError::not_found("Todo not in trash"))?;
            sqlx::query("UPDATE todos SET deleted_at = NULL WHERE id = ? AND user_id = ?")
                .bind(&req.id)
                .bind(&auth_user.user_id)
                .execute(&mut *tx)
                .await?;

            upsert_fts_tx(&mut tx, "todo", &req.id, &auth_user.user_id, &title, &description)
                .await?;
        }
        _ => {
            return Err(AppError::bad_request(
                "entity_type must be 'note' or 'todo'",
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
        _ => {
            return Err(AppError::bad_request(
                "entity_type must be 'note' or 'todo'",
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

    Ok(Json(OkResponse { ok: true }))
}
