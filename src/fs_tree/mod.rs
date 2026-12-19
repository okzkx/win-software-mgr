//! 全盘紧凑目录树底座：负责百万级文件紧凑存储、免管理员高速并发遍历、硬链接去重与卷空间守恒核对。

pub mod tree;

pub use tree::{ChildIter, FsNode, FsTree, FsTreeStats, NO_NODE, NodeId, node_flags};
