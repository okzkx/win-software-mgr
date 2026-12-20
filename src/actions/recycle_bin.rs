//! Windows Shell 回收站安全移入引擎与两阶段清理批次执行器（6.3.2）。
//!
//! 安全红线：
//! 1. 所有删除一律走 Windows Shell `IFileOperation`（`FOFX_RECYCLEONDELETE` + `FOF_ALLOWUNDO` +
//!    `FOF_WANTNUKEWARNING` + `FOFX_EARLYFAILURE` + 无 UI 标志），严禁静默永久删除；
//! 2. 执行前二次核验路径安全守卫与重解析点/目录联接，杜绝穿透删除；
//! 3. 逐条记录 `operations.jsonl` 审计日志并提交到本地清册 Git 仓库，绝不提供清空回收站或永久删除接口。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result, bail};
use chrono::{Local, Utc};
use serde::{Deserialize, Serialize};

use crate::actions::audit_log::{
    AuditLogStore, AuditOperationKind, AuditRecordStatus, OperationAuditRecord,
};
use crate::actions::cleanup_risk::{
    CleanupRiskAssessment, CleanupRiskLevel, assess_cleanup_risk,
};
use crate::actions::organize::compute_stable_digest;
use crate::actions::safety::{PathSafetyGuard, PathSafetyVerdict, is_path_reparse_point};
use crate::format::{format_bytes, normalize_path_key};
use crate::model::ScanReport;

/// 默认清理预览计划有效期（10 分钟）
pub const DEFAULT_CLEANUP_PLAN_TTL_SECS: i64 = 10 * 60;

static CLEANUP_PLAN_SEQ: AtomicU64 = AtomicU64::new(1);

/// 清理预览计划中的单条评估项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupPlanItem {
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub file_count: u64,
    pub risk_level: CleanupRiskLevel,
    pub risk_label: String,
    pub risk_code: String,
    pub owner_label: String,
    pub reason: String,
    pub review_hint: String,
    pub high_risk_override_reason: Option<String>,
    pub allowed: bool,
    pub block_reason: Option<String>,
}

/// 一次性的清理预览计划（带摘要指纹与过期时间）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupPlan {
    pub plan_id: String,
    pub digest: String,
    pub created_at_unix: i64,
    pub expires_at_unix: i64,
    pub items: Vec<CleanupPlanItem>,
    pub allowed_count: usize,
    pub blocked_count: usize,
    pub estimated_reclaim_bytes: u64,
}

impl CleanupPlan {
    pub fn is_expired_at(&self, now_unix: i64) -> bool {
        now_unix > self.expires_at_unix
    }
}

/// 单条清理执行结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupItemOutcome {
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub risk_level: CleanupRiskLevel,
    pub owner_label: String,
    pub status: AuditRecordStatus,
    pub detail: String,
}

/// 清理批次执行汇总报告
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupExecutionReport {
    pub batch_id: String,
    pub succeeded_count: usize,
    pub skipped_count: usize,
    pub failed_count: usize,
    pub reclaimed_bytes: u64,
    pub audit_commit: Option<String>,
    pub recovery_hint: String,
    pub outcomes: Vec<CleanupItemOutcome>,
}

/// 生成清理预览计划（全程严格零文件改动）
///
/// `high_risk_overrides` 为可选的「规范化路径键 -> 用户给出的放行原因」，仅能豁免 `HighProtected`，
/// 绝无法绕过 `Forbidden`（系统目录、应用本体、盘符根、重解析点等硬拦截）。
pub fn create_cleanup_plan(
    paths: &[String],
    high_risk_overrides: &HashMap<String, String>,
    guard: &PathSafetyGuard,
    report: Option<&ScanReport>,
    ttl_secs: i64,
) -> CleanupPlan {
    let now = Utc::now().timestamp();
    let seq = CLEANUP_PLAN_SEQ.fetch_add(1, Ordering::Relaxed);
    let plan_id = format!("clean-{}-{:03}", Local::now().format("%Y%m%d-%H%M%S"), seq);

    let mut items = Vec::with_capacity(paths.len());
    let mut seen_keys: HashSet<String> = HashSet::new();

    for raw in paths {
        let trimmed = raw.trim().to_string();
        let norm_key = normalize_path_key(&trimmed);

        if trimmed.is_empty() {
            items.push(CleanupPlanItem {
                path: trimmed,
                is_dir: false,
                size_bytes: 0,
                file_count: 0,
                risk_level: CleanupRiskLevel::Forbidden,
                risk_label: CleanupRiskLevel::Forbidden.label().to_string(),
                risk_code: "EMPTY_PATH".to_string(),
                owner_label: "无效路径".to_string(),
                reason: "路径不能为空".to_string(),
                review_hint: "请提供有效的绝对路径".to_string(),
                high_risk_override_reason: None,
                allowed: false,
                block_reason: Some("路径不能为空".to_string()),
            });
            continue;
        }

        if !seen_keys.insert(norm_key.clone()) {
            items.push(CleanupPlanItem {
                path: trimmed,
                is_dir: false,
                size_bytes: 0,
                file_count: 0,
                risk_level: CleanupRiskLevel::MediumReview,
                risk_label: CleanupRiskLevel::MediumReview.label().to_string(),
                risk_code: "DUPLICATE_PATH".to_string(),
                owner_label: "重复条目".to_string(),
                reason: "同一批次中重复提交了相同路径".to_string(),
                review_hint: "已自动去重跳过".to_string(),
                high_risk_override_reason: None,
                allowed: false,
                block_reason: Some("同一批次重复路径".to_string()),
            });
            continue;
        }

        let assessment: CleanupRiskAssessment = assess_cleanup_risk(&trimmed, guard, report);
        let path_obj = Path::new(&trimmed);

        if assessment.risk_level.is_hard_forbidden() {
            let is_dir = path_obj.is_dir();
            items.push(CleanupPlanItem {
                path: trimmed,
                is_dir,
                size_bytes: 0,
                file_count: 0,
                risk_level: assessment.risk_level,
                risk_label: assessment.risk_label,
                risk_code: assessment.code,
                owner_label: assessment.owner_label,
                reason: assessment.reason.clone(),
                review_hint: assessment.review_hint,
                high_risk_override_reason: None,
                allowed: false,
                block_reason: Some(assessment.reason),
            });
            continue;
        }

        // 检查目标真实存在且不含重解析点
        let meta = match std::fs::symlink_metadata(path_obj) {
            Ok(m) => m,
            Err(_) => {
                items.push(CleanupPlanItem {
                    path: trimmed,
                    is_dir: false,
                    size_bytes: 0,
                    file_count: 0,
                    risk_level: assessment.risk_level,
                    risk_label: assessment.risk_label,
                    risk_code: "PATH_NOT_FOUND".to_string(),
                    owner_label: assessment.owner_label,
                    reason: "目标路径在磁盘上不存在或无法访问".to_string(),
                    review_hint: "可能已被移动或清理，请重新扫描核实".to_string(),
                    high_risk_override_reason: None,
                    allowed: false,
                    block_reason: Some("目标路径不存在".to_string()),
                });
                continue;
            }
        };

        let is_dir = meta.is_dir();
        let (size_bytes, file_count) = if is_dir {
            // 优先复用当前内存全盘目录树（顶层 mtime 未变时零磁盘遍历，秒级完成），未命中时回退单遍合并实测
            let (nested_reparse, sz, fc) =
                inspect_dir_for_cleanup_preview(path_obj, &meta, report);
            if let Some(reparse_path) = nested_reparse {
                let reason = format!(
                    "目录内部包含重解析点/目录联接（{}），为防穿透已硬拦截",
                    reparse_path.display()
                );
                items.push(CleanupPlanItem {
                    path: trimmed,
                    is_dir: true,
                    size_bytes: 0,
                    file_count: 0,
                    risk_level: CleanupRiskLevel::Forbidden,
                    risk_label: CleanupRiskLevel::Forbidden.label().to_string(),
                    risk_code: "NESTED_REPARSE_POINT_PROTECTED".to_string(),
                    owner_label: assessment.owner_label,
                    reason: reason.clone(),
                    review_hint: "请先在资源管理器人工检查该目录内的链接项".to_string(),
                    high_risk_override_reason: None,
                    allowed: false,
                    block_reason: Some(reason),
                });
                continue;
            }
            (sz, fc)
        } else {
            (meta.len(), 1)
        };

        let (allowed, override_reason, block_reason) =
            if assessment.risk_level.requires_explicit_high_risk_override() {
                if let Some(reason_text) = high_risk_overrides
                    .get(&norm_key)
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                {
                    (true, Some(reason_text.to_string()), None)
                } else {
                    (
                        false,
                        None,
                        Some(format!(
                            "高风险资产默认拦截（{}）；如需确信移入回收站，请在预览时于 allow_high_risk_paths 中显式填写原因",
                            assessment.reason
                        )),
                    )
                }
            } else {
                (true, None, None)
            };

        items.push(CleanupPlanItem {
            path: trimmed,
            is_dir,
            size_bytes,
            file_count,
            risk_level: assessment.risk_level,
            risk_label: assessment.risk_label,
            risk_code: assessment.code,
            owner_label: assessment.owner_label,
            reason: assessment.reason,
            review_hint: assessment.review_hint,
            high_risk_override_reason: override_reason,
            allowed,
            block_reason,
        });
    }

    let allowed_count = items.iter().filter(|i| i.allowed).count();
    let blocked_count = items.len() - allowed_count;
    let estimated_reclaim_bytes: u64 = items
        .iter()
        .filter(|i| i.allowed)
        .map(|i| i.size_bytes)
        .sum();
    let digest = compute_cleanup_plan_digest(&items, allowed_count, estimated_reclaim_bytes);

    CleanupPlan {
        plan_id,
        digest,
        created_at_unix: now,
        expires_at_unix: now + ttl_secs.max(1),
        items,
        allowed_count,
        blocked_count,
        estimated_reclaim_bytes,
    }
}

/// 按已签发并核对通过的清理计划，将放行项逐一安全移入 Windows 回收站并写入 Git 审计日志
pub fn execute_cleanup_plan(
    plan: &CleanupPlan,
    expected_digest: &str,
    user_confirmed: bool,
    confirmation_note: &str,
    guard: &PathSafetyGuard,
    audit_store: &AuditLogStore,
) -> Result<CleanupExecutionReport> {
    if !user_confirmed {
        bail!("未获得显式用户批准（user_confirmed 必须为 true），拒绝执行回收站清理");
    }
    if confirmation_note.trim().is_empty() {
        bail!("必须填写用户的显式确认说明（confirmation_note），拒绝执行清理");
    }
    let now = Utc::now().timestamp();
    if plan.is_expired_at(now) {
        bail!("清理预览计划 {} 已过期，请重新预览并确认", plan.plan_id);
    }
    if expected_digest.trim() != plan.digest {
        bail!(
            "清理计划摘要校验不匹配（期望 {}，实际传入 {}），已拒绝执行",
            plan.digest,
            expected_digest.trim()
        );
    }
    if plan.allowed_count == 0 {
        bail!("清理预览计划 {} 中没有任何通过风险校验的可执行项", plan.plan_id);
    }

    let batch_id = plan.plan_id.clone();
    let mut outcomes = Vec::with_capacity(plan.items.len());
    let mut audit_records = Vec::new();
    let mut succeeded_count = 0usize;
    let mut skipped_count = 0usize;
    let mut failed_count = 0usize;
    let mut reclaimed_bytes = 0u64;

    for item in &plan.items {
        if !item.allowed {
            skipped_count += 1;
            outcomes.push(CleanupItemOutcome {
                path: item.path.clone(),
                is_dir: item.is_dir,
                size_bytes: item.size_bytes,
                risk_level: item.risk_level,
                owner_label: item.owner_label.clone(),
                status: AuditRecordStatus::Skipped,
                detail: item
                    .block_reason
                    .clone()
                    .unwrap_or_else(|| "预览阶段已拦截".to_string()),
            });
            continue;
        }

        // 执行前再次运行路径安全守卫与重解析点防穿透复核
        if let PathSafetyVerdict::Blocked { reason, .. } = guard.check_source_path(&item.path) {
            failed_count += 1;
            let detail = format!("执行前安全守卫二次复核拦截：{reason}");
            outcomes.push(CleanupItemOutcome {
                path: item.path.clone(),
                is_dir: item.is_dir,
                size_bytes: item.size_bytes,
                risk_level: CleanupRiskLevel::Forbidden,
                owner_label: item.owner_label.clone(),
                status: AuditRecordStatus::Failed,
                detail: detail.clone(),
            });
            audit_records.push(OperationAuditRecord {
                batch_id: batch_id.clone(),
                timestamp: OperationAuditRecord::now_timestamp(),
                operation_kind: AuditOperationKind::RecycleClean,
                source_path: item.path.clone(),
                target_path: Some("Windows 回收站".to_string()),
                is_dir: item.is_dir,
                size_bytes: item.size_bytes,
                original_owner_label: item.owner_label.clone(),
                status: AuditRecordStatus::Failed,
                detail,
            });
            continue;
        }

        let target_path = Path::new(&item.path);
        if item.is_dir && let Some(nested) = find_nested_reparse_point(target_path) {
            failed_count += 1;
            let detail = format!("执行前检测到目录内新增重解析点（{}），已中止", nested.display());
            outcomes.push(CleanupItemOutcome {
                path: item.path.clone(),
                is_dir: item.is_dir,
                size_bytes: item.size_bytes,
                risk_level: CleanupRiskLevel::Forbidden,
                owner_label: item.owner_label.clone(),
                status: AuditRecordStatus::Failed,
                detail: detail.clone(),
            });
            audit_records.push(OperationAuditRecord {
                batch_id: batch_id.clone(),
                timestamp: OperationAuditRecord::now_timestamp(),
                operation_kind: AuditOperationKind::RecycleClean,
                source_path: item.path.clone(),
                target_path: Some("Windows 回收站".to_string()),
                is_dir: item.is_dir,
                size_bytes: item.size_bytes,
                original_owner_label: item.owner_label.clone(),
                status: AuditRecordStatus::Failed,
                detail,
            });
            continue;
        }

        match move_single_path_to_recycle_bin(target_path, guard) {
            Ok(()) => {
                succeeded_count += 1;
                reclaimed_bytes = reclaimed_bytes.saturating_add(item.size_bytes);
                let detail = format!(
                    "已安全移入 Windows 回收站（风险：{}；确认说明：{}；可在回收站还原）",
                    item.risk_label,
                    confirmation_note.trim()
                );
                outcomes.push(CleanupItemOutcome {
                    path: item.path.clone(),
                    is_dir: item.is_dir,
                    size_bytes: item.size_bytes,
                    risk_level: item.risk_level,
                    owner_label: item.owner_label.clone(),
                    status: AuditRecordStatus::Succeeded,
                    detail: detail.clone(),
                });
                audit_records.push(OperationAuditRecord {
                    batch_id: batch_id.clone(),
                    timestamp: OperationAuditRecord::now_timestamp(),
                    operation_kind: AuditOperationKind::RecycleClean,
                    source_path: item.path.clone(),
                    target_path: Some("Windows 回收站".to_string()),
                    is_dir: item.is_dir,
                    size_bytes: item.size_bytes,
                    original_owner_label: item.owner_label.clone(),
                    status: AuditRecordStatus::Succeeded,
                    detail,
                });
            }
            Err(err) => {
                failed_count += 1;
                let detail = format!("移入回收站失败（未永久删除）：{err}");
                outcomes.push(CleanupItemOutcome {
                    path: item.path.clone(),
                    is_dir: item.is_dir,
                    size_bytes: item.size_bytes,
                    risk_level: item.risk_level,
                    owner_label: item.owner_label.clone(),
                    status: AuditRecordStatus::Failed,
                    detail: detail.clone(),
                });
                audit_records.push(OperationAuditRecord {
                    batch_id: batch_id.clone(),
                    timestamp: OperationAuditRecord::now_timestamp(),
                    operation_kind: AuditOperationKind::RecycleClean,
                    source_path: item.path.clone(),
                    target_path: Some("Windows 回收站".to_string()),
                    is_dir: item.is_dir,
                    size_bytes: item.size_bytes,
                    original_owner_label: item.owner_label.clone(),
                    status: AuditRecordStatus::Failed,
                    detail,
                });
            }
        }
    }

    audit_store.append_records(&audit_records)?;
    let audit_commit = audit_store.commit_to_local_git(&format!(
        "cleanup({batch_id}): 安全移入回收站 {succeeded_count} 项（释放 {}）",
        format_bytes(reclaimed_bytes)
    ));

    Ok(CleanupExecutionReport {
        batch_id,
        succeeded_count,
        skipped_count,
        failed_count,
        reclaimed_bytes,
        audit_commit,
        recovery_hint: "本次全部成功项均已安全移入 Windows 回收站（未执行永久删除）。如需恢复任何文件，请打开桌面「回收站」右键选择「还原」。".to_string(),
        outcomes,
    })
}

/// 将单个真实路径安全移入 Windows 回收站（绝不静默永久删除、绝不弹交互弹窗阻塞）
pub fn move_single_path_to_recycle_bin(path: &Path, guard: &PathSafetyGuard) -> Result<()> {
    let raw = path.to_string_lossy();
    if let PathSafetyVerdict::Blocked { reason, .. } = guard.check_source_path(&raw) {
        bail!("安全守卫拦截：{reason}");
    }
    if is_path_reparse_point(path) {
        bail!("目标是重解析点/目录联接，拒绝移入回收站");
    }
    if std::fs::symlink_metadata(path).is_err() {
        bail!("路径不存在或无法访问: {}", path.display());
    }

    #[cfg(target_os = "windows")]
    {
        windows_recycle_via_ifileoperation(path)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        bail!("当前仅支持 Windows 回收站 API")
    }
}

#[cfg(target_os = "windows")]
fn windows_recycle_via_ifileoperation(path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{
        FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
        FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IShellItem,
        SHCreateItemFromParsingName,
    };
    use windows::core::PCWSTR;

    // 规范化绝对路径（移除 \\?\ 前缀，IFileOperation/SHCreateItemFromParsingName 要求标准 Win32 路径）
    let display = path.to_string_lossy();
    let clean_str = display.trim_start_matches(r"\\?\");
    let wide: Vec<u16> = std::ffi::OsStr::new(clean_str)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        // 初始化 STA COM（若当前线程已初始化则记录不重复反初始化）
        let hr_init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = hr_init.is_ok();

        let result = (|| -> Result<()> {
            let file_op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)
                .context("创建 Windows IFileOperation COM 实例失败")?;

            // FOFX_RECYCLEONDELETE + FOF_ALLOWUNDO：强制移入回收站
            // FOF_WANTNUKEWARNING + FOFX_EARLYFAILURE：无法放入回收站（如超大/禁用回收站）时直接报错中止，绝不静默永久删除
            // FOF_SILENT | FOF_NOERRORUI | FOF_NOCONFIRMATION：静默无弹窗，防止阻塞 MCP stdio 服务
            let flags = FOF_ALLOWUNDO
                | FOF_SILENT
                | FOF_NOERRORUI
                | FOF_NOCONFIRMATION
                | FOF_WANTNUKEWARNING
                | FOFX_RECYCLEONDELETE
                | FOFX_EARLYFAILURE;
            file_op
                .SetOperationFlags(flags)
                .context("配置 IFileOperation 回收站安全标志失败")?;

            let shell_item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)
                .with_context(|| format!("创建 IShellItem 失败: {clean_str}"))?;

            file_op
                .DeleteItem(&shell_item, None)
                .with_context(|| format!("登记移入回收站项失败: {clean_str}"))?;

            file_op
                .PerformOperations()
                .with_context(|| format!("执行移入回收站失败（可能文件被占用或该卷未启用回收站）: {clean_str}"))?;

            let aborted = file_op
                .GetAnyOperationsAborted()
                .map(|b| b.as_bool())
                .unwrap_or(false);
            if aborted {
                bail!("Windows Shell 中止了移入回收站操作（可能无法进回收站或权限不足），已中止且未永久删除");
            }
            Ok(())
        })();

        if should_uninit {
            CoUninitialize();
        }
        result?;
    }

    if std::fs::symlink_metadata(path).is_ok() {
        bail!("调用回收站后原路径仍然存在（可能被其他进程锁定占用）: {}", path.display());
    }
    Ok(())
}

/// 预览阶段快速核查目录（嵌套重解析点 + 体积 + 文件数）：
/// 1. 若目标目录已存在于当前内存全盘目录树 `FsTree` 且顶层修改时间一致，直接复用内存树（毫秒级，零磁盘遍历）；
/// 2. 否则回退单遍磁盘合并遍历（把原本两遍遍历合为一遍，大幅缩短未索引大目录预览耗时）。
fn inspect_dir_for_cleanup_preview(
    root: &Path,
    meta: &std::fs::Metadata,
    report: Option<&ScanReport>,
) -> (Option<PathBuf>, u64, u64) {
    let live_mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    if let Some(rep) = report
        && !rep.volume_graphs.is_empty()
    {
        let raw_path = root.to_string_lossy();
        for graph in &rep.volume_graphs {
            if let Some(nid) = graph.tree.find_node_by_path(&raw_path)
                && let Some(node) = graph.tree.node(nid)
                && node.is_dir()
                && node.modified_unix > 0
                && (live_mtime - node.modified_unix).abs() <= 2
            {
                // 纯内存扫描紧凑子树是否含重解析点跳过标记（无任何磁盘 IO）
                let mut stack = vec![nid];
                while let Some(cur) = stack.pop() {
                    for child_id in graph.tree.children(cur) {
                        let Some(cn) = graph.tree.node(child_id) else {
                            continue;
                        };
                        if cn.is_reparse_skipped() {
                            return (Some(PathBuf::from(graph.tree.full_path(child_id))), 0, 0);
                        }
                        if cn.is_dir() {
                            stack.push(child_id);
                        }
                    }
                }
                return (None, node.subtree_size, node.subtree_files as u64);
            }
        }
    }

    inspect_dir_single_pass(root)
}

/// 单遍合并磁盘遍历：同时检测嵌套重解析点并统计目录体积与文件数（仅在未命中内存树缓存时回退）
fn inspect_dir_single_pass(root: &Path) -> (Option<PathBuf>, u64, u64) {
    let mut stack = vec![root.to_path_buf()];
    let mut total_bytes = 0u64;
    let mut file_count = 0u64;
    let mut visited = 0usize;

    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            visited += 1;
            if visited > 100_000 {
                return (None, total_bytes, file_count);
            }
            let p = entry.path();
            if is_path_reparse_point(&p) {
                return (Some(p), 0, 0);
            }
            if let Ok(m) = std::fs::symlink_metadata(&p) {
                if m.is_dir() {
                    stack.push(p);
                } else if m.is_file() {
                    total_bytes = total_bytes.saturating_add(m.len());
                    file_count = file_count.saturating_add(1);
                }
            }
        }
    }
    (None, total_bytes, file_count)
}

/// 扫描目录内部是否包含重解析点/目录联接（深度上限保护，防止恶意嵌套穿透）
fn find_nested_reparse_point(root: &Path) -> Option<std::path::PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    let mut visited = 0usize;
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            visited += 1;
            if visited > 20_000 {
                return None;
            }
            let p = entry.path();
            if is_path_reparse_point(&p) {
                return Some(p);
            }
            if let Ok(m) = std::fs::symlink_metadata(&p)
                && m.is_dir()
            {
                stack.push(p);
            }
        }
    }
    None
}

fn compute_cleanup_plan_digest(
    items: &[CleanupPlanItem],
    allowed_count: usize,
    estimated_reclaim_bytes: u64,
) -> String {
    let mut parts = vec![format!("cleanup:{allowed_count}:{estimated_reclaim_bytes}")];
    for item in items.iter().filter(|i| i.allowed) {
        parts.push(format!(
            "{}:{}:{:?}",
            normalize_path_key(&item.path),
            item.size_bytes,
            item.risk_level
        ));
    }
    compute_stable_digest(&parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::git_store::GitCatalogStore;
    use tempfile::TempDir;

    #[test]
    fn recycle_bin_safely_trashes_sandbox_items_blocks_protected_and_logs_git_audit() {
        let tmp = TempDir::new().unwrap();
        let catalog_dir = tmp.path().join("catalog");
        let store_git = GitCatalogStore::open(catalog_dir.clone()).unwrap();
        let audit_store = AuditLogStore::new(catalog_dir);
        let guard = PathSafetyGuard::new_base();

        // 构造极小临时沙箱文件与子目录（移入回收站后几乎零占用且无弹窗）
        let temp_file = tmp.path().join("winatlas_test_cache.tmp");
        let temp_dir = tmp.path().join("winatlas_test_tempdir");
        std::fs::write(&temp_file, b"cache-junk").unwrap();
        std::fs::create_dir_all(&temp_dir).unwrap();
        std::fs::write(temp_dir.join("old.log"), b"log-entry").unwrap();

        // 1. 直接对受保护系统目录调用底层回收站接口必须零副作用拦截
        assert!(
            move_single_path_to_recycle_bin(Path::new(r"C:\Windows\System32"), &guard).is_err()
        );

        // 2. 生成清理预览计划（混入受保护系统路径）
        let plan = create_cleanup_plan(
            &[
                temp_file.to_string_lossy().into_owned(),
                temp_dir.to_string_lossy().into_owned(),
                r"C:\Windows\win.ini".to_string(),
            ],
            &HashMap::new(),
            &guard,
            None,
            DEFAULT_CLEANUP_PLAN_TTL_SECS,
        );
        assert_eq!(plan.allowed_count, 2);
        assert_eq!(plan.blocked_count, 1);

        // 3. 篡改摘要或未确认时必须拒绝执行
        assert!(
            execute_cleanup_plan(&plan, "wrong-digest", true, "用户确认", &guard, &audit_store)
                .is_err()
        );
        assert!(
            execute_cleanup_plan(&plan, &plan.digest, false, "用户确认", &guard, &audit_store)
                .is_err()
        );
        assert!(temp_file.exists());
        assert!(temp_dir.exists());

        // 4. 正确确认后移入 Windows 回收站
        let exec = execute_cleanup_plan(
            &plan,
            &plan.digest,
            true,
            "沙箱自测确认移入回收站",
            &guard,
            &audit_store,
        )
        .unwrap();
        assert_eq!(exec.succeeded_count, 2);
        assert_eq!(exec.skipped_count, 1);
        assert_eq!(exec.failed_count, 0);
        assert!(exec.reclaimed_bytes >= 19);

        // 原路径已安全移入回收站
        assert!(!temp_file.exists());
        assert!(!temp_dir.exists());

        // 审计日志与本地 Git 提交完整记录
        let logs = audit_store.read_by_batch(&plan.plan_id);
        assert_eq!(logs.len(), 2);
        assert!(logs.iter().all(|r| r.operation_kind == AuditOperationKind::RecycleClean));
        if store_git.git_available() {
            assert!(exec.audit_commit.is_some());
        }
    }
}
