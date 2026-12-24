---
schema: agy-steps/v1
kind: step
id: 8
title: Tauri双宿重构与app-platform原生内嵌
milestone: M8
status: completed
status_label: 全段收官
summary: 彻底告别 GPUI，重构为「纯 Rust 业务核心 + Tauri v2 无边框桌面薄壳 + 无头 SEP-1865 MCP App 服务端 + 暖纸浮卡 React 工作台」双宿架构，原生支持放进 app-platform 右侧直接内嵌并自动跟随主题
updated_at: "2026-12-24"
docs:
  plans:
    - title: 施工计划：Tauri双宿重构与app-platform原生内嵌
      path: 施工计划：Tauri双宿重构与app-platform原生内嵌.md
---

# 步骤 8：Tauri 双宿重构与 app-platform 原生内嵌

> 状态：**✅ 全段收官（2026-12-24 已合回 `main`）** ｜ 对应[执行路线图](../学习目标实现步骤.md)

把 WinAtlas（视界清册）从原来的 GPUI 单宿主桌面程序，彻底重构为符合个人 Tauri 开发偏好的 **Rust + Tauri v2 + React/TypeScript** 双宿工作台：既能作为暖纸浮卡无边框原生桌面应用独立运行（支持 `80%`–`150%` 原生 WebView 缩放、双栏设置中心与 `Ctrl+K` 全局检索），又能直接放进 `app-platform`（以及 Antigravity）的右侧视图通过 SEP-1865 MCP App 协议原生零损直显、自动同步暖纸/深色/羊皮纸三套主题。

## 计划

### 为什么要做这一步

1. **对齐个人 Tauri 桌面工作台偏好**：既有 GPUI 界面在固定浅黄主题之外缺少深色/羊皮纸主题、原生 UI 缩放、无边框一体化标题栏与独立双栏设置中心，且后续扩展交互表格、安全清理确认弹窗、搜索命令面板维护成本偏高。
2. **直接融入 `app-platform` 生态**：`app-platform` 已经采用纯 Rust 原生 SEP-1865 MCP App 宿主（通过根目录 `mcp_config.json` + 单文件 `ui://` 资源 + `tools/call` + 宿主主题变量）实现多应用右侧直显、保活秒切与自动换肤；把 WinAtlas 改造成与 `projects-mgr` 同构的双宿工程后，无需窗口硬塞即可原生内嵌进 `app-platform` 与 Antigravity。
3. **100% 复用并强化既有纯 Rust 引擎**：前 7 步沉淀的 Windows 多源软件锚点、百万级紧凑目录树、双向交汇 0 B 守恒引擎、开发缓存与重复大文件体检、Git 清册快照以及 22 个 AI 磁盘治理 MCP 工具都是纯 Rust，解耦出统一 `WinAtlasService` 门面后即可同时服务桌面端、内嵌 UI 与外部 AI 助手。

### 总体打算怎么干

1. **先把后端与工程骨架拆干净（`8.1`）**：改成根 Cargo Workspace（根库零 `gpui`/零 `tauri`，`src-tauri/` 放薄壳），落地私有偏好模块与线程安全 `WinAtlasService` 门面，搭建无边框 Tauri v2 壳（含完整 `capabilities/default.json` 与原生缩放恢复）以及架构红线自动化检查脚本。
2. **打通统一 SEP-1865 MCP App 服务端与 `app-platform` 接入（`8.2`）**：拆出零 Tauri 依赖的无头二进制 `win-software-mgr-mcp.exe`，在完整保留既有 22 个 AI 磁盘治理工具/2 个资源/3 套提示词的前提下，新增 `ui://winatlas/app.html` 单文件资源、`open_winatlas` 与 UI 桥接工具，并补齐根目录 `mcp_config.json`、`plugin.json`、`assets/logo.svg`。
3. **按个人 Tauri 偏好全量重写 React 工作台（`8.3`）**：采用 `.wa-root` 命名空间双轨变量（暖纸浮卡默认浅色 + 深色 + 羊皮纸，`color-mix()` 动态语义色）、离线拉丁可变字体（Inter + JetBrains Mono）、无边框集成顶栏 + 独立双栏设置中心 + 归属全景条 + 六大主视图 + 三态右侧检视器（含只读优化建议与两阶段回收站安全清理确认）+ Tauri/MCP 双宿自动切换桥接。
4. **双宿增量构建与真机实跑终验（`8.4`）**：补齐增量 Release 构建脚本（同时产出 `win-software-mgr.exe`、`win-software-mgr-mcp.exe`、`dist/` 与 `< 10 MiB` 的 `dist/agy-app.html`），跑通全量静态/单元/集成测试，并做真实 Release 桌面窗口截屏 + `WM_CLOSE` 点 `X` 关闭实测与真实 `win-software-mgr-mcp.exe` + `app-platform` 内嵌链路终验。

### 明确不碰什么（红线）

- **绝不退化或阉割既有纯 Rust 核心能力**：全盘扫描、双向归属交汇、0 B 字节守恒、专项空间体检、Git 快照对比、两阶段文件归档撤销与回收站清理能力必须 100% 保留。
- **绝不突破安全与清理红线**：严禁静默永久删除、清空回收站或自动卸载/创建目录联接；所有清理仍走两阶段预览确认并只移入 Windows 回收站。
- **绝不修改 `app-platform` 仓库源码**：所有内嵌适配全部在 `win-software-mgr` 内按 `app-platform` 公开规范完成，仅做只读对接验证。

## 结果

步骤 8 全部四个分段（`8.1`～`8.4`）已全段收官并合回 `main`：

- **纯 Rust 核心零耦合 + Tauri v2 无边框双宿架构**：彻底移除 GPUI 及旧界面层，改为根 Cargo Workspace（根库零 `tauri::*` 依赖，由 `scripts/check-arch.mjs` 守卫），沉淀统一业务门面 `src/service/`、私有偏好存储 `src/prefs.rs`、无边框桌面薄壳 `src-tauri/`（支持多屏安全边界与 80%–150% 原生 WebView 缩放无闪烁恢复）及零 Tauri 依赖的无头 `win-software-mgr-mcp.exe`。
- **完整保留既有引擎并打通 `app-platform` / Antigravity 原生内嵌**：100% 保留原有全盘扫描、双向交汇 0 B 守恒、开发缓存与重复大户体检、Git 清册快照、两阶段回收站安全清理以及 22 个 AI 磁盘治理 MCP 工具，同时接入 SEP-1865 `ui://winatlas/app.html`、`open_winatlas`、33 个 `wa_ui_*` UI 桥接工具与根目录 `mcp_config.json` / `plugin.json` / `assets/logo.svg`，被 `app-platform` 准确识别为可右侧直显的 `TauriMcp`。
- **暖纸浮卡 React/TS 工作台全量重写与真机终验**：落地 `.wa-root` 双轨三主题（暖纸浅色默认 + 羊皮纸 + 深色）、离线拉丁可变字体（Inter + JetBrains Mono）、无边框顶栏 + 独立双栏设置中心 + 全景归属条 + 六大主视图 + 三态检视器 + 窄屏单栏抽屉自适应；全套 62 项自动化测试与 `clippy` 零警告全绿，增量 Release 产出桌面 `12.66 MB`、MCP `4.30 MB`、单文件 `dist/agy-app.html` `698.56 KB`，并通过真实 Release 桌面多视角目视审图、`WM_CLOSE`（41–69 ms，`ExitCode=0`）与真实 MCP stdio + Edge `<iframe>` 四视角实测（含 480×860 窄栏复测 `overflowX=0`）。

## 施工顺序

| 段 | 文件夹 | 计划做什么 | 实际结果 | 状态 |
|---|---|---|---|---|
| 8.1 | [8.1-纯Rust业务核心解耦与Tauri双宿骨架](8.1-纯Rust业务核心解耦与Tauri双宿骨架/README.md) | 移除 GPUI，拆分根纯 Rust 核心与 `src-tauri/` 无边框桌面壳，建立私有偏好存储、统一 `WinAtlasService` 门面与架构守卫脚本 | 已完成 3 个小步并合入 `step/8`，`check-arch`、clippy 零警告与 57 项工作空间测试全绿 | ✅ 收官 |
| 8.2 | [8.2-SEP-1865统一MCP服务端与app-platform底座](8.2-SEP-1865统一MCP服务端与app-platform底座/README.md) | 拆出无头 `win-software-mgr-mcp.exe`，整合既有 22 个 AI 工具与 SEP-1865 `ui://winatlas/app.html` + UI 工具，落地 `mcp_config.json` / `plugin.json` 并过 E2E | 已完成 2 个小步并合入 `step/8`，59 项测试（含双模式真实子进程 E2E）与 clippy 全绿 | ✅ 收官 |
| 8.3 | [8.3-暖纸浮卡React工作台与全视图重写](8.3-暖纸浮卡React工作台与全视图重写/README.md) | 按 Tauri 偏好全量重写 React/TS 界面：双轨三主题、离线可变字体、无边框顶栏、双栏设置中心、全景条、六大视图、三态检视器与双宿桥接 | 已完成 4 个小步并合入 `step/8`，`check:arch`、`typecheck`、Vitest 3/3 与双产物构建全绿（单文件 697 KB） | ✅ 收官 |
| 8.4 | [8.4-双宿构建、桌面真机与app-platform内嵌终验](8.4-双宿构建、桌面真机与app-platform内嵌终验/README.md) | 落地增量双产物构建脚本与图标、同步文档，完成全量回归、Release 桌面截屏 + `WM_CLOSE` 实测及真实 MCP / `app-platform` 内嵌终验 | 已完成增量构建脚本、双宿 Release 产物（桌面 12.66 MB / MCP 4.30 MB / 单文件 698.56 KB）、真机截屏 + WM_CLOSE（41–69 ms）及真实 MCP/窄栏抽屉终验 | ✅ 收官 |

## 详细材料

- [施工计划：Tauri 双宿重构与 app-platform 原生内嵌](施工计划：Tauri双宿重构与app-platform原生内嵌.md)
- [步骤 7：归属引擎纠偏、开发资产治理与 MCP 深度分析升级](../7-归属引擎纠偏、开发资产治理与MCP深度分析升级/README.md)
