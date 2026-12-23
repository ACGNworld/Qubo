use axum::{
    body::Body,
    http::{header, Request, StatusCode},
};
use http_body_util::BodyExt;
use mytodo_backend::{build_app, config::AppConfig, db::init_pool, state::AppState};
use serde_json::{json, Value};
use tempfile::TempDir;
use tower::ServiceExt;

async fn test_app() -> (axum::Router, TempDir) {
    let tmp = TempDir::new().expect("create temp dir");
    let config = AppConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        data_dir: tmp.path().to_path_buf(),
        static_dir: None,
        admin_username: "admin".to_string(),
        admin_password: "secret_admin_password".to_string(),
        allow_register_default: false,
        cookie_secure: false,
        max_upload_bytes: 5 * 1024 * 1024,
        max_drive_upload_bytes: 20 * 1024 * 1024,
        default_drive_quota_bytes: 100 * 1024 * 1024,
    };
    let pool = init_pool(&config).await.expect("init pool");
    let state = AppState { pool, config };
    (build_app(state), tmp)
}

async fn json_body(res: axum::response::Response) -> Value {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

async fn req_json(
    app: &axum::Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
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
    let val = json_body(resp).await;
    (status, val)
}

#[tokio::test]
async fn multi_user_isolation_and_core_crud_flow() {
    let (app, _tmp) = test_app().await;

    // 1. Health & OpenAPI & auth config
    let (st, health) = req_json(&app, "GET", "/api/v1/health", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(health["status"], "ok");

    let (st, spec) = req_json(&app, "GET", "/api/v1/openapi.json", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(spec["info"]["title"], "MyTodo & Notes API");

    let (st, cfg) = req_json(&app, "GET", "/api/v1/auth/config", None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(cfg["allow_register"], false);

    // 2. Public registration blocked when disabled
    let (st, _) = req_json(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({"username": "alice", "password": "password123"})),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 3. Admin login sets cookie and returns bearer token
    let login_req = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"username": "admin", "password": "secret_admin_password"}).to_string(),
        ))
        .unwrap();
    let login_resp = app.clone().oneshot(login_req).await.unwrap();
    assert_eq!(login_resp.status(), StatusCode::OK);
    let set_cookie = login_resp
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(set_cookie.contains("mytodo_session="));
    let login_val = json_body(login_resp).await;
    let admin_token = login_val["token"].as_str().unwrap().to_string();

    // Verify cookie auth also works
    let cookie_pair = set_cookie.split(';').next().unwrap();
    let me_req = Request::builder()
        .method("GET")
        .uri("/api/v1/auth/me")
        .header(header::COOKIE, cookie_pair)
        .body(Body::empty())
        .unwrap();
    let me_resp = app.clone().oneshot(me_req).await.unwrap();
    assert_eq!(me_resp.status(), StatusCode::OK);

    // 4. Admin creates user alice; alice logs in
    let (st, _) = req_json(
        &app,
        "POST",
        "/api/v1/admin/users",
        Some(&admin_token),
        Some(json!({"username": "alice", "password": "alice_password"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, alice_login) = req_json(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "alice", "password": "alice_password"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let alice_token = alice_login["token"].as_str().unwrap().to_string();

    // Non-admin cannot access admin endpoints
    let (st, _) = req_json(&app, "GET", "/api/v1/admin/users", Some(&alice_token), None).await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 5. Admin creates folder, tag, note & todo
    let (st, folder) = req_json(
        &app,
        "POST",
        "/api/v1/folders",
        Some(&admin_token),
        Some(json!({"name": "Work"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let folder_id = folder["id"].as_str().unwrap().to_string();

    let (st, tag) = req_json(
        &app,
        "POST",
        "/api/v1/tags",
        Some(&admin_token),
        Some(json!({"name": "rust", "color": "#ea580c"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let tag_id = tag["id"].as_str().unwrap().to_string();

    let (st, note) = req_json(
        &app,
        "POST",
        "/api/v1/notes",
        Some(&admin_token),
        Some(json!({
            "title": "Design Doc",
            "content_md": "# Hello\n- [ ] Task A",
            "folder_id": folder_id,
            "is_pinned": true,
            "tag_ids": [tag_id]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(note["version"], 1);
    assert_eq!(note["tags"].as_array().unwrap().len(), 1);
    let note_id = note["id"].as_str().unwrap().to_string();

    // Optimistic locking check
    let (st, updated_note) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/notes/{note_id}"),
        Some(&admin_token),
        Some(json!({"title": "Design Doc v2", "expected_version": 1})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(updated_note["version"], 2);

    let (st, _) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/notes/{note_id}"),
        Some(&admin_token),
        Some(json!({"title": "Stale", "expected_version": 1})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // Todo lifecycle
    let (st, todo) = req_json(
        &app,
        "POST",
        "/api/v1/todos",
        Some(&admin_token),
        Some(json!({
            "title": "Ship Phase 1",
            "priority": 3,
            "tag_ids": [tag_id]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let todo_id = todo["id"].as_str().unwrap().to_string();

    let (st, inbox_list) =
        req_json(&app, "GET", "/api/v1/todos?view=inbox", Some(&admin_token), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(inbox_list.as_array().unwrap().len(), 1);

    let (st, done_todo) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/todos/{todo_id}"),
        Some(&admin_token),
        Some(json!({"status": "done"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(done_todo["completed_at"].as_i64().is_some());

    // 6. Strict multi-user isolation: Alice cannot see or touch Admin's data
    let (st, alice_notes) = req_json(&app, "GET", "/api/v1/notes", Some(&alice_token), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(alice_notes.as_array().unwrap().len(), 0);

    let (st, _) = req_json(
        &app,
        "GET",
        &format!("/api/v1/notes/{note_id}"),
        Some(&alice_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let (st, _) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/todos/{todo_id}"),
        Some(&alice_token),
        Some(json!({"title": "Hacked"})),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 7. Attachment upload + isolation check
    let boundary = "----mytodoboundary123";
    let multipart_body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"hello.png\"\r\nContent-Type: image/png\r\n\r\nPNGDATA\r\n--{boundary}--\r\n"
    );
    let upload_req = Request::builder()
        .method("POST")
        .uri("/api/v1/attachments")
        .header(header::AUTHORIZATION, format!("Bearer {admin_token}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(multipart_body))
        .unwrap();
    let upload_resp = app.clone().oneshot(upload_req).await.unwrap();
    assert_eq!(upload_resp.status(), StatusCode::CREATED);
    let att_val = json_body(upload_resp).await;
    let att_url = att_val["url"].as_str().unwrap().to_string();

    // Admin can fetch attachment
    let get_att = Request::builder()
        .method("GET")
        .uri(&att_url)
        .header(header::AUTHORIZATION, format!("Bearer {admin_token}"))
        .body(Body::empty())
        .unwrap();
    let get_att_resp = app.clone().oneshot(get_att).await.unwrap();
    assert_eq!(get_att_resp.status(), StatusCode::OK);

    // Alice cannot fetch Admin's attachment
    let alice_att = Request::builder()
        .method("GET")
        .uri(&att_url)
        .header(header::AUTHORIZATION, format!("Bearer {alice_token}"))
        .body(Body::empty())
        .unwrap();
    let alice_att_resp = app.clone().oneshot(alice_att).await.unwrap();
    assert_eq!(alice_att_resp.status(), StatusCode::NOT_FOUND);

    // 8. Logout-others invalidates other sessions
    let (st, admin_login2) = req_json(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "admin", "password": "secret_admin_password"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let admin_token2 = admin_login2["token"].as_str().unwrap().to_string();

    let (st, _) = req_json(
        &app,
        "POST",
        "/api/v1/auth/logout-others",
        Some(&admin_token2),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _) = req_json(&app, "GET", "/api/v1/auth/me", Some(&admin_token), None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    let (st, _) = req_json(&app, "GET", "/api/v1/auth/me", Some(&admin_token2), None).await;
    assert_eq!(st, StatusCode::OK);
}
