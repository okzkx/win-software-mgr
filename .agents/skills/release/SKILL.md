---
name: release
description: 按用户指定的版本号编译打包电脑应用管理（WinAtlas / win-software-mgr）的 Windows x64 简体中文双模式（支持当前用户与所有用户系统安装）NSIS 安装包、便携版与无头 CLI/MCP，自动生成 latest.json/beta.json 与 SHA256SUMS.txt，并使用项目级 GitHub 令牌发布到 okzkx/win-software-mgr 的 GitHub Release。仅在用户显式调用 /release 或要求按指定版本号打包并发布 WinAtlas Release 时使用。
---

# WinAtlas（win-software-mgr）项目发版工作流

按用户指定的 SemVer 版本号完成本仓库的版本号同步、质量门禁、x64 简体中文双模式 NSIS 安装包编译打包，并通过项目级 GitHub 令牌（或推送 `v*` 标签触发 GitHub Actions）将正式产物发布到 `okzkx/win-software-mgr` 的 GitHub Releases。

## 输入与默认值

- **版本号（必填）**：用户显式指定的 SemVer 版本号（例如 `0.2.0`、`v0.2.0` 或测试版 `0.3.0-beta.1`）。若用户未给版本号，先询问确认，绝不擅自猜测或自动跳号。
- **发布通道（自动推断）**：正式 SemVer（如 `0.2.0`）走稳定通道（生成 `latest.json`，标记为 GitHub Latest Release）；带预发布后缀（如 `0.3.0-beta.1` / `0.3.0-rc.1`）走测试通道（生成 `beta.json`，标记为 Prerelease）。
- **可选开关**：
  - `dry-run`：仅完成版本校验、构建、打包与发布前自检，不推送 Tag 也不创建 GitHub Release。
  - `draft`：以草稿模式创建 GitHub Release。
  - `skip-smoke`：跳过 `%TEMP%` 目录 NSIS 静默安装/卸载冒烟（默认不跳过）。

## 项目令牌配置与安全红线

`scripts/publish-release.ps1` 直接调用 GitHub Releases REST API（零外部 `gh` CLI 依赖），按以下顺序静默加载项目令牌（仅驻留进程内存，绝不打印、不落日志、不写入 Git 配置）：

1. 环境变量 `WINATLAS_RELEASE_TOKEN`
2. 仓库根目录本地文件 `.env.release`（已被 `.gitignore` 忽略，模板见 `.env.release.example`，支持 `WINATLAS_RELEASE_TOKEN=...` / `GITHUB_TOKEN=...` / `GH_TOKEN=...`）
3. 环境变量 `GITHUB_TOKEN` 或 `GH_TOKEN`
4. 本机已登录的 `gh` CLI 凭据（可选兜底）

**安全红线**：
- 严禁读取并打印 `.env.release` 内容或任何 Token 明文；
- 严禁将 `.env.release`、`target/release-dist/`、`.exe` 安装包或临时截屏提交到 Git；
- 严禁擅自修改 `okzkx/win-software-mgr` 的仓库可见性或越权操作其他仓库。

## 执行步骤

1. **校验入参与仓库现场**：
   - 规范化版本号 `<ver>`（去前导 `v`）并校验合法 SemVer。
   - 检查 `git status -sb`、当前分支（通常应为 `main`）及 `git tag -l v<ver>`；若工作区混有未确认杂物或 `v<ver>` 已指向其他提交，先停下向用户确认。
2. **同步版本号与更新日志**：
   - 运行 `node scripts/release.mjs bump <ver>`，同步更新 `package.json`、`Cargo.toml`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`、`plugin.json` 五处版本。
   - 检查 `CHANGELOG.md` 是否已包含 `## [<ver>] - YYYY-MM-DD` 中文更新日志；若尚未填写，汇总自上一标签以来的提交写成大白话中文条目补入 `CHANGELOG.md`。
   - 运行 `cargo check --workspace` 刷新 `Cargo.lock`，再执行 `node scripts/release.mjs verify v<ver>` 校验五处版本、NSIS `both` + `SimpChinese` + `displayLanguageSelector: false` 规范与更新日志齐备。
3. **运行全仓质量门禁**：
   - 依次执行并确保全部通过：
     - `npm run check:arch`
     - `npm run typecheck`
     - `npm run test`
     - `npm run build:all`
     - `cargo clippy --workspace --all-targets -- -D warnings`
     - `cargo test --workspace`
   - 任一失败立即中止发版，先修通再重试。
4. **编译打包 Windows x64 NSIS 安装包与清单**：
   - 运行：`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-installer.ps1 -Version <ver>`
   - 该脚本自动确保 x64 工具链、构建前端双产物与 Tauri NSIS 安装包、编译无头 `win-software-mgr-mcp.exe`、校验 PE `0x8664`（x64）头与生成的 `.nsi` 包含用户/系统双模式（`both`）与简体中文（`SimpChinese`），并将归档产物写入 `target/release-dist/v<ver>/`：
     - `WinAtlas_<ver>_x64-setup.exe`（NSIS 安装包）
     - `WinAtlas_<ver>_x64.exe`（绿色便携版）
     - `win-software-mgr-mcp.exe`（纯 Rust 无头 CLI & MCP 服务）
     - `latest.json`（或测试版 `beta.json`）
     - `SHA256SUMS.txt` 与 `release-notes.md`
5. **NSIS 静默安装/卸载冒烟（默认执行）**：
   - 在 `%TEMP%\wa-nsis-smoke-<ver>` 执行 `WinAtlas_<ver>_x64-setup.exe /S /CURRENTUSER /D=<temp>`，校验 `win-software-mgr.exe`（核对 `ProductVersion` 为 `<ver>`，并运行 `--state-dir <tmpState> --self-check` 验证返回 `status: ok` 且 `arch: x86_64`）与 `uninstall.exe` 及卸载注册表项就位；随后执行 `uninstall.exe /S _?=<temp>`，确认二进制与注册表均干净卸载并清理临时目录。
6. **提交版本变更并发布 GitHub Release**：
   - 若本轮修改了版本文件、`Cargo.lock` 或 `CHANGELOG.md`，按 Windows UTF-8 无 BOM 提交规范提交 `chore(release): 发布 v<ver>` 并推送当前分支。
   - 发布方式二选一：
     - **本机直发（推荐）**：运行 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/publish-release.ps1 -Version <ver>`（若带 `dry-run` / `draft` 则透传 `-DryRun` / `-Draft`），用项目令牌完成 SHA-256 复验、创建并推送附注标签 `v<ver>`，并向 `okzkx/win-software-mgr` 发布 GitHub Release 及全部资产；
     - **CI 自动发版**：创建并推送附注标签 `v<ver>` 到 `origin`，由 `.github/workflows/release.yml` 在 `windows-latest` 上自动执行门禁、打包、静默冒烟并发布到 GitHub Releases。
7. **汇报交付**：
   - 简明汇报：版本号、GitHub Release 链接、资产清单与关键 SHA-256 校验值、静默冒烟结果（严禁输出任何令牌内容）。
