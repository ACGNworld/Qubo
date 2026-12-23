use std::{collections::HashSet, time::Duration};

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::{
    auth::{generate_token, hash_password, verify_password, AuthUser},
    error::{AppError, AppResult},
    models::{
        CreateDriveShareRequest, DriveBreadcrumbDto, DriveShareDto, OkResponse,
        PublicDriveItemDto, PublicDriveListResponse, PublicDriveShareDto, VerifyDriveShareRequest,
        VerifyDriveShareResponse,
    },
    rate_limit::extract_client_ip,
    routes::drive::{
        build_and_stream_zip_response, collect_zip_entries, stream_drive_file_response,
    },
    state::AppState,
};

#[derive(Debug, Deserialize, IntoParams)]
pub struct PublicDriveAccessQuery {
    pub access_token: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct PublicDriveChildrenQuery {
    pub parent_id: Option<String>,
    pub access_token: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct PublicDriveContentQuery {
    pub disposition: Option<String>,
    pub preview: Option<String>,
    pub access_token: Option<String>,
}

#[derive(sqlx::FromRow)]
struct DriveShareJoinedRow {
    id: String,
    user_id: String,
    item_id: String,
    item_name: String,
    item_type: String,
    item_size: i64,
    item_mime_type: String,
    item_storage_path: Option<String>,
    item_sha256: String,
    item_updated_at: i64,
    share_token: String,
    password_hash: Option<String>,
    expires_at: Option<i64>,
    download_count: i64,
    created_at: i64,
    updated_at: i64,
}

impl From<DriveShareJoinedRow> for DriveShareDto {
    fn from(r: DriveShareJoinedRow) -> Self {
        Self {
            id: r.id,
            item_id: r.item_id,
            item_name: r.item_name,
            item_type: r.item_type,
            item_size: r.item_size,
            item_mime_type: r.item_mime_type,
            share_token: r.share_token,
            has_password: r.password_hash.is_some(),
            expires_at: r.expires_at,
            download_count: r.download_count,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

fn compute_share_access_token(row: &DriveShareJoinedRow) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"qubo-drive-share-v1:");
    hasher.update(row.id.as_bytes());
    hasher.update(b":");
    hasher.update(row.share_token.as_bytes());
    hasher.update(b":");
    hasher.update(row.password_hash.as_deref().unwrap_or("").as_bytes());
    hasher.update(b":");
    hasher.update(row.updated_at.to_string().as_bytes());
    hex::encode(hasher.finalize())
}

fn share_cookie_name(share_token: &str) -> String {
    let prefix: String = share_token
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(12)
        .collect();
    format!("drive_share_{prefix}")
}

fn extract_share_access_token(
    headers: &HeaderMap,
    query_token: Option<&str>,
    share_token: &str,
) -> Option<String> {
    if let Some(qt) = query_token.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(qt.to_string());
    }
    if let Some(hv) = headers
        .get("x-share-access-token")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(hv.to_string());
    }
    let cookie_key = share_cookie_name(share_token);
    if let Some(cookie_hdr) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
        for part in cookie_hdr.split(';') {
            let trimmed = part.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim() == cookie_key && !v.trim().is_empty() {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

fn is_share_verified(
    row: &DriveShareJoinedRow,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> bool {
    if row.password_hash.is_none() {
        return true;
    }
    let expected = compute_share_access_token(row);
    let Some(provided) = extract_share_access_token(headers, query_token, &row.share_token) else {
        return false;
    };
    constant_time_eq(expected.as_bytes(), provided.as_bytes())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

async fn resolve_valid_drive_share(
    state: &AppState,
    token: &str,
) -> AppResult<DriveShareJoinedRow> {
    let now = Utc::now().timestamp_millis();
    let row: Option<DriveShareJoinedRow> = sqlx::query_as(
        "SELECT s.id, s.user_id, s.item_id, d.name AS item_name, d.item_type, d.size AS item_size,
                d.mime_type AS item_mime_type, d.storage_path AS item_storage_path,
                d.sha256 AS item_sha256, d.updated_at AS item_updated_at,
                s.share_token, s.password_hash, s.expires_at, s.download_count, s.created_at, s.updated_at
         FROM drive_shares s
         JOIN drive_items d ON d.id = s.item_id
         WHERE s.share_token = ? AND d.deleted_at IS NULL
           AND (s.expires_at IS NULL OR s.expires_at > ?)",
    )
    .bind(token)
    .bind(now)
    .fetch_optional(&state.pool)
    .await?;

    row.ok_or_else(|| AppError::not_found("Share link is invalid or expired"))
}

/// Ensures `target_id` is inside the active subtree rooted at `root_folder_id`,
/// returning relative breadcrumbs from `root_folder_id` down to `target_id`.
async fn verify_within_shared_subtree(
    pool: &SqlitePool,
    user_id: &str,
    root_folder_id: &str,
    target_id: &str,
) -> AppResult<Vec<DriveBreadcrumbDto>> {
    let mut chain: Vec<DriveBreadcrumbDto> = Vec::new();
    let mut current = Some(target_id.to_string());
    let mut visited = HashSet::new();

    while let Some(cid) = current {
        if !visited.insert(cid.clone()) {
            return Err(AppError::not_found("Item not found in shared folder"));
        }
        let row: Option<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT id, name, parent_id FROM drive_items
             WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
        )
        .bind(&cid)
        .bind(user_id)
        .fetch_optional(pool)
        .await?;

        let Some((id, name, parent_id)) = row else {
            return Err(AppError::not_found("Item not found in shared folder"));
        };

        chain.push(DriveBreadcrumbDto { id: id.clone(), name });
        if id == root_folder_id {
            chain.reverse();
            return Ok(chain);
        }
        current = parent_id;
    }

    Err(AppError::not_found("Item not found in shared folder"))
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/shares",
    responses((status = 200, body = Vec<DriveShareDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "DriveShares"
)]
pub async fn list_drive_shares(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<Vec<DriveShareDto>>> {
    let rows: Vec<DriveShareJoinedRow> = sqlx::query_as(
        "SELECT s.id, s.user_id, s.item_id, d.name AS item_name, d.item_type, d.size AS item_size,
                d.mime_type AS item_mime_type, d.storage_path AS item_storage_path,
                d.sha256 AS item_sha256, d.updated_at AS item_updated_at,
                s.share_token, s.password_hash, s.expires_at, s.download_count, s.created_at, s.updated_at
         FROM drive_shares s
         JOIN drive_items d ON d.id = s.item_id
         WHERE s.user_id = ? AND d.deleted_at IS NULL
         ORDER BY s.updated_at DESC",
    )
    .bind(&auth_user.user_id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/items/{id}/share",
    params(("id" = String, Path, description = "Drive item ID")),
    responses((status = 200, body = Option<DriveShareDto>)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "DriveShares"
)]
pub async fn get_drive_item_share(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(item_id): Path<String>,
) -> AppResult<Json<Option<DriveShareDto>>> {
    let exists: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM drive_items WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(&item_id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?;
    if exists.is_none() {
        return Err(AppError::not_found("Drive item not found"));
    }

    let row: Option<DriveShareJoinedRow> = sqlx::query_as(
        "SELECT s.id, s.user_id, s.item_id, d.name AS item_name, d.item_type, d.size AS item_size,
                d.mime_type AS item_mime_type, d.storage_path AS item_storage_path,
                d.sha256 AS item_sha256, d.updated_at AS item_updated_at,
                s.share_token, s.password_hash, s.expires_at, s.download_count, s.created_at, s.updated_at
         FROM drive_shares s
         JOIN drive_items d ON d.id = s.item_id
         WHERE s.item_id = ? AND s.user_id = ?",
    )
    .bind(&item_id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?;

    Ok(Json(row.map(Into::into)))
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/items/{id}/share",
    params(("id" = String, Path, description = "Drive item ID")),
    request_body = CreateDriveShareRequest,
    responses((status = 200, body = DriveShareDto)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "DriveShares"
)]
pub async fn create_or_update_drive_share(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(item_id): Path<String>,
    Json(req): Json<CreateDriveShareRequest>,
) -> AppResult<(StatusCode, Json<DriveShareDto>)> {
    let item: Option<(String, String, i64, String)> = sqlx::query_as(
        "SELECT name, item_type, size, mime_type FROM drive_items
         WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(&item_id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?;

    let (item_name, item_type, item_size, item_mime_type) =
        item.ok_or_else(|| AppError::not_found("Drive item not found"))?;

    let existing: Option<(String, String, Option<String>, i64, i64)> = sqlx::query_as(
        "SELECT id, share_token, password_hash, download_count, created_at
         FROM drive_shares WHERE item_id = ? AND user_id = ?",
    )
    .bind(&item_id)
    .bind(&auth_user.user_id)
    .fetch_optional(&state.pool)
    .await?;

    let now = Utc::now().timestamp_millis();

    let compute_pwd_hash = |raw_opt: Option<Option<String>>,
                            prev_hash: Option<String>|
     -> AppResult<Option<String>> {
        match raw_opt {
            None => Ok(prev_hash),
            Some(None) => Ok(None),
            Some(Some(p)) => {
                let trimmed = p.trim();
                if trimmed.is_empty() {
                    Ok(None)
                } else if trimmed.len() < 4 || trimmed.len() > 32 {
                    Err(AppError::bad_request(
                        "Share extraction code must be 4-32 characters",
                    ))
                } else {
                    Ok(Some(hash_password(trimmed)?))
                }
            }
        }
    };

    if let Some((sid, prev_token, prev_pwd_hash, download_count, created_at)) = existing {
        let new_token = if req.regenerate.unwrap_or(false) {
            generate_token()
        } else {
            prev_token
        };
        let new_pwd_hash = compute_pwd_hash(req.password, prev_pwd_hash)?;

        sqlx::query(
            "UPDATE drive_shares
             SET share_token = ?, password_hash = ?, expires_at = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(&new_token)
        .bind(&new_pwd_hash)
        .bind(req.expires_at)
        .bind(now)
        .bind(&sid)
        .execute(&state.pool)
        .await?;

        return Ok((
            StatusCode::OK,
            Json(DriveShareDto {
                id: sid,
                item_id,
                item_name,
                item_type,
                item_size,
                item_mime_type,
                share_token: new_token,
                has_password: new_pwd_hash.is_some(),
                expires_at: req.expires_at,
                download_count,
                created_at,
                updated_at: now,
            }),
        ));
    }

    let sid = Uuid::new_v4().to_string();
    let share_token = generate_token();
    let pwd_hash = compute_pwd_hash(req.password, None)?;

    sqlx::query(
        "INSERT INTO drive_shares (id, user_id, item_id, share_token, password_hash, expires_at, download_count, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, 0, ?, ?)",
    )
    .bind(&sid)
    .bind(&auth_user.user_id)
    .bind(&item_id)
    .bind(&share_token)
    .bind(&pwd_hash)
    .bind(req.expires_at)
    .bind(now)
    .bind(now)
    .execute(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(DriveShareDto {
            id: sid,
            item_id,
            item_name,
            item_type,
            item_size,
            item_mime_type,
            share_token,
            has_password: pwd_hash.is_some(),
            expires_at: req.expires_at,
            download_count: 0,
            created_at: now,
            updated_at: now,
        }),
    ))
}

#[utoipa::path(
    delete,
    path = "/api/v1/drive/items/{id}/share",
    params(("id" = String, Path, description = "Drive item ID")),
    responses((status = 200, body = OkResponse)),
    security(("bearer_auth" = []), ("cookie_auth" = [])),
    tag = "DriveShares"
)]
pub async fn revoke_drive_share(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(item_id): Path<String>,
) -> AppResult<Json<OkResponse>> {
    sqlx::query("DELETE FROM drive_shares WHERE item_id = ? AND user_id = ?")
        .bind(&item_id)
        .bind(&auth_user.user_id)
        .execute(&state.pool)
        .await?;

    Ok(Json(OkResponse { ok: true }))
}

#[utoipa::path(
    get,
    path = "/api/v1/public/drive-shares/{token}",
    params(
        ("token" = String, Path, description = "Share token"),
        PublicDriveAccessQuery
    ),
    responses((status = 200, body = PublicDriveShareDto)),
    tag = "DriveShares"
)]
pub async fn get_public_drive_share(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Query(query): Query<PublicDriveAccessQuery>,
    headers: HeaderMap,
) -> AppResult<Json<PublicDriveShareDto>> {
    let row = resolve_valid_drive_share(&state, &token).await?;
    let verified = is_share_verified(&row, &headers, query.access_token.as_deref());

    Ok(Json(PublicDriveShareDto {
        share_token: row.share_token,
        item_id: row.item_id,
        item_type: row.item_type,
        name: row.item_name,
        mime_type: row.item_mime_type,
        size: row.item_size,
        updated_at: row.item_updated_at,
        expires_at: row.expires_at,
        download_count: row.download_count,
        requires_password: row.password_hash.is_some(),
        verified,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/public/drive-shares/{token}/verify",
    params(("token" = String, Path, description = "Share token")),
    request_body = VerifyDriveShareRequest,
    responses((status = 200, body = VerifyDriveShareResponse)),
    tag = "DriveShares"
)]
pub async fn verify_public_drive_share(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
    Json(req): Json<VerifyDriveShareRequest>,
) -> AppResult<Response> {
    let client_ip = extract_client_ip(&headers);
    if let Err(retry) = state.rate_limiter.check(
        &format!("share_verify:{client_ip}:{token}"),
        10,
        Duration::from_secs(60),
    ) {
        return Err(AppError::too_many_requests(format!(
            "Too many verification attempts. Please retry in {retry} seconds."
        )));
    }

    let row = resolve_valid_drive_share(&state, &token).await?;

    if let Some(ref pwd_hash) = row.password_hash {
        if !verify_password(req.password.trim(), pwd_hash) {
            return Err(AppError::unauthorized("提取码错误"));
        }
    }

    let access_token = compute_share_access_token(&row);
    let cookie_name = share_cookie_name(&row.share_token);
    let secure_attr = if state.config.cookie_secure {
        "; Secure"
    } else {
        ""
    };
    let cookie = format!(
        "{cookie_name}={access_token}; HttpOnly; SameSite=Lax; Path=/api/v1/public/drive-shares/{}; Max-Age=86400{secure_attr}",
        row.share_token
    );

    Ok((
        StatusCode::OK,
        [(header::SET_COOKIE, cookie)],
        Json(VerifyDriveShareResponse {
            ok: true,
            access_token,
        }),
    )
        .into_response())
}

#[utoipa::path(
    get,
    path = "/api/v1/public/drive-shares/{token}/children",
    params(
        ("token" = String, Path, description = "Share token"),
        PublicDriveChildrenQuery
    ),
    responses((status = 200, body = PublicDriveListResponse)),
    tag = "DriveShares"
)]
pub async fn list_public_drive_share_children(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Query(query): Query<PublicDriveChildrenQuery>,
    headers: HeaderMap,
) -> AppResult<Json<PublicDriveListResponse>> {
    let row = resolve_valid_drive_share(&state, &token).await?;
    if !is_share_verified(&row, &headers, query.access_token.as_deref()) {
        return Err(AppError::unauthorized("Extraction code verification required"));
    }
    if row.item_type != "folder" {
        return Err(AppError::bad_request("This share is a single file, not a folder"));
    }

    let folder_id = query
        .parent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&row.item_id)
        .to_string();

    let breadcrumbs =
        verify_within_shared_subtree(&state.pool, &row.user_id, &row.item_id, &folder_id).await?;

    let rows: Vec<(String, Option<String>, String, String, String, i64, i64)> = sqlx::query_as(
        "SELECT id, parent_id, item_type, name, mime_type, size, updated_at
         FROM drive_items
         WHERE user_id = ? AND parent_id = ? AND deleted_at IS NULL
         ORDER BY CASE WHEN item_type = 'folder' THEN 0 ELSE 1 END ASC, name COLLATE NOCASE ASC",
    )
    .bind(&row.user_id)
    .bind(&folder_id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(PublicDriveListResponse {
        folder_id,
        breadcrumbs,
        items: rows
            .into_iter()
            .map(
                |(id, parent_id, item_type, name, mime_type, size, updated_at)| {
                    PublicDriveItemDto {
                        id,
                        parent_id,
                        item_type,
                        name,
                        mime_type,
                        size,
                        updated_at,
                    }
                },
            )
            .collect(),
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/public/drive-shares/{token}/files/{file_id}/content",
    params(
        ("token" = String, Path, description = "Share token"),
        ("file_id" = String, Path, description = "Drive file ID"),
        PublicDriveContentQuery
    ),
    responses((status = 200, description = "Shared drive file stream (supports Range 206)")),
    tag = "DriveShares"
)]
pub async fn get_public_drive_share_file_content(
    State(state): State<AppState>,
    Path((token, file_id)): Path<(String, String)>,
    Query(query): Query<PublicDriveContentQuery>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let share = resolve_valid_drive_share(&state, &token).await?;
    if !is_share_verified(&share, &headers, query.access_token.as_deref()) {
        return Err(AppError::unauthorized("Extraction code verification required"));
    }

    let (name, storage_path, mime_type, sha256) = if share.item_type == "file" {
        if file_id != share.item_id {
            return Err(AppError::not_found("File not part of this share"));
        }
        let sp = share
            .item_storage_path
            .clone()
            .ok_or_else(|| AppError::not_found("Drive file storage missing"))?;
        (
            share.item_name.clone(),
            sp,
            share.item_mime_type.clone(),
            share.item_sha256.clone(),
        )
    } else {
        // Folder share: verify file is within the shared folder subtree
        let _ = verify_within_shared_subtree(&state.pool, &share.user_id, &share.item_id, &file_id)
            .await?;
        let file_row: Option<(String, String, Option<String>, String, String)> = sqlx::query_as(
            "SELECT item_type, name, storage_path, mime_type, sha256
             FROM drive_items WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
        )
        .bind(&file_id)
        .bind(&share.user_id)
        .fetch_optional(&state.pool)
        .await?;

        let (item_type, name, sp, mime_type, sha256) =
            file_row.ok_or_else(|| AppError::not_found("File not found"))?;
        if item_type != "file" {
            return Err(AppError::bad_request("Cannot stream a folder"));
        }
        let sp = sp.ok_or_else(|| AppError::not_found("Drive file storage missing"))?;
        (name, sp, mime_type, sha256)
    };

    // Increment download counter for non-preview initial requests
    let is_preview = query.preview.is_some() || query.disposition.as_deref() == Some("inline");
    let is_non_initial_range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|r| !r.trim().starts_with("bytes=0-"))
        .unwrap_or(false);
    if !is_preview && !is_non_initial_range {
        let _ = sqlx::query("UPDATE drive_shares SET download_count = download_count + 1 WHERE id = ?")
            .bind(&share.id)
            .execute(&state.pool)
            .await;
    }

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
    get,
    path = "/api/v1/public/drive-shares/{token}/download-zip",
    params(
        ("token" = String, Path, description = "Share token"),
        PublicDriveAccessQuery
    ),
    responses((status = 200, description = "Shared folder ZIP stream")),
    tag = "DriveShares"
)]
pub async fn download_public_drive_share_zip(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Query(query): Query<PublicDriveAccessQuery>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let share = resolve_valid_drive_share(&state, &token).await?;
    if !is_share_verified(&share, &headers, query.access_token.as_deref()) {
        return Err(AppError::unauthorized("Extraction code verification required"));
    }

    let entries = collect_zip_entries(&state.pool, &share.user_id, &[share.item_id.clone()]).await?;
    let _ = sqlx::query("UPDATE drive_shares SET download_count = download_count + 1 WHERE id = ?")
        .bind(&share.id)
        .execute(&state.pool)
        .await;

    let zip_name = format!("{}.zip", share.item_name);
    build_and_stream_zip_response(&state, entries, &zip_name).await
}
