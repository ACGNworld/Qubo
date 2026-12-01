-- Phase 2 & Phase 3 Schema: Note Tasks, Links, Shares, Reminders, FTS5 Search

CREATE TABLE IF NOT EXISTS note_tasks (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
    line_number INTEGER NOT NULL,
    task_hash TEXT NOT NULL,
    content TEXT NOT NULL,
    is_done INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_note_tasks_user ON note_tasks(user_id, is_done, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_note_tasks_note ON note_tasks(note_id, line_number);

CREATE TABLE IF NOT EXISTS note_todo_links (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
    todo_id TEXT NOT NULL REFERENCES todos(id) ON DELETE CASCADE,
    link_type TEXT NOT NULL CHECK (link_type IN ('todo_ref', 'note_mention')),
    created_at INTEGER NOT NULL,
    UNIQUE(note_id, todo_id, link_type)
);

CREATE INDEX IF NOT EXISTS idx_note_todo_links_note ON note_todo_links(note_id);
CREATE INDEX IF NOT EXISTS idx_note_todo_links_todo ON note_todo_links(todo_id);

CREATE TABLE IF NOT EXISTS note_links (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    source_note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
    target_note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (source_note_id, target_note_id)
);

CREATE INDEX IF NOT EXISTS idx_note_links_target ON note_links(target_note_id);

CREATE TABLE IF NOT EXISTS note_shares (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    note_id TEXT NOT NULL UNIQUE REFERENCES notes(id) ON DELETE CASCADE,
    share_token TEXT NOT NULL UNIQUE,
    expires_at INTEGER,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_note_shares_token ON note_shares(share_token);

CREATE TABLE IF NOT EXISTS reminder_logs (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    todo_id TEXT NOT NULL REFERENCES todos(id) ON DELETE CASCADE,
    remind_at INTEGER NOT NULL,
    channel TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'sent',
    error_msg TEXT NOT NULL DEFAULT '',
    sent_at INTEGER NOT NULL,
    UNIQUE(todo_id, remind_at, channel)
);

CREATE INDEX IF NOT EXISTS idx_reminder_logs_user ON reminder_logs(user_id, sent_at DESC);

CREATE VIRTUAL TABLE IF NOT EXISTS search_fts USING fts5(
    entity_type UNINDEXED,
    entity_id UNINDEXED,
    user_id UNINDEXED,
    title_tokens,
    body_tokens,
    tokenize='unicode61'
);
