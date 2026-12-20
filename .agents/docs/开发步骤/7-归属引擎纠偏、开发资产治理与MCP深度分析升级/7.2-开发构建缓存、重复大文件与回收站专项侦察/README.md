---
schema: agy-steps/v1
kind: segment
id: "7.2"
step: 7
title: 开发构建缓存、重复大文件与回收站专项侦察
status: completed
status_label: 收官
summary: 新增可一键重建的开发构建与包缓存专项识别、两级快速跨盘重复大文件（硬链接零误报）与分卷/已解压压缩包对照，以及各盘符回收站、系统保留空间与易膨胀应用软件内清理健康提示，全程严格只读并关闭 F-10
---

# 7.2 开发构建缓存、重复大文件与回收站专项侦察

> 状态：**✅ 已收官（2026-12-20）** ｜ 上级：[步骤 7：归属引擎纠偏、开发资产治理与 MCP 深度分析升级](../README.md)

## 计划

在 `7.1` 准确归属底座之上，为普通用户与开发者最常被占用几十到上百 GB 的隐形空间黑洞建立统一纯只读专项侦察引擎（`src/classifier/bloat.rs`），为 `7.3` 暴露给 AI 助手与 `7.4` 展示到桌面工作台做好数据供给：识别 Unity `Library/`、Rust `target/`、`node_modules/`、Unreal 中间缓存、全局包缓存、`.hprof`/`.dmp`/`.snap` 崩溃转储及 Temp 重复安装器残骸并区分活跃/沉睡项目；两级快速检出跨盘重复大文件（跳过硬链接与回收站）和分卷/已解压压缩包对照；建立各盘符回收站、系统保留文件与易膨胀应用健康提示独立账本。

- **明确不碰什么**：全程严格只读，绝不自动清空回收站、不自动删除重复文件、不调用外部构建清理命令。

## 结果

已按计划完成全部 3 个小步并关闭待修复项 `F-10`：`src/classifier/bloat.rs` 完整落地 `scan_dev_build_caches`、`scan_duplicate_large_files`、`scan_archives_and_extracted_pairs`、`scan_recycle_system_and_health_tips` 与统一入口 `run_bloat_diagnostics`，同时补齐 `.hprof`/`.snap`/`.mdmp` 与 `.7z.001`/`.part1.rar`/`.r00` 分卷压缩包的非应用分类识别。全仓通过 `cargo clippy --all-targets -- -D warnings` 零警告、`cargo test --lib` 41 项与 `cargo test --test core_pipeline` 9 项全绿（含真实 NTFS 硬链接不误报重复验证）。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 7.2.1 | 开发构建产物与包缓存专项识别（关闭 `F-10`） | 补齐 `.hprof`/`.snap`/分卷压缩包分类，落地 Unity `Library`/Rust `target`/`node_modules`/UE/全局包缓存/崩溃转储/Temp 重复残骸识别与活跃/沉睡判定 | `3aecb2d` |
| 7.2.2 | 跨盘重复大文件与“已解压压缩包”对照侦察 | 落地体积分桶 → 并发局部指纹 → 全量流式校验与 NTFS 硬链接二次去重，以及分卷分组和同名/高相似解压目录对照 | `6144961` |
| 7.2.3 | 回收站、系统保留空间与大体积应用配置健康提示 | 落地各盘 `$Recycle.Bin` 大头明细、`pagefile.sys`/`hiberfil.sys` 独立统计及浏览器/聊天/AI 模型/WSL2 软件内清理健康提示 | `9a5cca9` |

## 详细材料

- [步骤 7 施工计划](../施工计划：归属引擎纠偏、开发资产治理与MCP深度分析升级.md)
- [待修复清单（已关闭 F-10）](../../待修复清单/待修复清单.md)
