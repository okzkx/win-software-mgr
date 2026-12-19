---
schema: agy-steps/v1
kind: segment
id: "3.2"
step: 3
title: 多游戏平台与文件关联锚点
status: completed
status_label: ✅ 收官
summary: 接入 Epic/WeGame/米哈游/战网清单、Winget/Cargo/uv/npm 包管理器工具发现与系统文件后缀默认打开方式，并关闭待修复 F-04，全套 25 项测试与 Clippy 零警告通过并合入主干
---

# 3.2 多游戏平台与文件关联锚点

> 状态：**✅ 收官（2026-12-19）** ｜ 上级：[步骤 3：自上而下软件权威锚点扩充](../README.md)

## 计划

在 `1.3` 已接通 Steam 的基础上，把个人 Windows 电脑上常见的其他游戏平台、开发命令行包管理器和文件后缀默认打开方式一并接进来，同时修补少量外设软件漏分规则（待修复 `F-04`），为步骤 4 区分「软件自有文件」和「用户个人产出文件」提供依据；本段不碰底层文件遍历与前端 UI。

## 结果

已完成全部 3 个小步并通过 `cargo clippy --all-targets -- -D warnings` 零警告与全部 25 项单元测试/集成测试：
- 新增 `src/scanner/game_launchers.rs`，支持 Epic Games、WeGame、米哈游 HoYoPlay 与战网本地只读清单解析并与注册表项去重合并。
- 扩展 `src/scanner/portable_git.rs` 支持 Winget 便携包、Cargo、uv/pipx 与 npm 本地工具集发现（纯本地只读，无慢速子进程，零 0 B 噪声），并补齐游戏外设分类规则关闭待修复 `F-04`（`BetopGame` 自动归入游戏与平台）。
- 新增 `src/scanner/file_associations.rs`，只读读取常见扩展名的默认打开软件映射并挂入 `AuthorityAnchorSet`。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 3.2.1 | 实现 Epic、WeGame、米哈游（HoYoPlay）与战网本地清单解析，补全跨盘游戏路径与体积锚点 | 已完成 `src/scanner/game_launchers.rs`，四大平台样例与异常格式单测通过 | `ea47cd4` |
| 3.2.2 | 扩充 Winget、Cargo、uv/pip、npm 全局命令行工具发现，并顺手补齐外设软件规则（解决 F-04） | 已完成包管理器聚合发现与外设分类规则，`BetopGame` 回归测试通过 | `a2f55cd` |
| 3.2.3 | 读取 Windows 文件扩展名默认打开方式（`UserChoice`/`ProgID`），建立「后缀 → 关联打开应用」查询表 | 已完成 `src/scanner/file_associations.rs`，模板解析与实机后缀查询通过 | `7c78163` |

## 详细材料

- [施工计划：多游戏平台与文件关联锚点](施工计划：多游戏平台与文件关联锚点.md)
- [步骤 3 总纲施工计划](../施工计划：自上而下软件权威锚点扩充.md)
- [待修复清单（F-04）](../../待修复清单/待修复清单.md)
