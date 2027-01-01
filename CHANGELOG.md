# 更新日志

本文件记录 **电脑应用管理（WinAtlas / `win-software-mgr`）** 每个正式版本与测试版本的面向用户更新内容；发版脚本会自动抽取对应版本段落写入 GitHub Release 说明与 `latest.json` / `beta.json` 清单。

## [0.2.0] - 2027-01-01

### 新增功能
- **Windows x64 简体中文双模式 NSIS 安装包与 GitHub Releases 交付体系**：
  - 按 `/tauri` 规范提供标准 Windows x64 NSIS 安装向导（默认简体中文、支持安装时自由选择「仅当前用户」或「所有用户（系统目录）」），同时随版提供免安装绿色便携版 `WinAtlas_<ver>_x64.exe`、纯 Rust 无头 CLI & MCP 服务 `win-software-mgr-mcp.exe`、`latest.json` / `beta.json` 清单与 `SHA256SUMS.txt` 校验和；
  - 新增 `scripts/release.mjs`、`scripts/build-installer.ps1`、`scripts/publish-release.ps1`、`.github/workflows/release.yml` 与项目级 `/release` 发版 Skill，支持本地一键构建发布与推送 `v*` 标签由 GitHub Actions 自动产出下载包。
- **Tauri v2 + 纯 Rust 双宿工作台与 `app-platform` 原生直显**：
  - 彻底解耦纯 Rust 业务核心与 Tauri v2 无边框桌面薄壳，提供暖纸浅色（默认）/ 深色 / 浅白三套六级表面层次主题、离线拉丁可变字体、桌面端 `80%–150%` 原生 WebView 缩放、独立双栏「设置中心」（`Ctrl+,`）、全局暖纸自定义右键菜单与全链路丝滑微动效；
  - 根目录标配 `app-platform.toml`、`mcp_config.json` 与 `plugin.json`，支持通过 SEP-1865 MCP App 协议在 `app-platform` / Antigravity 右侧零损直显并自动同步宿主主题，同时保留全部 22 项 AI 磁盘治理 MCP 工具与无头 CLI 子命令（`--self-check`、`scan`、`apps`、`folders`、`--json`）。
- **应用真实图标提取与按文件夹路径分类视图**：
  - 纯 Rust Win32 实时提取已识别应用真实图标并批量缓存；
  - 在「应用」页新增「按文件夹 / 按功能」双视图切换，按真实磁盘文件夹路径客观汇总应用与孤立软件残留，支持快捷添加自定义软件目录。

### 优化与修复
- 强化归属引擎对 EDR 反勒索诱饵目录、外置 Git、Scoop、npm、游戏存档与系统权限目录的安全保护，消除常见孤立残留误判。
- 优化按文件夹应用视图长列表渲染与折叠容器性能，并加固右键菜单未缩放宽高边界钳位。

## [0.1.0] - 2026-12-28

### 核心基线
- 完成全源 Windows 软件权威锚点扫描（卸载注册表、AppX/MSIX、MSI 组件、系统服务与自启、Steam/Epic/WeGame/米哈游/战网、Winget/Scoop/Cargo/uv/npm 与文件后缀默认打开方式）。
- 落地百万级全盘紧凑目录树、硬链接去重、文件 DNA 数字签名与双向交汇归属引擎（全盘 0 B 字节守恒）。
- 提供开发构建缓存/重复大文件/压缩包/回收站专项空间体检、本地 Git 资产清册快照对比，以及两阶段预览确认与 Windows 回收站安全清理护栏。
