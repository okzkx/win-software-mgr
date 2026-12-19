//! 受保护的磁盘文件归档移动与一键撤销引擎（6.2.3）。
//!
//! 严格遵守两阶段确认协议：先出预览计划并签发一次性计划编号与摘要指纹，
//! 经用户明确同意后再凭编号与指纹执行，绝不覆盖已有同名文件，全程记入操作审计日志并支持按批次逆序无损撤销。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, bail};
use chrono::{Local, Utc};
use serde::{Deserialize, Serialize};

use crate::actions::audit_log::{
    AuditLogStore, AuditOperationKind, AuditRecordStatus, OperationAuditRecord,
};
use crate::actions::safety::{PathSafetyGuard, PathSafetyVerdict, is_descendant_of};
use crate::format::{format_bytes, normalize_path_key};
use crate::model::{FileOwnership, ScanReport};

/// 默认预览计划有效期（15 分钟）
pub const DEFAULT_PLAN_TTL_SECS: i64 = 15 * 60;

static PLAN_SEQ: AtomicU64 = AtomicU64::new(1);

/// 单条文件归档请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizeMoveRequest {
    pub source_path: String,
    /// 目标完整路径（若为空则结合 `destination_dir` 与源文件名自动拼接）
    pub destination_path: Option<String>,
    /// 目标父目录（当 `destination_path` 为空时使用）
    pub destination_dir: Option<String>,
}

/// 预览计划中的单条校验项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizePlanItem {
    pub source_path: String,
    pub destination_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub file_count: u64,
    pub cross_volume: bool,
    pub original_owner_label: String,
    pub allowed: bool,
    pub block_code: Option<String>,
    pub block_reason: Option<String>,
}

/// 一次性的归档预览计划
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizePlan {
    pub plan_id: String,
    pub digest: String,
    pub created_at_unix: i64,
    pub expires_at_unix: i64,
    pub items: Vec<OrganizePlanItem>,
    pub allowed_count: usize,
    pub blocked_count: usize,
    pub total_allowed_bytes: u64,
    pub has_cross_volume: bool,
}

impl OrganizePlan {
    pub fn is_expired_at(&self, now_unix: i64) -> bool {
        now_unix > self.expires_at_unix
    }
}

/// 单条执行或撤销结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizeItemOutcome {
    pub source_path: String,
    pub target_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub status: AuditRecordStatus,
    pub detail: String,
}

/// 归档执行汇总报告
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizeExecutionReport {
    pub batch_id: String,
    pub succeeded_count: usize,
    pub skipped_count: usize,
    pub failed_count: usize,
    pub moved_bytes: u64,
    pub audit_commit: Option<String>,
    pub outcomes: Vec<OrganizeItemOutcome>,
}

/// 生成受保护的文件归档预览计划（全程零磁盘改动）
pub fn create_organize_plan(
    requests: &[OrganizeMoveRequest],
    guard: &PathSafetyGuard,
    report: Option<&ScanReport>,
    ttl_secs: i64,
) -> OrganizePlan {
    let now = Utc::now().timestamp();
    let seq = PLAN_SEQ.fetch_add(1, Ordering::Relaxed);
    let plan_id = format!("org-{}-{:03}", Local::now().format("%Y%m%d-%H%M%S"), seq);

    let mut items = Vec::with_capacity(requests.len());
    let mut seen_sources: HashSet<String> = HashSet::new();
    let mut seen_dests: HashSet<String> = HashSet::new();

    for req in requests {
        let src_raw = req.source_path.trim().to_string();
        let resolved_dest = resolve_destination_path(&src_raw, req);
        let owner_label = lookup_owner_label(report, &src_raw);

        // 1. 校验源路径安全守卫
        let src_key = match guard.check_source_path(&src_raw) {
            PathSafetyVerdict::Allowed { normalized_key } => normalized_key,
            PathSafetyVerdict::Blocked { code, reason } => {
                items.push(blocked_item(
                    src_raw,
                    resolved_dest.unwrap_or_default(),
                    owner_label,
                    code,
                    reason,
                ));
                continue;
            }
        };

        // 2. 校验目标路径可解析与安全守卫
        let Some(dst_raw) = resolved_dest else {
            items.push(blocked_item(
                src_raw,
                String::new(),
                owner_label,
                "MISSING_DESTINATION",
                "必须提供 destination_path 或 destination_dir".to_string(),
            ));
            continue;
        };
        let dst_key = match guard.check_destination_path(&dst_raw) {
            PathSafetyVerdict::Allowed { normalized_key } => normalized_key,
            PathSafetyVerdict::Blocked { code, reason } => {
                items.push(blocked_item(src_raw, dst_raw, owner_label, code, reason));
                continue;
            }
        };

        // 3. 源必须真实存在
        let src_path = Path::new(&src_raw);
        let meta = match std::fs::symlink_metadata(src_path) {
            Ok(m) => m,
            Err(_) => {
                items.push(blocked_item(
                    src_raw,
                    dst_raw,
                    owner_label,
                    "SOURCE_NOT_FOUND",
                    "源路径不存在或无法读取元数据".to_string(),
                ));
                continue;
            }
        };
        let is_dir = meta.is_dir();

        // 4. 源与目标一致性/嵌套/冲突检查
        if src_key == dst_key {
            items.push(blocked_item(
                src_raw,
                dst_raw,
                owner_label,
                "SAME_SOURCE_AND_DEST",
                "源路径与目标路径相同，无需移动".to_string(),
            ));
            continue;
        }
        if is_dir && is_descendant_of(&dst_key, &src_key) {
            items.push(blocked_item(
                src_raw,
                dst_raw,
                owner_label,
                "MOVE_INTO_SELF",
                "不能把目录移动到自身的子目录内".to_string(),
            ));
            continue;
        }
        if Path::new(&dst_raw).exists() || std::fs::symlink_metadata(&dst_raw).is_ok() {
            items.push(blocked_item(
                src_raw,
                dst_raw,
                owner_label,
                "DESTINATION_EXISTS",
                "目标位置已存在同名文件或目录，为防止覆盖已拦截".to_string(),
            ));
            continue;
        }
        if !seen_sources.insert(src_key.clone()) {
            items.push(blocked_item(
                src_raw,
                dst_raw,
                owner_label,
                "DUPLICATE_SOURCE",
                "同一批次中重复指定了相同的源路径".to_string(),
            ));
            continue;
        }
        if !seen_dests.insert(dst_key.clone()) {
            items.push(blocked_item(
                src_raw,
                dst_raw,
                owner_label,
                "DUPLICATE_DESTINATION",
                "同一批次中多条记录指向了同一个目标路径".to_string(),
            ));
            continue;
        }

        let (size_bytes, file_count) = measure_path_size_safe(src_path);
        let cross_volume = drive_letter_of(&src_key) != drive_letter_of(&dst_key);

        items.push(OrganizePlanItem {
            source_path: src_raw,
            destination_path: dst_raw,
            is_dir,
            size_bytes,
            file_count,
            cross_volume,
            original_owner_label: owner_label,
            allowed: true,
            block_code: None,
            block_reason: None,
        });
    }

    let allowed_count = items.iter().filter(|i| i.allowed).count();
    let blocked_count = items.len() - allowed_count;
    let total_allowed_bytes: u64 = items
        .iter()
        .filter(|i| i.allowed)
        .map(|i| i.size_bytes)
        .sum();
    let has_cross_volume = items.iter().any(|i| i.allowed && i.cross_volume);
    let digest = compute_organize_plan_digest(&items, allowed_count, total_allowed_bytes);

    OrganizePlan {
        plan_id,
        digest,
        created_at_unix: now,
        expires_at_unix: now + ttl_secs.max(1),
        items,
        allowed_count,
        blocked_count,
        total_allowed_bytes,
        has_cross_volume,
    }
}

/// 按已签发的预览计划执行磁盘归档移动（再次复核安全守卫与无同名冲突，记录审计日志并提交本地 Git）
pub fn execute_organize_plan(
    plan: &OrganizePlan,
    expected_digest: &str,
    user_confirmed: bool,
    guard: &PathSafetyGuard,
    audit_store: &AuditLogStore,
) -> Result<OrganizeExecutionReport> {
    if !user_confirmed {
        bail!("未获得显式用户确认（user_confirmed 必须为 true），拒绝执行磁盘移动");
    }
    let now = Utc::now().timestamp();
    if plan.is_expired_at(now) {
        bail!("预览计划 {} 已过期，请重新生成预览计划并确认", plan.plan_id);
    }
    if expected_digest.trim() != plan.digest {
        bail!(
            "预览计划摘要不匹配（期望 {}，实际传入 {}），已拒绝执行",
            plan.digest,
            expected_digest.trim()
        );
    }
    if plan.allowed_count == 0 {
        bail!("预览计划 {} 中没有任何通过安全校验的可执行条目", plan.plan_id);
    }

    let batch_id = plan.plan_id.clone();
    let mut outcomes = Vec::with_capacity(plan.items.len());
    let mut audit_records = Vec::new();
    let mut succeeded_count = 0usize;
    let mut skipped_count = 0usize;
    let mut failed_count = 0usize;
    let mut moved_bytes = 0u64;

    for (idx, item) in plan.items.iter().enumerate() {
        if !item.allowed {
            skipped_count += 1;
            outcomes.push(OrganizeItemOutcome {
                source_path: item.source_path.clone(),
                target_path: item.destination_path.clone(),
                is_dir: item.is_dir,
                size_bytes: item.size_bytes,
                status: AuditRecordStatus::Skipped,
                detail: item
                    .block_reason
                    .clone()
                    .unwrap_or_else(|| "预览阶段已拦截".to_string()),
            });
            continue;
        }

        // 执行前再次复核安全守卫与目标冲突（防止预览到执行期间状态变化）
        if let PathSafetyVerdict::Blocked { reason, .. } =
            guard.check_source_path(&item.source_path)
        {
            failed_count += 1;
            let detail = format!("执行前复核拦截源路径：{reason}");
            outcomes.push(OrganizeItemOutcome {
                source_path: item.source_path.clone(),
                target_path: item.destination_path.clone(),
                is_dir: item.is_dir,
                size_bytes: item.size_bytes,
                status: AuditRecordStatus::Failed,
                detail: detail.clone(),
            });
            audit_records.push(OperationAuditRecord {
                batch_id: batch_id.clone(),
                timestamp: OperationAuditRecord::now_timestamp(),
                operation_kind: AuditOperationKind::OrganizeMove,
                source_path: item.source_path.clone(),
                target_path: Some(item.destination_path.clone()),
                is_dir: item.is_dir,
                size_bytes: item.size_bytes,
                original_owner_label: item.original_owner_label.clone(),
                status: AuditRecordStatus::Failed,
                detail,
            });
            continue;
        }
        if let PathSafetyVerdict::Blocked { reason, .. } =
            guard.check_destination_path(&item.destination_path)
        {
            failed_count += 1;
            let detail = format!("执行前复核拦截目标路径：{reason}");
            outcomes.push(OrganizeItemOutcome {
                source_path: item.source_path.clone(),
                target_path: item.destination_path.clone(),
                is_dir: item.is_dir,
                size_bytes: item.size_bytes,
                status: AuditRecordStatus::Failed,
                detail: detail.clone(),
            });
            audit_records.push(OperationAuditRecord {
                batch_id: batch_id.clone(),
                timestamp: OperationAuditRecord::now_timestamp(),
                operation_kind: AuditOperationKind::OrganizeMove,
                source_path: item.source_path.clone(),
                target_path: Some(item.destination_path.clone()),
                is_dir: item.is_dir,
                size_bytes: item.size_bytes,
                original_owner_label: item.original_owner_label.clone(),
                status: AuditRecordStatus::Failed,
                detail,
            });
            continue;
        }

        let src = Path::new(&item.source_path);
        let dst = Path::new(&item.destination_path);
        if dst.exists() || std::fs::symlink_metadata(dst).is_ok() {
            failed_count += 1;
            let detail = "执行时目标位置已出现同名项，拒绝覆盖".to_string();
            outcomes.push(OrganizeItemOutcome {
                source_path: item.source_path.clone(),
                target_path: item.destination_path.clone(),
                is_dir: item.is_dir,
                size_bytes: item.size_bytes,
                status: AuditRecordStatus::Failed,
                detail: detail.clone(),
            });
            audit_records.push(OperationAuditRecord {
                batch_id: batch_id.clone(),
                timestamp: OperationAuditRecord::now_timestamp(),
                operation_kind: AuditOperationKind::OrganizeMove,
                source_path: item.source_path.clone(),
                target_path: Some(item.destination_path.clone()),
                is_dir: item.is_dir,
                size_bytes: item.size_bytes,
                original_owner_label: item.original_owner_label.clone(),
                status: AuditRecordStatus::Failed,
                detail,
            });
            continue;
        }

        match move_path_safely(src, dst, &batch_id, idx) {
            Ok(detail) => {
                succeeded_count += 1;
                moved_bytes = moved_bytes.saturating_add(item.size_bytes);
                outcomes.push(OrganizeItemOutcome {
                    source_path: item.source_path.clone(),
                    target_path: item.destination_path.clone(),
                    is_dir: item.is_dir,
                    size_bytes: item.size_bytes,
                    status: AuditRecordStatus::Succeeded,
                    detail: detail.clone(),
                });
                audit_records.push(OperationAuditRecord {
                    batch_id: batch_id.clone(),
                    timestamp: OperationAuditRecord::now_timestamp(),
                    operation_kind: AuditOperationKind::OrganizeMove,
                    source_path: item.source_path.clone(),
                    target_path: Some(item.destination_path.clone()),
                    is_dir: item.is_dir,
                    size_bytes: item.size_bytes,
                    original_owner_label: item.original_owner_label.clone(),
                    status: AuditRecordStatus::Succeeded,
                    detail,
                });
            }
            Err(err) => {
                failed_count += 1;
                let detail = format!("移动失败：{err}");
                outcomes.push(OrganizeItemOutcome {
                    source_path: item.source_path.clone(),
                    target_path: item.destination_path.clone(),
                    is_dir: item.is_dir,
                    size_bytes: item.size_bytes,
                    status: AuditRecordStatus::Failed,
                    detail: detail.clone(),
                });
                audit_records.push(OperationAuditRecord {
                    batch_id: batch_id.clone(),
                    timestamp: OperationAuditRecord::now_timestamp(),
                    operation_kind: AuditOperationKind::OrganizeMove,
                    source_path: item.source_path.clone(),
                    target_path: Some(item.destination_path.clone()),
                    is_dir: item.is_dir,
                    size_bytes: item.size_bytes,
                    original_owner_label: item.original_owner_label.clone(),
                    status: AuditRecordStatus::Failed,
                    detail,
                });
            }
        }
    }

    audit_store.append_records(&audit_records)?;
    let audit_commit = audit_store.commit_to_local_git(&format!(
        "organize({batch_id}): 归档移动 {succeeded_count} 项（共 {}）",
        format_bytes(moved_bytes)
    ));

    Ok(OrganizeExecutionReport {
        batch_id,
        succeeded_count,
        skipped_count,
        failed_count,
        moved_bytes,
        audit_commit,
        outcomes,
    })
}

/// 按批次号逆序一键撤销之前成功的归档移动（若原位置已被新文件占用则拒绝覆盖并明确回报）
pub fn undo_organize_batch(
    batch_id: &str,
    guard: &PathSafetyGuard,
    audit_store: &AuditLogStore,
) -> Result<OrganizeExecutionReport> {
    let all_records = audit_store.read_by_batch(batch_id);
    let moved_records: Vec<OperationAuditRecord> = all_records
        .iter()
        .filter(|r| {
            r.operation_kind == AuditOperationKind::OrganizeMove
                && r.status == AuditRecordStatus::Succeeded
        })
        .cloned()
        .collect();

    if moved_records.is_empty() {
        bail!("审计日志中未找到批次「{batch_id}」对应的成功归档移动记录");
    }

    let already_undone: HashSet<String> = all_records
        .iter()
        .filter(|r| {
            r.operation_kind == AuditOperationKind::OrganizeUndo
                && r.status == AuditRecordStatus::Succeeded
        })
        .map(|r| normalize_path_key(&r.source_path))
        .collect();

    let mut outcomes = Vec::new();
    let mut undo_records = Vec::new();
    let mut succeeded_count = 0usize;
    let mut skipped_count = 0usize;
    let mut failed_count = 0usize;
    let mut restored_bytes = 0u64;

    // 严格逆序搬回原路径
    for (idx, rec) in moved_records.into_iter().rev().enumerate() {
        let Some(current_loc) = rec.target_path.clone() else {
            skipped_count += 1;
            continue;
        };
        if already_undone.contains(&normalize_path_key(&current_loc)) {
            skipped_count += 1;
            outcomes.push(OrganizeItemOutcome {
                source_path: current_loc,
                target_path: rec.source_path,
                is_dir: rec.is_dir,
                size_bytes: rec.size_bytes,
                status: AuditRecordStatus::Skipped,
                detail: "该条目此前已撤销还原，跳过重复操作".to_string(),
            });
            continue;
        }

        if let PathSafetyVerdict::Blocked { reason, .. } = guard.check_source_path(&current_loc) {
            failed_count += 1;
            let detail = format!("撤销源路径被安全守卫拦截：{reason}");
            outcomes.push(OrganizeItemOutcome {
                source_path: current_loc.clone(),
                target_path: rec.source_path.clone(),
                is_dir: rec.is_dir,
                size_bytes: rec.size_bytes,
                status: AuditRecordStatus::Failed,
                detail: detail.clone(),
            });
            undo_records.push(OperationAuditRecord {
                batch_id: batch_id.to_string(),
                timestamp: OperationAuditRecord::now_timestamp(),
                operation_kind: AuditOperationKind::OrganizeUndo,
                source_path: current_loc,
                target_path: Some(rec.source_path),
                is_dir: rec.is_dir,
                size_bytes: rec.size_bytes,
                original_owner_label: rec.original_owner_label,
                status: AuditRecordStatus::Failed,
                detail,
            });
            continue;
        }

        let cur_path = Path::new(&current_loc);
        let orig_path = Path::new(&rec.source_path);
        if !cur_path.exists() && std::fs::symlink_metadata(cur_path).is_err() {
            failed_count += 1;
            let detail = "当前归档位置已找不到该文件/目录，无法撤销".to_string();
            outcomes.push(OrganizeItemOutcome {
                source_path: current_loc.clone(),
                target_path: rec.source_path.clone(),
                is_dir: rec.is_dir,
                size_bytes: rec.size_bytes,
                status: AuditRecordStatus::Failed,
                detail: detail.clone(),
            });
            undo_records.push(OperationAuditRecord {
                batch_id: batch_id.to_string(),
                timestamp: OperationAuditRecord::now_timestamp(),
                operation_kind: AuditOperationKind::OrganizeUndo,
                source_path: current_loc,
                target_path: Some(rec.source_path),
                is_dir: rec.is_dir,
                size_bytes: rec.size_bytes,
                original_owner_label: rec.original_owner_label,
                status: AuditRecordStatus::Failed,
                detail,
            });
            continue;
        }
        if orig_path.exists() || std::fs::symlink_metadata(orig_path).is_ok() {
            failed_count += 1;
            let detail = "原路径已被新文件或目录占用，拒绝覆盖还原".to_string();
            outcomes.push(OrganizeItemOutcome {
                source_path: current_loc.clone(),
                target_path: rec.source_path.clone(),
                is_dir: rec.is_dir,
                size_bytes: rec.size_bytes,
                status: AuditRecordStatus::Failed,
                detail: detail.clone(),
            });
            undo_records.push(OperationAuditRecord {
                batch_id: batch_id.to_string(),
                timestamp: OperationAuditRecord::now_timestamp(),
                operation_kind: AuditOperationKind::OrganizeUndo,
                source_path: current_loc,
                target_path: Some(rec.source_path),
                is_dir: rec.is_dir,
                size_bytes: rec.size_bytes,
                original_owner_label: rec.original_owner_label,
                status: AuditRecordStatus::Failed,
                detail,
            });
            continue;
        }

        match move_path_safely(cur_path, orig_path, batch_id, idx) {
            Ok(detail) => {
                succeeded_count += 1;
                restored_bytes = restored_bytes.saturating_add(rec.size_bytes);
                outcomes.push(OrganizeItemOutcome {
                    source_path: current_loc.clone(),
                    target_path: rec.source_path.clone(),
                    is_dir: rec.is_dir,
                    size_bytes: rec.size_bytes,
                    status: AuditRecordStatus::Succeeded,
                    detail: detail.clone(),
                });
                undo_records.push(OperationAuditRecord {
                    batch_id: batch_id.to_string(),
                    timestamp: OperationAuditRecord::now_timestamp(),
                    operation_kind: AuditOperationKind::OrganizeUndo,
                    source_path: current_loc,
                    target_path: Some(rec.source_path),
                    is_dir: rec.is_dir,
                    size_bytes: rec.size_bytes,
                    original_owner_label: rec.original_owner_label,
                    status: AuditRecordStatus::Succeeded,
                    detail,
                });
            }
            Err(err) => {
                failed_count += 1;
                let detail = format!("撤销搬回失败：{err}");
                outcomes.push(OrganizeItemOutcome {
                    source_path: current_loc.clone(),
                    target_path: rec.source_path.clone(),
                    is_dir: rec.is_dir,
                    size_bytes: rec.size_bytes,
                    status: AuditRecordStatus::Failed,
                    detail: detail.clone(),
                });
                undo_records.push(OperationAuditRecord {
                    batch_id: batch_id.to_string(),
                    timestamp: OperationAuditRecord::now_timestamp(),
                    operation_kind: AuditOperationKind::OrganizeUndo,
                    source_path: current_loc,
                    target_path: Some(rec.source_path),
                    is_dir: rec.is_dir,
                    size_bytes: rec.size_bytes,
                    original_owner_label: rec.original_owner_label,
                    status: AuditRecordStatus::Failed,
                    detail,
                });
            }
        }
    }

    audit_store.append_records(&undo_records)?;
    let audit_commit = audit_store.commit_to_local_git(&format!(
        "undo({batch_id}): 撤销归档并还原 {succeeded_count} 项"
    ));

    Ok(OrganizeExecutionReport {
        batch_id: batch_id.to_string(),
        succeeded_count,
        skipped_count,
        failed_count,
        moved_bytes: restored_bytes,
        audit_commit,
        outcomes,
    })
}

/// 同卷原子重命名；跨卷采用“复制到临时目标 → 校验完整 → 原子落位 → 移除源”安全路径
fn move_path_safely(src: &Path, dst: &Path, batch_id: &str, idx: usize) -> Result<String> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("创建目标父目录失败: {}", parent.display()))?;
    }

    match std::fs::rename(src, dst) {
        Ok(()) => Ok("同卷原子移动成功".to_string()),
        Err(rename_err) => {
            // 仅在跨卷错误（Windows ERROR_NOT_SAME_DEVICE=17）时走安全复制+校验+删除源
            let is_cross_device = rename_err.raw_os_error() == Some(17)
                || drive_letter_of(&normalize_path_key(&src.to_string_lossy()))
                    != drive_letter_of(&normalize_path_key(&dst.to_string_lossy()));
            if !is_cross_device {
                return Err(rename_err)
                    .with_context(|| format!("重命名 {} -> {} 失败", src.display(), dst.display()));
            }

            let dst_parent = dst
                .parent()
                .ok_or_else(|| anyhow::anyhow!("目标路径缺少父目录"))?;
            let tmp_name = format!(".winatlas_move_{batch_id}_{idx}.tmp");
            let tmp_path = dst_parent.join(tmp_name);

            let (expected_bytes, expected_files) = measure_path_size_safe(src);
            if src.is_dir() {
                copy_dir_recursive_safe(src, &tmp_path)?;
            } else {
                std::fs::copy(src, &tmp_path).with_context(|| {
                    format!("跨卷复制文件到临时位置失败: {}", tmp_path.display())
                })?;
            }

            let (copied_bytes, copied_files) = measure_path_size_safe(&tmp_path);
            if copied_bytes != expected_bytes || copied_files != expected_files {
                let _ = remove_temp_staging(&tmp_path);
                bail!(
                    "跨卷复制完整性校验未通过（期望 {expected_files} 文件/{expected_bytes} B，实际 {copied_files} 文件/{copied_bytes} B），已保留源文件"
                );
            }

            // 落位到最终目标（再次检查防并发同名）
            if dst.exists() {
                let _ = remove_temp_staging(&tmp_path);
                bail!("跨卷落位前目标位置已出现同名项，已中止并保留源文件");
            }
            std::fs::rename(&tmp_path, dst).with_context(|| {
                let _ = remove_temp_staging(&tmp_path);
                format!("跨卷临时目标落位失败: {}", dst.display())
            })?;

            // 目标完整落位后再移除源
            if src.is_dir() {
                std::fs::remove_dir_all(src).with_context(|| {
                    format!(
                        "目标已完整落位到 {}，但清理源目录 {} 失败，请手动核对",
                        dst.display(),
                        src.display()
                    )
                })?;
            } else {
                std::fs::remove_file(src).with_context(|| {
                    format!(
                        "目标已完整落位到 {}，但移除源文件 {} 失败，请手动核对",
                        dst.display(),
                        src.display()
                    )
                })?;
            }

            Ok(format!(
                "跨卷安全移动成功（已校验 {copied_files} 文件 / {}）",
                format_bytes(copied_bytes)
            ))
        }
    }
}

fn copy_dir_recursive_safe(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)?;
        // 严禁跟随符号链接或重解析点
        if crate::actions::safety::is_path_reparse_point(&path) {
            bail!("目录内部包含重解析点/符号链接，拒绝跨卷复制：{}", path.display());
        }
        let target = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_recursive_safe(&path, &target)?;
        } else {
            std::fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

fn remove_temp_staging(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

fn resolve_destination_path(src_raw: &str, req: &OrganizeMoveRequest) -> Option<String> {
    if let Some(dst) = req
        .destination_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(dst.to_string());
    }
    let dir = req
        .destination_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let file_name = Path::new(src_raw).file_name()?;
    let joined: PathBuf = Path::new(dir).join(file_name);
    Some(joined.to_string_lossy().into_owned())
}

fn blocked_item(
    source_path: String,
    destination_path: String,
    original_owner_label: String,
    code: &str,
    reason: String,
) -> OrganizePlanItem {
    OrganizePlanItem {
        source_path,
        destination_path,
        is_dir: false,
        size_bytes: 0,
        file_count: 0,
        cross_volume: false,
        original_owner_label,
        allowed: false,
        block_code: Some(code.to_string()),
        block_reason: Some(reason),
    }
}

/// 统计文件或目录实时体积（跳过重解析点防循环）
pub fn measure_path_size_safe(path: &Path) -> (u64, u64) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return (0, 0);
    };
    if crate::actions::safety::is_path_reparse_point(path) {
        return (0, 0);
    }
    if !meta.is_dir() {
        return (meta.len(), 1);
    }
    let mut total_bytes = 0u64;
    let mut total_files = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if crate::actions::safety::is_path_reparse_point(&p) {
                continue;
            }
            let Ok(m) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if m.is_dir() {
                stack.push(p);
            } else {
                total_bytes = total_bytes.saturating_add(m.len());
                total_files = total_files.saturating_add(1);
            }
        }
    }
    (total_bytes, total_files)
}

fn drive_letter_of(normalized_key: &str) -> Option<u8> {
    let bytes = normalized_key.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        Some(bytes[0].to_ascii_lowercase())
    } else {
        None
    }
}

fn lookup_owner_label(report: Option<&ScanReport>, path: &str) -> String {
    let Some(report) = report else {
        return "未扫描归属".to_string();
    };
    for graph in &report.volume_graphs {
        if let Some(nid) = graph.tree.find_node_by_path(path)
            && let Some(dec) = graph.decision_of(nid)
        {
            return dec.label().to_string();
        }
    }
    let key = normalize_path_key(path);
    if let Some(unit) = report
        .file_units
        .iter()
        .find(|u| normalize_path_key(&u.path) == key)
    {
        return match &unit.ownership {
            FileOwnership::Attributed { app_name, role, .. } => {
                format!("{app_name} · {}", role.label())
            }
            FileOwnership::NonApp { category, .. } => format!("非应用 · {}", category.label()),
        };
    }
    "未在当前扫描清册中命中".to_string()
}

/// FNV-1a 64-bit 稳定摘要指纹（覆盖放行条目数、总字节数与全部源→目标映射）
pub fn compute_stable_digest(seed_parts: &[String]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in seed_parts {
        for &b in part.as_bytes() {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn compute_organize_plan_digest(
    items: &[OrganizePlanItem],
    allowed_count: usize,
    total_allowed_bytes: u64,
) -> String {
    let mut parts = vec![
        format!("organize:{allowed_count}:{total_allowed_bytes}"),
    ];
    for item in items.iter().filter(|i| i.allowed) {
        parts.push(format!(
            "{}=>{}:{}",
            normalize_path_key(&item.source_path),
            normalize_path_key(&item.destination_path),
            item.size_bytes
        ));
    }
    compute_stable_digest(&parts)
}
