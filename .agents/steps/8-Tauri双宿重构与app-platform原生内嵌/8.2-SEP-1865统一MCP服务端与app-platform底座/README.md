---
schema: agy-steps/v1
kind: segment
id: "8.2"
step: 8
title: SEP-1865统一MCP服务端与app-platform底座
status: planned
status_label: 待开工
summary: 新增纯 Rust 无头二进制 win-software-mgr-mcp.exe，融合既有 22 个 AI 磁盘治理工具与 SEP-1865 单文件 UI 资源及 UI 桥接工具，落地 mcp_config.json / plugin.json 并跑通真实子进程端到端验收
---

# 8.2 SEP-1865 统一 MCP 服务端与 app-platform 底座

> 状态：**⬜ 待开工**（2026-12-24 已立案）｜ 上级：[步骤 8：Tauri 双宿重构与 app-platform 原生内嵌](../README.md)

## 计划

把无头 MCP 能力抽成零 Tauri / 零 WebView2 依赖的独立 Rust 二进制 `win-software-mgr-mcp.exe`，在完整保留既有 22 个 AI 磁盘治理工具、2 项资源与 3 套提示词的前提下，补齐 SEP-1865 MCP App 协议所需的 `ui://winatlas/app.html` 单文件读取（`<= 10 MiB` 校验）、入口工具 `open_winatlas` 与后台非阻塞 UI 工具（避免 `app-platform` 30s 超时），并按规范在根目录补齐 `mcp_config.json`、`plugin.json` 与 `assets/logo.svg`。

- **明确不碰什么**：本段不开发完整 React 界面，不修改 `app-platform` 仓库源码，不破坏原有 22 个 AI 工具参数和返回结构。

## 结果

尚未开工（2026-12-24 已立案）。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 8.2.1 | 新增 `src/bin/win-software-mgr-mcp.rs` 无头入口，扩展 `src/mcp/` 接入 `ui://winatlas/app.html`、`open_winatlas` 与 `wa_ui_*` UI 桥接工具 | 尚未开工 | - |
| 8.2.2 | 落地根目录 `mcp_config.json`、`plugin.json`、`assets/logo.svg`，更新 `tests/mcp_e2e.rs` 并跑通真实子进程双模式协议验收 | 尚未开工 | - |

## 详细材料

- [步骤 8 施工计划](../施工计划：Tauri双宿重构与app-platform原生内嵌.md)
