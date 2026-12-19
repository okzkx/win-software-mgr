//! MCP 两阶段确认回收站安全清理与审计日志查询工具（6.3.3）。
//!
//! 严守安全红线：
//! - 绝不提供跳过预览的一键删除参数；
//! - 绝不提供永久删除或清空回收站工具；
//! - 所有合法清理必须凭有效 plan_id + digest + user_confirmed=true + confirmation_note 移入 Windows 回收站。

use std::collections::HashMap;

use chrono::Utc;
use serde_json::{Value, json};

use crate::actions::audit_log::AuditOperationKind;
use crate::actions::recycle_bin::{
    DEFAULT_CLEANUP_PLAN_TTL_SECS, create_cleanup_plan, execute_cleanup_plan,
};
use crate::format::{format_bytes, normalize_path_key};
use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::mcp::session::McpSession;

/// 返回全部安全清理与审计查询工具定义
pub fn cleanup_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "winatlas_plan_cleanup".to_string(),
            description: "【两阶段第 1 步 · 只读预览】对拟清理路径逐项运行四级风险分级（系统/应用本体/重解析点硬拦截、源码与个人文档高风险保护）、核算实时大小与归属证据，签发带过期时间的一次性 plan_id 与摘要校验值 digest（全程零文件改动）。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "paths": {
                        "type": "array",
                        "minItems": 1,
                        "items": { "type": "string" },
                        "description": "必填：待评估移入回收站的文件或目录绝对路径列表。"
                    },
                    "allow_high_risk_paths": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "path": { "type": "string" },
                                "reason": { "type": "string" }
                            },
                            "required": ["path", "reason"],
                            "additionalProperties": false
                        },
                        "description": "可选：仅当用户明确确认某项高风险资产（如旧个人文档或已弃用本地仓库）确需移入回收站时，针对具体路径提供豁免原因。绝不可绕过 Forbidden 硬拦截。"
                    },
                    "ttl_seconds": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 1800,
                        "description": "可选：预览计划有效期（秒），默认 600 秒（10 分钟）。"
                    }
                },
                "required": ["paths"],
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
        ToolDefinition {
            name: "winatlas_execute_cleanup".to_string(),
            description: "【两阶段第 2 步 · 需用户明确批准】凭 winatlas_plan_cleanup 签发的有效 plan_id、匹配的 digest、user_confirmed=true 以及用户的确认说明 confirmation_note，将放行项逐一安全移入 Windows 回收站（绝不静默永久删除），并自动记录本地 Git 审计日志。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "plan_id": {
                        "type": "string",
                        "description": "必填：由 winatlas_plan_cleanup 签发的一次性计划编号。"
                    },
                    "digest": {
                        "type": "string",
                        "description": "必填：与预览计划完全一致的摘要校验值。"
                    },
                    "user_confirmed": {
                        "type": "boolean",
                        "description": "必填：必须为 true，确认已向用户完整展示预览清单并获其明确同意。"
                    },
                    "confirmation_note": {
                        "type": "string",
                        "description": "必填：记录用户批准范围或原因的简短中文说明（写入审计日志）。"
                    }
                },
                "required": ["plan_id", "digest", "user_confirmed", "confirmation_note"],
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::filesystem_write(true)),
        },
        ToolDefinition {
            name: "winatlas_cleanup_audit_log".to_string(),
            description: "按时间倒序分页查询 WinAtlas 操作审计日志（包含文件归档移动、一键撤销与移入回收站清理历史），支持按操作类型或批次号筛选。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "operation_kind": {
                        "type": "string",
                        "enum": ["organize_move", "organize_undo", "recycle_clean"],
                        "description": "可选：仅查看指定类型的操作日志。"
                    },
                    "batch_id": {
                        "type": "string",
                        "description": "可选：按批次编号精确筛选。"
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
                        "description": "每页返回条数，默认 30，最大 100。"
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
    ]
}

/// 分发调用安全清理与审计日志工具；不属于本模块时返回 `None`
pub fn dispatch_cleanup_tool(
    session: &mut McpSession,
    name: &str,
    args: &Value,
) -> Option<ToolCallResult> {
    match name {
        "winatlas_plan_cleanup" => Some(handle_plan_cleanup(session, args)),
        "winatlas_execute_cleanup" => Some(handle_execute_cleanup(session, args)),
        "winatlas_cleanup_audit_log" => Some(handle_audit_log(session, args)),
        _ => None,
    }
}

fn handle_plan_cleanup(session: &mut McpSession, args: &Value) -> ToolCallResult {
    let Some(raw_paths) = args.get("paths").and_then(Value::as_array) else {
        return ToolCallResult::business_error(
            "paths 必须是非空字符串数组。",
            json!({ "code": "INVALID_PATHS" }),
        );
    };
    let paths: Vec<String> = raw_paths
        .iter()
        .filter_map(Value::as_str)
        .map(ToString::to_string)
        .collect();
    if paths.is_empty() {
        return ToolCallResult::business_error(
            "paths 不能为空，请至少提供 1 个待评估路径。",
            json!({ "code": "EMPTY_PATHS" }),
        );
    }

    let mut high_risk_overrides: HashMap<String, String> = HashMap::new();
    if let Some(arr) = args.get("allow_high_risk_paths").and_then(Value::as_array) {
        for entry in arr {
            if let (Some(p), Some(r)) = (
                entry.get("path").and_then(Value::as_str),
                entry.get("reason").and_then(Value::as_str),
            ) {
                let reason = r.trim();
                if !p.trim().is_empty() && !reason.is_empty() {
                    high_risk_overrides.insert(normalize_path_key(p), reason.to_string());
                }
            }
        }
    }

    let ttl_secs = args
        .get("ttl_seconds")
        .and_then(Value::as_i64)
        .map(|s| s.clamp(1, 1800))
        .unwrap_or(DEFAULT_CLEANUP_PLAN_TTL_SECS);

    let guard = session.build_safety_guard();
    let plan = create_cleanup_plan(
        &paths,
        &high_risk_overrides,
        &guard,
        session.report(),
        ttl_secs,
    );

    let data = json!({
        "plan_id": plan.plan_id,
        "digest": plan.digest,
        "expires_at_unix": plan.expires_at_unix,
        "allowed_count": plan.allowed_count,
        "blocked_count": plan.blocked_count,
        "estimated_reclaim_bytes": plan.estimated_reclaim_bytes,
        "estimated_reclaim_human": format_bytes(plan.estimated_reclaim_bytes),
        "recycle_only_guarantee": "所有放行项只会安全移入 Windows 回收站，绝不静默永久删除。",
        "items": plan.items.iter().map(|i| json!({
            "path": i.path,
            "is_dir": i.is_dir,
            "size_bytes": i.size_bytes,
            "size_human": format_bytes(i.size_bytes),
            "file_count": i.file_count,
            "risk_level": i.risk_level,
            "risk_label": i.risk_label,
            "risk_code": i.risk_code,
            "owner_label": i.owner_label,
            "reason": i.reason,
            "review_hint": i.review_hint,
            "high_risk_override_reason": i.high_risk_override_reason,
            "allowed": i.allowed,
            "block_reason": i.block_reason
        })).collect::<Vec<_>>()
    });

    let summary = format!(
        "清理预览计划 {} 已生成（全程零文件改动）：共评估 {} 项，可安全移入回收站 {} 项（预计释放 {}），拦截 {} 项。请向用户逐项说明归属与风险，获其明确同意后凭 plan_id、digest 与 confirmation_note 调用 winatlas_execute_cleanup。",
        plan.plan_id,
        plan.items.len(),
        plan.allowed_count,
        format_bytes(plan.estimated_reclaim_bytes),
        plan.blocked_count
    );

    session.store_cleanup_plan(plan);
    ToolCallResult::success(summary, data)
}

fn handle_execute_cleanup(session: &mut McpSession, args: &Value) -> ToolCallResult {
    let plan_id = args
        .get("plan_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let digest = args
        .get("digest")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let user_confirmed = args
        .get("user_confirmed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let confirmation_note = args
        .get("confirmation_note")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");

    if plan_id.is_empty() || digest.is_empty() {
        return ToolCallResult::business_error(
            "必须同时提供由 winatlas_plan_cleanup 签发的 plan_id 和 digest。",
            json!({ "code": "MISSING_PLAN_CREDENTIALS" }),
        );
    }
    if !user_confirmed {
        return ToolCallResult::business_error(
            "user_confirmed 必须为 true，未经用户明确批准绝不执行清理。",
            json!({ "code": "USER_CONFIRMATION_REQUIRED" }),
        );
    }
    if confirmation_note.is_empty() {
        return ToolCallResult::business_error(
            "confirmation_note 不能为空，请记录用户的显式批准说明以便写入审计日志。",
            json!({ "code": "CONFIRMATION_NOTE_REQUIRED" }),
        );
    }

    let Some(existing) = session.get_cleanup_plan(plan_id) else {
        return ToolCallResult::business_error(
            format!("未找到有效的清理预览计划「{plan_id}」（可能未先预览、编号错误或已被消耗）。"),
            json!({ "code": "PLAN_NOT_FOUND", "plan_id": plan_id }),
        );
    };

    let now = Utc::now().timestamp();
    if existing.is_expired_at(now) {
        let _ = session.take_cleanup_plan(plan_id);
        return ToolCallResult::business_error(
            format!("清理预览计划「{plan_id}」已过期，请重新调用 winatlas_plan_cleanup 生成新计划。"),
            json!({ "code": "PLAN_EXPIRED", "plan_id": plan_id }),
        );
    }
    if existing.digest != digest {
        return ToolCallResult::business_error(
            "摘要校验值 digest 不匹配，拒绝执行回收站清理。",
            json!({ "code": "PLAN_DIGEST_MISMATCH", "plan_id": plan_id }),
        );
    }
    if existing.allowed_count == 0 {
        return ToolCallResult::business_error(
            format!("清理预览计划「{plan_id}」中没有任何放行项（全部被安全禁区或高风险策略拦截），拒绝执行。"),
            json!({ "code": "NO_ALLOWED_ITEMS", "plan_id": plan_id }),
        );
    }

    // 校验通过后立即消耗一次性计划防重放
    let plan = session.take_cleanup_plan(plan_id).expect("checked above");
    let _ = session.open_writable_catalog();
    let guard = session.build_safety_guard();
    let audit_store = session.audit_log_store();

    match execute_cleanup_plan(&plan, digest, true, confirmation_note, &guard, &audit_store) {
        Ok(exec) => {
            let summary = format!(
                "清理批次 {} 已完成：成功移入 Windows 回收站 {} 项（释放 {}），跳过 {} 项，失败 {} 项。{}",
                exec.batch_id,
                exec.succeeded_count,
                format_bytes(exec.reclaimed_bytes),
                exec.skipped_count,
                exec.failed_count,
                exec.recovery_hint
            );
            ToolCallResult::success(
                summary,
                json!({
                    "batch_id": exec.batch_id,
                    "succeeded_count": exec.succeeded_count,
                    "skipped_count": exec.skipped_count,
                    "failed_count": exec.failed_count,
                    "reclaimed_bytes": exec.reclaimed_bytes,
                    "reclaimed_human": format_bytes(exec.reclaimed_bytes),
                    "audit_commit": exec.audit_commit,
                    "recovery_hint": exec.recovery_hint,
                    "outcomes": exec.outcomes
                }),
            )
        }
        Err(err) => ToolCallResult::business_error(
            format!("执行回收站清理失败：{err}"),
            json!({ "code": "EXECUTE_CLEANUP_FAILED", "plan_id": plan_id }),
        ),
    }
}

fn handle_audit_log(session: &mut McpSession, args: &Value) -> ToolCallResult {
    let kind_filter = match args.get("operation_kind").and_then(Value::as_str) {
        Some("organize_move") => Some(AuditOperationKind::OrganizeMove),
        Some("organize_undo") => Some(AuditOperationKind::OrganizeUndo),
        Some("recycle_clean") => Some(AuditOperationKind::RecycleClean),
        Some(other) if !other.trim().is_empty() => {
            return ToolCallResult::business_error(
                format!("不支持的 operation_kind：{other}"),
                json!({ "code": "INVALID_OPERATION_KIND" }),
            );
        }
        _ => None,
    };
    let batch_filter = args
        .get("batch_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, 100))
        .unwrap_or(30);

    let store = session.audit_log_store();
    let mut records = store.read_all();
    records.reverse(); // 最新在前

    let filtered: Vec<_> = records
        .into_iter()
        .filter(|r| {
            if let Some(k) = kind_filter
                && r.operation_kind != k
            {
                return false;
            }
            if let Some(b) = batch_filter
                && r.batch_id != b
            {
                return false;
            }
            true
        })
        .collect();

    let total_records = filtered.len();
    let total_bytes: u64 = filtered.iter().map(|r| r.size_bytes).sum();
    let page: Vec<Value> = filtered
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|r| {
            json!({
                "batch_id": r.batch_id,
                "timestamp": r.timestamp,
                "operation_kind": r.operation_kind,
                "operation_label": r.operation_kind.label(),
                "source_path": r.source_path,
                "target_path": r.target_path,
                "is_dir": r.is_dir,
                "size_bytes": r.size_bytes,
                "size_human": format_bytes(r.size_bytes),
                "original_owner_label": r.original_owner_label,
                "status": r.status,
                "detail": r.detail
            })
        })
        .collect();
    let has_more = offset.saturating_add(page.len()) < total_records;

    let summary = format!(
        "共查到 {} 条操作审计记录（涉及累计 {}），当前展示第 {}～{} 条。",
        total_records,
        format_bytes(total_bytes),
        if page.is_empty() { 0 } else { offset + 1 },
        offset + page.len()
    );

    ToolCallResult::success(
        summary,
        json!({
            "log_path": store.log_path().to_string_lossy(),
            "total_records": total_records,
            "total_bytes": total_bytes,
            "total_human": format_bytes(total_bytes),
            "offset": offset,
            "limit": limit,
            "has_more": has_more,
            "items": page
        }),
    )
}
