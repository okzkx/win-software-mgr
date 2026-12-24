# 施工计划：Tauri 双宿重构与 app-platform 原生内嵌

把 WinAtlas（视界清册）从 GPUI 单宿程序彻底重构为「纯 Rust 业务核心 + Tauri v2 无边框暖纸桌面工作台 + SEP-1865 MCP App 原生内嵌」，在 100% 保留全部磁盘归属与 AI 治理能力的前提下，直接支持放进 `app-platform` 右侧零损直显并自动跟随主题；本计划不改动 `app-platform` 自身源码，也不放宽既有的回收站与两阶段确认安全红线。

> 归属：步骤 8（`M8`）｜ 分段：`8.1`～`8.4` ｜ 状态：**⬜ 已立案待开工（2026-12-24）**

## 一、当前现状核实

1. **现有工程底座（属实，`Cargo.toml`、`src/lib.rs`、`src/main.rs`、`src/ui/`）**：
   - 当前为单一 Cargo 包，直接依赖 `gpui = "0.3.0"` 与 `gpui_platform = "0.3.0"`，UI 全部写在 `src/ui/`（11 个 GPUI 文件），主程序同时承载 GPUI 窗口与 `--mcp` / `--scan-summary` / `--scan-volume` / `--mcp-config-snippet` 命令行模式。
   - 核心业务全部已是纯 Rust：`actions`（安全守卫、两阶段归档、回收站、审计日志）、`catalog`（Git 清册与快照对比）、`classifier`（12 类应用功能分类、11 类非应用分类、DNA 指纹、目录边界、双向交汇 0 B 守恒、开发缓存与重复文件专项体检）、`fs_tree`（百万级紧凑目录树、增量缓存、极速通道、进度追踪）、`mcp`（标准 stdio JSON-RPC 2.0 服务端、22 个工具、2 项资源、3 套提示词）、`scanner`（多源软件权威锚点）。
2. **`app-platform` 原生内嵌协议核实（属实，`F:\okzkx\app-platform\docs\tauri-mcp-embed-guide.md`、`src/detector/tauri_detect.rs`、`src/mcp_host/config.rs`、`src/mcp_host/session.rs`、`ui/src/mcp/protocolBridge.ts`）**：
   - 只要项目根目录存在有效 `mcp_config.json`（声明 `${PLUGIN_ROOT}` 与 `${PLUGIN_DATA}` 的 stdio MCP 服务，且服务通过 `resources/list` + `resources/read` 暴露 `ui://<app>/app.html` 单文件 HTML 且体积 `<= 10 MiB`），`app-platform` 的 `detect_tauri_mcp` 就会自动将其识别为 `TauriMcp`（「Tauri / MCP 右侧直显」），并同时找出不带 `-mcp.exe` 后缀的独立桌面 `.exe` 供「另开原生独立窗」按钮使用。
   - 宿主通过标准 SEP-1865 `ui/initialize` 与 `ui/notifications/host-context-changed` 下发三套主题（暖纸 `#f8f4d8` / 深色 `#121418` / 羊皮纸 `#fbf8ee`）的 `--color-*` 与 `--font-*` 变量，且在 `mcp-embed` 协议流中自动隔离 `__TAURI_INTERNALS__`。
   - 关键约束：`app-platform` 宿主 `McpSession::call_tool` 默认单次调用超时为 `30s`（属实，`app-platform/src/mcp_host/session.rs`），因此 UI 触发的全盘扫描必须改为**后台线程异步执行 + 即时返回 + 轻量进度轮询/事件推送**，避免长扫触发 30 秒超时。
3. **参考双宿模版核实（属实，`F:\okzkx\projects-mgr`、`C:\Users\zengkaixiang\.agents\rules\tauri-desktop-standards.md`）**：
   - 根 Workspace `[".", "src-tauri"]` 保持根库零 `tauri::*` 依赖；前端双入口 `ui/index.html`（桌面）与 `ui/agy-app.html`（单文件 MCP App，`vite-plugin-singlefile`）共用同一套 React 工作台组件与 `.wa-root` 双轨样式；无边框顶栏（`decorations: false` + `shadow: true`）+ 独立双栏设置中心（`Ctrl+,`）+ 原生 WebView 缩放（`80%`–`150%`）+ 完整 `capabilities/default.json` 权限。

## 二、分段拆解与验收标准

### 8.1 纯 Rust 业务核心解耦与 Tauri 双宿骨架

- **一句话目标**：清掉 GPUI，搭好根纯 Rust 核心库与 `src-tauri/` 无边框桌面薄壳，提供统一线程安全业务门面与私有偏好持久化。
- **交付内容**：
  - `8.1.1` 将仓库改造成 Cargo Workspace（`[".", "src-tauri"]`），删除 `gpui`/`gpui_platform` 依赖与旧 `src/ui/`，新增 `src/prefs.rs`（管理暖纸/深色/羊皮纸主题、80%–150% 缩放钳位、多屏安全窗口边界、侧栏与检视器布局偏好，读写接受任意 `data_dir: &Path`，原子落盘）。
  - `8.1.2` 新增 `src/service/`（`WinAtlasService`）：线程安全封装后台 OS 线程扫描与实时 3 阶段进度推送、零读盘规则重算、六大视图专用结构化 DTO（总览含专项体检、应用分页过滤排序、非应用分页过滤排序、全文件单元与跨卷单文件深搜、目录树按需子节点/祖先展开、三态检视器含只读优化建议与两阶段清理预览/执行、Git 历史差异与范围管理、系统定位与启动）。
  - `8.1.3` 搭建 `src-tauri/` 薄壳（无边框 `decorations: false` + `shadow: true`、`devUrl` 固定 `127.0.0.1:1428`、CSP 放行 `font-src 'self' data:;`、完整 `capabilities/default.json`、启动阶段无闪烁恢复窗口边界与原生缩放、`set_ui_zoom` / `force_close_window` 及全量异步 `spawn_blocking` 薄命令）与 `scripts/check-arch.mjs` 架构边界守卫。
- **过关判定线**：`node scripts/check-arch.mjs` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 零警告；`cargo test --workspace` 全绿（覆盖既有全部核心逻辑及新增偏好与服务层单测）。
- **明确不碰什么**：本段不写 React 页面，不改动既有 22 个 AI MCP 工具的 JSON 输出格式。

### 8.2 SEP-1865 统一 MCP 服务端与 app-platform 底座

- **一句话目标**：让 `win-software-mgr-mcp.exe` 一体两用，同时服务外部 AI 磁盘治理与 `app-platform` / Antigravity 右侧原生可视化内嵌。
- **交付内容**：
  - `8.2.1` 新增零 Tauri 依赖的纯 Rust 无头入口 `src/bin/win-software-mgr-mcp.rs`（兼容 `--mcp`、`--plugin-root`、`--data_dir`、`--catalog-dir`、`--app-html`、`--mcp-config-snippet`、`--scan-summary`、`--scan-volume`）；扩展 `src/mcp/`，在保留既有 22 个 AI 磁盘治理工具、2 项资源与 3 套提示词的同时，注册 `ui://winatlas/app.html`（`text/html;profile=mcp-app`，`<= 10 MiB` 校验）、入口工具 `open_winatlas` 以及应用内桥接工具 `wa_ui_*`（后台非阻塞扫描防 30s 超时、隔离 UI 偏好到 `--data_dir`）。
  - `8.2.2` 在项目根目录落地 `mcp_config.json`、`plugin.json`、`assets/logo.svg`，升级 `tests/mcp_e2e.rs` 验证真实 `win-software-mgr-mcp.exe` 子进程同时跑通 SEP-1865 UI 协议与完整 22 工具治理链路。
- **过关判定线**：`cargo test --workspace` 全绿（含真实子进程 `mcp_e2e` 与 `ui://winatlas/app.html` 读取校验）；配置结构完全符合 `app-platform/src/detector/tauri_detect.rs` 与 `mcp_host/config.rs` 规范。
- **明确不碰什么**：本段不实现完整 React 业务页面（占位单文件测试通过即可，真 UI 在 `8.3` 完整替换）。

### 8.3 暖纸浮卡 React 工作台与全视图重写

- **一句话目标**：按个人 Tauri 开发偏好从零重写高质量 React/TS 工作台，完整承接并超越旧版 6 大视图与右侧检视器体验，一套代码 100% 复用桌面端与内嵌端。
- **交付内容**：
  - `8.3.1` 搭建前端工程（React 19 + TypeScript + Vite + `vite-plugin-singlefile` + Vitest），实现 `.wa-root` 双轨三主题 CSS（暖纸浮卡默认浅色 + 深色 + 羊皮纸，`color-mix()` 动态派生，`:focus` 去黑框，纵向 Flex 滚动防压扁）、离线拉丁可变字体 `fonts.css`（Inter + JetBrains Mono，中文回退置 `var()` 外侧），以及统一 `Transport` + `HostBridge`（Tauri 桌面桥接与 SEP-1865 `AgyHostBridge` 自动跟随宿主主题与能力降级）。
  - `8.3.2` 实现主壳与全局交互：无边框集成顶栏（`data-tauri-drag-region="deep"`、右侧贴边 `— □/❐ ×` 三键、仅留高频主导航/检索/扫描/单个 `⚙ 设置`）、存储归属全景条/三阶段实时进度条、可收折拖拽左侧分组导航栏、底部状态栏（非 100% 缩放提示直达设置）、`Ctrl+K` 全局命令面板、`Ctrl+/` 快捷键速查表、`Alt+←/→` 历史导航与独立双栏设置中心（`Ctrl+,`，外观色板卡 + 80%–150% 原生缩放 + 布局偏好 + 扫描清册 + 宿主集成）。
  - `8.3.3` 完整重写六大主视图：总览仪表盘（4 项 KPI + 全盘专项空间体检可跳转 + 12 功能域 + 11 非应用域 + Top 榜）、按功能分类应用（来源筛选 + 排序 + 高性能列表）、非应用文件分类（11 类芯片 + 清理提示）、全部文件归属表（归属筛选 + 跨卷百万级单文件即时反查面板）、全盘归属目录树（TreeSize 式逐层按需展开、0 B 守恒横条、容器/应用根标、点击归属徽章跳应用、盘符勾选引导）以及 Git 快照与范围（提交备注、上次快照差异、提交历史、本地盘符勾选卡、自定义目录与桌面原生目录选择）。
  - `8.3.4` 完整重写右侧检视器（应用 / 文件单元 / 目录树节点三态详情、完整证据链、只读卸载/应用内瘦身/跨盘搬家建议、一键调整分类与容器目录标记、以及两阶段安全清理预览确认弹窗）并补齐 Vitest 前端单测。
- **过关判定线**：`npm run check:arch`、`npm run typecheck`、`npm run test`、`npm run build`、`npm run build:agy` 全绿；`dist/agy-app.html` 体积远小于 10 MiB。
- **明确不碰什么**：不引入重型第三方组件库破坏暖纸浮卡质感；不在顶栏堆放主题开关或缩放胶囊。

### 8.4 双宿构建、桌面真机与 app-platform 内嵌终验

- **一句话目标**：产出干净的双宿 Release 可执行文件与单文件插件包，并通过真实桌面窗口截屏、`WM_CLOSE` 关窗及 `app-platform` 内嵌链路终验。
- **交付内容**：
  - `8.4.1` 生成矢量图标与 Windows `.ico` / PNG 资源，编写 `scripts/build-release.ps1`（内容指纹增量构建 + 被锁 `.exe` 同卷避让重命名，一次产出 `dist/`、`dist/agy-app.html`、`target/release/win-software-mgr-mcp.exe`、`target/release/win-software-mgr.exe`），同步更新 `README.md` 与 `AGENTS.md`。
  - `8.4.2` 全仓静态与测试回归（`check:arch`、`typecheck`、`vitest`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`）。
  - `8.4.3` 桌面端真机实跑验收：拉起真实 `target/release/win-software-mgr.exe`（配 `--state-dir` 隔离目录），用 `SetProcessDPIAware` + `EnumWindows` + `PrintWindow` 截取暖纸常规视图、`130%` 原生缩放、深色主题、双栏设置中心、目录树/应用详情落到 `%TEMP%` 并用读图工具逐张目视核验；发送标准 `WM_CLOSE` 实测 3 秒内 `ExitCode=0` 正常退出。
  - `8.4.4` MCP 内嵌真机链路验收：以真实 `win-software-mgr-mcp.exe` stdio + `dist/agy-app.html` 实测 SEP-1865 握手、`ui/initialize`、浅/深色主题切换、扫描与工具调用；同时用只读脚本验证 `app-platform` 探测到 `win-software-mgr` 为 `TauriMcp` 且可成功拉起会话与渲染 HTML。
- **过关判定线**：四层验收全部通过且临时截图/进程彻底清理干净，无任何临时文件入库。
- **明确不碰什么**：不修改 `app-platform` 仓库代码；不在未获用户同意前强推远端。
