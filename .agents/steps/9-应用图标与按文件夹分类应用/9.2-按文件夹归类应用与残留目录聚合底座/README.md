---
schema: agy-steps/v1
kind: segment
id: "9.2"
step: 9
title: 按文件夹归类应用与残留目录聚合底座
status: planned
status_label: 待开工
summary: 补强自定义目录应用识别并在纯 Rust 服务层实现按真实文件夹路径聚合应用与孤立残留目录的查询引擎（零用途注释），为 9.3 前端文件夹视图铺路
---

# 9.2 按文件夹归类应用与残留目录聚合底座

> 状态：**⬜ 待开工**（2026-12-31 已立案）｜ 上级：[步骤 9：应用图标与按文件夹分类应用](../README.md)

## 计划

在纯 Rust 核心服务层实现「按真实磁盘文件夹路径聚合应用与孤立残留」的数据底座，并补强用户自定义目录（如 `D:\Workspace\GithubSelf`、`D:\Workspace\Github`）内自研与开源应用的发现能力，直接为 `9.3` 前端按文件夹展示提供同源接口。

- **打算怎么做**：
  1. 优化 `CustomDirectory` 下的主程序与工程应用发现（覆盖 `bin`/`dist`/`release`/`out`/`target/release`/`src-tauri/target/release` 与含工程清单的子目录，严格守住 `F-05` 与既有单测）；
  2. 新建 `src/service/folder_groups.rs`，采用「自定义目录/标准容器最长前缀折叠 + 真实父目录归一化」把每个应用与每个 `OrphanedAppResidue` 残留单元归入其真实文件夹路径（零文件夹用途注释）；
  3. 在 `WinAtlasService`、`dto.rs`、Tauri 命令与 MCP UI 桥接新增 `list_app_folders` 查询接口与 `OverviewDto.folder_buckets` 轻量化汇总，并补全单元与服务层测试。
- **明确不碰什么**：不给文件夹写死或猜测用途注释；不修改 12 大功能分类、全盘 0 B 守恒或既有 22 个 AI MCP 工具契约。

## 结果

尚未开工（2026-12-31 已立案）。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 9.2.1 | 补强自定义目录应用发现并实现 `src/service/folder_groups.rs` 最长前缀容器折叠与残留目录聚合算法 | 尚未开工 | 待施工 |
| 9.2.2 | 在 `WinAtlasService`、DTO、Tauri 命令与 MCP UI 桥接接入 `list_app_folders` 与总览文件夹汇总并通过全量单测 | 尚未开工 | 待施工 |

## 详细材料

- [施工计划：应用图标与按文件夹分类应用](../施工计划：应用图标与按文件夹分类应用.md)
- [步骤 9 总览](../README.md)
