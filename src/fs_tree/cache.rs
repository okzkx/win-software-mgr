//! 全盘紧凑树本地二进制缓存与按目录修改时间增量复扫。
//!
//! 缓存默认存放在 `%LOCALAPPDATA%\WinAtlas\cache`（独立于 Git 清册目录），
//! 不污染版本历史，且版本不匹配或文件损坏时自动静默回退全量扫描。

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

use crate::format::normalize_path_key;
use crate::fs_tree::tree::{FsNode, FsTree, FsTreeStats, NO_NODE, NodeId, node_flags};
use crate::fs_tree::walker::{
    HardLinkDeduplicator, WalkOptions, walk_directory_to_tree, walk_subtree_for_refresh,
};

const CACHE_MAGIC: &[u8; 8] = b"WATREE01";
const CACHE_VERSION: u32 = 1;

/// 带时间戳的缓存读回结果
#[derive(Debug, Clone)]
pub struct LoadedTreeCache {
    pub saved_at_unix: i64,
    pub tree: FsTree,
}

/// 增量复扫统计指标
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IncrementalStats {
    pub reused_subtrees: u64,
    pub reused_nodes: u64,
    pub rescanned_subtrees: u64,
}

/// 默认缓存目录：`%LOCALAPPDATA%\WinAtlas\cache`（与 Git 清册目录 catalog 同级隔离）
pub fn default_cache_dir() -> PathBuf {
    let base = dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("WinAtlas").join("cache")
}

/// 为指定扫描根生成确定性的缓存文件路径
pub fn cache_path_for_root(cache_dir: &Path, root_path: &str) -> PathBuf {
    let norm = normalize_path_key(root_path);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in norm.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let prefix = if norm.len() >= 2 && norm.as_bytes()[1] == b':' {
        format!("vol_{}", norm.chars().next().unwrap_or('x'))
    } else {
        "dir".to_string()
    };
    cache_dir.join(format!("{prefix}_{hash:016x}.watree"))
}

/// 将紧凑节点树原子写入本地二进制缓存文件
pub fn save_tree_cache(cache_file: &Path, tree: &FsTree) -> Result<()> {
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    save_tree_cache_with_timestamp(cache_file, tree, now_unix)
}

/// 指定写入时间戳保存缓存（便于单元测试构造可控时间基准）
pub fn save_tree_cache_with_timestamp(
    cache_file: &Path,
    tree: &FsTree,
    saved_at_unix: i64,
) -> Result<()> {
    if let Some(parent) = cache_file.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("创建索引缓存目录失败: {}", parent.display()))?;
    }

    let tmp_path = cache_file.with_extension("watree.tmp");
    {
        let file = File::create(&tmp_path)
            .with_context(|| format!("创建临时缓存文件失败: {}", tmp_path.display()))?;
        let mut w = BufWriter::with_capacity(256 * 1024, file);

        w.write_all(CACHE_MAGIC)?;
        write_u32(&mut w, CACHE_VERSION)?;
        write_i64(&mut w, saved_at_unix)?;

        write_str(&mut w, &tree.root_path)?;
        write_str(&mut w, &tree.stats.backend_name)?;
        write_u64(&mut w, tree.stats.hardlink_dedup_count)?;
        write_u64(&mut w, tree.stats.hardlink_saved_bytes)?;
        write_u64(&mut w, tree.stats.reparse_skipped_count)?;
        write_u64(&mut w, tree.stats.scan_duration_ms)?;

        // 连续名称池
        write_u64(&mut w, tree.name_pool.len() as u64)?;
        w.write_all(tree.name_pool.as_bytes())?;

        // 紧凑节点数组
        write_u64(&mut w, tree.nodes.len() as u64)?;
        for node in &tree.nodes {
            write_u32(&mut w, node.parent)?;
            write_u32(&mut w, node.first_child)?;
            write_u32(&mut w, node.next_sibling)?;
            write_u32(&mut w, node.name_offset)?;
            write_u16(&mut w, node.name_len)?;
            write_u16(&mut w, node.flags)?;
            write_u64(&mut w, node.own_size)?;
            write_i64(&mut w, node.modified_unix)?;
        }
        w.flush()?;
    }

    if cache_file.exists() {
        let _ = std::fs::remove_file(cache_file);
    }
    std::fs::rename(&tmp_path, cache_file)
        .with_context(|| format!("提交索引缓存文件失败: {}", cache_file.display()))?;
    Ok(())
}

/// 从本地缓存文件读取紧凑节点树；若不存在、版本不符或损坏则返回 `Ok(None)` 以安全降级全量扫描
pub fn load_tree_cache(cache_file: &Path) -> Result<Option<LoadedTreeCache>> {
    if !cache_file.is_file() {
        return Ok(None);
    }
    match load_tree_cache_strict(cache_file) {
        Ok(loaded) => Ok(Some(loaded)),
        Err(_) => Ok(None),
    }
}

fn load_tree_cache_strict(cache_file: &Path) -> Result<LoadedTreeCache> {
    let file = File::open(cache_file)?;
    let mut r = BufReader::with_capacity(256 * 1024, file);

    let mut magic = [0u8; 8];
    r.read_exact(&mut magic)?;
    if &magic != CACHE_MAGIC {
        bail!("缓存文件魔数不匹配");
    }
    let version = read_u32(&mut r)?;
    if version != CACHE_VERSION {
        bail!("缓存版本不匹配: {version}");
    }
    let saved_at_unix = read_i64(&mut r)?;

    let root_path = read_str(&mut r)?;
    let backend_name = read_str(&mut r)?;
    let hardlink_dedup_count = read_u64(&mut r)?;
    let hardlink_saved_bytes = read_u64(&mut r)?;
    let reparse_skipped_count = read_u64(&mut r)?;
    let scan_duration_ms = read_u64(&mut r)?;

    let pool_len = read_u64(&mut r)? as usize;
    if pool_len > 2 * 1024 * 1024 * 1024 {
        bail!("缓存名称池尺寸异常");
    }
    let mut pool_bytes = vec![0u8; pool_len];
    r.read_exact(&mut pool_bytes)?;
    let name_pool = String::from_utf8(pool_bytes).context("缓存名称池 UTF-8 损坏")?;

    let node_count = read_u64(&mut r)? as usize;
    if node_count > 50_000_000 {
        bail!("缓存节点数量异常");
    }
    let mut nodes = Vec::with_capacity(node_count);
    for _ in 0..node_count {
        let parent = read_u32(&mut r)?;
        let first_child = read_u32(&mut r)?;
        let next_sibling = read_u32(&mut r)?;
        let name_offset = read_u32(&mut r)?;
        let name_len = read_u16(&mut r)?;
        let flags = read_u16(&mut r)?;
        let own_size = read_u64(&mut r)?;
        let modified_unix = read_i64(&mut r)?;

        let end = (name_offset as usize).saturating_add(name_len as usize);
        if end > name_pool.len() {
            bail!("缓存节点名称切片越界");
        }
        nodes.push(FsNode {
            parent,
            first_child,
            next_sibling,
            name_offset,
            name_len,
            flags,
            own_size,
            subtree_size: own_size,
            subtree_files: 0,
            subtree_dirs: 0,
            modified_unix,
        });
    }

    let mut tree = FsTree {
        root_path,
        name_pool,
        nodes,
        stats: FsTreeStats {
            hardlink_dedup_count,
            hardlink_saved_bytes,
            reparse_skipped_count,
            scan_duration_ms,
            backend_name,
            ..FsTreeStats::default()
        },
    };
    tree.recompute_aggregates();

    Ok(LoadedTreeCache {
        saved_at_unix,
        tree,
    })
}

/// 利用旧缓存执行按目录修改时间增量复扫：
/// - 若某个子目录的修改时间与旧缓存一致，且早于旧缓存保存时刻超过 2 秒（防同秒竞态），则直接内存复用整棵旧子树；
/// - 否则仅重新遍历发生变动的分支并自底向上重新汇总。
pub fn incremental_rescan_tree(
    root: &Path,
    prev: &LoadedTreeCache,
    options: &WalkOptions,
) -> (FsTree, IncrementalStats) {
    let start = Instant::now();
    let root_norm = normalize_path_key(&root.to_string_lossy());
    let prev_norm = normalize_path_key(&prev.tree.root_path);
    if root_norm != prev_norm || prev.tree.is_empty() {
        let fresh = walk_directory_to_tree(root, options);
        return (
            fresh,
            IncrementalStats {
                rescanned_subtrees: 1,
                ..IncrementalStats::default()
            },
        );
    }

    let root_mtime = read_dir_mtime_unix(root);
    let mut new_tree = FsTree::with_capacity(
        root.to_string_lossy().to_string(),
        root_mtime,
        prev.tree.len().min(65_536),
    );
    let new_root_id = new_tree.root_id().unwrap_or(0);
    let prev_root_id = prev.tree.root_id().unwrap_or(0);

    // 建立旧根直接子项的名称索引（小写 -> NodeId）
    let mut prev_children: HashMap<String, NodeId> = HashMap::new();
    for cid in prev.tree.children(prev_root_id) {
        prev_children.insert(prev.tree.node_name(cid).to_ascii_lowercase(), cid);
    }

    let dedup = HardLinkDeduplicator::new();
    let mut inc_stats = IncrementalStats::default();
    let mut total_hl_count = 0u64;
    let mut total_hl_saved = 0u64;
    let mut total_reparse = 0u64;

    let Ok(rd) = std::fs::read_dir(root) else {
        let fresh = walk_directory_to_tree(root, options);
        return (
            fresh,
            IncrementalStats {
                rescanned_subtrees: 1,
                ..IncrementalStats::default()
            },
        );
    };

    for entry in rd.flatten() {
        let child_path = entry.path();
        let norm_child = normalize_path_key(&child_path.to_string_lossy());
        if options.exclude_paths.contains(&norm_child) {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&child_path) else {
            continue;
        };
        if is_reparse_metadata(&child_path, &meta) {
            total_reparse += 1;
            continue;
        }

        let name = entry.file_name().to_string_lossy().into_owned();
        let mtime = meta_modified_unix(&meta);

        if meta.is_dir() {
            let prev_match = prev_children
                .get(&name.to_ascii_lowercase())
                .copied()
                .and_then(|pid| prev.tree.node(pid).map(|n| (pid, *n)));

            let can_reuse = prev_match.is_some_and(|(_, pnode)| {
                pnode.is_dir()
                    && !pnode.is_access_denied()
                    && pnode.modified_unix == mtime
                    && pnode.modified_unix > 0
                    && prev.saved_at_unix.saturating_sub(mtime) > 2
            });

            if let Some((prev_cid, _)) = prev_match
                && can_reuse
            {
                let copied = copy_subtree_from_prev(&prev.tree, prev_cid, &mut new_tree, new_root_id);
                inc_stats.reused_subtrees += 1;
                inc_stats.reused_nodes += copied;
            } else {
                let child_id = new_tree.add_child(new_root_id, &name, 0, mtime, node_flags::IS_DIR);
                let (sub, hl_c, hl_s, rp) = walk_subtree_for_refresh(&child_path, options, &dedup);
                total_hl_count += hl_c;
                total_hl_saved += hl_s;
                total_reparse += rp;
                new_tree.merge_subtree(child_id, &sub, false);
                inc_stats.rescanned_subtrees += 1;
            }
        } else {
            new_tree.add_child(new_root_id, &name, meta.len(), mtime, 0);
        }
    }

    new_tree.stats.hardlink_dedup_count = total_hl_count;
    new_tree.stats.hardlink_saved_bytes = total_hl_saved;
    new_tree.stats.reparse_skipped_count = total_reparse;
    new_tree.stats.backend_name = if inc_stats.reused_subtrees > 0 {
        "win32_incremental_cache".to_string()
    } else {
        "win32_parallel_walk".to_string()
    };
    new_tree.recompute_aggregates();
    new_tree.stats.scan_duration_ms = start.elapsed().as_millis() as u64;
    (new_tree, inc_stats)
}

/// 将旧树中的整棵子树复制到新树的 `dst_parent` 下，返回复制节点数
fn copy_subtree_from_prev(
    prev: &FsTree,
    src_root: NodeId,
    dst: &mut FsTree,
    dst_parent: NodeId,
) -> u64 {
    let Some(root_node) = prev.node(src_root) else {
        return 0;
    };
    let new_root = dst.add_child(
        dst_parent,
        prev.node_name(src_root),
        root_node.own_size,
        root_node.modified_unix,
        root_node.flags,
    );
    let mut copied = 1u64;
    let mut stack: Vec<(NodeId, NodeId)> = vec![(src_root, new_root)];

    while let Some((old_parent, new_parent)) = stack.pop() {
        for old_child in prev.children(old_parent) {
            if let Some(cn) = prev.node(old_child) {
                let new_child = dst.add_child(
                    new_parent,
                    prev.node_name(old_child),
                    cn.own_size,
                    cn.modified_unix,
                    cn.flags,
                );
                copied += 1;
                if cn.first_child != NO_NODE {
                    stack.push((old_child, new_child));
                }
            }
        }
    }
    copied
}

fn read_dir_mtime_unix(path: &Path) -> i64 {
    std::fs::symlink_metadata(path)
        .ok()
        .map(|m| meta_modified_unix(&m))
        .unwrap_or(0)
}

fn meta_modified_unix(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn is_reparse_metadata(path: &Path, meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        let _ = path;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        false
    }
}

fn write_u16<W: Write>(w: &mut W, v: u16) -> Result<()> {
    w.write_all(&v.to_le_bytes())?;
    Ok(())
}

fn write_u32<W: Write>(w: &mut W, v: u32) -> Result<()> {
    w.write_all(&v.to_le_bytes())?;
    Ok(())
}

fn write_u64<W: Write>(w: &mut W, v: u64) -> Result<()> {
    w.write_all(&v.to_le_bytes())?;
    Ok(())
}

fn write_i64<W: Write>(w: &mut W, v: i64) -> Result<()> {
    w.write_all(&v.to_le_bytes())?;
    Ok(())
}

fn write_str<W: Write>(w: &mut W, s: &str) -> Result<()> {
    write_u32(w, s.len() as u32)?;
    w.write_all(s.as_bytes())?;
    Ok(())
}

fn read_u16<R: Read>(r: &mut R) -> Result<u16> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_le_bytes(b))
}

fn read_u32<R: Read>(r: &mut R) -> Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64<R: Read>(r: &mut R) -> Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

fn read_i64<R: Read>(r: &mut R) -> Result<i64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(i64::from_le_bytes(b))
}

fn read_str<R: Read>(r: &mut R) -> Result<String> {
    let len = read_u32(r)? as usize;
    if len > 16 * 1024 * 1024 {
        bail!("缓存字符串长度异常");
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    String::from_utf8(buf).context("缓存字符串 UTF-8 损坏")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn cache_roundtrip_corruption_fallback_and_incremental_rescan_work() {
        let tmp = TempDir::new().unwrap();
        let scan_root = tmp.path().join("DataRoot");
        let cache_dir = tmp.path().join("CacheDir");
        let dir_unchanged = scan_root.join("Unchanged");
        let dir_changed = scan_root.join("Changed");
        std::fs::create_dir_all(&dir_unchanged).unwrap();
        std::fs::create_dir_all(&dir_changed).unwrap();

        std::fs::write(dir_unchanged.join("keep.bin"), vec![1u8; 3000]).unwrap();
        std::fs::write(dir_changed.join("v1.bin"), vec![2u8; 1000]).unwrap();

        let opts = WalkOptions::default();
        let initial = walk_directory_to_tree(&scan_root, &opts);
        assert_eq!(initial.stats.total_bytes, 4000);

        let cache_file = cache_path_for_root(&cache_dir, &scan_root.to_string_lossy());
        // 使用偏未来的保存时间模拟“未改动分支已沉淀超过 2 秒”，验证增量分支复用
        let fake_saved_at = read_dir_mtime_unix(&dir_unchanged) + 60;
        save_tree_cache_with_timestamp(&cache_file, &initial, fake_saved_at).unwrap();

        let loaded = load_tree_cache(&cache_file)
            .unwrap()
            .expect("刚写入的缓存应能完整读回");
        assert_eq!(loaded.tree.len(), initial.len());
        assert_eq!(loaded.tree.stats.total_bytes, initial.stats.total_bytes);
        assert_eq!(
            loaded
                .tree
                .find_node_by_path(&dir_unchanged.join("keep.bin").to_string_lossy())
                .and_then(|id| loaded.tree.node(id))
                .map(|n| n.own_size),
            Some(3000)
        );

        // 破坏缓存魔数应安全回退返回 None，绝不报错崩盘
        let bad_file = cache_dir.join("corrupted.watree");
        std::fs::write(&bad_file, b"CORRUPTED_DATA").unwrap();
        assert!(load_tree_cache(&bad_file).unwrap().is_none());

        // 修改 Changed 目录并构造缓存中 Changed 目录为更早的 mtime（确保跨时间戳变化被识别）
        let mut modified_prev = loaded.clone();
        if let Some(cid) = modified_prev
            .tree
            .find_node_by_path(&dir_changed.to_string_lossy())
            && let Some(cn) = modified_prev.tree.node_mut(cid)
        {
            cn.modified_unix -= 100;
        }
        std::fs::write(dir_changed.join("v2.bin"), vec![3u8; 2500]).unwrap();

        let (inc_tree, inc_stats) = incremental_rescan_tree(&scan_root, &modified_prev, &opts);
        let fresh_tree = walk_directory_to_tree(&scan_root, &opts);

        assert_eq!(inc_tree.stats.total_bytes, fresh_tree.stats.total_bytes);
        assert_eq!(inc_tree.stats.total_bytes, 6500);
        assert_eq!(inc_stats.reused_subtrees, 1, "Unchanged 分支应直接复用旧缓存子树");
        assert_eq!(inc_stats.rescanned_subtrees, 1, "仅 Changed 分支应被重新遍历");
    }
}
