# MyTodo · 轻量自托管笔记、待办与文件云盘

基于 **Rust (`axum` + `sqlx` + SQLite WAL/FTS5)** 与 **Vue 3 (`Vite` + `TypeScript` + `Tailwind CSS` + `CodeMirror 6` + PWA)** 构建的轻量多用户笔记、待办与文件云盘一体化效率工具。

## 已实现功能总览

### 1. 多用户、鉴权与安全隔离
- 支持 `admin` / `user` 角色，所有笔记、待办、分类/标签、附件、提醒配置按 `user_id` 严格隔离。
- 默认关闭公开注册（`ALLOW_REGISTER=false`），管理员可在控制台创建/禁用用户、重置密码及动态切换注册开关。
- 同时兼容 `HttpOnly Cookie`（Web/PWA）与 `Authorization: Bearer <token>`（CLI / 未来原生端），支持修改密码及注销所有其他设备。

### 2. 轻量 Markdown 笔记与联动
- **Markdown 编辑与安全预览**：CodeMirror 6 编辑（`Ctrl/⌘+S` 立即保存、1.2s 防抖自动保存、`localStorage` 本地草稿兜底），`markdown-it` + `highlight.js` + `DOMPurify` 安全预览，支持分栏/编辑/预览切换。
- **附件与分享**：支持 `Ctrl+V` 粘贴截图、拖拽及按钮上传附件；支持生成**单篇笔记只读分享链接**（可选有效期、重置链接、撤销、文内附件安全隔离访问）。
- **笔记内待办汇总与回写**：自动解析正文 `- [ ]` / `- [x]` 任务并在待办模块的「来自笔记」视图集中展示，勾选时同步回写原笔记。
- **双向引用**：编辑器内输入 `[[` 自动补全引用其他笔记或 `[[todo:待办]]`，待办支持关联多篇笔记，笔记底部自动展示双向引用与关联待办。

### 3. 独立待办、整理与检索
- **智能视图与重复周期**：收集箱 / 今天 / 未来 7 天 / 全部 / 来自笔记 / 已完成 / 已归档，支持四级优先级、自定义清单、标签与重复规则（每天 / 每周 / 每月 / 每年 / 每隔 N 天）。
- **中文全文检索（`Ctrl/⌘+K`）**：基于 `jieba-rs` 中文分词 + SQLite FTS5，支持按类型（笔记/待办）、标签、是否包含归档组合筛选并高亮命中结果。
- **归档与回收站**：笔记与待办支持归档及软删除进入回收站，支持一键还原、彻底删除、清空回收站（并每小时自动清理超 30 天条目）。

### 4. 轻量文件云盘与全链路联动
- **独立存储与多级目录树**：文件独立存储于 `data/drive/<user_id>/`（与笔记附件隔离），支持多级文件夹树、拖拽/多文件流式上传、列表/网格视图、批量移动、批量 ZIP 打包下载与云盘回收站（30 天自动清理并释放磁盘）。
- **在线预览与 HTTP Range**：支持图片缩放/旋转/切换、PDF 预览、纯文本/Markdown/代码高亮预览及音视频 `206 Partial Content` 拖拽播放，并防止 SVG/HTML 同源内联执行。
- **外链分享与空间配额**：支持文件与文件夹只读外链（可选过期时间与 Argon2 哈希提取码、文件夹浏览与 ZIP 下载）；支持单用户空间配额统计与管理员自定义配额。
- **笔记/待办/搜索联动**：支持在 Markdown 笔记中一键插入云盘文件（支持公开笔记安全透传）、在待办中关联云盘文件，并同步进入 `Ctrl/⌘+K` 中文全文搜索。

### 5. 到期提醒、外观与数据管理
- **多通道提醒**：支持浏览器 Web Notification 轮询弹窗、Bark 推送、通用 Webhook（POST JSON）与 SMTP 邮件提醒，支持按用户独立配置提前提醒时间及测试推送。
- **外观与数据**：支持跟随系统 / 浅色 / 暗色模式切换、一键导出全量数据为 `.zip`（含目录结构 `.md` 笔记、`todos.json`/`todos.md` 与附件），以及扫描并清理孤立附件。

---

## 本地开发与验证

### 1. 启动后端（端口 `8080`）
```bash
cp .env.example .env   # 按需修改管理员初始账号密码
cd backend
cargo run
```

### 2. 启动前端（端口 `5173`，代理 `/api` 至 `8080`）
```bash
cd frontend
pnpm install
pnpm run dev
```

### 3. 运行自动化测试与生产构建
```bash
# 后端单元与集成测试（覆盖多用户隔离、任务回写、互链、FTS5 中文搜索、重复待办、分享、导出、回收站与提醒去重）
cd backend && cargo test

# 前端类型检查与 PWA 生产构建
cd frontend && pnpm run build
```

---

## 云服务器部署（Docker Compose + Caddy）

1. 将代码上传至服务器并准备配置：
```bash
cp .env.example .env
# 编辑 .env：务必修改 ADMIN_PASSWORD；若有域名可设 SITE_ADDRESS=notes.example.com 与 COOKIE_SECURE=true
```
2. 构建并启动服务：
```bash
docker compose up -d --build
```
3. 查看运行状态与日志：
```bash
docker compose ps
docker compose logs -f mytodo
```
> 数据持久化在 `./data` 目录（含 `app.db`、`uploads/` 与 `drive/`），日常只需定期备份 `./data` 即可。可在 `.env` 中配置 `MAX_DRIVE_UPLOAD_MB`（单文件上传上限，默认 500 MB）与 `DEFAULT_DRIVE_QUOTA_MB`（默认单用户配额，默认 5120 MB，0 为不限）。若需在 Windows/Linux/Android 上使用 PWA 安装与浏览器通知，建议配置域名启用 Caddy 自动 HTTPS。
