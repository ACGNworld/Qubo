# Qubo

<p align="center">
  <img src="frontend/public/favicon.svg" alt="Qubo Logo" width="76" height="76" />
</p>

<p align="center">
  <strong>轻量自托管的多用户「笔记 + 待办 + 文件云盘」一体化个人工作台</strong>
</p>

<p align="center">
  <a href="https://github.com/ACGNworld/Qubo/actions/workflows/ci.yml"><img src="https://github.com/ACGNworld/Qubo/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MPL_2.0-blue.svg" alt="License: MPL 2.0" /></a>
  <a href="https://github.com/ACGNworld/Qubo/pkgs/container/qubo"><img src="https://img.shields.io/badge/Docker-GHCR-2496ED?logo=docker&logoColor=white" alt="GHCR" /></a>
  <img src="https://img.shields.io/badge/Rust-Axum%20%2B%20SQLite-orange?logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/Frontend-Vue%203%20%2B%20PWA-42b883?logo=vue.js" alt="Vue 3" />
</p>

<p align="center">
  简体中文 | <a href="README_EN.md">English</a> | <a href="docs/PRD.md">产品需求文档 (PRD)</a>
</p>

---

**Qubo** 是一款面向个人及小范围多用户自托管、为 **2C2G 低配云服务器** 打造的轻量级效率套件。采用 **单进程 Rust (`axum` + `sqlx` + SQLite WAL/FTS5) + Vue 3 PWA** 架构，零外部中间件（无需 Redis / MySQL / Elasticsearch），常驻内存仅约 **15–30 MB**，一套 Web/PWA 覆盖 Windows、Linux、macOS 与 Android。

## 核心功能

### 1. 轻量 Markdown 笔记与双向联动
- **流畅编辑与安全预览**：基于 CodeMirror 6（`Ctrl/⌘+S` 立即保存、1.2s 防抖自动保存、`localStorage` 本地草稿兜底）与 `markdown-it` + `highlight.js` + `DOMPurify` 安全预览，支持编辑 / 分栏 / 预览切换。
- **附件与只读分享**：支持 `Ctrl+V` 粘贴截图、拖拽上传附件及一键插入云盘文件；支持生成单篇笔记只读分享链接（可选有效期、重置链接、撤销，以及文内附件与引用云盘文件的最小权限透传）。
- **笔记待办汇总与回写**：自动解析正文 `- [ ]` / `- [x]` 任务并在待办模块「来自笔记」视图集中展示，勾选时同步回写原笔记。
- **双向引用**：输入 `[[` 自动补全引用其他笔记或 `[[todo:待办]]`，待办支持关联多篇笔记与云盘文件，详情区自动展示完整双向引用关系。

### 2. 独立待办、分组、子步骤与重复周期
- **智能视图**：收集箱 / 今天 / 未来 7 天 / 全部 / 来自笔记 / 已完成 / 已归档，支持四级优先级（P1–P3 / 无）、自定义清单、自定义分组（可折叠、支持按分组 / 优先级 / 日期 / 平铺视图切换）与子步骤拆解。
- **重复周期**：支持每天 / 每周 / 每月 / 每年 / 每隔 N 天，完成后自动生成下一周期实例并重置子步骤状态。

### 3. 轻量文件云盘
- **独立存储与多级目录树**：云盘文件独立存储于 `data/drive/<user_id>/`（与笔记附件隔离，避免孤立附件清理误删），支持多级文件夹树、拖拽/多文件流式上传、列表/网格视图、批量移动、批量 ZIP 打包下载与云盘回收站。
- **低内存流式传输与在线预览**：纯流式落盘（实时校验体积与配额）与流式下载，完整支持 HTTP `Range`（`206 Partial Content` / `ETag 304`）；支持图片缩放旋转、PDF、纯文本/Markdown/代码高亮及音视频拖拽播放，严防 SVG/HTML 同源内联 XSS。
- **文件/文件夹外链分享与空间配额**：支持为单文件或整个文件夹生成只读外链（可选过期时间、Argon2 哈希提取码、文件夹浏览与整包 ZIP 下载）；支持单用户空间配额统计与管理员自定义配额。

### 4. 全局中文检索、多通道提醒与数据安全
- **中文全文检索（`Ctrl/⌘+K`）**：内置 `jieba-rs` 中文分词 + SQLite FTS5，统一检索笔记、待办与云盘文件并高亮命中关键词。
- **统一回收站与一键导出**：笔记、待办与云盘软删除保留 30 天（每小时自动清理过期条目并释放磁盘空间）；支持一键导出全量笔记/待办/附件为 `.zip`，以及孤立附件扫描清理。
- **多通道到期提醒**：支持浏览器 Web Notification、Bark、通用 Webhook（飞书 / 钉钉 / 企业微信 / ntfy）与 SMTP 邮件提醒。
- **多用户与安全默认项**：严格按 `user_id` 隔离数据；默认关闭公开注册；首次启动未设 `ADMIN_PASSWORD` 时自动生成 16 位随机高强度密码并打印至日志；内置登录 / 注册 / 提取码滑动窗口限流与安全响应头。

---

## 快速部署（Docker Compose）

### 方式一：直接使用预构建镜像（推荐，无需本地编译）

1. 创建部署目录并下载配置：
   ```bash
   mkdir qubo && cd qubo
   curl -fsSLO https://raw.githubusercontent.com/ACGNworld/Qubo/master/.env.example
   curl -fsSLO https://raw.githubusercontent.com/ACGNworld/Qubo/master/Caddyfile
   cp .env.example .env
   ```
2. 创建 `docker-compose.yml`：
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
3. 启动并查看初始随机管理员密码（若 `.env` 未设置 `ADMIN_PASSWORD`）：
   ```bash
   docker compose up -d
   docker compose logs -f qubo
   ```

### 方式二：从源码构建部署

```bash
git clone https://github.com/ACGNworld/Qubo.git
cd Qubo
cp .env.example .env
# 按需编辑 .env（若有域名建议设置 SITE_ADDRESS=qubo.example.com 与 COOKIE_SECURE=true）
docker compose up -d --build
docker compose logs -f qubo
```

> 所有持久化数据集中在 `./data` 目录（`app.db`、`uploads/`、`drive/`），日常只需定期备份 `./data` 即可。

---

## 环境变量说明

| 变量名 | 默认值 | 说明 |
| :--- | :--- | :--- |
| `BIND_ADDR` | `0.0.0.0:8080` | 后端监听地址与端口 |
| `DATA_DIR` | `./data` | 数据目录（SQLite 数据库、笔记附件与云盘存储） |
| `STATIC_DIR` | `./frontend/dist` | 前端静态产物目录（留空则仅提供 API） |
| `ADMIN_USERNAME` | `admin` | 首次初始化管理员用户名（仅数据库无用户时生效） |
| `ADMIN_PASSWORD` | *自动随机生成* | 首次初始化管理员密码；留空时自动生成 16 位随机强密码并输出到日志 |
| `ALLOW_REGISTER` | `false` | 首次初始化是否开放公开注册（管理员可在后台动态切换） |
| `COOKIE_SECURE` | `false` | 是否为会话 Cookie 添加 `Secure` 属性（HTTPS 部署强烈建议 `true`） |
| `MAX_UPLOAD_MB` | `20` | 笔记单个附件上传上限（MB，最大 `200`） |
| `MAX_DRIVE_UPLOAD_MB` | `500` | 云盘单文件流式上传上限（MB，最大 `4096`） |
| `DEFAULT_DRIVE_QUOTA_MB` | `5120` | 默认单用户云盘空间配额（MB，默认 5 GB，`0` 表示不限制） |
| `SITE_ADDRESS` | `:80` | Caddy 站点地址（填入域名如 `qubo.example.com` 自动签发 HTTPS 证书） |
| `RUST_LOG` | `info,qubo_backend=debug` | 日志级别 |

---

## 本地开发与测试

```bash
# 1. 启动后端（端口 8080）
cp .env.example .env
cd backend && cargo run

# 2. 启动前端（端口 5173，代理 /api 至 8080）
cd frontend && pnpm install && pnpm run dev

# 3. 运行全量测试与生产构建
cd backend && cargo test
cd frontend && pnpm run build
```

更多架构细节与产品设计请查阅 [docs/PRD.md](docs/PRD.md)，参与贡献请参考 [CONTRIBUTING.md](CONTRIBUTING.md)，安全漏洞反馈请查阅 [SECURITY.md](SECURITY.md)。

## 开源协议

本项目基于 [Mozilla Public License 2.0 (MPL-2.0)](LICENSE) 协议开源。
