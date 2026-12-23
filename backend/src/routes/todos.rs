use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use sqlx::{QueryBuilder, Sqlite, SqlitePool, Transaction};
use utoipa::IntoParams;
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    models::{
        CreateTodoCategoryRequest, CreateTodoGroupRequest, CreateTodoRequest,
        CreateTodoStepRequest, LinkedNoteSummary, OkResponse, TagDto, TodoCategoryDto, TodoDto,
        TodoGroupDto, TodoStepDto, UpdateTodoCategoryRequest, UpdateTodoGroupRequest,
        UpdateTodoRequest, UpdateTodoStepRequest,
    },
    recurrence::{compute_next_due_at, is_valid_repeat_rule},
    routes::{load_tags_map, sync_entity_tags},
    search::{delete_fts_tx, upsert_fts_tx},
    state::AppState,
};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Deserialize, IntoParams)]
pub struct TodosQuery {
    /// Smart view: inbox | today | upcoming | all | completed
    pub view: Option<String>,
    pub category_id: Option<String>,
    pub group_id: Option<String>,
    pub tag_id: Option<String>,
    pub priority: Option<i64>,
    pub archived: Option<bool>,
    pub q: Option<String>,
    /// Minutes east of UTC (e.g. 480 for UTC+8)
    pub tz_offset_minutes: Option<i64>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct TodoGroupsQuery {
    pub category_id: Option<String>,
}

#[derive(sqlx::FromRow)]
struct TodoRow {
    id: String,
    title: String,
    description: String,
    status: String,
    priority: i64,
    due_at: Option<i64>,
    remind_at: Option<i64>,
    repeat_rule: Option<String>,
    category_id: Option<String>,
    group_id: Option<String>,
    is_archived: i64,
    version: i64,
    completed_at: Option<i64>,
    deleted_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
}

impl TodoRow {
    fn into_dto(
        self,
        tags: Vec<TagDto>,
        linked_notes: Vec<LinkedNoteSummary>,
        linked_drive_items: Vec<crate::models::LinkedDriveItemSummary>,
        steps: Vec<TodoStepDto>,
    ) -> TodoDto {
        TodoDto {
            id: self.id,
            title: self.title,
            description: self.description,
            status: self.status,
            priority: self.priority,
            due_at: self.due_at,
            remind_at: self.remind_at,
            repeat_rule: self.repeat_rule,
            category_id: self.category_id,
            group_id: self.group_id,
            is_archived: self.is_archived != 0,
            version: self.version,
            completed_at: self.completed_at,
            deleted_at: self.deleted_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
            tags,
            linked_notes,
            linked_drive_items,
            steps,
        }
    }
}

#[derive(sqlx::FromRow)]
struct TodoGroupRow {
    id: String,
    category_id: Option<String>,
    name: String,
    sort_order: i64,
    is_collapsed: i64,
    created_at: i64,
    updated_at: i64,
}

impl From<TodoGroupRow> for TodoGroupDto {
    fn from(r: TodoGroupRow) -> Self {
        Self {
            id: r.id,
            category_id: r.category_id,
            name: r.name,
            sort_order: r.sort_order,
            is_collapsed: r.is_collapsed != 0,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(sqlx::FromRow)]
struct TodoStepRow {
    id: String,
    todo_id: String,
    title: String,
    is_done: i64,
    sort_order: i64,
    created_at: i64,
    updated_at: i64,
}

impl From<TodoStepRow> for TodoStepDto {
    fn from(r: TodoStepRow) -> Self {
        Self {
            id: r.id,
            todo_id: r.todo_id,
            title: r.title,
            is_done: r.is_done != 0,
            sort_order: r.sort_order,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

fn day_bounds_utc(now_ms: i64, tz_offset_minutes: i64) -> (i64, i64) {
    let offset_ms = tz_offset_minutes.clamp(-720, 840) * 60 * 1000;
    let local_ms = now_ms + offset_ms;
    let start_local = local_ms.div_euclid(DAY_MS) * DAY_MS;
    let start_utc = start_local - offset_ms;
    (start_utc, start_utc + DAY_MS)
}

async fn sync_todo_linked_notes(
    tx: &mut Transaction<'_, Sqlite>,
    todo_id: &str,
    user_id: &str,
    note_ids: &[String],
) -> AppResult<()> {
    let mut unique_ids = Vec::new();
    for id in note_ids {
        let trimmed = id.trim();
        if !trimmed.is_empty() && !unique_ids.iter().any(|x| x == trimmed) {
            unique_ids.push(trimmed.to_string());
        }
    }

    if !unique_ids.is_empty() {
        let placeholders = vec!["?"; unique_ids.len()].join(", ");
        let check_sql = format!(
            "SELECT COUNT(*) FROM notes WHERE user_id = ? AND deleted_at IS NULL AND id IN ({placeholders})"
        );
        let mut q = sqlx::query_as::<_, (i64,)>(&check_sql).bind(user_id);
        for id in &unique_ids {
            q = q.bind(id);
        }
        let (count,) = q.fetch_one(&mut **tx).await?;
        if count as usize != unique_ids.len() {
            return Err(AppError::bad_request(
                "One or more linked_note_ids do not exist",
            ));
        }
    }

    sqlx::query("DELETE FROM note_todo_links WHERE todo_id = ? AND link_type = 'todo_ref'")
        .bind(todo_id)
        .execute(&mut **tx)
        .await?;

    let now = Utc::now().timestamp_millis();
    for note_id in &unique_ids {
        sqlx::query(
            "INSERT INTO note_todo_links (id, user_id, note_id, todo_id, link_type, created_at)
             VALUES (?, ?, ?, ?, 'todo_ref', ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(user_id)
        .bind(note_id)
        .bind(todo_id)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }

    Ok(())
}

async fn load_linked_notes_map(
    pool: &SqlitePool,
    todo_ids: &[String],
) -> AppResult<HashMap<String, Vec<LinkedNoteSummary>>> {
    let mut map: HashMap<String, Vec<LinkedNoteSummary>> = HashMap::new();
    if todo_ids.is_empty() {
        return Ok(map);
    }

    let placeholders = vec!["?"; todo_ids.len()].join(", ");
    let sql = format!(
        "SELECT l.todo_id, n.id, n.title, n.updated_at
         FROM note_todo_links l
         JOIN notes n ON n.id = l.note_id
         WHERE l.todo_id IN ({placeholders}) AND l.link_type = 'todo_ref' AND n.deleted_at IS NULL
         ORDER BY n.updated_at DESC"
    );

    let mut q = sqlx::query_as::<_, (String, String, String, i64)>(&sql);
    for id in todo_ids {
        q = q.bind(id);
    }

    let rows = q.fetch_all(pool).await?;
    for (todo_id, note_id, title, updated_at) in rows {
        map.entry(todo_id).or_default().push(LinkedNoteSummary {
            id: note_id,
            title,
            updated_at,
        });
    }

    Ok(map)
}

pub(crate) async fn load_steps_map(
    pool: &SqlitePool,
    todo_ids: &[String],
) -> AppResult<HashMap<String, Vec<TodoStepDto>>> {
    let mut map: HashMap<String, Vec<TodoStepDto>> = HashMap::new();
    if todo_ids.is_empty() {
        return Ok(map);
    }

    let placeholders = vec!["?"; todo_ids.len()].join(", ");
    let sql = format!(
        "SELECT id, todo_id, title, is_done, sort_order, created_at, updated_at
         FROM todo_steps
         WHERE todo_id IN ({placeholders})
         ORDER BY sort_order ASC, created_at ASC"
    );

    let mut q = sqlx::query_as::<_, TodoStepRow>(&sql);
    for id in todo_ids {
        q = q.bind(id);
    }

    let rows = q.fetch_all(pool).await?;
    for row in rows {
        let dto: TodoStepDto = row.into();
        map.entry(dto.todo_id.clone()).or_default().push(dto);
    }

    Ok(map)
}

pub(crate) async fn refresh_todo_fts_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    todo_id: &str,
) -> AppResult<()> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT title, description FROM todos WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(todo_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?;

    let Some((title, description)) = row else {
        return delete_fts_tx(tx, "todo", todo_id).await;
    };

    let step_titles: Vec<(String,)> = sqlx::query_as(
        "SELECT title FROM todo_steps WHERE todo_id = ? ORDER BY sort_order ASC, created_at ASC",
    )
    .bind(todo_id)
    .fetch_all(&mut **tx)
    .await?;

    let mut combined_body = description;
    for (st,) in step_titles {
        if !combined_body.is_empty() {
            combined_body.push(' ');
        }
        combined_body.push_str(&st);
    }

    upsert_fts_tx(tx, "todo", todo_id, user_id, &title, &combined_body).await
}

async fn fetch_todo_dto(pool: &SqlitePool, user_id: &str, todo_id: &str) -> AppResult<TodoDto> {
    let row: TodoRow = sqlx::query_as(
        "SELECT id, title, description, status, priority, due_at, remind_at, repeat_rule, category_id, group_id, is_archived, version, completed_at, deleted_at, created_at, updated_at
         FROM todos WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(todo_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::not_found("Todo not found"))?;

    let ids = [row.id.clone()];
    let mut tags_map = load_tags_map(pool, "todo_tags", "todo_id", &ids).await?;
    let mut links_map = load_linked_notes_map(pool, &ids).await?;
    let mut drive_links_map = crate::routes::drive::load_todo_linked_drive_items_map(pool, &ids).await?;
    let mut steps_map = load_steps_map(pool, &ids).await?;
    let tags = tags_map.remove(&row.id).unwrap_or_default();
    let linked_notes = links_map.remove(&row.id).unwrap_or_default();
    let linked_drive_items = drive_links_map.remove(&row.id).unwrap_or_default();
    let steps = steps_map.remove(&row.id).unwrap_or_default();
    Ok(row.into_dto(tags, linked_notes, linked_drive_items, steps))
}

#[utoipa::path(
    get,
    path = "/api/v1/todo-categories",
    responses((status = 200, body = Vec<TodoCategoryDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn list_categories(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<Vec<TodoCategoryDto>>> {
    let categories: Vec<TodoCategoryDto> = sqlx::query_as(
        "SELECT id, name, color, sort_order, created_at
         FROM todo_categories WHERE user_id = ? ORDER BY sort_order ASC, created_at ASC",
    )
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(categories))
}

#[utoipa::path(
    post,
    path = "/api/v1/todo-categories",
    request_body = CreateTodoCategoryRequest,
    responses((status = 201, body = TodoCategoryDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn create_category(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<CreateTodoCategoryRequest>,
) -> AppResult<(StatusCode, Json<TodoCategoryDto>)> {
    let name = req.name.trim();
    if name.is_empty() || name.len() > 64 {
        return Err(AppError::bad_request(
            "Category name must be between 1 and 64 characters",
        ));
    }

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().timestamp_millis();
    let color = req
        .color
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "#3b82f6".to_string());
    let sort_order = req.sort_order.unwrap_or(0);

    sqlx::query(
        "INSERT INTO todo_categories (id, user_id, name, color, sort_order, created_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .bind(name)
    .bind(&color)
    .bind(sort_order)
    .bind(now)
    .execute(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(TodoCategoryDto {
            id,
            name: name.to_string(),
            color,
            sort_order,
            created_at: now,
        }),
    ))
}

#[utoipa::path(
    patch,
    path = "/api/v1/todo-categories/{id}",
    params(("id" = String, Path, description = "Category ID")),
    request_body = UpdateTodoCategoryRequest,
    responses((status = 200, body = TodoCategoryDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn update_category(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateTodoCategoryRequest>,
) -> AppResult<Json<TodoCategoryDto>> {
    let existing: TodoCategoryDto = sqlx::query_as(
        "SELECT id, name, color, sort_order, created_at FROM todo_categories WHERE id = ? AND user_id = ?",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Category not found"))?;

    let new_name = match req.name {
        Some(n) => {
            let t = n.trim().to_string();
            if t.is_empty() || t.len() > 64 {
                return Err(AppError::bad_request(
                    "Category name must be between 1 and 64 characters",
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
    let new_sort = req.sort_order.unwrap_or(existing.sort_order);

    sqlx::query(
        "UPDATE todo_categories SET name = ?, color = ?, sort_order = ? WHERE id = ? AND user_id = ?",
    )
    .bind(&new_name)
    .bind(&new_color)
    .bind(new_sort)
    .bind(&id)
    .bind(&auth_user.user_id)
    .execute(&state.pool)
    .await?;

    Ok(Json(TodoCategoryDto {
        id,
        name: new_name,
        color: new_color,
        sort_order: new_sort,
        created_at: existing.created_at,
    }))
}

#[utoipa::path(
    delete,
    path = "/api/v1/todo-categories/{id}",
    params(("id" = String, Path, description = "Category ID")),
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn delete_category(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<OkResponse>> {
    let res = sqlx::query("DELETE FROM todo_categories WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&auth_user.user_id)
        .execute(&state.pool)
        .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::not_found("Category not found"));
    }

    Ok(Json(OkResponse { ok: true }))
}

#[utoipa::path(
    get,
    path = "/api/v1/todo-groups",
    params(TodoGroupsQuery),
    responses((status = 200, body = Vec<TodoGroupDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn list_groups(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Query(query): Query<TodoGroupsQuery>,
) -> AppResult<Json<Vec<TodoGroupDto>>> {
    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT id, category_id, name, sort_order, is_collapsed, created_at, updated_at
         FROM todo_groups WHERE user_id = ",
    );
    qb.push_bind(&auth_user.user_id);

    if let Some(ref cid) = query.category_id {
        if cid == "__none__" {
            qb.push(" AND category_id IS NULL");
        } else if !cid.trim().is_empty() {
            qb.push(" AND (category_id IS NULL OR category_id = ");
            qb.push_bind(cid.trim());
            qb.push(")");
        }
    }

    qb.push(" ORDER BY sort_order ASC, created_at ASC");

    let rows: Vec<TodoGroupRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    post,
    path = "/api/v1/todo-groups",
    request_body = CreateTodoGroupRequest,
    responses((status = 201, body = TodoGroupDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn create_group(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<CreateTodoGroupRequest>,
) -> AppResult<(StatusCode, Json<TodoGroupDto>)> {
    let name = req.name.trim();
    if name.is_empty() || name.len() > 64 {
        return Err(AppError::bad_request(
            "Group name must be between 1 and 64 characters",
        ));
    }

    let category_id = req.category_id.filter(|s| !s.trim().is_empty());
    if let Some(ref cid) = category_id {
        let exists: Option<(String,)> =
            sqlx::query_as("SELECT id FROM todo_categories WHERE id = ? AND user_id = ?")
                .bind(cid)
                .bind(&auth_user.user_id)
                .fetch_optional(&state.pool)
                .await?;
        if exists.is_none() {
            return Err(AppError::bad_request("Category not found"));
        }
    }

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().timestamp_millis();
    let sort_order = req.sort_order.unwrap_or(0);

    sqlx::query(
        "INSERT INTO todo_groups (id, user_id, category_id, name, sort_order, is_collapsed, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, 0, ?, ?)",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .bind(&category_id)
    .bind(name)
    .bind(sort_order)
    .bind(now)
    .bind(now)
    .execute(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(TodoGroupDto {
            id,
            category_id,
            name: name.to_string(),
            sort_order,
            is_collapsed: false,
            created_at: now,
            updated_at: now,
        }),
    ))
}

#[utoipa::path(
    patch,
    path = "/api/v1/todo-groups/{id}",
    params(("id" = String, Path, description = "Group ID")),
    request_body = UpdateTodoGroupRequest,
    responses((status = 200, body = TodoGroupDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn update_group(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateTodoGroupRequest>,
) -> AppResult<Json<TodoGroupDto>> {
    let existing: TodoGroupRow = sqlx::query_as(
        "SELECT id, category_id, name, sort_order, is_collapsed, created_at, updated_at
         FROM todo_groups WHERE id = ? AND user_id = ?",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Group not found"))?;

    let new_name = match req.name {
        Some(n) => {
            let t = n.trim().to_string();
            if t.is_empty() || t.len() > 64 {
                return Err(AppError::bad_request(
                    "Group name must be between 1 and 64 characters",
                ));
            }
            t
        }
        None => existing.name,
    };

    let new_category_id = match req.category_id {
        Some(Some(cid)) => {
            let exists: Option<(String,)> =
                sqlx::query_as("SELECT id FROM todo_categories WHERE id = ? AND user_id = ?")
                    .bind(&cid)
                    .bind(&auth_user.user_id)
                    .fetch_optional(&state.pool)
                    .await?;
            if exists.is_none() {
                return Err(AppError::bad_request("Category not found"));
            }
            Some(cid)
        }
        Some(None) => None,
        None => existing.category_id,
    };

    let new_sort = req.sort_order.unwrap_or(existing.sort_order);
    let new_collapsed = req
        .is_collapsed
        .map(|b| if b { 1 } else { 0 })
        .unwrap_or(existing.is_collapsed);
    let now = Utc::now().timestamp_millis();

    sqlx::query(
        "UPDATE todo_groups SET name = ?, category_id = ?, sort_order = ?, is_collapsed = ?, updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(&new_name)
    .bind(&new_category_id)
    .bind(new_sort)
    .bind(new_collapsed)
    .bind(now)
    .bind(&id)
    .bind(&auth_user.user_id)
    .execute(&state.pool)
    .await?;

    Ok(Json(TodoGroupDto {
        id,
        category_id: new_category_id,
        name: new_name,
        sort_order: new_sort,
        is_collapsed: new_collapsed != 0,
        created_at: existing.created_at,
        updated_at: now,
    }))
}

#[utoipa::path(
    delete,
    path = "/api/v1/todo-groups/{id}",
    params(("id" = String, Path, description = "Group ID")),
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn delete_group(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<OkResponse>> {
    let res = sqlx::query("DELETE FROM todo_groups WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&auth_user.user_id)
        .execute(&state.pool)
        .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::not_found("Group not found"));
    }

    Ok(Json(OkResponse { ok: true }))
}

#[utoipa::path(
    get,
    path = "/api/v1/todos",
    params(TodosQuery),
    responses((status = 200, body = Vec<TodoDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn list_todos(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Query(query): Query<TodosQuery>,
) -> AppResult<Json<Vec<TodoDto>>> {
    let now = Utc::now().timestamp_millis();
    let tz_offset = query.tz_offset_minutes.unwrap_or(0);
    let (start_today, end_today) = day_bounds_utc(now, tz_offset);
    let end_upcoming = start_today + 7 * DAY_MS;

    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT t.id, t.title, t.description, t.status, t.priority, t.due_at, t.remind_at, t.repeat_rule, t.category_id, t.group_id, t.is_archived, t.version, t.completed_at, t.deleted_at, t.created_at, t.updated_at
         FROM todos t WHERE t.user_id = ",
    );
    qb.push_bind(&auth_user.user_id);
    qb.push(" AND t.deleted_at IS NULL");

    let archived_flag = if query.archived.unwrap_or(false) { 1 } else { 0 };
    qb.push(" AND t.is_archived = ");
    qb.push_bind(archived_flag);

    let view = query.view.as_deref().unwrap_or("all");
    if archived_flag == 0 {
        match view {
            "inbox" => {
                qb.push(" AND t.status = 'pending' AND t.category_id IS NULL AND t.due_at IS NULL");
            }
            "today" => {
                qb.push(" AND t.status = 'pending' AND t.due_at IS NOT NULL AND t.due_at < ");
                qb.push_bind(end_today);
            }
            "upcoming" => {
                qb.push(" AND t.status = 'pending' AND t.due_at IS NOT NULL AND t.due_at >= ");
                qb.push_bind(start_today);
                qb.push(" AND t.due_at < ");
                qb.push_bind(end_upcoming);
            }
            "completed" => {
                qb.push(" AND t.status = 'done'");
            }
            _ => {
                if query.category_id.is_none() && query.group_id.is_none() && query.tag_id.is_none()
                {
                    qb.push(" AND t.status = 'pending'");
                }
            }
        }
    }

    if let Some(ref cid) = query.category_id {
        if !cid.trim().is_empty() {
            qb.push(" AND t.category_id = ");
            qb.push_bind(cid.trim());
        }
    }

    if let Some(ref gid) = query.group_id {
        if gid == "__none__" {
            qb.push(" AND t.group_id IS NULL");
        } else if !gid.trim().is_empty() {
            qb.push(" AND t.group_id = ");
            qb.push_bind(gid.trim());
        }
    }

    if let Some(ref tid) = query.tag_id {
        if !tid.trim().is_empty() {
            qb.push(" AND EXISTS (SELECT 1 FROM todo_tags tt WHERE tt.todo_id = t.id AND tt.tag_id = ");
            qb.push_bind(tid.trim());
            qb.push(")");
        }
    }

    if let Some(p) = query.priority {
        qb.push(" AND t.priority = ");
        qb.push_bind(p);
    }

    if let Some(ref q) = query.q {
        let trimmed = q.trim();
        if !trimmed.is_empty() {
            let pattern = format!("%{trimmed}%");
            qb.push(" AND (t.title LIKE ");
            qb.push_bind(pattern.clone());
            qb.push(" OR t.description LIKE ");
            qb.push_bind(pattern);
            qb.push(")");
        }
    }

    if view == "completed" {
        qb.push(" ORDER BY t.completed_at DESC, t.updated_at DESC");
    } else {
        qb.push(
            " ORDER BY CASE WHEN t.status = 'pending' THEN 0 ELSE 1 END ASC, t.priority DESC, CASE WHEN t.due_at IS NULL THEN 1 ELSE 0 END ASC, t.due_at ASC, t.created_at DESC",
        );
    }

    let rows: Vec<TodoRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    let ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let mut tags_map = load_tags_map(&state.pool, "todo_tags", "todo_id", &ids).await?;
    let mut links_map = load_linked_notes_map(&state.pool, &ids).await?;
    let mut drive_links_map =
        crate::routes::drive::load_todo_linked_drive_items_map(&state.pool, &ids).await?;
    let mut steps_map = load_steps_map(&state.pool, &ids).await?;

    let result = rows
        .into_iter()
        .map(|row| {
            let tags = tags_map.remove(&row.id).unwrap_or_default();
            let linked_notes = links_map.remove(&row.id).unwrap_or_default();
            let linked_drive_items = drive_links_map.remove(&row.id).unwrap_or_default();
            let steps = steps_map.remove(&row.id).unwrap_or_default();
            row.into_dto(tags, linked_notes, linked_drive_items, steps)
        })
        .collect();

    Ok(Json(result))
}

#[utoipa::path(
    post,
    path = "/api/v1/todos",
    request_body = CreateTodoRequest,
    responses((status = 201, body = TodoDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn create_todo(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<CreateTodoRequest>,
) -> AppResult<(StatusCode, Json<TodoDto>)> {
    let title = req.title.trim();
    if title.is_empty() {
        return Err(AppError::bad_request("Todo title is required"));
    }

    let priority = req.priority.unwrap_or(0);
    if !(0..=3).contains(&priority) {
        return Err(AppError::bad_request("Priority must be between 0 and 3"));
    }

    let repeat_rule = req
        .repeat_rule
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(ref rule) = repeat_rule {
        if !is_valid_repeat_rule(rule) {
            return Err(AppError::bad_request("Invalid repeat_rule"));
        }
    }

    let mut category_id = req.category_id.filter(|s| !s.trim().is_empty());
    if let Some(ref cid) = category_id {
        let exists: Option<(String,)> =
            sqlx::query_as("SELECT id FROM todo_categories WHERE id = ? AND user_id = ?")
                .bind(cid)
                .bind(&auth_user.user_id)
                .fetch_optional(&state.pool)
                .await?;
        if exists.is_none() {
            return Err(AppError::bad_request("Category not found"));
        }
    }

    let group_id = req.group_id.filter(|s| !s.trim().is_empty());
    if let Some(ref gid) = group_id {
        let group_row: Option<(Option<String>,)> =
            sqlx::query_as("SELECT category_id FROM todo_groups WHERE id = ? AND user_id = ?")
                .bind(gid)
                .bind(&auth_user.user_id)
                .fetch_optional(&state.pool)
                .await?;
        let Some((group_cat_id,)) = group_row else {
            return Err(AppError::bad_request("Group not found"));
        };
        if category_id.is_none() && group_cat_id.is_some() {
            category_id = group_cat_id;
        }
    }

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().timestamp_millis();
    let description = req.description.unwrap_or_default();

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO todos (id, user_id, title, description, status, priority, due_at, remind_at, repeat_rule, category_id, group_id, is_archived, version, completed_at, deleted_at, created_at, updated_at)
         VALUES (?, ?, ?, ?, 'pending', ?, ?, ?, ?, ?, ?, 0, 1, NULL, NULL, ?, ?)",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .bind(title)
    .bind(&description)
    .bind(priority)
    .bind(req.due_at)
    .bind(req.remind_at)
    .bind(&repeat_rule)
    .bind(&category_id)
    .bind(&group_id)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    if let Some(ref tag_ids) = req.tag_ids {
        sync_entity_tags(
            &mut tx,
            "todo_tags",
            "todo_id",
            &id,
            &auth_user.user_id,
            tag_ids,
        )
        .await?;
    }

    if let Some(ref note_ids) = req.linked_note_ids {
        sync_todo_linked_notes(&mut tx, &id, &auth_user.user_id, note_ids).await?;
    }

    if let Some(ref drive_ids) = req.linked_drive_item_ids {
        crate::routes::drive::sync_todo_linked_drive_items_tx(
            &mut tx,
            &id,
            &auth_user.user_id,
            drive_ids,
        )
        .await?;
    }

    if let Some(ref steps) = req.steps {
        for (idx, step) in steps.iter().enumerate() {
            let st_title = step.title.trim();
            if st_title.is_empty() {
                continue;
            }
            let st_id = Uuid::new_v4().to_string();
            let st_done = if step.is_done.unwrap_or(false) { 1 } else { 0 };
            let st_order = step.sort_order.unwrap_or(idx as i64);
            sqlx::query(
                "INSERT INTO todo_steps (id, user_id, todo_id, title, is_done, sort_order, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&st_id)
            .bind(&auth_user.user_id)
            .bind(&id)
            .bind(st_title)
            .bind(st_done)
            .bind(st_order)
            .bind(now)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
    }

    refresh_todo_fts_tx(&mut tx, &auth_user.user_id, &id).await?;
    tx.commit().await?;

    let dto = fetch_todo_dto(&state.pool, &auth_user.user_id, &id).await?;
    Ok((StatusCode::CREATED, Json(dto)))
}

#[utoipa::path(
    get,
    path = "/api/v1/todos/{id}",
    params(("id" = String, Path, description = "Todo ID")),
    responses((status = 200, body = TodoDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn get_todo(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<TodoDto>> {
    let dto = fetch_todo_dto(&state.pool, &auth_user.user_id, &id).await?;
    Ok(Json(dto))
}

#[utoipa::path(
    patch,
    path = "/api/v1/todos/{id}",
    params(("id" = String, Path, description = "Todo ID")),
    request_body = UpdateTodoRequest,
    responses((status = 200, body = TodoDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn update_todo(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateTodoRequest>,
) -> AppResult<Json<TodoDto>> {
    let existing: TodoRow = sqlx::query_as(
        "SELECT id, title, description, status, priority, due_at, remind_at, repeat_rule, category_id, group_id, is_archived, version, completed_at, deleted_at, created_at, updated_at
         FROM todos WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Todo not found"))?;

    if let Some(expected_ver) = req.expected_version {
        if expected_ver != existing.version {
            return Err(AppError::conflict(format!(
                "Todo version conflict: expected {}, current {}",
                expected_ver, existing.version
            )));
        }
    }

    let new_title = match req.title {
        Some(t) => {
            let trimmed = t.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::bad_request("Todo title cannot be empty"));
            }
            trimmed
        }
        None => existing.title.clone(),
    };

    let new_priority = req.priority.unwrap_or(existing.priority);
    if !(0..=3).contains(&new_priority) {
        return Err(AppError::bad_request("Priority must be between 0 and 3"));
    }

    let now = Utc::now().timestamp_millis();
    let (new_status, new_completed_at) = match req.status {
        Some(ref s) => match s.as_str() {
            "pending" => ("pending".to_string(), None),
            "done" => {
                let completed = existing.completed_at.or(Some(now));
                ("done".to_string(), completed)
            }
            _ => return Err(AppError::bad_request("Status must be 'pending' or 'done'")),
        },
        None => (existing.status.clone(), existing.completed_at),
    };

    let new_repeat_rule = match req.repeat_rule {
        Some(Some(r)) => {
            let trimmed = r.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                if !is_valid_repeat_rule(&trimmed) {
                    return Err(AppError::bad_request("Invalid repeat_rule"));
                }
                Some(trimmed)
            }
        }
        Some(None) => None,
        None => existing.repeat_rule.clone(),
    };

    let new_category_id = match req.category_id {
        Some(Some(cid)) => {
            let exists: Option<(String,)> =
                sqlx::query_as("SELECT id FROM todo_categories WHERE id = ? AND user_id = ?")
                    .bind(&cid)
                    .bind(&auth_user.user_id)
                    .fetch_optional(&state.pool)
                    .await?;
            if exists.is_none() {
                return Err(AppError::bad_request("Category not found"));
            }
            Some(cid)
        }
        Some(None) => None,
        None => existing.category_id.clone(),
    };

    let new_group_id = match req.group_id {
        Some(Some(gid)) => {
            let exists: Option<(String,)> =
                sqlx::query_as("SELECT id FROM todo_groups WHERE id = ? AND user_id = ?")
                    .bind(&gid)
                    .bind(&auth_user.user_id)
                    .fetch_optional(&state.pool)
                    .await?;
            if exists.is_none() {
                return Err(AppError::bad_request("Group not found"));
            }
            Some(gid)
        }
        Some(None) => None,
        None => existing.group_id.clone(),
    };

    let new_description = req.description.unwrap_or_else(|| existing.description.clone());
    let new_due_at = req.due_at.unwrap_or(existing.due_at);
    let new_remind_at = req.remind_at.unwrap_or(existing.remind_at);
    let new_archived = req
        .is_archived
        .map(|b| if b { 1 } else { 0 })
        .unwrap_or(existing.is_archived);

    let mut tx = state.pool.begin().await?;
    let res = sqlx::query(
        "UPDATE todos
         SET title = ?, description = ?, status = ?, priority = ?, due_at = ?, remind_at = ?, repeat_rule = ?, category_id = ?, group_id = ?, is_archived = ?, completed_at = ?, version = version + 1, updated_at = ?
         WHERE id = ? AND user_id = ? AND deleted_at IS NULL AND version = ?",
    )
    .bind(&new_title)
    .bind(&new_description)
    .bind(&new_status)
    .bind(new_priority)
    .bind(new_due_at)
    .bind(new_remind_at)
    .bind(&new_repeat_rule)
    .bind(&new_category_id)
    .bind(&new_group_id)
    .bind(new_archived)
    .bind(new_completed_at)
    .bind(now)
    .bind(&id)
    .bind(&auth_user.user_id)
    .bind(existing.version)
    .execute(&mut *tx)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::conflict("Todo was modified concurrently"));
    }

    if let Some(ref tag_ids) = req.tag_ids {
        sync_entity_tags(
            &mut tx,
            "todo_tags",
            "todo_id",
            &id,
            &auth_user.user_id,
            tag_ids,
        )
        .await?;
    }

    if let Some(ref note_ids) = req.linked_note_ids {
        sync_todo_linked_notes(&mut tx, &id, &auth_user.user_id, note_ids).await?;
    }

    if let Some(ref drive_ids) = req.linked_drive_item_ids {
        crate::routes::drive::sync_todo_linked_drive_items_tx(
            &mut tx,
            &id,
            &auth_user.user_id,
            drive_ids,
        )
        .await?;
    }

    refresh_todo_fts_tx(&mut tx, &auth_user.user_id, &id).await?;

    // Auto-spawn next recurring instance on first transition pending -> done
    let transitioned_to_done =
        existing.status == "pending" && new_status == "done" && existing.completed_at.is_none();
    if transitioned_to_done {
        if let Some(ref rule) = new_repeat_rule {
            let base_due = new_due_at.unwrap_or(now);
            if let Some(next_due) = compute_next_due_at(base_due, rule) {
                let next_remind = match (new_due_at, new_remind_at) {
                    (Some(d), Some(r)) => Some(next_due + (r - d)),
                    (None, Some(r)) => compute_next_due_at(r, rule),
                    _ => None,
                };

                let next_id = Uuid::new_v4().to_string();
                sqlx::query(
                    "INSERT INTO todos (id, user_id, title, description, status, priority, due_at, remind_at, repeat_rule, category_id, group_id, is_archived, version, completed_at, deleted_at, created_at, updated_at)
                     VALUES (?, ?, ?, ?, 'pending', ?, ?, ?, ?, ?, ?, 0, 1, NULL, NULL, ?, ?)",
                )
                .bind(&next_id)
                .bind(&auth_user.user_id)
                .bind(&new_title)
                .bind(&new_description)
                .bind(new_priority)
                .bind(next_due)
                .bind(next_remind)
                .bind(rule)
                .bind(&new_category_id)
                .bind(&new_group_id)
                .bind(now)
                .bind(now)
                .execute(&mut *tx)
                .await?;

                sqlx::query(
                    "INSERT INTO todo_tags (todo_id, tag_id)
                     SELECT ?, tag_id FROM todo_tags WHERE todo_id = ?",
                )
                .bind(&next_id)
                .bind(&id)
                .execute(&mut *tx)
                .await?;

                let linked_notes: Vec<(String,)> = sqlx::query_as(
                    "SELECT note_id FROM note_todo_links WHERE todo_id = ? AND link_type = 'todo_ref'",
                )
                .bind(&id)
                .fetch_all(&mut *tx)
                .await?;
                for (note_id,) in linked_notes {
                    sqlx::query(
                        "INSERT INTO note_todo_links (id, user_id, note_id, todo_id, link_type, created_at)
                         VALUES (?, ?, ?, ?, 'todo_ref', ?)",
                    )
                    .bind(Uuid::new_v4().to_string())
                    .bind(&auth_user.user_id)
                    .bind(note_id)
                    .bind(&next_id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await?;
                }

                sqlx::query(
                    "INSERT OR IGNORE INTO todo_drive_links (user_id, todo_id, drive_item_id, created_at)
                     SELECT user_id, ?, drive_item_id, ? FROM todo_drive_links WHERE todo_id = ?",
                )
                .bind(&next_id)
                .bind(now)
                .bind(&id)
                .execute(&mut *tx)
                .await?;

                // Clone steps with is_done reset to 0
                let prev_steps: Vec<(String, i64)> = sqlx::query_as(
                    "SELECT title, sort_order FROM todo_steps WHERE todo_id = ? ORDER BY sort_order ASC, created_at ASC",
                )
                .bind(&id)
                .fetch_all(&mut *tx)
                .await?;
                for (st_title, st_order) in prev_steps {
                    sqlx::query(
                        "INSERT INTO todo_steps (id, user_id, todo_id, title, is_done, sort_order, created_at, updated_at)
                         VALUES (?, ?, ?, ?, 0, ?, ?, ?)",
                    )
                    .bind(Uuid::new_v4().to_string())
                    .bind(&auth_user.user_id)
                    .bind(&next_id)
                    .bind(st_title)
                    .bind(st_order)
                    .bind(now)
                    .bind(now)
                    .execute(&mut *tx)
                    .await?;
                }

                refresh_todo_fts_tx(&mut tx, &auth_user.user_id, &next_id).await?;
            }
        }
    }

    tx.commit().await?;

    let dto = fetch_todo_dto(&state.pool, &auth_user.user_id, &id).await?;
    Ok(Json(dto))
}

#[utoipa::path(
    delete,
    path = "/api/v1/todos/{id}",
    params(("id" = String, Path, description = "Todo ID")),
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn delete_todo(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<OkResponse>> {
    let now = Utc::now().timestamp_millis();
    let mut tx = state.pool.begin().await?;
    let res = sqlx::query(
        "UPDATE todos SET deleted_at = ?, updated_at = ? WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(now)
    .bind(now)
    .bind(&id)
    .bind(&auth_user.user_id)
    .execute(&mut *tx)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::not_found("Todo not found"));
    }

    delete_fts_tx(&mut tx, "todo", &id).await?;
    tx.commit().await?;

    Ok(Json(OkResponse { ok: true }))
}

#[utoipa::path(
    post,
    path = "/api/v1/todos/{id}/steps",
    params(("id" = String, Path, description = "Todo ID")),
    request_body = CreateTodoStepRequest,
    responses((status = 201, body = TodoStepDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn create_step(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(todo_id): Path<String>,
    Json(req): Json<CreateTodoStepRequest>,
) -> AppResult<(StatusCode, Json<TodoStepDto>)> {
    let title = req.title.trim();
    if title.is_empty() {
        return Err(AppError::bad_request("Step title is required"));
    }

    let exists: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM todos WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(&todo_id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?;
    if exists.is_none() {
        return Err(AppError::not_found("Todo not found"));
    }

    let sort_order = match req.sort_order {
        Some(o) => o,
        None => {
            let (max_order,): (Option<i64>,) =
                sqlx::query_as("SELECT MAX(sort_order) FROM todo_steps WHERE todo_id = ?")
                    .bind(&todo_id)
                    .fetch_one(&state.pool)
                    .await?;
            max_order.map(|m| m + 1).unwrap_or(0)
        }
    };

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().timestamp_millis();

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO todo_steps (id, user_id, todo_id, title, is_done, sort_order, created_at, updated_at)
         VALUES (?, ?, ?, ?, 0, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .bind(&todo_id)
    .bind(title)
    .bind(sort_order)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE todos SET updated_at = ? WHERE id = ?")
        .bind(now)
        .bind(&todo_id)
        .execute(&mut *tx)
        .await?;

    refresh_todo_fts_tx(&mut tx, &auth_user.user_id, &todo_id).await?;
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(TodoStepDto {
            id,
            todo_id,
            title: title.to_string(),
            is_done: false,
            sort_order,
            created_at: now,
            updated_at: now,
        }),
    ))
}

#[utoipa::path(
    patch,
    path = "/api/v1/todos/{id}/steps/{step_id}",
    params(
        ("id" = String, Path, description = "Todo ID"),
        ("step_id" = String, Path, description = "Step ID")
    ),
    request_body = UpdateTodoStepRequest,
    responses((status = 200, body = TodoStepDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn update_step(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path((todo_id, step_id)): Path<(String, String)>,
    Json(req): Json<UpdateTodoStepRequest>,
) -> AppResult<Json<TodoStepDto>> {
    let existing: TodoStepRow = sqlx::query_as(
        "SELECT s.id, s.todo_id, s.title, s.is_done, s.sort_order, s.created_at, s.updated_at
         FROM todo_steps s
         JOIN todos t ON t.id = s.todo_id
         WHERE s.id = ? AND s.todo_id = ? AND s.user_id = ? AND t.deleted_at IS NULL",
    )
    .bind(&step_id)
    .bind(&todo_id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Todo step not found"))?;

    let new_title = match req.title {
        Some(t) => {
            let trimmed = t.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::bad_request("Step title cannot be empty"));
            }
            trimmed
        }
        None => existing.title,
    };

    let new_done = req
        .is_done
        .map(|b| if b { 1 } else { 0 })
        .unwrap_or(existing.is_done);
    let new_sort = req.sort_order.unwrap_or(existing.sort_order);
    let now = Utc::now().timestamp_millis();

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE todo_steps SET title = ?, is_done = ?, sort_order = ?, updated_at = ?
         WHERE id = ? AND todo_id = ? AND user_id = ?",
    )
    .bind(&new_title)
    .bind(new_done)
    .bind(new_sort)
    .bind(now)
    .bind(&step_id)
    .bind(&todo_id)
    .bind(&auth_user.user_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE todos SET updated_at = ? WHERE id = ?")
        .bind(now)
        .bind(&todo_id)
        .execute(&mut *tx)
        .await?;

    refresh_todo_fts_tx(&mut tx, &auth_user.user_id, &todo_id).await?;
    tx.commit().await?;

    Ok(Json(TodoStepDto {
        id: step_id,
        todo_id,
        title: new_title,
        is_done: new_done != 0,
        sort_order: new_sort,
        created_at: existing.created_at,
        updated_at: now,
    }))
}

#[utoipa::path(
    delete,
    path = "/api/v1/todos/{id}/steps/{step_id}",
    params(
        ("id" = String, Path, description = "Todo ID"),
        ("step_id" = String, Path, description = "Step ID")
    ),
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Todos"
)]
pub async fn delete_step(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path((todo_id, step_id)): Path<(String, String)>,
) -> AppResult<Json<OkResponse>> {
    let mut tx = state.pool.begin().await?;
    let res = sqlx::query(
        "DELETE FROM todo_steps WHERE id = ? AND todo_id = ? AND user_id = ?",
    )
    .bind(&step_id)
    .bind(&todo_id)
    .bind(&auth_user.user_id)
    .execute(&mut *tx)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::not_found("Todo step not found"));
    }

    refresh_todo_fts_tx(&mut tx, &auth_user.user_id, &todo_id).await?;
    tx.commit().await?;

    Ok(Json(OkResponse { ok: true }))
}
