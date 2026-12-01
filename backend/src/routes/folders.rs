use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    models::{CreateFolderRequest, FolderDto, OkResponse, UpdateFolderRequest},
    state::AppState,
};

#[utoipa::path(
    get,
    path = "/api/v1/folders",
    responses((status = 200, body = Vec<FolderDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Folders"
)]
pub async fn list_folders(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<Vec<FolderDto>>> {
    let folders: Vec<FolderDto> = sqlx::query_as(
        "SELECT id, name, parent_id, sort_order, created_at, updated_at
         FROM folders WHERE user_id = ? ORDER BY sort_order ASC, created_at ASC",
    )
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(folders))
}

#[utoipa::path(
    post,
    path = "/api/v1/folders",
    request_body = CreateFolderRequest,
    responses((status = 201, body = FolderDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Folders"
)]
pub async fn create_folder(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<CreateFolderRequest>,
) -> AppResult<(StatusCode, Json<FolderDto>)> {
    let name = req.name.trim();
    if name.is_empty() || name.len() > 64 {
        return Err(AppError::bad_request(
            "Folder name must be between 1 and 64 characters",
        ));
    }

    if let Some(ref pid) = req.parent_id {
        let exists: Option<(String,)> =
            sqlx::query_as("SELECT id FROM folders WHERE id = ? AND user_id = ?")
                .bind(pid)
                .bind(&auth_user.user_id)
                .fetch_optional(&state.pool)
                .await?;
        if exists.is_none() {
            return Err(AppError::bad_request("Parent folder not found"));
        }
    }

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().timestamp_millis();
    let sort_order = req.sort_order.unwrap_or(0);

    sqlx::query(
        "INSERT INTO folders (id, user_id, name, parent_id, sort_order, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .bind(name)
    .bind(&req.parent_id)
    .bind(sort_order)
    .bind(now)
    .bind(now)
    .execute(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(FolderDto {
            id,
            name: name.to_string(),
            parent_id: req.parent_id,
            sort_order,
            created_at: now,
            updated_at: now,
        }),
    ))
}

#[utoipa::path(
    patch,
    path = "/api/v1/folders/{id}",
    params(("id" = String, Path, description = "Folder ID")),
    request_body = UpdateFolderRequest,
    responses((status = 200, body = FolderDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Folders"
)]
pub async fn update_folder(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateFolderRequest>,
) -> AppResult<Json<FolderDto>> {
    let existing: FolderDto = sqlx::query_as(
        "SELECT id, name, parent_id, sort_order, created_at, updated_at
         FROM folders WHERE id = ? AND user_id = ?",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Folder not found"))?;

    let new_name = match req.name {
        Some(n) => {
            let t = n.trim().to_string();
            if t.is_empty() || t.len() > 64 {
                return Err(AppError::bad_request(
                    "Folder name must be between 1 and 64 characters",
                ));
            }
            t
        }
        None => existing.name,
    };

    let new_parent_id = match req.parent_id {
        Some(Some(pid)) => {
            if pid == id {
                return Err(AppError::bad_request("Folder cannot be its own parent"));
            }
            let exists: Option<(String,)> =
                sqlx::query_as("SELECT id FROM folders WHERE id = ? AND user_id = ?")
                    .bind(&pid)
                    .bind(&auth_user.user_id)
                    .fetch_optional(&state.pool)
                    .await?;
            if exists.is_none() {
                return Err(AppError::bad_request("Parent folder not found"));
            }
            Some(pid)
        }
        Some(None) => None,
        None => existing.parent_id,
    };

    let new_sort = req.sort_order.unwrap_or(existing.sort_order);
    let now = Utc::now().timestamp_millis();

    sqlx::query(
        "UPDATE folders SET name = ?, parent_id = ?, sort_order = ?, updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(&new_name)
    .bind(&new_parent_id)
    .bind(new_sort)
    .bind(now)
    .bind(&id)
    .bind(&auth_user.user_id)
    .execute(&state.pool)
    .await?;

    Ok(Json(FolderDto {
        id,
        name: new_name,
        parent_id: new_parent_id,
        sort_order: new_sort,
        created_at: existing.created_at,
        updated_at: now,
    }))
}

#[utoipa::path(
    delete,
    path = "/api/v1/folders/{id}",
    params(("id" = String, Path, description = "Folder ID")),
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Folders"
)]
pub async fn delete_folder(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<OkResponse>> {
    let res = sqlx::query("DELETE FROM folders WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&auth_user.user_id)
        .execute(&state.pool)
        .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::not_found("Folder not found"));
    }

    Ok(Json(OkResponse { ok: true }))
}
