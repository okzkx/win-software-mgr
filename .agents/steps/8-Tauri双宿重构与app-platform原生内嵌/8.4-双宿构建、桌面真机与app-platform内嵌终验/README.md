---
schema: agy-steps/v1
kind: segment
id: "8.4"
step: 8
title: 双宿构建、桌面真机与app-platform内嵌终验
status: completed
status_label: 收官
summary: 补齐桌面图标与内容指纹增量 Release 双产物构建脚本、同步 README 与 AGENTS 文档，并完成全套自动化测试、桌面 Release 真机截屏与 WM_CLOSE 实测以及真实 MCP / app-platform 内嵌链路终验
---

# 8.4 双宿构建、桌面真机与 app-platform 内嵌终验

> 状态：**✅ 收官**（2026-12-24 已合入 `step/8`）｜ 上级：[步骤 8：Tauri 双宿重构与 app-platform 原生内嵌](../README.md)

## 计划

把双宿工程收口成可日常一键构建、可交付、经真机实跑验证的成品：生成高清桌面图标与增量 Release 构建脚本（一键产出 `win-software-mgr.exe`、`win-software-mgr-mcp.exe`、`dist/` 与 `< 10 MiB` 单文件 `dist/agy-app.html`），同步更新项目文档，随后按四层验收矩阵执行全量静态与测试检查、真实 Release 桌面窗多视角高清截屏与 `WM_CLOSE` 点 `X` 退出实测，以及真实 `win-software-mgr-mcp.exe` + `dist/agy-app.html` 在 `app-platform` 内嵌协议下的端到端终验。

- **明确不碰什么**：绝不把临时测试截图或临时状态目录提交进 Git 仓库；绝不跳过真实 `.exe` 启动与目视审图拿纯前端测试冒充桌面端通过。

## 结果

已完成全部 4 项验收任务并经实机截屏复核通过：

- **双宿增量 Release 产物**：`target/release/win-software-mgr.exe`（`12.66 MB`）、`target/release/win-software-mgr-mcp.exe`（`4.30 MB`）、单文件 `dist/agy-app.html`（`698.56 KB`，不足 10 MiB 上限的 7%）；`npm run build:release:check` 指纹增量校验三目标均命中 `UP-TO-DATE`（仅改前端时自动跳过 MCP 二进制重编）。
- **静态检查与自动化测试**：`npm run check:arch`、`npm run typecheck`、`npm run test`（Vitest 3/3）、`cargo clippy --workspace --all-targets -- -D warnings`（零警告）与 `cargo test --workspace`（59/59）全部通过。
- **桌面真机实跑验收**：以隔离临时 `--state-dir` 实跑 Release `win-software-mgr.exe`，通过 `SetProcessDPIAware()` + `EnumWindows` + `PrintWindow` 采集并逐张目视核验默认暖纸总览（9.3s 实盘完成 239 应用 / 1608 单元 / 448.00 GB 归属展示）、`130%` 原生缩放、深色双栏设置中心、淡雅羊皮纸与深色目录树引导页，均无原生白边、无字体模糊、无顶栏挤压；全部实测窗口发送标准 `WM_CLOSE`（`0x0010`）均在 `41–69 ms` 内正常退出（`ExitCode=0`）。
- **SEP-1865 MCP App 与 `app-platform` 内嵌终验**：按 `app-platform` 探测逻辑核对 `mcp_config.json` / `plugin.json` / `assets/logo.svg` 与 `standalone_exe` 准确匹配 `TauriMcp`；真实拉起 Release `win-software-mgr-mcp.exe --mcp` 通过 `initialize (2025-11-21)`、`resources/list`（3 资源含 `ui://winatlas/app.html`）、`resources/read`（与 `dist/agy-app.html` 字节一致）及 `tools/list`（22 个 AI 磁盘治理工具 + `open_winatlas` + 33 个 `wa_ui_*` 桥接工具）；在真实 Edge `<iframe>` 宿主模拟 `app-platform` 协议桥接下验证暖纸宽屏（自动隐藏窗口三键）、宿主实时推送深色换肤、`480×860` 深色窄栏（实测发现并就地修复窄屏顶栏品牌重影与三栏挤压，改用独立单栏抽屉层且 `overflowX=0`）及羊皮纸内嵌设置中心锁定宿主同步，验收后已彻底清理 `%TEMP%` 临时截图与状态目录。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 8.4.1 | 生成高清图标资源、编写增量双产物构建脚本 `scripts/build-release.ps1` 并同步 `README.md` / `AGENTS.md` | 已落地带 SHA-256 源码指纹、单文件 10 MiB 体积硬检与运行中 `.exe` 同卷更名避让的增量构建脚本，并同步双宿工程说明与权威验证命令 | `9d93550` |
| 8.4.2 | 执行全量静态检查、前端单测、Rust clippy/test 与 Release 双宿打包，核验单文件 HTML 体积远低于 10 MiB | 全套 5 项检查与 62 项自动化测试全绿，产出桌面 `12.66 MB`、MCP `4.30 MB`、单文件 `698.56 KB` 且增量缓存生效 | `9d93550` |
| 8.4.3 | 桌面端真机实跑验收（暖纸/130% 缩放/深色/设置中心/目录树 `PrintWindow` 截屏实看 + `WM_CLOSE` 3 秒内 `ExitCode=0`） | 完成 9 组真机 Release 截屏逐张目视核验（含 239 应用 / 448 GB 实盘数据渲染）与每次 `WM_CLOSE` 退出实测（41–69 ms，`ExitCode=0`） | 实机通过 |
| 8.4.4 | SEP-1865 MCP App 真实链路验收（真实 `win-software-mgr-mcp.exe` + `dist/agy-app.html` 浅/深色跟随与工具调用 + `app-platform` `TauriMcp` 探测验证） | 跑通真实 MCP stdio + Edge `<iframe>` 四视角联调；就地修复 480px 窄栏顶栏重影与三栏挤压为独立抽屉层并复测 `overflowX=0` 与桌面 `.exe` 重编复验通过 | `4441b0b` |

## 详细材料

- [步骤 8 施工计划](../施工计划：Tauri双宿重构与app-platform原生内嵌.md)
