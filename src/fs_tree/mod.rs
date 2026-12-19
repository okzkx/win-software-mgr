//! 全盘紧凑目录树底座：负责百万级文件紧凑存储、免管理员高速并发遍历、硬链接去重与卷空间守恒核对。

pub mod tree;
pub mod volume;
pub mod walker;

pub use tree::{ChildIter, FsNode, FsTree, FsTreeStats, NO_NODE, NodeId, node_flags};
pub use volume::{
    LocalDriveInfo, VolumeAccountingSummary, compute_volume_accounting, is_volume_root_path,
    list_local_fixed_drives, query_volume_space,
};
pub use walker::{
    HardLinkDeduplicator, HardLinkMode, WalkOptions, query_file_hardlink_info,
    walk_directory_to_tree, walk_subtree_for_refresh,
};
