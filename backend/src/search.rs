use std::sync::LazyLock;

use jieba_rs::Jieba;
use sqlx::{Sqlite, SqlitePool, Transaction};

use crate::error::AppResult;

static JIEBA: LazyLock<Jieba> = LazyLock::new(Jieba::new);

pub fn tokenize_for_fts(text: &str) -> String {
    JIEBA
        .cut_for_search(text, true)
        .into_iter()
        .map(str::trim)
        .filter(|tok| !tok.is_empty())
        .map(|tok| tok.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn build_fts_match_query(raw_query: &str) -> Option<String> {
    let tokens: Vec<String> = JIEBA
        .cut_for_search(raw_query, true)
        .into_iter()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| {
            let escaped = t.replace('"', "\"\"");
            format!("\"{escaped}\"*")
        })
        .collect();

    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

pub async fn upsert_fts_tx(
    tx: &mut Transaction<'_, Sqlite>,
    entity_type: &str,
    entity_id: &str,
    user_id: &str,
    title: &str,
    body: &str,
) -> AppResult<()> {
    sqlx::query("DELETE FROM search_fts WHERE entity_type = ? AND entity_id = ?")
        .bind(entity_type)
        .bind(entity_id)
        .execute(&mut **tx)
        .await?;

    let title_tokens = tokenize_for_fts(title);
    let body_tokens = tokenize_for_fts(body);

    sqlx::query(
        "INSERT INTO search_fts (entity_type, entity_id, user_id, title_tokens, body_tokens)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(entity_type)
    .bind(entity_id)
    .bind(user_id)
    .bind(title_tokens)
    .bind(body_tokens)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

pub async fn delete_fts_tx(
    tx: &mut Transaction<'_, Sqlite>,
    entity_type: &str,
    entity_id: &str,
) -> AppResult<()> {
    sqlx::query("DELETE FROM search_fts WHERE entity_type = ? AND entity_id = ?")
        .bind(entity_type)
        .bind(entity_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn backfill_fts_if_needed(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let missing_notes: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT n.id, n.user_id, n.title, n.content_md
         FROM notes n
         WHERE n.deleted_at IS NULL
           AND NOT EXISTS (
               SELECT 1 FROM search_fts f WHERE f.entity_type = 'note' AND f.entity_id = n.id
           )",
    )
    .fetch_all(pool)
    .await?;

    let missing_todos: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT t.id, t.user_id, t.title, t.description
         FROM todos t
         WHERE t.deleted_at IS NULL
           AND NOT EXISTS (
               SELECT 1 FROM search_fts f WHERE f.entity_type = 'todo' AND f.entity_id = t.id
           )",
    )
    .fetch_all(pool)
    .await?;

    let missing_drive: Vec<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT d.id, d.user_id, d.name, d.item_type, d.mime_type
         FROM drive_items d
         WHERE d.deleted_at IS NULL
           AND NOT EXISTS (
               SELECT 1 FROM search_fts f WHERE f.entity_type = 'drive' AND f.entity_id = d.id
           )",
    )
    .fetch_all(pool)
    .await?;

    if missing_notes.is_empty() && missing_todos.is_empty() && missing_drive.is_empty() {
        return Ok(());
    }

    let mut tx = pool.begin().await?;
    for (id, user_id, title, body) in missing_notes {
        let _ = upsert_fts_tx(&mut tx, "note", &id, &user_id, &title, &body).await;
    }
    for (id, user_id, title, body) in missing_todos {
        let _ = upsert_fts_tx(&mut tx, "todo", &id, &user_id, &title, &body).await;
    }
    for (id, user_id, name, item_type, mime_type) in missing_drive {
        let body = format!("{item_type} {mime_type}");
        let _ = upsert_fts_tx(&mut tx, "drive", &id, &user_id, &name, &body).await;
    }
    tx.commit().await?;
    Ok(())
}
