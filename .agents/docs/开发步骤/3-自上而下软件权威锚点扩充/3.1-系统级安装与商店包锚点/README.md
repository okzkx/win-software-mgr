---
schema: agy-steps/v1
kind: segment
id: "3.1"
step: 3
title: 系统级安装与商店包锚点
status: completed
status_label: ✅ 收官
summary: 补齐微软商店 AppX/MSIX、Windows Installer（MSI）文件级组件与系统服务/自启三类系统权威来源并建立统一锚点库，全套 21 项测试与 Clippy 零警告通过并合入主干
---

# 3.1 系统级安装与商店包锚点

> 状态：**✅ 收官（2026-12-19）** ｜ 上级：[步骤 3：自上而下软件权威锚点扩充](../README.md)

## 计划

把微软商店应用、MSI 安装包文件记录以及只注册在 Windows 服务和开机自启里的后台软件纳入统一的应用锚点库，让目前看不出归属的 `Packages` 沙箱目录和隐形驱动/代理工具都找到准确主人，为步骤 4 交汇引擎铺路；本段全程只读采集，不碰第三方游戏平台清单也不改动桌面 UI。

## 结果

已完成全部 3 个小步并通过 `cargo clippy --all-targets -- -D warnings` 零警告与全部 21 项单元测试/集成测试：
- 建立统一权威锚点库 `src/scanner/anchors.rs`（支持最长路径前缀匹配）。
- 接入微软商店 AppX/MSIX 只读枚举（`src/scanner/appx.rs`），自动配对 `%LOCALAPPDATA%\Packages\<Family>` 沙箱目录并过滤运行框架包。
- 接入只读 MSI 产品与组件目录锚点（`src/scanner/msi.rs`），绝不触发 MSI 自修复弹窗，实机采集耗时 < 1 秒。
- 接入第三方 Windows 服务、Run/RunOnce 自启键、启动文件夹与计划任务 XML 发现（`src/scanner/services_startup.rs`），自动过滤系统内置宿主进程。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 3.1.1 | 解析微软商店 AppX/MSIX 应用清单并配对 `AppData\Local\Packages` 沙箱数据目录 | 已完成 `src/scanner/appx.rs` 与 `anchors.rs`，实机只读枚举与单测通过 | `ca325e2` |
| 3.1.2 | 只读枚举 Windows Installer（MSI）已安装产品与核心文件级路径锚点 | 已完成 `src/scanner/msi.rs`，路径清洗、系统目录过滤与实机速度单测通过 | `a360355` |
| 3.1.3 | 采集第三方 Windows 服务、计划任务与开机自启可执行路径（过滤系统内置项）并补齐单测 | 已完成 `src/scanner/services_startup.rs`，复杂命令行与计划任务 XML 单测通过 | `25bcb79` |

## 详细材料

- [施工计划：系统级安装与商店包锚点](施工计划：系统级安装与商店包锚点.md)
- [步骤 3 总纲施工计划](../施工计划：自上而下软件权威锚点扩充.md)
