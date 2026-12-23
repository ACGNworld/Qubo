# Contributing to Qubo

Thank you for your interest in contributing to **Qubo**!

## Development Setup

### Prerequisites
- Rust (Edition 2024 / stable toolchain)
- Node.js 22+ and `pnpm`

### Running Locally
1. Copy `.env.example` to `.env` and adjust settings if needed:
   ```bash
   cp .env.example .env
   ```
2. Start the Rust backend (listens on `http://127.0.0.1:8080`):
   ```bash
   cd backend
   cargo run
   ```
3. Start the Vue 3 frontend dev server (listens on `http://127.0.0.1:5173`, proxies `/api` to `8080`):
   ```bash
   cd frontend
   pnpm install
   pnpm run dev
   ```

## Design Principles

Please keep Qubo's core philosophy in mind when proposing changes:
- **Lightweight & Self-Host Friendly**: Single process + embedded SQLite (WAL/FTS5) + local filesystem. Avoid adding external middleware (Redis, MySQL, Elasticsearch, message queues).
- **Strict User Isolation**: Every private API endpoint and file access must verify ownership by `user_id`.
- **API-First**: Keep REST contracts documented with `utoipa` annotations so OpenAPI stays in sync.

## Submitting Pull Requests

1. Fork the repository and create a feature or fix branch from `master`.
2. Ensure all backend tests pass with zero warnings:
   ```bash
   cd backend && cargo test
   ```
3. Ensure frontend type checking and production build succeed:
   ```bash
   cd frontend && pnpm run build
   ```
4. Open a clear, focused Pull Request describing the motivation and changes.

## License

By contributing to Qubo, you agree that your contributions will be licensed under the **Mozilla Public License 2.0 (MPL-2.0)**.
