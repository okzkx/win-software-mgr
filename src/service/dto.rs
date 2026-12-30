//! 前后端共享 DTO（严格 camelCase 序列化，供 Tauri 命令与 SEP-1865 MCP App UI 共用）。

use serde::{Deserialize, Serialize};

use crate::actions::audit_log::OperationAuditRecord;
use crate::classifier::bloat::{AppOptimizationAdvice, BloatDiagnosticReport};
use crate::classifier::convergence::VolumeConservationSummary;
use crate::fs_tree::{FastChannelStatus, LocalDriveInfo, NodeId, ScanStage};
use crate::model::{
    FileSample, FunctionCategory, GitCommitEntry, GitRepoInfo, InstallSource, NonAppCategory,
    ScanScopeConfig, SnapshotDiff,
};
use crate::prefs::AppPreferences;

/// 24-bit 十六进制色值转为 `#rrggbb`
pub fn hex_color_string(hex: u32) -> String {
    format!("#{:06x}", hex & 0x00FF_FFFF)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryMetaDto {
    pub id: String,
    pub label: String,
    pub short_label: String,
    pub description: String,
    pub accent_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NonAppCategoryMetaDto {
    pub id: String,
    pub label: String,
    pub short_label: String,
    pub description: String,
    pub cleanability_hint: String,
    pub is_cleanup_candidate: bool,
    pub accent_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgressDto {
    pub stage: ScanStage,
    pub stage_index: u8,
    pub stage_label: String,
    pub current_target: String,
    pub scanned_files: u64,
    pub scanned_dirs: u64,
    pub scanned_bytes: u64,
    pub backend_name: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanStatusDto {
    pub is_scanning: bool,
    pub has_report: bool,
    pub revision: u64,
    pub progress: Option<ScanProgressDto>,
    pub last_scan_duration_ms: Option<u64>,
    pub last_scanned_at: Option<String>,
    pub last_error: Option<String>,
    pub status_notice: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FunctionBucketDto {
    pub category: FunctionCategory,
    pub id: String,
    pub label: String,
    pub short_label: String,
    pub accent_hex: String,
    pub app_count: usize,
    pub unit_count: usize,
    pub total_bytes: u64,
    pub file_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NonAppBucketDto {
    pub category: NonAppCategory,
    pub id: String,
    pub label: String,
    pub short_label: String,
    pub accent_hex: String,
    pub is_cleanup_candidate: bool,
    pub unit_count: usize,
    pub total_bytes: u64,
    pub file_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppListItemDto {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub install_source: InstallSource,
    pub install_source_label: String,
    pub function_category: FunctionCategory,
    pub function_label: String,
    pub function_short_label: String,
    pub accent_hex: String,
    pub function_overridden: bool,
    pub install_location: Option<String>,
    pub executable_path: Option<String>,
    pub display_bytes: u64,
    pub attributed_bytes: u64,
    pub attributed_unit_count: usize,
    pub attributed_file_count: u64,
    pub missing_install_dir: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileUnitListItemDto {
    pub id: String,
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub root_label: String,
    pub size_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub modified_timestamp: Option<i64>,
    pub dominant_extension: Option<String>,
    pub is_git_repo: bool,
    pub is_attributed: bool,
    pub owner_label: String,
    pub owner_sub_label: String,
    pub owner_reason: String,
    pub confidence: u8,
    pub accent_hex: String,
    pub app_id: Option<String>,
    pub non_app_category: Option<NonAppCategory>,
    pub is_cleanup_candidate: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeSummaryDto {
    pub volume_idx: usize,
    pub root_path: String,
    pub total_nodes: u64,
    pub total_files: u64,
    pub total_dirs: u64,
    pub access_denied_dirs: u64,
    pub hardlink_saved_bytes: u64,
    pub backend_name: String,
    pub conservation: VolumeConservationSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewDto {
    pub scanned_at: String,
    pub duration_ms: u64,
    pub revision: u64,
    pub total_apps: usize,
    pub portable_count: usize,
    pub git_app_count: usize,
    pub total_git_repos: usize,
    pub total_attributed_bytes: u64,
    pub total_attributed_units: usize,
    pub total_non_app_bytes: u64,
    pub total_non_app_units: usize,
    pub total_cleanup_candidate_bytes: u64,
    pub total_bytes: u64,
    pub total_file_units: usize,
    pub function_buckets: Vec<FunctionBucketDto>,
    pub non_app_buckets: Vec<NonAppBucketDto>,
    /// 按真实文件夹路径汇总的轻量化分布（侧栏与总览快捷跳转用，零用途注释）
    #[serde(default)]
    pub folder_buckets: Vec<FolderBucketDto>,
    pub top_apps: Vec<AppListItemDto>,
    pub top_non_app_units: Vec<FileUnitListItemDto>,
    pub volume_count: usize,
    pub volumes: Vec<VolumeSummaryDto>,
    pub bloat: Option<BloatDiagnosticReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RulesSummaryDto {
    pub app_function_override_count: usize,
    pub path_app_override_count: usize,
    pub path_non_app_override_count: usize,
    pub container_directory_count: usize,
    pub container_directories: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCatalogStateDto {
    pub catalog_dir: String,
    pub cache_dir: String,
    pub git_available: bool,
    pub has_uncommitted: bool,
    pub commits: Vec<GitCommitEntry>,
    pub snapshot_diff: SnapshotDiff,
    pub scope_config: ScanScopeConfig,
    pub available_drives: Vec<LocalDriveInfo>,
    pub fast_channel_status: FastChannelStatus,
    pub rules_summary: RulesSummaryDto,
    pub recent_audit_records: Vec<OperationAuditRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapDto {
    pub app_version: String,
    pub catalog_dir: String,
    pub cache_dir: String,
    pub prefs_dir: String,
    pub preferences: AppPreferences,
    pub scan_status: ScanStatusDto,
    pub overview: Option<OverviewDto>,
    pub catalog_state: GitCatalogStateDto,
    pub function_categories: Vec<CategoryMetaDto>,
    pub non_app_categories: Vec<NonAppCategoryMetaDto>,
    pub mcp_config_snippet: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListAppsReq {
    pub function_category: Option<FunctionCategory>,
    pub install_source: Option<InstallSource>,
    pub query: Option<String>,
    pub sort_by: Option<String>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListAppsDto {
    pub items: Vec<AppListItemDto>,
    pub total_matched: usize,
    pub total_bytes: u64,
    pub max_item_bytes: u64,
    pub has_more: bool,
}

/// 文件夹分组的客观内容类别（仅反映是否含应用或孤立残留，不附加猜测性文件夹用途注释）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderGroupKind {
    Apps,
    Mixed,
    Residue,
    RegistryOnly,
}

/// 侧栏与总览共用的轻量化文件夹汇总项
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderBucketDto {
    pub folder_key: String,
    pub folder_path: String,
    pub group_kind: FolderGroupKind,
    pub is_custom_directory: bool,
    pub app_count: usize,
    pub residue_count: usize,
    pub total_bytes: u64,
}

/// 按文件夹路径聚合后的单个文件夹完整分组
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppFolderGroupDto {
    pub folder_key: String,
    pub folder_path: String,
    pub group_kind: FolderGroupKind,
    pub is_custom_directory: bool,
    pub app_count: usize,
    pub residue_count: usize,
    pub app_bytes: u64,
    pub residue_bytes: u64,
    pub total_bytes: u64,
    pub apps: Vec<AppListItemDto>,
    pub residue_units: Vec<FileUnitListItemDto>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListAppFoldersReq {
    /// 过滤分组类型：`all` | `apps` | `residue` | `custom`
    pub kind_filter: Option<String>,
    /// 指定聚焦单个 folderKey（来自侧栏或总览快捷跳转）
    pub folder_key: Option<String>,
    pub query: Option<String>,
    /// 排序：`size_desc` | `count_desc` | `path_asc`
    pub sort_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListAppFoldersDto {
    pub groups: Vec<AppFolderGroupDto>,
    pub total_folders: usize,
    pub total_apps: usize,
    pub total_residue_units: usize,
    pub total_app_bytes: u64,
    pub total_residue_bytes: u64,
    pub max_item_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListFileUnitsReq {
    pub ownership_filter: Option<String>,
    pub non_app_category: Option<NonAppCategory>,
    pub query: Option<String>,
    pub sort_by: Option<String>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
    pub include_deep_hits: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeepSearchHitDto {
    pub volume_idx: usize,
    pub node_id: NodeId,
    pub name: String,
    pub full_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub owner_label: String,
    pub accent_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListFileUnitsDto {
    pub items: Vec<FileUnitListItemDto>,
    pub total_matched: usize,
    pub total_bytes: u64,
    pub max_item_bytes: u64,
    pub has_more: bool,
    pub deep_hits: Vec<DeepSearchHitDto>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskTreeChildrenReq {
    pub volume_idx: usize,
    pub parent_node_id: Option<NodeId>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskTreeNodeDto {
    pub volume_idx: usize,
    pub node_id: NodeId,
    pub parent_node_id: Option<NodeId>,
    pub name: String,
    pub full_path: String,
    pub is_dir: bool,
    pub has_children: bool,
    pub size_bytes: u64,
    pub file_count: u64,
    pub ratio_of_parent: f32,
    pub badge_text: String,
    pub badge_hex: String,
    pub jump_app_id: Option<String>,
    pub boundary_hint: Option<String>,
    pub is_access_denied: bool,
    pub is_recycle_bin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskTreeChildrenDto {
    pub volume_idx: usize,
    pub parent_node: Option<DiskTreeNodeDto>,
    pub children: Vec<DiskTreeNodeDto>,
    pub total_children: usize,
    pub has_more: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskTreeSearchReq {
    pub volume_idx: usize,
    pub query: String,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskTreeSearchDto {
    pub volume_idx: usize,
    pub query: String,
    pub hits: Vec<DiskTreeNodeDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocatePathDto {
    pub found: bool,
    pub volume_idx: usize,
    pub node_id: NodeId,
    pub ancestor_ids: Vec<NodeId>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleBreakdownDto {
    pub role_label: String,
    pub accent_hex: String,
    pub bytes: u64,
    pub ratio: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnedUnitRowDto {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub role_label: String,
    pub role_hex: String,
    pub confidence: u8,
    pub evidence: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateAppDto {
    pub id: String,
    pub name: String,
    pub function_short_label: String,
    pub accent_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInspectorDto {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub install_source_label: String,
    pub function_category: FunctionCategory,
    pub function_label: String,
    pub accent_hex: String,
    pub function_overridden: bool,
    pub function_reason: String,
    pub install_location: Option<String>,
    pub executable_path: Option<String>,
    pub display_bytes: u64,
    pub attributed_bytes: u64,
    pub estimated_registry_bytes: Option<u64>,
    pub attributed_file_count: u64,
    pub attributed_unit_count: usize,
    pub missing_install_dir: bool,
    pub user_note: Option<String>,
    pub role_breakdown: Vec<RoleBreakdownDto>,
    pub advice: AppOptimizationAdvice,
    pub owned_units: Vec<OwnedUnitRowDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileUnitInspectorDto {
    pub id: String,
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub root_label: String,
    pub size_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub modified_timestamp: Option<i64>,
    pub is_git_repo: bool,
    pub git_info: Option<GitRepoInfo>,
    pub pe_product_name: Option<String>,
    pub pe_company_name: Option<String>,
    pub has_manual_override: bool,
    pub accent_hex: String,
    pub owner_title: String,
    pub owner_desc: String,
    pub owner_hint: String,
    pub linked_app_id: Option<String>,
    pub non_app_category: Option<NonAppCategory>,
    pub top_files: Vec<FileSample>,
    pub candidate_apps: Vec<CandidateAppDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeNodeInspectorDto {
    pub volume_idx: usize,
    pub node_id: NodeId,
    pub name: String,
    pub full_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub modified_timestamp: Option<i64>,
    pub is_access_denied: bool,
    pub is_recycle_bin: bool,
    pub is_container_dir: bool,
    pub has_manual_override: bool,
    pub accent_hex: String,
    pub owner_title: String,
    pub owner_desc: String,
    pub linked_app_id: Option<String>,
    pub non_app_category: Option<NonAppCategory>,
    pub boundary_label: Option<String>,
    pub fingerprint_label: Option<String>,
    pub evidence_chain: Vec<String>,
    pub candidate_apps: Vec<CandidateAppDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitResultDto {
    pub commit: GitCommitEntry,
    pub catalog_state: GitCatalogStateDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportReportDto {
    pub export_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MutationRefreshDto {
    pub notice: String,
    pub overview: Option<OverviewDto>,
    pub catalog_state: GitCatalogStateDto,
}
