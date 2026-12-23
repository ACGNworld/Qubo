use axum::{
    extract::{Query, State},
    Json,
};
use serde::Deserialize;
use sqlx::{QueryBuilder, Sqlite};
use utoipa::IntoParams;

use crate::{
    auth::AuthUser,
    error::AppResult,
    models::SearchResultItem,
    routes::load_tags_map,
    search::build_fts_match_query,
    state::AppState,
};

#[derive(Debug, Deserialize, IntoParams)]
pub struct SearchQuery {
    pub q: String,
    /// all | note | todo | drive
    pub entity_type: Option<String>,
    pub tag_id: Option<String>,
    pub include_archived: Option<bool>,
    /// Optional todo status filter: pending | done
    pub status: Option<String>,
    pub limit: Option<i64>,
}

fn make_snippet(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect()
}

#[utoipa::path(
    get,
    path = "/api/v1/search",
    params(SearchQuery),
    responses((status = 200, body = Vec<SearchResultItem>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Search"
)]
pub async fn search_all(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Query(query): Query<SearchQuery>,
) -> AppResult<Json<Vec<SearchResultItem>>> {
    let raw_q = query.q.trim();
    if raw_q.is_empty() {
        return Ok(Json(Vec::new()));
    }

    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let include_archived = query.include_archived.unwrap_or(false);
    let scope = query.entity_type.as_deref().unwrap_or("all");
    let fts_query = build_fts_match_query(raw_q);
    let like_pattern = format!("%{raw_q}%");

    let mut results: Vec<SearchResultItem> = Vec::new();

    if scope == "all" || scope == "note" {
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
            "SELECT n.id, n.title, n.content_md, n.is_archived, n.updated_at
             FROM notes n WHERE n.user_id = ",
        );
        qb.push_bind(&auth_user.user_id);
        qb.push(" AND n.deleted_at IS NULL");

        if !include_archived {
            qb.push(" AND n.is_archived = 0");
        }
        if let Some(ref tid) = query.tag_id {
            if !tid.trim().is_empty() {
                qb.push(" AND EXISTS (SELECT 1 FROM note_tags nt WHERE nt.note_id = n.id AND nt.tag_id = ");
                qb.push_bind(tid.trim());
                qb.push(")");
            }
        }

        qb.push(" AND (");
        if let Some(ref fts) = fts_query {
            qb.push("n.id IN (SELECT entity_id FROM search_fts WHERE entity_type = 'note' AND user_id = ");
            qb.push_bind(&auth_user.user_id);
            qb.push(" AND search_fts MATCH ");
            qb.push_bind(fts.clone());
            qb.push(") OR ");
        }
        qb.push("n.title LIKE ");
        qb.push_bind(like_pattern.clone());
        qb.push(" OR n.content_md LIKE ");
        qb.push_bind(like_pattern.clone());
        qb.push(") ORDER BY n.updated_at DESC LIMIT ");
        qb.push_bind(limit);

        let rows: Vec<(String, String, String, i64, i64)> =
            qb.build_query_as().fetch_all(&state.pool).await?;
        let note_ids: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
        let mut tags_map = load_tags_map(&state.pool, "note_tags", "note_id", &note_ids).await?;

        for (id, title, content_md, is_archived, updated_at) in rows {
            results.push(SearchResultItem {
                entity_type: "note".to_string(),
                tags: tags_map.remove(&id).unwrap_or_default(),
                id,
                title: if title.is_empty() {
                    "无标题笔记".to_string()
                } else {
                    title
                },
                snippet: make_snippet(&content_md),
                is_archived: is_archived != 0,
                status: None,
                priority: None,
                updated_at,
                parent_id: None,
                item_type: None,
                mime_type: None,
                size: None,
            });
        }
    }

    if scope == "all" || scope == "todo" {
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
            "SELECT t.id, t.title, t.description, t.is_archived, t.status, t.priority, t.updated_at
             FROM todos t WHERE t.user_id = ",
        );
        qb.push_bind(&auth_user.user_id);
        qb.push(" AND t.deleted_at IS NULL");

        if !include_archived {
            qb.push(" AND t.is_archived = 0");
        }
        if let Some(ref status) = query.status {
            if status == "pending" || status == "done" {
                qb.push(" AND t.status = ");
                qb.push_bind(status.clone());
            }
        }
        if let Some(ref tid) = query.tag_id {
            if !tid.trim().is_empty() {
                qb.push(" AND EXISTS (SELECT 1 FROM todo_tags tt WHERE tt.todo_id = t.id AND tt.tag_id = ");
                qb.push_bind(tid.trim());
                qb.push(")");
            }
        }

        qb.push(" AND (");
        if let Some(ref fts) = fts_query {
            qb.push("t.id IN (SELECT entity_id FROM search_fts WHERE entity_type = 'todo' AND user_id = ");
            qb.push_bind(&auth_user.user_id);
            qb.push(" AND search_fts MATCH ");
            qb.push_bind(fts.clone());
            qb.push(") OR ");
        }
        qb.push("t.title LIKE ");
        qb.push_bind(like_pattern.clone());
        qb.push(" OR t.description LIKE ");
        qb.push_bind(like_pattern.clone());
        qb.push(") ORDER BY t.updated_at DESC LIMIT ");
        qb.push_bind(limit);

        let rows: Vec<(String, String, String, i64, String, i64, i64)> =
            qb.build_query_as().fetch_all(&state.pool).await?;
        let todo_ids: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
        let mut tags_map = load_tags_map(&state.pool, "todo_tags", "todo_id", &todo_ids).await?;

        for (id, title, description, is_archived, status, priority, updated_at) in rows {
            results.push(SearchResultItem {
                entity_type: "todo".to_string(),
                tags: tags_map.remove(&id).unwrap_or_default(),
                id,
                title,
                snippet: make_snippet(&description),
                is_archived: is_archived != 0,
                status: Some(status),
                priority: Some(priority),
                updated_at,
                parent_id: None,
                item_type: None,
                mime_type: None,
                size: None,
            });
        }
    }

    if (scope == "all" || scope == "drive")
        && query.tag_id.as_deref().map(str::trim).unwrap_or("").is_empty()
    {
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
            "SELECT d.id, d.parent_id, d.item_type, d.name, d.mime_type, d.size, d.updated_at
             FROM drive_items d WHERE d.user_id = ",
        );
        qb.push_bind(&auth_user.user_id);
        qb.push(" AND d.deleted_at IS NULL AND (");
        if let Some(ref fts) = fts_query {
            qb.push("d.id IN (SELECT entity_id FROM search_fts WHERE entity_type = 'drive' AND user_id = ");
            qb.push_bind(&auth_user.user_id);
            qb.push(" AND search_fts MATCH ");
            qb.push_bind(fts.clone());
            qb.push(") OR ");
        }
        qb.push("d.name LIKE ");
        qb.push_bind(like_pattern.clone());
        qb.push(") ORDER BY d.updated_at DESC LIMIT ");
        qb.push_bind(limit);

        let rows: Vec<(String, Option<String>, String, String, String, i64, i64)> =
            qb.build_query_as().fetch_all(&state.pool).await?;

        for (id, parent_id, item_type, name, mime_type, size, updated_at) in rows {
            let snippet = if item_type == "folder" {
                "云盘文件夹".to_string()
            } else if mime_type.is_empty() {
                "云盘文件".to_string()
            } else {
                mime_type.clone()
            };
            results.push(SearchResultItem {
                entity_type: "drive".to_string(),
                tags: Vec::new(),
                id,
                title: name,
                snippet,
                is_archived: false,
                status: None,
                priority: None,
                updated_at,
                parent_id,
                item_type: Some(item_type),
                mime_type: Some(mime_type),
                size: Some(size),
            });
        }
    }

    results.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    results.truncate(limit as usize);

    Ok(Json(results))
}
