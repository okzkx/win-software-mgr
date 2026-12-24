---
schema: agy-steps/v1
kind: segment
id: "8.4"
step: 8
title: 双宿构建、桌面真机与app-platform内嵌终验
status: planned
status_label: 待开工
summary: 补齐桌面图标与内容指纹增量 Release 双产物构建脚本、同步 README 与 AGENTS 文档，并完成全套自动化测试、桌面 Release 真机截屏与 WM_CLOSE 实测以及真实 MCP / app-platform 内嵌链路终验
---

# 8.4 双宿构建、桌面真机与 app-platform 内嵌终验

> 状态：**⬜ 待开工**（2026-12-24 已立案）｜ 上级：[步骤 8：Tauri 双宿重构与 app-platform 原生内嵌](../README.md)

## 计划

把双宿工程收口成可日常一键构建、可交付、经真机实跑验证的成品：生成高清桌面图标与增量 Release 构建脚本（一键产出 `win-software-mgr.exe`、`win-software-mgr-mcp.exe`、`dist/` 与 `< 10 MiB` 单文件 `dist/agy-app.html`），同步更新项目文档，随后按四层验收矩阵执行全量静态与测试检查、真实 Release 桌面窗多视角高清截屏与 `WM_CLOSE` 点 `X` 退出实测，以及真实 `win-software-mgr-mcp.exe` + `dist/agy-app.html` 在 `app-platform` 内嵌协议下的端到端终验。

- **明确不碰什么**：绝不把临时测试截图或临时状态目录提交进 Git 仓库；绝不跳过真实 `.exe` 启动与目视审图拿纯前端测试冒充桌面端通过。

## 结果

尚未开工（2026-12-24 已立案）。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 8.4.1 | 生成高清图标资源、编写增量双产物构建脚本 `scripts/build-release.ps1` 并同步 `README.md` / `AGENTS.md` | 尚未开工 | - |
| 8.4.2 | 执行全量静态检查、前端单测、Rust clippy/test 与 Release 双宿打包，核验单文件 HTML 体积远低于 10 MiB | 尚未开工 | - |
| 8.4.3 | 桌面端真机实跑验收（暖纸/130% 缩放/深色/设置中心/目录树 `PrintWindow` 截屏实看 + `WM_CLOSE` 3 秒内 `ExitCode=0`） | 尚未开工 | - |
| 8.4.4 | SEP-1865 MCP App 真实链路验收（真实 `win-software-mgr-mcp.exe` + `dist/agy-app.html` 浅/深色跟随与工具调用 + `app-platform` `TauriMcp` 探测验证） | 尚未开工 | - |

## 详细材料

- [步骤 8 施工计划](../施工计划：Tauri双宿重构与app-platform原生内嵌.md)
