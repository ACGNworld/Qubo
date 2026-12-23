use std::time::Duration;

use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::Utc;
use uuid::Uuid;

use crate::{
    auth::{
        build_session_cookie, generate_token, hash_password, hash_token, verify_password,
        AuthUser, SESSION_TTL_MS,
    },
    error::{AppError, AppResult},
    models::{
        AuthConfigResponse, AuthResponse, ChangePasswordRequest, LoginRequest, OkResponse,
        RegisterRequest, UserInfo,
    },
    rate_limit::extract_client_ip,
    state::AppState,
};

#[derive(sqlx::FromRow)]
struct UserRow {
    id: String,
    username: String,
    password_hash: String,
    role: String,
    is_active: i64,
    storage_quota_bytes: Option<i64>,
    created_at: i64,
    updated_at: i64,
}

impl From<UserRow> for UserInfo {
    fn from(r: UserRow) -> Self {
        Self {
            id: r.id,
            username: r.username,
            role: r.role,
            is_active: r.is_active != 0,
            storage_quota_bytes: r.storage_quota_bytes,
            storage_used_bytes: 0,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

pub async fn is_register_allowed(state: &AppState) -> AppResult<bool> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT value FROM system_settings WHERE key = 'allow_register'")
            .fetch_optional(&state.pool)
            .await?;
    Ok(row.map(|(v,)| v == "true").unwrap_or(false))
}

async fn create_session_response(
    state: &AppState,
    user: UserInfo,
    device_info: &str,
    status: StatusCode,
) -> AppResult<Response> {
    let token = generate_token();
    let token_hash = hash_token(&token);
    let now = Utc::now().timestamp_millis();
    let expires_at = now + SESSION_TTL_MS;
    let session_id = Uuid::new_v4().to_string();

    sqlx::query(
        "INSERT INTO user_sessions (id, user_id, token_hash, device_info, expires_at, created_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&session_id)
    .bind(&user.id)
    .bind(&token_hash)
    .bind(device_info)
    .bind(expires_at)
    .bind(now)
    .execute(&state.pool)
    .await?;

    let cookie = build_session_cookie(&token, state.config.cookie_secure, SESSION_TTL_MS / 1000);
    let body = AuthResponse {
        token,
        expires_at,
        user,
    };

    Ok((status, [(header::SET_COOKIE, cookie)], Json(body)).into_response())
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/config",
    responses((status = 200, body = AuthConfigResponse)),
    tag = "Auth"
)]
pub async fn get_auth_config(State(state): State<AppState>) -> AppResult<Json<AuthConfigResponse>> {
    let allow_register = is_register_allowed(&state).await?;
    Ok(Json(AuthConfigResponse { allow_register }))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/login",
    request_body = LoginRequest,
    responses((status = 200, body = AuthResponse)),
    tag = "Auth"
)]
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<LoginRequest>,
) -> AppResult<Response> {
    let client_ip = extract_client_ip(&headers);
    if let Err(retry) =
        state
            .rate_limiter
            .check(&format!("login:{client_ip}"), 15, Duration::from_secs(60))
    {
        return Err(AppError::too_many_requests(format!(
            "Too many login attempts. Please try again in {retry} seconds."
        )));
    }

    let username = req.username.trim();
    if username.is_empty() || req.password.is_empty() {
        return Err(AppError::bad_request("Username and password are required"));
    }

    let user_row: Option<UserRow> = sqlx::query_as(
        "SELECT id, username, password_hash, role, is_active, storage_quota_bytes, created_at, updated_at
         FROM users WHERE username = ?",
    )
    .bind(username)
    .fetch_optional(&state.pool)
    .await?;

    let user_row = user_row.ok_or_else(|| AppError::unauthorized("Invalid username or password"))?;
    if user_row.is_active == 0 {
        return Err(AppError::forbidden("Account is disabled"));
    }
    if !verify_password(&req.password, &user_row.password_hash) {
        return Err(AppError::unauthorized("Invalid username or password"));
    }

    let device_info = req
        .device_info
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            headers
                .get(header::USER_AGENT)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.chars().take(160).collect())
        })
        .unwrap_or_default();

    create_session_response(&state, user_row.into(), &device_info, StatusCode::OK).await
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/register",
    request_body = RegisterRequest,
    responses((status = 201, body = AuthResponse)),
    tag = "Auth"
)]
pub async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<RegisterRequest>,
) -> AppResult<Response> {
    let client_ip = extract_client_ip(&headers);
    if let Err(retry) = state.rate_limiter.check(
        &format!("register:{client_ip}"),
        8,
        Duration::from_secs(60),
    ) {
        return Err(AppError::too_many_requests(format!(
            "Too many registration attempts. Please try again in {retry} seconds."
        )));
    }

    if !is_register_allowed(&state).await? {
        return Err(AppError::forbidden("Public registration is disabled"));
    }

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

    let now = Utc::now().timestamp_millis();
    let user_id = Uuid::new_v4().to_string();
    let password_hash = hash_password(&req.password)?;

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
         VALUES (?, ?, ?, 'user', 1, ?, ?)",
    )
    .bind(&user_id)
    .bind(username)
    .bind(&password_hash)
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

    let user = UserInfo {
        id: user_id,
        username: username.to_string(),
        role: "user".to_string(),
        is_active: true,
        storage_quota_bytes: None,
        storage_used_bytes: 0,
        created_at: now,
        updated_at: now,
    };

    let device_info = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(160).collect::<String>())
        .unwrap_or_default();

    create_session_response(&state, user, &device_info, StatusCode::CREATED).await
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/me",
    responses((status = 200, body = UserInfo)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Auth"
)]
pub async fn me(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<UserInfo>> {
    let row: UserRow = sqlx::query_as(
        "SELECT id, username, password_hash, role, is_active, storage_quota_bytes, created_at, updated_at
         FROM users WHERE id = ?",
    )
    .bind(&auth_user.user_id)
    .fetch_one(&state.pool)
    .await?;
    let mut info: UserInfo = row.into();
    let (used,): (i64,) = sqlx::query_as(
        "SELECT COALESCE(SUM(size), 0) FROM drive_items WHERE user_id = ? AND item_type = 'file'",
    )
    .bind(&auth_user.user_id)
    .fetch_one(&state.pool)
    .await?;
    info.storage_used_bytes = used;
    Ok(Json(info))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout",
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Auth"
)]
pub async fn logout(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Response> {
    sqlx::query("DELETE FROM user_sessions WHERE id = ?")
        .bind(&auth_user.session_id)
        .execute(&state.pool)
        .await?;

    let cookie = build_session_cookie("", state.config.cookie_secure, 0);
    Ok((
        StatusCode::OK,
        [(header::SET_COOKIE, cookie)],
        Json(OkResponse { ok: true }),
    )
        .into_response())
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout-others",
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Auth"
)]
pub async fn logout_others(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<OkResponse>> {
    sqlx::query("DELETE FROM user_sessions WHERE user_id = ? AND id != ?")
        .bind(&auth_user.user_id)
        .bind(&auth_user.session_id)
        .execute(&state.pool)
        .await?;
    Ok(Json(OkResponse { ok: true }))
}

#[utoipa::path(
    put,
    path = "/api/v1/auth/password",
    request_body = ChangePasswordRequest,
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Auth"
)]
pub async fn change_password(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<ChangePasswordRequest>,
) -> AppResult<Json<OkResponse>> {
    if req.new_password.len() < 6 {
        return Err(AppError::bad_request(
            "New password must be at least 6 characters",
        ));
    }

    let (current_hash,): (String,) =
        sqlx::query_as("SELECT password_hash FROM users WHERE id = ?")
            .bind(&auth_user.user_id)
            .fetch_one(&state.pool)
            .await?;

    if !verify_password(&req.old_password, &current_hash) {
        return Err(AppError::unauthorized("Current password is incorrect"));
    }

    let new_hash = hash_password(&req.new_password)?;
    let now = Utc::now().timestamp_millis();

    sqlx::query("UPDATE users SET password_hash = ?, updated_at = ? WHERE id = ?")
        .bind(&new_hash)
        .bind(now)
        .bind(&auth_user.user_id)
        .execute(&state.pool)
        .await?;

    Ok(Json(OkResponse { ok: true }))
}
