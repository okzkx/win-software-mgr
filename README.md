# WinAtlas（视界清册）— Windows 个人应用与全盘文件归属管理工具

基于 **Rust + GPUI 0.3 + Git** 构建的原生 Windows 桌面应用。采用「**自上而下软件权威锚点 + 自下而上文件 DNA 与目录边界**」双向交汇归属架构，既能按**功能领域**整理电脑上全部软件，也能逐层展开整块硬盘看清每一个文件与文件夹的归属结论和完整判定证据链，并对不属于任何应用的文件（孤立残留、安装包、源码/Git 仓库、个人文档、影音素材、临时缓存等）进行清晰、只读、可追踪的版本化管理。

## 核心能力

- **全源 Windows 软件权威锚点（自上而下）**：整合 64/32 位卸载注册表、`App Paths`、微软商店 AppX/MSIX 包与沙箱映射、Windows Installer（MSI）文件级组件、Windows 服务/计划任务/开机自启、Steam / Epic / WeGame / 米哈游启动器 / 战网多游戏平台清单、Winget / Scoop / Cargo / uv / npm 全局工具、开始菜单/桌面 `.lnk` 快捷方式以及系统文件后缀默认打开方式。
- **全盘紧凑目录树与极速通道（自下而上）**：支持勾选任意本地固定盘符（如 `C:\`、`D:\`）扫描全部文件，使用紧凑数组树承载百万级节点，自动跳过 Windows 重解析点/目录联接并对 NTFS 硬链接去重；支持本地增量索引缓存（按目录修改时间复扫）与可选 Everything/MFT 只读通道自动探测回退。
- **文件 DNA、目录边界收敛与全盘守恒**：提取可执行文件离线数字签名证书（Authenticode）与 Electron / Unity / Unreal / Git / 缓存等 8 类结构指纹，自下而上求解目录内聚度边界（避免将多应用容器目录整包吞并），并确保「已归属应用 + 非应用分类 + 无权限系统保护区 = 100% 磁盘扫描总量」严格守恒。
- **按功能分类（12 大领域）与非应用分类（11 类）**：覆盖开发编程、浏览器、办公知识、即时通讯、创作 3D、影音娱乐、游戏平台、系统效率、安全硬件、AI 自动化、运行时组件等 12 类应用域，以及孤立残留、安装包镜像、源码/Git 仓库、个人文档、影音素材、压缩包、临时缓存等 11 类非应用资产；个人创作文档与软件本体严格分离。
- **全盘归属目录树与百万级单文件反查**：类似 TreeSize 风格的虚拟化全盘目录树，支持逐层展开、归属染色徽章、父级相对占比微柱条、应用与目录树双向定位跳转、树内一键改归属与标为「多应用容器目录」并零读盘即时重算；支持跨卷输入单个文件名/后缀（如 `.pak`、`.blend`）瞬间反查完整归属证据链。
- **Git 资产清册与快照深度对比**：内置独立本地 Git 仓库持久化 `config.toml`、`rules.toml` 与 `snapshot.json`，一键提交中文快照并追踪两次扫描之间的应用增减、功能重分类、新增大体积占用项与孤立残留增减（绝不自动删除用户磁盘文件，也不自动执行远端推送）。

## 视觉与交互特点

- **固定浅白淡黄色主题**：温润象牙白卡片与柔和淡黄分层背景，配高对比深炭棕文字与浅色语义徽章，长时间浏览护眼清晰。
- **顶部存储归属全景条 / 三阶段实时进度条**：空闲时按应用域、非应用保留资产与清理候选分段联动筛选；扫描期间自动切换为「1/3 权威锚点 → 2/3 全盘目录树索引 → 3/3 双向归属交汇」实时进度条。
- **原生中文 IME 与虚拟化长列表**：搜索框、快照备注框、自定义目录输入框原生支持 Windows 中文输入法；应用列表、全盘目录树与文件归属表均使用 GPUI `uniform_list` 虚拟化渲染。
- **常用快捷键**：`Ctrl+1`~`Ctrl+6` 切换六大视图（总览 / 按功能管理应用 / 非应用文件 / 全部文件归属表 / 全盘归属目录树 / Git 快照与范围），`Ctrl+R` 重新扫描，`Ctrl+S` 快速提交 Git 快照，`Ctrl+Q` 退出。

## 快速开始

```powershell
# 启动桌面界面（推荐 Release 模式，扫描与渲染均更快）
cargo run --release

# 启动并直接进入指定视图：overview | apps | non_app | files | tree | git
cargo run --release -- --view tree

# 命令行输出本机真实扫描汇总诊断
cargo run --release -- --scan-summary

# 命令行压测指定盘符的全盘紧凑目录树索引、硬链接去重与空间守恒核对
cargo run --release -- --scan-volume D:\

# 打印可直接粘贴进 Agy 等 MCP 客户端的配置 JSON 片段
cargo run --release -- --mcp-config-snippet

# 以无界面标准 stdio 模式启动 MCP 服务（一般由 AI 助手自动拉起）
cargo run --release -- --mcp
```

## MCP 模式与 AI 助手接入（Agy）

WinAtlas 内置标准本机 `stdio` MCP（Model Context Protocol）服务端，无桌面窗口、无需管理员权限即可开展常规空间分析，让 Agy（Antigravity）及其他兼容 MCP 的本地 AI 助手能够查清全盘归属、协助整理软件清册与散乱文件，并在严格护栏下通过 Windows 回收站安全清理冗余文件。

### 1. 一键生成 Agy 接入配置片段

构建 Release 版本后运行以下命令即可输出包含本机真实可执行文件路径的标准 JSON 配置片段（程序不会自动改写您的本机客户端配置文件）：

```powershell
cargo build --release
.\target\release\win-software-mgr.exe --mcp-config-snippet
```

将输出的 `mcpServers.winatlas` 片段粘贴进您的 Agy / MCP 客户端配置即可使用。

### 2. 工具与资源能力清单（共 22 个工具 + 2 项资源 + 3 套工作流提示词）

| 能力分组 | MCP 工具 / 入口 | 核心用途 |
|---|---|---|
| **只读空间分析（11 个，零写入）** | `winatlas_get_drives_and_status`、`winatlas_scan`、`winatlas_space_overview`、`winatlas_list_apps`、`winatlas_get_app_detail`、`winatlas_find_cleanup_candidates`、`winatlas_find_dev_and_duplicate_bloat`、`winatlas_browse_disk_tree`、`winatlas_search_files`、`winatlas_explain_path`、`winatlas_git_history_and_diff` | 查本机盘符容量与极速通道、带 MCP 进度心跳复用缓存扫全盘、看对齐全盘 100% 字节的 12 大功能域/11 类非应用/独立回收站总览、查应用明细与只读卸载/跨盘搬家建议、一键侦察开发构建缓存（Unity `Library`/Rust `target`/`node_modules`/崩溃转储）/跨盘重复大文件/已解压压缩包、先过滤后截断搜索与无关键词 Top 大文件排行、查应用级与非应用去重清理候选、对比 Git 快照增量 |
| **清册软整理（5 个，仅写独立清册）** | `winatlas_set_app_category`、`winatlas_set_path_rule`、`winatlas_update_scan_scope`、`winatlas_commit_snapshot`、`winatlas_export_report` | 修改应用功能分类与备注、手动归属路径/后缀或标记「多应用容器目录」（零读盘原地重算归属图）、调整扫描盘符与排除路径、提交中文 Git 快照与导出 Markdown 盘点清单（绝不自动 `git push`） |
| **受保护归档整理（3 个，两阶段可撤销）** | `winatlas_plan_organize` → `winatlas_execute_organize`、`winatlas_undo_organize` | 先预览校验禁区与同名冲突并签发一次性计划编号与摘要指纹，经用户明确同意后再移动（绝不覆盖同名文件、跨卷先复制到临时位置校验再落位），并支持按 `batch_id` 逆序一键原样搬回 |
| **回收站安全清理与审计（3 个，两阶段护栏）** | `winatlas_plan_cleanup` → `winatlas_execute_cleanup`、`winatlas_cleanup_audit_log` | 四级风险分级预览、凭一次性 `plan_id` + 摘要 `digest` + 显式 `user_confirmed=true` + 确认说明执行，仅调用 Windows `IFileOperation` 移入系统回收站，并按批次写入 `operations.jsonl` 与本地 Git 审计日志 |
| **内置资源与引导提示词** | Resources: `winatlas://guide/safety-policy`、`winatlas://status/summary`<br>Prompts: `disk_space_audit`、`smart_organize_folder`、`safe_cleanup_residues` | 在协议层内置安全行为红线与三大标准场景工作流，引导 AI 始终遵循「先只读分析 → 预览汇报 → 等用户拍板 → 确认执行 → 快照复盘」 |

### 3. 安全红线与误操作恢复

- **两阶段强确认与防篡改**：任何磁盘移动或清理都必须先走预览工具拿到带过期时间的一次性 `plan_id` 与摘要指纹 `digest`，执行时若未确认、计划过期或摘要不匹配一律拒绝；执行完成后计划立即失效防重放。
- **硬拦截禁区（不可绕过）**：Windows 系统目录（`Windows`、`Program Files`、`ProgramData`、`$Recycle.Bin` 等）、盘符根目录、用户主目录及桌面/下载/AppData 顶层本体、WinAtlas 自身数据目录、已识别的**应用主程序安装目录**及其父容器、以及 Windows 重解析点/目录联接/符号链接全部硬拦截。
- **高风险资产默认保护**：包含 `.git` 的源码工程、虚拟磁盘镜像（`.vhd`/`.vhdx`/`.vmdk`/`.qcow2`/`.vdi`）、多应用厂商共享容器、个人文档、影音素材、游戏存档及应用用户数据默认拦截保护。
- **绝不静默永久删除**：清理全程只移入 **Windows 回收站**，不提供永久删除、清空回收站或定时自动清理；遇到文件过大或磁盘关闭回收站导致无法进回收站时直接报错中止。
- **双通道轻松恢复**：
  - 归档移动的文件：直接让 AI 调用 `winatlas_undo_organize(batch_id="...")` 原样逆序搬回（若原位置已有新文件则拒绝覆盖并提示）。
  - 清理掉的文件：打开 Windows 桌面「回收站」右键选择「还原」，也可随时调用 `winatlas_cleanup_audit_log` 核查每条记录的原路径、原归属分类与批次时间。

## 验证与测试

```powershell
cargo clippy --all-targets -- -D warnings
cargo test
```
