//! 开发构建缓存、跨盘重复大文件、已解压压缩包与回收站/系统保留空间专项只读侦察引擎（步骤 7.2）。
//!
//! 严格只读：仅基于内存紧凑目录树（`FsTree`）与只读文件哈希抽样生成可解释瘦身清单，
//! 绝不自动删除、清空回收站、移动文件或调用外部构建清理命令。

use std::collections::{HashMap, HashSet};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::classifier::convergence::{AttributionDecision, VolumeAttributionGraph};
use crate::format::normalize_path_key;
use crate::fs_tree::{FsTree, NO_NODE, NodeId};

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
}
