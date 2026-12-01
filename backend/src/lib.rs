pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod markdown;
pub mod models;
pub mod openapi;
pub mod recurrence;
pub mod routes;
pub mod scheduler;
pub mod search;
pub mod state;

use axum::{
    extract::DefaultBodyLimit,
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

pub fn build_app(state: AppState) -> Router {
    let max_body = state.config.max_upload_bytes + 1024 * 1024;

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
        .layer(DefaultBodyLimit::max(max_body));

    let mut app = Router::new()
        .nest("/api/v1", api_router)
        .with_state(state.clone())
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
