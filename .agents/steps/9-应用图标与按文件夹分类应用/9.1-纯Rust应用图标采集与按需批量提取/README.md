---
schema: agy-steps/v1
kind: segment
id: "9.1"
step: 9
title: 纯Rust应用图标采集与按需批量提取
status: completed
status_label: 收官
summary: 在纯 Rust 扫描器保留多源图标元数据并落地 Win32 图标提取与缓存服务，同时修复空 data_dir 写脏文件、外部进程 stdio 管道隔离、open_in_terminal、CleanWhite 主题枚举与 NSIS 简体中文配置
---

# 9.1 纯 Rust 应用图标采集、按需批量提取与底层安全加固

> 状态：**✅ 收官（2026-12-31 合入 `step/9`）** ｜ 上级：[步骤 9](../README.md)

## 计划

让纯 Rust 业务层能够准确采集并按需并发提取每个已识别应用的真实 Windows 图标，同时一次修齐 `/tauri` 自我审查发现的 4 项 Rust 底层安全、偏好兼容与打包配置缺口，为后续 `9.2`～`9.4` 打牢双宿底座。

- **打算怎么做**：
  1. 在 `AppRecord` 与注册表、AppX 商店、便携/自定义扫描器中保留 `DisplayIcon`（含 `,index`）、`AppxManifest.xml` Logo 变体、主 `.exe` 与 `.lnk` 图标源；
  2. 新建纯 Rust `src/scanner/app_icon.rs`，用 Win32 Shell/GDI API 与 `png`/`base64` 稳定提取紧凑 Base64 图标（兼容旧版无 Alpha 蒙版与 `.png`/`.svg`），确保 GDI/HICON 句柄零泄漏；
  3. 在 `WinAtlasService` / Tauri / MCP 接入并发缓存接口 `get_app_icons`，并同步修复空 `--data_dir` 回落共享原生目录、`src/actions/mod.rs` 切断 `Stdio::null()` + `/select,"..."` 安全引号 + 新增 `open_in_terminal`、`ThemeId::CleanWhite`（兼容 `warm_beige`）以及 `tauri.conf.json` NSIS 简体中文 `both` 配置。
- **明确不碰什么**：不改前端 UI 页面与样式，不改变扫描目录归类逻辑，绝不在根库引入任何 `tauri::*` 依赖。

## 结果

- 已完成多源应用图标元数据保留、纯 Rust Win32 图标提取模块 `src/scanner/app_icon.rs`（含旧版无 Alpha 蒙版与单色图标兜底、RAII 句柄零泄漏、工程 SVG/PNG 回退）以及 `WinAtlasService` 并发缓存批量接口 `get_app_icons`，并同步透传至 Tauri 命令与 SEP-1865 MCP App 桥接工具。
- 已同步闭环 `/tauri` 自审的 4 项 Rust/打包底层问题：过滤空 `--data_dir=` 并默认共享 `%LOCALAPPDATA%\WinAtlas\desktop`、为资源管理器/终端/启动程序统一切断 `Stdio::null()` 与剥离 `\\?\` 前缀并新增 `open_in_terminal`、将第三主题升级为 `ThemeId::CleanWhite`（无损兼容旧 `warm_beige`）、在 `tauri.conf.json` 配置 NSIS `installMode: "both"` 与简体中文默认向导。
- 验收证据：`npm run check:arch` 通过、`cargo clippy --workspace --all-targets -- -D warnings` 零警告、`cargo test --workspace` 67 项测试全绿（含真实 `icon.ico` / `explorer.exe` 图标提取、缓存命中与空 `--data_dir` 回归）。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 9.1.1 | 扩充 `AppRecord` 图标源字段，补齐注册表 `DisplayIcon`（含索引）、AppX 清单 Logo 与便携应用图标路径采集 | 已完成，保留全源图标路径与索引并补齐 MRT 图标单测 | `2cb61a3` |
| 9.1.2 | 实现纯 Rust `src/scanner/app_icon.rs` 多源图标提取与 PNG/SVG 紧凑编码（含旧版蒙版兜底、GDI 零泄漏与真机单测） | 已完成，支持 `.svg`/`.png`/`.ico`/`.exe`/`.dll`/`.lnk` 提取并过真机单测 | `d82f379` |
| 9.1.3 | 接入 `WinAtlasService`/Tauri/MCP `get_app_icons` 与 `open_in_terminal`，修复空 `--data_dir`、`Stdio::null()`、`CleanWhite` 枚举与 NSIS 配置 | 已完成，67 项工作空间测试与 `clippy` 零警告全绿 | `4d6be7f` |

## 详细材料

- [施工计划：应用图标与按文件夹分类应用](../施工计划：应用图标与按文件夹分类应用.md)
- [步骤 9 总览](../README.md)
