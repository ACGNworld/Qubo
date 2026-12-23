pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod markdown;
pub mod models;
pub mod openapi;
pub mod rate_limit;
pub mod recurrence;
pub mod routes;
pub mod scheduler;
pub mod search;
pub mod state;

use axum::{
    extract::{DefaultBodyLimit, Request},
    http::{header, HeaderName, HeaderValue},
    middleware::{self, Next},
    response::Response,
    routing::{delete, get, patch, post, put},
    Json, Router,
};
use tower_http::{
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};
use utoipa::OpenApi;

use crate::{openapi::ApiDoc, state::AppState};

async fn openapi_json() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}

async fn security_headers(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers
        .entry(HeaderName::from_static("x-frame-options"))
        .or_insert(HeaderValue::from_static("SAMEORIGIN"));
    headers
        .entry(HeaderName::from_static("referrer-policy"))
        .or_insert(HeaderValue::from_static(
            "strict-origin-when-cross-origin",
        ));
    headers
        .entry(HeaderName::from_static("permissions-policy"))
        .or_insert(HeaderValue::from_static(
            "camera=(), microphone=(), geolocation=()",
        ));
    headers
        .entry(header::X_CONTENT_TYPE_OPTIONS)
        .or_insert(HeaderValue::from_static("nosniff"));
    resp
}

pub fn build_app(state: AppState) -> Router {
    let max_body = state.config.max_upload_bytes + 1024 * 1024;
    let max_drive_body = state
        .config
        .max_drive_upload_bytes
        .saturating_add(4 * 1024 * 1024);

    let drive_upload_router = Router::new()
        .route("/drive/files", post(routes::drive::upload_drive_files))
        .layer(DefaultBodyLimit::max(max_drive_body));

    let api_router = Router::new()
        .route("/health", get(routes::health::health_check))
        .route("/openapi.json", get(openapi_json))
        .route("/auth/config", get(routes::auth::get_auth_config))
        .route("/auth/login", post(routes::auth::login))
        .route("/auth/register", post(routes::auth::register))
        .route("/auth/me", get(routes::auth::me))
        .route("/auth/logout", post(routes::auth::logout))
        .route("/auth/logout-others", post(routes::auth::logout_others))
        .route("/auth/password", put(routes::auth::change_password))
        .route(
            "/admin/users",
            get(routes::admin::list_users).post(routes::admin::create_user),
        )
        .route("/admin/users/{id}", patch(routes::admin::update_user))
        .route(
            "/admin/settings",
            get(routes::admin::get_settings).patch(routes::admin::update_settings),
        )
        .route(
            "/folders",
            get(routes::folders::list_folders).post(routes::folders::create_folder),
        )
        .route(
            "/folders/{id}",
            patch(routes::folders::update_folder).delete(routes::folders::delete_folder),
        )
        .route(
            "/tags",
            get(routes::tags::list_tags).post(routes::tags::create_tag),
        )
        .route(
            "/tags/{id}",
            patch(routes::tags::update_tag).delete(routes::tags::delete_tag),
        )
        .route(
            "/notes",
            get(routes::notes::list_notes).post(routes::notes::create_note),
        )
        .route(
            "/notes/{id}",
            get(routes::notes::get_note)
                .patch(routes::notes::update_note)
                .delete(routes::notes::delete_note),
        )
        .route("/notes/{id}/links", get(routes::notes::get_note_links))
        .route(
            "/notes/{id}/share",
            get(routes::shares::get_note_share)
                .post(routes::shares::create_or_update_note_share)
                .delete(routes::shares::revoke_note_share),
        )
        .route("/note-tasks", get(routes::note_tasks::list_note_tasks))
        .route(
            "/note-tasks/{id}",
            patch(routes::note_tasks::update_note_task),
        )
        .route(
            "/todo-categories",
            get(routes::todos::list_categories).post(routes::todos::create_category),
        )
        .route(
            "/todo-categories/{id}",
            patch(routes::todos::update_category).delete(routes::todos::delete_category),
        )
        .route(
            "/todo-groups",
            get(routes::todos::list_groups).post(routes::todos::create_group),
        )
        .route(
            "/todo-groups/{id}",
            patch(routes::todos::update_group).delete(routes::todos::delete_group),
        )
        .route(
            "/todos",
            get(routes::todos::list_todos).post(routes::todos::create_todo),
        )
        .route(
            "/todos/{id}",
            get(routes::todos::get_todo)
                .patch(routes::todos::update_todo)
                .delete(routes::todos::delete_todo),
        )
        .route("/todos/{id}/steps", post(routes::todos::create_step))
        .route(
            "/todos/{id}/steps/{step_id}",
            patch(routes::todos::update_step).delete(routes::todos::delete_step),
        )
        .route("/search", get(routes::search::search_all))
        .route(
            "/trash",
            get(routes::trash::list_trash).delete(routes::trash::empty_trash),
        )
        .route("/trash/restore", post(routes::trash::restore_trash_item))
        .route(
            "/trash/{entity_type}/{id}",
            delete(routes::trash::purge_trash_item),
        )
        .route("/public/shares/{token}", get(routes::shares::get_public_share))
        .route(
            "/public/shares/{token}/attachments/{att_id}",
            get(routes::shares::get_public_share_attachment),
        )
        .route(
            "/public/shares/{token}/drive-files/{file_id}/content",
            get(routes::shares::get_public_share_drive_file),
        )
        .route("/export", get(routes::export::export_zip))
        .route(
            "/settings/me",
            get(routes::settings::get_my_settings).patch(routes::settings::update_my_settings),
        )
        .route(
            "/settings/test-notification",
            post(routes::settings::test_notification),
        )
        .route(
            "/reminders/due",
            get(routes::settings::poll_due_web_reminders),
        )
        .route("/attachments", post(routes::attachments::upload_attachment))
        .route(
            "/attachments/orphans",
            get(routes::attachments::list_orphan_attachments),
        )
        .route(
            "/attachments/orphans/cleanup",
            post(routes::attachments::cleanup_orphan_attachments),
        )
        .route(
            "/attachments/{id}",
            get(routes::attachments::get_attachment)
                .delete(routes::attachments::delete_attachment),
        )
        // Cloud Drive routes
        .route("/drive/quota", get(routes::drive::get_drive_quota))
        .route("/drive/items", get(routes::drive::list_drive_items))
        .route(
            "/drive/folders/tree",
            get(routes::drive::get_drive_folder_tree),
        )
        .route("/drive/folders", post(routes::drive::create_drive_folder))
        .route(
            "/drive/items/batch/move",
            post(routes::drive::batch_move_drive_items),
        )
        .route(
            "/drive/items/batch/delete",
            post(routes::drive::batch_delete_drive_items),
        )
        .route(
            "/drive/items/batch/download",
            post(routes::drive::batch_download_drive_items),
        )
        .route(
            "/drive/items/{id}",
            get(routes::drive::get_drive_item_detail)
                .patch(routes::drive::update_drive_item)
                .delete(routes::drive::delete_drive_item),
        )
        .route(
            "/drive/files/{id}/content",
            get(routes::drive::get_drive_file_content),
        )
        .route("/drive/shares", get(routes::drive_shares::list_drive_shares))
        .route(
            "/drive/items/{id}/share",
            get(routes::drive_shares::get_drive_item_share)
                .post(routes::drive_shares::create_or_update_drive_share)
                .delete(routes::drive_shares::revoke_drive_share),
        )
        .route(
            "/public/drive-shares/{token}",
            get(routes::drive_shares::get_public_drive_share),
        )
        .route(
            "/public/drive-shares/{token}/verify",
            post(routes::drive_shares::verify_public_drive_share),
        )
        .route(
            "/public/drive-shares/{token}/children",
            get(routes::drive_shares::list_public_drive_share_children),
        )
        .route(
            "/public/drive-shares/{token}/files/{file_id}/content",
            get(routes::drive_shares::get_public_drive_share_file_content),
        )
        .route(
            "/public/drive-shares/{token}/download-zip",
            get(routes::drive_shares::download_public_drive_share_zip),
        )
        .layer(DefaultBodyLimit::max(max_body))
        .merge(drive_upload_router);

    let mut app = Router::new()
        .nest("/api/v1", api_router)
        .with_state(state.clone())
        .layer(middleware::from_fn(security_headers))
        .layer(TraceLayer::new_for_http());

    if let Some(ref static_dir) = state.config.static_dir {
        if static_dir.exists() {
            let index_file = static_dir.join("index.html");
            let serve_dir = ServeDir::new(static_dir).not_found_service(ServeFile::new(index_file));
            app = app.fallback_service(serve_dir);
        }
    }

    app
}
