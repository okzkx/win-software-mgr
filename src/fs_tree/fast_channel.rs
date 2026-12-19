//! 可插拔极速只读扫描后端：探测本机 Everything 索引与管理员 MFT 只读能力，不可用时无缝回退本地增量缓存与 Win32 免管理员并发遍历。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::format::normalize_path_key;
use crate::fs_tree::cache::{
    cache_path_for_root, incremental_rescan_tree, load_tree_cache, save_tree_cache,
};
use crate::fs_tree::progress::{ScanProgressTracker, ScanStage};
use crate::fs_tree::tree::{FsTree, NodeId, node_flags};
use crate::fs_tree::walker::{WalkOptions, walk_directory_to_tree_with_progress};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 全盘文件索引后端类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndexBackendKind {
    EverythingCli,
    NtfsMftDirect,
    IncrementalCache,
    Win32ParallelWalk,
}

impl IndexBackendKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::EverythingCli => "everything_es_ipc",
            Self::NtfsMftDirect => "ntfs_mft_direct",
            Self::IncrementalCache => "win32_incremental_cache",
            Self::Win32ParallelWalk => "win32_parallel_walk",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::EverythingCli => "Everything 极速通道",
            Self::NtfsMftDirect => "NTFS MFT 直扫通道",
            Self::IncrementalCache => "本地增量缓存复扫",
            Self::Win32ParallelWalk => "Win32 免管理员并发扫描",
        }
    }
}

/// 本机极速通道探测报告（严格只读，绝不弹出 UAC 提权）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FastChannelStatus {
    pub everything_running: bool,
    pub es_cli_path: Option<String>,
    pub mft_direct_readable: bool,
    pub recommended_backend: IndexBackendKind,
    pub summary_label: String,
}

/// 探测当前机器可用的只读加速通道
pub fn probe_fast_channels(sample_drive: Option<&str>) -> FastChannelStatus {
    let everything_running = is_everything_service_running();
    let es_cli = find_es_cli_executable();
    let mft_direct_readable = sample_drive
        .map(can_open_volume_readonly_without_uac)
        .unwrap_or(false);

    let (recommended_backend, summary_label) = if everything_running && es_cli.is_some() {
        (
            IndexBackendKind::EverythingCli,
            "已检测到 Everything + ES 命令行接口（极速只读就绪）".to_string(),
        )
    } else if mft_direct_readable {
        (
            IndexBackendKind::NtfsMftDirect,
            "当前进程具备只读卷权限，支持极速通道与增量缓存".to_string(),
        )
    } else if everything_running {
        (
            IndexBackendKind::IncrementalCache,
            "已检测到 Everything（未装 ES 命令行），自动使用增量缓存 + 并发扫描".to_string(),
        )
    } else {
        (
            IndexBackendKind::Win32ParallelWalk,
            "免管理员并发扫描 + 本地增量缓存（无需提权或外部依赖）".to_string(),
        )
    };

    FastChannelStatus {
        everything_running,
        es_cli_path: es_cli.map(|p| p.to_string_lossy().into_owned()),
        mft_direct_readable,
        recommended_backend,
        summary_label,
    }
}

/// 统一全盘索引入口：按优先级自动尝试 极速只读通道 -> 本地增量缓存 -> Win32 免管理员并发遍历
pub fn scan_root_smart(
    root: &Path,
    options: &WalkOptions,
    cache_dir: Option<&Path>,
    prefer_fast_channel: bool,
) -> FsTree {
    scan_root_smart_with_progress(root, options, cache_dir, prefer_fast_channel, None)
}

/// 带实时进度回调的智能全盘索引入口
pub fn scan_root_smart_with_progress(
    root: &Path,
    options: &WalkOptions,
    cache_dir: Option<&Path>,
    prefer_fast_channel: bool,
    progress: Option<&ScanProgressTracker>,
) -> FsTree {
    // 1. 优先尝试 Everything 只读通道（仅当运行中且存在 es.exe 时）
    if prefer_fast_channel {
        let status = probe_fast_channels(None);
        if status.everything_running
            && let Some(es_path) = status.es_cli_path.as_deref()
        {
            if let Some(p) = progress {
                p.set_backend(IndexBackendKind::EverythingCli.id());
                p.set_stage(ScanStage::IndexingVolumes, root.to_string_lossy().into_owned());
            }
            if let Some(tree) = try_scan_via_everything_es(root, Path::new(es_path), options) {
                if let Some(p) = progress {
                    p.add_counts(tree.stats.total_files, tree.stats.total_dirs, tree.stats.total_bytes);
                }
                if let Some(dir) = cache_dir {
                    let cache_file = cache_path_for_root(dir, &tree.root_path);
                    let _ = save_tree_cache(&cache_file, &tree);
                }
                return tree;
            }
        }
    }

    // 2. 尝试读取本地二进制缓存并执行增量复扫
    if let Some(dir) = cache_dir {
        let cache_file = cache_path_for_root(dir, &root.to_string_lossy());
        if let Ok(Some(prev)) = load_tree_cache(&cache_file) {
            if let Some(p) = progress {
                p.set_backend(IndexBackendKind::IncrementalCache.id());
                p.set_stage(ScanStage::IndexingVolumes, root.to_string_lossy().into_owned());
            }
            let (tree, _inc_stats) = incremental_rescan_tree(root, &prev, options);
            if let Some(p) = progress {
                p.add_counts(tree.stats.total_files, tree.stats.total_dirs, tree.stats.total_bytes);
            }
            let _ = save_tree_cache(&cache_file, &tree);
            return tree;
        }
    }

    // 3. 安全回退至 2.1 免管理员高速并发遍历，并落盘缓存供下次秒级复用
    let tree = walk_directory_to_tree_with_progress(root, options, progress);
    if let Some(dir) = cache_dir {
        let cache_file = cache_path_for_root(dir, &tree.root_path);
        let _ = save_tree_cache(&cache_file, &tree);
    }
    tree
}

/// 扁平路径记录（供 Everything IPC / MFT 枚举等外部加速通道统一转为紧凑 FsTree）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatFsRecord {
    pub full_path: String,
    pub size_bytes: u64,
    pub is_dir: bool,
    pub modified_unix: i64,
}

/// 将任意极速通道产出的扁平记录列表构造成标准紧凑 `FsTree`
pub fn build_tree_from_flat_records(
    root_path: &str,
    records: &[FlatFsRecord],
    exclude_paths: &HashSet<String>,
    backend_name: &str,
) -> FsTree {
    let start = Instant::now();
    let mut tree = FsTree::with_capacity(root_path.to_string(), 0, records.len().saturating_add(16));
    let root_norm = normalize_path_key(&tree.root_path);
    let mut dir_index: HashMap<String, NodeId> = HashMap::with_capacity(records.len() / 8 + 16);
    dir_index.insert(root_norm.clone(), 0);

    // 确保目录优先于文件、浅层优先于深层，保证 parent < child 拓扑序
    let mut ordered: Vec<&FlatFsRecord> = records.iter().collect();
    ordered.sort_by(|a, b| {
        let da = a.full_path.bytes().filter(|&c| c == b'\\' || c == b'/').count();
        let db = b.full_path.bytes().filter(|&c| c == b'\\' || c == b'/').count();
        da.cmp(&db).then_with(|| b.is_dir.cmp(&a.is_dir))
    });

    for rec in ordered {
        let norm = normalize_path_key(&rec.full_path);
        if norm == root_norm || norm.is_empty() {
            continue;
        }
        if !is_under_root(&norm, &root_norm) {
            continue;
        }
        if is_path_or_ancestor_excluded(&norm, exclude_paths) {
            continue;
        }

        let rel = strip_root_prefix(&rec.full_path, &tree.root_path);
        if rel.is_empty() {
            continue;
        }
        let parts: Vec<&str> = rel
            .split(['\\', '/'])
            .filter(|s| !s.is_empty())
            .collect();
        if parts.is_empty() {
            continue;
        }

        // 逐层确保中间父目录节点存在
        let mut parent_id: NodeId = 0;
        let mut cur_norm = root_norm.clone();
        for &part in &parts[..parts.len() - 1] {
            append_norm_segment(&mut cur_norm, part);
            if let Some(&existing) = dir_index.get(&cur_norm) {
                parent_id = existing;
            } else {
                let new_dir = tree.add_child(parent_id, part, 0, 0, node_flags::IS_DIR);
                dir_index.insert(cur_norm.clone(), new_dir);
                parent_id = new_dir;
            }
        }

        let leaf_name = parts[parts.len() - 1];
        append_norm_segment(&mut cur_norm, leaf_name);

        if rec.is_dir {
            if let Some(&existing) = dir_index.get(&cur_norm) {
                if let Some(n) = tree.node_mut(existing)
                    && rec.modified_unix > 0
                {
                    n.modified_unix = rec.modified_unix;
                }
            } else {
                let new_id = tree.add_child(
                    parent_id,
                    leaf_name,
                    0,
                    rec.modified_unix,
                    node_flags::IS_DIR,
                );
                dir_index.insert(cur_norm, new_id);
            }
        } else {
            tree.add_child(parent_id, leaf_name, rec.size_bytes, rec.modified_unix, 0);
        }
    }

    tree.stats.backend_name = backend_name.to_string();
    tree.recompute_aggregates();
    tree.stats.scan_duration_ms = start.elapsed().as_millis() as u64;
    tree
}

fn try_scan_via_everything_es(
    root: &Path,
    es_exe: &Path,
    options: &WalkOptions,
) -> Option<FsTree> {
    let mut cmd = Command::new(es_exe);
    cmd.args([
        "-path",
        &root.to_string_lossy(),
        "-size",
        "-csv",
        "-no-header",
        "-full-path-and-name",
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let records = parse_es_csv_output(&text);
    if records.is_empty() {
        return None;
    }
    Some(build_tree_from_flat_records(
        &root.to_string_lossy(),
        &records,
        &options.exclude_paths,
        IndexBackendKind::EverythingCli.id(),
    ))
}

/// 解析 `es.exe -size -csv -no-header -full-path-and-name` 输出行
pub fn parse_es_csv_output(csv_text: &str) -> Vec<FlatFsRecord> {
    let mut records = Vec::new();
    for raw_line in csv_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        // ES CSV 行格式通常为 `<size>,"<full_path>"` 或 `"<full_path>",<size>`
        if let Some((first, second)) = split_two_csv_fields(line) {
            if let Ok(sz) = first.trim().parse::<u64>() {
                let p = second.trim().to_string();
                if !p.is_empty() {
                    records.push(FlatFsRecord {
                        full_path: p,
                        size_bytes: sz,
                        is_dir: false,
                        modified_unix: 0,
                    });
                }
            } else if first.trim().is_empty() && !second.trim().is_empty() {
                records.push(FlatFsRecord {
                    full_path: second.trim().to_string(),
                    size_bytes: 0,
                    is_dir: true,
                    modified_unix: 0,
                });
            } else if let Ok(sz) = second.trim().parse::<u64>() {
                let p = first.trim().to_string();
                if !p.is_empty() {
                    records.push(FlatFsRecord {
                        full_path: p,
                        size_bytes: sz,
                        is_dir: false,
                        modified_unix: 0,
                    });
                }
            }
        }
    }
    records
}

fn split_two_csv_fields(line: &str) -> Option<(String, String)> {
    let mut fields = Vec::with_capacity(2);
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                cur.push('"');
                let _ = chars.next();
            } else {
                in_quotes = !in_quotes;
            }
        } else if c == ',' && !in_quotes {
            fields.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    fields.push(cur);

    if fields.len() >= 2 {
        Some((fields[0].clone(), fields[1].clone()))
    } else {
        None
    }
}

fn is_under_root(norm_path: &str, root_norm: &str) -> bool {
    if root_norm.ends_with('\\') {
        norm_path.starts_with(root_norm)
    } else {
        norm_path.starts_with(root_norm)
            && norm_path.as_bytes().get(root_norm.len()) == Some(&b'\\')
    }
}

fn is_path_or_ancestor_excluded(norm_path: &str, exclude_paths: &HashSet<String>) -> bool {
    if exclude_paths.is_empty() {
        return false;
    }
    if exclude_paths.contains(norm_path) {
        return true;
    }
    for ex in exclude_paths {
        if is_under_root(norm_path, ex) {
            return true;
        }
    }
    false
}

fn strip_root_prefix<'a>(full_path: &'a str, root_path: &str) -> &'a str {
    let root_trimmed = root_path.trim_end_matches(['\\', '/']);
    if full_path.len() >= root_trimmed.len()
        && full_path[..root_trimmed.len()].eq_ignore_ascii_case(root_trimmed)
    {
        full_path[root_trimmed.len()..].trim_start_matches(['\\', '/'])
    } else {
        ""
    }
}

fn append_norm_segment(base: &mut String, seg: &str) {
    if !base.ends_with('\\') {
        base.push('\\');
    }
    base.push_str(&seg.to_ascii_lowercase());
}

#[cfg(target_os = "windows")]
fn is_everything_service_running() -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::PCWSTR;

    for class_name in ["EVERYTHING_TASKBAR_NOTIFICATION", "EVERYTHING"] {
        let wide: Vec<u16> = OsStr::new(class_name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        if let Ok(hwnd) = unsafe { FindWindowW(PCWSTR(wide.as_ptr()), PCWSTR::null()) }
            && !hwnd.is_invalid()
        {
            return true;
        }
    }
    false
}

#[cfg(not(target_os = "windows"))]
fn is_everything_service_running() -> bool {
    false
}

fn find_es_cli_executable() -> Option<PathBuf> {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("es.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(base) = std::env::var(env_key) {
            let candidate = PathBuf::from(base).join("Everything").join("es.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn can_open_volume_readonly_without_uac(drive_root: &str) -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };
    use windows::core::PCWSTR;

    let letter = match drive_root.chars().next() {
        Some(c) if c.is_ascii_alphabetic() => c.to_ascii_uppercase(),
        _ => return false,
    };
    let vol_device = format!(r"\\.\{letter}:");
    let wide: Vec<u16> = OsStr::new(&vol_device)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    };
    if let Ok(h) = handle {
        unsafe {
            let _ = CloseHandle(h);
        }
        true
    } else {
        false
    }
}

#[cfg(not(target_os = "windows"))]
fn can_open_volume_readonly_without_uac(_drive_root: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn flat_records_and_es_csv_build_accurate_tree() {
        let csv = r#"
,"D:\Games"
,"D:\Games\HollowKnight"
2048,"D:\Games\HollowKnight\hollow.exe"
4096,"D:\Games\HollowKnight\data.pak"
9999,"D:\Ignored\skip.bin"
"#;
        let records = parse_es_csv_output(csv);
        assert_eq!(records.len(), 5);

        let mut excluded = HashSet::new();
        excluded.insert(normalize_path_key(r"D:\Ignored"));
        let tree = build_tree_from_flat_records(r"D:\", &records, &excluded, "everything_es_ipc");

        assert_eq!(tree.stats.total_bytes, 6144);
        assert_eq!(tree.stats.total_files, 2);
        assert!(tree.find_node_by_path(r"D:\Games\HollowKnight\data.pak").is_some());
        assert!(tree.find_node_by_path(r"D:\Ignored\skip.bin").is_none());
    }

    #[test]
    fn smart_scan_falls_back_gracefully_without_admin_or_external_tools() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().join("Sample");
        let cache_dir = tmp.path().join("Cache");
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::write(data_dir.join("note.txt"), vec![0u8; 1234]).unwrap();

        let status = probe_fast_channels(Some(r"C:\"));
        assert!(!status.summary_label.is_empty());

        // 关闭极速通道也能稳定通过常规遍历并落盘缓存
        let tree1 = scan_root_smart(&data_dir, &WalkOptions::default(), Some(&cache_dir), false);
        assert_eq!(tree1.stats.total_bytes, 1234);
        assert_eq!(tree1.stats.backend_name, IndexBackendKind::Win32ParallelWalk.id());

        // 二次调用缓存路径完整存在且不报错
        let tree2 = scan_root_smart(&data_dir, &WalkOptions::default(), Some(&cache_dir), true);
        assert_eq!(tree2.stats.total_bytes, 1234);
    }
}
