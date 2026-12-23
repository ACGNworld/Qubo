use axum::{
    body::Body,
    http::{header, Request, StatusCode},
};
use chrono::Utc;
use http_body_util::BodyExt;
use qubo_backend::{build_app, config::AppConfig, db::init_pool, state::AppState};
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
        admin_password: Some("secret_admin_password".to_string()),
        allow_register_default: true,
        cookie_secure: false,
        max_upload_bytes: 5 * 1024 * 1024,
        max_drive_upload_bytes: 20 * 1024 * 1024,
        default_drive_quota_bytes: 100 * 1024 * 1024,
    };
    let pool = init_pool(&config).await.expect("init pool");
    let state = AppState::new(pool, config);
    (build_app(state), tmp)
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
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, val)
}

#[tokio::test]
async fn todo_groups_and_steps_end_to_end() {
    let (app, _tmp) = test_app().await;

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

    // 1. Create category & group
    let (st, cat) = req_json(
        &app,
        "POST",
        "/api/v1/todo-categories",
        Some(&admin_token),
        Some(json!({"name": "项目推进"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let cat_id = cat["id"].as_str().unwrap().to_string();

    let (st, grp) = req_json(
        &app,
        "POST",
        "/api/v1/todo-groups",
        Some(&admin_token),
        Some(json!({"name": "本周重点", "category_id": cat_id})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let group_id = grp["id"].as_str().unwrap().to_string();
    assert_eq!(grp["is_collapsed"], false);

    // Update group collapse state
    let (st, grp_upd) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/todo-groups/{group_id}"),
        Some(&admin_token),
        Some(json!({"is_collapsed": true, "name": "核心里程碑"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(grp_upd["is_collapsed"], true);
    assert_eq!(grp_upd["name"], "核心里程碑");

    // Bob cannot update or delete Admin's group
    let (st, _) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/todo-groups/{group_id}"),
        Some(&bob_token),
        Some(json!({"name": "Hacked"})),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 2. Create recurring todo with group_id + initial steps
    let due_now = Utc::now().timestamp_millis() + 60_000;
    let (st, todo) = req_json(
        &app,
        "POST",
        "/api/v1/todos",
        Some(&admin_token),
        Some(json!({
            "title": "发布新版本",
            "group_id": group_id,
            "due_at": due_now,
            "repeat_rule": "daily",
            "steps": [
                {"title": "运行集成测试", "is_done": true},
                {"title": "核对数据库迁移脚本"}
            ]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let todo_id = todo["id"].as_str().unwrap().to_string();
    // Auto-inherited category_id from group
    assert_eq!(todo["category_id"], cat_id);
    assert_eq!(todo["group_id"], group_id);
    assert_eq!(todo["steps"].as_array().unwrap().len(), 2);

    // 3. Add, update, and search a step
    let (st, new_step) = req_json(
        &app,
        "POST",
        &format!("/api/v1/todos/{todo_id}/steps"),
        Some(&admin_token),
        Some(json!({"title": "通知运维检查证书"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let step3_id = new_step["id"].as_str().unwrap().to_string();

    let (st, upd_step) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/todos/{todo_id}/steps/{step3_id}"),
        Some(&admin_token),
        Some(json!({"is_done": true})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(upd_step["is_done"], true);

    // FTS5 Chinese search hits step title
    let (st, search_res) = req_json(
        &app,
        "GET",
        "/api/v1/search?q=%E6%A3%80%E6%9F%A5%E8%AF%81%E4%B9%A6",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let hits = search_res.as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["id"], todo_id);

    // Bob cannot add step to Admin's todo
    let (st, _) = req_json(
        &app,
        "POST",
        &format!("/api/v1/todos/{todo_id}/steps"),
        Some(&bob_token),
        Some(json!({"title": "Unauthorized"})),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 4. Filter todos by group_id
    let (st, grouped_list) = req_json(
        &app,
        "GET",
        &format!("/api/v1/todos?group_id={group_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(grouped_list.as_array().unwrap().len(), 1);

    // 5. Complete recurring todo -> spawns next instance with group_id and steps reset to false
    let (st, _) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/todos/{todo_id}"),
        Some(&admin_token),
        Some(json!({"status": "done"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, pending_list) = req_json(
        &app,
        "GET",
        "/api/v1/todos?view=all",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let arr = pending_list.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    let next_todo = &arr[0];
    assert_ne!(next_todo["id"], todo_id);
    assert_eq!(next_todo["group_id"], group_id);
    let next_steps = next_todo["steps"].as_array().unwrap();
    assert_eq!(next_steps.len(), 3);
    assert!(next_steps.iter().all(|s| s["is_done"] == false));

    // 6. Delete group -> todo remains intact with group_id = null
    let (st, _) = req_json(
        &app,
        "DELETE",
        &format!("/api/v1/todo-groups/{group_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let next_id = next_todo["id"].as_str().unwrap();
    let (st, after_del) = req_json(
        &app,
        "GET",
        &format!("/api/v1/todos/{next_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(after_del["group_id"].is_null());

    // 7. Regression: omitted fields stay intact, explicit JSON `null` clears due_at/repeat_rule/category_id
    assert!(after_del["due_at"].as_i64().is_some());
    let (st, kept) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/todos/{next_id}"),
        Some(&admin_token),
        Some(json!({"title": "发布新版本 (改标题)"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(kept["due_at"], after_del["due_at"]);
    assert_eq!(kept["repeat_rule"], "daily");

    let (st, cleared) = req_json(
        &app,
        "PATCH",
        &format!("/api/v1/todos/{next_id}"),
        Some(&admin_token),
        Some(json!({
            "due_at": null,
            "remind_at": null,
            "repeat_rule": null,
            "category_id": null
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(cleared["due_at"].is_null());
    assert!(cleared["remind_at"].is_null());
    assert!(cleared["repeat_rule"].is_null());
    assert!(cleared["category_id"].is_null());
}
