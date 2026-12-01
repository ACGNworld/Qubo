use utoipa::{
    openapi::security::{ApiKey, ApiKeyValue, HttpAuthScheme, HttpBuilder, SecurityScheme},
    Modify, OpenApi,
};

use crate::{error, models, routes};

struct SecurityAddon;

impl Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = openapi.components.as_mut() {
            components.add_security_scheme(
                "bearer_auth",
                SecurityScheme::Http(
                    HttpBuilder::new()
                        .scheme(HttpAuthScheme::Bearer)
                        .bearer_format("SessionToken")
                        .build(),
                ),
            );
            components.add_security_scheme(
                "cookie_auth",
                SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new("mytodo_session"))),
            );
        }
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "MyTodo & Notes API",
        version = "0.1.0",
        description = "Lightweight self-hosted multi-user notes & todos API"
    ),
    modifiers(&SecurityAddon),
    paths(
        routes::health::health_check,
        routes::auth::get_auth_config,
        routes::auth::login,
        routes::auth::register,
        routes::auth::me,
        routes::auth::logout,
        routes::auth::logout_others,
        routes::auth::change_password,
        routes::admin::list_users,
        routes::admin::create_user,
        routes::admin::update_user,
        routes::admin::get_settings,
        routes::admin::update_settings,
        routes::folders::list_folders,
        routes::folders::create_folder,
        routes::folders::update_folder,
        routes::folders::delete_folder,
        routes::tags::list_tags,
        routes::tags::create_tag,
        routes::tags::update_tag,
        routes::tags::delete_tag,
        routes::notes::list_notes,
        routes::notes::create_note,
        routes::notes::get_note,
        routes::notes::update_note,
        routes::notes::delete_note,
        routes::notes::get_note_links,
        routes::note_tasks::list_note_tasks,
        routes::note_tasks::update_note_task,
        routes::todos::list_categories,
        routes::todos::create_category,
        routes::todos::update_category,
        routes::todos::delete_category,
        routes::todos::list_todos,
        routes::todos::create_todo,
        routes::todos::get_todo,
        routes::todos::update_todo,
        routes::todos::delete_todo,
        routes::search::search_all,
        routes::trash::list_trash,
        routes::trash::restore_trash_item,
        routes::trash::purge_trash_item,
        routes::trash::empty_trash,
        routes::shares::get_note_share,
        routes::shares::create_or_update_note_share,
        routes::shares::revoke_note_share,
        routes::shares::get_public_share,
        routes::shares::get_public_share_attachment,
        routes::export::export_zip,
        routes::settings::get_my_settings,
        routes::settings::update_my_settings,
        routes::settings::test_notification,
        routes::settings::poll_due_web_reminders,
        routes::attachments::upload_attachment,
        routes::attachments::get_attachment,
        routes::attachments::delete_attachment,
        routes::attachments::list_orphan_attachments,
        routes::attachments::cleanup_orphan_attachments,
    ),
    components(schemas(
        error::ErrorBody,
        error::ErrorDetail,
        models::HealthResponse,
        models::OkResponse,
        models::UserInfo,
        models::AuthConfigResponse,
        models::LoginRequest,
        models::RegisterRequest,
        models::AuthResponse,
        models::ChangePasswordRequest,
        models::AdminCreateUserRequest,
        models::AdminUpdateUserRequest,
        models::SystemSettingsDto,
        models::UpdateSystemSettingsRequest,
        models::FolderDto,
        models::CreateFolderRequest,
        models::UpdateFolderRequest,
        models::TagDto,
        models::CreateTagRequest,
        models::UpdateTagRequest,
        models::NoteDto,
        models::CreateNoteRequest,
        models::UpdateNoteRequest,
        models::LinkedNoteSummary,
        models::LinkedTodoSummary,
        models::NoteLinksResponse,
        models::NoteTaskDto,
        models::UpdateNoteTaskRequest,
        models::TodoCategoryDto,
        models::CreateTodoCategoryRequest,
        models::UpdateTodoCategoryRequest,
        models::TodoDto,
        models::CreateTodoRequest,
        models::UpdateTodoRequest,
        models::SearchResultItem,
        models::TrashItemDto,
        models::TrashRestoreRequest,
        models::NoteShareDto,
        models::CreateShareRequest,
        models::PublicShareNoteDto,
        models::SmtpConfigDto,
        models::UserSettingsDto,
        models::UpdateUserSettingsRequest,
        models::TestNotificationRequest,
        models::DueReminderDto,
        models::OrphanCleanupResponse,
        models::AttachmentDto,
    ))
)]
pub struct ApiDoc;
