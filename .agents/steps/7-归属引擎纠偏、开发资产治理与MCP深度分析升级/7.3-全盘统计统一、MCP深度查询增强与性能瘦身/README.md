---
schema: agy-steps/v1
kind: segment
id: "7.3"
step: 7
title: 全盘统计统一、MCP深度查询增强与性能瘦身
status: completed
status_label: 收官
summary: 统一空间总览全盘口径、补齐清理候选中的应用缓存并消除父子双计与禁区误入、修复搜索先截断后过滤并新增开发构建与重复大文件专项工具，同时落地清理预览秒级复用内存树、扫描进度心跳与响应去重瘦身，彻底关闭 F-06、F-08、F-09
---

# 7.3 全盘统计统一、MCP 深度查询增强与性能瘦身

> 状态：**✅ 已收官（2026-12-20）** ｜ 上级：[步骤 7：归属引擎纠偏、开发资产治理与 MCP 深度分析升级](../README.md)

## 计划

把 `7.1`～`7.2` 沉淀的准确归属与专项侦察能力高速、无损、省上下文地暴露给 AI 助手，彻底解决实机诊断中暴露的五大 MCP 体验短板（关闭 `F-06` 剩余部分及 `F-08`、`F-09`）：统一 `winatlas_space_overview` 全盘口径；让 `winatlas_find_cleanup_candidates` 纳入应用缓存、消除父子重复计费并前置通过安全守卫；把搜索过滤下沉至截断前且支持无关键词 Top 大文件排行，新增 `winatlas_find_dev_and_duplicate_bloat` 专项工具；让 `create_cleanup_plan` 秒级复用内存目录树、扫描补齐标准 MCP 进度心跳，并去除响应体重复双份 JSON 序列化。

- **明确不碰什么**：保持既有 21 个 MCP 工具向后兼容、不开放 HTTP/网络端口、暂不改动桌面端 GPUI 视图。

## 结果

已完成全部 4 个小步并彻底关闭 `F-06`、`F-08`、`F-09`（至此步骤 7 关联的 6 项缺陷 `F-05`～`F-10` 全部关闭）：`winatlas_space_overview` 加载全盘树后自动以 100% 字节守恒口径输出各分类与分盘符占比；`winatlas_find_cleanup_candidates` 纳入应用级 `CacheAndLogs`/`Installer`、前置剔除全部 `Forbidden` 禁区并消除父子双计；`winatlas_search_files` 改用有界小顶堆先过滤后截断且支持空关键词 Top 大文件排行；新增第 22 个工具 `winatlas_find_dev_and_duplicate_bloat`；`create_cleanup_plan` 命中内存树且 `mtime` 未变时零磁盘遍历秒级完成（未命中回退单遍合并实测）；`winatlas_scan` 支持标准 `_meta.progressToken` 阶段进度心跳；`ToolCallResult::to_mcp_value()` 去除重复双份 JSON 序列化使典型响应体积降幅 >= 40%。全仓通过 `cargo clippy --all-targets -- -D warnings` 零警告与 `cargo test` 53 项测试全绿。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 7.3.1 | 全盘口径统一与清理候选彻底纠偏（关闭 `F-06`/`F-08`） | `winatlas_space_overview` 对齐全盘树 100% 字节；`winatlas_find_cleanup_candidates` 纳入应用缓存、前置守卫零禁区并消除父子双计，新增 `drive`/`risk_level` 筛选 | `f1892d4` |
| 7.3.2 | 全盘搜索先过滤后截断与新增专项只读工具 | `search_nodes_filtered` 有界堆先过滤后截断且支持无关键词 Top 大文件；新增第 22 个工具 `winatlas_find_dev_and_duplicate_bloat` | `88ec599` |
| 7.3.3 | 清理预览秒级复用内存树与扫描进度心跳（关闭 `F-09`） | `inspect_dir_for_cleanup_preview` 优先零 IO 复用内存 `FsTree`（未命中单遍合并遍历）；`winatlas_scan` 支持 `notifications/progress` 阶段心跳 | `b542072` |
| 7.3.4 | MCP 响应报文去重瘦身与端到端协议测试 | `ToolCallResult::to_mcp_value()` 去除文本块重复 JSON 节省 >= 40% 上下文，补齐单元与真实子进程 E2E 测试（53 项全绿） | `7ebc7a8` |

## 详细材料

- [步骤 7 施工计划](../施工计划：归属引擎纠偏、开发资产治理与MCP深度分析升级.md)
- [待修复清单（F-05～F-10 已全部关闭）](../../待修复清单/待修复清单.md)
