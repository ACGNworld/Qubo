# Qubo

<p align="center">
  <img src="frontend/public/favicon.svg" alt="Qubo Logo" width="76" height="76" />
</p>

<p align="center">
  <strong>Lightweight, self-hosted multi-user Notes, Todos &amp; Cloud Drive workspace</strong>
</p>

<p align="center">
  <a href="https://github.com/ACGNworld/Qubo/actions/workflows/ci.yml"><img src="https://github.com/ACGNworld/Qubo/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MPL_2.0-blue.svg" alt="License: MPL 2.0" /></a>
  <a href="https://github.com/ACGNworld/Qubo/pkgs/container/qubo"><img src="https://img.shields.io/badge/Docker-GHCR-2496ED?logo=docker&logoColor=white" alt="GHCR" /></a>
  <img src="https://img.shields.io/badge/Rust-Axum%20%2B%20SQLite-orange?logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/Frontend-Vue%203%20%2B%20PWA-42b883?logo=vue.js" alt="Vue 3" />
</p>

<p align="center">
  <a href="README.md">简体中文</a> | English | <a href="docs/PRD.md">PRD (CN)</a>
</p>

---

**Qubo** is a minimalist, self-hosted personal and small-group productivity suite designed to run effortlessly on **2C2G / low-spec VPS instances**. Built as a single **Rust (`axum` + `sqlx` + SQLite WAL/FTS5)** binary paired with a **Vue 3 PWA** frontend—zero external middleware (no Redis, MySQL, or Elasticsearch)—idling at ~**15–30 MB RAM** while covering desktop and mobile via Web & PWA.

## Key Features

### 1. Lightweight Markdown Notes & Bidirectional Links
- **CodeMirror 6 Editor & Safe Preview**: `Ctrl/⌘+S` instant save, 1.2s debounced autosave, `localStorage` draft recovery, and `markdown-it` + `highlight.js` + `DOMPurify` preview with edit / split / preview modes.
- **Attachments & Read-Only Sharing**: Paste screenshots (`Ctrl+V`), drag-and-drop uploads, or insert Cloud Drive files; generate revocable read-only share links with optional expiration and scoped access to referenced media.
- **Embedded Note Tasks**: Automatically parses `- [ ]` / `- [x]` checkboxes from notes into the Todos view and writes completion state back to the source note.
- **Wiki-Style Backlinks**: Type `[[` to autocomplete links to other notes or `[[todo:...]]`, plus bidirectional link panels connecting notes, todos, and drive files.

### 2. Todos, Groups, Sub-Steps & Recurrence
- **Smart Views**: Inbox, Today, Upcoming 7 Days, All, From Notes, Completed, and Archived—complete with 4 priority levels, custom lists, collapsible groups, tags, and sub-steps.
- **Recurrence Rules**: Daily, weekly, monthly, yearly, or every N days—automatically spawns the next occurrence with reset sub-steps upon completion.

### 3. Built-In Cloud Drive
- **Isolated Storage & Folder Tree**: Stored under `data/drive/<user_id>/` (isolated from note attachments), featuring nested folders, drag-and-drop multi-file streaming uploads, list/grid views, batch move, batch ZIP download, and Drive Trash.
- **Streaming I/O & Online Preview**: Constant low-memory streaming upload with live quota enforcement, HTTP `Range` (`206 Partial Content` & `ETag 304`) streaming download, inline previews for images (zoom/rotate), PDFs, text/Markdown/code, and seekable audio/video—blocking inline SVG/HTML execution to prevent stored XSS.
- **Public File/Folder Shares & Quotas**: Generate share links for files or entire folders with optional expiration, Argon2-hashed extraction codes, subfolder browsing, and ZIP downloads; per-user storage quota tracking and admin quota controls.

### 4. Search, Reminders & Security
- **Full-Text Search (`Ctrl/⌘+K`)**: SQLite FTS5 + `jieba-rs` CJK tokenization across notes, todos, and cloud drive items.
- **Unified Trash & Export**: Soft-delete retention for 30 days with hourly automated disk cleanup; one-click `.zip` export and orphan attachment cleanup.
- **Multi-Channel Reminders**: Web Notifications, Bark, generic Webhooks, and SMTP email notifications.
- **Secure Defaults**: Strict per-user data isolation, registration disabled by default, cryptographically random 16-char initial admin password when `ADMIN_PASSWORD` is unset, built-in sliding-window rate limiting on auth & share verification, and hardened security headers.

---

## Quick Start (Docker Compose)

### Option 1: Prebuilt Image (Recommended)

```bash
mkdir qubo && cd qubo
curl -fsSLO https://raw.githubusercontent.com/ACGNworld/Qubo/master/.env.example
curl -fsSLO https://raw.githubusercontent.com/ACGNworld/Qubo/master/Caddyfile
cp .env.example .env
```

Create `docker-compose.yml`:
```yaml
services:
  qubo:
    image: ghcr.io/acgnworld/qubo:latest
    container_name: qubo-app
    restart: unless-stopped
    env_file:
      - .env
    environment:
      BIND_ADDR: "0.0.0.0:8080"
      DATA_DIR: "/app/data"
      STATIC_DIR: "/app/frontend/dist"
    volumes:
      - ./data:/app/data

  caddy:
    image: caddy:2-alpine
    container_name: qubo-caddy
    restart: unless-stopped
    depends_on:
      - qubo
    ports:
      - "80:80"
      - "443:443"
    environment:
      SITE_ADDRESS: "${SITE_ADDRESS:-:80}"
    volumes:
      - ./Caddyfile:/etc/caddy/Caddyfile:ro
      - ./data/caddy_data:/data
      - ./data/caddy_config:/config
```

Start and view the generated initial admin password in logs:
```bash
docker compose up -d
docker compose logs -f qubo
```

### Option 2: Build from Source

```bash
git clone https://github.com/ACGNworld/Qubo.git
cd Qubo
cp .env.example .env
docker compose up -d --build
docker compose logs -f qubo
```

---

## Environment Variables

| Variable | Default | Description |
| :--- | :--- | :--- |
| `BIND_ADDR` | `0.0.0.0:8080` | Server bind address and port |
| `DATA_DIR` | `./data` | Persistent data directory (`app.db`, `uploads/`, `drive/`) |
| `STATIC_DIR` | `./frontend/dist` | Frontend build directory (empty for API-only mode) |
| `ADMIN_USERNAME` | `admin` | Initial admin username (used only when `users` is empty) |
| `ADMIN_PASSWORD` | *auto-generated* | Initial admin password; leave blank to generate a 16-char random password logged on first boot |
| `ALLOW_REGISTER` | `false` | Initial public registration flag (toggleable in Admin Settings) |
| `COOKIE_SECURE` | `false` | Set `true` behind HTTPS |
| `MAX_UPLOAD_MB` | `20` | Max note attachment upload size in MB (up to `200`) |
| `MAX_DRIVE_UPLOAD_MB` | `500` | Max single Cloud Drive file upload size in MB (up to `4096`) |
| `DEFAULT_DRIVE_QUOTA_MB` | `5120` | Default per-user Drive quota in MB (`0` = unlimited) |
| `SITE_ADDRESS` | `:80` | Caddy site address (set your domain for automatic Let's Encrypt HTTPS) |
| `RUST_LOG` | `info,qubo_backend=debug` | Tracing log filter |

---

## Local Development

```bash
# Backend (port 8080)
cp .env.example .env
cd backend && cargo run

# Frontend (port 5173, proxies /api to 8080)
cd frontend && pnpm install && pnpm run dev

# Tests & Production Build
cd backend && cargo test
cd frontend && pnpm run build
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for contribution guidelines and [SECURITY.md](SECURITY.md) for reporting vulnerabilities.

## License

Licensed under the [Mozilla Public License 2.0 (MPL-2.0)](LICENSE).
