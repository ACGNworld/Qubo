use std::collections::HashMap;

use sqlx::{Sqlite, SqlitePool, Transaction};

use crate::{
    error::{AppError, AppResult},
    models::TagDto,
};

pub mod admin;
pub mod attachments;
pub mod auth;
pub mod drive;
pub mod drive_shares;
pub mod export;
pub mod folders;
pub mod health;
pub mod note_tasks;
pub mod notes;
pub mod search;
pub mod settings;
pub mod shares;
pub mod tags;
pub mod todos;
pub mod trash;

pub async fn sync_entity_tags(
    tx: &mut Transaction<'_, Sqlite>,
    link_table: &str,
    fk_col: &str,
    entity_id: &str,
    user_id: &str,
    tag_ids: &[String],
) -> AppResult<()> {
    let mut unique_ids = Vec::new();
    for id in tag_ids {
        let trimmed = id.trim();
        if !trimmed.is_empty() && !unique_ids.iter().any(|existing| existing == trimmed) {
            unique_ids.push(trimmed.to_string());
        }
    }

    if !unique_ids.is_empty() {
        let placeholders = vec!["?"; unique_ids.len()].join(", ");
        let check_sql = format!(
            "SELECT COUNT(*) FROM tags WHERE user_id = ? AND id IN ({placeholders})"
        );
        let mut query = sqlx::query_as::<_, (i64,)>(&check_sql).bind(user_id);
        for id in &unique_ids {
            query = query.bind(id);
        }
        let (count,) = query.fetch_one(&mut **tx).await?;
        if count as usize != unique_ids.len() {
            return Err(AppError::bad_request("One or more tag_ids do not exist"));
        }
    }

    let del_sql = format!("DELETE FROM {link_table} WHERE {fk_col} = ?");
    sqlx::query(&del_sql)
        .bind(entity_id)
        .execute(&mut **tx)
        .await?;

    let ins_sql = format!("INSERT INTO {link_table} ({fk_col}, tag_id) VALUES (?, ?)");
    for tag_id in &unique_ids {
        sqlx::query(&ins_sql)
            .bind(entity_id)
            .bind(tag_id)
            .execute(&mut **tx)
            .await?;
    }

    Ok(())
}

pub async fn load_tags_map(
    pool: &SqlitePool,
    link_table: &str,
    fk_col: &str,
    entity_ids: &[String],
) -> AppResult<HashMap<String, Vec<TagDto>>> {
    let mut map: HashMap<String, Vec<TagDto>> = HashMap::new();
    if entity_ids.is_empty() {
        return Ok(map);
    }

    let placeholders = vec!["?"; entity_ids.len()].join(", ");
    let sql = format!(
        "SELECT l.{fk_col} AS owner_id, t.id, t.name, t.color, t.created_at
         FROM {link_table} l
         JOIN tags t ON t.id = l.tag_id
         WHERE l.{fk_col} IN ({placeholders})
         ORDER BY t.name COLLATE NOCASE ASC"
    );

    let mut query = sqlx::query_as::<_, (String, String, String, String, i64)>(&sql);
    for id in entity_ids {
        query = query.bind(id);
    }

    let rows = query.fetch_all(pool).await?;
    for (owner_id, id, name, color, created_at) in rows {
        map.entry(owner_id).or_default().push(TagDto {
            id,
            name,
            color,
            created_at,
        });
    }

    Ok(map)
}
