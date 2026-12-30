---
schema: agy-steps/v1
kind: segment
id: "9.4"
step: 9
title: Tauri质感、右键菜单、微动效升级与双宿终验
status: completed
status_label: 收官
summary: 按最新 /tauri 规范升级暖纸/深色/浅白三主题六级克制表面与 MCP 防漂白、落地全局自定义右键菜单与全链路丝滑微动效，并完成内置浏览器审验与 Release 真机终验
---

# 9.4 Tauri 质感、右键菜单、微动效升级与双宿终验

> 状态：**✅ 收官（2026-12-31 完成）** ｜ 上级：[步骤 9](../README.md)

## 计划

把整套双宿工作台的视觉层次、原生右键菜单与微动效全部拉齐至最新 `/tauri` 标杆，升级架构守卫脚本与 Vitest 回归，先用本地 Vite + Harness 内置浏览器逐主题审验交互与视觉，再封口完成一次增量 Release 构建与真机 `PrintWindow` + `WM_CLOSE` 终验。

- **打算怎么做**：
  1. 升级 `theme.css`、`app.css`、`TopBar`、`Sidebar`、`SettingsPanel`、`StatusBar`：用 `clean_white`（浅白模式）替代 `warm_beige`，`--bg-topbar`/`--bg-rail` 改由 `--bg-elevated`+`--bg-canvas` 派生彻底防 MCP 漂白，顶栏收至 `40px` 零实心重蓝大块、侧栏坚持扁平透明贴纸行配 3px 左侧竖条、设置缩放预设改柔和高亮，并同步升级 `scripts/check-arch.mjs`；
  2. 新建 `.wa-root` 单实例 `<ContextMenuProvider>` 全局拦截 WebView 原生浏览器右键菜单（放行原生输入框），支持视口自动翻转与键盘导航，为应用、文件夹卡片、残留/文件单元、目录树与空白区标配「资源管理器打开/定位、打开终端、复制路径、安全清理预览」等菜单；
  3. 落地全链路克制丝滑微动效（`usePresence` + `useRetainedValue` 双态弹层与抽屉退场、Grid `0fr ↔ 1fr` 折叠 `animateOnMount = false`、顶栏 Tab 滑移指示器与视图轻淡入、拖拽 `.is-resizing` 关过渡、原地 `✓ 已复制/已保存` 确认及 `prefers-reduced-motion` 降级）并补齐 Vitest 双宿测试；
  4. 跑通全套权威命令，通过本地 Vite + 内置浏览器完成三主题/图标/文件夹/右键菜单/动效审验，最终执行一次增量 Release 构建（`npm run build:release`）与真机 `PrintWindow` + `WM_CLOSE` 终验。
- **明确不碰什么**：不改变两阶段回收站安全清理确认红线；验完立即清理临时进程与 `%TEMP%` 临时截图，严禁入库。

## 结果

已按最新 `/tauri` 规范完成全部视觉层级、全局自定义右键菜单、全链路丝滑微动效升级与双宿终验：
- **三主题与防漂白表面**：用 `clean_white`（浅白模式）替换旧 `warm_beige`（兼容旧偏好自动升迁），`--bg-topbar`/`--bg-rail`/`--bg-rail-panel` 改为基于 `--bg-elevated` 与 `--bg-canvas` 派生彻底杜绝 MCP 宿主漂白；顶栏收至 `40px` 零实心深蓝大块，侧栏切换为扁平透明贴纸行配 3px 左侧竖条，并升级 `scripts/check-arch.mjs` 守卫 NSIS 与主题规范。
- **全局自定义右键菜单与原地确认**：在 `.wa-root` 内挂载单实例 `<ContextMenuProvider>`，拦截 WebView 原生浏览器菜单并放行原生输入框，为文件夹卡片、应用行、残留/非应用单元、目录树与空白区配齐「资源管理器打开/定位、打开终端、复制路径、安全清理预览」等菜单，同时在右侧检视器加入「打开终端」与 `✓ 已复制` / `✓ 已保存` 原地确认态，清理 `OverviewView` 重复文件夹卡片并加固菜单未缩放边界钳位。
- **全链路微动效与分层终验**：落地 `usePresence` / `useRetainedValue` 覆盖全部弹窗与窄屏抽屉遮罩、TopBar Tab 滑移指示器、视图轻淡入、拖拽改宽零延迟与 `prefers-reduced-motion` 全量降级；`npm run check:arch`、`typecheck`、Vitest 7/7、`cargo clippy --workspace --all-targets -- -D warnings` 零警告、`cargo test --workspace` 69/69 全绿；通过本地 Vite + Harness 内置浏览器完成三主题/图标/文件夹/右键菜单交互审验（零控制台报错、零破图），并通过单次汇总 `build:release`（`dist/agy-app.html` 741.48 KB、`win-software-mgr-mcp.exe` 4.75 MB、`win-software-mgr.exe` 13.15 MB）、无头 CLI 实机 `folders --json`（20 目录 / 238 应用 / 428 残留）与桌面真机 `PrintWindow` + `WM_CLOSE`（`ExitCode=0`）验收。

## 任务与记录

| 编号 | 打算做什么 | 结果 | 记录 |
|---|---|---|---|
| 9.4.1 | 升级 `clean_white` 三主题与六级克制表面防漂白、顶栏去实心蓝块、侧栏透明贴纸行与 `check-arch.mjs` 守卫 | 已完成 | `254198f` 落地浅白模式与六级表面防漂白派生、顶栏 40px 减负与侧栏透明贴纸行，并扩展 `check-arch.mjs` 守卫规则 |
| 9.4.2 | 全局拦截原生右键菜单并落地 `.wa-root` 暖纸浮卡自定义右键菜单（打开目录/定位/终端/复制/清理预览） | 已完成 | `4ad2231` 挂载单实例 `<ContextMenuProvider>` 覆盖全部实体与空白区并放行输入框，补齐检视器「打开终端」与原地复制/保存确认态 |
| 9.4.3 | 落地 `usePresence`/Grid 折叠/Tab 滑移/原地确认等全链路微动效并补齐 Vitest 双宿回归测试 | 已完成 | `f06be34` 新增 `presence.ts` 双态进出与退场快照、TopBar 滑移指示器、视图轻淡入与减动效降级，Vitest 扩至 7/7 全绿 |
| 9.4.4 | 全套权威校验、Vite + 内置浏览器多主题视觉验收与增量 Release 真机截屏 + `WM_CLOSE` 终验 | 已完成 | `6455080` 加固菜单边界钳位与副标题省略排版；内置浏览器三主题/右键审验、69 项 Rust 测试、Release 双产物与真机 `WM_CLOSE`（`ExitCode=0`）全绿 |

## 详细材料

- [施工计划：应用图标与按文件夹分类应用](../施工计划：应用图标与按文件夹分类应用.md)
- [步骤 9 总览](../README.md)
