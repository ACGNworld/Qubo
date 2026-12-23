use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use uuid::Uuid;

use crate::{
    auth::{hash_password, AdminUser},
    error::{AppError, AppResult},
    models::{
        AdminCreateUserRequest, AdminUpdateUserRequest, SystemSettingsDto,
        UpdateSystemSettingsRequest, UserInfo,
    },
    routes::{auth::is_register_allowed, drive::get_default_drive_quota_bytes},
    state::AppState,
};

#[derive(sqlx::FromRow)]
struct AdminUserRow {
    id: String,
    username: String,
    role: String,
    is_active: i64,
    storage_quota_bytes: Option<i64>,
    storage_used_bytes: i64,
    created_at: i64,
    updated_at: i64,
}

impl From<AdminUserRow> for UserInfo {
    fn from(r: AdminUserRow) -> Self {
        Self {
            id: r.id,
            username: r.username,
            role: r.role,
            is_active: r.is_active != 0,
            storage_quota_bytes: r.storage_quota_bytes,
            storage_used_bytes: r.storage_used_bytes,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/users",
    responses((status = 200, body = Vec<UserInfo>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Admin"
)]
pub async fn list_users(
    State(state): State<AppState>,
    AdminUser(_admin): AdminUser,
) -> AppResult<Json<Vec<UserInfo>>> {
    let rows: Vec<AdminUserRow> = sqlx::query_as(
        "SELECT u.id, u.username, u.role, u.is_active, u.storage_quota_bytes,
                COALESCE((SELECT SUM(d.size) FROM drive_items d WHERE d.user_id = u.id AND d.item_type = 'file'), 0) AS storage_used_bytes,
                u.created_at, u.updated_at
         FROM users u
         ORDER BY u.created_at ASC",
    )
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/users",
    request_body = AdminCreateUserRequest,
    responses((status = 201, body = UserInfo)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Admin"
)]
pub async fn create_user(
    State(state): State<AppState>,
    AdminUser(_admin): AdminUser,
    Json(req): Json<AdminCreateUserRequest>,
) -> AppResult<(StatusCode, Json<UserInfo>)> {
    let username = req.username.trim();
    if username.len() < 2 || username.len() > 32 {
        return Err(AppError::bad_request(
            "Username must be between 2 and 32 characters",
        ));
    }
    if req.password.len() < 6 {
        return Err(AppError::bad_request(
            "Password must be at least 6 characters",
        ));
    }

    let role = req.role.unwrap_or_else(|| "user".to_string());
    if role != "admin" && role != "user" {
        return Err(AppError::bad_request("Role must be 'admin' or 'user'"));
    }

    let now = Utc::now().timestamp_millis();
    let user_id = Uuid::new_v4().to_string();
    let password_hash = hash_password(&req.password)?;

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
         VALUES (?, ?, ?, ?, 1, ?, ?)",
    )
    .bind(&user_id)
    .bind(username)
    .bind(&password_hash)
    .bind(&role)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    sqlx::query("INSERT INTO user_settings (user_id, config_json, updated_at) VALUES (?, '{}', ?)")
        .bind(&user_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(UserInfo {
            id: user_id,
            username: username.to_string(),
            role,
            is_active: true,
            storage_quota_bytes: None,
            storage_used_bytes: 0,
            created_at: now,
            updated_at: now,
        }),
    ))
}

#[utoipa::path(
    patch,
    path = "/api/v1/admin/users/{id}",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminUpdateUserRequest,
    responses((status = 200, body = UserInfo)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Admin"
)]
pub async fn update_user(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<String>,
    Json(req): Json<AdminUpdateUserRequest>,
) -> AppResult<Json<UserInfo>> {
    let existing: AdminUserRow = sqlx::query_as(
        "SELECT u.id, u.username, u.role, u.is_active, u.storage_quota_bytes,
                COALESCE((SELECT SUM(d.size) FROM drive_items d WHERE d.user_id = u.id AND d.item_type = 'file'), 0) AS storage_used_bytes,
                u.created_at, u.updated_at
         FROM users u WHERE u.id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("User not found"))?;

    if id == admin.user_id && req.is_active == Some(false) {
        return Err(AppError::bad_request("Cannot disable your own account"));
    }

    let new_active = req.is_active.map(|b| if b { 1 } else { 0 }).unwrap_or(existing.is_active);
    let new_role = match req.role {
        Some(r) => {
            if r != "admin" && r != "user" {
                return Err(AppError::bad_request("Role must be 'admin' or 'user'"));
            }
            if id == admin.user_id && r != "admin" {
                return Err(AppError::bad_request("Cannot demote yourself"));
            }
            r
        }
        None => existing.role.clone(),
    };
    let new_quota = match req.storage_quota_bytes {
        Some(Some(q)) => {
            if q < 0 {
                return Err(AppError::bad_request(
                    "storage_quota_bytes must be >= 0 (0 = unlimited)",
                ));
            }
            Some(q)
        }
        Some(None) => None,
        None => existing.storage_quota_bytes,
    };

    let now = Utc::now().timestamp_millis();

    if let Some(pwd) = req.password {
        if pwd.len() < 6 {
            return Err(AppError::bad_request(
                "Password must be at least 6 characters",
            ));
        }
        let pwd_hash = hash_password(&pwd)?;
        sqlx::query(
            "UPDATE users SET is_active = ?, role = ?, storage_quota_bytes = ?, password_hash = ?, updated_at = ? WHERE id = ?",
        )
        .bind(new_active)
        .bind(&new_role)
        .bind(new_quota)
        .bind(&pwd_hash)
        .bind(now)
        .bind(&id)
        .execute(&state.pool)
        .await?;
    } else {
        sqlx::query(
            "UPDATE users SET is_active = ?, role = ?, storage_quota_bytes = ?, updated_at = ? WHERE id = ?",
        )
        .bind(new_active)
        .bind(&new_role)
        .bind(new_quota)
        .bind(now)
        .bind(&id)
        .execute(&state.pool)
        .await?;
    }

    if new_active == 0 {
        sqlx::query("DELETE FROM user_sessions WHERE user_id = ?")
            .bind(&id)
            .execute(&state.pool)
            .await?;
    }

    let updated: AdminUserRow = sqlx::query_as(
        "SELECT u.id, u.username, u.role, u.is_active, u.storage_quota_bytes,
                COALESCE((SELECT SUM(d.size) FROM drive_items d WHERE d.user_id = u.id AND d.item_type = 'file'), 0) AS storage_used_bytes,
                u.created_at, u.updated_at
         FROM users u WHERE u.id = ?",
    )
    .bind(&id)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(updated.into()))
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/settings",
    responses((status = 200, body = SystemSettingsDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Admin"
)]
pub async fn get_settings(
    State(state): State<AppState>,
    AdminUser(_admin): AdminUser,
) -> AppResult<Json<SystemSettingsDto>> {
    let allow_register = is_register_allowed(&state).await?;
    let default_drive_quota_bytes = get_default_drive_quota_bytes(&state).await?;
    Ok(Json(SystemSettingsDto {
        allow_register,
        default_drive_quota_bytes,
    }))
}

#[utoipa::path(
    patch,
    path = "/api/v1/admin/settings",
    request_body = UpdateSystemSettingsRequest,
    responses((status = 200, body = SystemSettingsDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Admin"
)]
pub async fn update_settings(
    State(state): State<AppState>,
    AdminUser(_admin): AdminUser,
    Json(req): Json<UpdateSystemSettingsRequest>,
) -> AppResult<Json<SystemSettingsDto>> {
    let now = Utc::now().timestamp_millis();
    let val = if req.allow_register { "true" } else { "false" };

    sqlx::query(
        "INSERT INTO system_settings (key, value, updated_at) VALUES ('allow_register', ?, ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(val)
    .bind(now)
    .execute(&state.pool)
    .await?;

    if let Some(quota) = req.default_drive_quota_bytes {
        if quota < 0 {
            return Err(AppError::bad_request(
                "default_drive_quota_bytes must be >= 0 (0 = unlimited)",
            ));
        }
        sqlx::query(
            "INSERT INTO system_settings (key, value, updated_at) VALUES ('default_drive_quota_bytes', ?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        )
        .bind(quota.to_string())
        .bind(now)
        .execute(&state.pool)
        .await?;
    }

    let default_drive_quota_bytes = get_default_drive_quota_bytes(&state).await?;

    Ok(Json(SystemSettingsDto {
        allow_register: req.allow_register,
        default_drive_quota_bytes,
    }))
}
