use axum::{extract::State, Json};
use chrono::Utc;
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    models::{
        DueReminderDto, OkResponse, TestNotificationRequest, UpdateUserSettingsRequest,
        UserSettingsDto,
    },
    scheduler::{effective_remind_at, load_user_settings, send_bark, send_smtp, send_webhook},
    state::AppState,
};

const DAY_MS: i64 = 86_400_000;

#[utoipa::path(
    get,
    path = "/api/v1/settings/me",
    responses((status = 200, body = UserSettingsDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Settings"
)]
pub async fn get_my_settings(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<UserSettingsDto>> {
    let settings = load_user_settings(&state.pool, &auth_user.user_id).await;
    Ok(Json(settings))
}

#[utoipa::path(
    patch,
    path = "/api/v1/settings/me",
    request_body = UpdateUserSettingsRequest,
    responses((status = 200, body = UserSettingsDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Settings"
)]
pub async fn update_my_settings(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<UpdateUserSettingsRequest>,
) -> AppResult<Json<UserSettingsDto>> {
    let mut current = load_user_settings(&state.pool, &auth_user.user_id).await;

    if let Some(theme) = req.theme {
        if !matches!(theme.as_str(), "system" | "light" | "dark") {
            return Err(AppError::bad_request(
                "theme must be 'system', 'light', or 'dark'",
            ));
        }
        current.theme = theme;
    }

    if let Some(mins) = req.default_remind_minutes_before {
        if !(0..=10080).contains(&mins) {
            return Err(AppError::bad_request(
                "default_remind_minutes_before must be between 0 and 10080",
            ));
        }
        current.default_remind_minutes_before = mins;
    }

    if let Some(web_enabled) = req.web_notification_enabled {
        current.web_notification_enabled = web_enabled;
    }
    if let Some(bark_url) = req.bark_url {
        current.bark_url = bark_url.trim().to_string();
    }
    if let Some(webhook_url) = req.webhook_url {
        current.webhook_url = webhook_url.trim().to_string();
    }
    if let Some(smtp) = req.smtp {
        current.smtp = smtp;
    }

    let now = Utc::now().timestamp_millis();
    let json_str = serde_json::to_string(&current)
        .map_err(|e| AppError::internal(format!("Failed to serialize settings: {e}")))?;

    sqlx::query(
        "INSERT INTO user_settings (user_id, config_json, updated_at) VALUES (?, ?, ?)
         ON CONFLICT(user_id) DO UPDATE SET config_json = excluded.config_json, updated_at = excluded.updated_at",
    )
    .bind(&auth_user.user_id)
    .bind(&json_str)
    .bind(now)
    .execute(&state.pool)
    .await?;

    Ok(Json(current))
}

#[utoipa::path(
    post,
    path = "/api/v1/settings/test-notification",
    request_body = TestNotificationRequest,
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Settings"
)]
pub async fn test_notification(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<TestNotificationRequest>,
) -> AppResult<Json<OkResponse>> {
    let settings = load_user_settings(&state.pool, &auth_user.user_id).await;
    let title = "MyTodo 测试提醒";
    let body = "如果你看到这条消息，说明通知通道配置成功。";

    let res = match req.channel.as_str() {
        "bark" => send_bark(&settings.bark_url, title, body).await,
        "webhook" => send_webhook(&settings.webhook_url, title, body, "test", None).await,
        "smtp" => send_smtp(&settings, title, body).await,
        _ => return Err(AppError::bad_request("channel must be bark | webhook | smtp")),
    };

    res.map_err(AppError::bad_request)?;
    Ok(Json(OkResponse { ok: true }))
}

#[utoipa::path(
    get,
    path = "/api/v1/reminders/due",
    responses((status = 200, body = Vec<DueReminderDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Settings"
)]
pub async fn poll_due_web_reminders(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<Vec<DueReminderDto>>> {
    let settings = load_user_settings(&state.pool, &auth_user.user_id).await;
    if !settings.web_notification_enabled {
        return Ok(Json(Vec::new()));
    }

    let now = Utc::now().timestamp_millis();
    let window_start = now - DAY_MS;

    let rows: Vec<(String, String, String, Option<i64>, Option<i64>)> = sqlx::query_as(
        "SELECT id, title, description, due_at, remind_at
         FROM todos
         WHERE user_id = ? AND status = 'pending' AND deleted_at IS NULL AND is_archived = 0
           AND (remind_at IS NOT NULL OR due_at IS NOT NULL)",
    )
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    let mut due_list = Vec::new();
    for (todo_id, title, description, due_at, remind_at) in rows {
        let Some(eff_remind) =
            effective_remind_at(due_at, remind_at, settings.default_remind_minutes_before)
        else {
            continue;
        };
        if eff_remind > now || eff_remind < window_start {
            continue;
        }

        let res = sqlx::query(
            "INSERT OR IGNORE INTO reminder_logs (id, user_id, todo_id, remind_at, channel, status, error_msg, sent_at)
             VALUES (?, ?, ?, ?, 'web', 'sent', '', ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&auth_user.user_id)
        .bind(&todo_id)
        .bind(eff_remind)
        .bind(now)
        .execute(&state.pool)
        .await?;

        if res.rows_affected() > 0 {
            due_list.push(DueReminderDto {
                todo_id,
                title,
                description,
                due_at,
                remind_at: eff_remind,
            });
        }
    }

    Ok(Json(due_list))
}
