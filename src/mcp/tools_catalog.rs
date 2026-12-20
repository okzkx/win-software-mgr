//! MCP 清册软整理与 Git 快照工具集（6.2.1）。
//!
//! 所有写入严格限定在 WinAtlas 独立清册目录（`config.toml`、`rules.toml`、`snapshot.json`、`inventory-*.md`），
//! 绝不触碰用户其他磁盘文件，也绝不执行远程 `git push`。

use serde_json::{Value, json};

use crate::classifier::convergence::AttributionDecision;
use crate::format::{format_bytes, normalize_path_key};
use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::mcp::session::McpSession;
use crate::mcp::tools_readonly::{parse_function_category, parse_non_app_category};
use crate::model::{FileOwnership, FunctionCategory, NonAppCategory, ScanReport};

/// 返回全部清册软整理工具定义
pub fn catalog_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "winatlas_set_app_category".to_string(),
            description: "修改指定应用的功能领域分类和/或个人备注，保存到 rules.toml 并立即在内存中零读盘刷新汇总统计（绝不改动磁盘上的应用文件）。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "app_id": {
                        "type": "string",
                        "description": "必填：应用唯一 ID（可通过 winatlas_list_apps 获取）。"
                    },
                    "function_category": {
                        "type": "string",
                        "description": "可选：目标功能领域 ID 或中文名（如 development / 游戏与平台）；传 \"auto\" 或 \"reset\" 恢复自动分类。"
                    },
                    "note": {
                        "type": "string",
                        "description": "可选：更新应用个人备注；传空字符串 \"\" 表示清除备注。"
                    }
                },
                "required": ["app_id"],
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::catalog_write()),
        },
        ToolDefinition {
            name: "winatlas_set_path_rule".to_string(),
            description: "设置路径或文件后缀的手动归属规则：归属到指定应用、归入非应用分类、标记/取消「多应用容器目录」或恢复自动判定。保存 rules.toml 后立即零读盘重算内存归属图，不移动任何文件。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["assign_app", "assign_non_app", "mark_container", "unmark_container", "reset"],
                        "description": "必填：规则动作类型。"
                    },
                    "path": {
                        "type": "string",
                        "description": "目标目录或文件绝对路径（与 extension 二选一；container 操作必须传 path）。"
                    },
                    "extension": {
                        "type": "string",
                        "description": "可选：文件扩展名（如 unitypackage，不含点），仅支持 assign_non_app 或 reset。"
                    },
                    "app_id": {
                        "type": "string",
                        "description": "当 action 为 assign_app 时必填：目标应用 ID。"
                    },
                    "non_app_category": {
                        "type": "string",
                        "description": "当 action 为 assign_non_app 时必填：目标非应用分类 ID 或中文名。"
                    }
                },
                "required": ["action"],
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::catalog_write()),
        },
        ToolDefinition {
            name: "winatlas_update_scan_scope".to_string(),
            description: "增减或更新扫描范围配置（全盘索引盘符、自定义目录、排除路径以及缓存/加速通道开关），持久化到 config.toml。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "add_drives": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "可选：追加要勾选全盘扫描的盘符（如 [\"D:\\\\\"]）。"
                    },
                    "remove_drives": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "可选：取消勾选的全盘盘符。"
                    },
                    "set_drives": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "可选：直接覆盖全盘扫描盘符列表。"
                    },
                    "add_custom_directories": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "可选：追加自定义扫描目录。"
                    },
                    "remove_custom_directories": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "可选：移除自定义扫描目录。"
                    },
                    "add_excluded_paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "可选：追加全盘扫描排除目录。"
                    },
                    "remove_excluded_paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "可选：移除排除目录。"
                    },
                    "enable_index_cache": {
                        "type": "boolean",
                        "description": "可选：开关本地增量索引缓存。"
                    },
                    "prefer_fast_channel": {
                        "type": "boolean",
                        "description": "可选：开关优先使用 Everything/MFT 只读加速通道。"
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::catalog_write()),
        },
        ToolDefinition {
            name: "winatlas_commit_snapshot".to_string(),
            description: "将当前会话扫描结果、规则与配置保存并生成一次带中文说明的本地 Git 资产快照提交（仅操作应用独立本地 Git 清册，绝不推送到远端）。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "note": {
                        "type": "string",
                        "description": "可选：中文提交备注说明（如「完成 D 盘归属整理」）。"
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::catalog_write()),
        },
        ToolDefinition {
            name: "winatlas_export_report".to_string(),
            description: "将当前扫描报告导出为可读的 Markdown 盘点清单文件到 WinAtlas 清册目录，并返回导出文件路径。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::catalog_write()),
        },
    ]
}

/// 分发调用清册软整理工具；不属于本模块时返回 `None`
pub fn dispatch_catalog_tool(
    session: &mut McpSession,
    name: &str,
    args: &Value,
) -> Option<ToolCallResult> {
    match name {
        "winatlas_set_app_category" => Some(handle_set_app_category(session, args)),
        "winatlas_set_path_rule" => Some(handle_set_path_rule(session, args)),
        "winatlas_update_scan_scope" => Some(handle_update_scan_scope(session, args)),
        "winatlas_commit_snapshot" => Some(handle_commit_snapshot(session, args)),
        "winatlas_export_report" => Some(handle_export_report(session)),
        _ => None,
    }
}

fn handle_set_app_category(session: &mut McpSession, args: &Value) -> ToolCallResult {
    let app_id = args
        .get("app_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if app_id.is_empty() {
        return ToolCallResult::business_error(
            "app_id 不能为空。",
            json!({ "code": "MISSING_APP_ID" }),
        );
    }

    let fn_cat_raw = args.get("function_category").and_then(Value::as_str);
    let note_raw = args.get("note").and_then(Value::as_str);
    if fn_cat_raw.is_none() && note_raw.is_none() {
        return ToolCallResult::business_error(
            "请至少提供 function_category 或 note 之一。",
            json!({ "code": "NO_CHANGES_SPECIFIED" }),
        );
    }

    // 校验应用是否存在于当前报告（若会话已有报告）
    let prev_category_label = if let Some(report) = session.report() {
        let Some(app) = report.app_by_id(app_id) else {
            return ToolCallResult::business_error(
                format!("未在当前扫描报告中找到应用 ID「{app_id}」，请先调用 winatlas_list_apps 确认准确的 app_id。"),
                json!({ "code": "APP_NOT_FOUND", "app_id": app_id }),
            );
        };
        Some((app.name.clone(), app.function_category.label().to_string()))
    } else {
        None
    };

    // 先完整校验分类值再落盘，避免污染 rules.toml
    let parsed_cat_change: Option<Option<FunctionCategory>> = if let Some(raw) = fn_cat_raw {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("auto") || trimmed.eq_ignore_ascii_case("reset") {
            Some(None)
        } else {
            match parse_function_category(trimmed) {
                Some(cat) => Some(Some(cat)),
                None => {
                    return ToolCallResult::business_error(
                        format!("无法识别的功能领域「{trimmed}」，未修改配置。"),
                        json!({
                            "code": "INVALID_FUNCTION_CATEGORY",
                            "valid_values": FunctionCategory::ALL.iter().map(|c| json!({
                                "id": c.id(),
                                "label": c.label()
                            })).collect::<Vec<_>>()
                        }),
                    );
                }
            }
        }
    } else {
        None
    };

    if let Some(change) = parsed_cat_change {
        match change {
            Some(cat) => {
                session
                    .rules_mut()
                    .app_function_overrides
                    .insert(app_id.to_string(), cat);
            }
            None => {
                session.rules_mut().app_function_overrides.remove(app_id);
            }
        }
    }

    if let Some(note) = note_raw {
        let trimmed = note.trim();
        if trimmed.is_empty() {
            session.rules_mut().app_notes.remove(app_id);
        } else {
            session
                .rules_mut()
                .app_notes
                .insert(app_id.to_string(), trimmed.to_string());
        }
    }

    let recomputed = match session.persist_rules_and_recompute() {
        Ok(r) => r,
        Err(err) => {
            return ToolCallResult::business_error(
                format!("保存 rules.toml 失败：{err}"),
                json!({ "code": "PERSIST_RULES_FAILED" }),
            );
        }
    };

    let current_app_info = session.report().and_then(|r| r.app_by_id(app_id)).map(|a| {
        json!({
            "id": a.id,
            "name": a.name,
            "function_category": a.function_category.id(),
            "function_category_label": a.function_category.label(),
            "function_overridden": a.function_overridden
        })
    });

    let display_name = prev_category_label
        .as_ref()
        .map(|(n, _)| n.as_str())
        .unwrap_or(app_id);
    let summary = format!(
        "已更新应用「{}」的清册规则并写入 rules.toml（内存归属报告{}）。",
        display_name,
        if recomputed {
            "已零读盘即时刷新"
        } else {
            "尚未扫描，下次扫描自动生效"
        }
    );

    ToolCallResult::success(
        summary,
        json!({
            "app_id": app_id,
            "previous_category": prev_category_label.map(|(_, c)| c),
            "current_app": current_app_info,
            "note": session.rules().app_notes.get(app_id).cloned(),
            "recomputed_in_memory": recomputed,
            "rules_path": session.catalog_dir().join("rules.toml").to_string_lossy()
        }),
    )
}

fn handle_set_path_rule(session: &mut McpSession, args: &Value) -> ToolCallResult {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let path_opt = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let ext_opt = args
        .get("extension")
        .and_then(Value::as_str)
        .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    if path_opt.is_none() && ext_opt.is_none() {
        return ToolCallResult::business_error(
            "请提供 path 或 extension 参数。",
            json!({ "code": "MISSING_TARGET" }),
        );
    }

    // 处理扩展名规则
    if let Some(ext) = ext_opt {
        match action {
            "assign_non_app" => {
                let raw_cat = args
                    .get("non_app_category")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let Some(cat) = parse_non_app_category(raw_cat) else {
                    return ToolCallResult::business_error(
                        format!("无法识别的非应用分类「{raw_cat}」，未修改规则。"),
                        json!({
                            "code": "INVALID_NON_APP_CATEGORY",
                            "valid_values": NonAppCategory::ALL.iter().map(|c| json!({
                                "id": c.id(),
                                "label": c.label()
                            })).collect::<Vec<_>>()
                        }),
                    );
                };
                session
                    .rules_mut()
                    .extension_non_app_overrides
                    .insert(ext.clone(), cat);
            }
            "reset" => {
                session.rules_mut().extension_non_app_overrides.remove(&ext);
            }
            _ => {
                return ToolCallResult::business_error(
                    "extension 规则仅支持 assign_non_app 或 reset 操作。",
                    json!({ "code": "INVALID_ACTION_FOR_EXTENSION" }),
                );
            }
        }
        let recomputed = match session.persist_rules_and_recompute() {
            Ok(r) => r,
            Err(err) => {
                return ToolCallResult::business_error(
                    format!("保存 rules.toml 失败：{err}"),
                    json!({ "code": "PERSIST_RULES_FAILED" }),
                );
            }
        };
        return ToolCallResult::success(
            format!("已更新扩展名「.{ext}」的归属规则并写入 rules.toml。"),
            json!({
                "target_kind": "extension",
                "extension": ext,
                "action": action,
                "recomputed_in_memory": recomputed
            }),
        );
    }

    let path = path_opt.expect("checked above");
    let path_key = normalize_path_key(path);
    let before_owner = session
        .report()
        .and_then(|r| describe_path_owner(r, path));

    match action {
        "assign_app" => {
            let app_id = args
                .get("app_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if app_id.is_empty() {
                return ToolCallResult::business_error(
                    "assign_app 必须提供 app_id。",
                    json!({ "code": "MISSING_APP_ID" }),
                );
            }
            if let Some(report) = session.report()
                && report.app_by_id(app_id).is_none()
            {
                return ToolCallResult::business_error(
                    format!("应用 ID「{app_id}」不存在，未修改 rules.toml。"),
                    json!({ "code": "APP_NOT_FOUND", "app_id": app_id }),
                );
            }
            let rules = session.rules_mut();
            rules.path_non_app_overrides.remove(&path_key);
            rules
                .path_app_overrides
                .insert(path_key.clone(), app_id.to_string());
        }
        "assign_non_app" => {
            let raw_cat = args
                .get("non_app_category")
                .and_then(Value::as_str)
                .unwrap_or("");
            let Some(cat) = parse_non_app_category(raw_cat) else {
                return ToolCallResult::business_error(
                    format!("无法识别的非应用分类「{raw_cat}」，未修改规则。"),
                    json!({
                        "code": "INVALID_NON_APP_CATEGORY",
                        "valid_values": NonAppCategory::ALL.iter().map(|c| json!({
                            "id": c.id(),
                            "label": c.label()
                        })).collect::<Vec<_>>()
                    }),
                );
            };
            let rules = session.rules_mut();
            rules.path_app_overrides.remove(&path_key);
            rules.path_non_app_overrides.insert(path_key.clone(), cat);
        }
        "mark_container" => {
            let containers = &mut session.rules_mut().container_directories;
            if !containers.iter().any(|c| normalize_path_key(c) == path_key) {
                containers.push(path_key.clone());
            }
        }
        "unmark_container" => {
            session
                .rules_mut()
                .container_directories
                .retain(|c| normalize_path_key(c) != path_key);
        }
        "reset" => {
            let rules = session.rules_mut();
            rules.path_app_overrides.remove(&path_key);
            rules.path_non_app_overrides.remove(&path_key);
            rules
                .container_directories
                .retain(|c| normalize_path_key(c) != path_key);
        }
        _ => {
            return ToolCallResult::business_error(
                format!("不支持的 action：{action}"),
                json!({ "code": "INVALID_ACTION" }),
            );
        }
    }

    let recomputed = match session.persist_rules_and_recompute() {
        Ok(r) => r,
        Err(err) => {
            return ToolCallResult::business_error(
                format!("保存 rules.toml 失败：{err}"),
                json!({ "code": "PERSIST_RULES_FAILED" }),
            );
        }
    };

    let after_owner = session
        .report()
        .and_then(|r| describe_path_owner(r, path));

    let summary = format!(
        "已对路径「{}」执行规则操作「{}」并保存至 rules.toml（归属变化：{} → {}）。",
        path,
        action,
        before_owner.as_deref().unwrap_or("无内存记录"),
        after_owner.as_deref().unwrap_or("无内存记录")
    );

    ToolCallResult::success(
        summary,
        json!({
            "target_kind": "path",
            "path": path,
            "normalized_key": path_key,
            "action": action,
            "before_owner": before_owner,
            "after_owner": after_owner,
            "recomputed_in_memory": recomputed,
            "container_directories": session.rules().container_directories
        }),
    )
}

fn handle_update_scan_scope(session: &mut McpSession, args: &Value) -> ToolCallResult {
    let cfg = session.config_mut();

    if let Some(arr) = args.get("set_drives").and_then(Value::as_array) {
        let mut next: Vec<String> = Vec::new();
        for v in arr {
            if let Some(s) = v.as_str() {
                let norm = normalize_drive_display(s);
                if !norm.is_empty()
                    && !next
                        .iter()
                        .any(|d| normalize_path_key(d) == normalize_path_key(&norm))
                {
                    next.push(norm);
                }
            }
        }
        cfg.full_scan_drives = next;
    }
    if let Some(arr) = args.get("add_drives").and_then(Value::as_array) {
        for v in arr {
            if let Some(s) = v.as_str() {
                let norm = normalize_drive_display(s);
                if !norm.is_empty()
                    && !cfg
                        .full_scan_drives
                        .iter()
                        .any(|d| normalize_path_key(d) == normalize_path_key(&norm))
                {
                    cfg.full_scan_drives.push(norm);
                }
            }
        }
    }
    if let Some(arr) = args.get("remove_drives").and_then(Value::as_array) {
        let remove_keys: Vec<String> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(|s| normalize_path_key(&normalize_drive_display(s)))
            .collect();
        cfg.full_scan_drives
            .retain(|d| !remove_keys.contains(&normalize_path_key(d)));
    }

    if let Some(arr) = args.get("add_custom_directories").and_then(Value::as_array) {
        for v in arr {
            if let Some(s) = v.as_str() {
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
    if let Some(arr) = args
        .get("remove_custom_directories")
        .and_then(Value::as_array)
    {
        let remove_keys: Vec<String> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(normalize_path_key)
            .collect();
        cfg.custom_directories
            .retain(|d| !remove_keys.contains(&normalize_path_key(d)));
    }

    if let Some(arr) = args.get("add_excluded_paths").and_then(Value::as_array) {
        for v in arr {
            if let Some(s) = v.as_str() {
                let trimmed = s.trim();
                if !trimmed.is_empty()
                    && !cfg
                        .excluded_paths
                        .iter()
                        .any(|d| normalize_path_key(d) == normalize_path_key(trimmed))
                {
                    cfg.excluded_paths.push(trimmed.to_string());
                }
            }
        }
    }
    if let Some(arr) = args.get("remove_excluded_paths").and_then(Value::as_array) {
        let remove_keys: Vec<String> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(normalize_path_key)
            .collect();
        cfg.excluded_paths
            .retain(|d| !remove_keys.contains(&normalize_path_key(d)));
    }

    if let Some(v) = args.get("enable_index_cache").and_then(Value::as_bool) {
        cfg.enable_index_cache = v;
    }
    if let Some(v) = args.get("prefer_fast_channel").and_then(Value::as_bool) {
        cfg.prefer_fast_channel = v;
    }

    if let Err(err) = session.persist_config() {
        return ToolCallResult::business_error(
            format!("写入 config.toml 失败：{err}"),
            json!({ "code": "PERSIST_CONFIG_FAILED" }),
        );
    }

    let cfg = session.config();
    let summary = format!(
        "已更新扫描配置并保存至 config.toml（全盘盘符 {:?}，自定义目录 {} 个，排除路径 {} 个）。",
        cfg.full_scan_drives,
        cfg.custom_directories.len(),
        cfg.excluded_paths.len()
    );
    ToolCallResult::success(
        summary,
        json!({
            "config_path": session.catalog_dir().join("config.toml").to_string_lossy(),
            "config": cfg
        }),
    )
}

fn handle_commit_snapshot(session: &mut McpSession, args: &Value) -> ToolCallResult {
    let Some(report) = session.report().cloned() else {
        return ToolCallResult::business_error(
            "当前会话尚未执行扫描，无法提交快照。请先调用 winatlas_scan。",
            json!({ "code": "SCAN_REQUIRED", "suggested_tool": "winatlas_scan" }),
        );
    };
    let note = args.get("note").and_then(Value::as_str);

    let store = match session.open_writable_catalog() {
        Ok(s) => s,
        Err(err) => {
            return ToolCallResult::business_error(
                format!("打开本地清册仓库失败：{err}"),
                json!({ "code": "OPEN_CATALOG_FAILED" }),
            );
        }
    };

    match store.save_snapshot_and_commit(&report, session.rules(), session.config(), note) {
        Ok(commit) => {
            let summary = format!(
                "已提交本地 Git 资产快照 [{}]：{}（{} 个应用，已归属 {}，非应用 {}；未执行远程推送）。",
                commit.short_hash,
                commit.message,
                report.apps.len(),
                format_bytes(report.total_attributed_bytes),
                format_bytes(report.total_non_app_bytes)
            );
            ToolCallResult::success(
                summary,
                json!({
                    "commit": commit,
                    "catalog_dir": store.root_dir().to_string_lossy(),
                    "git_available": store.git_available(),
                    "pushed_to_remote": false
                }),
            )
        }
        Err(err) => ToolCallResult::business_error(
            format!("提交 Git 快照失败：{err}"),
            json!({ "code": "GIT_COMMIT_FAILED" }),
        ),
    }
}

fn handle_export_report(session: &mut McpSession) -> ToolCallResult {
    let Some(report) = session.report().cloned() else {
        return ToolCallResult::business_error(
            "当前会话尚未执行扫描，无法导出报告。请先调用 winatlas_scan。",
            json!({ "code": "SCAN_REQUIRED", "suggested_tool": "winatlas_scan" }),
        );
    };
    let store = match session.open_writable_catalog() {
        Ok(s) => s,
        Err(err) => {
            return ToolCallResult::business_error(
                format!("打开本地清册目录失败：{err}"),
                json!({ "code": "OPEN_CATALOG_FAILED" }),
            );
        }
    };
    match store.export_markdown_report(&report) {
        Ok(path) => {
            let summary = format!("已导出 Markdown 盘点清单至：{}", path.display());
            ToolCallResult::success(
                summary,
                json!({
                    "export_path": path.to_string_lossy(),
                    "app_count": report.apps.len(),
                    "total_bytes": report.total_bytes(),
                    "total_human": format_bytes(report.total_bytes())
                }),
            )
        }
        Err(err) => ToolCallResult::business_error(
            format!("导出 Markdown 报告失败：{err}"),
            json!({ "code": "EXPORT_FAILED" }),
        ),
    }
}

fn describe_path_owner(report: &ScanReport, path: &str) -> Option<String> {
    for graph in &report.volume_graphs {
        if let Some(nid) = graph.tree.find_node_by_path(path)
            && let Some(dec) = graph.decision_of(nid)
        {
            return Some(match dec {
                AttributionDecision::Attributed { app_name, role, .. } => {
                    format!("{app_name} · {}", role.label())
                }
                AttributionDecision::NonApp { category, .. } => {
                    format!("非应用 · {}", category.label())
                }
                AttributionDecision::AccessDenied { .. } => "系统无权限保护区".to_string(),
                AttributionDecision::RecycleBin { .. } => "系统回收站".to_string(),
            });
        }
    }
    let key = normalize_path_key(path);
    report
        .file_units
        .iter()
        .find(|u| normalize_path_key(&u.path) == key)
        .map(|u| match &u.ownership {
            FileOwnership::Attributed { app_name, role, .. } => {
                format!("{app_name} · {}", role.label())
            }
            FileOwnership::NonApp { category, .. } => format!("非应用 · {}", category.label()),
        })
}

fn normalize_drive_display(raw: &str) -> String {
    let mut s = raw.trim().replace('/', "\\");
    if s.len() == 2 && s.as_bytes()[1] == b':' {
        s.push('\\');
    }
    if s.len() == 3 && s.as_bytes()[1] == b':' && s.as_bytes()[2] == b'\\' {
        let letter = s.chars().next().unwrap().to_ascii_uppercase();
        return format!("{letter}:\\");
    }
    s
}
