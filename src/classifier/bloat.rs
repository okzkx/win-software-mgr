//! 开发构建缓存、跨盘重复大文件、已解压压缩包与回收站/系统保留空间专项只读侦察引擎（步骤 7.2）。
//!
//! 严格只读：仅基于内存紧凑目录树（`FsTree`）与只读文件哈希抽样生成可解释瘦身清单，
//! 绝不自动删除、清空回收站、移动文件或调用外部构建清理命令。

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use chrono::Utc;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::classifier::convergence::{AttributionDecision, VolumeAttributionGraph};
use crate::format::{format_bytes, normalize_path_key, slugify_id};
use crate::fs_tree::{FsTree, LocalDriveInfo, NO_NODE, NodeId};
use crate::model::{AppRecord, AttributionRole, InstallSource};

/// 默认判定“长期沉睡项目”的未修改天数阈值
pub const DEFAULT_DORMANT_DAYS: i64 = 30;

/// 可一键重建的开发构建产物与工具缓存类别
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevCacheKind {
    UnityLibrary,
    RustTarget,
    NodeModules,
    UnrealDerivedCache,
    DotNetObj,
    PackageManagerCache,
    CrashOrMemoryDump,
    RepeatedInstallerTemp,
}

impl DevCacheKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::UnityLibrary => "unity_library",
            Self::RustTarget => "rust_target",
            Self::NodeModules => "node_modules",
            Self::UnrealDerivedCache => "unreal_derived_cache",
            Self::DotNetObj => "dotnet_obj",
            Self::PackageManagerCache => "package_manager_cache",
            Self::CrashOrMemoryDump => "crash_or_memory_dump",
            Self::RepeatedInstallerTemp => "repeated_installer_temp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::UnityLibrary => "Unity Library 缓存",
            Self::RustTarget => "Rust target 构建目录",
            Self::NodeModules => "Node.js 依赖目录 (node_modules)",
            Self::UnrealDerivedCache => "Unreal 中间/派生缓存",
            Self::DotNetObj => ".NET/C++ obj 构建目录",
            Self::PackageManagerCache => "开发包管理器全局缓存",
            Self::CrashOrMemoryDump => "崩溃转储与内存快照",
            Self::RepeatedInstallerTemp => "Temp 重复安装器临时残骸",
        }
    }

    pub fn rebuild_hint(self) -> &'static str {
        match self {
            Self::UnityLibrary => "Unity 打开工程时可自动重新导入重建；沉睡项目移入回收站最省空间",
            Self::RustTarget => "属于 Cargo 编译中间产物，下次 cargo build 自动重建（建议优先清理长期未改动项目）",
            Self::NodeModules => "前端依赖目录，存在 package.json/锁文件时可通过 npm/pnpm install 重建",
            Self::UnrealDerivedCache => "Unreal 引擎派生缓存/中间文件，重开工程可重新生成",
            Self::DotNetObj => "编译中间 obj 目录，重新编译自动生成",
            Self::PackageManagerCache => "包管理器下载缓存（Cargo/Gradle/pip/npm/uv/NuGet），清理后按需重新拉取",
            Self::CrashOrMemoryDump => "程序崩溃堆转储或内存剖析快照（.hprof/.dmp/.mdmp/.snap），排查完问题即可安全移入回收站",
            Self::RepeatedInstallerTemp => "系统 Temp 目录中残留的大批量重复安装器临时文件/目录，通常可安全移入回收站",
        }
    }
}

/// 单条开发构建缓存 / 崩溃转储 / 重复安装器临时残骸侦察条目
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevCacheEntry {
    pub kind: DevCacheKind,
    pub kind_label: String,
    pub path: String,
    pub volume_root: String,
    pub is_dir: bool,
    pub project_root: Option<String>,
    pub project_name: Option<String>,
    pub size_bytes: u64,
    pub file_count: u64,
    pub last_modified_unix: Option<i64>,
    pub age_days: Option<i64>,
    pub is_dormant: bool,
    pub activity_label: String,
    pub rebuild_hint: String,
}

/// 开发构建缓存专项侦察选项
#[derive(Debug, Clone, Copy)]
pub struct DevCacheScanOptions {
    /// 最小纳入体积（字节，默认 10 MB）
    pub min_size_bytes: u64,
    /// 超过多少天未修改视为“长期沉睡项目”（默认 30 天）
    pub dormant_days: i64,
    /// 最多返回条目数
    pub limit: usize,
    /// 当前 Unix 秒时间戳（便于单元测试固定时钟）
    pub now_unix: i64,
}

impl Default for DevCacheScanOptions {
    fn default() -> Self {
        Self {
            min_size_bytes: 10 * 1024 * 1024,
            dormant_days: DEFAULT_DORMANT_DAYS,
            limit: 100,
            now_unix: Utc::now().timestamp(),
        }
    }
}

/// 在全盘归属图上只读侦察开发构建产物、全局包缓存、崩溃转储与 Temp 重复安装器残骸
pub fn scan_dev_build_caches(
    graphs: &[VolumeAttributionGraph],
    opts: DevCacheScanOptions,
) -> Vec<DevCacheEntry> {
    let mut results: Vec<DevCacheEntry> = Vec::new();
    let mut covered_dir_ids: Vec<HashSet<NodeId>> = vec![HashSet::new(); graphs.len()];

    for (vol_idx, graph) in graphs.iter().enumerate() {
        let tree = &graph.tree;
        if tree.is_empty() {
            continue;
        }

        // 记录已经被更外层开发缓存覆盖的目录，避免 node_modules 嵌套 node_modules 或 target 内重复上榜
        let covered = &mut covered_dir_ids[vol_idx];

        // 额外统计 Temp 目录下的重复 VS/安装器临时文件桶（按目录内同体积或同特征前缀归组）
        let mut temp_vs_groups: HashMap<(NodeId, u64), Vec<NodeId>> = HashMap::new();

        for idx in 1..tree.len() {
            let id = idx as NodeId;
            let Some(node) = tree.node(id) else {
                continue;
            };
            // 跳过回收站与无权限区
            if graph
                .decision_of(id)
                .is_some_and(|d| d.is_recycle_bin() || matches!(d, AttributionDecision::AccessDenied { .. }))
            {
                continue;
            }
            if node.parent != NO_NODE && covered.contains(&node.parent) {
                if node.is_dir() {
                    covered.insert(id);
                }
                continue;
            }

            if node.is_dir() {
                if node.subtree_size < opts.min_size_bytes {
                    continue;
                }
                let name_low = tree.node_name(id).to_ascii_lowercase();
                if let Some((kind, proj_id_opt)) = detect_dev_cache_dir(tree, id, &name_low) {
                    covered.insert(id);
                    let (project_root, project_name, ref_mtime) = match proj_id_opt {
                        Some(pid) => (
                            Some(tree.full_path(pid)),
                            Some(tree.node_name(pid).to_string()),
                            estimate_project_last_modified(tree, pid, id),
                        ),
                        None => (
                            None,
                            None,
                            (node.modified_unix > 0).then_some(node.modified_unix),
                        ),
                    };
                    let age_days = ref_mtime.map(|ts| ((opts.now_unix - ts).max(0)) / 86_400);
                    let is_dormant = age_days.is_some_and(|d| d >= opts.dormant_days);
                    let activity_label = match age_days {
                        Some(d) if d >= opts.dormant_days => {
                            format!("长期沉睡（已 {d} 天未改动，建议优先清理）")
                        }
                        Some(d) => format!("活跃项目（近 {d} 天有改动）"),
                        None => "时间未知".to_string(),
                    };

                    results.push(DevCacheEntry {
                        kind,
                        kind_label: kind.label().to_string(),
                        path: tree.full_path(id),
                        volume_root: tree.root_path.clone(),
                        is_dir: true,
                        project_root,
                        project_name,
                        size_bytes: node.subtree_size,
                        file_count: node.subtree_files as u64,
                        last_modified_unix: ref_mtime,
                        age_days,
                        is_dormant,
                        activity_label,
                        rebuild_hint: kind.rebuild_hint().to_string(),
                    });
                }
            } else {
                // 1. 崩溃堆转储与内存剖析快照（.hprof/.dmp/.mdmp/.snap）
                let name = tree.node_name(id);
                let name_low = name.to_ascii_lowercase();
                if node.own_size >= opts.min_size_bytes
                    && is_crash_or_memory_dump_name(&name_low)
                {
                    let mtime = (node.modified_unix > 0).then_some(node.modified_unix);
                    let age_days = mtime.map(|ts| ((opts.now_unix - ts).max(0)) / 86_400);
                    let is_dormant = age_days.is_some_and(|d| d >= opts.dormant_days);
                    results.push(DevCacheEntry {
                        kind: DevCacheKind::CrashOrMemoryDump,
                        kind_label: DevCacheKind::CrashOrMemoryDump.label().to_string(),
                        path: tree.full_path(id),
                        volume_root: tree.root_path.clone(),
                        is_dir: false,
                        project_root: None,
                        project_name: None,
                        size_bytes: node.own_size,
                        file_count: 1,
                        last_modified_unix: mtime,
                        age_days,
                        is_dormant,
                        activity_label: match age_days {
                            Some(d) => format!("生成于 {d} 天前"),
                            None => "单次转储文件".to_string(),
                        },
                        rebuild_hint: DevCacheKind::CrashOrMemoryDump.rebuild_hint().to_string(),
                    });
                    continue;
                }

                // 2. 检查位于 Temp 目录内的大体积重复 VS/安装器临时残骸（单文件 >= 10 MB 且同尺寸出现多次）
                if node.own_size >= 10 * 1024 * 1024
                    && !node.is_hardlink_deduped()
                    && is_vs_or_installer_temp_file(&name_low)
                    && let Some(temp_root) = find_ancestor_temp_dir(tree, id)
                {
                    temp_vs_groups
                        .entry((temp_root, node.own_size))
                        .or_default()
                        .push(id);
                }
            }
        }

        // 将 Temp 目录中出现 >= 3 份的同体积安装器残骸汇总成专项条目
        for ((temp_root, single_size), ids) in temp_vs_groups {
            if ids.len() < 3 {
                continue;
            }
            let total_bytes = single_size.saturating_mul(ids.len() as u64);
            if total_bytes < opts.min_size_bytes {
                continue;
            }
            let sample_name = tree.node_name(ids[0]);
            let latest_mtime = ids
                .iter()
                .filter_map(|&nid| tree.node(nid).map(|n| n.modified_unix))
                .filter(|&t| t > 0)
                .max();
            let age_days = latest_mtime.map(|ts| ((opts.now_unix - ts).max(0)) / 86_400);
            results.push(DevCacheEntry {
                kind: DevCacheKind::RepeatedInstallerTemp,
                kind_label: DevCacheKind::RepeatedInstallerTemp.label().to_string(),
                path: tree.full_path(temp_root),
                volume_root: tree.root_path.clone(),
                is_dir: true,
                project_root: None,
                project_name: Some(format!("{} 份重复安装器残骸（样本：{}）", ids.len(), sample_name)),
                size_bytes: total_bytes,
                file_count: ids.len() as u64,
                last_modified_unix: latest_mtime,
                age_days,
                is_dormant: true,
                activity_label: format!("共发现 {} 份同体积重复临时文件", ids.len()),
                rebuild_hint: DevCacheKind::RepeatedInstallerTemp.rebuild_hint().to_string(),
            });
        }
    }

    results.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| b.is_dormant.cmp(&a.is_dormant))
            .then_with(|| a.path.cmp(&b.path))
    });
    results.truncate(opts.limit);
    results
}

fn detect_dev_cache_dir(
    tree: &FsTree,
    dir_id: NodeId,
    name_low: &str,
) -> Option<(DevCacheKind, Option<NodeId>)> {
    let parent_id = tree.node(dir_id)?.parent;
    let has_parent = parent_id != NO_NODE;

    // 1. Unity 工程 Library/
    if name_low == "library"
        && has_parent
        && has_child_named(tree, parent_id, "assets")
        && has_child_named(tree, parent_id, "projectsettings")
    {
        return Some((DevCacheKind::UnityLibrary, Some(parent_id)));
    }

    // 2. Rust target/
    if name_low == "target"
        && has_parent
        && (has_child_named(tree, parent_id, "cargo.toml")
            || has_child_named(tree, dir_id, "cachedir.tag")
            || (has_child_named(tree, dir_id, "debug") && has_child_named(tree, parent_id, "src"))
            || (has_child_named(tree, dir_id, "release") && has_child_named(tree, parent_id, "src")))
    {
        return Some((DevCacheKind::RustTarget, Some(parent_id)));
    }

    // 3. Node.js node_modules/
    if name_low == "node_modules" {
        let proj = if has_parent && has_child_named(tree, parent_id, "package.json") {
            Some(parent_id)
        } else {
            None
        };
        return Some((DevCacheKind::NodeModules, proj));
    }

    // 4. Unreal Engine DerivedDataCache / Intermediate
    if matches!(name_low, "deriveddatacache" | "intermediate")
        && has_parent
        && (has_child_with_suffix(tree, parent_id, ".uproject")
            || has_child_named(tree, parent_id, "content")
            || has_child_named(tree, parent_id, "engine"))
    {
        return Some((DevCacheKind::UnrealDerivedCache, Some(parent_id)));
    }

    // 5. .NET / C++ obj 构建目录
    if name_low == "obj"
        && has_parent
        && (has_child_with_suffix(tree, parent_id, ".csproj")
            || has_child_with_suffix(tree, parent_id, ".sln")
            || has_child_with_suffix(tree, parent_id, ".vcxproj"))
    {
        return Some((DevCacheKind::DotNetObj, Some(parent_id)));
    }

    // 6. 全局包管理器缓存（Cargo/Gradle/pip/npm/uv/NuGet/go-build/pnpm）
    let full_norm = normalize_path_key(&tree.full_path(dir_id));
    if is_global_package_cache_path(&full_norm, name_low) {
        return Some((DevCacheKind::PackageManagerCache, None));
    }

    None
}

fn is_global_package_cache_path(norm: &str, name_low: &str) -> bool {
    if matches!(name_low, "npm-cache" | "go-build") {
        return true;
    }
    norm.ends_with(r"\.cargo\registry")
        || norm.ends_with(r"\.cargo\git")
        || norm.ends_with(r"\.gradle\caches")
        || norm.ends_with(r"\.nuget\packages")
        || norm.ends_with(r"\pip\cache")
        || norm.ends_with(r"\uv\cache")
        || norm.ends_with(r"\pnpm\store")
        || norm.ends_with(r"\yarn\cache")
}

fn is_crash_or_memory_dump_name(name_low: &str) -> bool {
    name_low.ends_with(".hprof")
        || name_low.ends_with(".dmp")
        || name_low.ends_with(".mdmp")
        || name_low.ends_with(".snap")
}

fn is_vs_or_installer_temp_file(name_low: &str) -> bool {
    name_low.contains("vs_")
        || name_low.contains("visualstudio")
        || name_low.contains("dd_setup")
        || name_low.contains("installer")
        || name_low.contains("setup")
        || name_low.ends_with(".exe")
        || name_low.ends_with(".msi")
        || name_low.ends_with(".cab")
}

fn find_ancestor_temp_dir(tree: &FsTree, id: NodeId) -> Option<NodeId> {
    let mut cur = tree.node(id)?.parent;
    let mut hops = 0u8;
    while cur != NO_NODE && hops < 4 {
        let cname = tree.node_name(cur).to_ascii_lowercase();
        if cname == "temp" || cname == "tmp" {
            return Some(cur);
        }
        cur = tree.node(cur)?.parent;
        hops += 1;
    }
    None
}

/// 估算工程最近活跃修改时间：综合项目根目录、直属源码子项（避开缓存目录自身）的最大修改时间
fn estimate_project_last_modified(
    tree: &FsTree,
    project_id: NodeId,
    exclude_cache_id: NodeId,
) -> Option<i64> {
    let mut latest = tree
        .node(project_id)
        .map(|n| n.modified_unix)
        .filter(|&t| t > 0)
        .unwrap_or(0);

    for cid in tree.children(project_id) {
        if cid == exclude_cache_id {
            continue;
        }
        let cname = tree.node_name(cid).to_ascii_lowercase();
        if matches!(cname.as_str(), ".git" | "target" | "library" | "node_modules") {
            continue;
        }
        if let Some(cn) = tree.node(cid) {
            if cn.modified_unix > latest {
                latest = cn.modified_unix;
            }
            if cn.is_dir() {
                for grand in tree.children(cid).take(64) {
                    if let Some(gn) = tree.node(grand)
                        && gn.modified_unix > latest
                    {
                        latest = gn.modified_unix;
                    }
                }
            }
        }
    }

    (latest > 0).then_some(latest)
}

fn has_child_named(tree: &FsTree, parent: NodeId, target_low: &str) -> bool {
    tree.children(parent)
        .any(|c| tree.node_name(c).eq_ignore_ascii_case(target_low))
}

fn has_child_with_suffix(tree: &FsTree, parent: NodeId, suffix_low: &str) -> bool {
    tree.children(parent)
        .any(|c| tree.node_name(c).to_ascii_lowercase().ends_with(suffix_low))
}

// ============================================================================
// 7.2.2：跨盘重复大文件、分卷压缩包完整分组与“已解压压缩包”对照侦察
// ============================================================================

/// 默认跨盘重复大文件与已解压压缩包侦察体积门槛（50 MB）
pub const DEFAULT_DUPLICATE_MIN_BYTES: u64 = 50 * 1024 * 1024;

/// 跨盘重复大文件侦察参数
#[derive(Debug, Clone, Copy)]
pub struct DuplicateScanOptions {
    pub min_size_bytes: u64,
    pub limit: usize,
    /// 最多参与读盘校验的同体积候选文件数，保证全盘侦察控制在秒级
    pub max_hash_candidates: usize,
}

impl Default for DuplicateScanOptions {
    fn default() -> Self {
        Self {
            min_size_bytes: DEFAULT_DUPLICATE_MIN_BYTES,
            limit: 50,
            max_hash_candidates: 2000,
        }
    }
}

/// 一组完全一致的重复大文件（自动跳过硬链接与回收站）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateFileGroup {
    pub file_size: u64,
    pub copy_count: usize,
    pub reclaimable_bytes: u64,
    pub content_hash: String,
    pub spans_multiple_drives: bool,
    pub paths: Vec<String>,
}

/// 分卷压缩包完整分组（如 `.7z.001/.7z.002`、`.part1.rar/.part2.rar`）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitArchiveGroup {
    pub base_name: String,
    pub directory: String,
    pub part_count: usize,
    pub total_bytes: u64,
    pub parts: Vec<String>,
    pub matched_extracted_dir: Option<String>,
    pub matched_extracted_bytes: Option<u64>,
}

/// 旁边已存在同名/高相似解压目录的压缩包候选（只提示人工核对，绝不自动删除）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedArchiveCandidate {
    pub archive_path: String,
    pub archive_name: String,
    pub archive_size_bytes: u64,
    pub is_split_archive: bool,
    pub part_count: usize,
    pub all_archive_paths: Vec<String>,
    pub extracted_dir_path: String,
    pub extracted_dir_bytes: u64,
    pub extracted_file_count: u64,
    pub review_hint: String,
}

/// 压缩包专项侦察结果（分卷分组 + 已解压压缩包对照）
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveDiagnosticResult {
    pub split_archive_groups: Vec<SplitArchiveGroup>,
    pub extracted_archive_candidates: Vec<ExtractedArchiveCandidate>,
}

/// 利用全盘目录树进行两级快速重复大文件侦察（体积分桶 -> 首尾中局部指纹 -> 全量流式校验，自动跳过硬链接与回收站）
pub fn scan_duplicate_large_files(
    graphs: &[VolumeAttributionGraph],
    opts: DuplicateScanOptions,
) -> Vec<DuplicateFileGroup> {
    if graphs.is_empty() || opts.limit == 0 {
        return Vec::new();
    }

    // 阶段 1：零读盘按精确文件字节大小分桶
    let mut size_buckets: HashMap<u64, Vec<(String, String)>> = HashMap::new();
    for graph in graphs {
        let tree = &graph.tree;
        for idx in 1..tree.len() {
            let id = idx as NodeId;
            let Some(node) = tree.node(id) else {
                continue;
            };
            if node.is_dir() || node.own_size < opts.min_size_bytes || node.is_hardlink_deduped() {
                continue;
            }
            if graph.decision_of(id).is_some_and(|d| {
                d.is_recycle_bin() || matches!(d, AttributionDecision::AccessDenied { .. })
            }) {
                continue;
            }
            let full_path = tree.full_path(id);
            let norm = normalize_path_key(&full_path);
            if is_skipped_duplicate_system_path(&norm) {
                continue;
            }
            size_buckets
                .entry(node.own_size)
                .or_default()
                .push((full_path, tree.root_path.clone()));
        }
    }

    // 仅保留至少 2 份同体积文件的桶，并按潜在可释放空间降序截断候选数
    let mut candidate_buckets: Vec<(u64, Vec<(String, String)>)> = size_buckets
        .into_iter()
        .filter(|(_, list)| list.len() >= 2)
        .collect();
    candidate_buckets.sort_by(|a, b| {
        let ra = a.0.saturating_mul((a.1.len() - 1) as u64);
        let rb = b.0.saturating_mul((b.1.len() - 1) as u64);
        rb.cmp(&ra).then_with(|| b.0.cmp(&a.0))
    });

    let mut flat_candidates: Vec<(u64, String, String)> = Vec::new();
    for (sz, list) in candidate_buckets {
        if flat_candidates.len() + list.len() > opts.max_hash_candidates && !flat_candidates.is_empty() {
            break;
        }
        for (path, vol) in list {
            flat_candidates.push((sz, path, vol));
        }
    }

    if flat_candidates.is_empty() {
        return Vec::new();
    }

    // 阶段 2：并发计算首/中/尾局部采样指纹（各 64 KB）
    let partial_hits: Vec<(u64, (u64, u64), String, String)> = flat_candidates
        .into_par_iter()
        .filter_map(|(sz, path, vol)| {
            let sig = compute_partial_file_signature(Path::new(&path), sz)?;
            Some((sz, sig, path, vol))
        })
        .collect();

    type PartialSigKey = (u64, u64, u64);
    let mut partial_buckets: HashMap<PartialSigKey, Vec<(String, String)>> = HashMap::new();
    for (sz, (h1, h2), path, vol) in partial_hits {
        partial_buckets
            .entry((sz, h1, h2))
            .or_default()
            .push((path, vol));
    }

    let full_check_items: Vec<(u64, String, String)> = partial_buckets
        .into_iter()
        .filter(|(_, list)| list.len() >= 2)
        .flat_map(|((sz, _, _), list)| list.into_iter().map(move |(p, v)| (sz, p, v)))
        .collect();

    if full_check_items.is_empty() {
        return Vec::new();
    }

    // 阶段 3：仅对局部指纹冲突项做全量流式校验与 NTFS 物理文件编号二次硬链接去重
    struct VerifiedDupFile {
        size: u64,
        digest: String,
        path: String,
        volume: String,
        phys_id: Option<(u32, u64)>,
    }

    let verified: Vec<VerifiedDupFile> = full_check_items
        .into_par_iter()
        .filter_map(|(size, path, volume)| {
            let p = Path::new(&path);
            let digest = compute_full_file_digest_hex(p)?;
            let phys_id = read_physical_file_id(p);
            Some(VerifiedDupFile {
                size,
                digest,
                path,
                volume,
                phys_id,
            })
        })
        .collect();

    let mut full_buckets: HashMap<(u64, String), Vec<VerifiedDupFile>> = HashMap::new();
    for item in verified {
        full_buckets
            .entry((item.size, item.digest.clone()))
            .or_default()
            .push(item);
    }

    let mut groups: Vec<DuplicateFileGroup> = Vec::new();
    for ((file_size, content_hash), mut entries) in full_buckets {
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        let mut seen_phys: HashSet<(u32, u64)> = HashSet::new();
        let mut seen_paths: HashSet<String> = HashSet::new();
        let mut distinct_paths: Vec<String> = Vec::new();
        let mut drives: HashSet<String> = HashSet::new();

        for item in entries {
            if let Some(pid) = item.phys_id
                && !seen_phys.insert(pid)
            {
                // 同一物理文件的硬链接副本，跳过不报重复
                continue;
            }
            if seen_paths.insert(normalize_path_key(&item.path)) {
                drives.insert(item.volume.to_ascii_uppercase());
                distinct_paths.push(item.path);
            }
        }

        if distinct_paths.len() >= 2 {
            let copy_count = distinct_paths.len();
            let reclaimable_bytes = file_size.saturating_mul((copy_count - 1) as u64);
            groups.push(DuplicateFileGroup {
                file_size,
                copy_count,
                reclaimable_bytes,
                content_hash,
                spans_multiple_drives: drives.len() >= 2,
                paths: distinct_paths,
            });
        }
    }

    groups.sort_by(|a, b| {
        b.reclaimable_bytes
            .cmp(&a.reclaimable_bytes)
            .then_with(|| b.file_size.cmp(&a.file_size))
            .then_with(|| a.paths.first().cmp(&b.paths.first()))
    });
    groups.truncate(opts.limit);
    groups
}

/// 纯内存只读侦察分卷压缩包完整分组与“同目录已存在同名/高相似解压目录”的压缩包候选
pub fn scan_archives_and_extracted_pairs(
    graphs: &[VolumeAttributionGraph],
    min_archive_bytes: u64,
    limit: usize,
) -> ArchiveDiagnosticResult {
    let mut split_groups: Vec<SplitArchiveGroup> = Vec::new();
    let mut extracted_candidates: Vec<ExtractedArchiveCandidate> = Vec::new();

    for graph in graphs {
        let tree = &graph.tree;
        for dir_idx in 0..tree.len() {
            let dir_id = dir_idx as NodeId;
            let Some(dir_node) = tree.node(dir_id) else {
                continue;
            };
            if !dir_node.is_dir() {
                continue;
            }
            if graph.decision_of(dir_id).is_some_and(|d| {
                d.is_recycle_bin() || matches!(d, AttributionDecision::AccessDenied { .. })
            }) {
                continue;
            }

            let mut subdirs: Vec<(NodeId, String, String, u64, u64)> = Vec::new();
            let mut standalone_archives: Vec<(NodeId, String, String, u64)> = Vec::new();
            struct SplitGroupAcc {
                display_stem: String,
                parts: Vec<(String, String, u64)>,
            }
            let mut split_map: HashMap<String, SplitGroupAcc> = HashMap::new();
            let mut has_r_volumes: HashSet<String> = HashSet::new();

            for cid in tree.children(dir_id) {
                let Some(cn) = tree.node(cid) else {
                    continue;
                };
                let cname = tree.node_name(cid);
                if cn.is_dir() {
                    if cn.subtree_files > 0 && cn.subtree_size > 0 {
                        subdirs.push((
                            cid,
                            cname.to_string(),
                            normalize_archive_match_key(cname),
                            cn.subtree_size,
                            cn.subtree_files as u64,
                        ));
                    }
                    continue;
                }

                if let Some((group_key, display_stem, is_r_series)) = parse_split_archive_part(cname) {
                    if is_r_series {
                        has_r_volumes.insert(group_key.clone());
                    }
                    split_map
                        .entry(group_key)
                        .or_insert_with(|| SplitGroupAcc {
                            display_stem,
                            parts: Vec::new(),
                        })
                        .parts
                        .push((cname.to_string(), tree.full_path(cid), cn.own_size));
                } else if let Some(stem) = parse_standalone_archive_stem(cname) {
                    standalone_archives.push((cid, cname.to_string(), stem, cn.own_size));
                }
            }

            // 把配合 `.r00`/`.r01` 的主 `.rar` 文件合并进同一个分卷组
            if !has_r_volumes.is_empty() {
                standalone_archives.retain(|&(cid, ref cname, ref stem, sz)| {
                    let low = cname.to_ascii_lowercase();
                    if low.ends_with(".rar") {
                        let key = format!("{}.rar", stem.to_ascii_lowercase());
                        if has_r_volumes.contains(&key)
                            && let Some(entry) = split_map.get_mut(&key)
                        {
                            entry.parts.push((cname.clone(), tree.full_path(cid), sz));
                            return false;
                        }
                    }
                    true
                });
            }

            let dir_path = tree.full_path(dir_id);
            for (group_key, acc) in split_map {
                let display_stem = acc.display_stem;
                let mut parts = acc.parts;
                parts.sort_by(|a, b| a.0.cmp(&b.0));
                let total_bytes: u64 = parts.iter().map(|(_, _, s)| *s).sum();
                if total_bytes < min_archive_bytes {
                    continue;
                }
                let part_paths: Vec<String> = parts.iter().map(|(_, p, _)| p.clone()).collect();
                let matched_dir = find_matching_extracted_dir(&display_stem, total_bytes, &subdirs, tree);

                if let Some((ext_path, ext_bytes, ext_files)) = &matched_dir {
                    extracted_candidates.push(ExtractedArchiveCandidate {
                        archive_path: part_paths[0].clone(),
                        archive_name: group_key.clone(),
                        archive_size_bytes: total_bytes,
                        is_split_archive: true,
                        part_count: part_paths.len(),
                        all_archive_paths: part_paths.clone(),
                        extracted_dir_path: ext_path.clone(),
                        extracted_dir_bytes: *ext_bytes,
                        extracted_file_count: *ext_files,
                        review_hint: format!(
                            "同目录已存在同名/高相似解压目录（{} 个文件），请核对解压内容完整后再决定是否将整套 {} 个分卷移入回收站",
                            ext_files,
                            part_paths.len()
                        ),
                    });
                }

                split_groups.push(SplitArchiveGroup {
                    base_name: group_key,
                    directory: dir_path.clone(),
                    part_count: part_paths.len(),
                    total_bytes,
                    parts: part_paths,
                    matched_extracted_dir: matched_dir.as_ref().map(|(p, _, _)| p.clone()),
                    matched_extracted_bytes: matched_dir.as_ref().map(|(_, b, _)| *b),
                });
            }

            // 单文件压缩包检查是否已有同名/高相似解压目录
            for (cid, cname, stem, sz) in standalone_archives {
                if sz < min_archive_bytes {
                    continue;
                }
                if let Some((ext_path, ext_bytes, ext_files)) =
                    find_matching_extracted_dir(&stem, sz, &subdirs, tree)
                {
                    let full_path = tree.full_path(cid);
                    extracted_candidates.push(ExtractedArchiveCandidate {
                        archive_path: full_path.clone(),
                        archive_name: cname,
                        archive_size_bytes: sz,
                        is_split_archive: false,
                        part_count: 1,
                        all_archive_paths: vec![full_path],
                        extracted_dir_path: ext_path,
                        extracted_dir_bytes: ext_bytes,
                        extracted_file_count: ext_files,
                        review_hint: format!(
                            "同目录已存在同名/高相似解压目录（{} 个文件），请确认已解压完整后再考虑将原压缩包移入回收站",
                            ext_files
                        ),
                    });
                }
            }
        }
    }

    split_groups.sort_by(|a, b| b.total_bytes.cmp(&a.total_bytes).then_with(|| a.base_name.cmp(&b.base_name)));
    split_groups.truncate(limit);

    extracted_candidates.sort_by(|a, b| {
        b.archive_size_bytes
            .cmp(&a.archive_size_bytes)
            .then_with(|| a.archive_path.cmp(&b.archive_path))
    });
    extracted_candidates.truncate(limit);

    ArchiveDiagnosticResult {
        split_archive_groups: split_groups,
        extracted_archive_candidates: extracted_candidates,
    }
}

fn find_matching_extracted_dir(
    archive_stem: &str,
    archive_bytes: u64,
    subdirs: &[(NodeId, String, String, u64, u64)],
    tree: &FsTree,
) -> Option<(String, u64, u64)> {
    let arch_key = normalize_archive_match_key(archive_stem);
    if arch_key.len() < 3 {
        return None;
    }
    let min_extracted = (archive_bytes / 4).clamp(1, 1024 * 1024);
    let mut best: Option<(u8, u64, NodeId, u64)> = None;
    for &(dir_id, ref raw_name, ref dir_key, dir_bytes, dir_files) in subdirs {
        if dir_bytes < min_extracted || dir_key.len() < 3 {
            continue;
        }
        let score = if raw_name.eq_ignore_ascii_case(archive_stem) {
            3u8
        } else if dir_key == &arch_key {
            2u8
        } else if (arch_key.len() >= 6 && dir_key.len() >= 6)
            && (arch_key.starts_with(dir_key.as_str()) || dir_key.starts_with(arch_key.as_str()))
        {
            1u8
        } else {
            0u8
        };
        if score > 0
            && best
                .as_ref()
                .is_none_or(|b| (score, dir_bytes) > (b.0, b.1))
        {
            best = Some((score, dir_bytes, dir_id, dir_files));
        }
    }
    best.map(|(_, bytes, id, files)| (tree.full_path(id), bytes, files))
}

fn normalize_archive_match_key(name: &str) -> String {
    let slug = slugify_id(name);
    slug.replace('-', "")
}

/// 解析分卷压缩包文件名，返回 `(组键, 展示主干名, 是否为 .rXX 系列)`
fn parse_split_archive_part(name: &str) -> Option<(String, String, bool)> {
    let low = name.to_ascii_lowercase();
    let (stem, ext) = low.rsplit_once('.')?;

    // 形如 foo.7z.001 / foo.zip.002 / foo.rar.001 / foo.tar.001
    if ext.len() == 3 && ext.bytes().all(|b| b.is_ascii_digit()) {
        for inner in [".7z", ".zip", ".rar", ".tar", ".gz"] {
            if let Some(base_low) = stem.strip_suffix(inner)
                && !base_low.is_empty()
            {
                let orig_base = name[..base_low.len()].to_string();
                return Some((format!("{base_low}{inner}"), orig_base, false));
            }
        }
    }

    // 形如 foo.part1.rar / foo.part02.rar
    if ext == "rar"
        && let Some((base_low, part_num)) = stem.rsplit_once(".part")
        && !base_low.is_empty()
        && !part_num.is_empty()
        && part_num.bytes().all(|b| b.is_ascii_digit())
    {
        let orig_base = name[..base_low.len()].to_string();
        return Some((format!("{base_low}.rar"), orig_base, false));
    }

    // 形如 foo.r00 / foo.r01 / foo.z01
    if ext.len() == 3
        && (ext.starts_with('r') || ext.starts_with('z'))
        && ext[1..].bytes().all(|b| b.is_ascii_digit())
        && !stem.is_empty()
    {
        let orig_base = name[..stem.len()].to_string();
        let group_ext = if ext.starts_with('r') { "rar" } else { "zip" };
        return Some((format!("{stem}.{group_ext}"), orig_base, ext.starts_with('r')));
    }

    None
}

fn parse_standalone_archive_stem(name: &str) -> Option<String> {
    let low = name.to_ascii_lowercase();
    for compound in [".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst"] {
        if low.ends_with(compound) && name.len() > compound.len() {
            return Some(name[..name.len() - compound.len()].to_string());
        }
    }
    let (stem, ext) = name.rsplit_once('.')?;
    let ext_low = ext.to_ascii_lowercase();
    if matches!(
        ext_low.as_str(),
        "zip" | "7z" | "rar" | "tar" | "tgz" | "gz" | "xz" | "zst"
    ) && !stem.is_empty()
    {
        Some(stem.to_string())
    } else {
        None
    }
}

fn is_skipped_duplicate_system_path(norm: &str) -> bool {
    let Some(rest) = norm.get(3..) else {
        return false;
    };
    rest.starts_with(r"windows\winsxs\")
        || rest.starts_with(r"windows\system32\")
        || rest.starts_with(r"windows\syswow64\")
        || rest.starts_with(r"$recycle.bin\")
}

const SAMPLE_CHUNK: usize = 64 * 1024;

fn fnv1a_update(mut h1: u64, mut h2: u64, data: &[u8]) -> (u64, u64) {
    for &b in data {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x0000_0100_0000_01B3);
        h2 = h2.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (u64::from(b).wrapping_add(0x517C_C1B7_2722_0A95));
        h2 = h2.rotate_left(13);
    }
    (h1, h2)
}

fn compute_partial_file_signature(path: &Path, file_size: u64) -> Option<(u64, u64)> {
    let mut file = File::open(path).ok()?;
    let mut h1 = 0xCBF2_9CE4_8422_2325u64 ^ file_size;
    let mut h2 = 0x8422_2325_CBF2_9CE4u64 ^ file_size.rotate_left(17);
    let mut buf = vec![0u8; SAMPLE_CHUNK];

    // 1. 读头部 64 KB
    let n = file.read(&mut buf).ok()?;
    (h1, h2) = fnv1a_update(h1, h2, &buf[..n]);

    // 2. 若文件较大，抽样中间与尾部各 64 KB
    if file_size > (SAMPLE_CHUNK as u64) * 2 {
        let mid_off = file_size / 2 - (SAMPLE_CHUNK as u64) / 2;
        if file.seek(SeekFrom::Start(mid_off)).is_ok()
            && let Ok(mn) = file.read(&mut buf)
        {
            (h1, h2) = fnv1a_update(h1, h2, &buf[..mn]);
        }
        let tail_off = file_size.saturating_sub(SAMPLE_CHUNK as u64);
        if file.seek(SeekFrom::Start(tail_off)).is_ok()
            && let Ok(tn) = file.read(&mut buf)
        {
            (h1, h2) = fnv1a_update(h1, h2, &buf[..tn]);
        }
    }
    Some((h1, h2))
}

fn compute_full_file_digest_hex(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut h1 = 0xCBF2_9CE4_8422_2325u64;
    let mut h2 = 0x243F_6A88_85A3_08D3u64;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        (h1, h2) = fnv1a_update(h1, h2, &buf[..n]);
    }
    Some(format!("{h1:016x}{h2:016x}"))
}

#[cfg(target_os = "windows")]
fn read_physical_file_id(path: &Path) -> Option<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };

    let file = File::open(path).ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let ok = unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info).is_ok() };
    if ok {
        let idx = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
        Some((info.dwVolumeSerialNumber, idx))
    } else {
        None
    }
}

#[cfg(not(target_os = "windows"))]
fn read_physical_file_id(_path: &Path) -> Option<(u32, u64)> {
    None
}

// ============================================================================
// 7.2.3：回收站、系统保留空间与大体积应用配置健康提示
// ============================================================================

/// 回收站内单个大体积明细项
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecycleBinTopItem {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub file_count: u64,
}

/// 单盘符 `$Recycle.Bin` 独立账本摘要
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeRecycleBinSummary {
    pub volume_root: String,
    pub recycle_bin_path: Option<String>,
    pub total_bytes: u64,
    pub file_count: u64,
    pub top_items: Vec<RecycleBinTopItem>,
}

/// 系统保留核心大文件条目（`pagefile.sys`、`hiberfil.sys`、`swapfile.sys` 等）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemReservedFileEntry {
    pub volume_root: String,
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub explanation: String,
}

/// 易膨胀个人数据/缓存大户的“软件内安全清理或迁移”结构化健康提示
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppHealthTip {
    pub app_or_area: String,
    pub path: String,
    pub size_bytes: u64,
    pub tip_kind: String,
    pub safe_action_guide: String,
}

/// 回收站、系统保留空间与易膨胀应用健康提示汇总
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemAndHealthSummary {
    pub recycle_bins: Vec<VolumeRecycleBinSummary>,
    pub recycle_bin_total_bytes: u64,
    pub recycle_bin_total_files: u64,
    pub system_reserved_files: Vec<SystemReservedFileEntry>,
    pub system_reserved_total_bytes: u64,
    pub app_health_tips: Vec<AppHealthTip>,
}

/// 步骤 7.2 统一专项只读诊断报告（供 7.3 MCP 工具与 7.4 桌面端复用）
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BloatDiagnosticReport {
    pub dev_caches: Vec<DevCacheEntry>,
    pub dev_cache_total_bytes: u64,
    pub dormant_dev_cache_bytes: u64,
    pub duplicate_groups: Vec<DuplicateFileGroup>,
    pub duplicate_reclaimable_bytes: u64,
    pub split_archive_groups: Vec<SplitArchiveGroup>,
    pub extracted_archive_candidates: Vec<ExtractedArchiveCandidate>,
    pub extracted_archive_total_bytes: u64,
    pub recycle_bins: Vec<VolumeRecycleBinSummary>,
    pub recycle_bin_total_bytes: u64,
    pub recycle_bin_total_files: u64,
    pub system_reserved_files: Vec<SystemReservedFileEntry>,
    pub system_reserved_total_bytes: u64,
    pub app_health_tips: Vec<AppHealthTip>,
}

/// 统一侦察参数
#[derive(Debug, Clone, Copy)]
pub struct BloatDiagnosticOptions {
    pub dev_cache_min_bytes: u64,
    pub dormant_days: i64,
    pub duplicate_min_bytes: u64,
    pub archive_min_bytes: u64,
    pub health_tip_min_bytes: u64,
    pub limit_per_section: usize,
    pub include_duplicate_hash: bool,
    pub now_unix: i64,
}

impl Default for BloatDiagnosticOptions {
    fn default() -> Self {
        Self {
            dev_cache_min_bytes: 50 * 1024 * 1024,
            dormant_days: DEFAULT_DORMANT_DAYS,
            duplicate_min_bytes: DEFAULT_DUPLICATE_MIN_BYTES,
            archive_min_bytes: DEFAULT_DUPLICATE_MIN_BYTES,
            health_tip_min_bytes: 500 * 1024 * 1024,
            limit_per_section: 30,
            include_duplicate_hash: true,
            now_unix: Utc::now().timestamp(),
        }
    }
}

/// 纯内存只读汇总：各盘符 `$Recycle.Bin` 账本、系统保留文件与易膨胀应用健康提示
pub fn scan_recycle_system_and_health_tips(
    graphs: &[VolumeAttributionGraph],
    health_tip_min_bytes: u64,
    top_recycle_items_per_drive: usize,
) -> SystemAndHealthSummary {
    let mut recycle_bins: Vec<VolumeRecycleBinSummary> = Vec::new();
    let mut recycle_bin_total_bytes = 0u64;
    let mut recycle_bin_total_files = 0u64;
    let mut system_reserved_files: Vec<SystemReservedFileEntry> = Vec::new();
    let mut system_reserved_total_bytes = 0u64;
    let mut app_health_tips: Vec<AppHealthTip> = Vec::new();
    let mut seen_tip_paths: HashSet<String> = HashSet::new();

    for graph in graphs {
        let tree = &graph.tree;
        let Some(root_id) = tree.root_id() else {
            continue;
        };

        // 1. 系统保留根文件（pagefile.sys / hiberfil.sys / swapfile.sys / DumpStack.log.tmp）与 $Recycle.Bin 顶层定位
        let mut recycle_root_id: Option<NodeId> = None;
        for cid in tree.children(root_id) {
            let Some(cn) = tree.node(cid) else {
                continue;
            };
            let cname = tree.node_name(cid);
            let cname_low = cname.to_ascii_lowercase();
            if cn.is_dir() && cname_low == "$recycle.bin" {
                recycle_root_id = Some(cid);
            } else if !cn.is_dir()
                && let Some(explanation) = describe_system_reserved_file(&cname_low)
            {
                system_reserved_total_bytes =
                    system_reserved_total_bytes.saturating_add(cn.own_size);
                system_reserved_files.push(SystemReservedFileEntry {
                    volume_root: tree.root_path.clone(),
                    name: cname.to_string(),
                    path: tree.full_path(cid),
                    size_bytes: cn.own_size,
                    explanation: explanation.to_string(),
                });
            }
        }

        // 2. 汇总当前盘符回收站总占用、文件数与前 N 大头项（钻到 SID 子目录下的一级内容，避免只展示一个 S-1-5-21 壳）
        if let Some(rb_id) = recycle_root_id {
            let rb_node = tree.node(rb_id);
            let total_bytes = rb_node.map(|n| n.subtree_size).unwrap_or(0);
            let file_count = rb_node.map(|n| n.subtree_files as u64).unwrap_or(0);
            let mut top_candidates: Vec<RecycleBinTopItem> = Vec::new();
            for sid_child in tree.children(rb_id) {
                let Some(sn) = tree.node(sid_child) else {
                    continue;
                };
                if sn.is_dir() {
                    for entry_id in tree.children(sid_child) {
                        let Some(en) = tree.node(entry_id) else {
                            continue;
                        };
                        if en.subtree_size == 0 {
                            continue;
                        }
                        top_candidates.push(RecycleBinTopItem {
                            path: tree.full_path(entry_id),
                            name: tree.node_name(entry_id).to_string(),
                            is_dir: en.is_dir(),
                            size_bytes: en.subtree_size,
                            file_count: if en.is_dir() {
                                en.subtree_files as u64
                            } else {
                                1
                            },
                        });
                    }
                } else if sn.own_size > 0 {
                    top_candidates.push(RecycleBinTopItem {
                        path: tree.full_path(sid_child),
                        name: tree.node_name(sid_child).to_string(),
                        is_dir: false,
                        size_bytes: sn.own_size,
                        file_count: 1,
                    });
                }
            }
            top_candidates.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then_with(|| a.path.cmp(&b.path)));
            top_candidates.truncate(top_recycle_items_per_drive.max(1));

            recycle_bin_total_bytes = recycle_bin_total_bytes.saturating_add(total_bytes);
            recycle_bin_total_files = recycle_bin_total_files.saturating_add(file_count);
            recycle_bins.push(VolumeRecycleBinSummary {
                volume_root: tree.root_path.clone(),
                recycle_bin_path: Some(tree.full_path(rb_id)),
                total_bytes,
                file_count,
                top_items: top_candidates,
            });
        } else {
            recycle_bins.push(VolumeRecycleBinSummary {
                volume_root: tree.root_path.clone(),
                recycle_bin_path: None,
                total_bytes: 0,
                file_count: 0,
                top_items: Vec::new(),
            });
        }

        // 3. 扫描易膨胀大体积应用数据/模型/虚拟磁盘健康提示（仅给“软件设置内安全清理或迁移”建议，不建议直接暴力删目录）
        for idx in 1..tree.len() {
            let id = idx as NodeId;
            let Some(node) = tree.node(id) else {
                continue;
            };
            if node.subtree_size < health_tip_min_bytes {
                continue;
            }
            if graph.decision_of(id).is_some_and(|d| {
                d.is_recycle_bin() || matches!(d, AttributionDecision::AccessDenied { .. })
            }) {
                continue;
            }
            let full_path = tree.full_path(id);
            let norm = normalize_path_key(&full_path);
            if let Some((app_or_area, tip_kind, guide)) = match_app_health_tip(&norm, node.is_dir())
                && seen_tip_paths.insert(norm)
            {
                app_health_tips.push(AppHealthTip {
                    app_or_area: app_or_area.to_string(),
                    path: full_path,
                    size_bytes: node.subtree_size,
                    tip_kind: tip_kind.to_string(),
                    safe_action_guide: guide.to_string(),
                });
            }
        }
    }

    system_reserved_files.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    app_health_tips.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then_with(|| a.path.cmp(&b.path)));
    app_health_tips.truncate(30);

    SystemAndHealthSummary {
        recycle_bins,
        recycle_bin_total_bytes,
        recycle_bin_total_files,
        system_reserved_files,
        system_reserved_total_bytes,
        app_health_tips,
    }
}

/// 一键运行步骤 7.2 全部只读专项侦察（开发构建缓存 + 跨盘重复大文件 + 分卷/已解压压缩包 + 回收站/系统保留/健康提示）
pub fn run_bloat_diagnostics(
    graphs: &[VolumeAttributionGraph],
    opts: BloatDiagnosticOptions,
) -> BloatDiagnosticReport {
    let dev_caches = scan_dev_build_caches(
        graphs,
        DevCacheScanOptions {
            min_size_bytes: opts.dev_cache_min_bytes,
            dormant_days: opts.dormant_days,
            limit: opts.limit_per_section,
            now_unix: opts.now_unix,
        },
    );
    let dev_cache_total_bytes: u64 = dev_caches.iter().map(|e| e.size_bytes).sum();
    let dormant_dev_cache_bytes: u64 = dev_caches
        .iter()
        .filter(|e| e.is_dormant)
        .map(|e| e.size_bytes)
        .sum();

    let duplicate_groups = if opts.include_duplicate_hash {
        scan_duplicate_large_files(
            graphs,
            DuplicateScanOptions {
                min_size_bytes: opts.duplicate_min_bytes,
                limit: opts.limit_per_section,
                max_hash_candidates: 2000,
            },
        )
    } else {
        Vec::new()
    };
    let duplicate_reclaimable_bytes: u64 =
        duplicate_groups.iter().map(|g| g.reclaimable_bytes).sum();

    let archives =
        scan_archives_and_extracted_pairs(graphs, opts.archive_min_bytes, opts.limit_per_section);
    let extracted_archive_total_bytes: u64 = archives
        .extracted_archive_candidates
        .iter()
        .map(|c| c.archive_size_bytes)
        .sum();

    let sys_health = scan_recycle_system_and_health_tips(graphs, opts.health_tip_min_bytes, 10);

    BloatDiagnosticReport {
        dev_caches,
        dev_cache_total_bytes,
        dormant_dev_cache_bytes,
        duplicate_groups,
        duplicate_reclaimable_bytes,
        split_archive_groups: archives.split_archive_groups,
        extracted_archive_candidates: archives.extracted_archive_candidates,
        extracted_archive_total_bytes,
        recycle_bins: sys_health.recycle_bins,
        recycle_bin_total_bytes: sys_health.recycle_bin_total_bytes,
        recycle_bin_total_files: sys_health.recycle_bin_total_files,
        system_reserved_files: sys_health.system_reserved_files,
        system_reserved_total_bytes: sys_health.system_reserved_total_bytes,
        app_health_tips: sys_health.app_health_tips,
    }
}

fn describe_system_reserved_file(name_low: &str) -> Option<&'static str> {
    match name_low {
        "pagefile.sys" => Some("Windows 虚拟内存分页文件（受系统锁定保护；可在「系统高级设置 → 性能 → 虚拟内存」中调整大小或迁往其他盘符）"),
        "hiberfil.sys" => Some("Windows 休眠与快速启动镜像文件（如无需休眠功能，可由用户以管理员身份运行 powercfg /h off 释放）"),
        "swapfile.sys" => Some("Windows UWP/现代应用专用交换文件（由系统自动管理，严禁手动删除）"),
        "dumpstack.log.tmp" => Some("Windows 内核蓝屏转储栈临时文件（系统运行期间锁定，勿手动强制删除）"),
        _ => None,
    }
}

fn match_app_health_tip(norm: &str, is_dir: bool) -> Option<(&'static str, &'static str, &'static str)> {
    if is_dir {
        if norm.ends_with(r"\microsoft\edge\user data") {
            return Some((
                "Microsoft Edge 浏览器配置与缓存",
                "in_app_cleanup",
                "请勿直接删除整个 User Data 目录（内含书签、密码与扩展）；建议在 Edge 设置 → 隐私、搜索和服务 → 清除浏览数据中仅清理「缓存的图像和文件」，或仅清理子目录 Cache / Code Cache / Service Worker。",
            ));
        }
        if norm.ends_with(r"\google\chrome\user data") {
            return Some((
                "Google Chrome 浏览器配置与缓存",
                "in_app_cleanup",
                "请勿直接删除整个 User Data 目录；建议在 Chrome 设置 → 隐私和安全 → 删除浏览数据中清理缓存文件，或在关闭浏览器后仅清理 Default\\Cache 与 Code Cache。",
            ));
        }
        if norm.ends_with(r"\wechat files") || norm.ends_with(r"\xwechat_files") {
            return Some((
                "微信聊天记录与缓存文件",
                "in_app_cleanup_or_migrate",
                "微信聊天图片、视频与文件容易膨胀至数十 GB；建议在微信「设置 → 通用设置 → 存储空间管理」中按聊天清理缓存，并在「文件管理」里将存储路径安全迁移至空间更充裕的盘符。",
            ));
        }
        if norm.ends_with(r"\tencent files") || norm.ends_with(r"\qqnt") {
            return Some((
                "QQ 聊天数据与图片缓存",
                "in_app_cleanup_or_migrate",
                "建议在 QQ「设置 → 存储管理」中清理图片/视频缓存，或通过 QQ 内置文件管理功能将个人文件夹迁移到其他盘符，切勿直接删除整个目录导致聊天记录丢失。",
            ));
        }
        if norm.ends_with(r"\larkshell") || norm.ends_with(r"\feishu") {
            return Some((
                "飞书 / Lark 缓存与聊天附件",
                "in_app_cleanup",
                "建议在飞书「设置 → 通用 → 清理缓存」安全释放缓存空间，避免直接删目录丢失本地离线配置。",
            ));
        }
        if norm.ends_with(r"\stable-diffusion-webui")
            || norm.ends_with(r"\sd-webui")
            || norm.ends_with(r"\comfyui")
            || norm.ends_with(r"\.ollama\models")
        {
            return Some((
                "本地 AI 模型权重与生成缓存",
                "model_storage_review",
                "本地大模型与生图权重体积巨大；建议核对已不再使用的旧 Checkpoint/GGUF 模型文件，通过应用内置模型管理（如 ollama rm）或将模型目录配置迁移到空间更大的数据盘。",
            ));
        }
        if norm.ends_with(r"\appdata\local\unity\cache") || norm.ends_with(r"\appdata\roaming\unity\asset store-5.x") {
            return Some((
                "Unity 资产与包缓存",
                "in_app_cleanup_or_migrate",
                "Unity Package/GI 缓存可安全清理重建；如需避免持续占满 C 盘，可在 Unity Hub 或环境变量 UPM_CACHE_ROOT / GI Cache 设置中把缓存路径改到 D 盘。",
            ));
        }
        if norm.ends_with(r"\steam\steamapps\downloading") || norm.ends_with(r"\steam\steamapps\shadercache") {
            return Some((
                "Steam 下载暂存与着色器缓存",
                "in_app_cleanup",
                "建议在 Steam「设置 → 下载 → 清除下载缓存」中安全清理，或通过「存储空间」功能将大型游戏整库迁移至其他盘符。",
            ));
        }
    } else if norm.ends_with(r"\ext4.vhdx") || norm.ends_with(r"\docker_data.vhdx") {
        return Some((
            "WSL2 / Docker 虚拟磁盘镜像 (.vhdx)",
            "virtual_disk_compact",
            "该虚拟磁盘不会在删完容器/文件后自动缩小；严禁直接删除 .vhdx！建议先在 Docker/WSL 内部清理无用镜像（如 docker system prune），再使用 wsl --shutdown 后通过官方 Optimize-VHD 或 diskpart compact vdisk 压缩体积。",
        ));
    }
    None
}

// ============================================================================
// 7.4.2：只读卸载命令、应用内清理指引与跨盘空间迁移建议（绝不自动执行卸载或创建目录联接）
// ============================================================================

/// 面向单个应用的只读卸载、应用内瘦身与跨盘搬家建议
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppOptimizationAdvice {
    pub uninstall_method: String,
    pub uninstall_command_suggestion: String,
    pub winget_alternative: Option<String>,
    pub in_app_cleanup_guide: Option<String>,
    pub cross_drive_migration_advice: Option<String>,
    pub safety_note: String,
}

/// 为任意应用生成严格只读的卸载命令指引、应用内缓存清理步骤与跨盘空间优化建议
pub fn build_app_optimization_advice(
    app: &AppRecord,
    drives: &[LocalDriveInfo],
) -> AppOptimizationAdvice {
    let name_low = app.name.to_ascii_lowercase();
    let pub_low = app
        .publisher
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();

    // 1. 识别标准卸载方式与只读命令（含 Winget / 微软商店 / 包管理器 / 传统卸载项 / 绿色便携）
    let (uninstall_method, uninstall_command_suggestion, winget_alternative) =
        match app.install_source {
            InstallSource::StorePackage => (
                "store_package".to_string(),
                format!(
                    "前往「Windows 设置 → 应用 → 已安装的应用」卸载「{}」，或由用户手动在 PowerShell 运行：Get-AppxPackage *{}* | Remove-AppxPackage",
                    app.name,
                    app.id.trim_start_matches("appx-")
                ),
                Some(format!("winget uninstall --name \"{}\"", app.name)),
            ),
            InstallSource::PackageManager => {
                let cmd = if pub_low.contains("scoop") {
                    format!("scoop uninstall {}", app.name)
                } else if pub_low.contains("cargo") {
                    format!("cargo uninstall {}", app.name)
                } else if pub_low.contains("uv") {
                    format!("uv tool uninstall {}", app.name)
                } else if pub_low.contains("npm") {
                    format!("npm uninstall -g {}", app.name)
                } else {
                    format!("winget uninstall --name \"{}\"", app.name)
                };
                (
                    "package_manager".to_string(),
                    format!("由包管理器维护，建议用户在终端手动执行：{cmd}"),
                    None,
                )
            }
            InstallSource::Portable => (
                "portable_manual".to_string(),
                match app.install_location.as_deref() {
                    Some(loc) => format!(
                        "绿色便携软件无系统卸载注册表项；请先退出程序，确认数据已备份后再将目录 {loc} 移入回收站"
                    ),
                    None => "绿色便携软件无系统卸载入口；确认不再使用后可手动移入回收站".to_string(),
                },
                None,
            ),
            InstallSource::GitCloned => (
                "git_repo_manual".to_string(),
                "本地 Git 克隆工具仓库；请先确认本地无未推送提交或私密配置后再手动归档或清理"
                    .to_string(),
                None,
            ),
            InstallSource::RegistrySystem
            | InstallSource::RegistryUser
            | InstallSource::DownloadedInstaller => {
                let suggestion = match app.uninstall_command.as_deref() {
                    Some(cmd) if !cmd.trim().is_empty() => format!(
                        "系统登记卸载入口：{}（或前往「Windows 设置 → 应用 → 已安装的应用」卸载）",
                        cmd.trim()
                    ),
                    _ => format!(
                        "前往「Windows 设置 → 应用 → 已安装的应用」搜索并卸载「{}」",
                        app.name
                    ),
                };
                (
                    "registry_uninstaller".to_string(),
                    suggestion,
                    Some(format!("winget uninstall --name \"{}\"", app.name)),
                )
            }
        };

    // 2. 应用内安全清理指引
    let cache_bytes = app
        .role_bytes
        .get(&AttributionRole::CacheAndLogs)
        .copied()
        .unwrap_or(0);
    let in_app_cleanup_guide = if name_low.contains("edge") {
        Some("在 Edge「设置 → 隐私、搜索和服务 → 清除浏览数据」中勾选「缓存的图像和文件」释放缓存，切勿直接删除整个 User Data 目录。".to_string())
    } else if name_low.contains("chrome") {
        Some("在 Chrome「设置 → 隐私和安全 → 删除浏览数据」中清理缓存图片与文件，保留书签与密码配置。".to_string())
    } else if name_low.contains("wechat") || name_low.contains("微信") {
        Some("在微信「设置 → 通用设置 → 存储空间管理」中清理缓存与大体积聊天视频/文件，可在「文件管理」中安全更改存储路径。".to_string())
    } else if name_low.contains("qq") && !name_low.contains("qqmusic") && !name_low.contains("音乐") {
        Some("在 QQ「设置 → 存储管理」中清理图片与视频缓存，避免直接删除个人聊天数据目录。".to_string())
    } else if name_low.contains("feishu") || name_low.contains("lark") || name_low.contains("飞书") {
        Some("在飞书「设置 → 通用 → 清理缓存」中安全清理离线缓存与附件缓存。".to_string())
    } else if name_low.contains("steam") {
        Some("在 Steam「设置 → 下载 → 清除下载缓存」中释放下载暂存，或通过「设置 → 存储空间」将不常玩的大游戏迁移至其他盘符。".to_string())
    } else if name_low.contains("unity") {
        Some("可在 Unity Hub / 编辑器 Preferences → GI Cache 清理光照与包缓存，并将长久未动工程下的 Library/ 移入回收站。".to_string())
    } else if name_low.contains("docker") {
        Some("建议先运行 docker system prune 清理无用镜像与卷，再在 wsl --shutdown 后通过官方磁盘压缩命令回收 .vhdx 空间，切勿直接删除 .vhdx。".to_string())
    } else if name_low.contains("nvidia") {
        Some("NVIDIA 着色器缓存（AppData\\Local\\NVIDIA\\DXCache）属于可再生缓存，关闭游戏与 3D 软件后可安全移入回收站重建。".to_string())
    } else if cache_bytes >= 100 * 1024 * 1024 {
        Some(format!(
            "检测到该应用关联约 {} 可再生缓存/日志；建议优先在软件设置中清理缓存，或关闭软件后仅预览清理其缓存目录。",
            format_bytes(cache_bytes)
        ))
    } else {
        None
    };

    // 3. 基于各固定盘符剩余比例与容量的跨盘迁移只读建议（例如 C 盘紧张时提示迁往空间更充裕的 D 盘）
    let cross_drive_migration_advice = build_cross_drive_advice(app, &name_low, drives);

    AppOptimizationAdvice {
        uninstall_method,
        uninstall_command_suggestion,
        winget_alternative,
        in_app_cleanup_guide,
        cross_drive_migration_advice,
        safety_note: "以上卸载命令与跨盘搬家指引严格只读供参考，WinAtlas 绝不自动调用第三方卸载器或创建 NTFS 目录联接。".to_string(),
    }
}

fn build_cross_drive_advice(
    app: &AppRecord,
    name_low: &str,
    drives: &[LocalDriveInfo],
) -> Option<String> {
    if drives.len() < 2 {
        return None;
    }
    let current_drive_prefix = app
        .install_location
        .as_deref()
        .and_then(|p| p.get(..3))
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| r"C:\".to_string());

    let cur_drive = drives
        .iter()
        .find(|d| d.root_path.to_ascii_uppercase().starts_with(&current_drive_prefix))?;
    let cur_free_ratio = if cur_drive.total_bytes > 0 {
        cur_drive.free_bytes as f64 / cur_drive.total_bytes as f64
    } else {
        1.0
    };
    let cur_is_tight = cur_free_ratio < 0.22 || cur_drive.free_bytes < 60 * 1024 * 1024 * 1024;
    if !cur_is_tight {
        return None;
    }

    let best_target = drives
        .iter()
        .filter(|d| !d.root_path.eq_ignore_ascii_case(&cur_drive.root_path))
        .filter(|d| d.free_bytes >= 50 * 1024 * 1024 * 1024)
        .max_by_key(|d| d.free_bytes)?;

    let target_root = best_target.root_path.trim_end_matches('\\');
    let cur_root = cur_drive.root_path.trim_end_matches('\\');
    let cur_free_str = format_bytes(cur_drive.free_bytes);
    let target_free_str = format_bytes(best_target.free_bytes);

    let specific_steps = if name_low.contains("unity") {
        format!(
            "建议在 Unity Hub 修改编辑器安装路径到 {target_root}\\UnityEditors，并设置环境变量 UPM_CACHE_ROOT={target_root}\\UnityCache\\upm 及在编辑器 Preferences → GI Cache 改到 {target_root}\\UnityCache\\gi。"
        )
    } else if name_low.contains("steam") {
        format!(
            "建议在 Steam「设置 → 存储空间」新增 {target_root}\\SteamLibrary，并将大型游戏通过 Steam 内置「移动」按钮迁移过去。"
        )
    } else if name_low.contains("wechat") || name_low.contains("微信") {
        format!(
            "建议在微信「设置 → 文件管理 → 更改」中将微信文件目录迁移至 {target_root}\\WeChat Files，由微信客户端自动安全搬运。"
        )
    } else if name_low.contains("qq") && !name_low.contains("音乐") {
        format!(
            "建议在 QQ「设置 → 文件管理」中将个人文件夹目录迁移至 {target_root}\\Tencent Files。"
        )
    } else if name_low.contains("edge") || name_low.contains("chrome") {
        format!(
            "建议在浏览器「设置 → 下载」将默认下载目录改至 {target_root}\\Downloads，避免下载大文件持续挤占 {cur_root}。"
        )
    } else if app.display_bytes() >= 500 * 1024 * 1024 {
        format!(
            "该软件体积较大（{}），如允许重新安装，建议卸载后重装时将安装与数据目录改选至 {target_root}\\Softwares。",
            format_bytes(app.display_bytes())
        )
    } else {
        return None;
    };

    Some(format!(
        "当前所在盘 {cur_root} 剩余仅 {cur_free_str}（{:.1}%），而 {target_root} 剩余 {target_free_str}：{specific_steps}",
        cur_free_ratio * 100.0
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classifier::convergence::converge_volume_tree;
    use crate::fs_tree::node_flags;
    use crate::model::UserRules;
    use crate::scanner::anchors::AuthorityAnchorSet;

    #[test]
    fn detects_dev_build_caches_dormant_projects_crash_dumps_and_temp_repeats() {
        let now = 1_760_000_000i64;
        let active_ts = now - 3 * 86_400; // 3 天前活跃
        let dormant_ts = now - 90 * 86_400; // 90 天前沉睡

        let mut tree = FsTree::new(r"D:\", now);
        let root = tree.root_id().unwrap();

        // 1. 沉睡 Unity 工程 Library/
        let unity_proj = tree.add_child(root, "OldUnityDemo", 0, dormant_ts, node_flags::IS_DIR);
        let assets = tree.add_child(unity_proj, "Assets", 0, dormant_ts, node_flags::IS_DIR);
        tree.add_child(assets, "Player.cs", 1024, dormant_ts, 0);
        tree.add_child(unity_proj, "ProjectSettings", 0, dormant_ts, node_flags::IS_DIR);
        let u_lib = tree.add_child(unity_proj, "Library", 0, dormant_ts, node_flags::IS_DIR);
        tree.add_child(u_lib, "artifact.db", 80 * 1024 * 1024, dormant_ts, 0);

        // 2. 活跃 Rust 工程 target/
        let rust_proj = tree.add_child(root, "ActiveRustApp", 0, active_ts, node_flags::IS_DIR);
        tree.add_child(rust_proj, "Cargo.toml", 512, active_ts, 0);
        let r_src = tree.add_child(rust_proj, "src", 0, active_ts, node_flags::IS_DIR);
        tree.add_child(r_src, "main.rs", 2048, active_ts, 0);
        let r_target = tree.add_child(rust_proj, "target", 0, active_ts, node_flags::IS_DIR);
        tree.add_child(r_target, "app.pdb", 40 * 1024 * 1024, active_ts, 0);

        // 3. Rider .hprof 崩溃堆转储 & Unity .snap 内存快照
        let dumps = tree.add_child(root, "Dumps", 0, dormant_ts, node_flags::IS_DIR);
        tree.add_child(dumps, "java_error_in_rider.hprof", 60 * 1024 * 1024, dormant_ts, 0);
        tree.add_child(dumps, "capture_01.snap", 30 * 1024 * 1024, active_ts, 0);

        // 4. Temp 目录中的 4 份重复 VS 安装器临时残骸
        let temp = tree.add_child(root, "Temp", 0, dormant_ts, node_flags::IS_DIR);
        for i in 0..4 {
            tree.add_child(
                temp,
                &format!("vs_installer_dup_{i}.exe"),
                15 * 1024 * 1024,
                dormant_ts,
                0,
            );
        }

        tree.recompute_aggregates();
        let mut apps = Vec::new();
        let graph = converge_volume_tree(
            tree,
            &mut apps,
            &AuthorityAnchorSet::default(),
            &UserRules::default(),
        );

        let entries = scan_dev_build_caches(
            &[graph],
            DevCacheScanOptions {
                min_size_bytes: 10 * 1024 * 1024,
                dormant_days: 30,
                limit: 20,
                now_unix: now,
            },
        );

        let unity_hit = entries
            .iter()
            .find(|e| e.kind == DevCacheKind::UnityLibrary)
            .expect("应检出 Unity Library");
        assert!(unity_hit.is_dormant, "90 天未改动的 Unity 工程应标为沉睡");
        assert_eq!(unity_hit.project_name.as_deref(), Some("OldUnityDemo"));

        let rust_hit = entries
            .iter()
            .find(|e| e.kind == DevCacheKind::RustTarget)
            .expect("应检出 Rust target");
        assert!(!rust_hit.is_dormant, "3 天前改动的 Rust 工程应标为活跃");

        let dump_count = entries
            .iter()
            .filter(|e| e.kind == DevCacheKind::CrashOrMemoryDump)
            .count();
        assert_eq!(dump_count, 2, "应同时检出 .hprof 与 .snap");

        let repeat_hit = entries
            .iter()
            .find(|e| e.kind == DevCacheKind::RepeatedInstallerTemp)
            .expect("应检出 Temp 重复安装器残骸");
        assert_eq!(repeat_hit.file_count, 4);
        assert_eq!(repeat_hit.size_bytes, 60 * 1024 * 1024);
    }

    #[test]
    fn detects_duplicates_skips_hardlinks_groups_split_archives_and_matches_extracted_dirs() {
        use crate::fs_tree::{WalkOptions, walk_directory_to_tree};
        use tempfile::TempDir;

        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        let dir_a = root.join("DownloadsA");
        let dir_b = root.join("DownloadsB");
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();

        // 1. 两个真正内容完全相同的重复文件 + 一个同体积但不同内容的文件 + 一个硬链接（绝不能误报）
        let payload = vec![0x5Au8; 16_384];
        let mut diff_payload = vec![0x5Au8; 16_384];
        diff_payload[8_000] = 0xAA;

        let f1 = dir_a.join("pack_copy1.bin");
        let f2 = dir_b.join("pack_copy2.bin");
        let f_diff = dir_b.join("same_size_different.bin");
        let f_hardlink = dir_a.join("pack_hardlink.bin");
        std::fs::write(&f1, &payload).unwrap();
        std::fs::write(&f2, &payload).unwrap();
        std::fs::write(&f_diff, &diff_payload).unwrap();
        std::fs::hard_link(&f1, &f_hardlink).unwrap();

        // 2. 分卷压缩包 .7z.001 + .7z.002 及旁边已解压的同名目录
        std::fs::write(dir_a.join("GameAssets.7z.001"), vec![1u8; 8_192]).unwrap();
        std::fs::write(dir_a.join("GameAssets.7z.002"), vec![2u8; 8_192]).unwrap();
        let extracted_split = dir_a.join("GameAssets");
        std::fs::create_dir_all(&extracted_split).unwrap();
        std::fs::write(extracted_split.join("level.pak"), vec![3u8; 16_384]).unwrap();

        // 3. 单文件压缩包 + 同名已解压目录
        std::fs::write(dir_b.join("ModelPack.zip"), vec![4u8; 12_000]).unwrap();
        let extracted_single = dir_b.join("ModelPack");
        std::fs::create_dir_all(&extracted_single).unwrap();
        std::fs::write(extracted_single.join("mesh.fbx"), vec![5u8; 12_000]).unwrap();

        let tree = walk_directory_to_tree(root, &WalkOptions::default());
        let mut apps = Vec::new();
        let graph = converge_volume_tree(
            tree,
            &mut apps,
            &AuthorityAnchorSet::default(),
            &UserRules::default(),
        );

        let dups = scan_duplicate_large_files(
            std::slice::from_ref(&graph),
            DuplicateScanOptions {
                min_size_bytes: 10_000,
                limit: 10,
                max_hash_candidates: 100,
            },
        );
        assert_eq!(dups.len(), 1, "仅应检出 1 组真重复文件，实际：{dups:?}");
        assert_eq!(dups[0].copy_count, 2, "硬链接绝不能被算作第 3 份重复副本");
        assert_eq!(dups[0].reclaimable_bytes, 16_384);

        let arch = scan_archives_and_extracted_pairs(std::slice::from_ref(&graph), 10_000, 10);
        assert_eq!(arch.split_archive_groups.len(), 1);
        assert_eq!(arch.split_archive_groups[0].part_count, 2);
        assert_eq!(arch.split_archive_groups[0].total_bytes, 16_384);
        assert!(arch.split_archive_groups[0].matched_extracted_dir.is_some());

        assert_eq!(
            arch.extracted_archive_candidates.len(),
            2,
            "应检出分卷与单文件共 2 组已解压压缩包对照项"
        );
    }

    #[test]
    fn summarizes_recycle_bin_system_reserved_and_app_health_tips() {
        let now = 1_760_000_000i64;
        let mut tree = FsTree::new(r"C:\", now);
        let root = tree.root_id().unwrap();

        // 1. 回收站大头明细
        let rb = tree.add_child(root, "$Recycle.Bin", 0, now, node_flags::IS_DIR);
        let sid = tree.add_child(rb, "S-1-5-21", 0, now, node_flags::IS_DIR);
        tree.add_child(sid, "$R1234.iso", 5_000_000_000, now, 0);
        tree.add_child(sid, "$R5678.zip", 1_500_000_000, now, 0);

        // 2. 系统保留文件
        tree.add_child(root, "pagefile.sys", 16_000_000_000, now, 0);
        tree.add_child(root, "hiberfil.sys", 12_000_000_000, now, 0);

        // 3. 易膨胀应用数据与 WSL2 虚拟磁盘
        let users = tree.add_child(root, "Users", 0, now, node_flags::IS_DIR);
        let me = tree.add_child(users, "demo", 0, now, node_flags::IS_DIR);
        let appdata = tree.add_child(me, "AppData", 0, now, node_flags::IS_DIR);
        let local = tree.add_child(appdata, "Local", 0, now, node_flags::IS_DIR);
        let ms = tree.add_child(local, "Microsoft", 0, now, node_flags::IS_DIR);
        let edge = tree.add_child(ms, "Edge", 0, now, node_flags::IS_DIR);
        let edge_ud = tree.add_child(edge, "User Data", 0, now, node_flags::IS_DIR);
        tree.add_child(edge_ud, "cache.dat", 2_000_000_000, now, 0);

        let wsl = tree.add_child(local, "Docker", 0, now, node_flags::IS_DIR);
        tree.add_child(wsl, "docker_data.vhdx", 8_000_000_000, now, 0);

        tree.recompute_aggregates();
        let mut apps = Vec::new();
        let graph = converge_volume_tree(
            tree,
            &mut apps,
            &AuthorityAnchorSet::default(),
            &UserRules::default(),
        );

        let summary = scan_recycle_system_and_health_tips(&[graph], 500_000_000, 5);
        assert_eq!(summary.recycle_bin_total_bytes, 6_500_000_000);
        assert_eq!(summary.recycle_bin_total_files, 2);
        assert_eq!(summary.recycle_bins[0].top_items.len(), 2);
        assert_eq!(summary.system_reserved_files.len(), 2);
        assert_eq!(summary.system_reserved_total_bytes, 28_000_000_000);
        assert_eq!(summary.app_health_tips.len(), 2);
        assert!(
            summary
                .app_health_tips
                .iter()
                .any(|t| t.app_or_area.contains("Edge"))
        );
        assert!(
            summary
                .app_health_tips
                .iter()
                .any(|t| t.tip_kind == "virtual_disk_compact")
        );
    }

    #[test]
    fn builds_readonly_uninstall_cleanup_and_cross_drive_advice() {
        let mut unity = AppRecord {
            id: "unity6".to_string(),
            name: "Unity 6000.1.0f1".to_string(),
            version: Some("6000.1.0f1".to_string()),
            publisher: Some("Unity Technologies".to_string()),
            install_source: InstallSource::RegistrySystem,
            function_category: crate::model::FunctionCategory::CreativeAndDesign,
            function_overridden: false,
            function_reason: String::new(),
            install_location: Some(r"C:\Program Files\Unity\Hub\Editor\6000.1.0f1".to_string()),
            executable_path: None,
            icon_path: None,
            icon_index: 0,
            uninstall_command: Some(r#""C:\Program Files\Unity\Uninstall.exe""#.to_string()),
            install_date: None,
            estimated_registry_bytes: None,
            attributed_bytes: 5 * 1024 * 1024 * 1024,
            attributed_file_count: 100,
            attributed_unit_ids: Vec::new(),
            role_bytes: Default::default(),
            shortcuts: Vec::new(),
            identity_tokens: Vec::new(),
            git_info: None,
        };
        unity
            .role_bytes
            .insert(AttributionRole::CacheAndLogs, 10 * 1024 * 1024 * 1024);

        let drives = vec![
            LocalDriveInfo {
                root_path: r"C:\".to_string(),
                label: "Windows".to_string(),
                file_system: "NTFS".to_string(),
                total_bytes: 500 * 1024 * 1024 * 1024,
                used_bytes: 465 * 1024 * 1024 * 1024,
                free_bytes: 35 * 1024 * 1024 * 1024,
            },
            LocalDriveInfo {
                root_path: r"D:\".to_string(),
                label: "Data".to_string(),
                file_system: "NTFS".to_string(),
                total_bytes: 1000 * 1024 * 1024 * 1024,
                used_bytes: 500 * 1024 * 1024 * 1024,
                free_bytes: 500 * 1024 * 1024 * 1024,
            },
        ];

        let advice = build_app_optimization_advice(&unity, &drives);
        assert_eq!(advice.uninstall_method, "registry_uninstaller");
        assert!(advice.uninstall_command_suggestion.contains("Uninstall.exe"));
        assert!(advice.winget_alternative.as_deref().unwrap().contains("winget uninstall"));
        assert!(advice.in_app_cleanup_guide.as_deref().unwrap().contains("GI Cache"));
        assert!(
            advice
                .cross_drive_migration_advice
                .as_deref()
                .unwrap()
                .contains("UPM_CACHE_ROOT=D:")
        );
    }
}
