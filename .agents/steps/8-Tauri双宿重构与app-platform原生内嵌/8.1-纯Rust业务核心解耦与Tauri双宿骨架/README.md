---
schema: agy-steps/v1
kind: segment
id: "8.1"
step: 8
title: 纯Rust业务核心解耦与Tauri双宿骨架
status: completed
status_label: 收官
summary: 移除 GPUI 依赖与旧 UI，拆分为根纯 Rust 核心库与 src-tauri 无边框桌面薄壳，落地私有偏好存储、统一线程安全 WinAtlasService 门面与架构边界守护脚本，为 8.2 MCP 统一服务与 8.3 前端重写打牢底座
---

# 8.1 纯 Rust 业务核心解耦与 Tauri 双宿骨架

> 状态：**✅ 已收官（2026-12-24）** ｜ 上级：[步骤 8：Tauri 双宿重构与 app-platform 原生内嵌](../README.md)

## 计划

把现有单包 GPUI 工程拆分成符合个人 Tauri 规范的双宿 Rust 底座：根包只保留 100% 纯 Rust 核心引擎（零 `gpui`、零 `tauri::*`），抽出统一的线程安全业务门面 `WinAtlasService` 和私有偏好持久化模块，并在 `src-tauri/` 建好无边框一体化桌面壳、完整权限表与异步薄转发命令，同时用 `scripts/check-arch.mjs` 锁死架构边界。

- **明确不碰什么**：本段不编写 React 前端业务视图（留给 `8.3`），不改动既有 22 个 AI 磁盘治理 MCP 工具的行为契约（MCP App 融合留给 `8.2`）。

## 结果

已于 2026-12-24 完成本段全部 3 个小步并通过全仓回归验收：彻底移除 GPUI 依赖与旧 `src/ui/`，形成「根纯 Rust 核心库（零 GUI 耦合）+ `src-tauri/` 无边框桌面薄壳」双包 Cargo Workspace；落地私有目录原子偏好模块 `src/prefs.rs`（默认暖纸浅色、80%–150% 缩放钳位、多屏安全边界）与统一线程安全业务门面 `WinAtlasService`；搭建无边框 Tauri 壳（`decorations: false`、`shadow: true`、完整 `capabilities/default.json`、启动无闪烁恢复与全量 `spawn_blocking` 命令）及 `scripts/check-arch.mjs` 架构守护脚本。全仓通过 `node scripts/check-arch.mjs`、`cargo clippy --workspace --all-targets -- -D warnings` 零警告及 57 项单元与集成测试全绿。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 8.1.1 | 改造根 Cargo Workspace、移除 GPUI 依赖与旧 `src/ui/`、新增 `src/prefs.rs` 私有偏好与缩放/多屏边界校验 | 已移除 GPUI 与旧 UI、拆出无头 `win-software-mgr-mcp` 入口并落地原子偏好与多屏边界校验，56 项测试全绿 | `36786ab` |
| 8.1.2 | 建设纯 Rust 共享业务门面 `src/service/`（后台异步扫描进度、六视图/目录树/检视器/Git/清理查询与操作）并补单元测试 | 落地 `WinAtlasService` 与全套 `camelCase` DTO，支持后台 OS 线程防重入扫描与零读盘重算，端到端服务单测通过 | `d58e0db` |
| 8.1.3 | 搭建 `src-tauri/` 无边框桌面壳（配置、权限、启动无闪烁恢复缩放与边界、薄命令）与 `scripts/check-arch.mjs` 守护脚本 | 补齐图标、无边框配置、完整权限、异步薄命令与架构守卫，全工作空间 clippy 零警告、57 项测试全绿 | `3638ed9` |

## 详细材料

- [步骤 8 施工计划](../施工计划：Tauri双宿重构与app-platform原生内嵌.md)
