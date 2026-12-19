//! 免管理员高速并发全盘遍历器：基于 Win32 FindFirstFileExW + Rayon 并发构建 FsTree，
//! 严格跳过目录联接/符号链接，并按 NTFS 卷序号 + 文件索引号对硬链接去重计费。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use rayon::prelude::*;

use crate::format::{normalize_path_key, normalize_path_ref};
use crate::fs_tree::progress::{ScanProgressTracker, ScanStage};
use crate::fs_tree::tree::{FsTree, NO_NODE, NodeId, node_flags};

/// 硬链接去重模式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardLinkMode {
    /// 智能模式（全盘扫描默认）：对 WinSxS/System32/pnpm/Scoop/Cargo 等已知硬链接高频目录检查全部文件，其余目录检查 >= 256 KB 的文件，兼顾秒级耗时与精确去重
    Smart,
    /// 全量精确模式：对每个非零字节文件都查询 NTFS 物理文件编号（适合测试目录或小范围核查）
    AllFiles,
    /// 关闭硬链接检查
    Disabled,
}

/// 遍历选项
#[derive(Debug, Clone)]
pub struct WalkOptions {
    /// 需要整体跳过的规范化小写路径集合（如 `$recycle.bin` 或用户排除目录）
    pub exclude_paths: HashSet<String>,
    /// NTFS 硬链接物理去重策略
    pub hardlink_mode: HardLinkMode,
    /// 可选最大递归深度（None 表示全盘不限深度）
    pub max_depth: Option<usize>,
}

impl Default for WalkOptions {
    fn default() -> Self {
        Self {
            exclude_paths: HashSet::new(),
            hardlink_mode: HardLinkMode::AllFiles,
            max_depth: None,
        }
    }
}

impl WalkOptions {
    /// 面向整块盘符的高速遍历默认选项（启用智能硬链接去重）
    pub fn for_volume() -> Self {
        Self {
            exclude_paths: HashSet::new(),
            hardlink_mode: HardLinkMode::Smart,
            max_depth: None,
        }
    }

    pub fn with_exclusions<I, S>(mut self, paths: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for p in paths {
            let norm = normalize_path_key(p.as_ref());
            if !norm.is_empty() {
                self.exclude_paths.insert(norm);
            }
        }
        self
    }
}

/// 分片锁硬链接去重表：按 (volume_serial, file_index) 记录首次见到的物理文件
pub struct HardLinkDeduplicator {
    shards: Vec<Mutex<HashSet<(u32, u64)>>>,
}

impl HardLinkDeduplicator {
    const SHARD_COUNT: usize = 64;

    pub fn new() -> Self {
        let mut shards = Vec::with_capacity(Self::SHARD_COUNT);
        for _ in 0..Self::SHARD_COUNT {
            shards.push(Mutex::new(HashSet::new()));
        }
        Self { shards }
    }

    /// 返回 `true` 表示该物理文件已统计过（当前为重复硬链接副本，应按 0 B 计费）
    pub fn mark_and_is_duplicate(&self, volume_serial: u32, file_index: u64) -> bool {
        let shard_idx = ((file_index ^ (volume_serial as u64)) as usize) % Self::SHARD_COUNT;
        let mut guard = self.shards[shard_idx].lock().unwrap_or_else(|e| e.into_inner());
        !guard.insert((volume_serial, file_index))
    }
}

impl Default for HardLinkDeduplicator {
    fn default() -> Self {
        Self::new()
    }
}

/// 查询文件在 NTFS 卷上的物理身份：(volume_serial, file_index, link_count)
#[cfg(target_os = "windows")]
pub fn query_file_hardlink_info(path: &Path) -> Option<(u32, u64, u32)> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle, OPEN_EXISTING,
    };
    use windows::core::PCWSTR;

    let wide = to_extended_wide_null(path);
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0, // 仅读取元数据，不请求内容读写权限，避免触发 AV 全文扫描与权限报错
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
        .ok()?
    };

    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let ok = unsafe { GetFileInformationByHandle(handle, &mut info).is_ok() };
    unsafe {
        let _ = CloseHandle(handle);
    }
    if !ok {
        return None;
    }
    let file_index = ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64);
    Some((info.dwVolumeSerialNumber, file_index, info.nNumberOfLinks))
}

#[cfg(not(target_os = "windows"))]
pub fn query_file_hardlink_info(_path: &Path) -> Option<(u32, u64, u32)> {
    None
}

/// 并发遍历指定根目录（或整块盘符如 `D:\`），生成紧凑全盘节点树
pub fn walk_directory_to_tree(root: &Path, options: &WalkOptions) -> FsTree {
    walk_directory_to_tree_with_progress(root, options, None)
}

/// 带实时进度上报的并发遍历入口（供后台线程驱动界面进度条）
pub fn walk_directory_to_tree_with_progress(
    root: &Path,
    options: &WalkOptions,
    progress: Option<&ScanProgressTracker>,
) -> FsTree {
    let start = Instant::now();
    if let Some(p) = progress {
        p.set_backend("win32_parallel_walk");
        p.set_stage(ScanStage::IndexingVolumes, root.to_string_lossy().into_owned());
    }
    let root_modified = read_modified_unix(root);
    let mut tree = FsTree::with_capacity(root.to_string_lossy().to_string(), root_modified, 4096);
    let dedup = HardLinkDeduplicator::new();

    if !root.exists() {
        tree.stats.backend_name = "win32_parallel_walk".to_string();
        tree.stats.scan_duration_ms = start.elapsed().as_millis() as u64;
        tree.recompute_aggregates();
        return tree;
    }

    let root_id = tree.root_id().unwrap_or(0);
    let mut local_counters = WalkCounters::default();

    // 第一层展开：先读出根目录直接项，再按子目录并发分配到 Rayon 线程池
    let first_level = match list_dir_entries(root) {
        Ok(entries) => entries,
        Err(DirListError::AccessDenied) => {
            if let Some(n) = tree.node_mut(root_id) {
                n.flags |= node_flags::IS_ACCESS_DENIED;
            }
            tree.stats.backend_name = "win32_parallel_walk".to_string();
            tree.stats.scan_duration_ms = start.elapsed().as_millis() as u64;
            tree.recompute_aggregates();
            return tree;
        }
        Err(DirListError::Other) => {
            tree.stats.backend_name = "win32_parallel_walk".to_string();
            tree.stats.scan_duration_ms = start.elapsed().as_millis() as u64;
            tree.recompute_aggregates();
            return tree;
        }
    };

    let mut parallel_tasks: Vec<(NodeId, PathBuf, usize)> = Vec::new();

    for entry in first_level {
        let child_path = root.join(&entry.name);
        if is_excluded(&child_path, &options.exclude_paths) {
            continue;
        }

        if entry.is_reparse {
            local_counters.reparse_skipped_count += 1;
            continue;
        }

        if entry.is_dir {
            let child_id = tree.add_child(root_id, &entry.name, 0, entry.modified_unix, entry.flags);
            if let Some(p) = progress {
                p.add_counts(0, 1, 0);
            }
            if options.max_depth.is_none_or(|d| d > 1) {
                parallel_tasks.push((child_id, child_path, 1));
            }
        } else {
            let (counted_size, extra_flags) = account_file_size(
                &child_path,
                entry.size,
                options.hardlink_mode,
                false,
                &dedup,
                &mut local_counters,
            );
            if let Some(p) = progress {
                p.add_counts(1, 0, counted_size);
            }
            tree.add_child(
                root_id,
                &entry.name,
                counted_size,
                entry.modified_unix,
                entry.flags | extra_flags,
            );
        }
    }

    // 若顶层目录不多（例如 D:\ 只有少量顶级目录但单目录含几十万文件），按层继续展开至最多 3 层以打满多核吞吐
    for expand_round in 0..2 {
        let min_depth_needed = expand_round + 2;
        if parallel_tasks.len() >= 32 || options.max_depth.is_some_and(|d| d <= min_depth_needed) {
            break;
        }
        let mut expanded_tasks: Vec<(NodeId, PathBuf, usize)> = Vec::new();
        for (dir_id, dir_path, depth) in parallel_tasks {
            let dir_hardlink_hot = is_hardlink_hot_path(&dir_path);
            match list_dir_entries(&dir_path) {
                Ok(entries) => {
                    for entry in entries {
                        let sub_path = dir_path.join(&entry.name);
                        if is_excluded(&sub_path, &options.exclude_paths) {
                            continue;
                        }
                        if entry.is_reparse {
                            local_counters.reparse_skipped_count += 1;
                            continue;
                        }
                        if entry.is_dir {
                            let sub_id = tree.add_child(
                                dir_id,
                                &entry.name,
                                0,
                                entry.modified_unix,
                                entry.flags,
                            );
                            if let Some(p) = progress {
                                p.add_counts(0, 1, 0);
                            }
                            expanded_tasks.push((sub_id, sub_path, depth + 1));
                        } else {
                            let (counted_size, extra_flags) = account_file_size(
                                &sub_path,
                                entry.size,
                                options.hardlink_mode,
                                dir_hardlink_hot,
                                &dedup,
                                &mut local_counters,
                            );
                            if let Some(p) = progress {
                                p.add_counts(1, 0, counted_size);
                            }
                            tree.add_child(
                                dir_id,
                                &entry.name,
                                counted_size,
                                entry.modified_unix,
                                entry.flags | extra_flags,
                            );
                        }
                    }
                }
                Err(DirListError::AccessDenied) => {
                    if let Some(n) = tree.node_mut(dir_id) {
                        n.flags |= node_flags::IS_ACCESS_DENIED;
                    }
                }
                Err(DirListError::Other) => {}
            }
        }
        parallel_tasks = expanded_tasks;
    }

    // 并发遍历所有子任务，每个任务写入独立本地子树避免共享写锁
    let sub_results: Vec<(NodeId, FsTree, WalkCounters)> = parallel_tasks
        .into_par_iter()
        .map(|(attach_id, dir_path, start_depth)| {
            let mut sub_tree = FsTree::with_capacity(
                dir_path.to_string_lossy().to_string(),
                0,
                512,
            );
            let mut counters = WalkCounters::default();
            walk_subtree_iterative(
                &dir_path,
                start_depth,
                options,
                &dedup,
                progress,
                &mut sub_tree,
                &mut counters,
            );
            (attach_id, sub_tree, counters)
        })
        .collect();

    // 汇总各并行子树进入主紧凑树
    for (attach_id, sub_tree, counters) in sub_results {
        local_counters.merge(&counters);
        tree.merge_subtree(attach_id, &sub_tree, false);
    }

    tree.stats.hardlink_dedup_count = local_counters.hardlink_dedup_count;
    tree.stats.hardlink_saved_bytes = local_counters.hardlink_saved_bytes;
    tree.stats.reparse_skipped_count = local_counters.reparse_skipped_count;
    tree.stats.backend_name = "win32_parallel_walk".to_string();
    tree.recompute_aggregates();
    tree.stats.scan_duration_ms = start.elapsed().as_millis() as u64;
    tree
}

#[derive(Debug, Default)]
struct WalkCounters {
    hardlink_dedup_count: u64,
    hardlink_saved_bytes: u64,
    reparse_skipped_count: u64,
}

impl WalkCounters {
    fn merge(&mut self, other: &Self) {
        self.hardlink_dedup_count += other.hardlink_dedup_count;
        self.hardlink_saved_bytes += other.hardlink_saved_bytes;
        self.reparse_skipped_count += other.reparse_skipped_count;
    }
}

fn walk_subtree_iterative(
    root_dir: &Path,
    start_depth: usize,
    options: &WalkOptions,
    dedup: &HardLinkDeduplicator,
    progress: Option<&ScanProgressTracker>,
    tree: &mut FsTree,
    counters: &mut WalkCounters,
) {
    let Some(root_id) = tree.root_id() else {
        return;
    };
    let root_hot = is_hardlink_hot_path(root_dir);
    let mut stack: Vec<(NodeId, PathBuf, usize, bool)> =
        vec![(root_id, root_dir.to_path_buf(), start_depth, root_hot)];

    while let Some((parent_id, dir_path, depth, parent_hot)) = stack.pop() {
        if let Some(max_d) = options.max_depth
            && depth >= max_d
        {
            continue;
        }

        let entries = match list_dir_entries(&dir_path) {
            Ok(e) => e,
            Err(DirListError::AccessDenied) => {
                if let Some(n) = tree.node_mut(parent_id) {
                    n.flags |= node_flags::IS_ACCESS_DENIED;
                }
                continue;
            }
            Err(DirListError::Other) => continue,
        };

        let mut batch_files = 0u64;
        let mut batch_dirs = 0u64;
        let mut batch_bytes = 0u64;

        for entry in entries {
            let child_path = dir_path.join(&entry.name);
            if !options.exclude_paths.is_empty() && is_excluded(&child_path, &options.exclude_paths) {
                continue;
            }
            if entry.is_reparse {
                counters.reparse_skipped_count += 1;
                continue;
            }

            if entry.is_dir {
                let child_id = tree.add_child(parent_id, &entry.name, 0, entry.modified_unix, entry.flags);
                batch_dirs += 1;
                if options.max_depth.is_none_or(|max_d| depth + 1 < max_d) {
                    let child_hot = parent_hot || is_hardlink_hot_name(&entry.name);
                    stack.push((child_id, child_path, depth + 1, child_hot));
                }
            } else {
                let (counted_size, extra_flags) = account_file_size(
                    &child_path,
                    entry.size,
                    options.hardlink_mode,
                    parent_hot,
                    dedup,
                    counters,
                );
                batch_files += 1;
                batch_bytes = batch_bytes.saturating_add(counted_size);
                tree.add_child(
                    parent_id,
                    &entry.name,
                    counted_size,
                    entry.modified_unix,
                    entry.flags | extra_flags,
                );
            }
        }

        if let Some(p) = progress
            && (batch_files > 0 || batch_dirs > 0)
        {
            p.add_counts(batch_files, batch_dirs, batch_bytes);
        }
    }
}

/// 智能硬链接检查的大文件阈值（256 KB）：覆盖全盘 99% 以上字节同时跳过海量零碎小文件的额外句柄开销
const SMART_HARDLINK_SIZE_THRESHOLD: u64 = 256 * 1024;

#[inline]
fn is_hardlink_hot_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "winsxs"
            | "system32"
            | "syswow64"
            | ".pnpm"
            | "pnpm-store"
            | ".pnpm-store"
            | "scoop"
            | "assembly"
            | "installer"
    )
}

fn is_hardlink_hot_path(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    lower.contains(r"\winsxs")
        || lower.contains(r"\windows\system32")
        || lower.contains(r"\windows\syswow64")
        || lower.contains(r"\.pnpm")
        || lower.contains(r"\pnpm-store")
        || lower.contains(r"\scoop\")
}

#[inline]
fn account_file_size(
    path: &Path,
    raw_size: u64,
    mode: HardLinkMode,
    in_hardlink_hot_dir: bool,
    dedup: &HardLinkDeduplicator,
    counters: &mut WalkCounters,
) -> (u64, u16) {
    if raw_size == 0 {
        return (0, 0);
    }
    let should_check = match mode {
        HardLinkMode::Disabled => false,
        HardLinkMode::AllFiles => true,
        HardLinkMode::Smart => in_hardlink_hot_dir || raw_size >= SMART_HARDLINK_SIZE_THRESHOLD,
    };
    if !should_check {
        return (raw_size, 0);
    }
    if let Some((vol_serial, file_index, link_count)) = query_file_hardlink_info(path)
        && link_count > 1
        && dedup.mark_and_is_duplicate(vol_serial, file_index)
    {
        counters.hardlink_dedup_count += 1;
        counters.hardlink_saved_bytes = counters.hardlink_saved_bytes.saturating_add(raw_size);
        return (0, node_flags::IS_HARDLINK_DEDUPED);
    }
    (raw_size, 0)
}

#[inline]
fn is_excluded(path: &Path, exclude_paths: &HashSet<String>) -> bool {
    if exclude_paths.is_empty() {
        return false;
    }
    let norm = normalize_path_ref(path);
    exclude_paths.contains(&norm)
}

struct RawDirEntry {
    name: String,
    size: u64,
    modified_unix: i64,
    flags: u16,
    is_dir: bool,
    is_reparse: bool,
}

enum DirListError {
    AccessDenied,
    Other,
}

#[cfg(target_os = "windows")]
fn list_dir_entries(dir: &Path) -> Result<Vec<RawDirEntry>, DirListError> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_NO_MORE_FILES, GetLastError, INVALID_HANDLE_VALUE,
    };
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_ATTRIBUTE_SYSTEM, FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic,
        FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, WIN32_FIND_DATAW,
    };
    use windows::core::PCWSTR;

    let pattern = build_search_pattern(dir);
    let mut data = WIN32_FIND_DATAW::default();

    let handle = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            (&mut data as *mut WIN32_FIND_DATAW).cast(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };

    let handle = match handle {
        Ok(h) if h != INVALID_HANDLE_VALUE => h,
        _ => {
            let err = unsafe { GetLastError() };
            if err == ERROR_ACCESS_DENIED {
                return Err(DirListError::AccessDenied);
            }
            return Err(DirListError::Other);
        }
    };

    let mut entries = Vec::with_capacity(32);

    loop {
        let name_len = data
            .cFileName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(data.cFileName.len());
        let is_dot = (name_len == 1 && data.cFileName[0] == b'.' as u16)
            || (name_len == 2
                && data.cFileName[0] == b'.' as u16
                && data.cFileName[1] == b'.' as u16);

        if !is_dot && name_len > 0 {
            let name = OsString::from_wide(&data.cFileName[..name_len])
                .to_string_lossy()
                .into_owned();
            let attrs = data.dwFileAttributes;
            let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
            let is_reparse = (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;
            let mut flags = 0u16;
            if is_dir {
                flags |= node_flags::IS_DIR;
            }
            if is_reparse {
                flags |= node_flags::IS_REPARSE_SKIPPED;
            }
            if (attrs & FILE_ATTRIBUTE_HIDDEN.0) != 0 {
                flags |= node_flags::IS_HIDDEN;
            }
            if (attrs & FILE_ATTRIBUTE_SYSTEM.0) != 0 {
                flags |= node_flags::IS_SYSTEM;
            }
            let size = if is_dir {
                0
            } else {
                ((data.nFileSizeHigh as u64) << 32) | (data.nFileSizeLow as u64)
            };
            let modified_unix = filetime_to_unix_secs(
                data.ftLastWriteTime.dwHighDateTime,
                data.ftLastWriteTime.dwLowDateTime,
            );

            entries.push(RawDirEntry {
                name,
                size,
                modified_unix,
                flags,
                is_dir,
                is_reparse,
            });
        }

        let next_ok = unsafe { FindNextFileW(handle, &mut data).is_ok() };
        if !next_ok {
            let err = unsafe { GetLastError() };
            let _ = err == ERROR_NO_MORE_FILES;
            break;
        }
    }

    unsafe {
        let _ = FindClose(handle);
    }

    Ok(entries)
}

#[cfg(not(target_os = "windows"))]
fn list_dir_entries(dir: &Path) -> Result<Vec<RawDirEntry>, DirListError> {
    let rd = std::fs::read_dir(dir).map_err(|e| {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            DirListError::AccessDenied
        } else {
            DirListError::Other
        }
    })?;
    let mut entries = Vec::new();
    for entry in rd.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        let is_reparse = meta.file_type().is_symlink();
        let modified_unix = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let mut flags = 0u16;
        if is_dir {
            flags |= node_flags::IS_DIR;
        }
        if is_reparse {
            flags |= node_flags::IS_REPARSE_SKIPPED;
        }
        entries.push(RawDirEntry {
            name: entry.file_name().to_string_lossy().into_owned(),
            size: if is_dir { 0 } else { meta.len() },
            modified_unix,
            flags,
            is_dir,
            is_reparse,
        });
    }
    Ok(entries)
}

#[cfg(target_os = "windows")]
fn to_extended_wide_null(path: &Path) -> Vec<u16> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    let raw = path.as_os_str();
    let s = raw.to_string_lossy();
    if s.len() >= 240 && !s.starts_with(r"\\?\") {
        let extended = if let Some(unc) = s.strip_prefix(r"\\") {
            format!(r"\\?\UNC\{unc}")
        } else {
            format!(r"\\?\{s}")
        };
        OsStr::new(&extended)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    } else {
        raw.encode_wide().chain(std::iter::once(0)).collect()
    }
}

#[cfg(target_os = "windows")]
fn build_search_pattern(dir: &Path) -> Vec<u16> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    let raw = dir.to_string_lossy();
    let mut base = if raw.len() >= 238 && !raw.starts_with(r"\\?\") {
        if let Some(unc) = raw.strip_prefix(r"\\") {
            format!(r"\\?\UNC\{unc}")
        } else {
            format!(r"\\?\{raw}")
        }
    } else {
        raw.into_owned()
    };
    if !base.ends_with('\\') {
        base.push('\\');
    }
    base.push('*');
    OsStr::new(&base)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(target_os = "windows")]
#[inline]
fn filetime_to_unix_secs(high: u32, low: u32) -> i64 {
    const WINDOWS_TO_UNIX_EPOCH_SECS: i64 = 11_644_473_600;
    let ticks = ((high as u64) << 32) | (low as u64);
    let secs = (ticks / 10_000_000) as i64;
    secs.saturating_sub(WINDOWS_TO_UNIX_EPOCH_SECS)
}

fn read_modified_unix(path: &Path) -> i64 {
    std::fs::symlink_metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 仅供增量复扫或单子树刷新的公开辅助：重新扫描指定目录为独立 FsTree
pub fn walk_subtree_for_refresh(
    dir: &Path,
    options: &WalkOptions,
    dedup: &HardLinkDeduplicator,
) -> (FsTree, u64, u64, u64) {
    let mut sub = FsTree::with_capacity(dir.to_string_lossy().to_string(), read_modified_unix(dir), 256);
    let mut counters = WalkCounters::default();
    walk_subtree_iterative(dir, 0, options, dedup, None, &mut sub, &mut counters);
    sub.stats.hardlink_dedup_count = counters.hardlink_dedup_count;
    sub.stats.hardlink_saved_bytes = counters.hardlink_saved_bytes;
    sub.stats.reparse_skipped_count = counters.reparse_skipped_count;
    sub.recompute_aggregates();
    let _ = NO_NODE;
    (
        sub,
        counters.hardlink_dedup_count,
        counters.hardlink_saved_bytes,
        counters.reparse_skipped_count,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn hardlink_deduplication_and_exclusion_work_on_real_filesystem() {
        let tmp = TempDir::new().unwrap();
        let dir_a = tmp.path().join("DirA");
        let dir_b = tmp.path().join("DirB");
        let skip_dir = tmp.path().join("Ignored");
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();
        std::fs::create_dir_all(&skip_dir).unwrap();

        let file_a = dir_a.join("shared.bin");
        let file_b = dir_b.join("shared_hardlink.bin");
        let normal = dir_b.join("normal.txt");
        let skipped = skip_dir.join("big.bin");

        std::fs::write(&file_a, vec![7u8; 8192]).unwrap();
        std::fs::hard_link(&file_a, &file_b).unwrap();
        std::fs::write(&normal, vec![1u8; 1024]).unwrap();
        std::fs::write(&skipped, vec![9u8; 4096]).unwrap();

        let opts = WalkOptions::default().with_exclusions([skip_dir.to_string_lossy().to_string()]);
        let tree = walk_directory_to_tree(tmp.path(), &opts);

        assert_eq!(tree.stats.total_bytes, 8192 + 1024);
        assert_eq!(tree.stats.hardlink_dedup_count, 1);
        assert_eq!(tree.stats.hardlink_saved_bytes, 8192);
        assert!(tree.find_node_by_path(&skipped.to_string_lossy()).is_none());

        let node_a = tree.find_node_by_path(&file_a.to_string_lossy()).unwrap();
        let node_b = tree.find_node_by_path(&file_b.to_string_lossy()).unwrap();
        let sizes = [tree.node(node_a).unwrap().own_size, tree.node(node_b).unwrap().own_size];
        assert!(sizes.contains(&8192) && sizes.contains(&0));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn directory_junction_is_skipped_without_loop() {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let tmp = TempDir::new().unwrap();
        let sub = tmp.path().join("RealSub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("hello.txt"), vec![0u8; 512]).unwrap();

        let junction = sub.join("LoopBack");
        let status = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junction.to_string_lossy(),
                &tmp.path().to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J 应免管理员创建目录联接成功");

        let tree = walk_directory_to_tree(tmp.path(), &WalkOptions::default());
        assert_eq!(tree.stats.total_bytes, 512);
        assert!(tree.stats.reparse_skipped_count >= 1);
        assert!(tree.find_node_by_path(&junction.to_string_lossy()).is_none());
    }
}
