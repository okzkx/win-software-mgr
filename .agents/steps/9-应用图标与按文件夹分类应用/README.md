---
schema: agy-steps/v1
kind: step
id: 9
title: 应用图标、按文件夹分类与Tauri规范对齐升级
milestone: M9
status: completed
status_label: 全段收官
summary: 补齐 Windows 真实应用图标按需提取、按真实文件夹路径分类展示应用与孤立残留（零用途注释），并按最新 /tauri 规范完成三大主题（含浅白模式）、防漂白派生、暖纸自定义右键菜单、全链路丝滑微动效、无头 CLI、NSIS 与共享数据目录全面升级
updated_at: "2026-12-31"
docs:
  plans:
    - title: 施工计划：应用图标与按文件夹分类应用
      path: 施工计划：应用图标与按文件夹分类应用.md
---

# 步骤 9：应用图标、按文件夹分类与 Tauri 规范对齐升级

> 状态：**✅ 全段收官（2026-12-31 完成）** ｜ 对应[执行路线图](../学习目标实现步骤.md)

让电脑应用管理（WinAtlas）在补齐「真机应用图标」与「按真实文件夹分类查看应用和残留」两项核心功能的同时，对照最新 `/tauri` 桌面与双宿工程规范完成全仓自我审查与升级：补齐纯净浅白主题（替代旧 `warm_beige`）、六级表面克制分层与 MCP 防漂白、全局禁用原生浏览器右键菜单并落地暖纸浮卡自定义右键菜单、全链路双态丝滑微动效、标配纯 Rust 无头 CLI、NSIS 简体中文 `both` 安装配置以及 `--data_dir=` 空串安全回落共享数据目录与外部进程管道隔离。

## 计划

### 为什么要做这一步

1. **应用列表缺少真实程序图标**：目前列表、总览和右侧详情都只显示统一彩色圆点，补齐真实 Windows 程序图标后一眼即可定位目标软件。
2. **用户需要按真实文件夹盘点应用与残留**：现有界面仅有 12 大功能分类平铺列表，用户更习惯直接按实际文件夹（如 `C:\Program Files`、`C:\Program Files (x86)`、`D:\Workspace\GithubSelf`、`D:\Workspace\Github`、`C:\Users\...\AppData\Local` 等）看清哪些目录放着哪些应用、哪些目录留着卸载残留，且不需要软件自作聪明地注释文件夹用途。
3. **对照最新 `/tauri` 规范自审暴露 9 项高价值缺口**：
   - **P0 根目录写脏文件**：`win-software-mgr-mcp.exe` 收到 `--data_dir=` 空串时未回落默认目录，导致在仓库根目录误写出 `preferences.json`；
   - **P0 MCP 外部进程管道风险**：`reveal_in_explorer` 与 `launch_executable` 未设 `Stdio::null()` 且缺 `open_in_terminal` 与 `/select,"..."` 引号保护；
   - **P1 主题与表面层级过时**：仍保留旧 `warm_beige` 羊皮纸而非辨识度更高的 `clean_white`（浅白模式），`--bg-rail` 混入 `--bg-surface` 存在 MCP 嵌入漂白风险，顶栏与缩放预设仍有实心深蓝大块，侧栏选中态偏亮白厚卡；
   - **P1 缺少自定义右键菜单**：未全局拦截 WebView2 原生浏览器右键菜单，卡片/目录/文件缺少「打开目录 / 定位文件 / 打开终端 / 复制路径 / 安全清理预览」右键操作；
   - **P1 缺少双态丝滑微动效**：弹窗/设置/命令面板关闭瞬间硬卸载闪没，缺少 `usePresence` / `useRetainedValue`、Grid `0fr ↔ 1fr` 折叠、Tab 滑移指示器、原地成功确认与 `prefers-reduced-motion` 降级；
   - **P1 缺少标配无头 CLI 与 NSIS 默认配置**：`win-software-mgr-mcp.exe` 缺少 `--help` / `--self-check` / `--json` 及 `apps` / `folders` / `scan` 业务子命令；`tauri.conf.json` 缺少 NSIS `installMode: "both"` 与 `languages: ["SimpChinese", "English"]`。

### 总体打算怎么干

1. **先打通纯 Rust 图标提取与底层安全加固（`9.1`）**：保留多源应用图标元数据，落地纯 Rust Win32 图标提取与进程内缓存服务（透传桌面与 MCP 双宿），同步修补 `--data_dir=` 空串回落、`Stdio::null()` + `open_in_terminal`、`ThemeId::CleanWhite`（兼容 `warm_beige`）与 NSIS `both` + 简体中文配置。
2. **再落按文件夹归类应用/残留聚合与无头 CLI 标配（`9.2`）**：补强自定义目录内自研/开源应用发现，落地纯 Rust 最长前缀容器折叠与孤立残留按文件夹聚合接口（零用途注释），并把无头二进制升级为带 `--help` / `--self-check` / `--json` 与业务子命令的标准 CLI。
3. **接着完成双宿前端应用图标与按文件夹/残留分类视图（`9.3`）**：实现批量防抖 `<AppIcon />` 组件接入全工作台，在「应用」视图提供「按文件夹 / 按功能」一键切换（默认「按文件夹」直达），展示纯路径文件夹卡片、残留分区与一键安全清理预览、快捷「+ 添加文件夹」按钮及侧栏文件夹跳转。
4. **最后按 `/tauri` 拉满质感、右键菜单、全链路微动效并完成双宿终验（`9.4`）**：落地暖纸/深色/浅白三主题六级克制表面与防漂白派生、单实例 `<ContextMenuProvider>` 暖纸自定义右键菜单、全链路双态进出场与折叠/成功微动效、强化 `check-arch.mjs` 与 Vitest 回归，先经本地 Vite + 内置浏览器完成多主题与交互审验，再封口执行一次增量 Release 打包与桌面真机截屏 + `WM_CLOSE` 终验。

### 明确不碰什么（红线）

- **绝不给文件夹加猜测性用途注释**：文件夹分组标题只展示真实磁盘路径与客观数量/体积，绝不附加「系统级 x64 / 开源应用 / 用户级应用」等猜测说明。
- **绝不破坏既有核心契约与清理安全红线**：12 大功能分类、全盘 0 B 守恒、`F-05` 防构建产物误晋升、22 个 AI MCP 工具及两阶段回收站安全清理机制全部保持兼容，绝不新增静默硬删。
- **绝不违背纯 Rust 零 `tauri::*` 耦合与双宿共享原生数据目录原则**：业务逻辑全部沉淀在根 `src/`，桌面端、MCP App 与 CLI 默认共享同一份 `%LOCALAPPDATA%\WinAtlas\` 数据目录，绝不向业务目录写私有状态。

## 结果

步骤 9 全部 4 个分段（`9.1`～`9.4`）已于 2026-12-31 全段收官并经 `--no-ff` 合入主干 `main`：
- **真机 Windows 应用图标全链路（`9.1` + `9.3`）**：保留多源图标元数据并落地纯 Rust Win32 图标提取与进程内缓存服务（`src/scanner/app_icon.rs`，零 `tauri::*`），覆盖 `.exe`/`.dll`/`.ico`/`.lnk`/AppX Logo/`.svg`/`.png`，经双宿批量接口与 `<AppIcon />` 在总览、应用列表、右侧检视器与命令面板呈现真实应用图标。
- **按真实文件夹分类应用与孤立残留（`9.2` + `9.3`）**：补强自定义目录应用发现并新增最长前缀容器折叠与残留聚合服务（`src/service/folder_groups.rs`）；前端「应用」视图默认进入「按文件夹」模式（可一键切回「按功能」），仅展示真实文件夹路径与应用/残留客观统计，绝不附加猜测性用途注释，并提供筛选、排序、快捷「+ 添加文件夹」、侧栏直达与残留一键清理预览。
- **对照最新 `/tauri` 规范全面对齐（`9.1` + `9.2` + `9.4`）**：修复空 `--data_dir=` 写脏当前目录的 P0 隐患、补齐外部进程 `Stdio::null()` 与 `open_in_terminal`、补全 NSIS `installMode: "both"` + 简体中文向导、为无头二进制补齐 `--help`/`--self-check`/`scan`/`apps`/`folders`/`--json` 标准 CLI、落地暖纸/深色/浅白（`clean_white`，自动兼容旧 `warm_beige`）六级克制表面与 MCP 防漂白、全局单实例暖纸自定义右键菜单及全链路双态微动效。
- **整步权威验收全绿**：`npm run check:arch`、`typecheck`、Vitest 7/7、`cargo clippy --workspace --all-targets -- -D warnings` 零警告、`cargo test --workspace` 69/69、Harness 内置浏览器三主题/图标/文件夹/右键菜单交互审验、双宿 Release 构建（`win-software-mgr.exe` 13.15 MB、`win-software-mgr-mcp.exe` 4.75 MB、`dist/agy-app.html` 741.48 KB）、无头 CLI 实机 `folders --json`（20 目录 / 238 应用 / 428 残留）与桌面真机 `PrintWindow` + `WM_CLOSE`（`ExitCode=0`）全部通过。

## 施工顺序

| 段 | 文件夹 | 计划做什么 | 实际结果 | 状态 |
|---|---|---|---|---|
| 9.1 | [9.1-纯Rust应用图标采集与按需批量提取](9.1-纯Rust应用图标采集与按需批量提取/README.md) | 保留多源图标元数据，落地纯 Rust Win32 图标提取与双宿缓存接口，并同步修复空 `--data_dir`、外部进程管道隔离、`open_in_terminal`、`CleanWhite` 主题枚举与 NSIS 配置 | 已完成 3 个小步并合入 `step/9`，`check:arch`、`clippy` 零警告与 67 项工作空间测试全绿 | ✅ 收官 |
| 9.2 | [9.2-按文件夹归类应用与残留目录聚合底座](9.2-按文件夹归类应用与残留目录聚合底座/README.md) | 补强自定义目录应用发现，落地纯 Rust 按真实文件夹路径聚合应用与残留的查询服务（零用途注释），并补齐无头 CLI 标配子命令与 `--help`/`--self-check`/`--json` | 已完成 3 个小步并合入 `step/9`，`clippy` 零警告与 69 项工作空间测试全绿 | ✅ 收官 |
| 9.3 | [9.3-双宿前端应用图标与按文件夹分类工作台](9.3-双宿前端应用图标与按文件夹分类工作台/README.md) | 双宿前端接入批量 `<AppIcon />`、在「应用」页落地「按文件夹 / 按功能」切换、纯路径应用与残留文件夹卡片、快捷添加目录及侧栏文件夹定位 | 已完成 2 个小步并合入 `step/9`，`check:arch`、`typecheck`、Vitest 4/4 与双宿构建（单文件 738 KB）全绿 | ✅ 收官 |
| 9.4 | [9.4-Tauri质感、右键菜单、微动效升级与双宿终验](9.4-Tauri质感、右键菜单、微动效升级与双宿终验/README.md) | 按 `/tauri` 落地浅白主题与六级克制表面防漂白、全局自定义右键菜单、全链路双态微动效与架构守卫升级，完成 Vitest、内置浏览器审验与 Release 真机终验 | 已完成 4 个小步并合入 `step/9`，7 项 Vitest、69 项 Rust 测试、内置浏览器三主题/右键验收、Release 双产物（单文件 741 KB）与真机 `WM_CLOSE` 全绿 | ✅ 收官 |

## 详细材料

- [施工计划：应用图标与按文件夹分类应用](施工计划：应用图标与按文件夹分类应用.md)
- [步骤 8：Tauri 双宿重构与 app-platform 原生内嵌](../8-Tauri双宿重构与app-platform原生内嵌/README.md)
