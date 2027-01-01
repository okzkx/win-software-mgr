# AGENTS.md

本项目 `win-software-mgr`（电脑应用管理 / WinAtlas）是一个基于 **纯 Rust 核心 + Tauri v2 + React/TypeScript + Git** 的 Windows 个人应用与全盘文件归属管理双宿工作台（同时支持独立无边框桌面应用与 `app-platform` / Antigravity SEP-1865 MCP App 原生右侧直显）。

## 工程定位与双宿分层
- **根纯 Rust 业务核心库（`src/`）**：严禁引入任何 `tauri::*` 或 GUI 框架依赖（由 `scripts/check-arch.mjs` 守卫）。聚合多源软件权威锚点扫描、百万级紧凑目录树、双向交汇 0 B 字节守恒归属引擎、开发缓存/重复大户/回收站专项体检、Git 快照清册、两阶段安全整理与回收站清理、私有偏好 `src/prefs.rs`、统一业务门面 `src/service/` 以及无头 SEP-1865 + AI 磁盘治理 MCP 服务端 `src/bin/win-software-mgr-mcp.rs`。
- **桌面薄壳（`src-tauri/`）**：Tauri v2 无边框窗口壳（`decorations: false` + `shadow: true`），仅负责多屏边界与 80%–150% 原生缩放恢复、窗口生命周期和 `spawn_blocking` 薄命令转发。
- **双宿复用前端（`ui/`）**：React 19 + TypeScript，默认暖纸浮卡浅色主题（支持羊皮纸与深色），双入口 `ui/index.html`（桌面端）与 `ui/agy-app.html`（单文件 `dist/agy-app.html`，`< 10 MiB`）100% 复用同一套组件与 `.wa-root` 双轨变量样式，跨端通信收口在 `ui/src/transport/` 与 `ui/src/host/`。

## 协作与安全约束
- 本地工具链使用 `rust-toolchain.toml` 指定的 `stable-x86_64-pc-windows-msvc` 与 Node.js `20+`。
- 扫描文件系统时必须跳过 Windows 重解析点/目录联接（Reparse Point / Junction），防止循环遍历与重复统计容量。
- 严禁未经用户显式确认删除磁盘上的个人文件；所有清理必须走两阶段预览确认且仅调用 Windows Shell 移入回收站，并写入本地 Git 审计日志（绝不自动 `git push`）。
- 桌面端私有偏好仅落 `%LOCALAPPDATA%\WinAtlas\desktop`，MCP 插件端仅落 `--data_dir`，绝不向用户业务目录写私有工具状态。
- `.agents/steps/` 存放 `agy-steps/v1` 开发步骤路线图与施工记录，`.agents/docs/` 存放背景设计与排查结论。

## 权威验证与打包命令
```powershell
npm run release:verify
npm run check:arch
npm run typecheck
npm run test
npm run build:all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run build:release
npm run build:installer
```

## Windows x64 打包与 GitHub 发版规范
- `src-tauri/tauri.conf.json` 固定启用 Windows x64 NSIS 双模式（`"installMode": "both"`）与默认简体中文向导（`"languages": ["SimpChinese", "English"]`、`"displayLanguageSelector": false`）。
- 使用 `npm run release:bump -- <ver>` 同步五处版本（`package.json`、`Cargo.toml`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`、`plugin.json`），使用 `npm run build:installer` 产出 `target/release-dist/v<ver>/`（含 `WinAtlas_<ver>_x64-setup.exe`、`WinAtlas_<ver>_x64.exe`、`win-software-mgr-mcp.exe`、`latest.json`/`beta.json`、`SHA256SUMS.txt` 与 `release-notes.md`）。
- 支持通过 `.github/workflows/release.yml`（推送 `v*` 标签自动触发）或本机 `npm run release:publish -- -Version <ver>`（项目令牌放未入库的 `.env.release`）及 `/release <ver>` Skill 发布至 `okzkx/win-software-mgr` GitHub Releases。
