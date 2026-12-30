---
schema: agy-steps/v1
kind: segment
id: "9.4"
step: 9
title: Tauri质感、右键菜单、微动效升级与双宿终验
status: planned
status_label: 待开工
summary: 按最新 /tauri 规范升级暖纸/深色/浅白三主题六级克制表面与 MCP 防漂白、落地全局自定义右键菜单与全链路丝滑微动效，并完成内置浏览器审验与 Release 真机终验
---

# 9.4 Tauri 质感、右键菜单、微动效升级与双宿终验

> 状态：**⬜ 待开工**（2026-12-31 已立案）｜ 上级：[步骤 9](../README.md)

## 计划

把整套双宿工作台的视觉层次、原生右键菜单与微动效全部拉齐至最新 `/tauri` 标杆，升级架构守卫脚本与 Vitest 回归，先用本地 Vite + Harness 内置浏览器逐主题审验交互与视觉，再封口完成一次增量 Release 构建与真机 `PrintWindow` + `WM_CLOSE` 终验。

- **打算怎么做**：
  1. 升级 `theme.css`、`app.css`、`TopBar`、`Sidebar`、`SettingsPanel`、`StatusBar`：用 `clean_white`（浅白模式）替代 `warm_beige`，`--bg-topbar`/`--bg-rail` 改由 `--bg-elevated`+`--bg-canvas` 派生彻底防 MCP 漂白，顶栏收至 `40px` 零实心重蓝大块、侧栏坚持扁平透明贴纸行配 3px 左侧竖条、设置缩放预设改柔和高亮，并同步升级 `scripts/check-arch.mjs`；
  2. 新建 `.wa-root` 单实例 `<ContextMenuProvider>` 全局拦截 WebView 原生浏览器右键菜单（放行原生输入框），支持视口自动翻转与键盘导航，为应用、文件夹卡片、残留/文件单元、目录树与空白区标配「资源管理器打开/定位、打开终端、复制路径、安全清理预览」等菜单；
  3. 落地全链路克制丝滑微动效（`usePresence` + `useRetainedValue` 双态弹层与抽屉退场、Grid `0fr ↔ 1fr` 折叠 `animateOnMount = false`、顶栏 Tab 滑移指示器与视图轻淡入、拖拽 `.is-resizing` 关过渡、原地 `✓ 已复制/已保存` 确认及 `prefers-reduced-motion` 降级）并补齐 Vitest 双宿测试；
  4. 跑通全套权威命令，通过本地 Vite + 内置浏览器完成三主题/图标/文件夹/右键菜单/动效审验，最终执行一次增量 Release 构建（`npm run build:release`）与真机 `PrintWindow` + `WM_CLOSE` 终验。
- **明确不碰什么**：不改变两阶段回收站安全清理确认红线；验完立即清理临时进程与 `%TEMP%` 临时截图，严禁入库。

## 结果

尚未开工（2026-12-31 已立案）。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 9.4.1 | 升级 `clean_white` 三主题与六级克制表面防漂白、顶栏去实心蓝块、侧栏透明贴纸行与 `check-arch.mjs` 守卫 | 尚未开工 | 待施工 |
| 9.4.2 | 全局拦截原生右键菜单并落地 `.wa-root` 暖纸浮卡自定义右键菜单（打开目录/定位/终端/复制/清理预览） | 尚未开工 | 待施工 |
| 9.4.3 | 落地 `usePresence`/Grid 折叠/Tab 滑移/原地确认等全链路微动效并补齐 Vitest 双宿回归测试 | 尚未开工 | 待施工 |
| 9.4.4 | 全套权威校验、Vite + 内置浏览器多主题视觉验收与增量 Release 真机截屏 + `WM_CLOSE` 终验 | 尚未开工 | 待施工 |

## 详细材料

- [施工计划：应用图标与按文件夹分类应用](../施工计划：应用图标与按文件夹分类应用.md)
- [步骤 9 总览](../README.md)
