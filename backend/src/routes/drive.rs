use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{Read, SeekFrom},
    path::{Path as StdPath, PathBuf},
    pin::Pin,
    task::{Context, Poll},
    time::{Duration, SystemTime},
};

use axum::{
    body::Body,
    extract::{Multipart, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::Response,
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, SqlitePool, Transaction};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufWriter};
use tokio_util::io::ReaderStream;
use utoipa::IntoParams;
use uuid::Uuid;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    models::{
        BatchIdsDriveRequest, BatchMoveDriveRequest, CreateDriveFolderRequest,
        DriveBreadcrumbDto, DriveFolderTreeNode, DriveItemDetailDto, DriveItemDto,
        DriveListResponse, DriveQuotaDto, DriveShareDto, LinkedNoteSummary, LinkedTodoSummary,
        OkResponse, UpdateDriveItemRequest,
    },
    search::{delete_fts_tx, upsert_fts_tx},
    state::AppState,
};

const MAX_TEXT_PREVIEW_BYTES: usize = 2 * 1024 * 1024;
pub(crate) const MAX_ZIP_FILES: usize = 500;
pub(crate) const MAX_ZIP_BYTES: i64 = 200 * 1024 * 1024;

#[derive(Debug, Deserialize, IntoParams)]
pub struct DriveListQuery {
    pub parent_id: Option<String>,
    /// all | image | document | media | archive
    pub category: Option<String>,
    pub q: Option<String>,
    /// name | size | updated_at
    pub sort: Option<String>,
    /// asc | desc
    pub order: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct DriveUploadQuery {
    pub parent_id: Option<String>,
    /// rename (default) | fail
    pub conflict_policy: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct DriveContentQuery {
    /// inline | attachment (default)
    pub disposition: Option<String>,
    /// text -> return UTF-8 text/plain up to 2 MB for safe preview
    pub preview: Option<String>,
}

#[derive(sqlx::FromRow, Clone)]
pub(crate) struct DriveItemRow {
    pub id: String,
    pub parent_id: Option<String>,
    pub item_type: String,
    pub name: String,
    #[allow(dead_code)]
    pub storage_path: Option<String>,
    pub mime_type: String,
    pub size: i64,
    pub sha256: String,
    pub deleted_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl DriveItemRow {
    pub(crate) fn into_dto(self, has_share: bool) -> DriveItemDto {
        DriveItemDto {
            id: self.id,
            parent_id: self.parent_id,
            item_type: self.item_type,
            name: self.name,
            mime_type: self.mime_type,
            size: self.size,
            sha256: self.sha256,
            has_share,
            deleted_at: self.deleted_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// Removes a temporary file automatically if dropped before `disarm()`.
struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(p) = self.path.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Stream wrapper that deletes a temporary file once the stream is dropped.
struct CleanupStream<S> {
    inner: S,
    cleanup_path: Option<PathBuf>,
}

impl<S: futures_core::Stream + Unpin> futures_core::Stream for CleanupStream<S> {
    type Item = S::Item;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.inner).poll_next(cx)
    }
}

impl<S> Drop for CleanupStream<S> {
    fn drop(&mut self) {
        if let Some(p) = self.cleanup_path.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

pub(crate) fn sanitize_drive_name(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    let base = StdPath::new(trimmed)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(trimmed);
    let cleaned: String = base
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | '\0' | '\r' | '\n') && !c.is_control())
        .collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return Err(AppError::bad_request("Invalid file or folder name"));
    }
    Ok(cleaned.chars().take(180).collect())
}

fn percent_encode_rfc5987(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.as_bytes() {
        let is_attr_char = b.is_ascii_alphanumeric()
            || matches!(
                *b,
                b'!' | b'#'
                    | b'$'
                    | b'&'
                    | b'+'
                    | b'-'
                    | b'.'
                    | b'^'
                    | b'_'
                    | b'`'
                    | b'|'
                    | b'~'
            );
        if is_attr_char {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

pub(crate) fn build_content_disposition(disposition: &str, filename: &str) -> String {
    let ascii_fallback: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' && c != ';' {
                c
            } else if c == ' ' {
                ' '
            } else {
                '_'
            }
        })
        .collect();
    let ascii_fallback = if ascii_fallback.trim().is_empty() {
        "download".to_string()
    } else {
        ascii_fallback
    };
    let encoded = percent_encode_rfc5987(filename);
    format!("{disposition}; filename=\"{ascii_fallback}\"; filename*=UTF-8''{encoded}")
}

pub(crate) fn is_safe_inline_mime(mime: &str) -> bool {
    let lower = mime.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "image/png"
            | "image/jpeg"
            | "image/gif"
            | "image/webp"
            | "image/avif"
            | "application/pdf"
    ) || lower.starts_with("video/")
        || lower.starts_with("audio/")
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ByteRange {
    pub start: u64,
    pub end: u64,
}

pub(crate) fn parse_single_range_header(header_val: &str, total_len: u64) -> Option<ByteRange> {
    if total_len == 0 {
        return None;
    }
    let val = header_val.trim();
    let spec = val.strip_prefix("bytes=")?;
    // Only support single-range requests; multi-range falls back or returns None
    if spec.contains(',') {
        return None;
    }
    let (start_str, end_str) = spec.split_once('-')?;
    let start_str = start_str.trim();
    let end_str = end_str.trim();

    if start_str.is_empty() {
        // Suffix range: bytes=-N
        let suffix: u64 = end_str.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let len = suffix.min(total_len);
        Some(ByteRange {
            start: total_len - len,
            end: total_len - 1,
        })
    } else {
        let start: u64 = start_str.parse().ok()?;
        if start >= total_len {
            return None;
        }
        let end = if end_str.is_empty() {
            total_len - 1
        } else {
            let parsed_end: u64 = end_str.parse().ok()?;
            if parsed_end < start {
                return None;
            }
            parsed_end.min(total_len - 1)
        };
        Some(ByteRange { start, end })
    }
}

pub(crate) async fn get_default_drive_quota_bytes(state: &AppState) -> AppResult<i64> {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT value FROM system_settings WHERE key = 'default_drive_quota_bytes'",
    )
    .fetch_optional(&state.pool)
    .await?;

    Ok(row
        .and_then(|(v,)| v.parse::<i64>().ok())
        .filter(|&v| v >= 0)
        .unwrap_or(state.config.default_drive_quota_bytes))
}

pub(crate) async fn get_user_effective_quota(
    state: &AppState,
    user_id: &str,
) -> AppResult<(i64, bool)> {
    let row: Option<(Option<i64>,)> =
        sqlx::query_as("SELECT storage_quota_bytes FROM users WHERE id = ?")
            .bind(user_id)
            .fetch_optional(&state.pool)
            .await?;

    if let Some((Some(custom),)) = row {
        return Ok((custom.max(0), true));
    }

    let default_quota = get_default_drive_quota_bytes(state).await?;
    Ok((default_quota, false))
}

pub(crate) async fn get_user_storage_usage(
    pool: &SqlitePool,
    user_id: &str,
) -> AppResult<(i64, i64, i64, i64)> {
    let (active_bytes, file_count): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(size), 0), COUNT(*)
         FROM drive_items
         WHERE user_id = ? AND item_type = 'file' AND deleted_at IS NULL",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await?;

    let (trash_bytes,): (i64,) = sqlx::query_as(
        "SELECT COALESCE(SUM(size), 0)
         FROM drive_items
         WHERE user_id = ? AND item_type = 'file' AND deleted_at IS NOT NULL",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await?;

    let (folder_count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*)
         FROM drive_items
         WHERE user_id = ? AND item_type = 'folder' AND deleted_at IS NULL",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await?;

    Ok((active_bytes, trash_bytes, file_count, folder_count))
}

async fn ensure_active_folder(
    pool: &SqlitePool,
    user_id: &str,
    folder_id: &str,
) -> AppResult<()> {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT item_type FROM drive_items WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(folder_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    match row {
        Some((t,)) if t == "folder" => Ok(()),
        Some(_) => Err(AppError::bad_request("Target parent is not a folder")),
        None => Err(AppError::not_found("Target folder not found")),
    }
}

async fn is_folder_or_descendant(
    pool: &SqlitePool,
    user_id: &str,
    source_id: &str,
    target_parent_id: &str,
) -> AppResult<bool> {
    if source_id == target_parent_id {
        return Ok(true);
    }
    let mut current = Some(target_parent_id.to_string());
    let mut visited = HashSet::new();
    while let Some(curr_id) = current {
        if !visited.insert(curr_id.clone()) {
            break;
        }
        if curr_id == source_id {
            return Ok(true);
        }
        let row: Option<(Option<String>,)> = sqlx::query_as(
            "SELECT parent_id FROM drive_items WHERE id = ? AND user_id = ?",
        )
        .bind(&curr_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?;
        current = row.and_then(|(p,)| p);
    }
    Ok(false)
}

async fn name_exists_in_parent_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    parent_id: Option<&str>,
    name: &str,
    exclude_id: Option<&str>,
) -> AppResult<bool> {
    let count: (i64,) = match (parent_id, exclude_id) {
        (Some(pid), Some(eid)) => {
            sqlx::query_as(
                "SELECT COUNT(*) FROM drive_items
                 WHERE user_id = ? AND parent_id = ? AND deleted_at IS NULL
                   AND LOWER(name) = LOWER(?) AND id != ?",
            )
            .bind(user_id)
            .bind(pid)
            .bind(name)
            .bind(eid)
            .fetch_one(&mut **tx)
            .await?
        }
        (Some(pid), None) => {
            sqlx::query_as(
                "SELECT COUNT(*) FROM drive_items
                 WHERE user_id = ? AND parent_id = ? AND deleted_at IS NULL
                   AND LOWER(name) = LOWER(?)",
            )
            .bind(user_id)
            .bind(pid)
            .bind(name)
            .fetch_one(&mut **tx)
            .await?
        }
        (None, Some(eid)) => {
            sqlx::query_as(
                "SELECT COUNT(*) FROM drive_items
                 WHERE user_id = ? AND parent_id IS NULL AND deleted_at IS NULL
                   AND LOWER(name) = LOWER(?) AND id != ?",
            )
            .bind(user_id)
            .bind(name)
            .bind(eid)
            .fetch_one(&mut **tx)
            .await?
        }
        (None, None) => {
            sqlx::query_as(
                "SELECT COUNT(*) FROM drive_items
                 WHERE user_id = ? AND parent_id IS NULL AND deleted_at IS NULL
                   AND LOWER(name) = LOWER(?)",
            )
            .bind(user_id)
            .bind(name)
            .fetch_one(&mut **tx)
            .await?
        }
    };
    Ok(count.0 > 0)
}

fn split_name_ext(name: &str, is_folder: bool) -> (String, String) {
    if is_folder {
        return (name.to_string(), String::new());
    }
    if let Some(idx) = name.rfind('.') {
        if idx > 0 && idx < name.len() - 1 {
            return (name[..idx].to_string(), name[idx..].to_string());
        }
    }
    (name.to_string(), String::new())
}

async fn resolve_unique_name_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    parent_id: Option<&str>,
    desired_name: &str,
    is_folder: bool,
    exclude_id: Option<&str>,
    auto_rename: bool,
) -> AppResult<String> {
    if !name_exists_in_parent_tx(tx, user_id, parent_id, desired_name, exclude_id).await? {
        return Ok(desired_name.to_string());
    }
    if !auto_rename {
        return Err(AppError::conflict(format!(
            "An item named '{}' already exists in this folder",
            desired_name
        )));
    }
    let (stem, ext) = split_name_ext(desired_name, is_folder);
    for idx in 1..=999 {
        let candidate = format!("{stem} ({idx}){ext}");
        if !name_exists_in_parent_tx(tx, user_id, parent_id, &candidate, exclude_id).await? {
            return Ok(candidate);
        }
    }
    Ok(format!("{stem}-{}{ext}", &Uuid::new_v4().to_string()[..8]))
}

pub(crate) async fn build_breadcrumbs(
    pool: &SqlitePool,
    user_id: &str,
    folder_id: Option<&str>,
) -> AppResult<Vec<DriveBreadcrumbDto>> {
    let mut crumbs = Vec::new();
    let mut current = folder_id.map(str::to_string);
    let mut visited = HashSet::new();

    while let Some(cid) = current {
        if !visited.insert(cid.clone()) {
            break;
        }
        let row: Option<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT id, name, parent_id FROM drive_items
             WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
        )
        .bind(&cid)
        .bind(user_id)
        .fetch_optional(pool)
        .await?;

        match row {
            Some((id, name, parent_id)) => {
                crumbs.push(DriveBreadcrumbDto { id, name });
                current = parent_id;
            }
            None => break,
        }
    }

    crumbs.reverse();
    Ok(crumbs)
}

pub(crate) async fn sync_drive_item_fts_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    item_id: &str,
    name: &str,
    item_type: &str,
    mime_type: &str,
) -> AppResult<()> {
    let ext = StdPath::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    let body = format!("{item_type} {ext} {mime_type}");
    upsert_fts_tx(tx, "drive", item_id, user_id, name, &body).await
}

async fn load_shared_item_ids(
    pool: &SqlitePool,
    user_id: &str,
    item_ids: &[String],
) -> AppResult<HashSet<String>> {
    let mut set = HashSet::new();
    if item_ids.is_empty() {
        return Ok(set);
    }
    let now = Utc::now().timestamp_millis();
    let placeholders = vec!["?"; item_ids.len()].join(", ");
    let sql = format!(
        "SELECT item_id FROM drive_shares
         WHERE user_id = ? AND item_id IN ({placeholders})
           AND (expires_at IS NULL OR expires_at > ?)"
    );
    let mut query = sqlx::query_as::<_, (String,)>(&sql).bind(user_id);
    for id in item_ids {
        query = query.bind(id);
    }
    query = query.bind(now);
    let rows = query.fetch_all(pool).await?;
    for (id,) in rows {
        set.insert(id);
    }
    Ok(set)
}

pub(crate) async fn stream_drive_file_response(
    state: &AppState,
    filename: &str,
    storage_path: &str,
    mime_type: &str,
    sha256: &str,
    req_headers: &HeaderMap,
    disposition_param: Option<&str>,
    preview_param: Option<&str>,
) -> AppResult<Response> {
    let full_path = state.config.drive_dir().join(storage_path);
    let meta = tokio::fs::metadata(&full_path)
        .await
        .map_err(|_| AppError::not_found("Drive file missing on disk"))?;
    let total_len = meta.len();

    let etag = if !sha256.is_empty() {
        format!("\"{}\"", &sha256[..sha256.len().min(32)])
    } else {
        format!("\"{total_len}\"")
    };

    // Text preview mode (safe text/plain, capped at 2 MB)
    if preview_param == Some("text") {
        let mut file = tokio::fs::File::open(&full_path)
            .await
            .map_err(|_| AppError::not_found("Drive file missing on disk"))?;
        let read_limit = (MAX_TEXT_PREVIEW_BYTES as u64).min(total_len) as usize;
        let mut buf = vec![0u8; read_limit];
        file.read_exact(&mut buf)
            .await
            .map_err(|e| AppError::internal(format!("Failed to read file for preview: {e}")))?;

        let text = String::from_utf8_lossy(&buf).into_owned();
        let truncated = total_len > MAX_TEXT_PREVIEW_BYTES as u64;
        let mut resp = Response::new(Body::from(text));
        *resp.status_mut() = StatusCode::OK;
        let headers = resp.headers_mut();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        );
        headers.insert(
            header::HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        );
        headers.insert(
            header::HeaderName::from_static("x-preview-truncated"),
            HeaderValue::from_static(if truncated { "true" } else { "false" }),
        );
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, max-age=300"),
        );
        return Ok(resp);
    }

    // Check If-None-Match when no Range is requested
    let has_range = req_headers.contains_key(header::RANGE);
    if !has_range {
        if let Some(inm) = req_headers
            .get(header::IF_NONE_MATCH)
            .and_then(|v| v.to_str().ok())
        {
            if inm.trim() == etag {
                let mut resp = Response::new(Body::empty());
                *resp.status_mut() = StatusCode::NOT_MODIFIED;
                if let Ok(val) = HeaderValue::from_str(&etag) {
                    resp.headers_mut().insert(header::ETAG, val);
                }
                return Ok(resp);
            }
        }
    }

    let want_inline = disposition_param == Some("inline") && is_safe_inline_mime(mime_type);
    let disp_type = if want_inline { "inline" } else { "attachment" };
    let disp_header = build_content_disposition(disp_type, filename);
    let effective_mime = if mime_type.is_empty() {
        "application/octet-stream"
    } else {
        mime_type
    };

    let mut file = tokio::fs::File::open(&full_path)
        .await
        .map_err(|_| AppError::not_found("Drive file missing on disk"))?;

    if let Some(range_val) = req_headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(br) = parse_single_range_header(range_val, total_len) {
            let chunk_len = br.end - br.start + 1;
            file.seek(SeekFrom::Start(br.start))
                .await
                .map_err(|e| AppError::internal(format!("Failed to seek file: {e}")))?;
            let limited = file.take(chunk_len);
            let stream = ReaderStream::with_capacity(limited, 64 * 1024);

            let mut resp = Response::new(Body::from_stream(stream));
            *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
            let headers = resp.headers_mut();
            if let Ok(v) = HeaderValue::from_str(effective_mime) {
                headers.insert(header::CONTENT_TYPE, v);
            }
            if let Ok(v) = HeaderValue::from_str(&disp_header) {
                headers.insert(header::CONTENT_DISPOSITION, v);
            }
            headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            if let Ok(v) = HeaderValue::from_str(&format!("bytes {}-{}/{}", br.start, br.end, total_len)) {
                headers.insert(header::CONTENT_RANGE, v);
            }
            if let Ok(v) = HeaderValue::from_str(&chunk_len.to_string()) {
                headers.insert(header::CONTENT_LENGTH, v);
            }
            if let Ok(v) = HeaderValue::from_str(&etag) {
                headers.insert(header::ETAG, v);
            }
            headers.insert(
                header::HeaderName::from_static("x-content-type-options"),
                HeaderValue::from_static("nosniff"),
            );
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=3600"),
            );
            return Ok(resp);
        } else {
            let mut resp = Response::new(Body::empty());
            *resp.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
            if let Ok(v) = HeaderValue::from_str(&format!("bytes */{total_len}")) {
                resp.headers_mut().insert(header::CONTENT_RANGE, v);
            }
            return Ok(resp);
        }
    }

    let stream = ReaderStream::with_capacity(file, 64 * 1024);
    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = StatusCode::OK;
    let headers = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(effective_mime) {
        headers.insert(header::CONTENT_TYPE, v);
    }
    if let Ok(v) = HeaderValue::from_str(&disp_header) {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(v) = HeaderValue::from_str(&total_len.to_string()) {
        headers.insert(header::CONTENT_LENGTH, v);
    }
    if let Ok(v) = HeaderValue::from_str(&etag) {
        headers.insert(header::ETAG, v);
    }
    headers.insert(
        header::HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );

    Ok(resp)
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/quota",
    responses((status = 200, body = DriveQuotaDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Drive"
)]
pub async fn get_drive_quota(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<DriveQuotaDto>> {
    let (active_bytes, trash_bytes, file_count, folder_count) =
        get_user_storage_usage(&state.pool, &auth_user.user_id).await?;
    let (quota_bytes, is_custom_quota) =
        get_user_effective_quota(&state, &auth_user.user_id).await?;

    Ok(Json(DriveQuotaDto {
        used_bytes: active_bytes + trash_bytes,
        active_bytes,
        trash_bytes,
        quota_bytes,
        is_custom_quota,
        file_count,
        folder_count,
        max_upload_bytes: state.config.max_drive_upload_bytes,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/items",
    params(DriveListQuery),
    responses((status = 200, body = DriveListResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Drive"
)]
pub async fn list_drive_items(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Query(query): Query<DriveListQuery>,
) -> AppResult<Json<DriveListResponse>> {
    let parent_id = query
        .parent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let category = query
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");
    let q = query.q.as_deref().map(str::trim).filter(|s| !s.is_empty());

    if let Some(pid) = parent_id {
        ensure_active_folder(&state.pool, &auth_user.user_id, pid).await?;
    }

    let breadcrumbs = if category.is_none() && q.is_none() {
        build_breadcrumbs(&state.pool, &auth_user.user_id, parent_id).await?
    } else {
        Vec::new()
    };

    let mut qb: sqlx::QueryBuilder<Sqlite> = sqlx::QueryBuilder::new(
        "SELECT id, parent_id, item_type, name, storage_path, mime_type, size, sha256, deleted_at, created_at, updated_at
         FROM drive_items WHERE user_id = ",
    );
    qb.push_bind(&auth_user.user_id);
    qb.push(" AND deleted_at IS NULL");

    if let Some(cat) = category {
        qb.push(" AND item_type = 'file'");
        match cat {
            "image" => {
                qb.push(" AND mime_type LIKE 'image/%'");
            }
            "media" => {
                qb.push(" AND (mime_type LIKE 'video/%' OR mime_type LIKE 'audio/%')");
            }
            "document" => {
                qb.push(
                    " AND (mime_type = 'application/pdf'
                           OR mime_type LIKE 'text/%'
                           OR mime_type LIKE '%document%'
                           OR mime_type LIKE '%spreadsheet%'
                           OR mime_type LIKE '%presentation%'
                           OR mime_type IN ('application/msword', 'application/vnd.ms-excel', 'application/vnd.ms-powerpoint', 'application/json', 'application/xml')
                           OR LOWER(name) LIKE '%.md'
                           OR LOWER(name) LIKE '%.txt'
                           OR LOWER(name) LIKE '%.pdf'
                           OR LOWER(name) LIKE '%.doc%'
                           OR LOWER(name) LIKE '%.xls%'
                           OR LOWER(name) LIKE '%.ppt%')",
                );
            }
            "archive" => {
                qb.push(
                    " AND (mime_type LIKE '%zip%' OR mime_type LIKE '%tar%' OR mime_type LIKE '%gzip%' OR mime_type LIKE '%7z%' OR mime_type LIKE '%rar%'
                           OR LOWER(name) LIKE '%.zip' OR LOWER(name) LIKE '%.tar%' OR LOWER(name) LIKE '%.gz' OR LOWER(name) LIKE '%.7z' OR LOWER(name) LIKE '%.rar')",
                );
            }
            _ => {}
        }
    } else if let Some(keyword) = q {
        let like = format!("%{keyword}%");
        qb.push(" AND name LIKE ");
        qb.push_bind(like);
    } else if let Some(pid) = parent_id {
        qb.push(" AND parent_id = ");
        qb.push_bind(pid);
    } else {
        qb.push(" AND parent_id IS NULL");
    }

    let order_dir = match query.order.as_deref() {
        Some("asc") => "ASC",
        Some("desc") => "DESC",
        _ => match query.sort.as_deref() {
            Some("name") | None => "ASC",
            _ => "DESC",
        },
    };

    let order_col = match query.sort.as_deref() {
        Some("size") => format!("size {order_dir}, name COLLATE NOCASE ASC"),
        Some("updated_at") => format!("updated_at {order_dir}, name COLLATE NOCASE ASC"),
        _ => format!("name COLLATE NOCASE {order_dir}"),
    };

    qb.push(format!(
        " ORDER BY CASE WHEN item_type = 'folder' THEN 0 ELSE 1 END ASC, {order_col}"
    ));

    let rows: Vec<DriveItemRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    let ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let shared_ids = load_shared_item_ids(&state.pool, &auth_user.user_id, &ids).await?;

    let items = rows
        .into_iter()
        .map(|r| {
            let has_share = shared_ids.contains(&r.id);
            r.into_dto(has_share)
        })
        .collect();

    Ok(Json(DriveListResponse {
        parent_id: parent_id.map(str::to_string),
        breadcrumbs,
        items,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/folders/tree",
    responses((status = 200, body = Vec<DriveFolderTreeNode>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Drive"
)]
pub async fn get_drive_folder_tree(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<Vec<DriveFolderTreeNode>>> {
    let rows: Vec<(String, Option<String>, String, i64, i64)> = sqlx::query_as(
        "SELECT id, parent_id, name, created_at, updated_at
         FROM drive_items
         WHERE user_id = ? AND item_type = 'folder' AND deleted_at IS NULL
         ORDER BY name COLLATE NOCASE ASC",
    )
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|(id, parent_id, name, created_at, updated_at)| DriveFolderTreeNode {
                id,
                parent_id,
                name,
                created_at,
                updated_at,
            })
            .collect(),
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/folders",
    request_body = CreateDriveFolderRequest,
    responses((status = 201, body = DriveItemDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Drive"
)]
pub async fn create_drive_folder(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<CreateDriveFolderRequest>,
) -> AppResult<(StatusCode, Json<DriveItemDto>)> {
    let name = sanitize_drive_name(&req.name)?;
    let parent_id = req
        .parent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(pid) = parent_id {
        ensure_active_folder(&state.pool, &auth_user.user_id, pid).await?;
    }

    let mut tx = state.pool.begin().await?;
    let final_name = resolve_unique_name_tx(
        &mut tx,
        &auth_user.user_id,
        parent_id,
        &name,
        true,
        None,
        false,
    )
    .await?;

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().timestamp_millis();

    sqlx::query(
        "INSERT INTO drive_items (id, user_id, parent_id, item_type, name, storage_path, mime_type, size, sha256, deleted_at, deleted_root_id, created_at, updated_at)
         VALUES (?, ?, ?, 'folder', ?, NULL, '', 0, '', NULL, NULL, ?, ?)",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .bind(parent_id)
    .bind(&final_name)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    sync_drive_item_fts_tx(&mut tx, &auth_user.user_id, &id, &final_name, "folder", "").await?;
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(DriveItemDto {
            id,
            parent_id: parent_id.map(str::to_string),
            item_type: "folder".to_string(),
            name: final_name,
            mime_type: String::new(),
            size: 0,
            sha256: String::new(),
            has_share: false,
            deleted_at: None,
            created_at: now,
            updated_at: now,
        }),
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/files",
    params(DriveUploadQuery),
    responses((status = 201, body = Vec<DriveItemDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Drive"
)]
pub async fn upload_drive_files(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Query(query): Query<DriveUploadQuery>,
    mut multipart: Multipart,
) -> AppResult<(StatusCode, Json<Vec<DriveItemDto>>)> {
    let mut parent_id = query
        .parent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut conflict_policy = query
        .conflict_policy
        .unwrap_or_else(|| "rename".to_string());

    let (quota_bytes, _) = get_user_effective_quota(&state, &auth_user.user_id).await?;
    let (active_bytes, trash_bytes, _, _) =
        get_user_storage_usage(&state.pool, &auth_user.user_id).await?;
    let mut current_used = active_bytes + trash_bytes;

    let user_dir = state.config.drive_dir().join(&auth_user.user_id);
    tokio::fs::create_dir_all(&user_dir)
        .await
        .map_err(|e| AppError::internal(format!("Failed to create user drive dir: {e}")))?;

    let mut created_items: Vec<DriveItemDto> = Vec::new();
    let mut validated_parent = false;

    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::bad_request(format!("Invalid multipart payload: {e}")))?
    {
        let field_name = field.name().unwrap_or("").to_string();
        if field_name == "parent_id" {
            let val = field
                .text()
                .await
                .map_err(|e| AppError::bad_request(format!("Invalid parent_id field: {e}")))?;
            let trimmed = val.trim();
            parent_id = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            };
            validated_parent = false;
            continue;
        }
        if field_name == "conflict_policy" {
            let val = field
                .text()
                .await
                .map_err(|e| AppError::bad_request(format!("Invalid conflict_policy: {e}")))?;
            if !val.trim().is_empty() {
                conflict_policy = val.trim().to_string();
            }
            continue;
        }
        if field_name != "file" && field_name != "files" {
            continue;
        }

        if !validated_parent {
            if let Some(ref pid) = parent_id {
                ensure_active_folder(&state.pool, &auth_user.user_id, pid).await?;
            }
            validated_parent = true;
        }

        let original_name =
            sanitize_drive_name(field.file_name().unwrap_or("upload.bin"))?;
        let guessed_mime = mime_guess::from_path(&original_name)
            .first_or_octet_stream()
            .essence_str()
            .to_string();
        let content_type = field
            .content_type()
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty() && s != "application/octet-stream")
            .unwrap_or(guessed_mime);

        let id = Uuid::new_v4().to_string();
        let ext = StdPath::new(&original_name)
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| {
                !e.is_empty() && e.len() <= 16 && e.chars().all(|c| c.is_ascii_alphanumeric())
            })
            .map(|e| format!(".{}", e.to_ascii_lowercase()))
            .unwrap_or_default();

        let tmp_path = user_dir.join(format!(".tmp_{id}"));
        let mut tmp_guard = TempFileGuard::new(tmp_path.clone());

        let file = tokio::fs::File::create(&tmp_path)
            .await
            .map_err(|e| AppError::internal(format!("Failed to create temp upload file: {e}")))?;
        let mut writer = BufWriter::with_capacity(64 * 1024, file);
        let mut hasher = Sha256::new();
        let mut written: u64 = 0;

        while let Some(chunk) = field
            .chunk()
            .await
            .map_err(|e| AppError::bad_request(format!("Failed while reading upload stream: {e}")))?
        {
            written += chunk.len() as u64;
            if written > state.config.max_drive_upload_bytes as u64 {
                return Err(AppError::PayloadTooLarge(format!(
                    "File exceeds maximum allowed size ({} MB)",
                    state.config.max_drive_upload_bytes / (1024 * 1024)
                )));
            }
            if quota_bytes > 0 && current_used + (written as i64) > quota_bytes {
                return Err(AppError::PayloadTooLarge(
                    "Storage quota exceeded. Please free up space or empty trash.".to_string(),
                ));
            }
            hasher.update(&chunk);
            writer
                .write_all(&chunk)
                .await
                .map_err(|e| AppError::internal(format!("Failed to write upload chunk: {e}")))?;
        }

        writer
            .flush()
            .await
            .map_err(|e| AppError::internal(format!("Failed to flush uploaded file: {e}")))?;
        drop(writer);

        let sha256 = hex::encode(hasher.finalize());
        let relative_path = format!("{}/{}{}", auth_user.user_id, id, ext);
        let final_path = state.config.drive_dir().join(&relative_path);

        tokio::fs::rename(&tmp_path, &final_path)
            .await
            .map_err(|e| AppError::internal(format!("Failed to finalize upload file: {e}")))?;
        tmp_guard.disarm();

        let auto_rename = conflict_policy != "fail";
        let now = Utc::now().timestamp_millis();
        let size = written as i64;

        let mut tx = state.pool.begin().await?;
        let resolved_name = match resolve_unique_name_tx(
            &mut tx,
            &auth_user.user_id,
            parent_id.as_deref(),
            &original_name,
            false,
            None,
            auto_rename,
        )
        .await
        {
            Ok(n) => n,
            Err(e) => {
                let _ = tokio::fs::remove_file(&final_path).await;
                return Err(e);
            }
        };

        if let Err(e) = sqlx::query(
            "INSERT INTO drive_items (id, user_id, parent_id, item_type, name, storage_path, mime_type, size, sha256, deleted_at, deleted_root_id, created_at, updated_at)
             VALUES (?, ?, ?, 'file', ?, ?, ?, ?, ?, NULL, NULL, ?, ?)",
        )
        .bind(&id)
        .bind(&auth_user.user_id)
        .bind(&parent_id)
        .bind(&resolved_name)
        .bind(&relative_path)
        .bind(&content_type)
        .bind(size)
        .bind(&sha256)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await
        {
            let _ = tokio::fs::remove_file(&final_path).await;
            return Err(e.into());
        }

        sync_drive_item_fts_tx(
            &mut tx,
            &auth_user.user_id,
            &id,
            &resolved_name,
            "file",
            &content_type,
        )
        .await?;
        tx.commit().await?;

        current_used += size;

        created_items.push(DriveItemDto {
            id,
            parent_id: parent_id.clone(),
            item_type: "file".to_string(),
            name: resolved_name,
            mime_type: content_type,
            size,
            sha256,
            has_share: false,
            deleted_at: None,
            created_at: now,
            updated_at: now,
        });
    }

    if created_items.is_empty() {
        return Err(AppError::bad_request(
            "Missing 'file' field in multipart upload",
        ));
    }

    Ok((StatusCode::CREATED, Json(created_items)))
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/items/{id}",
    params(("id" = String, Path, description = "Drive item ID")),
    responses((status = 200, body = DriveItemDetailDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Drive"
)]
pub async fn get_drive_item_detail(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<DriveItemDetailDto>> {
    let row: DriveItemRow = sqlx::query_as(
        "SELECT id, parent_id, item_type, name, storage_path, mime_type, size, sha256, deleted_at, created_at, updated_at
         FROM drive_items WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Drive item not found"))?;

    let breadcrumbs =
        build_breadcrumbs(&state.pool, &auth_user.user_id, row.parent_id.as_deref()).await?;

    let share_row: Option<(String, String, Option<String>, Option<i64>, i64, i64, i64)> =
        sqlx::query_as(
            "SELECT id, share_token, password_hash, expires_at, download_count, created_at, updated_at
             FROM drive_shares WHERE item_id = ? AND user_id = ?",
        )
        .bind(&id)
        .bind(&auth_user.user_id)
        .fetch_optional(&state.pool)
        .await?;

    let share = share_row.map(
        |(sid, share_token, password_hash, expires_at, download_count, created_at, updated_at)| {
            DriveShareDto {
                id: sid,
                item_id: row.id.clone(),
                item_name: row.name.clone(),
                item_type: row.item_type.clone(),
                item_size: row.size,
                item_mime_type: row.mime_type.clone(),
                share_token,
                has_password: password_hash.is_some(),
                expires_at,
                download_count,
                created_at,
                updated_at,
            }
        },
    );

    let linked_notes_rows: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT n.id, n.title, n.updated_at
         FROM note_drive_links l
         JOIN notes n ON n.id = l.note_id
         WHERE l.drive_item_id = ? AND n.user_id = ? AND n.deleted_at IS NULL
         ORDER BY n.updated_at DESC",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    let linked_todos_rows: Vec<(String, String, String, i64, Option<i64>)> = sqlx::query_as(
        "SELECT t.id, t.title, t.status, t.priority, t.due_at
         FROM todo_drive_links l
         JOIN todos t ON t.id = l.todo_id
         WHERE l.drive_item_id = ? AND t.user_id = ? AND t.deleted_at IS NULL
         ORDER BY CASE WHEN t.status = 'pending' THEN 0 ELSE 1 END ASC, t.updated_at DESC",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    let now = Utc::now().timestamp_millis();
    let has_share = share
        .as_ref()
        .map(|s| s.expires_at.map(|e| e > now).unwrap_or(true))
        .unwrap_or(false);

    Ok(Json(DriveItemDetailDto {
        item: row.into_dto(has_share),
        breadcrumbs,
        share,
        linked_notes: linked_notes_rows
            .into_iter()
            .map(|(nid, title, updated_at)| LinkedNoteSummary {
                id: nid,
                title: if title.is_empty() {
                    "无标题笔记".to_string()
                } else {
                    title
                },
                updated_at,
            })
            .collect(),
        linked_todos: linked_todos_rows
            .into_iter()
            .map(|(tid, title, status, priority, due_at)| LinkedTodoSummary {
                id: tid,
                title,
                status,
                priority,
                due_at,
            })
            .collect(),
    }))
}

#[utoipa::path(
    patch,
    path = "/api/v1/drive/items/{id}",
    params(("id" = String, Path, description = "Drive item ID")),
    request_body = UpdateDriveItemRequest,
    responses((status = 200, body = DriveItemDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Drive"
)]
pub async fn update_drive_item(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateDriveItemRequest>,
) -> AppResult<Json<DriveItemDto>> {
    let existing: DriveItemRow = sqlx::query_as(
        "SELECT id, parent_id, item_type, name, storage_path, mime_type, size, sha256, deleted_at, created_at, updated_at
         FROM drive_items WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Drive item not found"))?;

    let desired_name = match req.name {
        Some(n) => sanitize_drive_name(&n)?,
        None => existing.name.clone(),
    };

    let target_parent_id: Option<String> = match req.parent_id {
        Some(opt) => opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        None => existing.parent_id.clone(),
    };

    if let Some(ref pid) = target_parent_id {
        ensure_active_folder(&state.pool, &auth_user.user_id, pid).await?;
        if existing.item_type == "folder"
            && is_folder_or_descendant(&state.pool, &auth_user.user_id, &existing.id, pid).await?
        {
            return Err(AppError::bad_request(
                "Cannot move a folder into itself or its descendant",
            ));
        }
    }

    let auto_rename = req.conflict_policy.as_deref() == Some("rename");
    let now = Utc::now().timestamp_millis();

    let mut tx = state.pool.begin().await?;
    let final_name = resolve_unique_name_tx(
        &mut tx,
        &auth_user.user_id,
        target_parent_id.as_deref(),
        &desired_name,
        existing.item_type == "folder",
        Some(&existing.id),
        auto_rename,
    )
    .await?;

    sqlx::query(
        "UPDATE drive_items SET name = ?, parent_id = ?, updated_at = ? WHERE id = ? AND user_id = ?",
    )
    .bind(&final_name)
    .bind(&target_parent_id)
    .bind(now)
    .bind(&id)
    .bind(&auth_user.user_id)
    .execute(&mut *tx)
    .await?;

    sync_drive_item_fts_tx(
        &mut tx,
        &auth_user.user_id,
        &id,
        &final_name,
        &existing.item_type,
        &existing.mime_type,
    )
    .await?;
    tx.commit().await?;

    let shared = load_shared_item_ids(&state.pool, &auth_user.user_id, &[id.clone()]).await?;

    Ok(Json(DriveItemDto {
        id,
        parent_id: target_parent_id,
        item_type: existing.item_type,
        name: final_name,
        mime_type: existing.mime_type,
        size: existing.size,
        sha256: existing.sha256,
        has_share: shared.contains(&existing.id),
        deleted_at: None,
        created_at: existing.created_at,
        updated_at: now,
    }))
}

async fn collect_active_descendants_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    root_id: &str,
) -> AppResult<Vec<String>> {
    let mut descendants = Vec::new();
    let mut queue = VecDeque::new();
    queue.push_back(root_id.to_string());

    while let Some(curr) = queue.pop_front() {
        let children: Vec<(String, String)> = sqlx::query_as(
            "SELECT id, item_type FROM drive_items
             WHERE user_id = ? AND parent_id = ? AND deleted_at IS NULL",
        )
        .bind(user_id)
        .bind(&curr)
        .fetch_all(&mut **tx)
        .await?;

        for (cid, ctype) in children {
            descendants.push(cid.clone());
            if ctype == "folder" {
                queue.push_back(cid);
            }
        }
    }

    Ok(descendants)
}

pub(crate) async fn soft_delete_drive_item_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    item_id: &str,
    now: i64,
) -> AppResult<bool> {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT item_type FROM drive_items WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(item_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?;

    let Some((item_type,)) = row else {
        return Ok(false);
    };

    let descendants = if item_type == "folder" {
        collect_active_descendants_tx(tx, user_id, item_id).await?
    } else {
        Vec::new()
    };

    // Mark root item as top-level trash entry
    sqlx::query(
        "UPDATE drive_items SET deleted_at = ?, deleted_root_id = NULL, updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(now)
    .bind(now)
    .bind(item_id)
    .bind(user_id)
    .execute(&mut **tx)
    .await?;

    // Mark descendants with deleted_root_id = item_id
    for desc_id in &descendants {
        sqlx::query(
            "UPDATE drive_items SET deleted_at = ?, deleted_root_id = ?, updated_at = ?
             WHERE id = ? AND user_id = ?",
        )
        .bind(now)
        .bind(item_id)
        .bind(now)
        .bind(desc_id)
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    }

    // Revoke shares and remove FTS entries for root + descendants
    let mut all_ids = Vec::with_capacity(descendants.len() + 1);
    all_ids.push(item_id.to_string());
    all_ids.extend(descendants);

    for aid in &all_ids {
        sqlx::query("DELETE FROM drive_shares WHERE item_id = ? AND user_id = ?")
            .bind(aid)
            .bind(user_id)
            .execute(&mut **tx)
            .await?;
        delete_fts_tx(tx, "drive", aid).await?;
    }

    Ok(true)
}

#[utoipa::path(
    delete,
    path = "/api/v1/drive/items/{id}",
    params(("id" = String, Path, description = "Drive item ID")),
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Drive"
)]
pub async fn delete_drive_item(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<OkResponse>> {
    let now = Utc::now().timestamp_millis();
    let mut tx = state.pool.begin().await?;
    let deleted = soft_delete_drive_item_tx(&mut tx, &auth_user.user_id, &id, now).await?;
    if !deleted {
        return Err(AppError::not_found("Drive item not found"));
    }
    tx.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/files/{id}/content",
    params(
        ("id" = String, Path, description = "Drive file ID"),
        DriveContentQuery
    ),
    responses((status = 200, description = "Drive file stream (supports Range 206)")),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Drive"
)]
pub async fn get_drive_file_content(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Query(query): Query<DriveContentQuery>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let row: Option<(String, String, Option<String>, String, String)> = sqlx::query_as(
        "SELECT item_type, name, storage_path, mime_type, sha256
         FROM drive_items WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(&id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?;

    let (item_type, name, storage_path, mime_type, sha256) =
        row.ok_or_else(|| AppError::not_found("Drive file not found"))?;
    if item_type != "file" {
        return Err(AppError::bad_request("Cannot stream content of a folder"));
    }
    let storage_path =
        storage_path.ok_or_else(|| AppError::not_found("Drive file storage missing"))?;

    stream_drive_file_response(
        &state,
        &name,
        &storage_path,
        &mime_type,
        &sha256,
        &headers,
        query.disposition.as_deref(),
        query.preview.as_deref(),
    )
    .await
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/items/batch/move",
    request_body = BatchMoveDriveRequest,
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Drive"
)]
pub async fn batch_move_drive_items(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<BatchMoveDriveRequest>,
) -> AppResult<Json<OkResponse>> {
    if req.ids.is_empty() {
        return Ok(Json(OkResponse { ok: true }));
    }
    let target_parent_id = req
        .target_parent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if let Some(ref pid) = target_parent_id {
        ensure_active_folder(&state.pool, &auth_user.user_id, pid).await?;
    }

    let auto_rename = req.conflict_policy.as_deref().unwrap_or("rename") == "rename";
    let now = Utc::now().timestamp_millis();

    let mut tx = state.pool.begin().await?;
    for raw_id in &req.ids {
        let id = raw_id.trim();
        if id.is_empty() {
            continue;
        }
        let row: Option<(String, String, String)> = sqlx::query_as(
            "SELECT item_type, name, mime_type FROM drive_items
             WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(&auth_user.user_id)
        .fetch_optional(&mut *tx)
        .await?;

        let Some((item_type, name, mime_type)) = row else {
            continue;
        };

        if let Some(ref pid) = target_parent_id {
            if item_type == "folder"
                && is_folder_or_descendant(&state.pool, &auth_user.user_id, id, pid).await?
            {
                return Err(AppError::bad_request(
                    "Cannot move a folder into itself or its descendant",
                ));
            }
        }

        let final_name = resolve_unique_name_tx(
            &mut tx,
            &auth_user.user_id,
            target_parent_id.as_deref(),
            &name,
            item_type == "folder",
            Some(id),
            auto_rename,
        )
        .await?;

        sqlx::query(
            "UPDATE drive_items SET parent_id = ?, name = ?, updated_at = ? WHERE id = ? AND user_id = ?",
        )
        .bind(&target_parent_id)
        .bind(&final_name)
        .bind(now)
        .bind(id)
        .bind(&auth_user.user_id)
        .execute(&mut *tx)
        .await?;

        sync_drive_item_fts_tx(&mut tx, &auth_user.user_id, id, &final_name, &item_type, &mime_type)
            .await?;
    }
    tx.commit().await?;

    Ok(Json(OkResponse { ok: true }))
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/items/batch/delete",
    request_body = BatchIdsDriveRequest,
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Drive"
)]
pub async fn batch_delete_drive_items(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<BatchIdsDriveRequest>,
) -> AppResult<Json<OkResponse>> {
    if req.ids.is_empty() {
        return Ok(Json(OkResponse { ok: true }));
    }
    let now = Utc::now().timestamp_millis();
    let mut tx = state.pool.begin().await?;
    for id in &req.ids {
        let trimmed = id.trim();
        if !trimmed.is_empty() {
            let _ = soft_delete_drive_item_tx(&mut tx, &auth_user.user_id, trimmed, now).await?;
        }
    }
    tx.commit().await?;
    Ok(Json(OkResponse { ok: true }))
}

pub(crate) async fn collect_zip_entries(
    pool: &SqlitePool,
    user_id: &str,
    root_ids: &[String],
) -> AppResult<Vec<(String, String, i64)>> {
    // Returns Vec<(zip_entry_path, storage_path, size)>
    let mut entries: Vec<(String, String, i64)> = Vec::new();
    let mut total_bytes: i64 = 0;
    let mut used_paths: HashSet<String> = HashSet::new();

    let mut queue: VecDeque<(String, String)> = VecDeque::new(); // (item_id, prefix_path)

    for id in root_ids {
        let row: Option<(String, String, Option<String>, i64)> = sqlx::query_as(
            "SELECT item_type, name, storage_path, size FROM drive_items
             WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?;

        let Some((item_type, name, storage_path, size)) = row else {
            continue;
        };

        if item_type == "file" {
            if let Some(sp) = storage_path {
                total_bytes += size;
                if entries.len() + 1 > MAX_ZIP_FILES || total_bytes > MAX_ZIP_BYTES {
                    return Err(AppError::PayloadTooLarge(
                        "Selected files exceed batch ZIP download limit (200 MB / 500 files)"
                            .to_string(),
                    ));
                }
                let unique_name = dedup_zip_path(&mut used_paths, &name);
                entries.push((unique_name, sp, size));
            }
        } else {
            queue.push_back((id.clone(), name));
        }
    }

    while let Some((folder_id, prefix)) = queue.pop_front() {
        let children: Vec<(String, String, String, Option<String>, i64)> = sqlx::query_as(
            "SELECT id, item_type, name, storage_path, size FROM drive_items
             WHERE user_id = ? AND parent_id = ? AND deleted_at IS NULL
             ORDER BY item_type ASC, name COLLATE NOCASE ASC",
        )
        .bind(user_id)
        .bind(&folder_id)
        .fetch_all(pool)
        .await?;

        for (cid, ctype, cname, sp, size) in children {
            let rel = if prefix.is_empty() {
                cname
            } else {
                format!("{prefix}/{cname}")
            };
            if ctype == "folder" {
                queue.push_back((cid, rel));
            } else if let Some(storage_path) = sp {
                total_bytes += size;
                if entries.len() + 1 > MAX_ZIP_FILES || total_bytes > MAX_ZIP_BYTES {
                    return Err(AppError::PayloadTooLarge(
                        "Selected files exceed batch ZIP download limit (200 MB / 500 files)"
                            .to_string(),
                    ));
                }
                let unique_rel = dedup_zip_path(&mut used_paths, &rel);
                entries.push((unique_rel, storage_path, size));
            }
        }
    }

    Ok(entries)
}

fn dedup_zip_path(used: &mut HashSet<String>, path: &str) -> String {
    if used.insert(path.to_string()) {
        return path.to_string();
    }
    let (stem, ext) = split_name_ext(path, false);
    for idx in 1..=999 {
        let cand = format!("{stem} ({idx}){ext}");
        if used.insert(cand.clone()) {
            return cand;
        }
    }
    path.to_string()
}

pub(crate) async fn build_and_stream_zip_response(
    state: &AppState,
    entries: Vec<(String, String, i64)>,
    zip_filename: &str,
) -> AppResult<Response> {
    if entries.is_empty() {
        return Err(AppError::bad_request("No files to download"));
    }

    let drive_dir = state.config.drive_dir();
    let tmp_zip_path = drive_dir.join(format!(".tmp_zip_{}.zip", Uuid::new_v4()));
    let tmp_zip_for_blocking = tmp_zip_path.clone();

    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let out_file = std::fs::File::create(&tmp_zip_for_blocking)
            .map_err(|e| format!("Failed to create temp zip: {e}"))?;
        let mut zip = ZipWriter::new(out_file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

        let mut buf = vec![0u8; 64 * 1024];
        for (entry_path, storage_path, _) in entries {
            let full_src = drive_dir.join(&storage_path);
            let Ok(mut src) = std::fs::File::open(&full_src) else {
                continue;
            };
            zip.start_file(&entry_path, options)
                .map_err(|e| format!("Zip start_file failed: {e}"))?;
            loop {
                let n = src
                    .read(&mut buf)
                    .map_err(|e| format!("Zip read source failed: {e}"))?;
                if n == 0 {
                    break;
                }
                std::io::Write::write_all(&mut zip, &buf[..n])
                    .map_err(|e| format!("Zip write failed: {e}"))?;
            }
        }
        zip.finish()
            .map_err(|e| format!("Zip finish failed: {e}"))?;
        Ok(())
    })
    .await
    .map_err(|e| AppError::internal(format!("Zip task join error: {e}")))?
    .map_err(|e| {
        let _ = std::fs::remove_file(&tmp_zip_path);
        AppError::internal(e)
    })?;

    let meta = tokio::fs::metadata(&tmp_zip_path)
        .await
        .map_err(|e| AppError::internal(format!("Failed to stat temp zip: {e}")))?;
    let file = tokio::fs::File::open(&tmp_zip_path)
        .await
        .map_err(|e| AppError::internal(format!("Failed to open temp zip: {e}")))?;

    let reader_stream = ReaderStream::with_capacity(file, 64 * 1024);
    let stream = CleanupStream {
        inner: reader_stream,
        cleanup_path: Some(tmp_zip_path),
    };

    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = StatusCode::OK;
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    if let Ok(v) = HeaderValue::from_str(&build_content_disposition("attachment", zip_filename)) {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }
    if let Ok(v) = HeaderValue::from_str(&meta.len().to_string()) {
        headers.insert(header::CONTENT_LENGTH, v);
    }
    headers.insert(
        header::HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    Ok(resp)
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/items/batch/download",
    request_body = BatchIdsDriveRequest,
    responses((status = 200, description = "ZIP archive stream")),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "Drive"
)]
pub async fn batch_download_drive_items(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Json(req): Json<BatchIdsDriveRequest>,
) -> AppResult<Response> {
    if req.ids.is_empty() {
        return Err(AppError::bad_request("No items selected"));
    }
    let entries = collect_zip_entries(&state.pool, &auth_user.user_id, &req.ids).await?;
    let filename = format!("drive-download-{}.zip", Utc::now().format("%Y%m%d-%H%M%S"));
    build_and_stream_zip_response(&state, entries, &filename).await
}

// ==================== Trash & Scheduler Helpers ====================

pub(crate) async fn restore_drive_item_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    item_id: &str,
) -> AppResult<()> {
    let row: Option<(Option<String>, String, String, String)> = sqlx::query_as(
        "SELECT parent_id, item_type, name, mime_type FROM drive_items
         WHERE id = ? AND user_id = ? AND deleted_at IS NOT NULL AND deleted_root_id IS NULL",
    )
    .bind(item_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?;

    let (orig_parent, item_type, orig_name, mime_type) =
        row.ok_or_else(|| AppError::not_found("Drive item not in trash"))?;

    // Check if original parent is still active; if not, restore to root
    let target_parent: Option<String> = if let Some(pid) = orig_parent {
        let parent_active: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM drive_items
             WHERE id = ? AND user_id = ? AND item_type = 'folder' AND deleted_at IS NULL",
        )
        .bind(&pid)
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await?;
        parent_active.map(|(id,)| id)
    } else {
        None
    };

    let restored_name = resolve_unique_name_tx(
        tx,
        user_id,
        target_parent.as_deref(),
        &orig_name,
        item_type == "folder",
        Some(item_id),
        true,
    )
    .await?;

    let now = Utc::now().timestamp_millis();

    sqlx::query(
        "UPDATE drive_items
         SET parent_id = ?, name = ?, deleted_at = NULL, deleted_root_id = NULL, updated_at = ?
         WHERE id = ? AND user_id = ?",
    )
    .bind(&target_parent)
    .bind(&restored_name)
    .bind(now)
    .bind(item_id)
    .bind(user_id)
    .execute(&mut **tx)
    .await?;

    sync_drive_item_fts_tx(tx, user_id, item_id, &restored_name, &item_type, &mime_type).await?;

    // Restore cascade-deleted children
    let children: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT id, item_type, name, mime_type FROM drive_items
         WHERE user_id = ? AND deleted_root_id = ?",
    )
    .bind(user_id)
    .bind(item_id)
    .fetch_all(&mut **tx)
    .await?;

    sqlx::query(
        "UPDATE drive_items SET deleted_at = NULL, deleted_root_id = NULL
         WHERE user_id = ? AND deleted_root_id = ?",
    )
    .bind(user_id)
    .bind(item_id)
    .execute(&mut **tx)
    .await?;

    for (cid, ctype, cname, cmime) in children {
        sync_drive_item_fts_tx(tx, user_id, &cid, &cname, &ctype, &cmime).await?;
    }

    Ok(())
}

pub(crate) async fn purge_drive_item_and_files(
    state: &AppState,
    user_id: &str,
    item_id: &str,
) -> AppResult<u64> {
    let exists: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT storage_path FROM drive_items
         WHERE id = ? AND user_id = ? AND deleted_at IS NOT NULL AND deleted_root_id IS NULL",
    )
    .bind(item_id)
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await?;

    let Some((root_sp,)) = exists else {
        return Ok(0);
    };

    let child_paths: Vec<(Option<String>,)> = sqlx::query_as(
        "SELECT storage_path FROM drive_items WHERE user_id = ? AND deleted_root_id = ?",
    )
    .bind(user_id)
    .bind(item_id)
    .fetch_all(&state.pool)
    .await?;

    let mut files_to_remove = Vec::new();
    if let Some(sp) = root_sp {
        files_to_remove.push(sp);
    }
    for (sp,) in child_paths {
        if let Some(p) = sp {
            files_to_remove.push(p);
        }
    }

    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM drive_items WHERE user_id = ? AND deleted_root_id = ?")
        .bind(user_id)
        .bind(item_id)
        .execute(&mut *tx)
        .await?;
    let res = sqlx::query(
        "DELETE FROM drive_items WHERE id = ? AND user_id = ? AND deleted_at IS NOT NULL",
    )
    .bind(item_id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    for rel in files_to_remove {
        let _ = tokio::fs::remove_file(state.config.drive_dir().join(rel)).await;
    }

    Ok(res.rows_affected())
}

pub(crate) async fn purge_all_trashed_drive_items(
    state: &AppState,
    user_id: &str,
) -> AppResult<()> {
    let paths: Vec<(Option<String>,)> = sqlx::query_as(
        "SELECT storage_path FROM drive_items WHERE user_id = ? AND deleted_at IS NOT NULL",
    )
    .bind(user_id)
    .fetch_all(&state.pool)
    .await?;

    sqlx::query("DELETE FROM drive_items WHERE user_id = ? AND deleted_at IS NOT NULL")
        .bind(user_id)
        .execute(&state.pool)
        .await?;

    for (sp,) in paths {
        if let Some(rel) = sp {
            let _ = tokio::fs::remove_file(state.config.drive_dir().join(rel)).await;
        }
    }
    Ok(())
}

pub(crate) async fn purge_expired_drive_trash(state: &AppState, cutoff: i64) {
    let paths: Vec<(Option<String>,)> = match sqlx::query_as(
        "SELECT storage_path FROM drive_items WHERE deleted_at IS NOT NULL AND deleted_at < ?",
    )
    .bind(cutoff)
    .fetch_all(&state.pool)
    .await
    {
        Ok(rows) => rows,
        Err(_) => return,
    };

    let _ = sqlx::query("DELETE FROM drive_items WHERE deleted_at IS NOT NULL AND deleted_at < ?")
        .bind(cutoff)
        .execute(&state.pool)
        .await;

    for (sp,) in paths {
        if let Some(rel) = sp {
            let _ = tokio::fs::remove_file(state.config.drive_dir().join(rel)).await;
        }
    }
}

pub(crate) async fn cleanup_stale_tmp_files(drive_dir: &StdPath) {
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(24 * 3600))
        .unwrap_or(SystemTime::UNIX_EPOCH);

    let dir = drive_dir.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || {
        fn walk_and_clean(dir: &StdPath, cutoff: SystemTime) {
            let Ok(read_dir) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in read_dir.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk_and_clean(&path, cutoff);
                } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if name.starts_with(".tmp_") {
                        if let Ok(meta) = entry.metadata() {
                            if let Ok(modified) = meta.modified() {
                                if modified < cutoff {
                                    let _ = std::fs::remove_file(&path);
                                }
                            }
                        }
                    }
                }
            }
        }
        walk_and_clean(&dir, cutoff);
    })
    .await;
}

/// Helper to load linked drive items map for todos.
pub(crate) async fn load_todo_linked_drive_items_map(
    pool: &SqlitePool,
    todo_ids: &[String],
) -> AppResult<HashMap<String, Vec<crate::models::LinkedDriveItemSummary>>> {
    let mut map: HashMap<String, Vec<crate::models::LinkedDriveItemSummary>> = HashMap::new();
    if todo_ids.is_empty() {
        return Ok(map);
    }
    let placeholders = vec!["?"; todo_ids.len()].join(", ");
    let sql = format!(
        "SELECT l.todo_id, d.id, d.parent_id, d.item_type, d.name, d.mime_type, d.size, d.updated_at
         FROM todo_drive_links l
         JOIN drive_items d ON d.id = l.drive_item_id
         WHERE l.todo_id IN ({placeholders}) AND d.deleted_at IS NULL
         ORDER BY d.name COLLATE NOCASE ASC"
    );
    let mut query = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<String>,
            String,
            String,
            String,
            i64,
            i64,
        ),
    >(&sql);
    for id in todo_ids {
        query = query.bind(id);
    }
    let rows = query.fetch_all(pool).await?;
    for (todo_id, id, parent_id, item_type, name, mime_type, size, updated_at) in rows {
        map.entry(todo_id)
            .or_default()
            .push(crate::models::LinkedDriveItemSummary {
                id,
                parent_id,
                item_type,
                name,
                mime_type,
                size,
                updated_at,
            });
    }
    Ok(map)
}

pub(crate) async fn sync_todo_linked_drive_items_tx(
    tx: &mut Transaction<'_, Sqlite>,
    todo_id: &str,
    user_id: &str,
    drive_item_ids: &[String],
) -> AppResult<()> {
    let mut unique_ids = Vec::new();
    for id in drive_item_ids {
        let trimmed = id.trim();
        if !trimmed.is_empty() && !unique_ids.iter().any(|x| x == trimmed) {
            unique_ids.push(trimmed.to_string());
        }
    }

    if !unique_ids.is_empty() {
        let placeholders = vec!["?"; unique_ids.len()].join(", ");
        let sql = format!(
            "SELECT COUNT(*) FROM drive_items
             WHERE user_id = ? AND deleted_at IS NULL AND id IN ({placeholders})"
        );
        let mut q = sqlx::query_as::<_, (i64,)>(&sql).bind(user_id);
        for id in &unique_ids {
            q = q.bind(id);
        }
        let (count,) = q.fetch_one(&mut **tx).await?;
        if count as usize != unique_ids.len() {
            return Err(AppError::bad_request(
                "One or more linked_drive_item_ids do not exist",
            ));
        }
    }

    sqlx::query("DELETE FROM todo_drive_links WHERE todo_id = ?")
        .bind(todo_id)
        .execute(&mut **tx)
        .await?;

    let now = Utc::now().timestamp_millis();
    for item_id in &unique_ids {
        sqlx::query(
            "INSERT OR IGNORE INTO todo_drive_links (user_id, todo_id, drive_item_id, created_at)
             VALUES (?, ?, ?, ?)",
        )
        .bind(user_id)
        .bind(todo_id)
        .bind(item_id)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_byte_ranges() {
        assert_eq!(
            parse_single_range_header("bytes=0-99", 1000),
            Some(ByteRange { start: 0, end: 99 })
        );
        assert_eq!(
            parse_single_range_header("bytes=500-", 1000),
            Some(ByteRange {
                start: 500,
                end: 999
            })
        );
        assert_eq!(
            parse_single_range_header("bytes=-200", 1000),
            Some(ByteRange {
                start: 800,
                end: 999
            })
        );
        assert_eq!(
            parse_single_range_header("bytes=900-5000", 1000),
            Some(ByteRange {
                start: 900,
                end: 999
            })
        );
        assert_eq!(parse_single_range_header("bytes=1000-1005", 1000), None);
        assert_eq!(parse_single_range_header("bytes=500-400", 1000), None);
        assert_eq!(parse_single_range_header("bytes=-0", 1000), None);
    }

    #[test]
    fn sanitizes_names_properly() {
        assert_eq!(sanitize_drive_name("  hello.pdf  ").unwrap(), "hello.pdf");
        assert_eq!(sanitize_drive_name("../dir/a.txt").unwrap(), "a.txt");
        assert!(sanitize_drive_name("..").is_err());
        assert!(sanitize_drive_name("   ").is_err());
    }
}
