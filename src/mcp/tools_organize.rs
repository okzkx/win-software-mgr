//! MCP 两阶段磁盘文件归档移动与一键撤销工具（6.2.3）。
//!
//! 强制走「winatlas_plan_organize（零改盘预览）→ 向用户汇报确认 → winatlas_execute_organize（凭计划编号与摘要执行）」
//! 与「winatlas_undo_organize（按批次逆序原样搬回）」闭环；绝不覆盖已有同名文件，绝不删除文件。

use chrono::Utc;
use serde_json::{Value, json};

use crate::actions::organize::{
    DEFAULT_PLAN_TTL_SECS, OrganizeMoveRequest, create_organize_plan, execute_organize_plan,
    undo_organize_batch,
};
use crate::format::format_bytes;
use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::mcp::session::McpSession;

/// 返回全部受保护文件归档整理工具定义
pub fn organize_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "winatlas_plan_organize".to_string(),
            description: "【两阶段第 1 步 · 只读预览】生成磁盘文件归档移动预览计划（绝不改动磁盘文件）：逐条校验系统/应用本体禁区、重解析点、目标同名冲突、嵌套移动与跨卷体积，签发一次性 plan_id 与摘要 digest 供用户审核。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "items": {
                        "type": "array",
                        "minItems": 1,
                        "items": {
                            "type": "object",
                            "properties": {
                                "source_path": {
                                    "type": "string",
                                    "description": "必填：待移动的源文件或目录绝对路径。"
                                },
                                "destination_dir": {
                                    "type": "string",
                                    "description": "目标归档文件夹路径（自动保留原文件名；与 destination_path 二选一）。"
                                },
                                "destination_path": {
                                    "type": "string",
                                    "description": "目标完整文件路径（用于同时归档并重命名；与 destination_dir 二选一）。"
                                }
                            },
                            "required": ["source_path"],
                            "additionalProperties": false
                        },
                        "description": "必填：待归档移动的条目列表。"
                    },
                    "ttl_seconds": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 3600,
                        "description": "可选：计划有效期（秒），默认 900 秒（15 分钟）。"
                    }
                },
                "required": ["items"],
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::read_only()),
        },
        ToolDefinition {
            name: "winatlas_execute_organize".to_string(),
            description: "【两阶段第 2 步 · 需用户确认】凭 winatlas_plan_organize 签发的有效 plan_id、digest 与显式 user_confirmed=true 执行归档移动。严禁覆盖已有同名文件，全程写入本地操作审计日志并支持按 batch_id 一键撤销。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "plan_id": {
                        "type": "string",
                        "description": "必填：由 winatlas_plan_organize 生成的一次性计划编号。"
                    },
                    "digest": {
                        "type": "string",
                        "description": "必填：与预览计划完全一致的摘要指纹。"
                    },
                    "user_confirmed": {
                        "type": "boolean",
                        "description": "必填：必须为 true，表示已向用户展示预览清单并获得明确同意。"
                    }
                },
                "required": ["plan_id", "digest", "user_confirmed"],
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::filesystem_write(false)),
        },
        ToolDefinition {
            name: "winatlas_undo_organize".to_string(),
            description: "按归档执行返回的 batch_id 逆序把已移动的文件与目录安全搬回原路径（若原位置已被新文件占用则拒绝覆盖并明确回报），并记录撤销审计日志。".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "batch_id": {
                        "type": "string",
                        "description": "必填：归档移动执行返回的批次编号（batch_id）。"
                    }
                },
                "required": ["batch_id"],
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations::filesystem_write(false)),
        },
    ]
}

/// 分发调用归档整理工具；不属于本模块时返回 `None`
pub fn dispatch_organize_tool(
    session: &mut McpSession,
    name: &str,
    args: &Value,
) -> Option<ToolCallResult> {
    match name {
        "winatlas_plan_organize" => Some(handle_plan_organize(session, args)),
        "winatlas_execute_organize" => Some(handle_execute_organize(session, args)),
        "winatlas_undo_organize" => Some(handle_undo_organize(session, args)),
        _ => None,
    }
}

fn handle_plan_organize(session: &mut McpSession, args: &Value) -> ToolCallResult {
    let Some(raw_items) = args.get("items").and_then(Value::as_array) else {
        return ToolCallResult::business_error(
            "items 必须是非空数组。",
            json!({ "code": "INVALID_ITEMS" }),
        );
    };
    if raw_items.is_empty() {
        return ToolCallResult::business_error(
            "items 不能为空，请至少提供 1 条待归档记录。",
            json!({ "code": "EMPTY_ITEMS" }),
        );
    }

    let mut requests = Vec::with_capacity(raw_items.len());
    for entry in raw_items {
        let Some(src) = entry.get("source_path").and_then(Value::as_str) else {
            return ToolCallResult::business_error(
                "每条归档项必须包含字符串字段 source_path。",
                json!({ "code": "MISSING_SOURCE_PATH" }),
            );
        };
        let dst_path = entry
            .get("destination_path")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let dst_dir = entry
            .get("destination_dir")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        requests.push(OrganizeMoveRequest {
            source_path: src.to_string(),
            destination_path: dst_path,
            destination_dir: dst_dir,
        });
    }

    let ttl_secs = args
        .get("ttl_seconds")
        .and_then(Value::as_i64)
        .map(|s| s.clamp(1, 3600))
        .unwrap_or(DEFAULT_PLAN_TTL_SECS);

    let guard = session.build_safety_guard();
    let plan = create_organize_plan(&requests, &guard, session.report(), ttl_secs);
    let plan_data = json!({
        "plan_id": plan.plan_id,
        "digest": plan.digest,
        "expires_at_unix": plan.expires_at_unix,
        "allowed_count": plan.allowed_count,
        "blocked_count": plan.blocked_count,
        "total_allowed_bytes": plan.total_allowed_bytes,
        "total_allowed_human": format_bytes(plan.total_allowed_bytes),
        "has_cross_volume": plan.has_cross_volume,
        "items": plan.items.iter().map(|i| json!({
            "source_path": i.source_path,
            "destination_path": i.destination_path,
            "is_dir": i.is_dir,
            "size_bytes": i.size_bytes,
            "size_human": format_bytes(i.size_bytes),
            "file_count": i.file_count,
            "cross_volume": i.cross_volume,
            "original_owner_label": i.original_owner_label,
            "allowed": i.allowed,
            "block_code": i.block_code,
            "block_reason": i.block_reason
        })).collect::<Vec<_>>()
    });

    let summary = format!(
        "归档预览计划 {} 已生成（全程零磁盘改动）：共 {} 项，通过安全校验 {} 项（合计 {}），拦截 {} 项。请向用户展示本清单并获明确同意后，凭 plan_id 与 digest 调用 winatlas_execute_organize。",
        plan.plan_id,
        plan.items.len(),
        plan.allowed_count,
        format_bytes(plan.total_allowed_bytes),
        plan.blocked_count
    );

    session.store_organize_plan(plan);
    ToolCallResult::success(summary, plan_data)
}

fn handle_execute_organize(session: &mut McpSession, args: &Value) -> ToolCallResult {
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

    if plan_id.is_empty() || digest.is_empty() {
        return ToolCallResult::business_error(
            "必须同时提供由 winatlas_plan_organize 签发的 plan_id 和 digest。",
            json!({ "code": "MISSING_PLAN_CREDENTIALS" }),
        );
    }
    if !user_confirmed {
        return ToolCallResult::business_error(
            "user_confirmed 必须为 true（须先向用户说明预览清单并获批准），本次未执行任何磁盘移动。",
            json!({ "code": "USER_CONFIRMATION_REQUIRED" }),
        );
    }

    let Some(existing) = session.get_organize_plan(plan_id) else {
        return ToolCallResult::business_error(
            format!("未找到有效的归档预览计划「{plan_id}」（可能未先预览、编号错误或已被执行消耗）。"),
            json!({ "code": "PLAN_NOT_FOUND", "plan_id": plan_id }),
        );
    };

    let now = Utc::now().timestamp();
    if existing.is_expired_at(now) {
        let _ = session.take_organize_plan(plan_id);
        return ToolCallResult::business_error(
            format!("归档预览计划「{plan_id}」已过期，请重新调用 winatlas_plan_organize 生成新计划。"),
            json!({ "code": "PLAN_EXPIRED", "plan_id": plan_id }),
        );
    }
    if existing.digest != digest {
        return ToolCallResult::business_error(
            "摘要指纹 digest 不匹配，拒绝执行磁盘归档。",
            json!({
                "code": "PLAN_DIGEST_MISMATCH",
                "plan_id": plan_id
            }),
        );
    }
    if existing.allowed_count == 0 {
        return ToolCallResult::business_error(
            format!("预览计划「{plan_id}」中全部条目均已被安全守卫拦截，无可移动项。"),
            json!({ "code": "NO_ALLOWED_ITEMS", "plan_id": plan_id }),
        );
    }

    // 校验通过后消耗一次性计划，防止重复执行
    let plan = session.take_organize_plan(plan_id).expect("checked above");
    let _ = session.open_writable_catalog();
    let guard = session.build_safety_guard();
    let audit_store = session.audit_log_store();

    match execute_organize_plan(&plan, digest, true, &guard, &audit_store) {
        Ok(exec) => {
            let summary = format!(
                "归档批次 {} 执行完成：成功移动 {} 项（共 {}），跳过 {} 项，失败 {} 项。如需还原请调用 winatlas_undo_organize(batch_id=\"{}\")。",
                exec.batch_id,
                exec.succeeded_count,
                format_bytes(exec.moved_bytes),
                exec.skipped_count,
                exec.failed_count,
                exec.batch_id
            );
            ToolCallResult::success(
                summary,
                json!({
                    "batch_id": exec.batch_id,
                    "succeeded_count": exec.succeeded_count,
                    "skipped_count": exec.skipped_count,
                    "failed_count": exec.failed_count,
                    "moved_bytes": exec.moved_bytes,
                    "moved_human": format_bytes(exec.moved_bytes),
                    "audit_commit": exec.audit_commit,
                    "outcomes": exec.outcomes
                }),
            )
        }
        Err(err) => ToolCallResult::business_error(
            format!("执行归档移动失败：{err}"),
            json!({ "code": "EXECUTE_ORGANIZE_FAILED", "plan_id": plan_id }),
        ),
    }
}

fn handle_undo_organize(session: &mut McpSession, args: &Value) -> ToolCallResult {
    let batch_id = args
        .get("batch_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if batch_id.is_empty() {
        return ToolCallResult::business_error(
            "batch_id 不能为空。",
            json!({ "code": "MISSING_BATCH_ID" }),
        );
    }

    let _ = session.open_writable_catalog();
    let guard = session.build_safety_guard();
    let audit_store = session.audit_log_store();

    match undo_organize_batch(batch_id, &guard, &audit_store) {
        Ok(res) => {
            let summary = format!(
                "批次 {} 撤销完成：成功搬回 {} 项（共 {}），跳过 {} 项，失败 {} 项。",
                res.batch_id,
                res.succeeded_count,
                format_bytes(res.moved_bytes),
                res.skipped_count,
                res.failed_count
            );
            ToolCallResult::success(
                summary,
                json!({
                    "batch_id": res.batch_id,
                    "succeeded_count": res.succeeded_count,
                    "skipped_count": res.skipped_count,
                    "failed_count": res.failed_count,
                    "restored_bytes": res.moved_bytes,
                    "restored_human": format_bytes(res.moved_bytes),
                    "audit_commit": res.audit_commit,
                    "outcomes": res.outcomes
                }),
            )
        }
        Err(err) => ToolCallResult::business_error(
            format!("撤销归档批次失败：{err}"),
            json!({ "code": "UNDO_ORGANIZE_FAILED", "batch_id": batch_id }),
        ),
    }
}
