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
    models::{CreateTagRequest, OkResponse, TagDto, UpdateTagRequest},
    state::AppState,
};

#[utoipa::path(
    get,
    path = "/api/v1/tags",
    responses((status = 200, body = Vec<TagDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Tags"
)]
pub async fn list_tags(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<Vec<TagDto>>> {
    let tags: Vec<TagDto> = sqlx::query_as(
        "SELECT id, name, color, created_at
         FROM tags WHERE user_id = ? ORDER BY name COLLATE NOCASE ASC",
    )
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(tags))
}

#[utoipa::path(
    post,
    path = "/api/v1/tags",
    request_body = CreateTagRequest,
    responses((status = 201, body = TagDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Tags"
)]
pub async fn create_tag(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<CreateTagRequest>,
) -> AppResult<(StatusCode, Json<TagDto>)> {
    let name = req.name.trim();
    if name.is_empty() || name.len() > 32 {
        return Err(AppError::bad_request(
            "Tag name must be between 1 and 32 characters",
        ));
    }

    let color = req
        .color
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "#64748b".to_string());

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().timestamp_millis();

    sqlx::query(
        "INSERT INTO tags (id, user_id, name, color, created_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .bind(name)
    .bind(&color)
    .bind(now)
    .execute(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(TagDto {
            id,
            name: name.to_string(),
            color,
            created_at: now,
        }),
    ))
}

#[utoipa::path(
    patch,
    path = "/api/v1/tags/{id}",
    params(("id" = String, Path, description = "Tag ID")),
    request_body = UpdateTagRequest,
    responses((status = 200, body = TagDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Tags"
)]
pub async fn update_tag(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateTagRequest>,
) -> AppResult<Json<TagDto>> {
    let existing: TagDto = sqlx::query_as(
        "SELECT id, name, color, created_at FROM tags WHERE id = ? AND user_id = ?",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Tag not found"))?;

    let new_name = match req.name {
        Some(n) => {
            let t = n.trim().to_string();
            if t.is_empty() || t.len() > 32 {
                return Err(AppError::bad_request(
                    "Tag name must be between 1 and 32 characters",
                ));
            }
            t
        }
        None => existing.name,
    };

    let new_color = req
        .color
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .unwrap_or(existing.color);

    sqlx::query("UPDATE tags SET name = ?, color = ? WHERE id = ? AND user_id = ?")
        .bind(&new_name)
        .bind(&new_color)
        .bind(&id)
        .bind(&auth_user.user_id)
        .execute(&state.pool)
        .await?;

    Ok(Json(TagDto {
        id,
        name: new_name,
        color: new_color,
        created_at: existing.created_at,
    }))
}

#[utoipa::path(
    delete,
    path = "/api/v1/tags/{id}",
    params(("id" = String, Path, description = "Tag ID")),
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Tags"
)]
pub async fn delete_tag(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<OkResponse>> {
    let res = sqlx::query("DELETE FROM tags WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&auth_user.user_id)
        .execute(&state.pool)
        .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::not_found("Tag not found"));
    }

    Ok(Json(OkResponse { ok: true }))
}
