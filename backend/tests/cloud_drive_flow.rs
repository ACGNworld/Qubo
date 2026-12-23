use std::io::Cursor;

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
};
use http_body_util::BodyExt;
use qubo_backend::{build_app, config::AppConfig, db::init_pool, state::AppState};
use serde_json::{json, Value};
use tempfile::TempDir;
use tower::ServiceExt;
use zip::ZipArchive;

async fn test_app() -> (axum::Router, TempDir) {
    let tmp = TempDir::new().expect("create temp dir");
    let config = AppConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        data_dir: tmp.path().to_path_buf(),
        static_dir: None,
        admin_username: "admin".to_string(),
        admin_password: Some("secret_admin_password".to_string()),
        allow_register_default: true,
        cookie_secure: false,
        max_upload_bytes: 5 * 1024 * 1024,
        max_drive_upload_bytes: 10 * 1024 * 1024,
        default_drive_quota_bytes: 50 * 1024 * 1024,
    };
    let pool = init_pool(&config).await.expect("init pool");
    let state = AppState::new(pool, config);
    (build_app(state), tmp)
}

async fn req_raw(
    app: &axum::Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    extra_headers: &[(&str, &str)],
    body: Option<Value>,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    for (k, v) in extra_headers {
        builder = builder.header(*k, *v);
    }
    let req = if let Some(b) = body {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };

    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, headers, bytes)
}

async fn req_json(
    app: &axum::Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (st, _, bytes) = req_raw(app, method, uri, token, &[], body).await;
    let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (st, val)
}

async fn upload_drive_file(
    app: &axum::Router,
    token: &str,
    parent_id: Option<&str>,
    filename: &str,
    mime: &str,
    content: &[u8],
) -> (StatusCode, Value) {
    let boundary = "----driveflowboundary";
    let mut payload = Vec::new();
    if let Some(pid) = parent_id {
        payload.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"parent_id\"\r\n\r\n{pid}\r\n"
            )
            .as_bytes(),
        );
    }
    payload.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {mime}\r\n\r\n"
        )
        .as_bytes(),
    );
    payload.extend_from_slice(content);
    payload.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/drive/files")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(payload))
        .unwrap();

    let resp = app.clone().oneshot(req).await.unwrap();
    let st = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (st, val)
}

#[tokio::test]
async fn cloud_drive_end_to_end_flow() {
    let (app, tmp) = test_app().await;

    // 1. Login admin, register alice and bob
    let (st, admin_login) = req_json(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "admin", "password": "secret_admin_password"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let admin_token = admin_login["token"].as_str().unwrap().to_string();

    let (st, alice_reg) = req_json(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({"username": "alice", "password": "alice_password"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let alice_token = alice_reg["token"].as_str().unwrap().to_string();
    let alice_id = alice_reg["user"]["id"].as_str().unwrap().to_string();

    let (st, bob_reg) = req_json(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({"username": "bob", "password": "bob_password"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let bob_token = bob_reg["token"].as_str().unwrap().to_string();

    // 2. Folder tree & cycle move protection
    let (st, root_folder) = req_json(
        &app,
        "POST",
        "/api/v1/drive/folders",
        Some(&alice_token),
        Some(json!({"name": "项目资料"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let root_folder_id = root_folder["id"].as_str().unwrap().to_string();

    let (st, sub_folder) = req_json(
        &app,
        "POST",
        "/api/v1/drive/folders",
        Some(&alice_token),
        Some(json!({"name": "子目录", "parent_id": root_folder_id})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let sub_folder_id = sub_folder["id"].as_str().unwrap().to_string();

    // Moving root_folder into its descendant sub_folder must fail with 400
    let (st, _) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/drive/items/{root_folder_id}"),
        Some(&alice_token),
        Some(json!({"parent_id": sub_folder_id})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // 3. Streaming upload, auto-rename conflict, Range 206, ETag 304, text preview, XSS attachment guard
    let sample_bytes = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let (st, uploaded) = upload_drive_file(
        &app,
        &alice_token,
        Some(&sub_folder_id),
        "项目计划.txt",
        "text/plain",
        sample_bytes,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let file_id = uploaded[0]["id"].as_str().unwrap().to_string();
    assert_eq!(uploaded[0]["name"], "项目计划.txt");
    assert_eq!(uploaded[0]["size"], sample_bytes.len() as i64);

    // Duplicate upload auto-renames
    let (st, uploaded2) = upload_drive_file(
        &app,
        &alice_token,
        Some(&sub_folder_id),
        "项目计划.txt",
        "text/plain",
        b"second copy",
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let file2_id = uploaded2[0]["id"].as_str().unwrap().to_string();
    assert_eq!(uploaded2[0]["name"], "项目计划 (1).txt");

    // HTML upload must never be served inline (prevent stored XSS)
    let (st, html_up) = upload_drive_file(
        &app,
        &alice_token,
        None,
        "page.html",
        "text/html",
        b"<script>alert(1)</script>",
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let html_id = html_up[0]["id"].as_str().unwrap().to_string();
    let (st, hdrs, _) = req_raw(
        &app,
        "GET",
        &format!("/api/v1/drive/files/{html_id}/content?disposition=inline"),
        Some(&alice_token),
        &[],
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let disp = hdrs
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(disp.starts_with("attachment;"));

    // HTTP Range 206 Partial Content
    let (st, hdrs, body) = req_raw(
        &app,
        "GET",
        &format!("/api/v1/drive/files/{file_id}/content"),
        Some(&alice_token),
        &[("Range", "bytes=10-19")],
        None,
    )
    .await;
    assert_eq!(st, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body, b"abcdefghij");
    assert_eq!(
        hdrs.get(header::CONTENT_RANGE).unwrap().to_str().unwrap(),
        format!("bytes 10-19/{}", sample_bytes.len())
    );
    let etag = hdrs.get(header::ETAG).unwrap().to_str().unwrap().to_string();

    // Invalid Range -> 416
    let (st, _, _) = req_raw(
        &app,
        "GET",
        &format!("/api/v1/drive/files/{file_id}/content"),
        Some(&alice_token),
        &[("Range", "bytes=9999-10000")],
        None,
    )
    .await;
    assert_eq!(st, StatusCode::RANGE_NOT_SATISFIABLE);

    // If-None-Match -> 304
    let (st, _, _) = req_raw(
        &app,
        "GET",
        &format!("/api/v1/drive/files/{file_id}/content"),
        Some(&alice_token),
        &[("If-None-Match", &etag)],
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_MODIFIED);

    // Safe text preview
    let (st, hdrs, body) = req_raw(
        &app,
        "GET",
        &format!("/api/v1/drive/files/{file_id}/content?preview=text"),
        Some(&alice_token),
        &[],
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        hdrs.get(header::CONTENT_TYPE).unwrap().to_str().unwrap(),
        "text/plain; charset=utf-8"
    );
    assert_eq!(body, sample_bytes);

    // 4. Multi-user strict isolation (Bob cannot access Alice's file or folder)
    let (st, _) = req_json(
        &app,
        "GET",
        &format!("/api/v1/drive/items/{file_id}"),
        Some(&bob_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let (st, _, _) = req_raw(
        &app,
        "GET",
        &format!("/api/v1/drive/files/{file_id}/content"),
        Some(&bob_token),
        &[],
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 5. Storage quota enforcement via admin API
    let (st, updated_user) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/admin/users/{alice_id}"),
        Some(&admin_token),
        Some(json!({"storage_quota_bytes": 150})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(updated_user["storage_quota_bytes"], 150);

    // Uploading 200 bytes should be rejected with 413 Payload Too Large
    let big_payload = vec![b'A'; 200];
    let (st, _) = upload_drive_file(
        &app,
        &alice_token,
        None,
        "too_big.bin",
        "application/octet-stream",
        &big_payload,
    )
    .await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);

    // Reset Alice's quota back to inherit default (null)
    let (st, _) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/admin/users/{alice_id}"),
        Some(&admin_token),
        Some(json!({"storage_quota_bytes": null})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // 6. Global FTS5 search includes Drive items
    let (st, search_res) = req_json(
        &app,
        "GET",
        "/api/v1/search?q=%E9%A1%B9%E7%9B%AE%E8%AE%A1%E5%88%92&entity_type=drive",
        Some(&alice_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let arr = search_res.as_array().unwrap();
    assert!(arr.iter().any(|x| x["id"] == file_id && x["entity_type"] == "drive"));

    // 7. Batch ZIP download
    let (st, _, zip_bytes) = req_raw(
        &app,
        "POST",
        "/api/v1/drive/items/batch/download",
        Some(&alice_token),
        &[],
        Some(json!({"ids": [root_folder_id]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let mut archive = ZipArchive::new(Cursor::new(zip_bytes)).expect("valid zip");
    assert_eq!(archive.len(), 2);
    let names: Vec<String> = (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().to_string())
        .collect();
    assert!(names.iter().any(|n| n.ends_with("项目计划.txt")));

    // 8. Public Drive Shares (password-protected folder share + subtree escape guard)
    let (st, share_dto) = req_json(
        &app,
        "POST",
        &format!("/api/v1/drive/items/{root_folder_id}/share"),
        Some(&alice_token),
        Some(json!({"password": "k9m2"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(share_dto["has_password"], true);
    let share_token = share_dto["share_token"].as_str().unwrap().to_string();

    // Public meta shows requires_password=true, verified=false
    let (st, pub_meta) = req_json(
        &app,
        "GET",
        &format!("/api/v1/public/drive-shares/{share_token}"),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(pub_meta["requires_password"], true);
    assert_eq!(pub_meta["verified"], false);

    // Unverified access to children returns 401
    let (st, _) = req_json(
        &app,
        "GET",
        &format!("/api/v1/public/drive-shares/{share_token}/children"),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // Wrong code -> 401
    let (st, _) = req_json(
        &app,
        "POST",
        &format!("/api/v1/public/drive-shares/{share_token}/verify"),
        None,
        Some(json!({"password": "wrong"})),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // Correct code -> access_token
    let (st, verify_res) = req_json(
        &app,
        "POST",
        &format!("/api/v1/public/drive-shares/{share_token}/verify"),
        None,
        Some(json!({"password": "k9m2"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let access_token = verify_res["access_token"].as_str().unwrap().to_string();

    // Browse shared subfolder
    let (st, children_res) = req_json(
        &app,
        "GET",
        &format!(
            "/api/v1/public/drive-shares/{share_token}/children?parent_id={sub_folder_id}&access_token={access_token}"
        ),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(children_res["items"].as_array().unwrap().len(), 2);

    // Download file inside shared folder succeeds
    let (st, _, dl_bytes) = req_raw(
        &app,
        "GET",
        &format!(
            "/api/v1/public/drive-shares/{share_token}/files/{file_id}/content?access_token={access_token}"
        ),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(dl_bytes, sample_bytes);

    // Trying to access html_id (outside shared folder) MUST return 404!
    let (st, _, _) = req_raw(
        &app,
        "GET",
        &format!(
            "/api/v1/public/drive-shares/{share_token}/files/{html_id}/content?access_token={access_token}"
        ),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 9. Note & Todo linkage + shared note passthrough
    let (st, note) = req_json(
        &app,
        "POST",
        "/api/v1/notes",
        Some(&alice_token),
        Some(json!({
            "title": "架构说明",
            "content_md": format!("参考文档：[项目计划](/api/v1/drive/files/{file_id}/content)")
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let note_id = note["id"].as_str().unwrap().to_string();

    let (st, note_links) = req_json(
        &app,
        "GET",
        &format!("/api/v1/notes/{note_id}/links"),
        Some(&alice_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(note_links["linked_drive_items"][0]["id"], file_id);

    // Share note publicly -> referenced drive file accessible, unreferenced file blocked
    let (st, nshare) = req_json(
        &app,
        "POST",
        &format!("/api/v1/notes/{note_id}/share"),
        Some(&alice_token),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let nshare_token = nshare["share_token"].as_str().unwrap().to_string();

    let (st, pub_note) = req_json(
        &app,
        "GET",
        &format!("/api/v1/public/shares/{nshare_token}"),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(pub_note["content_md"]
        .as_str()
        .unwrap()
        .contains(&format!("/api/v1/public/shares/{nshare_token}/drive-files/{file_id}/content")));

    let (st, _, passthrough_bytes) = req_raw(
        &app,
        "GET",
        &format!("/api/v1/public/shares/{nshare_token}/drive-files/{file_id}/content"),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(passthrough_bytes, sample_bytes);

    let (st, _, _) = req_raw(
        &app,
        "GET",
        &format!("/api/v1/public/shares/{nshare_token}/drive-files/{file2_id}/content"),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Todo linkage
    let (st, todo) = req_json(
        &app,
        "POST",
        "/api/v1/todos",
        Some(&alice_token),
        Some(json!({
            "title": "评审项目计划",
            "linked_drive_item_ids": [file_id]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(todo["linked_drive_items"][0]["id"], file_id);

    // Drive item detail shows both linked note and linked todo
    let (st, detail) = req_json(
        &app,
        "GET",
        &format!("/api/v1/drive/items/{file_id}"),
        Some(&alice_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(detail["linked_notes"][0]["id"], note_id);
    assert_eq!(detail["linked_todos"][0]["title"], "评审项目计划");

    // 10. Orphan attachment cleanup MUST NOT affect drive files
    let (st, cleanup) = req_json(
        &app,
        "POST",
        "/api/v1/attachments/orphans/cleanup",
        Some(&alice_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(cleanup["deleted_count"], 0);

    // 11. Folder cascade soft delete, trash view, restore, and physical purge
    let (st, _) = req_json(
        &app,
        "DELETE",
        &format!("/api/v1/drive/items/{root_folder_id}"),
        Some(&alice_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // Share link must immediately become invalid after deletion
    let (st, _) = req_json(
        &app,
        "GET",
        &format!("/api/v1/public/drive-shares/{share_token}"),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Trash should only show 1 top-level drive entry (root_folder_id), not its 3 descendants
    let (st, trash_list) = req_json(&app, "GET", "/api/v1/trash", Some(&alice_token), None).await;
    assert_eq!(st, StatusCode::OK);
    let drive_trash: Vec<&Value> = trash_list
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["entity_type"] == "drive")
        .collect();
    assert_eq!(drive_trash.len(), 1);
    assert_eq!(drive_trash[0]["id"], root_folder_id);

    // Restore folder -> children restored as well
    let (st, _) = req_json(
        &app,
        "POST",
        "/api/v1/trash/restore",
        Some(&alice_token),
        Some(json!({"entity_type": "drive", "id": root_folder_id})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, restored_sub) = req_json(
        &app,
        "GET",
        &format!("/api/v1/drive/items?parent_id={sub_folder_id}"),
        Some(&alice_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(restored_sub["items"].as_array().unwrap().len(), 2);

    // Soft delete & permanently purge -> physical files deleted from disk and quota reduced
    let (st, _) = req_json(
        &app,
        "DELETE",
        &format!("/api/v1/drive/items/{root_folder_id}"),
        Some(&alice_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _) = req_json(
        &app,
        "DELETE",
        &format!("/api/v1/trash/drive/{root_folder_id}"),
        Some(&alice_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // Verify physical files inside root_folder were removed from data/drive/<alice_id>
    let user_drive_dir = tmp.path().join("drive").join(&alice_id);
    let remaining_files: Vec<_> = std::fs::read_dir(&user_drive_dir)
        .unwrap()
        .flatten()
        .collect();
    // Only html_id should remain on disk
    assert_eq!(remaining_files.len(), 1);
}

#[tokio::test]
async fn security_headers_rate_limiting_and_random_admin_password() {
    // 1. Verify random admin password works cleanly when ADMIN_PASSWORD is None
    let tmp = TempDir::new().expect("create temp dir");
    let config = AppConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        data_dir: tmp.path().to_path_buf(),
        static_dir: None,
        admin_username: "admin".to_string(),
        admin_password: None,
        allow_register_default: false,
        cookie_secure: false,
        max_upload_bytes: 5 * 1024 * 1024,
        max_drive_upload_bytes: 10 * 1024 * 1024,
        default_drive_quota_bytes: 50 * 1024 * 1024,
    };
    let pool = init_pool(&config).await.expect("init pool");
    let state = AppState::new(pool, config);
    let app = build_app(state);

    // 2. Verify security response headers on health endpoint
    let (st, hdrs, _) = req_raw(&app, "GET", "/api/v1/health", None, &[], None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        hdrs.get("x-frame-options").unwrap().to_str().unwrap(),
        "SAMEORIGIN"
    );
    assert_eq!(
        hdrs.get("referrer-policy").unwrap().to_str().unwrap(),
        "strict-origin-when-cross-origin"
    );

    // 3. Verify hardcoded weak default password 'admin123456' is rejected and brute force triggers 429
    let mut hit_429 = false;
    for _ in 0..17 {
        let (st, _, _) = req_raw(
            &app,
            "POST",
            "/api/v1/auth/login",
            None,
            &[("X-Forwarded-For", "203.0.113.42")],
            Some(json!({"username": "admin", "password": "admin123456"})),
        )
        .await;
        if st == StatusCode::TOO_MANY_REQUESTS {
            hit_429 = true;
            break;
        }
        assert_eq!(st, StatusCode::UNAUTHORIZED);
    }
    assert!(hit_429, "Expected 429 Too Many Requests on repeated login failures");
}
