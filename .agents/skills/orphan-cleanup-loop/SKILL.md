---
name: orphan-cleanup-loop
description: 在 win-software-mgr 仓库中驱动 AI 连接本地 WinAtlas CLI/MCP，循环执行「全量盘点孤立残留 → 实盘核验四分流 → 归属到现有应用或迭代 Rust 核心修复误判 → 重建复扫 → 回收站清理无风险残留」，直至无无风险孤立残留并输出高风险孤立清理建议。仅在用户显式调用 /orphan-cleanup-loop 或明确授权自动清理孤立残留循环时使用；不用于卸载软件（用 app-cleanup）或常规全盘空间分析（用 disk-cleaner）。
---

# WinAtlas 孤立残留自动清理与代码迭代闭环

连接本仓库编译的 `win-software-mgr-mcp.exe`，按「盘点 → 实盘取证 → 四分流处置（修代码 / 归现有应用 / 回收站清理无风险项 / 保留高风险项）→ 验证复扫」自动循环，直到本机不再存在可安全清理的无风险孤立残留或可消除的分类误判，并在收尾输出带证据的高风险孤立清理建议表。

## 输入与模式

- **默认自动闭环（用户显式调用本 Skill 时生效）**：自动修复已证实的系统性误判代码、把确认属于现有应用的个性路径写入 `rules.toml`、将 100% 无风险的真正残留移入 **Windows 回收站**；所有高风险/存疑/受管理员 ACL 保护项只记录建议、绝不删除。
- **`dry-run` / 仅排查模式**：只做只读扫描、实盘核验与四分流报告，不改代码、不写规则、不清理文件。
- **可选约束**：可传入 `max_rounds=<N>`（默认 `5`，防止死循环）或 `no-code-edit`（仅做归属规则与无风险清理，不改源码）。

## 不可逾越的安全红线

1. **绝不永久删除，绝不绕过权限**：清理一律移入 Windows 回收站（优先走 MCP 两阶段预览与执行，写入本地 Git 审计日志）；遇到管理员 ACL 或 WinAtlas `Forbidden` 硬拦截直接跳过并记入高风险建议，严禁提权、改 ACL 或强制删除。
2. **绝不触碰高危资产**：密钥凭证（`~/.ssh`、`~/.gnupg`、`~/.aws` 等）、跨工具配置（`~/.config`）、源码/Git 仓库、游戏/应用本地存档、近期活跃或来源不明目录、以及 WinAtlas 自身数据目录一律保护不删。
3. **只改已证实的通用误判**：修改 Rust 代码须遵守仓库 `AGENTS.md` 纯 Rust 零 GUI 耦合约束；不自动执行 `git commit` 或 `git push`，不触碰工作区中无关的前端或偏好文件改动。

## 工具发现与 Windows PowerShell 5.1 坑点

- **二进制定位**：优先使用 `<repo>\target\release\win-software-mgr-mcp.exe`；若不存在或早于源码改动，先按步骤 4 重建 Release（`app-platform` 占用旧二进制时 `scripts/build-release.ps1` 会自动同卷更名避让）。
- **无 `pwsh` 降级**：本机常见环境为 Windows PowerShell 5.1，直接运行 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-release.ps1`，不要假设 `npm run build:release` 中的 `pwsh` 可用。
- **PS 5.1 调用 MCP stdio 的 UTF-8 写法**：PowerShell 5.1 不支持 `$psi.StandardInputEncoding`，必须用 `New-Object System.IO.StreamWriter($p.StandardInput.BaseStream, (New-Object System.Text.UTF8Encoding($false)))` 写入 JSON-RPC；且 MCP 响应中机器可读字段位于 `result.structuredContent`（`result.content[0].text` 为中文摘要）。

## 核心循环步骤

每轮循环按以下 5 步推进，直到触发「停止条件」：

### 1. 全量导出当前孤立残留与已发现应用

先做只读自检与全量导出（不靠肉眼猜目录，必须看齐全部残留条目）：

```powershell
$bin = ".\target\release\win-software-mgr-mcp.exe"
& $bin --self-check --json
& $bin folders --filter residue --sort size_desc --json > "$env:TEMP\wa_residue.json"
& $bin apps --limit 500 --json > "$env:TEMP\wa_apps.json"
```

注意 `folders --json` 顶层结构为 `{ groups: [{ folderPath, residueCount, residueBytes, residueUnits: [...] }], totalResidueUnits, totalResidueBytes }`，需将全部 `groups[].residueUnits` 展平后按 `sizeBytes` 降序全量审阅。

### 2. 实盘交叉取证与四分流判定

对每项孤立残留做只读实盘核验：抽查内部文件样本、最近修改时间、是否存在 `PermissionDenied`（区分真 0 B 空目录与受权限保护目录）、对照已安装应用清单/注册表卸载项/Steam `appmanifest_*.acf`/运行中进程/`~/.local/bin`/用户工作区工程，再分流到四类：

| 分流桶 | 判定标准 | 本轮动作 |
| --- | --- | --- |
| **A. 系统性误判（改代码）** | 所有 Windows 用户都会遇到的通用规则缺口：Windows/Microsoft 子系统、权限受限目录、标准开发缓存（`.m2`/`node-gyp`/`tauri`/`ms-playwright` 等）、常见软件伴生目录、包管理器/`~/.local/bin` CLI 工具、游戏存档特征、0 B 同名壳去重缺陷等 | 进入步骤 3A 迭代 Rust 代码并补单测 |
| **B. 个性化归属（归现有应用）** | 仅属于当前机器的个性路径或自定义工程数据，但明确归属某个已发现应用或特定非应用分类（如个人文档/游戏存档/脚本配置），不适合写死进通用源码 | 进入步骤 3B 调 MCP `winatlas_set_path_rule` |
| **C. 确认无风险孤立残留** | 100% 实证：对应软件已卸载（不在注册表/商店/Steam 清单/运行进程中）、非系统组件、不含任何存档/密钥/源码/个人文档、仅剩卸载后残留缓存/日志/旧安装器/0 B 空目录 | 进入步骤 3C 安全移入 Windows 回收站 |
| **D. 高风险 / 存疑 / 权限受限** | 含游戏存档或可能存有离线数据的目录（如 Electron `Local Storage`）、近期修改但用途未明、管理员 ACL 保护的 `ProgramData`/`Program Files` 残留、需人工拍板的旧插件 | **绝不清理**，登记进最终高风险建议表 |

> **混合目录拆分原则**：若某已卸载游戏/软件目录同时包含大体积纯缓存（如 `Cache`/`GPUCache`/`GrShaderCache`/`Crashpad`/`Player*.log`）和少量存档或 `Local Storage`，仅将纯缓存子路径放入 **C 类**，主体与存档子目录保留在 **D 类**。

### 3. 按桶执行处置

#### 3A. 迭代修复 WinAtlas 核心代码（命中 A 类时）

按误判根因精准落位修改，严禁在 `src/` 引入任何 GUI/Tauri 依赖：

- **通用别名、系统目录名、密钥/配置点目录、缓存目录名**：`src/catalog/mod.rs`
- **目录遍历信号（存档特征 `is_save_*`、凭证特征 `is_credential_*`、权限拒绝 `has_access_denied`）**：`src/scanner/filesystem.rs`、`src/model.rs`
- **工具/应用发现（`~/.local/bin`、包管理器命令令牌、平台清单、套件子目录令牌）**：`src/scanner/portable_git.rs`、`src/scanner/mod.rs`
- **应用归属与反域名/厂商子目录匹配**：`src/classifier/attribution.rs`
- **非应用语义分类（临时缓存、系统/Microsoft 子系统、硬件 HAL、点目录、存档保护）**：`src/classifier/non_app.rs`
- **0 B 同名去重与归属汇总**：`src/classifier/mod.rs`
- **全盘双向交汇同步**：`src/classifier/convergence.rs`
- **路径硬保护与四级风险拦截**：`src/actions/safety.rs`、`src/actions/cleanup_risk.rs`

每次代码迭代必须补对应单元测试，并运行权威验证与 Release 重建：

```powershell
npm run check:arch
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo clippy --workspace --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo test --workspace
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

若本轮修改了代码，**先用新版二进制回到步骤 1 重扫确认误判清零**，再进入清理，避免旧版本误判污染清理批次。

#### 3B. 通过 MCP 归属到现有应用或非应用分类（命中 B 类时）

启动 `win-software-mgr-mcp.exe --mcp` stdio 会话（`initialize` → `notifications/initialized` → `winatlas_scan`），逐项调用 `winatlas_set_path_rule`：

- 归到现有应用：`{ "action": "assign_app", "path": "<绝对路径>", "app_id": "<应用ID>" }`
- 归到非应用分类：`{ "action": "assign_non_app", "path": "<绝对路径>", "non_app_category": "game_data_and_saves | scripts_and_configs | system_and_runtimes | temp_and_cache | ..." }`
- 规则写入后可调用 `winatlas_commit_snapshot` 留存本地 Git 资产快照（仅本地清册，绝不推送）。

#### 3C. 两阶段移入 Windows 回收站（命中 C 类时）

在同一 MCP 会话中严格走两阶段流程：

1. 调用 `winatlas_plan_cleanup` 传入 `paths`（仅放 C 类路径，**绝不传 `allow_high_risk_paths` 绕过高风险保护**），读取 `result.structuredContent` 中的 `plan_id`、`digest`、`allowed_count`、`blocked_count`；若出现意外 `blocked` 项，立即复核其拦截原因，确认属于高风险则移入 D 类。
2. 当 `allowed_count > 0` 时，调用 `winatlas_execute_cleanup`，传入 `plan_id`、`digest`、`user_confirmed: true` 与简明中文 `confirmation_note`，核对 `succeeded_count`、`failed_count` 与 `audit_commit`。
3. 对于位于 `ProgramData`、确凿属于已卸载第三方软件且受 MCP 系统区守卫拦截的 C 类项，仅在当前普通用户权限下用 `Microsoft.VisualBasic.FileIO.FileSystem` 的 `SendToRecycleBin` 尝试移入回收站；凡报权限/不支持错误的立即跳过并转入 D 类（绝不提权）。

### 4. 复扫与循环停止条件

每次执行 3A / 3B / 3C 后，用最新 `win-software-mgr-mcp.exe folders --filter residue --sort size_desc --json` 复扫：

- 若仍发现新的 **A 类误判**、**B 类可归属项** 或 **C 类无风险孤立残留**，且当前轮次 `< max_rounds`，继续下一轮循环。
- 当复扫确认 **A = 0、B = 0、C = 0**（仅剩 D 类项）或达到 `max_rounds` 时结束循环，并实盘校验关键保留路径（`.ssh`、`.config` 与本轮明确保留的存档/数据目录）全部完好存在。

### 5. 输出交付与高风险孤立清理建议

收尾汇报必须包含四块清晰内容：

1. **收敛统计**：逐轮孤立残留数量与体积变化（初始 → 代码修复后 → 清理复扫终态）。
2. **代码迭代与归属规则变更**：修改的 Rust 文件与根因摘要、通过 `winatlas_set_path_rule` 归属到现有应用的路径表、以及验证命令通过情况（若修改了代码且前端未动，补齐 `npm run typecheck` 与 `npm run test` 回归）。
3. **本轮安全清理明细**：MCP 清理批次号、Git 审计提交 SHA、成功/失败数、释放体积与回收站还原提示，以及关键保留存档的实测存在性结果。
4. **高风险孤立清理建议表（必出）**：逐项列出全部剩余 D 类项，包含「路径、体积、最后修改时间、归类/高风险原因（存档 / 管理员 ACL / 近期活跃 / 疑似离线数据）、建议操作（保留 / 手动确认云存档后删 / 管理员终端核对后删）」。

## 失败与降级处理

- **MCP 进程或 Release 构建失败**：停止清理动作，先完整输出编译/测试报错并定位修复，不带病执行清理。
- **单次清理存在 `failed_count > 0`（文件占用或权限拒绝）**：不重试强删，将其原样转入高风险建议表并注明失败原因。
- **达到 `max_rounds` 仍有未收敛项**：立即停止循环，如实报告剩余项与阻塞点，不强行收尾。
