---
schema: agy-steps/v1
kind: segment
id: "7.4"
step: 7
title: 桌面端同步联动、卸载迁移建议与全流程真机验收
status: completed
status_label: 收官
summary: 在现有浅白淡黄色桌面工作台同步接入全盘专项空间体检、回收站独立账本与右侧检查器只读卸载/应用内瘦身/跨盘迁移建议，更新 MCP 内置提示词与 README 至 22 个工具，并通过零警告 clippy、54 项全量回归测试与 Release 真机实测终验
---

# 7.4 桌面端同步联动、卸载迁移建议与全流程真机验收

> 状态：**✅ 已收官（2026-12-20）** ｜ 上级：[步骤 7：归属引擎纠偏、开发资产治理与 MCP 深度分析升级](../README.md)

## 计划

把 `7.1`～`7.3` 在归属引擎、专项侦察与 MCP 侧补齐的全部能力平滑同步到既有浅白淡黄色 GPUI 桌面工作台，补齐面向软件治理决策的只读卸载命令、应用内清理步骤与跨盘搬家建议，并完成全量回归测试与 Release 真机实测终验。

- **明确不碰什么**：绝不自动调用第三方卸载器、绝不自动创建 NTFS 目录联接，绝不破坏既有浅白淡黄色 6 视图整体视觉风格，且继续严守回收站与两阶段确认安全红线。

## 结果

已完成全部 3 个小步并通过全量回归与 Release 真机实测终验：

1. **桌面端全盘专项体检与回收站联动（`7.4.1`）**：在 `ScanReport` 预计算零磁盘 IO 的 `bloat_summary`，在「空间总览」页新增浅白淡黄色卡片样式的「全盘专项空间体检」面板（展示开发构建缓存、已解压待核对压缩包、系统回收站、系统保留文件与应用内安全瘦身提示，点击可一键跳转「全盘目录树」精准定位），并在「全盘目录树」顶栏空间守恒条补齐「系统回收站」独立占比项。
2. **只读卸载命令、应用内瘦身与跨盘迁移建议（`7.4.2`）**：在 `src/classifier/bloat.rs` 新增 `AppOptimizationAdvice` 与 `build_app_optimization_advice`，结合注册表卸载命令、`winget` 参考命令、微信/QQ/飞书/浏览器/Unity/Steam 官方应用内清理路径与本机目标卷剩余空间生成只读优化建议；同步接入 MCP `winatlas_get_app_detail` 详情与桌面端右侧检查器，并更新 `disk_space_audit` 提示词、`SAFETY_POLICY_MARKDOWN` 与 [README.md](../../../../README.md) 到 22 个工具与步骤 7 排查工作流。
3. **全仓回归与 Release 真机终验（`7.4.3`）**：
   - `cargo clippy --all-targets -- -D warnings`：**0 警告通过**；
   - `cargo test`：**54 项测试全绿**（43 项 lib 单元测试 + 9 项 `core_pipeline` 集成测试 + 2 项 `mcp_e2e` 真实子进程端到端测试）；
   - `cargo build --release`：30.38s 编译通过；
   - **Release 真机 `--mcp` 实测**：`--mcp-config-snippet` 输出合法 JSON；`tools/list` 返回 22 个工具（含 `winatlas_find_dev_and_duplicate_bloat`）；扫描真实仓库 `D:\Workspace\GithubSelf\win-software-mgr` 触发 9～10 次 `notifications/progress` 阶段进度心跳、字节守恒误差 `0 B`（`vol_exact=True`）；`winatlas_space_overview` 以 `scope_mode=full_volume` 输出全盘统一口径且响应文本不含重复 JSON 块；`winatlas_find_dev_and_duplicate_bloat` 精准检出 10.46 GB 的活跃 Rust `target` 构建目录；`winatlas_find_cleanup_candidates` 筛出 450 处候选（79.84 GB）并前置过滤 120 处禁区、`forbidden_count=0`；`winatlas_get_app_detail` 正确返回实机应用只读卸载建议；`winatlas_plan_cleanup` 复用内存 `FsTree` 预览 `target\debug` 耗时仅 **2 ms**；
   - **Release 桌面端 `--view overview` 启动冒烟**：窗口标题正常渲染、稳定运行无崩溃并正常退出。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 7.4.1 | 桌面端同步展示回收站、开发缓存与已解压压缩包诊断 | 预计算 `ScanReport::bloat_summary`，总览页新增「全盘专项空间体检」与一键目录树定位，目录树顶栏补齐回收站守恒占比 | `739a859` |
| 7.4.2 | 只读卸载命令、应用内清理与跨盘搬家建议 | 新增 `build_app_optimization_advice`，同步接入 `winatlas_get_app_detail`、右侧检查器、MCP 提示词与 `README.md` | `cc0e3ef` |
| 7.4.3 | 全仓回归测试、Release 编译与真机实测终验 | `clippy` 零警告、54 项测试全绿、Release `--mcp`（22 工具/0 B 守恒/2 ms 预览/心跳/瘦身）与桌面端启动冒烟全部通过 | 本段实测验收 |

## 详细材料

- [步骤 7 施工计划](../施工计划：归属引擎纠偏、开发资产治理与MCP深度分析升级.md)
- [待修复清单（F-05～F-10 已全部关闭）](../../待修复清单/待修复清单.md)
- [外置拓展需求（关联 #6 只读边界说明）](../../外置拓展需求/外置拓展需求.md)
