# Stage 1: Build Vue 3 + PWA frontend
FROM node:22-alpine AS frontend-builder
WORKDIR /app/frontend
RUN corepack enable && corepack prepare pnpm@latest --activate
COPY frontend/package.json frontend/pnpm-lock.yaml* frontend/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile || pnpm install
COPY frontend/ ./
RUN pnpm run build

# Stage 2: Build Rust backend
FROM rust:1-bookworm AS backend-builder
WORKDIR /app/backend
COPY backend/Cargo.toml backend/Cargo.lock* ./
COPY backend/migrations ./migrations
COPY backend/src ./src
RUN cargo build --release

# Stage 3: Minimal runtime image
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=backend-builder /app/backend/target/release/mytodo-backend /app/mytodo-backend
COPY --from=frontend-builder /app/frontend/dist /app/frontend/dist

ENV BIND_ADDR=0.0.0.0:8080
ENV DATA_DIR=/app/data
ENV STATIC_DIR=/app/frontend/dist

EXPOSE 8080
VOLUME ["/app/data"]

CMD ["/app/mytodo-backend"]
