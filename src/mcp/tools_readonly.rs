//! MCP 只读空间分析工具集（6.1.2 & 6.1.3）。
//!
//! 严格遵守零写入原则：本模块内任何工具均不修改 `config.toml`、`rules.toml`、
//! Git 仓库或用户磁盘上的任何文件。

use std::collections::HashMap;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use chrono::Utc;
use serde_json::{Value, json};

use crate::actions::cleanup_risk::{CleanupRiskLevel, assess_cleanup_risk};
use crate::actions::safety::{PathSafetyGuard, is_descendant_of};
use crate::classifier::bloat::{
    BloatDiagnosticOptions, build_app_optimization_advice, run_bloat_diagnostics,
    scan_recycle_system_and_health_tips,
};
use crate::classifier::boundary::DirectoryBoundaryKind;
use crate::classifier::convergence::{
    AttributionDecision, VolumeAttributionGraph, VolumeSearchOptions, search_all_volumes_filtered,
};
use crate::format::{format_bytes, format_signed_bytes, format_timestamp, normalize_path_key};
use crate::fs_tree::{
    ScanProgressSnapshot, ScanProgressTracker, ScanStage, cache_path_for_root,
    list_local_fixed_drives, probe_fast_channels,
};
use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::mcp::session::McpSession;
use crate::model::{
    AppRecord, AttributionRole, FileOwnership, FileUnit, FunctionCategory, InstallSource,
    NonAppCategory, ScanReport,
};
use crate::scanner::{run_full_scan, run_full_scan_with_progress};

const DEFAULT_PAGE_LIMIT: usize = 20;
const MAX_PAGE_LIMIT: usize = 100;

/// 返回全部已注册的只读分析工具定义
pub fn readonly_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "winatlas_get_drives_and_status".to_string(),
            description: "查询本机全部固定盘符容量（总计/已用/可用）、当前配置勾选的全盘盘符、本地增量缓存与极速只读通道状态，以及当前 MCP 会话是否已有扫描结果。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
        ToolDefinition {
            name: "winatlas_scan".to_string(),
            description: "触发一次本机扫描并将结果缓存在当前 MCP 会话内存中供后续查询复用。可临时指定本次要全盘索引的盘符（不会改写落盘配置），返回应用总数、空间总览与各卷字节守恒结果。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "drives": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "可选：临时覆盖本次全盘索引的盘符列表（如 [\"D:\\\\\"]）；传空数组则仅扫描常规目录。"
                    },
                    "custom_directories": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "可选：本次额外纳入扫描的自定义目录路径列表。"
                    },
                    "use_cache": {
                        "type": "boolean",
                        "description": "可选：是否启用本地增量索引缓存（默认遵循当前配置）。"
                    },
                    "prefer_fast_channel": {
                        "type": "boolean",
                        "description": "可选：是否优先尝试 Everything/MFT 等只读加速通道（默认遵循当前配置）。"
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
        ToolDefinition {
            name: "winatlas_space_overview".to_string(),
            description: "返回 12 大功能领域与 11 类非应用文件的占用空间排行，以及占用最高的 Top N 应用与目录/文件单元。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "top_n": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 50,
                        "description": "返回体积排名前 N 的应用与目录单元，默认 10，最大 50。"
                    },
                    "auto_scan": {
                        "type": "boolean",
                        "description": "若当前会话尚未扫描，是否自动触发一次首扫（默认 false，未扫描时返回操作引导）。"
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
        ToolDefinition {
            name: "winatlas_list_apps".to_string(),
            description: "按功能领域、安装来源或名称/厂商关键词筛选并分页列出已识别应用，支持按体积、名称或归属单元数排序。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "function_category": {
                        "type": "string",
                        "description": "可选：按功能领域过滤（支持英文 id 如 development/gaming 或中文名称如 游戏与平台）。"
                    },
                    "install_source": {
                        "type": "string",
                        "description": "可选：按安装来源过滤（registry_system/registry_user/store_package/portable/downloaded_installer/package_manager/git_cloned 或中文标签）。"
                    },
                    "query": {
                        "type": "string",
                        "description": "可选：按应用名、厂商或安装路径模糊搜索。"
                    },
                    "sort_by": {
                        "type": "string",
                        "enum": ["size", "name", "unit_count"],
                        "description": "排序方式：size（体积降序，默认）、name（名称升序）或 unit_count（归属目录数降序）。"
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "分页起始偏移，默认 0。"
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 100,
                        "description": "每页返回条数，默认 20，最大 100。"
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
        ToolDefinition {
            name: "winatlas_get_app_detail".to_string(),
            description: "查看单个应用的完整详情：功能分类及判定理由、各角色占用分布（安装目录/用户数据/配置/缓存日志/安装包等）、全部归属路径列表、快捷方式与卸载命令。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "app_id": {
                        "type": "string",
                        "description": "应用唯一 ID（与 app_name 二选一）。"
                    },
                    "app_name": {
                        "type": "string",
                        "description": "应用名称（精确或包含匹配，与 app_id 二选一）。"
                    },
                    "unit_limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 100,
                        "description": "最多返回多少条归属目录/文件明细，默认 30，最大 100。"
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
        ToolDefinition {
            name: "winatlas_find_cleanup_candidates".to_string(),
            description: "筛查孤立软件残留、过期安装包与镜像、临时缓存及已安装应用的可再生缓存/日志目录（如 NVIDIA DXCache、Unity cache），自动剔除系统与应用本体硬拦截禁区、消除父子重复计费并附带四级风险评级（本工具只读，不删除任何文件）。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "category": {
                        "type": "string",
                        "description": "可选：限定分类（如 orphaned_app_residue/installers_and_images/temp_and_cache/app_cache 或中文名）；不传时默认覆盖三大非应用清理分类及应用级可再生缓存。"
                    },
                    "drive": {
                        "type": "string",
                        "description": "可选：仅筛查指定盘符（如 \"C:\" 或 \"D:\\\\\"）。"
                    },
                    "risk_level": {
                        "type": "string",
                        "enum": ["low_regenerable", "medium_review", "high_protected", "low", "medium", "high"],
                        "description": "可选：按清理风险等级筛选（low_regenerable/medium_review/high_protected）；Forbidden 禁区已自动剔除。"
                    },
                    "include_app_caches": {
                        "type": "boolean",
                        "description": "可选：是否纳入已安装应用的可再生缓存/日志与安装包（如 NVIDIA DXCache、Unity cache），默认 true。"
                    },
                    "min_size_mb": {
                        "type": "number",
                        "minimum": 0,
                        "description": "可选：最小体积阈值（MB），例如 100 表示仅看 >= 100 MB 的项。"
                    },
                    "older_than_days": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "可选：仅看超过指定天数未修改的文件或目录。"
                    },
                    "include_all_non_app": {
                        "type": "boolean",
                        "description": "可选：为 true 时不限于三类典型清理候选，允许排查所有非应用大体积/陈旧项（如大压缩包、旧影音等），默认 false。"
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "分页起始偏移，默认 0。"
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 100,
                        "description": "每页返回条数，默认 25，最大 100。"
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
        ToolDefinition {
            name: "winatlas_browse_disk_tree".to_string(),
            description: "逐层浏览已全盘索引的磁盘目录树：传入盘符或任意目录路径（大小写不敏感），返回该节点摘要与按体积降序排列的直接子项分页列表（含相对父目录占比、归属染色、目录边界标签与是否多应用容器）。不传 path 时列出所有已索引卷根。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "可选：目标盘符或目录路径（如 D:\\ 或 D:\\Games）。留空则返回所有已扫描卷根列表。"
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "子项分页起始偏移，默认 0。"
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 100,
                        "description": "每页返回的子项数，默认 30，最大 100。"
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
        ToolDefinition {
            name: "winatlas_search_files".to_string(),
            description: "跨全部已索引盘符按文件名、后缀、路径片段或归属关键词即时检索单文件或目录，按相关度与体积降序返回全局 Top N（先过滤后截断，绝不漏大户）；不填 query 时可直接按盘符列出最大单文件或最大目录排行榜。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "可选：文件名、扩展名、路径片段或应用名关键词（支持空格多词 AND）；留空时直接返回体积最大的 Top N 文件/目录排行榜。"
                    },
                    "drive": {
                        "type": "string",
                        "description": "可选：限定检索盘符（如 \"C:\" 或 \"D:\\\\\"）。"
                    },
                    "only_files": {
                        "type": "boolean",
                        "description": "可选：为 true 时仅返回文件，不包含目录。"
                    },
                    "only_dirs": {
                        "type": "boolean",
                        "description": "可选：为 true 时仅返回目录。"
                    },
                    "min_size_mb": {
                        "type": "number",
                        "minimum": 0,
                        "description": "可选：最小体积过滤（MB），在截断前执行。"
                    },
                    "include_recycle_bin": {
                        "type": "boolean",
                        "description": "可选：是否包含系统回收站（$Recycle.Bin）内的已删文件，默认 false。"
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 100,
                        "description": "最多返回条数，默认 30，最大 100。"
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
        ToolDefinition {
            name: "winatlas_find_dev_and_duplicate_bloat".to_string(),
            description: "一键只读专项侦察最肥且最安全的瘦身大户：可重建开发构建缓存（Unity Library、Rust target、node_modules、Unreal 缓存、包管理器缓存、.hprof/.snap 崩溃转储、Temp 重复安装器残骸，标注活跃/沉睡项目）、跨盘重复大文件（自动跳过硬链接与回收站）、分卷与已解压压缩包对照、各盘回收站与系统保留空间账本及大体积应用软件内清理健康提示。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "drive": {
                        "type": "string",
                        "description": "可选：仅分析指定盘符（如 \"D:\\\\\"）；留空则覆盖全部已索引盘符。"
                    },
                    "dev_cache_min_mb": {
                        "type": "number",
                        "minimum": 1,
                        "description": "可选：开发构建缓存与崩溃转储最小体积阈值（MB），默认 50。"
                    },
                    "dormant_days": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "可选：判定沉睡项目的未修改天数阈值，默认 30。"
                    },
                    "duplicate_min_mb": {
                        "type": "number",
                        "minimum": 1,
                        "description": "可选：跨盘重复大文件最小体积阈值（MB），默认 50。"
                    },
                    "archive_min_mb": {
                        "type": "number",
                        "minimum": 1,
                        "description": "可选：分卷与已解压压缩包最小体积阈值（MB），默认 50。"
                    },
                    "include_duplicates": {
                        "type": "boolean",
                        "description": "可选：是否执行重复大文件两级只读哈希比对，默认 true。"
                    },
                    "limit_per_section": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 100,
                        "description": "可选：每个专项区块最多返回条数，默认 20，最大 100。"
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
        ToolDefinition {
            name: "winatlas_explain_path".to_string(),
            description: "输入任意磁盘文件或目录路径，返回完整可解释的归属证据链：目录边界、结构指纹、命中的权威锚点或启发式规则、置信度与常用默认打开软件标注。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "必填：要反查归属证据链的文件或文件夹绝对路径。"
                    }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
        ToolDefinition {
            name: "winatlas_git_history_and_diff".to_string(),
            description: "只读读取本地 Git 资产清册的最近提交记录，并计算当前会话扫描结果相对最新历史快照的应用增减、三大分类体积变化、新增大体积占用项与孤立残留变化。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "commit_limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 50,
                        "description": "最多返回最近多少条 Git 提交记录，默认 15，最大 50。"
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
    ]
}

/// 分发调用只读分析工具；若工具名不属于本模块则返回 `None`
pub fn dispatch_readonly_tool(
    session: &mut McpSession,
    name: &str,
    args: &Value,
) -> Option<ToolCallResult> {
    let mut noop = |_progress: u64, _total: u64, _msg: String| {};
    dispatch_readonly_tool_with_progress(session, name, args, &mut noop)
}

/// 带 MCP 进度心跳回调的只读分析工具分发入口（长耗时扫描期间每 1.5~2 秒发出阶段进度通知防止客户端超时）
pub fn dispatch_readonly_tool_with_progress(
    session: &mut McpSession,
    name: &str,
    args: &Value,
    on_progress: &mut dyn FnMut(u64, u64, String),
) -> Option<ToolCallResult> {
    match name {
        "winatlas_get_drives_and_status" => Some(handle_get_drives_and_status(session)),
        "winatlas_scan" => Some(handle_scan(session, args, on_progress)),
        "winatlas_space_overview" => Some(handle_space_overview(session, args)),
        "winatlas_list_apps" => Some(handle_list_apps(session, args)),
        "winatlas_get_app_detail" => Some(handle_get_app_detail(session, args)),
        "winatlas_find_cleanup_candidates" => Some(handle_find_cleanup_candidates(session, args)),
        "winatlas_browse_disk_tree" => Some(handle_browse_disk_tree(session, args)),
        "winatlas_search_files" => Some(handle_search_files(session, args)),
        "winatlas_find_dev_and_duplicate_bloat" => {
            Some(handle_find_dev_and_duplicate_bloat(session, args))
        }
        "winatlas_explain_path" => Some(handle_explain_path(session, args)),
        "winatlas_git_history_and_diff" => Some(handle_git_history_and_diff(session, args)),
        _ => None,
    }
}

fn handle_get_drives_and_status(session: &McpSession) -> ToolCallResult {
    let drives = list_local_fixed_drives();
    let sample_drive = drives.first().map(|d| d.root_path.as_str());
    let fast_channel = probe_fast_channels(sample_drive);
    let cfg = session.config();

    let drive_items: Vec<Value> = drives
        .iter()
        .map(|d| {
            let cache_file = cache_path_for_root(session.cache_dir(), &d.root_path);
            let cache_meta = std::fs::metadata(&cache_file).ok();
            let selected = cfg
                .full_scan_drives
                .iter()
                .any(|s| normalize_path_key(s) == normalize_path_key(&d.root_path));
            let used_pct = if d.total_bytes > 0 {
                (d.used_bytes as f64 / d.total_bytes as f64 * 1000.0).round() / 10.0
            } else {
                0.0
            };
            json!({
                "root_path": d.root_path,
                "label": d.label,
                "file_system": d.file_system,
                "total_bytes": d.total_bytes,
                "total_human": format_bytes(d.total_bytes),
                "used_bytes": d.used_bytes,
                "used_human": format_bytes(d.used_bytes),
                "free_bytes": d.free_bytes,
                "free_human": format_bytes(d.free_bytes),
                "used_percent": used_pct,
                "selected_for_full_scan": selected,
                "has_local_cache": cache_meta.is_some(),
                "cache_file_bytes": cache_meta.map(|m| m.len()).unwrap_or(0)
            })
        })
        .collect();

    let session_scan = session.report().map(|r| {
        json!({
            "has_report": true,
            "scanned_at": r.scanned_at,
            "duration_ms": r.duration_ms,
            "app_count": r.apps.len(),
            "file_unit_count": r.file_units.len(),
            "indexed_volumes": r.volume_graphs.iter().map(|g| json!({
                "root_path": g.tree.root_path,
                "nodes": g.tree.len(),
                "scanned_bytes": g.conservation.scanned_total_bytes,
                "scanned_human": format_bytes(g.conservation.scanned_total_bytes),
                "conservation_exact": g.conservation.is_exact()
            })).collect::<Vec<_>>()
        })
    }).unwrap_or_else(|| json!({
        "has_report": false,
        "hint": "当前会话尚未加载扫描报告，请先调用 winatlas_scan 触发扫描。"
    }));

    let summary = format!(
        "共检测到 {} 个本机固定盘符；配置已勾选全盘盘符 {} 个；加速通道：{}；会话扫描状态：{}。",
        drives.len(),
        cfg.full_scan_drives.len(),
        fast_channel.recommended_backend.label(),
        if session.report().is_some() {
            "已有内存报告可直接查询"
        } else {
            "尚未扫描（可调用 winatlas_scan）"
        }
    );

    ToolCallResult::success(
        summary,
        json!({
            "drives": drive_items,
            "config": {
                "full_scan_drives": cfg.full_scan_drives,
                "custom_directories": cfg.custom_directories,
                "excluded_paths": cfg.excluded_paths,
                "enable_index_cache": cfg.enable_index_cache,
                "prefer_fast_channel": cfg.prefer_fast_channel
            },
            "fast_channel": fast_channel,
            "catalog_dir": session.catalog_dir().to_string_lossy(),
            "cache_dir": session.cache_dir().to_string_lossy(),
            "session_scan": session_scan
        }),
    )
}

fn handle_scan(
    session: &mut McpSession,
    args: &Value,
    on_progress: &mut dyn FnMut(u64, u64, String),
) -> ToolCallResult {
    session.reload_readonly_catalog();
    let mut cfg = session.config().clone();
    if let Some(drives) = args.get("drives").and_then(Value::as_array) {
        let mut parsed = Vec::new();
        for item in drives {
            if let Some(s) = item.as_str() {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    parsed.push(trimmed.to_string());
                }
            }
        }
        cfg.full_scan_drives = parsed;
    }
    if let Some(custom_dirs) = args.get("custom_directories").and_then(Value::as_array) {
        for item in custom_dirs {
            if let Some(s) = item.as_str() {
                let trimmed = s.trim();
                if !trimmed.is_empty()
                    && !cfg
                        .custom_directories
                        .iter()
                        .any(|d| normalize_path_key(d) == normalize_path_key(trimmed))
                {
                    cfg.custom_directories.push(trimmed.to_string());
                }
            }
        }
    }
    if let Some(use_cache) = args.get("use_cache").and_then(Value::as_bool) {
        cfg.enable_index_cache = use_cache;
    }
    if let Some(prefer_fast) = args.get("prefer_fast_channel").and_then(Value::as_bool) {
        cfg.prefer_fast_channel = prefer_fast;
    }

    let rules = session.rules().clone();

    // 在 scoped 后台线程执行扫描，主线程按 1.5~2s 节流向 MCP 客户端发送标准 notifications/progress 心跳，避免长扫触发 60 秒超时
    let (tx, rx) = mpsc::channel::<ScanProgressSnapshot>();
    let tracker = Arc::new(
        ScanProgressTracker::new(Some(Arc::new(move |snap| {
            let _ = tx.send(snap);
        })))
        .with_throttle_ms(1500),
    );
    let tracker_for_poll = Arc::clone(&tracker);
    on_progress(2, 100, "开始本机扫描：准备采集软件权威锚点与磁盘索引".to_string());

    let report = std::thread::scope(|s| {
        let scan_cfg = cfg.clone();
        let scan_rules = rules.clone();
        let tracker_worker = Arc::clone(&tracker);
        let handle = s.spawn(move || {
            run_full_scan_with_progress(&scan_cfg, &scan_rules, Some(&tracker_worker))
        });
        drop(tracker);

        let mut last_pct = 2u64;
        loop {
            match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(snap) => {
                    let pct = estimate_scan_progress_percent(&snap, last_pct);
                    last_pct = pct;
                    on_progress(pct, 100, format_progress_message(&snap));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if handle.is_finished() {
                        break;
                    }
                    let snap = tracker_for_poll.snapshot();
                    let pct = estimate_scan_progress_percent(&snap, last_pct);
                    last_pct = pct;
                    on_progress(pct, 100, format_progress_message(&snap));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }

        handle.join().expect("扫描工作线程意外退出")
    });
    on_progress(100, 100, format!("扫描完成，总耗时 {} ms", report.duration_ms));

    let data = json!({
        "scanned_at": report.scanned_at,
        "duration_ms": report.duration_ms,
        "app_count": report.apps.len(),
        "total_attributed_units": report.total_attributed_units,
        "total_attributed_bytes": report.total_attributed_bytes,
        "total_attributed_human": format_bytes(report.total_attributed_bytes),
        "total_non_app_units": report.total_non_app_units,
        "total_non_app_bytes": report.total_non_app_bytes,
        "total_non_app_human": format_bytes(report.total_non_app_bytes),
        "total_cleanup_candidate_bytes": report.total_cleanup_candidate_bytes,
        "total_cleanup_candidate_human": format_bytes(report.total_cleanup_candidate_bytes),
        "total_git_repos": report.total_git_repos,
        "scanned_roots": report.scanned_roots,
        "volume_conservations": report.volume_conservations.iter().map(|c| json!({
            "root_path": c.root_path,
            "scanned_total_bytes": c.scanned_total_bytes,
            "scanned_total_human": format_bytes(c.scanned_total_bytes),
            "attributed_bytes": c.attributed_bytes,
            "non_app_bytes": c.non_app_bytes,
            "access_denied_bytes": c.access_denied_bytes,
            "conservation_error_bytes": c.conservation_error_bytes,
            "is_exact": c.is_exact(),
            "promoted_portable_apps": c.promoted_portable_apps
        })).collect::<Vec<_>>()
    });

    let summary = format!(
        "扫描完成（耗时 {} ms）：共识别 {} 个应用，已归属 {}（{} 个单元），非应用文件 {}（{} 个单元，建议核对清理 {}），已完成全盘索引卷数 {}。",
        report.duration_ms,
        report.apps.len(),
        format_bytes(report.total_attributed_bytes),
        report.total_attributed_units,
        format_bytes(report.total_non_app_bytes),
        report.total_non_app_units,
        format_bytes(report.total_cleanup_candidate_bytes),
        report.volume_graphs.len()
    );

    session.set_report(report);
    ToolCallResult::success(summary, data)
}

fn ensure_report_or_guide(session: &mut McpSession, auto_scan: bool) -> Result<(), ToolCallResult> {
    if session.report().is_some() {
        return Ok(());
    }
    if auto_scan {
        let cfg = session.config().clone();
        let rules = session.rules().clone();
        let report = run_full_scan(&cfg, &rules);
        session.set_report(report);
        return Ok(());
    }
    Err(ToolCallResult::business_error(
        "当前 MCP 会话尚未执行扫描，内存中暂无分析报告。请先调用 winatlas_scan（或传 auto_scan: true）完成扫描后再查询。",
        json!({
            "code": "SCAN_REQUIRED",
            "suggested_tool": "winatlas_scan"
        }),
    ))
}

fn handle_space_overview(session: &mut McpSession, args: &Value) -> ToolCallResult {
    let auto_scan = args
        .get("auto_scan")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if let Err(err_res) = ensure_report_or_guide(session, auto_scan) {
        return err_res;
    }

    let top_n = args
        .get("top_n")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, 50))
        .unwrap_or(10);

    let report = session.report().expect("verified above");

    let mut apps_sorted: Vec<&AppRecord> = report.apps.iter().collect();
    apps_sorted.sort_by(|a, b| {
        b.display_bytes()
            .cmp(&a.display_bytes())
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    let top_apps: Vec<Value> = apps_sorted
        .into_iter()
        .take(top_n)
        .map(serialize_app_summary)
        .collect();

    let mut units_sorted: Vec<&FileUnit> = report.file_units.iter().collect();
    units_sorted.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
    let top_units: Vec<Value> = units_sorted
        .into_iter()
        .take(top_n)
        .map(serialize_unit_summary)
        .collect();

    // 当会话已加载全盘目录树时，按全盘 100% 字节守恒口径统一汇总（含独立回收站与系统保留栏），
    // 消除“总览只报常规目录、漏掉全盘树其余盘符”的口径割裂（F-08）
    if !report.volume_graphs.is_empty() {
        let mut fn_totals: HashMap<FunctionCategory, (usize, u64, u64)> = FunctionCategory::ALL
            .iter()
            .map(|&c| (c, (0, 0, 0)))
            .collect();
        for app in &report.apps {
            if let Some(slot) = fn_totals.get_mut(&app.function_category) {
                slot.0 += 1;
            }
        }
        let mut non_app_totals: HashMap<NonAppCategory, (u64, u64)> = NonAppCategory::ALL
            .iter()
            .map(|&c| (c, (0, 0)))
            .collect();

        let mut total_scanned = 0u64;
        let mut total_attributed = 0u64;
        let mut total_non_app = 0u64;
        let mut total_recycle_bin = 0u64;
        let mut total_access_denied = 0u64;
        let mut total_cleanup_candidates = 0u64;
        let mut total_app_cache_bytes = 0u64;

        for graph in &report.volume_graphs {
            total_scanned = total_scanned.saturating_add(graph.conservation.scanned_total_bytes);
            for (idx, node) in graph.tree.nodes.iter().enumerate() {
                if node.is_dir() {
                    continue;
                }
                let sz = node.own_size;
                match graph.decision_of(idx as u32) {
                    Some(AttributionDecision::Attributed {
                        function_category,
                        role,
                        ..
                    }) => {
                        total_attributed = total_attributed.saturating_add(sz);
                        if let Some(slot) = fn_totals.get_mut(function_category) {
                            slot.1 = slot.1.saturating_add(sz);
                            slot.2 = slot.2.saturating_add(1);
                        }
                        if matches!(role, AttributionRole::CacheAndLogs | AttributionRole::Installer) {
                            total_app_cache_bytes = total_app_cache_bytes.saturating_add(sz);
                            total_cleanup_candidates = total_cleanup_candidates.saturating_add(sz);
                        }
                    }
                    Some(AttributionDecision::NonApp { category, .. }) => {
                        total_non_app = total_non_app.saturating_add(sz);
                        if let Some(slot) = non_app_totals.get_mut(category) {
                            slot.0 = slot.0.saturating_add(sz);
                            slot.1 = slot.1.saturating_add(1);
                        }
                        if category.is_cleanup_candidate() {
                            total_cleanup_candidates = total_cleanup_candidates.saturating_add(sz);
                        }
                    }
                    Some(AttributionDecision::RecycleBin { .. }) => {
                        total_recycle_bin = total_recycle_bin.saturating_add(sz);
                    }
                    Some(AttributionDecision::AccessDenied { .. }) => {
                        total_access_denied = total_access_denied.saturating_add(sz);
                    }
                    None => {
                        total_non_app = total_non_app.saturating_add(sz);
                        if let Some(slot) = non_app_totals.get_mut(&NonAppCategory::Uncategorized) {
                            slot.0 = slot.0.saturating_add(sz);
                            slot.1 = slot.1.saturating_add(1);
                        }
                    }
                }
            }
        }

        let sys_health = scan_recycle_system_and_health_tips(&report.volume_graphs, u64::MAX, 5);

        let mut fn_entries: Vec<(FunctionCategory, usize, u64, u64)> = fn_totals
            .into_iter()
            .filter(|(_, (apps, bytes, _))| *apps > 0 || *bytes > 0)
            .map(|(c, (a, b, f))| (c, a, b, f))
            .collect();
        fn_entries.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.1.cmp(&a.1)));
        let function_ranking: Vec<Value> = fn_entries
            .into_iter()
            .map(|(cat, app_count, bytes, file_count)| {
                let pct = if total_scanned > 0 {
                    (bytes as f64 / total_scanned as f64 * 1000.0).round() / 10.0
                } else {
                    0.0
                };
                json!({
                    "category_id": cat.id(),
                    "category_label": cat.label(),
                    "app_count": app_count,
                    "file_count": file_count,
                    "total_bytes": bytes,
                    "total_human": format_bytes(bytes),
                    "share_percent": pct
                })
            })
            .collect();

        let mut na_entries: Vec<(NonAppCategory, u64, u64)> = non_app_totals
            .into_iter()
            .filter(|(_, (bytes, files))| *bytes > 0 || *files > 0)
            .map(|(c, (b, f))| (c, b, f))
            .collect();
        na_entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)));
        let non_app_ranking: Vec<Value> = na_entries
            .into_iter()
            .map(|(cat, bytes, file_count)| {
                let pct = if total_scanned > 0 {
                    (bytes as f64 / total_scanned as f64 * 1000.0).round() / 10.0
                } else {
                    0.0
                };
                json!({
                    "category_id": cat.id(),
                    "category_label": cat.label(),
                    "file_count": file_count,
                    "total_bytes": bytes,
                    "total_human": format_bytes(bytes),
                    "share_percent": pct,
                    "is_cleanup_candidate": cat.is_cleanup_candidate(),
                    "cleanability_hint": cat.cleanability_hint()
                })
            })
            .collect();

        let volume_breakdown: Vec<Value> = report
            .volume_conservations
            .iter()
            .map(|c| {
                let denom = c.scanned_total_bytes.max(1) as f64;
                json!({
                    "root_path": c.root_path,
                    "scanned_total_bytes": c.scanned_total_bytes,
                    "scanned_total_human": format_bytes(c.scanned_total_bytes),
                    "attributed_bytes": c.attributed_bytes,
                    "attributed_human": format_bytes(c.attributed_bytes),
                    "attributed_percent": (c.attributed_bytes as f64 / denom * 1000.0).round() / 10.0,
                    "non_app_bytes": c.non_app_bytes,
                    "non_app_human": format_bytes(c.non_app_bytes),
                    "non_app_percent": (c.non_app_bytes as f64 / denom * 1000.0).round() / 10.0,
                    "recycle_bin_bytes": c.recycle_bin_bytes,
                    "recycle_bin_human": format_bytes(c.recycle_bin_bytes),
                    "access_denied_bytes": c.access_denied_bytes,
                    "conservation_error_bytes": c.conservation_error_bytes,
                    "is_exact": c.is_exact(),
                    "promoted_portable_apps": c.promoted_portable_apps
                })
            })
            .collect();

        let summary = format!(
            "全盘空间总览（已统一对齐 {} 个全盘索引卷，扫描于 {}）：总计 {}（应用归属 {} / {} 个应用，非应用 {}，系统回收站 {}，建议核对清理 {}，其中应用缓存 {}）。",
            report.volume_graphs.len(),
            report.scanned_at,
            format_bytes(total_scanned),
            format_bytes(total_attributed),
            report.apps.len(),
            format_bytes(total_non_app),
            format_bytes(total_recycle_bin),
            format_bytes(total_cleanup_candidates),
            format_bytes(total_app_cache_bytes)
        );

        return ToolCallResult::success(
            summary,
            json!({
                "scope_mode": "full_volume",
                "scanned_at": report.scanned_at,
                "total_bytes": total_scanned,
                "total_human": format_bytes(total_scanned),
                "total_attributed_bytes": total_attributed,
                "total_attributed_human": format_bytes(total_attributed),
                "total_non_app_bytes": total_non_app,
                "total_non_app_human": format_bytes(total_non_app),
                "total_recycle_bin_bytes": total_recycle_bin,
                "total_recycle_bin_human": format_bytes(total_recycle_bin),
                "total_access_denied_bytes": total_access_denied,
                "total_system_reserved_bytes": sys_health.system_reserved_total_bytes,
                "total_system_reserved_human": format_bytes(sys_health.system_reserved_total_bytes),
                "total_cleanup_candidate_bytes": total_cleanup_candidates,
                "total_cleanup_candidate_human": format_bytes(total_cleanup_candidates),
                "total_app_cache_bytes": total_app_cache_bytes,
                "total_app_cache_human": format_bytes(total_app_cache_bytes),
                "total_apps": report.apps.len(),
                "total_git_repos": report.total_git_repos,
                "volume_breakdown": volume_breakdown,
                "system_reserved_files": sys_health.system_reserved_files,
                "function_summaries": function_ranking,
                "non_app_summaries": non_app_ranking,
                "top_apps": top_apps,
                "top_units": top_units,
                "volume_conservations": report.volume_conservations
            }),
        );
    }

    let mut fn_buckets = report.function_summaries.clone();
    fn_buckets.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then_with(|| b.app_count.cmp(&a.app_count))
    });
    let function_ranking: Vec<Value> = fn_buckets
        .iter()
        .filter(|b| b.app_count > 0 || b.unit_count > 0)
        .map(|b| {
            json!({
                "category_id": b.category.id(),
                "category_label": b.category.label(),
                "app_count": b.app_count,
                "unit_count": b.unit_count,
                "file_count": b.file_count,
                "total_bytes": b.total_bytes,
                "total_human": format_bytes(b.total_bytes)
            })
        })
        .collect();

    let mut non_app_buckets = report.non_app_summaries.clone();
    non_app_buckets.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then_with(|| b.unit_count.cmp(&a.unit_count))
    });
    let non_app_ranking: Vec<Value> = non_app_buckets
        .iter()
        .filter(|b| b.unit_count > 0)
        .map(|b| {
            json!({
                "category_id": b.category.id(),
                "category_label": b.category.label(),
                "unit_count": b.unit_count,
                "file_count": b.file_count,
                "total_bytes": b.total_bytes,
                "total_human": format_bytes(b.total_bytes),
                "is_cleanup_candidate": b.category.is_cleanup_candidate(),
                "cleanability_hint": b.category.cleanability_hint()
            })
        })
        .collect();

    let summary = format!(
        "空间总览（常规扫描口径，扫描于 {}）：总计 {}（已归属应用 {} / {} 个应用，非应用文件 {}，建议核对清理 {}）。",
        report.scanned_at,
        format_bytes(report.total_bytes()),
        format_bytes(report.total_attributed_bytes),
        report.apps.len(),
        format_bytes(report.total_non_app_bytes),
        format_bytes(report.total_cleanup_candidate_bytes)
    );

    ToolCallResult::success(
        summary,
        json!({
            "scope_mode": "standard_roots",
            "scanned_at": report.scanned_at,
            "total_bytes": report.total_bytes(),
            "total_human": format_bytes(report.total_bytes()),
            "total_attributed_bytes": report.total_attributed_bytes,
            "total_attributed_human": format_bytes(report.total_attributed_bytes),
            "total_non_app_bytes": report.total_non_app_bytes,
            "total_non_app_human": format_bytes(report.total_non_app_bytes),
            "total_cleanup_candidate_bytes": report.total_cleanup_candidate_bytes,
            "total_cleanup_candidate_human": format_bytes(report.total_cleanup_candidate_bytes),
            "total_apps": report.apps.len(),
            "total_attributed_units": report.total_attributed_units,
            "total_non_app_units": report.total_non_app_units,
            "total_git_repos": report.total_git_repos,
            "function_summaries": function_ranking,
            "non_app_summaries": non_app_ranking,
            "top_apps": top_apps,
            "top_units": top_units,
            "volume_conservations": report.volume_conservations
        }),
    )
}

fn handle_list_apps(session: &mut McpSession, args: &Value) -> ToolCallResult {
    if let Err(err_res) = ensure_report_or_guide(session, false) {
        return err_res;
    }

    let fn_filter = match args.get("function_category").and_then(Value::as_str) {
        Some(raw) if !raw.trim().is_empty() => match parse_function_category(raw) {
            Some(cat) => Some(cat),
            None => {
                return ToolCallResult::business_error(
                    format!("无法识别的功能分类：{raw}"),
                    json!({
                        "code": "INVALID_FUNCTION_CATEGORY",
                        "valid_values": FunctionCategory::ALL.iter().map(|c| json!({
                            "id": c.id(),
                            "label": c.label()
                        })).collect::<Vec<_>>()
                    }),
                );
            }
        },
        _ => None,
    };

    let src_filter = match args.get("install_source").and_then(Value::as_str) {
        Some(raw) if !raw.trim().is_empty() => match parse_install_source(raw) {
            Some(src) => Some(src),
            None => {
                return ToolCallResult::business_error(
                    format!("无法识别的安装来源：{raw}"),
                    json!({
                        "code": "INVALID_INSTALL_SOURCE"
                    }),
                );
            }
        },
        _ => None,
    };

    let query = args
        .get("query")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let sort_by = args
        .get("sort_by")
        .and_then(Value::as_str)
        .unwrap_or("size");
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, MAX_PAGE_LIMIT))
        .unwrap_or(DEFAULT_PAGE_LIMIT);

    let report = session.report().expect("verified above");
    let mut filtered: Vec<&AppRecord> = report
        .apps
        .iter()
        .filter(|app| {
            if let Some(cat) = fn_filter
                && app.function_category != cat
            {
                return false;
            }
            if let Some(src) = src_filter
                && app.install_source != src
            {
                return false;
            }
            if let Some(ref q) = query {
                let hit = app.name.to_ascii_lowercase().contains(q)
                    || app.id.to_ascii_lowercase().contains(q)
                    || app
                        .publisher
                        .as_deref()
                        .is_some_and(|p| p.to_ascii_lowercase().contains(q))
                    || app
                        .install_location
                        .as_deref()
                        .is_some_and(|p| p.to_ascii_lowercase().contains(q));
                if !hit {
                    return false;
                }
            }
            true
        })
        .collect();

    match sort_by {
        "name" => filtered.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| b.display_bytes().cmp(&a.display_bytes()))
        }),
        "unit_count" => filtered.sort_by(|a, b| {
            b.attributed_unit_ids
                .len()
                .cmp(&a.attributed_unit_ids.len())
                .then_with(|| b.display_bytes().cmp(&a.display_bytes()))
        }),
        _ => filtered.sort_by(|a, b| {
            b.display_bytes()
                .cmp(&a.display_bytes())
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        }),
    }

    let total_matched = filtered.len();
    let total_matched_bytes: u64 = filtered.iter().map(|a| a.display_bytes()).sum();
    let page_items: Vec<Value> = filtered
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(serialize_app_summary)
        .collect();
    let has_more = offset.saturating_add(page_items.len()) < total_matched;

    let summary = format!(
        "共匹配 {} 个应用（累计 {}），当前返回第 {}～{} 条。",
        total_matched,
        format_bytes(total_matched_bytes),
        if page_items.is_empty() { 0 } else { offset + 1 },
        offset + page_items.len()
    );

    ToolCallResult::success(
        summary,
        json!({
            "total_matched": total_matched,
            "total_matched_bytes": total_matched_bytes,
            "total_matched_human": format_bytes(total_matched_bytes),
            "offset": offset,
            "limit": limit,
            "has_more": has_more,
            "items": page_items
        }),
    )
}

fn handle_get_app_detail(session: &mut McpSession, args: &Value) -> ToolCallResult {
    if let Err(err_res) = ensure_report_or_guide(session, false) {
        return err_res;
    }

    let app_id = args
        .get("app_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let app_name = args
        .get("app_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if app_id.is_none() && app_name.is_none() {
        return ToolCallResult::business_error(
            "请至少提供 app_id 或 app_name 之一。",
            json!({ "code": "MISSING_APP_IDENTIFIER" }),
        );
    }

    let unit_limit = args
        .get("unit_limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, MAX_PAGE_LIMIT))
        .unwrap_or(30);

    let report = session.report().expect("verified above");
    let app = find_app(report, app_id, app_name);
    let Some(app) = app else {
        return ToolCallResult::business_error(
            format!(
                "未找到匹配的应用（app_id={:?}, app_name={:?}）。可先调用 winatlas_list_apps 检索。",
                app_id, app_name
            ),
            json!({ "code": "APP_NOT_FOUND" }),
        );
    };

    let mut units: Vec<&FileUnit> = app
        .attributed_unit_ids
        .iter()
        .filter_map(|uid| report.unit_by_id(uid))
        .collect();
    units.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then_with(|| a.path.cmp(&b.path)));
    let total_units = units.len();
    let unit_items: Vec<Value> = units
        .into_iter()
        .take(unit_limit)
        .map(serialize_unit_summary)
        .collect();

    let role_breakdown: Vec<Value> = app
        .role_bytes
        .iter()
        .map(|(role, bytes)| {
            json!({
                "role": role,
                "role_label": role.label(),
                "bytes": bytes,
                "human": format_bytes(*bytes)
            })
        })
        .collect();

    let note = session.rules().app_notes.get(&app.id).cloned();
    let drives = list_local_fixed_drives();
    let optimization_advice = build_app_optimization_advice(app, &drives);

    let summary = format!(
        "应用「{}」（{}）当前归属于「{}」，实测归属 {}（展示空间 {}，共 {} 个归属目录/文件单元）。",
        app.name,
        app.id,
        app.function_category.label(),
        format_bytes(app.attributed_bytes),
        format_bytes(app.display_bytes()),
        total_units
    );

    ToolCallResult::success(
        summary,
        json!({
            "id": app.id,
            "name": app.name,
            "version": app.version,
            "publisher": app.publisher,
            "install_source": app.install_source,
            "install_source_label": app.install_source.label(),
            "function_category": app.function_category.id(),
            "function_category_label": app.function_category.label(),
            "function_overridden": app.function_overridden,
            "function_reason": app.function_reason,
            "user_note": note,
            "install_location": app.install_location,
            "executable_path": app.executable_path,
            "uninstall_command": app.uninstall_command,
            "install_date": app.install_date,
            "estimated_registry_bytes": app.estimated_registry_bytes,
            "attributed_bytes": app.attributed_bytes,
            "display_bytes": app.display_bytes(),
            "display_human": format_bytes(app.display_bytes()),
            "attributed_file_count": app.attributed_file_count,
            "role_breakdown": role_breakdown,
            "shortcuts": app.shortcuts,
            "git_info": app.git_info,
            "optimization_advice": optimization_advice,
            "total_attributed_units": total_units,
            "attributed_units": unit_items
        }),
    )
}

#[derive(Debug, Clone)]
struct CleanupCandidateRow {
    norm_key: String,
    path: String,
    name: String,
    is_dir: bool,
    size_bytes: u64,
    file_count: u64,
    modified_timestamp: Option<i64>,
    age_days: Option<i64>,
    category_id: String,
    category_label: String,
    is_standard_cleanup: bool,
    reason: String,
    cleanability_hint: String,
    source_layer: &'static str,
    risk_level: CleanupRiskLevel,
    risk_label: String,
    owner_label: String,
    allowed_by_default: bool,
}

fn parse_risk_level_filter(raw: &str) -> Option<CleanupRiskLevel> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "low" | "low_regenerable" | "低风险" => Some(CleanupRiskLevel::LowRegenerable),
        "medium" | "medium_review" | "中风险" => Some(CleanupRiskLevel::MediumReview),
        "high" | "high_protected" | "高风险" => Some(CleanupRiskLevel::HighProtected),
        _ => None,
    }
}

fn normalize_drive_prefix_filter(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').replace('/', "\\");
    if trimmed.len() >= 2 && trimmed.as_bytes()[0].is_ascii_alphabetic() && trimmed.as_bytes()[1] == b':' {
        let drive_letter = trimmed.as_bytes()[0].to_ascii_lowercase() as char;
        return Some(format!("{drive_letter}:\\"));
    }
    None
}

fn handle_find_cleanup_candidates(session: &mut McpSession, args: &Value) -> ToolCallResult {
    if let Err(err_res) = ensure_report_or_guide(session, false) {
        return err_res;
    }

    let raw_category = args
        .get("category")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let only_app_cache = raw_category.is_some_and(|r| {
        matches!(
            r.to_ascii_lowercase().as_str(),
            "app_cache" | "app_caches" | "应用缓存" | "缓存与日志"
        )
    });

    let category_filter = if only_app_cache {
        None
    } else if let Some(raw) = raw_category {
        match parse_non_app_category(raw) {
            Some(cat) => Some(cat),
            None => {
                return ToolCallResult::business_error(
                    format!("无法识别的清理分类：{raw}"),
                    json!({
                        "code": "INVALID_NON_APP_CATEGORY",
                        "valid_values": NonAppCategory::ALL.iter().map(|c| json!({
                            "id": c.id(),
                            "label": c.label()
                        })).collect::<Vec<_>>()
                    }),
                );
            }
        }
    } else {
        None
    };

    let drive_filter = args
        .get("drive")
        .and_then(Value::as_str)
        .and_then(normalize_drive_prefix_filter);
    let risk_filter = match args.get("risk_level").and_then(Value::as_str) {
        Some(raw) if !raw.trim().is_empty() => match parse_risk_level_filter(raw) {
            Some(lvl) => Some(lvl),
            None => {
                return ToolCallResult::business_error(
                    format!("无法识别的 risk_level：{raw}（支持 low_regenerable / medium_review / high_protected）"),
                    json!({ "code": "INVALID_RISK_LEVEL" }),
                );
            }
        },
        _ => None,
    };
    let include_app_caches = args
        .get("include_app_caches")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let min_size_bytes = args
        .get("min_size_mb")
        .and_then(Value::as_f64)
        .map(|mb| (mb.max(0.0) * 1024.0 * 1024.0) as u64)
        .unwrap_or(0);
    let older_than_days = args.get("older_than_days").and_then(Value::as_i64);
    let include_all_non_app = args
        .get("include_all_non_app")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, MAX_PAGE_LIMIT))
        .unwrap_or(25);

    let now_ts = Utc::now().timestamp();
    let report = session.report().expect("verified above");
    let guard = PathSafetyGuard::from_context(
        Some(report),
        Some(session.catalog_dir()),
        Some(session.cache_dir()),
    );
    let mut raw_rows: Vec<CleanupCandidateRow> = Vec::new();
    let mut seen_keys: HashMap<String, usize> = HashMap::new();
    let mut skipped_forbidden_count = 0usize;

    let mut try_push = |row_path: String,
                        name: String,
                        is_dir: bool,
                        size_bytes: u64,
                        file_count: u64,
                        modified_timestamp: Option<i64>,
                        category_id: String,
                        category_label: String,
                        is_standard_cleanup: bool,
                        reason: String,
                        cleanability_hint: String,
                        source_layer: &'static str| {
        if size_bytes < min_size_bytes {
            return;
        }
        let norm_key = normalize_path_key(&row_path);
        if let Some(ref drv) = drive_filter
            && !norm_key.starts_with(drv)
        {
            return;
        }
        let age_days = modified_timestamp.map(|ts| ((now_ts - ts).max(0)) / 86_400);
        if let Some(min_days) = older_than_days {
            match age_days {
                Some(days) if days >= min_days => {}
                _ => return,
            }
        }
        // 前置通过通用路径安全守卫与四级风险分级器：绝不让 Forbidden 禁区混入清理候选
        let risk = assess_cleanup_risk(&row_path, &guard, Some(report));
        if risk.risk_level.is_hard_forbidden() {
            skipped_forbidden_count += 1;
            return;
        }
        if let Some(target_risk) = risk_filter
            && risk.risk_level != target_risk
        {
            return;
        }

        let candidate = CleanupCandidateRow {
            norm_key: norm_key.clone(),
            path: row_path,
            name,
            is_dir,
            size_bytes,
            file_count,
            modified_timestamp,
            age_days,
            category_id,
            category_label,
            is_standard_cleanup,
            reason,
            cleanability_hint,
            source_layer,
            risk_level: risk.risk_level,
            risk_label: risk.risk_label,
            owner_label: risk.owner_label,
            allowed_by_default: risk.allowed_by_default,
        };

        if let Some(&existing_idx) = seen_keys.get(&norm_key) {
            if size_bytes > raw_rows[existing_idx].size_bytes {
                raw_rows[existing_idx] = candidate;
            }
        } else {
            seen_keys.insert(norm_key, raw_rows.len());
            raw_rows.push(candidate);
        }
    };

    // 1. 收集常规扫描单元中的非应用候选 + 应用级缓存/安装包
    for unit in &report.file_units {
        match &unit.ownership {
            FileOwnership::NonApp {
                category, reason, ..
            } => {
                if only_app_cache || !category_matches(*category, category_filter, include_all_non_app) {
                    continue;
                }
                try_push(
                    unit.path.clone(),
                    unit.name.clone(),
                    unit.is_dir,
                    unit.size_bytes,
                    unit.file_count,
                    unit.modified_timestamp,
                    category.id().to_string(),
                    category.label().to_string(),
                    category.is_cleanup_candidate(),
                    reason.clone(),
                    category.cleanability_hint().to_string(),
                    "file_unit",
                );
            }
            FileOwnership::Attributed {
                app_name,
                role,
                evidence,
                ..
            } => {
                if !include_app_caches {
                    continue;
                }
                let role_ok = match role {
                    AttributionRole::CacheAndLogs => {
                        only_app_cache
                            || category_filter.is_none()
                            || category_filter == Some(NonAppCategory::TempAndCache)
                    }
                    AttributionRole::Installer => {
                        !only_app_cache
                            && (category_filter.is_none()
                                || category_filter == Some(NonAppCategory::InstallersAndImages))
                    }
                    _ => false,
                };
                if !role_ok {
                    continue;
                }
                let (cat_id, cat_label, hint) = match role {
                    AttributionRole::CacheAndLogs => (
                        "app_cache",
                        format!("应用缓存 · {app_name}"),
                        "属于已安装应用的可再生缓存/日志，建议关闭软件后移入回收站",
                    ),
                    _ => (
                        "app_installer",
                        format!("应用安装包 · {app_name}"),
                        "对应软件已安装就绪，确认无需保留离线包后可移入回收站",
                    ),
                };
                try_push(
                    unit.path.clone(),
                    unit.name.clone(),
                    unit.is_dir,
                    unit.size_bytes,
                    unit.file_count,
                    unit.modified_timestamp,
                    cat_id.to_string(),
                    cat_label,
                    true,
                    evidence.clone(),
                    hint.to_string(),
                    "file_unit",
                );
            }
        }
    }

    // 2. 若已加载全盘目录树，补充非应用大体积候选项 + 应用级可再生缓存/安装包（如 NVIDIA DXCache、Unity cache）
    let min_volume_bytes = min_size_bytes.max(1024 * 1024);
    for graph in &report.volume_graphs {
        let vol_norm = normalize_path_key(&graph.tree.root_path);
        if let Some(ref drv) = drive_filter
            && !vol_norm.starts_with(drv)
        {
            continue;
        }
        for idx in 1..graph.tree.len() {
            let node_id = idx as u32;
            let Some(node) = graph.tree.node(node_id) else {
                continue;
            };
            if node.subtree_size < min_volume_bytes {
                continue;
            }
            let modified_ts = (node.modified_unix > 0).then_some(node.modified_unix);
            match graph.decision_of(node_id) {
                Some(AttributionDecision::NonApp {
                    category, reason, ..
                }) => {
                    if only_app_cache
                        || !category_matches(*category, category_filter, include_all_non_app)
                    {
                        continue;
                    }
                    // 父节点同属同一非应用分类时跳过子节点，避免父子重复上榜
                    let parent_same = node.parent != crate::fs_tree::NO_NODE
                        && matches!(
                            graph.decision_of(node.parent),
                            Some(AttributionDecision::NonApp { category: pc, .. }) if pc == category
                        );
                    if parent_same {
                        continue;
                    }
                    let full_path = graph.tree.full_path(node_id);
                    try_push(
                        full_path,
                        graph.tree.node_name(node_id).to_string(),
                        node.is_dir(),
                        node.subtree_size,
                        if node.is_dir() {
                            node.subtree_files as u64
                        } else {
                            1
                        },
                        modified_ts,
                        category.id().to_string(),
                        category.label().to_string(),
                        category.is_cleanup_candidate(),
                        reason.clone(),
                        category.cleanability_hint().to_string(),
                        "volume_tree",
                    );
                }
                Some(AttributionDecision::Attributed {
                    app_name,
                    role,
                    evidence,
                    ..
                }) if include_app_caches => {
                    let role_ok = match role {
                        AttributionRole::CacheAndLogs => {
                            only_app_cache
                                || category_filter.is_none()
                                || category_filter == Some(NonAppCategory::TempAndCache)
                        }
                        AttributionRole::Installer => {
                            !only_app_cache
                                && (category_filter.is_none()
                                    || category_filter == Some(NonAppCategory::InstallersAndImages))
                        }
                        _ => false,
                    };
                    if !role_ok {
                        continue;
                    }
                    // 仅收录最顶层进入 CacheAndLogs/Installer 角色的节点，跳过其内部全部子文件/子目录
                    let parent_same_role = node.parent != crate::fs_tree::NO_NODE
                        && matches!(
                            graph.decision_of(node.parent),
                            Some(AttributionDecision::Attributed { role: pr, .. }) if pr == role
                        );
                    if parent_same_role {
                        continue;
                    }
                    let full_path = graph.tree.full_path(node_id);
                    let (cat_id, cat_label, hint) = match role {
                        AttributionRole::CacheAndLogs => (
                            "app_cache",
                            format!("应用缓存 · {app_name}"),
                            "属于已安装应用的可再生缓存/日志，建议关闭软件后移入回收站",
                        ),
                        _ => (
                            "app_installer",
                            format!("应用安装包 · {app_name}"),
                            "对应软件已安装就绪，确认无需保留离线包后可移入回收站",
                        ),
                    };
                    try_push(
                        full_path,
                        graph.tree.node_name(node_id).to_string(),
                        node.is_dir(),
                        node.subtree_size,
                        if node.is_dir() {
                            node.subtree_files as u64
                        } else {
                            1
                        },
                        modified_ts,
                        cat_id.to_string(),
                        cat_label,
                        true,
                        evidence.clone(),
                        hint.to_string(),
                        "volume_tree",
                    );
                }
                _ => {}
            }
        }
    }

    // 3. 消除父目录与子文件/子目录的跨来源重复计费（按路径长度升序保留最外层候选）
    raw_rows.sort_by(|a, b| a.norm_key.len().cmp(&b.norm_key.len()).then_with(|| a.norm_key.cmp(&b.norm_key)));
    let mut accepted_dirs: Vec<String> = Vec::new();
    let mut rows: Vec<CleanupCandidateRow> = Vec::with_capacity(raw_rows.len());
    for row in raw_rows {
        let covered_by_parent = accepted_dirs
            .iter()
            .any(|parent| is_descendant_of(&row.norm_key, parent));
        if covered_by_parent {
            continue;
        }
        if row.is_dir {
            accepted_dirs.push(row.norm_key.clone());
        }
        rows.push(row);
    }

    rows.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then_with(|| a.path.cmp(&b.path)));

    let total_candidates = rows.len();
    let total_bytes: u64 = rows.iter().map(|r| r.size_bytes).sum();
    let page_items: Vec<Value> = rows
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|r| {
            json!({
                "path": r.path,
                "name": r.name,
                "is_dir": r.is_dir,
                "size_bytes": r.size_bytes,
                "size_human": format_bytes(r.size_bytes),
                "file_count": r.file_count,
                "modified_at": format_timestamp(r.modified_timestamp),
                "age_days": r.age_days,
                "category_id": r.category_id,
                "category_label": r.category_label,
                "owner_label": r.owner_label,
                "risk_level": r.risk_level,
                "risk_label": r.risk_label,
                "allowed_by_default": r.allowed_by_default,
                "is_standard_cleanup_candidate": r.is_standard_cleanup,
                "reason": r.reason,
                "cleanability_hint": r.cleanability_hint,
                "source_layer": r.source_layer
            })
        })
        .collect();
    let has_more = offset.saturating_add(page_items.len()) < total_candidates;

    let summary = format!(
        "共发现 {} 处已过安全守卫且去重的清理候选（预计可核对释放 {}，已前置过滤 {} 处硬拦截禁区），当前返回第 {}～{} 条。本工具严格只读，未删除任何文件。",
        total_candidates,
        format_bytes(total_bytes),
        skipped_forbidden_count,
        if page_items.is_empty() { 0 } else { offset + 1 },
        offset + page_items.len()
    );

    ToolCallResult::success(
        summary,
        json!({
            "total_candidates": total_candidates,
            "total_bytes": total_bytes,
            "total_human": format_bytes(total_bytes),
            "skipped_forbidden_count": skipped_forbidden_count,
            "offset": offset,
            "limit": limit,
            "has_more": has_more,
            "items": page_items
        }),
    )
}

fn category_matches(
    cat: NonAppCategory,
    filter: Option<NonAppCategory>,
    include_all_non_app: bool,
) -> bool {
    if let Some(target) = filter {
        return cat == target;
    }
    if include_all_non_app {
        return true;
    }
    cat.is_cleanup_candidate()
}

fn find_app<'a>(
    report: &'a ScanReport,
    app_id: Option<&str>,
    app_name: Option<&str>,
) -> Option<&'a AppRecord> {
    if let Some(id) = app_id {
        if let Some(exact) = report.app_by_id(id) {
            return Some(exact);
        }
        let id_low = id.to_ascii_lowercase();
        if let Some(ci) = report
            .apps
            .iter()
            .find(|a| a.id.to_ascii_lowercase() == id_low)
        {
            return Some(ci);
        }
    }
    if let Some(name) = app_name {
        let name_low = name.to_ascii_lowercase();
        if let Some(exact) = report
            .apps
            .iter()
            .find(|a| a.name.to_ascii_lowercase() == name_low)
        {
            return Some(exact);
        }
        if let Some(contains) = report
            .apps
            .iter()
            .find(|a| a.name.to_ascii_lowercase().contains(&name_low))
        {
            return Some(contains);
        }
    }
    None
}

pub fn parse_function_category(raw: &str) -> Option<FunctionCategory> {
    let key = raw.trim().to_ascii_lowercase();
    FunctionCategory::ALL.iter().copied().find(|c| {
        c.id() == key
            || c.label().to_ascii_lowercase() == key
            || c.short_label().to_ascii_lowercase() == key
    })
}

pub fn parse_non_app_category(raw: &str) -> Option<NonAppCategory> {
    let key = raw.trim().to_ascii_lowercase();
    NonAppCategory::ALL.iter().copied().find(|c| {
        c.id() == key
            || c.label().to_ascii_lowercase() == key
            || c.short_label().to_ascii_lowercase() == key
    })
}

fn parse_install_source(raw: &str) -> Option<InstallSource> {
    let key = raw.trim().to_ascii_lowercase();
    let all = [
        ("registry_system", InstallSource::RegistrySystem),
        ("registry_user", InstallSource::RegistryUser),
        ("store_package", InstallSource::StorePackage),
        ("portable", InstallSource::Portable),
        ("downloaded_installer", InstallSource::DownloadedInstaller),
        ("package_manager", InstallSource::PackageManager),
        ("git_cloned", InstallSource::GitCloned),
    ];
    all.into_iter()
        .find(|(id, src)| *id == key || src.label().to_ascii_lowercase() == key)
        .map(|(_, src)| src)
}

fn serialize_app_summary(app: &AppRecord) -> Value {
    json!({
        "id": app.id,
        "name": app.name,
        "version": app.version,
        "publisher": app.publisher,
        "install_source": app.install_source,
        "install_source_label": app.install_source.label(),
        "function_category": app.function_category.id(),
        "function_category_label": app.function_category.label(),
        "function_overridden": app.function_overridden,
        "install_location": app.install_location,
        "attributed_bytes": app.attributed_bytes,
        "display_bytes": app.display_bytes(),
        "display_human": format_bytes(app.display_bytes()),
        "attributed_unit_count": app.attributed_unit_ids.len(),
        "attributed_file_count": app.attributed_file_count
    })
}

fn serialize_unit_summary(unit: &FileUnit) -> Value {
    let (owner_kind, owner_label, owner_detail) = match &unit.ownership {
        FileOwnership::Attributed {
            app_id,
            app_name,
            role,
            confidence,
            source,
            evidence,
            ..
        } => (
            "attributed",
            format!("{app_name} · {}", role.label()),
            json!({
                "app_id": app_id,
                "app_name": app_name,
                "role": role,
                "role_label": role.label(),
                "confidence": confidence,
                "source": source,
                "source_label": source.label(),
                "evidence": evidence
            }),
        ),
        FileOwnership::NonApp {
            category,
            confidence,
            reason,
            associated_app,
        } => (
            "non_app",
            format!("非应用 · {}", category.label()),
            json!({
                "category_id": category.id(),
                "category_label": category.label(),
                "confidence": confidence,
                "reason": reason,
                "associated_app": associated_app,
                "cleanability_hint": category.cleanability_hint()
            }),
        ),
    };

    json!({
        "path": unit.path,
        "name": unit.name,
        "is_dir": unit.is_dir,
        "root_label": unit.root_label,
        "size_bytes": unit.size_bytes,
        "size_human": format_bytes(unit.size_bytes),
        "file_count": unit.file_count,
        "modified_at": format_timestamp(unit.modified_timestamp),
        "owner_kind": owner_kind,
        "owner_label": owner_label,
        "ownership": owner_detail
    })
}


fn handle_browse_disk_tree(session: &mut McpSession, args: &Value) -> ToolCallResult {
    if let Err(err_res) = ensure_report_or_guide(session, false) {
        return err_res;
    }

    let report = session.report().expect("verified above");
    if report.volume_graphs.is_empty() {
        return ToolCallResult::business_error(
            "当前扫描会话尚未包含全盘目录树索引。请调用 winatlas_scan 并传入 drives（例如 [\"D:\\\\\"]）完成全盘索引后再浏览目录树。",
            json!({
                "code": "VOLUME_TREE_NOT_INDEXED",
                "suggested_tool": "winatlas_scan"
            }),
        );
    }

    let path_opt = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let Some(target_path) = path_opt else {
        let volumes: Vec<Value> = report
            .volume_graphs
            .iter()
            .map(|g| {
                json!({
                    "root_path": g.tree.root_path,
                    "total_nodes": g.tree.len(),
                    "scanned_bytes": g.conservation.scanned_total_bytes,
                    "scanned_human": format_bytes(g.conservation.scanned_total_bytes),
                    "attributed_bytes": g.conservation.attributed_bytes,
                    "non_app_bytes": g.conservation.non_app_bytes,
                    "access_denied_bytes": g.conservation.access_denied_bytes,
                    "conservation_exact": g.conservation.is_exact()
                })
            })
            .collect();
        return ToolCallResult::success(
            format!("当前已加载 {} 个全盘索引卷，请传入具体路径进一步钻取。", volumes.len()),
            json!({ "volumes": volumes }),
        );
    };

    let Some((graph, node_id)) = locate_node_across_volumes(&report.volume_graphs, target_path)
    else {
        let roots: Vec<&str> = report
            .volume_graphs
            .iter()
            .map(|g| g.tree.root_path.as_str())
            .collect();
        return ToolCallResult::business_error(
            format!(
                "在已索引的全盘目录树中未找到路径：{target_path}。当前已索引根：{:?}",
                roots
            ),
            json!({
                "code": "PATH_NOT_FOUND_IN_TREE",
                "indexed_roots": roots
            }),
        );
    };

    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, MAX_PAGE_LIMIT))
        .unwrap_or(30);

    let node = graph.tree.node(node_id).expect("valid node_id");
    let parent_total = node.subtree_size.max(1);
    let children_ids = graph.tree.children_sorted_by_size(node_id);
    let total_children = children_ids.len();

    let children_page: Vec<Value> = children_ids
        .into_iter()
        .skip(offset)
        .take(limit)
        .filter_map(|cid| {
            let child = graph.tree.node(cid)?;
            let share_pct = (child.subtree_size as f64 / parent_total as f64 * 1000.0).round() / 10.0;
            let boundary = graph.boundary_of(cid);
            let is_container = matches!(boundary, Some(DirectoryBoundaryKind::MultiAppContainer));
            Some(json!({
                "name": graph.tree.node_name(cid),
                "path": graph.tree.full_path(cid),
                "is_dir": child.is_dir(),
                "size_bytes": child.subtree_size,
                "size_human": format_bytes(child.subtree_size),
                "share_of_parent_percent": share_pct,
                "file_count": if child.is_dir() { child.subtree_files } else { 1 },
                "dir_count": child.subtree_dirs,
                "modified_at": format_timestamp((child.modified_unix > 0).then_some(child.modified_unix)),
                "is_access_denied": child.is_access_denied(),
                "is_reparse_skipped": child.is_reparse_skipped(),
                "boundary_label": boundary.map(|b| b.label()),
                "is_multi_app_container": is_container,
                "fingerprint": graph.fingerprint_of(cid).map(|f| f.label()),
                "ownership": serialize_decision(graph.decision_of(cid))
            }))
        })
        .collect();
    let has_more = offset.saturating_add(children_page.len()) < total_children;

    let current_path = graph.tree.full_path(node_id);
    let current_boundary = graph.boundary_of(node_id);
    let summary = format!(
        "目录树节点「{}」共 {}（含 {} 个文件 / {} 个子目录，直接子项 {} 个，当前展示第 {}～{} 项）。",
        current_path,
        format_bytes(node.subtree_size),
        node.subtree_files,
        node.subtree_dirs,
        total_children,
        if children_page.is_empty() { 0 } else { offset + 1 },
        offset + children_page.len()
    );

    ToolCallResult::success(
        summary,
        json!({
            "node": {
                "name": graph.tree.node_name(node_id),
                "path": current_path,
                "volume_root": graph.tree.root_path,
                "is_dir": node.is_dir(),
                "size_bytes": node.subtree_size,
                "size_human": format_bytes(node.subtree_size),
                "file_count": if node.is_dir() { node.subtree_files } else { 1 },
                "dir_count": node.subtree_dirs,
                "modified_at": format_timestamp((node.modified_unix > 0).then_some(node.modified_unix)),
                "boundary_label": current_boundary.map(|b| b.label()),
                "is_multi_app_container": matches!(current_boundary, Some(DirectoryBoundaryKind::MultiAppContainer)),
                "fingerprint": graph.fingerprint_of(node_id).map(|f| f.label()),
                "ownership": serialize_decision(graph.decision_of(node_id))
            },
            "total_children": total_children,
            "offset": offset,
            "limit": limit,
            "has_more": has_more,
            "children": children_page
        }),
    )
}

fn handle_search_files(session: &mut McpSession, args: &Value) -> ToolCallResult {
    if let Err(err_res) = ensure_report_or_guide(session, false) {
        return err_res;
    }

    let query = args
        .get("query")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let drive_filter = args
        .get("drive")
        .and_then(Value::as_str)
        .and_then(normalize_drive_prefix_filter);
    let only_files = args
        .get("only_files")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let only_dirs = args
        .get("only_dirs")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let include_recycle_bin = args
        .get("include_recycle_bin")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let min_size_bytes = args
        .get("min_size_mb")
        .and_then(Value::as_f64)
        .map(|mb| (mb.max(0.0) * 1024.0 * 1024.0) as u64)
        .unwrap_or(0);
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, MAX_PAGE_LIMIT))
        .unwrap_or(30);

    let report = session.report().expect("verified above");
    let mut items: Vec<Value> = Vec::new();
    let mut source_layer = "volume_tree";

    if !report.volume_graphs.is_empty() {
        let search_opts = VolumeSearchOptions {
            only_files,
            only_dirs,
            min_size_bytes,
            drive_prefix: drive_filter.clone(),
            include_recycle_bin,
        };
        // 过滤条件已下沉至有界小顶堆之前，全树无漏检
        let hits = search_all_volumes_filtered(&report.volume_graphs, query, &search_opts, limit);
        for hit in hits {
            items.push(json!({
                "name": hit.name,
                "path": hit.full_path,
                "volume_root": hit.volume_root,
                "is_dir": hit.is_dir,
                "size_bytes": hit.size_bytes,
                "size_human": format_bytes(hit.size_bytes),
                "owner_label": hit.owner_label,
                "confidence": hit.confidence
            }));
        }
    } else {
        // 降级搜索常规扫描单元
        source_layer = "file_unit_fallback";
        let q_low = query.to_ascii_lowercase();
        let mut matched: Vec<&FileUnit> = report
            .file_units
            .iter()
            .filter(|u| {
                if only_files && u.is_dir {
                    return false;
                }
                if only_dirs && !u.is_dir {
                    return false;
                }
                if u.size_bytes < min_size_bytes {
                    return false;
                }
                if let Some(ref drv) = drive_filter
                    && !normalize_path_key(&u.path).starts_with(drv)
                {
                    return false;
                }
                if q_low.is_empty() {
                    return true;
                }
                u.name.to_ascii_lowercase().contains(&q_low)
                    || u.path.to_ascii_lowercase().contains(&q_low)
            })
            .collect();
        matched.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then_with(|| a.path.cmp(&b.path)));
        for u in matched.into_iter().take(limit) {
            items.push(serialize_unit_summary(u));
        }
    }

    let summary = if query.is_empty() {
        format!(
            "Top 大体积{}排行（{}）共返回 {} 条结果（数据源：{}）。",
            if only_files {
                "文件"
            } else if only_dirs {
                "目录"
            } else {
                "文件/目录"
            },
            drive_filter.as_deref().unwrap_or("全部已索引盘符"),
            items.len(),
            if source_layer == "volume_tree" {
                "全盘目录树索引"
            } else {
                "常规扫描单元"
            }
        )
    } else {
        format!(
            "关键词「{}」先过滤后检索共命中 {} 条结果（数据源：{}）。",
            query,
            items.len(),
            if source_layer == "volume_tree" {
                "全盘目录树索引"
            } else {
                "常规扫描单元（尚未全盘索引）"
            }
        )
    };

    ToolCallResult::success(
        summary,
        json!({
            "query": query,
            "drive": drive_filter,
            "source_layer": source_layer,
            "count": items.len(),
            "items": items
        }),
    )
}

fn handle_find_dev_and_duplicate_bloat(session: &mut McpSession, args: &Value) -> ToolCallResult {
    if let Err(err_res) = ensure_report_or_guide(session, false) {
        return err_res;
    }

    let report = session.report().expect("verified above");
    if report.volume_graphs.is_empty() {
        return ToolCallResult::business_error(
            "开发构建缓存、跨盘重复大文件与回收站专项侦察需要全盘目录树索引。请先调用 winatlas_scan 并传入 drives（如 [\"C:\\\\\", \"D:\\\\\"]）。",
            json!({
                "code": "VOLUME_TREE_NOT_INDEXED",
                "suggested_tool": "winatlas_scan"
            }),
        );
    }

    let drive_filter = args
        .get("drive")
        .and_then(Value::as_str)
        .and_then(normalize_drive_prefix_filter);
    let dev_cache_min_bytes = args
        .get("dev_cache_min_mb")
        .and_then(Value::as_f64)
        .map(|mb| (mb.max(1.0) * 1024.0 * 1024.0) as u64)
        .unwrap_or(50 * 1024 * 1024);
    let dormant_days = args
        .get("dormant_days")
        .and_then(Value::as_i64)
        .map(|d| d.max(1))
        .unwrap_or(30);
    let duplicate_min_bytes = args
        .get("duplicate_min_mb")
        .and_then(Value::as_f64)
        .map(|mb| (mb.max(1.0) * 1024.0 * 1024.0) as u64)
        .unwrap_or(50 * 1024 * 1024);
    let archive_min_bytes = args
        .get("archive_min_mb")
        .and_then(Value::as_f64)
        .map(|mb| (mb.max(1.0) * 1024.0 * 1024.0) as u64)
        .unwrap_or(50 * 1024 * 1024);
    let include_duplicates = args
        .get("include_duplicates")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let limit_per_section = args
        .get("limit_per_section")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, MAX_PAGE_LIMIT))
        .unwrap_or(20);

    let target_graphs: Vec<VolumeAttributionGraph> = if let Some(ref drv) = drive_filter {
        report
            .volume_graphs
            .iter()
            .filter(|g| normalize_path_key(&g.tree.root_path).starts_with(drv))
            .cloned()
            .collect()
    } else {
        report.volume_graphs.clone()
    };

    if target_graphs.is_empty() {
        return ToolCallResult::business_error(
            format!("未找到匹配盘符 {:?} 的已索引目录树。", drive_filter),
            json!({ "code": "DRIVE_NOT_INDEXED" }),
        );
    }

    let diag = run_bloat_diagnostics(
        &target_graphs,
        BloatDiagnosticOptions {
            dev_cache_min_bytes,
            dormant_days,
            duplicate_min_bytes,
            archive_min_bytes,
            health_tip_min_bytes: 500 * 1024 * 1024,
            limit_per_section,
            include_duplicate_hash: include_duplicates,
            now_unix: Utc::now().timestamp(),
        },
    );

    let summary = format!(
        "专项只读侦察完成：开发构建与转储 {} 项（合计 {}，其中沉睡项目 {}）；重复大文件 {} 组（可去重释放 {}）；已解压待核对压缩包 {} 组（合计 {}）；系统回收站合计 {}（{} 个文件）；系统保留核心文件 {}；应用内安全清理健康提示 {} 条。",
        diag.dev_caches.len(),
        format_bytes(diag.dev_cache_total_bytes),
        format_bytes(diag.dormant_dev_cache_bytes),
        diag.duplicate_groups.len(),
        format_bytes(diag.duplicate_reclaimable_bytes),
        diag.extracted_archive_candidates.len(),
        format_bytes(diag.extracted_archive_total_bytes),
        format_bytes(diag.recycle_bin_total_bytes),
        diag.recycle_bin_total_files,
        format_bytes(diag.system_reserved_total_bytes),
        diag.app_health_tips.len()
    );

    ToolCallResult::success(
        summary,
        json!({
            "drive_filter": drive_filter,
            "summary_totals": {
                "dev_cache_total_bytes": diag.dev_cache_total_bytes,
                "dev_cache_total_human": format_bytes(diag.dev_cache_total_bytes),
                "dormant_dev_cache_bytes": diag.dormant_dev_cache_bytes,
                "dormant_dev_cache_human": format_bytes(diag.dormant_dev_cache_bytes),
                "duplicate_reclaimable_bytes": diag.duplicate_reclaimable_bytes,
                "duplicate_reclaimable_human": format_bytes(diag.duplicate_reclaimable_bytes),
                "extracted_archive_total_bytes": diag.extracted_archive_total_bytes,
                "extracted_archive_total_human": format_bytes(diag.extracted_archive_total_bytes),
                "recycle_bin_total_bytes": diag.recycle_bin_total_bytes,
                "recycle_bin_total_human": format_bytes(diag.recycle_bin_total_bytes),
                "recycle_bin_total_files": diag.recycle_bin_total_files,
                "system_reserved_total_bytes": diag.system_reserved_total_bytes,
                "system_reserved_total_human": format_bytes(diag.system_reserved_total_bytes)
            },
            "dev_caches": diag.dev_caches,
            "duplicate_groups": diag.duplicate_groups,
            "split_archive_groups": diag.split_archive_groups,
            "extracted_archive_candidates": diag.extracted_archive_candidates,
            "recycle_bins": diag.recycle_bins,
            "system_reserved_files": diag.system_reserved_files,
            "app_health_tips": diag.app_health_tips
        }),
    )
}

fn handle_explain_path(session: &mut McpSession, args: &Value) -> ToolCallResult {
    if let Err(err_res) = ensure_report_or_guide(session, false) {
        return err_res;
    }

    let target_path = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if target_path.is_empty() {
        return ToolCallResult::business_error(
            "path 不能为空。",
            json!({ "code": "EMPTY_PATH" }),
        );
    }

    let report = session.report().expect("verified above");

    // 1. 优先在已加载全盘目录树中精确命中节点，提取完整双向交汇证据链
    if let Some((graph, node_id)) = locate_node_across_volumes(&report.volume_graphs, target_path) {
        let node = graph.tree.node(node_id).expect("valid node_id");
        let full_path = graph.tree.full_path(node_id);
        let chain = graph.explain_node_chain(node_id);
        let boundary = graph.boundary_of(node_id);
        let fingerprint = graph.fingerprint_of(node_id);
        let ownership = serialize_decision(graph.decision_of(node_id));

        let summary = format!(
            "路径「{}」归属反查完成：{}",
            full_path,
            graph
                .decision_of(node_id)
                .map(AttributionDecision::label)
                .unwrap_or("未知")
        );

        return ToolCallResult::success(
            summary,
            json!({
                "found": true,
                "source_layer": "volume_tree",
                "path": full_path,
                "volume_root": graph.tree.root_path,
                "is_dir": node.is_dir(),
                "size_bytes": node.subtree_size,
                "size_human": format_bytes(node.subtree_size),
                "modified_at": format_timestamp((node.modified_unix > 0).then_some(node.modified_unix)),
                "boundary_label": boundary.map(|b| b.label()),
                "is_multi_app_container": matches!(boundary, Some(DirectoryBoundaryKind::MultiAppContainer)),
                "fingerprint": fingerprint.map(|f| f.label()),
                "ownership": ownership,
                "evidence_chain": chain
            }),
        );
    }

    // 2. 回退匹配常规扫描单元（支持精确匹配或匹配最近父级目录单元）
    let target_key = normalize_path_key(target_path);
    let matched_unit = report
        .file_units
        .iter()
        .filter(|u| {
            let uk = normalize_path_key(&u.path);
            target_key == uk || target_key.starts_with(&format!("{uk}\\"))
        })
        .max_by_key(|u| u.path.len());

    if let Some(unit) = matched_unit {
        let mut chain = vec![
            format!("查询路径：{target_path}"),
            format!("命中扫描单元：{}（来源 {}）", unit.path, unit.root_label),
        ];
        match &unit.ownership {
            FileOwnership::Attributed {
                app_name,
                function_category,
                role,
                confidence,
                source,
                evidence,
                ..
            } => {
                chain.push(format!(
                    "归属结论：{} · {}（{}，置信度 {}%）",
                    app_name,
                    function_category.label(),
                    role.label(),
                    confidence
                ));
                chain.push(format!("判定来源：{} — {}", source.label(), evidence));
            }
            FileOwnership::NonApp {
                category,
                confidence,
                reason,
                associated_app,
            } => {
                chain.push(format!(
                    "归属结论：非应用 · {}（置信度 {}%）",
                    category.label(),
                    confidence
                ));
                chain.push(format!("判定依据：{reason}"));
                if let Some(open_with) = associated_app {
                    chain.push(format!(
                        "常用打开软件：{open_with}（仅标注，不计入该软件本体占用）"
                    ));
                }
            }
        }
        return ToolCallResult::success(
            format!("路径「{target_path}」已在常规扫描单元中匹配到归属信息。"),
            json!({
                "found": true,
                "source_layer": "file_unit",
                "matched_unit": serialize_unit_summary(unit),
                "evidence_chain": chain
            }),
        );
    }

    ToolCallResult::business_error(
        format!(
            "当前扫描会话中未找到路径「{target_path}」的归属记录。若该路径位于尚未全盘索引的盘符，请先调用 winatlas_scan 指定对应盘符。"
        ),
        json!({
            "code": "PATH_NOT_IN_SESSION",
            "path": target_path
        }),
    )
}

fn handle_git_history_and_diff(session: &mut McpSession, args: &Value) -> ToolCallResult {
    let commit_limit = args
        .get("commit_limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, 50))
        .unwrap_or(15);

    let commits = session.list_commits_readonly(commit_limit);
    let has_uncommitted = session.has_uncommitted_changes_readonly();
    let latest_snapshot = session.load_latest_snapshot_readonly();

    let diff_value = match session.report() {
        Some(report) => {
            let diff = session.compute_diff_against_latest_readonly(report);
            json!({
                "available": diff.baseline_created_at.is_some(),
                "baseline_created_at": diff.baseline_created_at,
                "added_apps": diff.added_apps,
                "removed_apps": diff.removed_apps,
                "recategorized_apps": diff.recategorized_apps.iter().map(|(name, old, new)| json!({
                    "app_name": name,
                    "from": old.label(),
                    "to": new.label()
                })).collect::<Vec<_>>(),
                "attributed_bytes_delta": diff.attributed_bytes_delta,
                "attributed_bytes_delta_human": format_signed_bytes(diff.attributed_bytes_delta),
                "non_app_bytes_delta": diff.non_app_bytes_delta,
                "non_app_bytes_delta_human": format_signed_bytes(diff.non_app_bytes_delta),
                "cleanup_bytes_delta": diff.cleanup_bytes_delta,
                "cleanup_bytes_delta_human": format_signed_bytes(diff.cleanup_bytes_delta),
                "new_large_units": diff.new_large_units,
                "added_orphans": diff.added_orphans,
                "removed_orphans": diff.removed_orphans
            })
        }
        None => json!({
            "available": false,
            "hint": "当前会话尚未扫描，无法计算与最新快照的增量差异；可先调用 winatlas_scan。"
        }),
    };

    let summary = format!(
        "清册 Git 仓库共读取到 {} 条近期提交，存在未提交变更：{}，存在历史基线快照：{}。",
        commits.len(),
        if has_uncommitted { "是" } else { "否" },
        if latest_snapshot.is_some() { "是" } else { "否" }
    );

    ToolCallResult::success(
        summary,
        json!({
            "catalog_dir": session.catalog_dir().to_string_lossy(),
            "has_uncommitted_changes": has_uncommitted,
            "latest_snapshot_created_at": latest_snapshot.as_ref().map(|s| s.created_at.clone()),
            "commits": commits,
            "diff_against_latest": diff_value
        }),
    )
}

fn estimate_scan_progress_percent(snap: &ScanProgressSnapshot, prev: u64) -> u64 {
    let base = match snap.stage {
        ScanStage::DiscoveringAnchors => 12,
        ScanStage::IndexingVolumes => {
            // 随已扫文件数平滑推进在 20% ~ 80% 之间
            let bump = (snap.scanned_files / 25_000).min(60);
            20 + bump
        }
        ScanStage::ConvergingOwnership => 88,
        ScanStage::Completed => 100,
    };
    base.max(prev).min(99)
}

fn format_progress_message(snap: &ScanProgressSnapshot) -> String {
    let secs = snap.elapsed_ms as f64 / 1000.0;
    if snap.scanned_files > 0 {
        format!(
            "{}（{}，已索引 {} 文件 / {}，耗时 {:.1}s）",
            snap.stage.label(),
            snap.current_target,
            snap.scanned_files,
            format_bytes(snap.scanned_bytes),
            secs
        )
    } else {
        format!("{}（{}，耗时 {:.1}s）", snap.stage.label(), snap.current_target, secs)
    }
}

fn locate_node_across_volumes<'a>(
    graphs: &'a [VolumeAttributionGraph],
    path: &str,
) -> Option<(&'a VolumeAttributionGraph, u32)> {
    for graph in graphs {
        if let Some(node_id) = graph.tree.find_node_by_path(path) {
            return Some((graph, node_id));
        }
    }
    None
}

fn serialize_decision(dec: Option<&AttributionDecision>) -> Value {
    match dec {
        Some(AttributionDecision::Attributed {
            app_id,
            app_name,
            function_category,
            role,
            confidence,
            source,
            evidence,
        }) => json!({
            "kind": "attributed",
            "app_id": app_id,
            "app_name": app_name,
            "function_category": function_category.id(),
            "function_category_label": function_category.label(),
            "role": role,
            "role_label": role.label(),
            "confidence": confidence,
            "source": source,
            "source_label": source.label(),
            "evidence": evidence
        }),
        Some(AttributionDecision::NonApp {
            category,
            confidence,
            reason,
            associated_app,
        }) => json!({
            "kind": "non_app",
            "category_id": category.id(),
            "category_label": category.label(),
            "confidence": confidence,
            "reason": reason,
            "associated_app": associated_app,
            "cleanability_hint": category.cleanability_hint()
        }),
        Some(AttributionDecision::AccessDenied { reason }) => json!({
            "kind": "access_denied",
            "reason": reason
        }),
        Some(AttributionDecision::RecycleBin { reason }) => json!({
            "kind": "recycle_bin",
            "reason": reason
        }),
        None => json!({
            "kind": "unknown"
        }),
    }
}
