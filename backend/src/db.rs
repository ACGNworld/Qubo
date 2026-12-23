use std::time::Duration;

use chrono::Utc;
use rand::{distributions::Alphanumeric, rngs::OsRng, Rng};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    SqlitePool,
};
use uuid::Uuid;

use crate::{auth::hash_password, config::AppConfig};

pub async fn init_pool(config: &AppConfig) -> Result<SqlitePool, Box<dyn std::error::Error>> {
    std::fs::create_dir_all(&config.data_dir)?;
    std::fs::create_dir_all(config.uploads_dir())?;
    std::fs::create_dir_all(config.drive_dir())?;

    let options = SqliteConnectOptions::new()
        .filename(config.db_path())
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5))
        .pragma("cache_size", "-32768")
        .pragma("temp_store", "MEMORY");

    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await?;

    sqlx::migrate!("./migrations").run(&pool).await?;
    bootstrap_data(&pool, config).await?;
    crate::search::backfill_fts_if_needed(&pool).await?;

    Ok(pool)
}

async fn bootstrap_data(
    pool: &SqlitePool,
    config: &AppConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let now = Utc::now().timestamp_millis();

    let allow_val = if config.allow_register_default {
        "true"
    } else {
        "false"
    };
    sqlx::query(
        "INSERT OR IGNORE INTO system_settings (key, value, updated_at) VALUES ('allow_register', ?, ?)",
    )
    .bind(allow_val)
    .bind(now)
    .execute(pool)
    .await?;

    sqlx::query(
        "INSERT OR IGNORE INTO system_settings (key, value, updated_at) VALUES ('default_drive_quota_bytes', ?, ?)",
    )
    .bind(config.default_drive_quota_bytes.to_string())
    .bind(now)
    .execute(pool)
    .await?;

    let user_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await?;

    if user_count.0 == 0 {
        let (initial_password, generated) = match config.admin_password.as_deref() {
            Some(pwd) if !pwd.trim().is_empty() => {
                if matches!(pwd, "admin123456" | "change_me_please" | "password" | "123456") {
                    tracing::warn!(
                        "Initializing admin '{}' with a weak placeholder ADMIN_PASSWORD. Please change it immediately!",
                        config.admin_username
                    );
                }
                (pwd.to_string(), false)
            }
            _ => {
                let random_pwd: String = OsRng
                    .sample_iter(&Alphanumeric)
                    .take(16)
                    .map(char::from)
                    .collect();
                (random_pwd, true)
            }
        };

        let user_id = Uuid::new_v4().to_string();
        let password_hash = hash_password(&initial_password)
            .map_err(|e| format!("Failed to hash initial admin password: {e:?}"))?;

        sqlx::query(
            "INSERT INTO users (id, username, password_hash, role, is_active, created_at, updated_at)
             VALUES (?, ?, ?, 'admin', 1, ?, ?)",
        )
        .bind(&user_id)
        .bind(&config.admin_username)
        .bind(&password_hash)
        .bind(now)
        .bind(now)
        .execute(pool)
        .await?;

        sqlx::query(
            "INSERT INTO user_settings (user_id, config_json, updated_at) VALUES (?, '{}', ?)",
        )
        .bind(&user_id)
        .bind(now)
        .execute(pool)
        .await?;

        if generated {
            tracing::warn!(
                "\n================================================================\n\
                 Initialized admin user '{}' with a generated random password:\n\
                 \n    {}\n\n\
                 Please sign in and change it immediately (or set ADMIN_PASSWORD).\n\
                 ================================================================",
                config.admin_username,
                initial_password
            );
        } else {
            tracing::info!("Initialized admin user '{}'", config.admin_username);
        }
    }

    Ok(())
}
