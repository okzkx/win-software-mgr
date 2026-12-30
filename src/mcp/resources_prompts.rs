//! MCP 内置安全准则 Resources 与场景化工作流 Prompts（6.4.1）。

use serde_json::{Value, json};

use crate::format::format_bytes;
use crate::fs_tree::list_local_fixed_drives;
use crate::mcp::protocol::{
    APP_RESOURCE_MIME, APP_RESOURCE_URI, McpAppRuntimeConfig, resolve_and_read_app_html,
};
use crate::mcp::session::McpSession;

pub const URI_SAFETY_POLICY: &str = "winatlas://guide/safety-policy";
pub const URI_STATUS_SUMMARY: &str = "winatlas://status/summary";

/// 返回全部只读资源元数据（`resources/list`，首位暴露 SEP-1865 `ui://winatlas/app.html` 供 app-platform / AGY 宿主自动发现）
pub fn list_resources() -> Value {
    json!({
        "resources": [
            {
                "uri": APP_RESOURCE_URI,
                "name": "电脑应用管理（WinAtlas）工作台 UI",
                "description": "Self-contained interactive Windows software & full-disk file attribution workbench for app-platform and Antigravity MCP Apps.",
                "mimeType": APP_RESOURCE_MIME,
                "_meta": {
                    "ui": { "prefersBorder": false }
                }
            },
            {
                "uri": URI_SAFETY_POLICY,
                "name": "WinAtlas 安全治理红线与两阶段确认政策",
                "description": "面向 AI 助手的磁盘分析、整理与回收站安全清理行为红线、禁区清单与标准协作流程。",
                "mimeType": "text/markdown"
            },
            {
                "uri": URI_STATUS_SUMMARY,
                "name": "WinAtlas 当前磁盘与清册状态摘要",
                "description": "实时汇总本机固定盘符空间、已勾选扫描配置、当前会话扫描状态与近期操作审计记录计数。",
                "mimeType": "application/json"
            }
        ]
    })
}

/// 读取指定 URI 资源内容（兼容既有调用）
pub fn read_resource(session: &McpSession, uri: &str) -> Result<Value, String> {
    read_resource_with_config(session, &McpAppRuntimeConfig::default(), uri)
}

/// 读取指定 URI 资源内容（支持 SEP-1865 `ui://winatlas/app.html` 与既有治理资源）
pub fn read_resource_with_config(
    session: &McpSession,
    cfg: &McpAppRuntimeConfig,
    uri: &str,
) -> Result<Value, String> {
    match uri {
        APP_RESOURCE_URI => {
            let html = resolve_and_read_app_html(cfg).map_err(|e| e.to_string())?;
            Ok(json!({
                "contents": [
                    {
                        "uri": APP_RESOURCE_URI,
                        "mimeType": APP_RESOURCE_MIME,
                        "text": html,
                        "_meta": {
                            "ui": { "prefersBorder": false }
                        }
                    }
                ]
            }))
        }
        URI_SAFETY_POLICY => Ok(json!({
            "contents": [
                {
                    "uri": URI_SAFETY_POLICY,
                    "mimeType": "text/markdown",
                    "text": SAFETY_POLICY_MARKDOWN
                }
            ]
        })),
        URI_STATUS_SUMMARY => {
            let drives = list_local_fixed_drives();
            let audit_count = session.audit_log_store().read_all().len();
            let scan_summary = session.report().map(|r| {
                json!({
                    "has_report": true,
                    "scanned_at": r.scanned_at,
                    "app_count": r.apps.len(),
                    "total_attributed_human": format_bytes(r.total_attributed_bytes),
                    "total_non_app_human": format_bytes(r.total_non_app_bytes),
                    "cleanup_candidates_human": format_bytes(r.total_cleanup_candidate_bytes),
                    "indexed_volumes": r.volume_graphs.iter().map(|g| g.tree.root_path.clone()).collect::<Vec<_>>()
                })
            }).unwrap_or_else(|| json!({ "has_report": false }));

            let payload = json!({
                "catalog_dir": session.catalog_dir().to_string_lossy(),
                "drives": drives.iter().map(|d| json!({
                    "root_path": d.root_path,
                    "used_human": format_bytes(d.used_bytes),
                    "free_human": format_bytes(d.free_bytes),
                    "total_human": format_bytes(d.total_bytes)
                })).collect::<Vec<_>>(),
                "configured_full_scan_drives": session.config().full_scan_drives,
                "session_scan": scan_summary,
                "audit_record_count": audit_count
            });
            let pretty = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".into());
            Ok(json!({
                "contents": [
                    {
                        "uri": URI_STATUS_SUMMARY,
                        "mimeType": "application/json",
                        "text": pretty
                    }
                ]
            }))
        }
        _ => Err(format!("未知资源 URI：{uri}")),
    }
}

/// 返回内置场景化工作流提示词列表（`prompts/list`）
pub fn list_prompts() -> Value {
    json!({
        "prompts": [
            {
                "name": "disk_space_audit",
                "title": "全盘空间瘦身诊断",
                "description": "只读盘点本机各盘符空间占用、功能领域排行、占用最高的目录与可核对清理候选，输出清晰中文诊断报告（绝不修改磁盘文件）。",
                "arguments": [
                    {
                        "name": "drive",
                        "description": "可选：重点诊断的盘符（如 D:\\），留空则先检查全部本机盘符。",
                        "required": false
                    }
                ]
            },
            {
                "name": "smart_organize_folder",
                "title": "杂乱目录分类归档整理",
                "description": "按「只读探测归属 → 给出归档分类建议 → 生成预览计划 → 等用户明确同意后执行 → 告知一键撤销批次号」标准闭环整理下载或桌面等杂乱目录。",
                "arguments": [
                    {
                        "name": "target_folder",
                        "description": "待整理的文件夹绝对路径（例如 C:\\Users\\<你>\\Downloads）。",
                        "required": true
                    }
                ]
            },
            {
                "name": "safe_cleanup_residues",
                "title": "孤立软件残留与缓存安全清理",
                "description": "严格遵守两阶段确认与 Windows 回收站护栏，筛查孤立软件残留、旧安装包与再生缓存，向用户展示风险与归属证据并获明确批准后移入回收站。",
                "arguments": [
                    {
                        "name": "min_size_mb",
                        "description": "可选：最小体积阈值（MB），默认 50。",
                        "required": false
                    }
                ]
            }
        ]
    })
}

/// 获取指定内置工作流提示词详情（`prompts/get`）
pub fn get_prompt(name: &str, args: Option<&Value>) -> Result<Value, String> {
    let arg_str = |key: &str| -> Option<String> {
        args.and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    };

    match name {
        "disk_space_audit" => {
            let drive_hint = arg_str("drive")
                .map(|d| format!("本次请重点关注盘符 `{d}`，若尚未全盘索引则先调用 `winatlas_scan(drives: [\"{d}\"])`。"))
                .unwrap_or_else(|| "请先调用 `winatlas_get_drives_and_status` 查看全部本机盘符剩余空间，再决定需要扫描的盘符。".to_string());
            let prompt_text = format!(
                "请使用 WinAtlas MCP 只读分析工具帮我完成一次深度全盘空间瘦身诊断：\n\
                 1. {drive_hint}\n\
                 2. 调用 `winatlas_space_overview` 查看对齐全盘 100% 字节守恒的 12 大功能领域、11 类非应用分类、系统回收站与系统保留文件占比。\n\
                 3. 调用 `winatlas_find_dev_and_duplicate_bloat` 一键排查可重建的开发构建缓存（Unity Library、Rust target、node_modules、崩溃转储）、跨盘重复大文件、已解压待核对压缩包、各盘回收站明细及浏览器/聊天软件健康提示。\n\
                 4. 调用 `winatlas_find_cleanup_candidates`（支持按 `drive` 与 `risk_level` 筛选）列出已过安全守卫、含应用级缓存（如 NVIDIA DXCache、Unity cache）且无父子双计的候选清单；需要直出某盘最大单文件时可不填 `query` 调用 `winatlas_search_files(drive: ..., only_files: true)`。\n\
                 5. 对占用较大的陈旧软件，调用 `winatlas_get_app_detail` 获取只读的卸载命令指引、应用内清理步骤与跨盘搬家建议（如 C 盘紧张时迁往 D 盘）。\n\
                 6. 用普通人一眼能看懂的中文总结：空间花在哪里、哪些绝不能删（系统/软件本体/虚拟磁盘 .vhdx/源码/个人文档）、哪些最安全最肥且可下一步预览清理或软件内瘦身。\n\
                 【严格要求】本次诊断全程只读，严禁调用任何移动或清理执行工具，严禁自动卸载软件或创建目录联接。"
            );
            Ok(json!({
                "description": "全盘空间瘦身诊断标准工作流（严格只读）",
                "messages": [
                    {
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": prompt_text
                        }
                    }
                ]
            }))
        }
        "smart_organize_folder" => {
            let folder = arg_str("target_folder")
                .unwrap_or_else(|| "目标杂乱目录（请先向用户确认具体路径）".to_string());
            let prompt_text = format!(
                "请帮我安全整理目录 `{folder}`，严格遵循以下两阶段闭环：\n\
                 1. 先阅读资源 `winatlas://guide/safety-policy`，严守路径红线。\n\
                 2. 使用 `winatlas_browse_disk_tree` / `winatlas_search_files` / `winatlas_explain_path` 盘点该目录下的散乱文件及各自归属，绝不触碰已装应用安装本体或 `.git` 仓库。\n\
                 3. 提出清晰的分类归档方案后，调用 `winatlas_plan_organize` 生成一次性预览计划（`plan_id` 与 `digest`），向我逐条展示「允许移动项」与「被安全守卫拦截项」。\n\
                 4. 必须停下来等待我明确回复“同意执行”后，才能调用 `winatlas_execute_organize`。\n\
                 5. 执行完毕后回报结果，并明确告诉我可用于一键还原的 `batch_id`（`winatlas_undo_organize`）。"
            );
            Ok(json!({
                "description": "杂乱目录分类归档整理两阶段工作流",
                "messages": [
                    {
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": prompt_text
                        }
                    }
                ]
            }))
        }
        "safe_cleanup_residues" => {
            let min_mb = arg_str("min_size_mb").unwrap_or_else(|| "50".to_string());
            let prompt_text = format!(
                "请使用 WinAtlas 帮我排查并安全清理冗余文件（体积阈值 >= {min_mb} MB），必须严守回收站与两阶段确认红线：\n\
                 1. 先读取资源 `winatlas://guide/safety-policy`。\n\
                 2. 调用 `winatlas_find_cleanup_candidates(min_size_mb: {min_mb})` 筛出孤立软件残留、过期安装包与临时缓存；对拿不准的目录调用 `winatlas_explain_path` 核验完整归属证据链。\n\
                 3. 调用 `winatlas_plan_cleanup` 生成清理预览计划，向我清晰列出每条路径的四级风险等级、原归属分类、大小与预计释放总量。\n\
                 4. 严禁未经我明确拍板就调用 `winatlas_execute_cleanup`；获我批准后传入 `plan_id`、`digest`、`user_confirmed: true` 和准确的 `confirmation_note`，仅移入 Windows 回收站。\n\
                 5. 清理完成后提示我可在 Windows 回收站随时还原，并询问是否需要调用 `winatlas_commit_snapshot` 记录清理后的空间快照。"
            );
            Ok(json!({
                "description": "孤立软件残留与缓存安全清理两阶段工作流",
                "messages": [
                    {
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": prompt_text
                        }
                    }
                ]
            }))
        }
        _ => Err(format!("未知内置工作流提示词：{name}")),
    }
}

const SAFETY_POLICY_MARKDOWN: &str = r#"# 电脑应用管理（WinAtlas）AI 助手磁盘治理安全红线

本 MCP 服务仅运行在本机标准输入输出（`stdio`）通道，旨在协助用户**看清硬盘归属、有序归档杂乱文件、在安全护栏下清理冗余垃圾**。所有接入的 AI 助手必须无条件遵守以下红线：

## 1. 先分析、再预览、获用户拍板后执行
- **只读侦察优先**：先使用 `winatlas_get_drives_and_status`、`winatlas_scan`、`winatlas_space_overview`、`winatlas_find_dev_and_duplicate_bloat`、`winatlas_browse_disk_tree`、`winatlas_search_files`、`winatlas_explain_path` 与 `winatlas_find_cleanup_candidates` 查清真实占用与归属证据。
- **严禁绕过两阶段确认**：任何文件归档移动必须先调用 `winatlas_plan_organize`，任何清理必须先调用 `winatlas_plan_cleanup`，向用户完整汇报放行项、拦截项、体积与风险等级，**待用户明确同意后**再凭一次性 `plan_id` 与摘要 `digest` 执行。
- **卸载与跨盘搬家仅给只读建议**：`winatlas_get_app_detail` 提供的卸载命令、应用内清理与跨盘搬家步骤仅供参考，绝不自动调用第三方卸载器或创建 NTFS 目录联接。

## 2. 严禁静默永久删除与清空回收站
- 所有清理操作一律走 Windows Shell `IFileOperation` 移入 **Windows 回收站**，本服务不提供永久删除、不提供清空回收站、也不提供后台自动定时清理。
- 若因单文件过大或磁盘关闭回收站而无法进入回收站，工具将中止并报错，绝不会静默降级为永久删除。

## 3. 不可逾越的硬拦截禁区（`Forbidden`）
以下路径在动作层被硬编码拦截，任何参数均不可绕过：
- Windows 系统目录（`Windows`、`Program Files`、`Program Files (x86)`、`ProgramData`、`$Recycle.Bin`、`System Volume Information` 等）；
- 任意盘符根目录（如 `C:\`、`D:\`）与用户主目录/桌面/下载/AppData 顶层目录本体；
- WinAtlas 自身的清册与缓存目录（`%LOCALAPPDATA%\WinAtlas`）；
- 当前扫描中已识别的**已安装应用主程序目录**及其父容器目录；
- Windows 重解析点、目录联接（Junction）与符号链接（严禁穿透搬动或删除指向目标）。

## 4. 高风险个人资产默认保护（`HighProtected`）
- 包含 `.git` 的源码工程、虚拟磁盘镜像（`.vhd`/`.vhdx`/`.vmdk`/`.qcow2`/`.vdi`，严防误删 WSL2/Docker/虚拟机数据）、多应用厂商共享容器目录（如 `AppData\Local\Microsoft`）、个人文档、影音素材、游戏存档及应用用户数据/配置目录默认拦截，不进入可执行清理清单；仅在用户明确指定并给出理由时才允许在预览中豁免，且同样只移入回收站。

## 5. 全程留痕与可恢复保障
- 每一次磁盘归档移动、撤销与回收站清理都会逐条记入 `%LOCALAPPDATA%\WinAtlas\catalog\operations.jsonl` 并纳入本地 Git 追踪（绝不自动 `git push`）。
- 文件归档移动支持按 `batch_id` 调用 `winatlas_undo_organize` 一键原样搬回；清理到回收站的文件可随时在 Windows 回收站中还原。
"#;
