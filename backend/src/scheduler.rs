use std::{collections::HashMap, time::Duration};

use chrono::Utc;
use lettre::{
    message::header::ContentType, transport::smtp::authentication::Credentials, AsyncSmtpTransport,
    AsyncTransport, Message, Tokio1Executor,
};
use serde_json::json;
use sqlx::SqlitePool;
use uuid::Uuid;

use crate::{models::UserSettingsDto, state::AppState};

const DAY_MS: i64 = 86_400_000;
const TRASH_RETENTION_DAYS: i64 = 30;

pub fn effective_remind_at(
    due_at: Option<i64>,
    remind_at: Option<i64>,
    default_minutes_before: i64,
) -> Option<i64> {
    if let Some(r) = remind_at {
        return Some(r);
    }
    due_at.map(|d| d - default_minutes_before.max(0) * 60_000)
}

pub async fn load_user_settings(pool: &SqlitePool, user_id: &str) -> UserSettingsDto {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT config_json FROM user_settings WHERE user_id = ?")
            .bind(user_id)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten();

    row.and_then(|(raw,)| serde_json::from_str::<UserSettingsDto>(&raw).ok())
        .unwrap_or_default()
}

pub async fn send_bark(url: &str, title: &str, body: &str) -> Result<(), String> {
    let trimmed = url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Bark URL is empty".to_string());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .post(trimmed)
        .json(&json!({
            "title": title,
            "body": if body.is_empty() { title } else { body },
            "group": "MyTodo"
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(format!("Bark returned HTTP {}", resp.status()));
    }
    Ok(())
}

pub async fn send_webhook(
    url: &str,
    title: &str,
    body: &str,
    todo_id: &str,
    due_at: Option<i64>,
) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("Webhook URL is empty".to_string());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .post(trimmed)
        .json(&json!({
            "event": "todo.reminder",
            "title": title,
            "body": body,
            "todo_id": todo_id,
            "due_at": due_at,
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(format!("Webhook returned HTTP {}", resp.status()));
    }
    Ok(())
}

pub async fn send_smtp(
    settings: &UserSettingsDto,
    title: &str,
    body: &str,
) -> Result<(), String> {
    let smtp = &settings.smtp;
    if !smtp.enabled || smtp.host.trim().is_empty() || smtp.to_email.trim().is_empty() {
        return Err("SMTP is not configured".to_string());
    }
    let from = if smtp.from_email.trim().is_empty() {
        smtp.username.trim()
    } else {
        smtp.from_email.trim()
    };

    let email = Message::builder()
        .from(from.parse().map_err(|e| format!("Invalid from email: {e}"))?)
        .to(smtp
            .to_email
            .trim()
            .parse()
            .map_err(|e| format!("Invalid to email: {e}"))?)
        .subject(format!("[MyTodo 提醒] {title}"))
        .header(ContentType::TEXT_PLAIN)
        .body(if body.is_empty() {
            title.to_string()
        } else {
            format!("{title}\n\n{body}")
        })
        .map_err(|e| e.to_string())?;

    let mut builder = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(smtp.host.trim())
        .map_err(|e| e.to_string())?
        .port(smtp.port);

    if !smtp.username.trim().is_empty() {
        builder = builder.credentials(Credentials::new(
            smtp.username.trim().to_string(),
            smtp.password.clone(),
        ));
    }

    let mailer = builder.build();
    mailer.send(email).await.map_err(|e| e.to_string())?;
    Ok(())
}

async fn check_and_dispatch_reminders(pool: &SqlitePool) {
    let now = Utc::now().timestamp_millis();
    let window_start = now - DAY_MS;

    let rows: Vec<(String, String, String, String, Option<i64>, Option<i64>)> = match sqlx::query_as(
        "SELECT id, user_id, title, description, due_at, remind_at
         FROM todos
         WHERE status = 'pending' AND deleted_at IS NULL AND is_archived = 0
           AND (remind_at IS NOT NULL OR due_at IS NOT NULL)",
    )
    .fetch_all(pool)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(error = %e, "Failed to poll todos for reminders");
            return;
        }
    };

    let mut settings_cache: HashMap<String, UserSettingsDto> = HashMap::new();

    for (todo_id, user_id, title, description, due_at, remind_at) in rows {
        let settings = if let Some(s) = settings_cache.get(&user_id) {
            s.clone()
        } else {
            let s = load_user_settings(pool, &user_id).await;
            settings_cache.insert(user_id.clone(), s.clone());
            s
        };

        let Some(eff_remind) =
            effective_remind_at(due_at, remind_at, settings.default_remind_minutes_before)
        else {
            continue;
        };

        if eff_remind > now || eff_remind < window_start {
            continue;
        }

        let mut channels = Vec::new();
        if !settings.bark_url.trim().is_empty() {
            channels.push("bark");
        }
        if !settings.webhook_url.trim().is_empty() {
            channels.push("webhook");
        }
        if settings.smtp.enabled && !settings.smtp.host.trim().is_empty() {
            channels.push("smtp");
        }

        for channel in channels {
            let inserted = sqlx::query(
                "INSERT OR IGNORE INTO reminder_logs (id, user_id, todo_id, remind_at, channel, status, error_msg, sent_at)
                 VALUES (?, ?, ?, ?, ?, 'pending', '', ?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(&user_id)
            .bind(&todo_id)
            .bind(eff_remind)
            .bind(channel)
            .bind(now)
            .execute(pool)
            .await;

            let Ok(res) = inserted else { continue };
            if res.rows_affected() == 0 {
                continue;
            }

            let send_res = match channel {
                "bark" => send_bark(&settings.bark_url, &title, &description).await,
                "webhook" => {
                    send_webhook(&settings.webhook_url, &title, &description, &todo_id, due_at).await
                }
                "smtp" => send_smtp(&settings, &title, &description).await,
                _ => Ok(()),
            };

            let (status, err_msg) = match send_res {
                Ok(()) => ("sent", String::new()),
                Err(e) => {
                    tracing::warn!(todo_id = %todo_id, channel = %channel, error = %e, "Reminder dispatch failed");
                    ("failed", e)
                }
            };

            let _ = sqlx::query(
                "UPDATE reminder_logs SET status = ?, error_msg = ?, sent_at = ?
                 WHERE todo_id = ? AND remind_at = ? AND channel = ?",
            )
            .bind(status)
            .bind(err_msg)
            .bind(Utc::now().timestamp_millis())
            .bind(&todo_id)
            .bind(eff_remind)
            .bind(channel)
            .execute(pool)
            .await;
        }
    }
}

pub async fn purge_expired_trash(pool: &SqlitePool) {
    let cutoff = Utc::now().timestamp_millis() - TRASH_RETENTION_DAYS * DAY_MS;
    let _ = sqlx::query("DELETE FROM notes WHERE deleted_at IS NOT NULL AND deleted_at < ?")
        .bind(cutoff)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM todos WHERE deleted_at IS NOT NULL AND deleted_at < ?")
        .bind(cutoff)
        .execute(pool)
        .await;
}

pub async fn purge_expired_trash_all(state: &AppState) {
    purge_expired_trash(&state.pool).await;
    let cutoff = Utc::now().timestamp_millis() - TRASH_RETENTION_DAYS * DAY_MS;
    crate::routes::drive::purge_expired_drive_trash(state, cutoff).await;
    crate::routes::drive::cleanup_stale_tmp_files(&state.config.drive_dir()).await;
}

pub fn spawn_background_worker(state: AppState) {
    tokio::spawn(async move {
        let mut reminder_tick = tokio::time::interval(Duration::from_secs(30));
        let mut cleanup_tick = tokio::time::interval(Duration::from_secs(3600));
        loop {
            tokio::select! {
                _ = reminder_tick.tick() => {
                    check_and_dispatch_reminders(&state.pool).await;
                }
                _ = cleanup_tick.tick() => {
                    purge_expired_trash_all(&state).await;
                }
            }
        }
    });
}
