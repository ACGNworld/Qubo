export type UserRole = 'admin' | 'user';

export interface UserInfo {
  id: string;
  username: string;
  role: UserRole;
  is_active: boolean;
  storage_quota_bytes?: number | null;
  storage_used_bytes?: number;
  created_at: number;
  updated_at: number;
}

export interface AuthConfig {
  allow_register: boolean;
}

export interface AuthResponse {
  token: string;
  expires_at: number;
  user: UserInfo;
}

export interface Folder {
  id: string;
  name: string;
  parent_id: string | null;
  sort_order: number;
  created_at: number;
  updated_at: number;
}

export interface Tag {
  id: string;
  name: string;
  color: string;
  created_at: number;
}

export interface Note {
  id: string;
  title: string;
  content_md: string;
  folder_id: string | null;
  is_pinned: boolean;
  is_archived: boolean;
  version: number;
  deleted_at: number | null;
  created_at: number;
  updated_at: number;
  tags: Tag[];
}

export interface LinkedNoteSummary {
  id: string;
  title: string;
  updated_at: number;
}

export interface LinkedTodoSummary {
  id: string;
  title: string;
  status: TodoStatus;
  priority: number;
  due_at: number | null;
}

export interface LinkedDriveItemSummary {
  id: string;
  parent_id: string | null;
  item_type: 'folder' | 'file';
  name: string;
  mime_type: string;
  size: number;
  updated_at: number;
}

export interface NoteLinksResponse {
  outgoing_notes: LinkedNoteSummary[];
  incoming_notes: LinkedNoteSummary[];
  linked_todos: LinkedTodoSummary[];
  linked_drive_items: LinkedDriveItemSummary[];
}

export interface NoteTask {
  id: string;
  note_id: string;
  note_title: string;
  line_number: number;
  task_hash: string;
  content: string;
  is_done: boolean;
  updated_at: number;
}

export interface TodoCategory {
  id: string;
  name: string;
  color: string;
  sort_order: number;
  created_at: number;
}

export interface TodoGroup {
  id: string;
  category_id: string | null;
  name: string;
  sort_order: number;
  is_collapsed: boolean;
  created_at: number;
  updated_at: number;
}

export interface TodoStep {
  id: string;
  todo_id: string;
  title: string;
  is_done: boolean;
  sort_order: number;
  created_at: number;
  updated_at: number;
}

export interface InlineStepInput {
  title: string;
  is_done?: boolean;
  sort_order?: number;
}

export type TodoStatus = 'pending' | 'done';

export interface Todo {
  id: string;
  title: string;
  description: string;
  status: TodoStatus;
  priority: number;
  due_at: number | null;
  remind_at: number | null;
  repeat_rule: string | null;
  category_id: string | null;
  group_id: string | null;
  is_archived: boolean;
  version: number;
  completed_at: number | null;
  deleted_at: number | null;
  created_at: number;
  updated_at: number;
  tags: Tag[];
  linked_notes: LinkedNoteSummary[];
  linked_drive_items: LinkedDriveItemSummary[];
  steps: TodoStep[];
}

export interface Attachment {
  id: string;
  filename: string;
  url: string;
  mime_type: string;
  size: number;
  created_at: number;
}

export interface SystemSettings {
  allow_register: boolean;
  default_drive_quota_bytes: number;
}

export interface SearchResultItem {
  entity_type: 'note' | 'todo' | 'drive';
  id: string;
  title: string;
  snippet: string;
  is_archived: boolean;
  status: TodoStatus | null;
  priority: number | null;
  updated_at: number;
  tags: Tag[];
  parent_id?: string | null;
  item_type?: 'folder' | 'file';
  mime_type?: string;
  size?: number;
}

export interface TrashItem {
  entity_type: 'note' | 'todo' | 'drive';
  id: string;
  title: string;
  snippet: string;
  deleted_at: number;
  updated_at: number;
  item_type?: 'folder' | 'file';
  mime_type?: string;
  size?: number;
}

export interface NoteShare {
  id: string;
  note_id: string;
  share_token: string;
  expires_at: number | null;
  created_at: number;
}

export interface PublicShareNote {
  title: string;
  content_md: string;
  updated_at: number;
  expires_at: number | null;
}

export interface SmtpConfig {
  enabled: boolean;
  host: string;
  port: number;
  username: string;
  password: string;
  from_email: string;
  to_email: string;
}

export type ThemeMode = 'system' | 'light' | 'dark';

export interface UserSettings {
  theme: ThemeMode;
  default_remind_minutes_before: number;
  web_notification_enabled: boolean;
  bark_url: string;
  webhook_url: string;
  smtp: SmtpConfig;
}

export interface DueReminder {
  todo_id: string;
  title: string;
  description: string;
  due_at: number | null;
  remind_at: number;
}

export interface OrphanCleanupResult {
  deleted_count: number;
  freed_bytes: number;
}

// ==================== Cloud Drive ====================

export type DriveItemType = 'folder' | 'file';

export interface DriveItem {
  id: string;
  parent_id: string | null;
  item_type: DriveItemType;
  name: string;
  mime_type: string;
  size: number;
  sha256: string;
  has_share: boolean;
  deleted_at: number | null;
  created_at: number;
  updated_at: number;
}

export interface DriveBreadcrumb {
  id: string;
  name: string;
}

export interface DriveListResponse {
  parent_id: string | null;
  breadcrumbs: DriveBreadcrumb[];
  items: DriveItem[];
}

export interface DriveFolderTreeNode {
  id: string;
  parent_id: string | null;
  name: string;
  created_at: number;
  updated_at: number;
}

export interface DriveQuota {
  used_bytes: number;
  active_bytes: number;
  trash_bytes: number;
  quota_bytes: number;
  is_custom_quota: boolean;
  file_count: number;
  folder_count: number;
  max_upload_bytes: number;
}

export interface DriveShare {
  id: string;
  item_id: string;
  item_name: string;
  item_type: DriveItemType;
  item_size: number;
  item_mime_type: string;
  share_token: string;
  has_password: boolean;
  expires_at: number | null;
  download_count: number;
  created_at: number;
  updated_at: number;
}

export interface DriveItemDetail {
  item: DriveItem;
  breadcrumbs: DriveBreadcrumb[];
  share: DriveShare | null;
  linked_notes: LinkedNoteSummary[];
  linked_todos: LinkedTodoSummary[];
}

export interface PublicDriveShare {
  share_token: string;
  item_id: string;
  item_type: DriveItemType;
  name: string;
  mime_type: string;
  size: number;
  updated_at: number;
  expires_at: number | null;
  download_count: number;
  requires_password: boolean;
  verified: boolean;
}

export interface PublicDriveItem {
  id: string;
  parent_id: string | null;
  item_type: DriveItemType;
  name: string;
  mime_type: string;
  size: number;
  updated_at: number;
}

export interface PublicDriveListResponse {
  folder_id: string;
  breadcrumbs: DriveBreadcrumb[];
  items: PublicDriveItem[];
}
