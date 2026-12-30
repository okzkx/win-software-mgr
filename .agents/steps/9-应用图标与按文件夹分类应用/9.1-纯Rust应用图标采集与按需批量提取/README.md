---
schema: agy-steps/v1
kind: segment
id: "9.1"
step: 9
title: 纯Rust应用图标采集与按需批量提取
status: planned
status_label: 待开工
summary: 在纯 Rust 扫描器保留多源应用图标元数据并落地 Win32 图标提取与缓存服务，打通 Tauri 与 MCP 双宿批量图标接口，为 9.3 前端显示图标铺路
---

# 9.1 纯 Rust 应用图标采集与按需批量提取

> 状态：**⬜ 待开工**（2026-12-31 已立案）｜ 上级：[步骤 9：应用图标与按文件夹分类应用](../README.md)

## 计划

让后端能够准确采集每个已识别应用的真实图标源，并按前端可视区域按需并发提取、缓存为轻量 Base64 图片返回，同时服务桌面端与 SEP-1865 MCP App，为 `9.3` 界面展示真实应用图标打牢零卡顿底座。

- **打算怎么做**：
  1. 在 `AppRecord` 与注册表、AppX 商店、便携/自定义扫描器中完整保留 `DisplayIcon`（含 `,index`）、`AppxManifest.xml` Logo 变体、主 `.exe` 与快捷方式 `.lnk` 图标源；
  2. 新建纯 Rust `src/scanner/app_icon.rs`，用 Win32 Shell/GDI API 与 `png`/`base64` 稳定提取 32×32/48×48 RGBA 图标（兼容旧版无 Alpha 蒙版与直接读取 `.png`/`.svg`），确保 GDI/HICON 句柄零泄漏；
  3. 在 `WinAtlasService` 接入 `icon_cache` 与并行批量查询 `get_app_icons`，并透传为 Tauri `wa_get_app_icons` 与 MCP App `wa_ui_get_app_icons`。
- **明确不碰什么**：不改前端 UI 页面，不改变目录扫描范围或应用归类规则，绝不在根库引入任何 `tauri::*` 依赖。

## 结果

尚未开工（2026-12-31 已立案）。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 9.1.1 | 扩充 `AppRecord` 图标源字段，补齐注册表 `DisplayIcon`（含索引）、AppX 清单 Logo 与便携应用图标路径采集 | 尚未开工 | 待施工 |
| 9.1.2 | 实现纯 Rust `src/scanner/app_icon.rs` 多源图标提取与 PNG/SVG 紧凑编码（含旧版蒙版兜底、GDI 零泄漏与真机单测） | 尚未开工 | 待施工 |
| 9.1.3 | 在 `WinAtlasService`、Tauri 命令与 MCP UI 桥接接入缓存批量接口 `get_app_icons` 并通过全量校验 | 尚未开工 | 待施工 |

## 详细材料

- [施工计划：应用图标与按文件夹分类应用](../施工计划：应用图标与按文件夹分类应用.md)
- [步骤 9 总览](../README.md)
