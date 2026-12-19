//! MCP 只读空间分析工具集（6.1.2 & 6.1.3）。
//!
//! 严格遵守零写入原则：本模块内任何工具均不修改 `config.toml`、`rules.toml`、
//! Git 仓库或用户磁盘上的任何文件。

use std::collections::HashSet;

use chrono::Utc;
use serde_json::{Value, json};

use crate::classifier::convergence::AttributionDecision;
use crate::format::{format_bytes, format_timestamp, normalize_path_key};
use crate::fs_tree::{
    cache_path_for_root, list_local_fixed_drives, probe_fast_channels,
};
use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::mcp::session::McpSession;
use crate::model::{
    AppRecord, FileOwnership, FileUnit, FunctionCategory, InstallSource, NonAppCategory,
    ScanReport,
};
use crate::scanner::run_full_scan;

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
            description: "筛查孤立软件残留、过期安装包与镜像、临时与着色器缓存，或按最小体积（MB）与未修改天数检索大体积陈旧文件/目录，每条附带归属与安全清理提示（本工具只读，不删除任何文件）。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "category": {
                        "type": "string",
                        "description": "可选：限定非应用分类（如 orphaned_app_residue/installers_and_images/temp_and_cache 或中文名）；不传时默认覆盖三大清理候选分类。"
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
    ]
}

/// 分发调用只读分析工具；若工具名不属于本模块则返回 `None`
pub fn dispatch_readonly_tool(
    session: &mut McpSession,
    name: &str,
    args: &Value,
) -> Option<ToolCallResult> {
    match name {
        "winatlas_get_drives_and_status" => Some(handle_get_drives_and_status(session)),
        "winatlas_scan" => Some(handle_scan(session, args)),
        "winatlas_space_overview" => Some(handle_space_overview(session, args)),
        "winatlas_list_apps" => Some(handle_list_apps(session, args)),
        "winatlas_get_app_detail" => Some(handle_get_app_detail(session, args)),
        "winatlas_find_cleanup_candidates" => Some(handle_find_cleanup_candidates(session, args)),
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

fn handle_scan(session: &mut McpSession, args: &Value) -> ToolCallResult {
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
    let report = run_full_scan(&cfg, &rules);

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

    let summary = format!(
        "空间总览（扫描于 {}）：总计 {}（已归属应用 {} / {} 个应用，非应用文件 {}，建议核对清理 {}）。",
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
            "total_attributed_units": total_units,
            "attributed_units": unit_items
        }),
    )
}

#[derive(Debug, Clone)]
struct CleanupCandidateRow {
    path: String,
    name: String,
    is_dir: bool,
    size_bytes: u64,
    file_count: u64,
    modified_timestamp: Option<i64>,
    age_days: Option<i64>,
    category: NonAppCategory,
    reason: String,
    source_layer: &'static str,
}

fn handle_find_cleanup_candidates(session: &mut McpSession, args: &Value) -> ToolCallResult {
    if let Err(err_res) = ensure_report_or_guide(session, false) {
        return err_res;
    }

    let category_filter = match args.get("category").and_then(Value::as_str) {
        Some(raw) if !raw.trim().is_empty() => match parse_non_app_category(raw) {
            Some(cat) => Some(cat),
            None => {
                return ToolCallResult::business_error(
                    format!("无法识别的非应用分类：{raw}"),
                    json!({
                        "code": "INVALID_NON_APP_CATEGORY",
                        "valid_values": NonAppCategory::ALL.iter().map(|c| json!({
                            "id": c.id(),
                            "label": c.label()
                        })).collect::<Vec<_>>()
                    }),
                );
            }
        },
        _ => None,
    };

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
    let mut rows: Vec<CleanupCandidateRow> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    // 1. 收集常规扫描单元中的非应用候选
    for unit in &report.file_units {
        let FileOwnership::NonApp {
            category, reason, ..
        } = &unit.ownership
        else {
            continue;
        };
        if !category_matches(*category, category_filter, include_all_non_app) {
            continue;
        }
        if unit.size_bytes < min_size_bytes {
            continue;
        }
        let age_days = unit
            .modified_timestamp
            .map(|ts| ((now_ts - ts).max(0)) / 86_400);
        if let Some(min_days) = older_than_days {
            match age_days {
                Some(days) if days >= min_days => {}
                _ => continue,
            }
        }
        if seen_keys.insert(normalize_path_key(&unit.path)) {
            rows.push(CleanupCandidateRow {
                path: unit.path.clone(),
                name: unit.name.clone(),
                is_dir: unit.is_dir,
                size_bytes: unit.size_bytes,
                file_count: unit.file_count,
                modified_timestamp: unit.modified_timestamp,
                age_days,
                category: *category,
                reason: reason.clone(),
                source_layer: "file_unit",
            });
        }
    }

    // 2. 若已加载全盘目录树，补充大体积或符合条件的非应用顶层边界/单文件节点
    let min_volume_bytes = min_size_bytes.max(1024 * 1024); // 全盘树默认至少 1 MB 避免淹没在零碎小文件里
    for graph in &report.volume_graphs {
        for idx in 1..graph.tree.len() {
            let node_id = idx as u32;
            let Some(node) = graph.tree.node(node_id) else {
                continue;
            };
            if node.subtree_size < min_volume_bytes {
                continue;
            }
            let Some(AttributionDecision::NonApp {
                category, reason, ..
            }) = graph.decision_of(node_id)
            else {
                continue;
            };
            if !category_matches(*category, category_filter, include_all_non_app) {
                continue;
            }
            // 为避免父子目录重复上榜：仅收录文件节点，或者父节点不具备相同非应用分类的目录根
            if node.is_dir() {
                let parent_same = node.parent != crate::fs_tree::NO_NODE
                    && matches!(
                        graph.decision_of(node.parent),
                        Some(AttributionDecision::NonApp { category: pc, .. }) if pc == category
                    );
                if parent_same {
                    continue;
                }
            }
            let modified_ts = (node.modified_unix > 0).then_some(node.modified_unix);
            let age_days = modified_ts.map(|ts| ((now_ts - ts).max(0)) / 86_400);
            if let Some(min_days) = older_than_days {
                match age_days {
                    Some(days) if days >= min_days => {}
                    _ => continue,
                }
            }
            let full_path = graph.tree.full_path(node_id);
            if seen_keys.insert(normalize_path_key(&full_path)) {
                rows.push(CleanupCandidateRow {
                    path: full_path,
                    name: graph.tree.node_name(node_id).to_string(),
                    is_dir: node.is_dir(),
                    size_bytes: node.subtree_size,
                    file_count: if node.is_dir() {
                        node.subtree_files as u64
                    } else {
                        1
                    },
                    modified_timestamp: modified_ts,
                    age_days,
                    category: *category,
                    reason: reason.clone(),
                    source_layer: "volume_tree",
                });
            }
        }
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
                "category_id": r.category.id(),
                "category_label": r.category.label(),
                "is_standard_cleanup_candidate": r.category.is_cleanup_candidate(),
                "reason": r.reason,
                "cleanability_hint": r.category.cleanability_hint(),
                "source_layer": r.source_layer
            })
        })
        .collect();
    let has_more = offset.saturating_add(page_items.len()) < total_candidates;

    let summary = format!(
        "共发现 {} 处符合条件的清理候选项（合计 {}），当前返回第 {}～{} 条。本工具严格只读，未删除任何文件。",
        total_candidates,
        format_bytes(total_bytes),
        if page_items.is_empty() { 0 } else { offset + 1 },
        offset + page_items.len()
    );

    ToolCallResult::success(
        summary,
        json!({
            "total_candidates": total_candidates,
            "total_bytes": total_bytes,
            "total_human": format_bytes(total_bytes),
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
