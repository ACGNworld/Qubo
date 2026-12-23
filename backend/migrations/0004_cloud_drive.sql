-- Phase 4 Schema: Lightweight Cloud Drive, Shares, Storage Quota, and Note/Todo Links

ALTER TABLE users ADD COLUMN storage_quota_bytes INTEGER;

CREATE TABLE IF NOT EXISTS drive_items (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    parent_id TEXT REFERENCES drive_items(id) ON DELETE CASCADE,
    item_type TEXT NOT NULL CHECK (item_type IN ('folder', 'file')),
    name TEXT NOT NULL,
    storage_path TEXT,
    mime_type TEXT NOT NULL DEFAULT '',
    size INTEGER NOT NULL DEFAULT 0,
    sha256 TEXT NOT NULL DEFAULT '',
    deleted_at INTEGER,
    deleted_root_id TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_drive_items_parent
    ON drive_items(user_id, deleted_at, parent_id, item_type, name COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS idx_drive_items_deleted_root
    ON drive_items(user_id, deleted_root_id);
CREATE INDEX IF NOT EXISTS idx_drive_items_quota
    ON drive_items(user_id, item_type);
CREATE INDEX IF NOT EXISTS idx_drive_items_trash
    ON drive_items(user_id, deleted_at, deleted_root_id);

CREATE TABLE IF NOT EXISTS drive_shares (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    item_id TEXT NOT NULL UNIQUE REFERENCES drive_items(id) ON DELETE CASCADE,
    share_token TEXT NOT NULL UNIQUE,
    password_hash TEXT,
    expires_at INTEGER,
    download_count INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_drive_shares_token ON drive_shares(share_token);
CREATE INDEX IF NOT EXISTS idx_drive_shares_user ON drive_shares(user_id, created_at DESC);

CREATE TABLE IF NOT EXISTS note_drive_links (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
    drive_item_id TEXT NOT NULL REFERENCES drive_items(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (note_id, drive_item_id)
);

CREATE INDEX IF NOT EXISTS idx_note_drive_links_item ON note_drive_links(drive_item_id);

CREATE TABLE IF NOT EXISTS todo_drive_links (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    todo_id TEXT NOT NULL REFERENCES todos(id) ON DELETE CASCADE,
    drive_item_id TEXT NOT NULL REFERENCES drive_items(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (todo_id, drive_item_id)
);

CREATE INDEX IF NOT EXISTS idx_todo_drive_links_item ON todo_drive_links(drive_item_id);
