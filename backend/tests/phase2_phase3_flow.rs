use std::io::Cursor;

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
};
use chrono::Utc;
use http_body_util::BodyExt;
use mytodo_backend::{build_app, config::AppConfig, db::init_pool, state::AppState};
use serde_json::{json, Value};
use tempfile::TempDir;
use tower::ServiceExt;
use zip::ZipArchive;

async fn test_app() -> (axum::Router, sqlx::SqlitePool, TempDir) {
    let tmp = TempDir::new().expect("create temp dir");
    let config = AppConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        data_dir: tmp.path().to_path_buf(),
        static_dir: None,
        admin_username: "admin".to_string(),
        admin_password: "secret_admin_password".to_string(),
        allow_register_default: true,
        cookie_secure: false,
        max_upload_bytes: 5 * 1024 * 1024,
        max_drive_upload_bytes: 20 * 1024 * 1024,
        default_drive_quota_bytes: 100 * 1024 * 1024,
    };
    let pool = init_pool(&config).await.expect("init pool");
    let state = AppState {
        pool: pool.clone(),
        config,
    };
    (build_app(state), pool, tmp)
}

async fn req_raw(
    app: &axum::Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {t}"));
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
    let bytes = resp.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, bytes)
}

async fn req_json(
    app: &axum::Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (status, bytes) = req_raw(app, method, uri, token, body).await;
    let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, val)
}

async fn upload_png(app: &axum::Router, token: &str, filename: &str) -> Value {
    let boundary = "----phase2testboundary";
    let multipart = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\nPNGDATA\r\n--{boundary}--\r\n"
    );
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/attachments")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(multipart))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn phase2_and_phase3_end_to_end_flow() {
    let (app, pool, _tmp) = test_app().await;

    // Register two users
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

    // Upload two attachments: one referenced in note, one left as orphan
    let att_used = upload_png(&app, &admin_token, "diagram.png").await;
    let att_orphan = upload_png(&app, &admin_token, "unused.png").await;
    let att_used_id = att_used["id"].as_str().unwrap().to_string();
    let att_used_url = att_used["url"].as_str().unwrap().to_string();
    let att_orphan_id = att_orphan["id"].as_str().unwrap().to_string();

    // Create target note + todo for linking and FTS Chinese search
    let (st, target_note) = req_json(
        &app,
        "POST",
        "/api/v1/notes",
        Some(&admin_token),
        Some(json!({
            "title": "数据库设计",
            "content_md": "采用 SQLite WAL 模式和 FTS5 中文全文检索方案。"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let target_note_id = target_note["id"].as_str().unwrap().to_string();

    let due_now = Utc::now().timestamp_millis() + 60_000;
    let (st, recurring_todo) = req_json(
        &app,
        "POST",
        "/api/v1/todos",
        Some(&admin_token),
        Some(json!({
            "title": "每日备份检查",
            "description": "检查服务器数据目录归档",
            "priority": 3,
            "due_at": due_now,
            "remind_at": Utc::now().timestamp_millis() - 5_000,
            "repeat_rule": "daily",
            "linked_note_ids": [target_note_id]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let todo_id = recurring_todo["id"].as_str().unwrap().to_string();
    assert_eq!(recurring_todo["linked_notes"].as_array().unwrap().len(), 1);

    // Create source note containing `- [ ]`, `[[...]]`, and attachment URL
    let source_md = format!(
        "# 周报\n- [ ] 完成数据库索引\n- [x] 已完成初始化\n\n参考 [[数据库设计]] 与 [[todo:每日备份检查]]\n![图]({att_used_url})\n"
    );
    let (st, source_note) = req_json(
        &app,
        "POST",
        "/api/v1/notes",
        Some(&admin_token),
        Some(json!({
            "title": "项目周报",
            "content_md": source_md
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let source_note_id = source_note["id"].as_str().unwrap().to_string();

    // 1. Verify Note Tasks parsing and write-back
    let (st, tasks) = req_json(
        &app,
        "GET",
        "/api/v1/note-tasks?is_done=false",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let tasks_arr = tasks.as_array().unwrap();
    assert_eq!(tasks_arr.len(), 1);
    assert_eq!(tasks_arr[0]["content"], "完成数据库索引");
    let task_id = tasks_arr[0]["id"].as_str().unwrap().to_string();

    let (st, updated_task) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/note-tasks/{task_id}"),
        Some(&admin_token),
        Some(json!({"is_done": true})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(updated_task["is_done"], true);

    let (st, refreshed_note) = req_json(
        &app,
        "GET",
        &format!("/api/v1/notes/{source_note_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(refreshed_note["content_md"]
        .as_str()
        .unwrap()
        .contains("- [x] 完成数据库索引"));

    // 2. Verify bidirectional links
    let (st, src_links) = req_json(
        &app,
        "GET",
        &format!("/api/v1/notes/{source_note_id}/links"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(src_links["outgoing_notes"].as_array().unwrap().len(), 1);
    assert_eq!(src_links["linked_todos"].as_array().unwrap().len(), 1);

    let (st, tgt_links) = req_json(
        &app,
        "GET",
        &format!("/api/v1/notes/{target_note_id}/links"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(tgt_links["incoming_notes"].as_array().unwrap().len(), 1);
    assert_eq!(tgt_links["linked_todos"].as_array().unwrap().len(), 1);

    // 3. Verify Chinese FTS5 search & multi-user isolation
    let (st, search_res) = req_json(
        &app,
        "GET",
        "/api/v1/search?q=%E5%85%A8%E6%96%87%E6%A3%80%E7%B4%A2",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let hits = search_res.as_array().unwrap();
    assert!(!hits.is_empty());
    assert_eq!(hits[0]["id"], target_note_id);

    let (st, bob_search) = req_json(
        &app,
        "GET",
        "/api/v1/search?q=%E5%85%A8%E6%96%87%E6%A3%80%E7%B4%A2",
        Some(&bob_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(bob_search.as_array().unwrap().len(), 0);

    // 4. Verify web reminder polling & deduplication + settings update
    let (st, _) = req_json(
        &app,
        "PATCH",
        "/api/v1/settings/me",
        Some(&admin_token),
        Some(json!({
            "theme": "dark",
            "default_remind_minutes_before": 30,
            "web_notification_enabled": true,
            "bark_url": "https://api.day.app/demo_key"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, due_reminders) = req_json(
        &app,
        "GET",
        "/api/v1/reminders/due",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(due_reminders.as_array().unwrap().len(), 1);

    // Second poll returns empty because reminder_logs deduplicates it
    let (st, due_reminders2) = req_json(
        &app,
        "GET",
        "/api/v1/reminders/due",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(due_reminders2.as_array().unwrap().len(), 0);

    // 5. Verify recurring todo spawns next instance on completion
    let (st, _) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/todos/{todo_id}"),
        Some(&admin_token),
        Some(json!({"status": "done"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, pending_todos) = req_json(
        &app,
        "GET",
        "/api/v1/todos?view=all",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let pending_arr = pending_todos.as_array().unwrap();
    assert_eq!(pending_arr.len(), 1);
    assert_ne!(pending_arr[0]["id"], todo_id);
    assert_eq!(pending_arr[0]["due_at"].as_i64().unwrap(), due_now + 86_400_000);

    // 6. Verify Read-Only Share & Public Attachment Scope
    let (st, share_res) = req_json(
        &app,
        "POST",
        &format!("/api/v1/notes/{source_note_id}/share"),
        Some(&admin_token),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let share_token = share_res["share_token"].as_str().unwrap().to_string();

    let (st, public_note) = req_json(
        &app,
        "GET",
        &format!("/api/v1/public/shares/{share_token}"),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(public_note["content_md"]
        .as_str()
        .unwrap()
        .contains(&format!("/api/v1/public/shares/{share_token}/attachments/{att_used_id}")));

    // Referenced attachment accessible via share link without auth
    let (st, att_bytes) = req_raw(
        &app,
        "GET",
        &format!("/api/v1/public/shares/{share_token}/attachments/{att_used_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(att_bytes, b"PNGDATA");

    // Unreferenced attachment MUST be rejected
    let (st, _) = req_raw(
        &app,
        "GET",
        &format!("/api/v1/public/shares/{share_token}/attachments/{att_orphan_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 7. Verify ZIP Export
    let (st, zip_bytes) = req_raw(&app, "GET", "/api/v1/export", Some(&admin_token), None).await;
    assert_eq!(st, StatusCode::OK);
    let mut archive = ZipArchive::new(Cursor::new(zip_bytes)).expect("valid zip");
    let mut names = Vec::new();
    for i in 0..archive.len() {
        names.push(archive.by_index(i).unwrap().name().to_string());
    }
    assert!(names.iter().any(|n| n.ends_with("数据库设计.md")));
    assert!(names.iter().any(|n| n == "todos/todos.json"));
    assert!(names.iter().any(|n| n == "todos/todos.md"));
    assert!(names.iter().any(|n| n.starts_with("attachments/")));

    // 8. Verify Orphan Attachment Cleanup (age attachment past 5 min cutoff in DB)
    sqlx::query("UPDATE attachments SET created_at = ? WHERE id = ?")
        .bind(Utc::now().timestamp_millis() - 10 * 60 * 1000)
        .bind(&att_orphan_id)
        .execute(&pool)
        .await
        .unwrap();

    let (st, orphans) = req_json(
        &app,
        "GET",
        "/api/v1/attachments/orphans",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(orphans.as_array().unwrap().len(), 1);
    assert_eq!(orphans[0]["id"], att_orphan_id);

    let (st, cleanup) = req_json(
        &app,
        "POST",
        "/api/v1/attachments/orphans/cleanup",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(cleanup["deleted_count"], 1);

    // 9. Verify Trash soft delete invalidates share, and restore brings note back
    let (st, _) = req_json(
        &app,
        "DELETE",
        &format!("/api/v1/notes/{source_note_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _) = req_json(
        &app,
        "GET",
        &format!("/api/v1/public/shares/{share_token}"),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let (st, trash_list) =
        req_json(&app, "GET", "/api/v1/trash", Some(&admin_token), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(trash_list.as_array().unwrap().len(), 1);

    let (st, _) = req_json(
        &app,
        "POST",
        "/api/v1/trash/restore",
        Some(&admin_token),
        Some(json!({"entity_type": "note", "id": source_note_id})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, restored) = req_json(
        &app,
        "GET",
        &format!("/api/v1/notes/{source_note_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(restored["title"], "项目周报");

    // Purge deleted todo via empty trash
    let (st, _) = req_json(
        &app,
        "DELETE",
        &format!("/api/v1/notes/{source_note_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = req_json(&app, "DELETE", "/api/v1/trash", Some(&admin_token), None).await;
    assert_eq!(st, StatusCode::OK);
    let (st, trash_after) =
        req_json(&app, "GET", "/api/v1/trash", Some(&admin_token), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(trash_after.as_array().unwrap().len(), 0);
}
