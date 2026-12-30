---
schema: agy-steps/v1
kind: segment
id: "9.2"
step: 9
title: 按文件夹归类应用与残留目录聚合底座
status: completed
status_label: 收官
summary: 补强自定义目录应用识别并在纯 Rust 服务层实现按真实文件夹路径聚合应用与孤立残留的查询引擎（零用途注释），同步补齐 /tauri 标配无头 CLI 子命令与 --help/--self-check/--json
---

# 9.2 按文件夹归类应用、残留目录聚合与无头 CLI 标配升级

> 状态：**✅ 收官（2026-12-31 合入 `step/9`）** ｜ 上级：[步骤 9](../README.md)

## 计划

在纯 Rust 核心层实现「按真实磁盘文件夹路径聚合应用与孤立残留」的查询引擎（不注释文件夹用途），补强用户自定义目录（如 `D:\Workspace\GithubSelf`、`D:\Workspace\Github`）的应用发现能力，并把无头二进制升级为符合 `/tauri` 标准的配套纯 Rust CLI 工具。

- **打算怎么做**：
  1. 补强 `CustomDirectory` 下的主程序与工程应用发现（覆盖 `bin`/`dist`/`release`/`out`/`target/release`/`src-tauri/target/release` 与含工程清单的子目录，严格守住 `F-05` 与既有单测）；新建 `src/service/folder_groups.rs` 实现最长前缀容器折叠与残留归组；
  2. 在 `WinAtlasService`、`dto.rs`、Tauri 命令与 MCP UI 桥接新增 `list_app_folders` 查询接口与 `OverviewDto.folder_buckets` 轻量化汇总；
  3. 升级 `src/bin/win-software-mgr-mcp.rs` 补齐 `--help`、`--self-check [--json]`、`scan [--json]`、`apps [--json]`、`folders [--filter ...] [--json]` 无头子命令并补齐集成测试。
- **明确不碰什么**：不给文件夹写死或猜测用途注释；不修改 12 大功能分类、全盘 0 B 守恒或既有 22 个 AI MCP 工具契约。

## 结果

- 已落地自定义目录应用识别补强（支持常见发布目录与工程清单子目录，不影响 `F-05` 与既有回归）与纯 Rust 按文件夹聚合引擎 `src/service/folder_groups.rs`（最长前缀容器折叠 + 真实父目录归组，仅显示真实路径与客观数量/体积，零用途注释），统一承载仅应用、应用+残留、仅残留与仅注册表四类分组。
- 已在 `WinAtlasService`、Tauri 命令与 SEP-1865 MCP UI 桥接接通 `list_app_folders` 与总览 `folder_buckets`，并升级无头二进制 `win-software-mgr-mcp.rs` 补齐 `--help`、`--self-check [--json]`、`scan`/`apps`/`folders` 标配无头 CLI 子命令。
- 验收证据：`cargo clippy --workspace --all-targets -- -D warnings` 零警告、`cargo test --workspace` 69 项测试全绿（含文件夹容器折叠、残留归组与真实二进制 CLI 集成测试）。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 9.2.1 | 补强自定义目录应用发现并实现 `src/service/folder_groups.rs` 最长前缀容器折叠与残留目录聚合算法 | 已完成，覆盖系统容器、自研/开源目录与残留归组单测 | `a2a1aea` |
| 9.2.2 | 在 `WinAtlasService`、DTO、Tauri 命令与 MCP UI 桥接接入 `list_app_folders` 与总览文件夹汇总并通过全量单测 | 已完成，打通双宿转发并补充服务层单测 | `057a0b3` |
| 9.2.3 | 升级无头二进制补齐 `--help`、`--self-check`、`scan`/`apps`/`folders` 与 `--json` 纯 Rust CLI 能力及集成测试 | 已完成，69 项工作空间测试与 CLI E2E 全绿 | `3b5d518` |

## 详细材料

- [施工计划：应用图标与按文件夹分类应用](../施工计划：应用图标与按文件夹分类应用.md)
- [步骤 9 总览](../README.md)
