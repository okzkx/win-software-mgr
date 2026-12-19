//! 全盘紧凑目录树底座：负责百万级文件紧凑存储、免管理员高速并发遍历、硬链接去重、本地增量缓存、极速只读通道、进度回报与卷空间守恒核对。

pub mod cache;
pub mod fast_channel;
pub mod progress;
pub mod tree;
pub mod volume;
pub mod walker;

pub use cache::{
    IncrementalStats, LoadedTreeCache, cache_path_for_root, default_cache_dir,
    incremental_rescan_tree, load_tree_cache, save_tree_cache,
};
pub use fast_channel::{
    FastChannelStatus, FlatFsRecord, IndexBackendKind, build_tree_from_flat_records,
    parse_es_csv_output, probe_fast_channels, scan_root_smart, scan_root_smart_with_progress,
};
pub use progress::{ScanProgressSnapshot, ScanProgressTracker, ScanStage};
pub use tree::{ChildIter, FsNode, FsTree, FsTreeStats, NO_NODE, NodeId, node_flags};
pub use volume::{
    LocalDriveInfo, VolumeAccountingSummary, compute_volume_accounting, is_volume_root_path,
    list_local_fixed_drives, query_volume_space,
};
pub use walker::{
    HardLinkDeduplicator, HardLinkMode, WalkOptions, query_file_hardlink_info,
    walk_directory_to_tree, walk_directory_to_tree_with_progress, walk_subtree_for_refresh,
};
