# 电脑应用管理

> **WinAtlas（win-software-mgr）** · 基于 **纯 Rust 核心 + Tauri v2 + React/TypeScript + Git** 的 Windows 个人应用与全盘文件归属管理工作台。

`WinAtlas` 是双宿同源的 Windows 桌面工作台：既可作为**暖纸浮卡无边框桌面应用**独立运行，也可通过根目录标准 `mcp_config.json` 与 **SEP-1865 MCP App** 协议直接放进 **`app-platform`** 或 **Antigravity** 右侧原生零损直显、自动同步暖纸 / 羊皮纸 / 深色三套主题，同时继续向本地 AI 助手提供全部 **22 项磁盘治理 MCP 工具**。

## 核心能力

- **全源 Windows 软件权威锚点（自上而下）**：整合 64/32 位卸载注册表、`App Paths`、微软商店 AppX/MSIX 包与沙箱映射、Windows Installer（MSI）文件级组件、Windows 服务/计划任务/开机自启、Steam / Epic / WeGame / 米哈游启动器 / 战网多游戏平台清单、Winget / Scoop / Cargo / uv / npm 全局工具、开始菜单/桌面 `.lnk` 快捷方式以及系统文件后缀默认打开方式。
- **全盘紧凑目录树与极速通道（自下而上）**：支持勾选任意本地固定盘符（如 `C:\`、`D:\`）扫描全部文件，使用紧凑数组树承载百万级节点，自动跳过 Windows 重解析点/目录联接并对 NTFS 硬链接去重；支持本地增量索引缓存与可选 Everything/MFT 只读通道自动回退。
- **文件 DNA、目录边界收敛与全盘 0 B 守恒**：提取可执行文件离线数字签名证书（Authenticode）与 8 类结构指纹，自下而上求解目录内聚度边界，确保「已归属应用 + 非应用分类 + 系统回收站 + 无权限保护区 = 100% 扫描总量」严格守恒。
- **专项空间体检与只读瘦身建议**：一键识别 Unity `Library/`、Rust `target/`、`node_modules/` 等可重建开发构建缓存（含沉睡判定）、跨盘重复大文件、已解压待核对压缩包与独立回收站账本，并在应用检视器给出只读卸载命令、Winget 参考、应用内清理与跨盘搬家建议。
- **暖纸浮卡双宿 UI 与精简无边框体验**：
  - 默认低反光暖纸浮卡浅色主题（`#f8f4d8` 画布 + `#fcfcf3` 浮卡 + `#1b568e` 深墨蓝主色），支持羊皮纸与深色主题切换；离线打包 `Inter Variable` + `JetBrains Mono Variable` 拉丁子集（仅 ~89 KB）。
  - 无边框一体化顶栏（空白区拖拽、双击最大化、右侧贴边 `— □/❐ ×` 细线按钮；内嵌模式自动隐藏）+ 独立双栏「设置中心」（`Ctrl+,` 收口主题色卡、桌面端 `80%–150%` 原生 WebView 缩放、布局偏好、扫描加速与 MCP 集成片段）。
  - 标志性交互式归属全景条 / 三阶段实时进度条、六大主视图、三态右侧检视器（应用/文件单元/目录树节点）、`Ctrl+K` 全局命令面板与两阶段回收站安全清理确认弹窗。
- **本地 Git 资产清册与快照对比**：内置独立本地 Git 仓库持久化 `config.toml`、`rules.toml`、`snapshot.json` 与 `operations.jsonl` 审计日志（绝不自动 `git push`）。

## 架构分层

```text
           同一套 React/TS 暖纸工作台 (ui/) + 双轨三主题 (.wa-root)
                                 │
              传输与宿主抽象层：ui/src/transport/ + ui/src/host/
                   ┌─────────────┴─────────────┐
                   ▼                           ▼
         TauriTransport + Bridge     McpAppTransport + McpHostBridge
       (invoke + wa://scan-progress) (SEP-1865 postMessage + 宿主主题同步)
                   │                           │
                   ▼                           ▼
       win-software-mgr.exe          win-software-mgr-mcp.exe
        (src-tauri/ 薄壳)           (纯 Rust 无头 stdio + dist/agy-app.html)
                   └─────────────┬─────────────┘
                                 ▼
              同一套纯 Rust 核心库与 WinAtlasService 门面 (src/)
         scanner / fs_tree / classifier / catalog / actions / prefs / mcp
```

## 下载与安装（Windows x64）

前往 [GitHub Releases](https://github.com/okzkx/win-software-mgr/releases/latest) 下载最新版本（Windows 10 / 11 x64，内置 WebView2 Runtime）：

- **NSIS 安装包（推荐）**：`WinAtlas_<ver>_x64-setup.exe` —— 默认简体中文向导，安装时可自由选择「仅当前用户」或「所有用户（系统目录）」（`installMode: "both"`）。
- **绿色便携版**：`WinAtlas_<ver>_x64.exe` —— 免安装单文件，双击即可运行（支持 `--state-dir <目录>` 隔离配置与 `--self-check` 自检）。
- **纯 Rust 无头 CLI & MCP 服务**：`win-software-mgr-mcp.exe` —— 零窗口依赖，提供 `--self-check`、`scan`、`apps`、`folders` 命令行诊断与 22 项 AI 磁盘治理 MCP 工具。
- **完整性校验**：随版附带 `SHA256SUMS.txt` 与 `latest.json`（测试版为 `beta.json`），可用 `Get-FileHash <文件名> -Algorithm SHA256` 核对。

更新记录见 [CHANGELOG.md](CHANGELOG.md)。

## 快速开始与常用命令

### 1. 安装依赖与开发运行

```powershell
# 安装前端依赖
npm install

# 启动 Tauri 桌面开发模式（Vite 127.0.0.1:1428 + 无边框桌面窗口）
npm run tauri:dev

# 增量构建全部 Release 双宿产物（dist/ + dist/agy-app.html + win-software-mgr-mcp.exe + win-software-mgr.exe）
npm run build:release
```

### 2. 打包 Windows x64 NSIS 安装包与发布 GitHub Release

```powershell
# 1. 一键同步版本号（五处同步：package.json / Cargo.toml / src-tauri/Cargo.toml / src-tauri/tauri.conf.json / plugin.json）
npm run release:bump -- 0.2.0
npm run release:verify -- v0.2.0

# 2. 构建 Windows x64 简体中文双模式 NSIS 安装包 + 便携版 + 无头 CLI/MCP + latest.json + SHA256SUMS.txt
#    产物归档至 target/release-dist/v<ver>/
npm run build:installer

# 3. 方式 A：使用项目级令牌本机发布到 GitHub Releases（令牌放未入库的 .env.release，模板见 .env.release.example）
npm run release:publish -- -Version 0.2.0

# 4. 方式 B：直接推送 v<ver> 标签，由 .github/workflows/release.yml 在 windows-latest 自动构建、冒烟并发布
git tag -a v0.2.0 -m "Release v0.2.0"
git push origin v0.2.0
```

- **项目级发版 Skill**：日常发版可直接在本仓库对话中调用 `/release <版本号>`（定义见 [.agents/skills/release/SKILL.md](.agents/skills/release/SKILL.md)），自动串行完成版本同步、全仓门禁、NSIS 打包、静默安装冒烟与 GitHub Release 发布。

### 3. 直接放进 `app-platform` 右侧原生直显

1. 执行 `npm run build:release` 生成 `dist/agy-app.html`、`target/release/win-software-mgr-mcp.exe` 与 `target/release/win-software-mgr.exe`。
2. 在 `app-platform` 中添加本仓库目录（或点击指挥卡「重新探测」）。
3. `app-platform` 探测到根目录 `app-platform.toml`、`mcp_config.json` 与 `plugin.json` 后会自动识别为 **「Tauri / MCP 右侧直显」**：点击左侧卡片即可在右侧零损铺开完整工作台、实时同步暖纸 / 深色 / 浅白三套主题，并支持右上角「另开原生独立窗」直接启动 `win-software-mgr.exe`。

### 4. CLI 诊断与 AI 助手 MCP 接入（22 项治理工具 + SEP-1865 面板）

```powershell
# 输出可直接粘贴进 Antigravity / MCP 客户端的配置 JSON 片段
.\target\release\win-software-mgr-mcp.exe --mcp-config-snippet

# 命令行输出本机真实扫描汇总诊断
.\target\release\win-software-mgr-mcp.exe --scan-summary

# 命令行压测指定盘符的全盘紧凑目录树索引与 0 B 守恒核对
.\target\release\win-software-mgr-mcp.exe --scan-volume D:\

# 以无界面标准 stdio 模式运行统一 MCP 服务（22 项 AI 磁盘治理工具 + ui://winatlas/app.html）
.\target\release\win-software-mgr-mcp.exe --mcp
```

## 安全红线与恢复保障

- **两阶段强确认与硬拦截禁区**：任何归档或清理均须先生成带过期时间与摘要指纹的预览计划并经用户显式勾选确认；系统目录、盘符根、用户顶层目录、已装应用本体及重解析点/目录联接全部硬拦截。
- **绝不静默永久删除**：所有清理一律经 Windows Shell `IFileOperation` 移入 **Windows 回收站**，并逐条记入 `%LOCALAPPDATA%\WinAtlas\catalog\operations.jsonl`；归档支持 `winatlas_undo_organize` 一键原样还原。

## 验证与测试

```powershell
npm run check:arch
npm run typecheck
npm run test
npm run build:all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
