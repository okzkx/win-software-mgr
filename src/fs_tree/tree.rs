//! 紧凑全盘文件节点树：用定长节点数组 + 连续名称池存储百万级文件，支持路径还原与自底向上汇总。

use serde::{Deserialize, Serialize};

use crate::format::normalize_path_key;

/// 紧凑节点索引编号
pub type NodeId = u32;

/// 空节点哨兵值（表示无父节点、无子节点或无兄弟节点）
pub const NO_NODE: NodeId = u32::MAX;

/// 节点属性位标志
pub mod node_flags {
    pub const IS_DIR: u16 = 1 << 0;
    pub const IS_ACCESS_DENIED: u16 = 1 << 1;
    pub const IS_REPARSE_SKIPPED: u16 = 1 << 2;
    pub const IS_HARDLINK_DEDUPED: u16 = 1 << 3;
    pub const IS_HIDDEN: u16 = 1 << 4;
    pub const IS_SYSTEM: u16 = 1 << 5;
}

/// 单个文件或目录的紧凑节点元数据（严格控制在 64 字节以内）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsNode {
    pub parent: NodeId,
    pub first_child: NodeId,
    pub next_sibling: NodeId,
    pub name_offset: u32,
    pub name_len: u16,
    pub flags: u16,
    /// 文件自身计费大小（已去重硬链接副本为 0；目录自身为 0）
    pub own_size: u64,
    /// 子树总计费大小（文件等于 own_size，目录等于全部子孙之和）
    pub subtree_size: u64,
    /// 子树文件总数（不含目录本身）
    pub subtree_files: u32,
    /// 子树子目录总数（不含目录本身）
    pub subtree_dirs: u32,
    /// 最后修改时间（Unix 秒）
    pub modified_unix: i64,
}

// 静态编译期保证：单节点元数据大小绝不超过 64 字节，百万节点内存占用严格可控
const _: () = assert!(std::mem::size_of::<FsNode>() <= 64);

impl FsNode {
    #[inline]
    pub fn is_dir(&self) -> bool {
        (self.flags & node_flags::IS_DIR) != 0
    }

    #[inline]
    pub fn is_access_denied(&self) -> bool {
        (self.flags & node_flags::IS_ACCESS_DENIED) != 0
    }

    #[inline]
    pub fn is_reparse_skipped(&self) -> bool {
        (self.flags & node_flags::IS_REPARSE_SKIPPED) != 0
    }

    #[inline]
    pub fn is_hardlink_deduped(&self) -> bool {
        (self.flags & node_flags::IS_HARDLINK_DEDUPED) != 0
    }

    #[inline]
    pub fn is_hidden(&self) -> bool {
        (self.flags & node_flags::IS_HIDDEN) != 0
    }

    #[inline]
    pub fn is_system(&self) -> bool {
        (self.flags & node_flags::IS_SYSTEM) != 0
    }
}

/// 全盘遍历统计指标
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsTreeStats {
    pub total_nodes: u64,
    pub total_files: u64,
    pub total_dirs: u64,
    pub total_bytes: u64,
    pub hardlink_dedup_count: u64,
    pub hardlink_saved_bytes: u64,
    pub reparse_skipped_count: u64,
    pub access_denied_dirs: u64,
    pub scan_duration_ms: u64,
    pub backend_name: String,
}

/// 紧凑全盘文件树（一棵树可对应一个卷根或指定目录根）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FsTree {
    /// 扫描根规范路径（如 `D:\` 或 `C:\Users\Demo`）
    pub root_path: String,
    /// 连续 UTF-8 名称池，所有文件/文件夹的基名拼在此处
    pub name_pool: String,
    /// 紧凑节点数组；索引 0 恒为根节点，且满足 parent < child 拓扑序
    pub nodes: Vec<FsNode>,
    /// 遍历统计指标
    pub stats: FsTreeStats,
}

impl FsTree {
    /// 创建以 `root_path` 为根的空紧凑树（根节点编号固定为 0）
    pub fn new(root_path: impl Into<String>, root_modified_unix: i64) -> Self {
        let root_path = normalize_root_display(&root_path.into());
        let mut tree = Self {
            root_path: root_path.clone(),
            name_pool: String::new(),
            nodes: Vec::new(),
            stats: FsTreeStats::default(),
        };
        let (name_offset, name_len) = tree.intern_name(&root_path);
        tree.nodes.push(FsNode {
            parent: NO_NODE,
            first_child: NO_NODE,
            next_sibling: NO_NODE,
            name_offset,
            name_len,
            flags: node_flags::IS_DIR,
            own_size: 0,
            subtree_size: 0,
            subtree_files: 0,
            subtree_dirs: 0,
            modified_unix: root_modified_unix,
        });
        tree
    }

    /// 预分配节点与名称池容量以减少扩容拷贝
    pub fn with_capacity(
        root_path: impl Into<String>,
        root_modified_unix: i64,
        estimated_nodes: usize,
    ) -> Self {
        let mut tree = Self::new(root_path, root_modified_unix);
        tree.nodes.reserve(estimated_nodes);
        tree.name_pool.reserve(estimated_nodes.saturating_mul(16));
        tree
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    #[inline]
    pub fn root_id(&self) -> Option<NodeId> {
        if self.nodes.is_empty() { None } else { Some(0) }
    }

    #[inline]
    pub fn node(&self, id: NodeId) -> Option<&FsNode> {
        self.nodes.get(id as usize)
    }

    #[inline]
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut FsNode> {
        self.nodes.get_mut(id as usize)
    }

    /// 取出节点基名切片（零分配）
    #[inline]
    pub fn node_name(&self, id: NodeId) -> &str {
        let Some(node) = self.nodes.get(id as usize) else {
            return "";
        };
        let start = node.name_offset as usize;
        let end = start.saturating_add(node.name_len as usize);
        self.name_pool.get(start..end).unwrap_or("")
    }

    /// 在指定父节点下追加一个子节点并返回其 NodeId
    pub fn add_child(
        &mut self,
        parent: NodeId,
        name: &str,
        own_size: u64,
        modified_unix: i64,
        flags: u16,
    ) -> NodeId {
        let id = self.nodes.len() as NodeId;
        let (name_offset, name_len) = self.intern_name(name);
        let prev_first = self
            .nodes
            .get(parent as usize)
            .map(|p| p.first_child)
            .unwrap_or(NO_NODE);

        let is_dir = (flags & node_flags::IS_DIR) != 0;
        let effective_size = if is_dir { 0 } else { own_size };

        self.nodes.push(FsNode {
            parent,
            first_child: NO_NODE,
            next_sibling: prev_first,
            name_offset,
            name_len,
            flags,
            own_size: effective_size,
            subtree_size: effective_size,
            subtree_files: 0,
            subtree_dirs: 0,
            modified_unix,
        });

        if let Some(p) = self.nodes.get_mut(parent as usize) {
            p.first_child = id;
        }
        id
    }

    /// 将另一棵独立构造的子树挂接到 `attach_parent` 之下（保留 parent < child 拓扑顺序）
    ///
    /// 若 `attach_root_as_child` 为 true，则把 `sub` 的根节点作为 `attach_parent` 的新子节点；
    /// 否则把 `sub` 根节点的直接子项挂到 `attach_parent` 下并合并根节点标志。
    pub fn merge_subtree(
        &mut self,
        attach_parent: NodeId,
        sub: &FsTree,
        attach_root_as_child: bool,
    ) {
        if sub.nodes.is_empty() || (attach_parent as usize) >= self.nodes.len() {
            return;
        }

        if !attach_root_as_child {
            // 仅把 sub 根下的全部后代搬到 attach_parent 下
            let mut id_map = vec![NO_NODE; sub.nodes.len()];
            id_map[0] = attach_parent;
            if let (Some(dst), Some(src_root)) = (self.nodes.get_mut(attach_parent as usize), sub.nodes.first()) {
                dst.flags |= src_root.flags;
            }
            for old_idx in 1..sub.nodes.len() {
                let src = sub.nodes[old_idx];
                let mapped_parent = id_map
                    .get(src.parent as usize)
                    .copied()
                    .unwrap_or(NO_NODE);
                if mapped_parent == NO_NODE {
                    continue;
                }
                let name = sub.node_name(old_idx as NodeId);
                let new_id = self.add_child(
                    mapped_parent,
                    name,
                    src.own_size,
                    src.modified_unix,
                    src.flags,
                );
                id_map[old_idx] = new_id;
            }
            return;
        }

        let mut id_map = vec![NO_NODE; sub.nodes.len()];
        for (old_idx, src) in sub.nodes.iter().enumerate() {
            let mapped_parent = if old_idx == 0 {
                attach_parent
            } else {
                id_map
                    .get(src.parent as usize)
                    .copied()
                    .unwrap_or(NO_NODE)
            };
            if mapped_parent == NO_NODE {
                continue;
            }
            let name = sub.node_name(old_idx as NodeId);
            let new_id = self.add_child(
                mapped_parent,
                name,
                src.own_size,
                src.modified_unix,
                src.flags,
            );
            id_map[old_idx] = new_id;
        }
    }

    /// 遍历节点的直接子节点迭代器
    pub fn children(&self, id: NodeId) -> ChildIter<'_> {
        let next = self
            .nodes
            .get(id as usize)
            .map(|n| n.first_child)
            .unwrap_or(NO_NODE);
        ChildIter { tree: self, next }
    }

    /// 返回按子树占用降序排列的直接子节点列表（目录与文件混合排序，同大小按名称升序）
    pub fn children_sorted_by_size(&self, id: NodeId) -> Vec<NodeId> {
        let mut items: Vec<NodeId> = self.children(id).collect();
        items.sort_by(|&a, &b| {
            let na = &self.nodes[a as usize];
            let nb = &self.nodes[b as usize];
            nb.subtree_size
                .cmp(&na.subtree_size)
                .then_with(|| nb.is_dir().cmp(&na.is_dir()))
                .then_with(|| {
                    self.node_name(a)
                        .to_ascii_lowercase()
                        .cmp(&self.node_name(b).to_ascii_lowercase())
                })
        });
        items
    }

    /// 按节点编号反向拼接出完整磁盘路径（无额外常驻路径内存开销）
    pub fn full_path(&self, id: NodeId) -> String {
        if (id as usize) >= self.nodes.len() {
            return String::new();
        }
        if id == 0 {
            return self.root_path.clone();
        }

        let mut segments: Vec<&str> = Vec::with_capacity(8);
        let mut cur = id;
        while cur != 0 && cur != NO_NODE {
            let node = &self.nodes[cur as usize];
            segments.push(self.node_name(cur));
            cur = node.parent;
        }
        segments.reverse();

        let mut out = String::with_capacity(
            self.root_path.len() + segments.iter().map(|s| s.len() + 1).sum::<usize>(),
        );
        out.push_str(&self.root_path);
        for seg in segments {
            if !out.ends_with('\\') {
                out.push('\\');
            }
            out.push_str(seg);
        }
        out
    }

    /// 返回节点相对于根的层级深度（根为 0）
    pub fn depth(&self, id: NodeId) -> usize {
        let mut d = 0usize;
        let mut cur = id;
        while cur != 0 && cur != NO_NODE {
            if let Some(node) = self.nodes.get(cur as usize) {
                cur = node.parent;
                d += 1;
            } else {
                break;
            }
        }
        d
    }

    /// 按完整路径（大小写不敏感）查找节点编号
    pub fn find_node_by_path(&self, path: &str) -> Option<NodeId> {
        if self.nodes.is_empty() {
            return None;
        }
        let target_norm = normalize_path_key(path);
        let root_norm = normalize_path_key(&self.root_path);
        if target_norm == root_norm {
            return Some(0);
        }

        let rel = if root_norm.ends_with('\\') {
            target_norm.strip_prefix(&root_norm)?
        } else {
            let rest = target_norm.strip_prefix(&root_norm)?;
            rest.strip_prefix('\\')?
        };
        if rel.is_empty() {
            return Some(0);
        }

        let mut cur: NodeId = 0;
        for part in rel.split('\\').filter(|p| !p.is_empty()) {
            let mut found = None;
            for child in self.children(cur) {
                if self.node_name(child).eq_ignore_ascii_case(part) {
                    found = Some(child);
                    break;
                }
            }
            cur = found?;
        }
        Some(cur)
    }

    /// 自底向上汇总全部目录的 `subtree_size`、`subtree_files`、`subtree_dirs` 与树级统计
    pub fn recompute_aggregates(&mut self) {
        for node in &mut self.nodes {
            if node.is_dir() {
                node.subtree_size = 0;
                node.subtree_files = 0;
                node.subtree_dirs = 0;
            } else {
                node.subtree_size = node.own_size;
                node.subtree_files = 0;
                node.subtree_dirs = 0;
            }
        }

        let mut total_files = 0u64;
        let mut total_dirs = 0u64;
        let mut access_denied_dirs = 0u64;

        // 由于构造与合并严格保证 parent < child，逆序单遍扫描即为完整自底向上汇总
        for idx in (0..self.nodes.len()).rev() {
            let node = self.nodes[idx];
            if node.is_dir() {
                total_dirs += 1;
                if node.is_access_denied() {
                    access_denied_dirs += 1;
                }
            } else {
                total_files += 1;
            }

            if node.parent != NO_NODE && (node.parent as usize) < idx {
                let p = &mut self.nodes[node.parent as usize];
                p.subtree_size = p.subtree_size.saturating_add(node.subtree_size);
                if node.is_dir() {
                    p.subtree_dirs = p
                        .subtree_dirs
                        .saturating_add(1)
                        .saturating_add(node.subtree_dirs);
                    p.subtree_files = p.subtree_files.saturating_add(node.subtree_files);
                } else {
                    p.subtree_files = p.subtree_files.saturating_add(1);
                }
            }
        }

        self.stats.total_nodes = self.nodes.len() as u64;
        self.stats.total_files = total_files;
        self.stats.total_dirs = total_dirs;
        self.stats.total_bytes = self.nodes.first().map(|r| r.subtree_size).unwrap_or(0);
        self.stats.access_denied_dirs = access_denied_dirs;
    }

    /// 估算紧凑树当前核心内存占用（字节：节点数组 + 名称池）
    pub fn memory_footprint_bytes(&self) -> usize {
        self.nodes.len() * std::mem::size_of::<FsNode>() + self.name_pool.len()
    }

    fn intern_name(&mut self, name: &str) -> (u32, u16) {
        let offset = self.name_pool.len() as u32;
        let capped = if name.len() <= u16::MAX as usize {
            name
        } else {
            let mut end = u16::MAX as usize;
            while end > 0 && !name.is_char_boundary(end) {
                end -= 1;
            }
            &name[..end]
        };
        self.name_pool.push_str(capped);
        (offset, capped.len() as u16)
    }
}

/// 节点直接子项迭代器
pub struct ChildIter<'a> {
    tree: &'a FsTree,
    next: NodeId,
}

impl<'a> Iterator for ChildIter<'a> {
    type Item = NodeId;

    fn next(&mut self) -> Option<Self::Item> {
        if self.next == NO_NODE {
            return None;
        }
        let cur = self.next;
        self.next = self
            .tree
            .nodes
            .get(cur as usize)
            .map(|n| n.next_sibling)
            .unwrap_or(NO_NODE);
        Some(cur)
    }
}

fn normalize_root_display(path: &str) -> String {
    let mut s = path.trim().trim_start_matches(r"\\?\").replace('/', "\\");
    while s.contains("\\\\") {
        s = s.replace("\\\\", "\\");
    }
    // 盘符根如 "D:" 统一成 "D:\"
    if s.len() == 2 && s.as_bytes()[1] == b':' {
        s.push('\\');
    } else if s.len() > 3 && s.ends_with('\\') {
        while s.len() > 3 && s.ends_with('\\') {
            s.pop();
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_node_size_and_bottom_up_aggregation_work() {
        assert!(std::mem::size_of::<FsNode>() <= 64);

        let mut tree = FsTree::new(r"D:\", 100);
        let root = tree.root_id().unwrap();
        let games = tree.add_child(root, "Games", 0, 101, node_flags::IS_DIR);
        let maple = tree.add_child(games, "冒险岛", 0, 102, node_flags::IS_DIR);
        let pak = tree.add_child(maple, "data.pak", 4096, 103, 0);
        let exe = tree.add_child(maple, "maple.exe", 1024, 104, 0);
        let denied = tree.add_child(
            root,
            "System Volume Information",
            0,
            105,
            node_flags::IS_DIR | node_flags::IS_ACCESS_DENIED,
        );

        tree.recompute_aggregates();

        assert_eq!(tree.full_path(root), r"D:\");
        assert_eq!(tree.full_path(games), r"D:\Games");
        assert_eq!(tree.full_path(maple), r"D:\Games\冒险岛");
        assert_eq!(tree.full_path(pak), r"D:\Games\冒险岛\data.pak");
        assert_eq!(tree.full_path(exe), r"D:\Games\冒险岛\maple.exe");

        assert_eq!(tree.find_node_by_path(r"d:\games\冒险岛\DATA.PAK"), Some(pak));
        assert_eq!(tree.find_node_by_path(r"D:\"), Some(root));
        assert_eq!(tree.find_node_by_path(r"D:\NotExist"), None);

        assert_eq!(tree.node(maple).unwrap().subtree_size, 5120);
        assert_eq!(tree.node(maple).unwrap().subtree_files, 2);
        assert_eq!(tree.node(games).unwrap().subtree_dirs, 1);
        assert_eq!(tree.node(root).unwrap().subtree_size, 5120);
        assert_eq!(tree.node(root).unwrap().subtree_files, 2);
        assert_eq!(tree.node(root).unwrap().subtree_dirs, 3);
        assert_eq!(tree.stats.access_denied_dirs, 1);
        assert!(tree.node(denied).unwrap().is_access_denied());

        let sorted = tree.children_sorted_by_size(maple);
        assert_eq!(sorted, vec![pak, exe]);
    }

    #[test]
    fn merge_subtree_preserves_paths_and_totals() {
        let mut main_tree = FsTree::new(r"D:\Work", 10);
        let root = main_tree.root_id().unwrap();
        let sub_dir = main_tree.add_child(root, "SubA", 0, 11, node_flags::IS_DIR);

        let mut sub = FsTree::new(r"D:\Work\SubA", 11);
        let sub_root = sub.root_id().unwrap();
        let nested = sub.add_child(sub_root, "bin", 0, 12, node_flags::IS_DIR);
        sub.add_child(nested, "tool.exe", 2048, 13, 0);

        main_tree.merge_subtree(sub_dir, &sub, false);
        main_tree.recompute_aggregates();

        let found = main_tree
            .find_node_by_path(r"D:\Work\SubA\bin\tool.exe")
            .expect("合并后的子节点应可按路径检索");
        assert_eq!(main_tree.node(found).unwrap().own_size, 2048);
        assert_eq!(main_tree.node(root).unwrap().subtree_size, 2048);
        assert_eq!(main_tree.node(root).unwrap().subtree_files, 1);
    }
}
