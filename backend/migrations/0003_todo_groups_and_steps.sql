-- Phase 4 Schema: Todo Groups & Todo Steps

CREATE TABLE IF NOT EXISTS todo_groups (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    category_id TEXT REFERENCES todo_categories(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    is_collapsed INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_todo_groups_user
    ON todo_groups(user_id, category_id, sort_order, created_at);

ALTER TABLE todos ADD COLUMN group_id TEXT REFERENCES todo_groups(id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS idx_todos_group ON todos(user_id, group_id);

CREATE TABLE IF NOT EXISTS todo_steps (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    todo_id TEXT NOT NULL REFERENCES todos(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    is_done INTEGER NOT NULL DEFAULT 0,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_todo_steps_todo
    ON todo_steps(todo_id, sort_order, created_at);
