use serde::{Deserialize, Deserializer, Serialize};
use utoipa::ToSchema;

/// Differentiates an omitted JSON field (`None`) from an explicit `null` (`Some(None)`).
fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct UserInfo {
    pub id: String,
    pub username: String,
    pub role: String,
    pub is_active: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthConfigResponse {
    pub allow_register: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub device_info: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RegisterRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthResponse {
    pub token: String,
    pub expires_at: i64,
    pub user: UserInfo,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ChangePasswordRequest {
    pub old_password: String,
    pub new_password: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AdminCreateUserRequest {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AdminUpdateUserRequest {
    #[serde(default)]
    pub is_active: Option<bool>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SystemSettingsDto {
    pub allow_register: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateSystemSettingsRequest {
    pub allow_register: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct FolderDto {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateFolderRequest {
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateFolderRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub parent_id: Option<Option<String>>,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct TagDto {
    pub id: String,
    pub name: String,
    pub color: String,
    pub created_at: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateTagRequest {
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateTagRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NoteDto {
    pub id: String,
    pub title: String,
    pub content_md: String,
    pub folder_id: Option<String>,
    pub is_pinned: bool,
    pub is_archived: bool,
    pub version: i64,
    pub deleted_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub tags: Vec<TagDto>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateNoteRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content_md: Option<String>,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub is_pinned: Option<bool>,
    #[serde(default)]
    pub tag_ids: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateNoteRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content_md: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub folder_id: Option<Option<String>>,
    #[serde(default)]
    pub is_pinned: Option<bool>,
    #[serde(default)]
    pub is_archived: Option<bool>,
    #[serde(default)]
    pub tag_ids: Option<Vec<String>>,
    #[serde(default)]
    pub expected_version: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct TodoCategoryDto {
    pub id: String,
    pub name: String,
    pub color: String,
    pub sort_order: i64,
    pub created_at: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateTodoCategoryRequest {
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateTodoCategoryRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LinkedNoteSummary {
    pub id: String,
    pub title: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LinkedTodoSummary {
    pub id: String,
    pub title: String,
    pub status: String,
    pub priority: i64,
    pub due_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NoteLinksResponse {
    pub outgoing_notes: Vec<LinkedNoteSummary>,
    pub incoming_notes: Vec<LinkedNoteSummary>,
    pub linked_todos: Vec<LinkedTodoSummary>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TodoGroupDto {
    pub id: String,
    pub category_id: Option<String>,
    pub name: String,
    pub sort_order: i64,
    pub is_collapsed: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateTodoGroupRequest {
    pub name: String,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateTodoGroupRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub category_id: Option<Option<String>>,
    #[serde(default)]
    pub sort_order: Option<i64>,
    #[serde(default)]
    pub is_collapsed: Option<bool>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TodoStepDto {
    pub id: String,
    pub todo_id: String,
    pub title: String,
    pub is_done: bool,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct InlineStepInput {
    pub title: String,
    #[serde(default)]
    pub is_done: Option<bool>,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateTodoStepRequest {
    pub title: String,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateTodoStepRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub is_done: Option<bool>,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TodoDto {
    pub id: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub priority: i64,
    pub due_at: Option<i64>,
    pub remind_at: Option<i64>,
    pub repeat_rule: Option<String>,
    pub category_id: Option<String>,
    pub group_id: Option<String>,
    pub is_archived: bool,
    pub version: i64,
    pub completed_at: Option<i64>,
    pub deleted_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub tags: Vec<TagDto>,
    pub linked_notes: Vec<LinkedNoteSummary>,
    pub steps: Vec<TodoStepDto>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateTodoRequest {
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub priority: Option<i64>,
    #[serde(default)]
    pub due_at: Option<i64>,
    #[serde(default)]
    pub remind_at: Option<i64>,
    #[serde(default)]
    pub repeat_rule: Option<String>,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub tag_ids: Option<Vec<String>>,
    #[serde(default)]
    pub linked_note_ids: Option<Vec<String>>,
    #[serde(default)]
    pub steps: Option<Vec<InlineStepInput>>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateTodoRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub priority: Option<i64>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub due_at: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub remind_at: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub repeat_rule: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub category_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub group_id: Option<Option<String>>,
    #[serde(default)]
    pub is_archived: Option<bool>,
    #[serde(default)]
    pub tag_ids: Option<Vec<String>>,
    #[serde(default)]
    pub linked_note_ids: Option<Vec<String>>,
    #[serde(default)]
    pub expected_version: Option<i64>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NoteTaskDto {
    pub id: String,
    pub note_id: String,
    pub note_title: String,
    pub line_number: i64,
    pub task_hash: String,
    pub content: String,
    pub is_done: bool,
    pub updated_at: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateNoteTaskRequest {
    pub is_done: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SearchResultItem {
    pub entity_type: String,
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub is_archived: bool,
    pub status: Option<String>,
    pub priority: Option<i64>,
    pub updated_at: i64,
    pub tags: Vec<TagDto>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TrashItemDto {
    pub entity_type: String,
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub deleted_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TrashRestoreRequest {
    pub entity_type: String,
    pub id: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NoteShareDto {
    pub id: String,
    pub note_id: String,
    pub share_token: String,
    pub expires_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateShareRequest {
    #[serde(default)]
    pub expires_at: Option<i64>,
    #[serde(default)]
    pub regenerate: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PublicShareNoteDto {
    pub title: String,
    pub content_md: String,
    pub updated_at: i64,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
pub struct SmtpConfigDto {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_smtp_port")]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub from_email: String,
    #[serde(default)]
    pub to_email: String,
}

fn default_smtp_port() -> u16 {
    587
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UserSettingsDto {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_remind_minutes")]
    pub default_remind_minutes_before: i64,
    #[serde(default)]
    pub web_notification_enabled: bool,
    #[serde(default)]
    pub bark_url: String,
    #[serde(default)]
    pub webhook_url: String,
    #[serde(default)]
    pub smtp: SmtpConfigDto,
}

fn default_theme() -> String {
    "system".to_string()
}

fn default_remind_minutes() -> i64 {
    15
}

impl Default for UserSettingsDto {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            default_remind_minutes_before: default_remind_minutes(),
            web_notification_enabled: false,
            bark_url: String::new(),
            webhook_url: String::new(),
            smtp: SmtpConfigDto::default(),
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateUserSettingsRequest {
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default)]
    pub default_remind_minutes_before: Option<i64>,
    #[serde(default)]
    pub web_notification_enabled: Option<bool>,
    #[serde(default)]
    pub bark_url: Option<String>,
    #[serde(default)]
    pub webhook_url: Option<String>,
    #[serde(default)]
    pub smtp: Option<SmtpConfigDto>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TestNotificationRequest {
    pub channel: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DueReminderDto {
    pub todo_id: String,
    pub title: String,
    pub description: String,
    pub due_at: Option<i64>,
    pub remind_at: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OrphanCleanupResponse {
    pub deleted_count: usize,
    pub freed_bytes: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AttachmentDto {
    pub id: String,
    pub filename: String,
    pub url: String,
    pub mime_type: String,
    pub size: i64,
    pub created_at: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OkResponse {
    pub ok: bool,
}
