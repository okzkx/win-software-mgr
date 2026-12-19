//! 自下而上目录内聚度边界识别算法：在紧凑目录树上单遍自底向上收敛每个目录的边界语义，
//! 自动区分「单应用根」「多应用容器（阻止合并）」「软件数据/缓存原子」「个人语义文件簇」。

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::classifier::fingerprint::{StructureFingerprint, detect_directory_fingerprint};
use crate::format::normalize_path_key;
use crate::fs_tree::{FsTree, NodeId, is_volume_root_path};
use crate::model::{NonAppCategory, UserRules};
use crate::scanner::portable_git::looks_like_installer_filename;

/// 目录边界收敛分类
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectoryBoundaryKind {
    /// 独立应用/游戏根目录（如 `D:\Softwares\MyTool`）
    SingleAppRoot,
    /// 应用内部子目录（如被上收到 `MyTool` 的 `MyTool\bin`）
    InternalAppChild,
    /// 多应用容器目录（如 `D:\Softwares`、`C:\Program Files`，严格阻止继续向上合并）
    MultiAppContainer,
    /// 软件缓存/日志/数据库原子目录
    SoftwareDataOrCacheAtom,
    /// 个人语义文件簇（如照片目录、文档目录、Git 代码仓库）
    PersonalSemanticCluster(NonAppCategory),
    /// 中性结构目录
    NeutralFolder,
}

impl DirectoryBoundaryKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::SingleAppRoot => "独立应用根目录",
            Self::InternalAppChild => "应用内部子目录",
            Self::MultiAppContainer => "多应用容器目录",
            Self::SoftwareDataOrCacheAtom => "软件数据/缓存原子",
            Self::PersonalSemanticCluster(_) => "个人语义文件簇",
            Self::NeutralFolder => "普通结构目录",
        }
    }
}

/// 单个目录节点的边界与结构指纹分析结论
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeBoundaryInfo {
    pub kind: DirectoryBoundaryKind,
    pub fingerprint: Option<StructureFingerprint>,
}

/// 覆盖整棵 `FsTree` 的边界识别表（与 `tree.nodes` 下标一一对应）
#[derive(Debug, Clone, Default)]
pub struct TreeBoundaryMap {
    pub entries: Vec<Option<NodeBoundaryInfo>>,
}

impl TreeBoundaryMap {
    pub fn get(&self, id: NodeId) -> Option<NodeBoundaryInfo> {
        self.entries.get(id as usize).copied().flatten()
    }

    pub fn kind_of(&self, id: NodeId) -> Option<DirectoryBoundaryKind> {
        self.get(id).map(|i| i.kind)
    }

    pub fn fingerprint_of(&self, id: NodeId) -> Option<StructureFingerprint> {
        self.get(id).and_then(|i| i.fingerprint)
    }

    /// 枚举全树识别出的所有独立应用根目录节点
    pub fn single_app_roots(&self) -> Vec<NodeId> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(idx, info)| {
                info.filter(|i| i.kind == DirectoryBoundaryKind::SingleAppRoot)
                    .map(|_| idx as NodeId)
            })
            .collect()
    }
}

/// 常见的多应用容器目录名（天然阻止内部独立应用向上合并）
const BUILTIN_CONTAINER_NAMES: &[&str] = &[
    "program files",
    "program files (x86)",
    "programs",
    "softwares",
    "software",
    "apps",
    "applications",
    "tools",
    "utilities",
    "games",
    "game",
    "common",
    "steamapps",
    "wegameapps",
    "appdata",
    "local",
    "roaming",
    "locallow",
    "programdata",
    "packages",
    "users",
    "windows",
    "workspace",
    "projects",
    "repos",
    "repositories",
    "downloads",
    "desktop",
    "portable",
    "green",
    "绿色软件",
    "工具",
    "软件",
    "游戏",
];

/// 应用内部常见的可执行子目录名（若其父目录不是容器，应向上收拢到父目录作为真正的应用根）
const APP_INTERNAL_BIN_DIRS: &[&str] = &[
    "bin",
    "bin64",
    "bin32",
    "binaries",
    "x64",
    "x86",
    "win64",
    "win32",
    "app",
    "application",
    "release",
    "current",
    "editor",
    "client",
    "launcher",
    "runtime",
];

/// 在紧凑目录树上执行单遍自底向上边界内聚度分析
pub fn analyze_tree_boundaries(tree: &FsTree, rules: &UserRules) -> TreeBoundaryMap {
    let mut entries: Vec<Option<NodeBoundaryInfo>> = vec![None; tree.len()];
    let user_containers: HashSet<String> = rules
        .container_directories
        .iter()
        .map(|p| normalize_path_key(p))
        .filter(|p| !p.is_empty())
        .collect();

    // 逆序遍历（由于 parent < child，处理任意目录时其所有子目录均已收敛完毕）
    for idx in (0..tree.len()).rev() {
        let node_id = idx as NodeId;
        let Some(node) = tree.node(node_id) else {
            continue;
        };
        if !node.is_dir() {
            continue;
        }

        let fingerprint = detect_directory_fingerprint(tree, node_id);
        let name_low = tree.node_name(node_id).to_ascii_lowercase();
        let full_norm = normalize_path_key(&tree.full_path(node_id));

        let is_explicit_container = (node_id == 0 && is_volume_root_path(&tree.root_path))
            || user_containers.contains(&full_norm)
            || BUILTIN_CONTAINER_NAMES.contains(&name_low.as_str());

        if is_explicit_container {
            entries[idx] = Some(NodeBoundaryInfo {
                kind: DirectoryBoundaryKind::MultiAppContainer,
                fingerprint,
            });
            continue;
        }

        // 统计直接子目录的收敛结果以及直接文件特征
        let mut child_app_roots: Vec<NodeId> = Vec::new();
        let mut child_containers = 0usize;
        let mut child_personal_cats: Vec<NonAppCategory> = Vec::new();
        let mut direct_non_installer_exe = false;
        let mut ext_bytes: [u64; 6] = [0; 6]; // [media, doc, archive, installer, code, game]
        let mut total_direct_file_bytes = 0u64;

        for cid in tree.children(node_id) {
            let Some(cn) = tree.node(cid) else {
                continue;
            };
            if cn.is_dir() {
                if let Some(cinfo) = entries[cid as usize] {
                    match cinfo.kind {
                        DirectoryBoundaryKind::SingleAppRoot => child_app_roots.push(cid),
                        DirectoryBoundaryKind::MultiAppContainer => child_containers += 1,
                        DirectoryBoundaryKind::PersonalSemanticCluster(cat) => {
                            child_personal_cats.push(cat);
                        }
                        _ => {}
                    }
                }
            } else {
                let cname = tree.node_name(cid);
                let cname_low = cname.to_ascii_lowercase();
                let sz = cn.own_size.max(1);
                total_direct_file_bytes = total_direct_file_bytes.saturating_add(sz);

                if cname_low.ends_with(".exe") && !looks_like_installer_filename(cname) {
                    direct_non_installer_exe = true;
                }
                if let Some(ext) = cname_low.rsplit('.').next()
                    && cname_low.contains('.')
                {
                    if is_media_ext(ext) {
                        ext_bytes[0] = ext_bytes[0].saturating_add(sz);
                    } else if is_doc_ext(ext) {
                        ext_bytes[1] = ext_bytes[1].saturating_add(sz);
                    } else if is_archive_ext(ext) {
                        ext_bytes[2] = ext_bytes[2].saturating_add(sz);
                    } else if is_installer_ext(ext) || looks_like_installer_filename(cname) {
                        ext_bytes[3] = ext_bytes[3].saturating_add(sz);
                    } else if is_code_ext(ext) {
                        ext_bytes[4] = ext_bytes[4].saturating_add(sz);
                    } else if is_game_data_ext(ext) {
                        ext_bytes[5] = ext_bytes[5].saturating_add(sz);
                    }
                }
            }
        }

        // 规则 1：目录内含强软件框架指纹 -> 独立应用根（并吸收内部 bin 子目录）
        if fingerprint.is_some_and(StructureFingerprint::is_app_root_signal) {
            for &child_app in &child_app_roots {
                if let Some(info) = entries[child_app as usize].as_mut() {
                    info.kind = DirectoryBoundaryKind::InternalAppChild;
                }
            }
            entries[idx] = Some(NodeBoundaryInfo {
                kind: DirectoryBoundaryKind::SingleAppRoot,
                fingerprint,
            });
            continue;
        }

        // 规则 2：包含多个独立应用根或包含容器目录 -> 多应用容器（阻止继续向上合并）
        if child_containers > 0 || child_app_roots.len() >= 2 {
            entries[idx] = Some(NodeBoundaryInfo {
                kind: DirectoryBoundaryKind::MultiAppContainer,
                fingerprint,
            });
            continue;
        }

        // 规则 3：仅包含 1 个辅助二进制子目录（如 `AppA\bin\app.exe`）-> 将应用根上收至当前父目录 `AppA`
        if child_app_roots.len() == 1 {
            let child_id = child_app_roots[0];
            let child_name_low = tree.node_name(child_id).to_ascii_lowercase();
            if APP_INTERNAL_BIN_DIRS.contains(&child_name_low.as_str()) {
                if let Some(info) = entries[child_id as usize].as_mut() {
                    info.kind = DirectoryBoundaryKind::InternalAppChild;
                }
                entries[idx] = Some(NodeBoundaryInfo {
                    kind: DirectoryBoundaryKind::SingleAppRoot,
                    fingerprint,
                });
                continue;
            } else {
                // 子目录本身已是具名独立应用，当前层只作为中立容器，避免吞并单应用外层目录
                entries[idx] = Some(NodeBoundaryInfo {
                    kind: DirectoryBoundaryKind::MultiAppContainer,
                    fingerprint,
                });
                continue;
            }
        }

        // 规则 4：Git 仓库 / Node 工程 / Python 虚拟环境 -> 源码与 Git 仓库簇
        if matches!(
            fingerprint,
            Some(
                StructureFingerprint::GitRepository
                    | StructureFingerprint::NodeProject
                    | StructureFingerprint::PythonVenv
            )
        ) {
            entries[idx] = Some(NodeBoundaryInfo {
                kind: DirectoryBoundaryKind::PersonalSemanticCluster(
                    NonAppCategory::SourceAndGitRepos,
                ),
                fingerprint,
            });
            continue;
        }

        // 规则 5：直接包含非安装包可执行文件 -> 独立应用根（供父层按需上收）
        if direct_non_installer_exe {
            entries[idx] = Some(NodeBoundaryInfo {
                kind: DirectoryBoundaryKind::SingleAppRoot,
                fingerprint,
            });
            continue;
        }

        // 规则 6：缓存或本地数据库结构 -> 软件数据/缓存原子
        if fingerprint == Some(StructureFingerprint::SoftwareCacheOrDb) {
            entries[idx] = Some(NodeBoundaryInfo {
                kind: DirectoryBoundaryKind::SoftwareDataOrCacheAtom,
                fingerprint,
            });
            continue;
        }

        // 规则 7：按主导个人文件后缀或子目录一致个人类别收敛为个人语义文件簇
        if total_direct_file_bytes > 0 {
            let cats = [
                (NonAppCategory::MediaAssets, ext_bytes[0]),
                (NonAppCategory::PersonalDocuments, ext_bytes[1]),
                (NonAppCategory::Archives, ext_bytes[2]),
                (NonAppCategory::InstallersAndImages, ext_bytes[3]),
                (NonAppCategory::SourceAndGitRepos, ext_bytes[4]),
                (NonAppCategory::GameDataAndSaves, ext_bytes[5]),
            ];
            if let Some(&(dom_cat, dom_bytes)) = cats.iter().max_by_key(|(_, b)| *b)
                && dom_bytes.saturating_mul(2) >= total_direct_file_bytes
            {
                entries[idx] = Some(NodeBoundaryInfo {
                    kind: DirectoryBoundaryKind::PersonalSemanticCluster(dom_cat),
                    fingerprint,
                });
                continue;
            }
        } else if !child_personal_cats.is_empty()
            && child_personal_cats
                .iter()
                .all(|&c| c == child_personal_cats[0])
        {
            entries[idx] = Some(NodeBoundaryInfo {
                kind: DirectoryBoundaryKind::PersonalSemanticCluster(child_personal_cats[0]),
                fingerprint,
            });
            continue;
        }

        entries[idx] = Some(NodeBoundaryInfo {
            kind: DirectoryBoundaryKind::NeutralFolder,
            fingerprint,
        });
    }

    TreeBoundaryMap { entries }
}

fn is_media_ext(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "psd" | "ai" | "mp4" | "mkv"
            | "mov" | "avi" | "mp3" | "flac" | "wav" | "blend" | "fbx" | "obj" | "glb" | "gltf"
    )
}

fn is_doc_ext(ext: &str) -> bool {
    matches!(
        ext,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "md" | "txt" | "epub" | "csv"
    )
}

fn is_archive_ext(ext: &str) -> bool {
    matches!(ext, "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst")
}

fn is_installer_ext(ext: &str) -> bool {
    matches!(ext, "msi" | "msix" | "appx" | "iso" | "img")
}

fn is_code_ext(ext: &str) -> bool {
    matches!(
        ext,
        "rs" | "py" | "ts" | "tsx" | "js" | "jsx" | "cs" | "cpp" | "c" | "h" | "go" | "java"
    )
}

fn is_game_data_ext(ext: &str) -> bool {
    matches!(ext, "sav" | "save" | "pak" | "vpk" | "unitypackage" | "uasset")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_tree::node_flags;

    #[test]
    fn boundary_solver_separates_multi_app_containers_pulls_up_bin_and_clusters_photos() {
        let mut tree = FsTree::new(r"D:\", 0);
        let root = tree.root_id().unwrap();

        // D:\Softwares\{AppA\bin\appa.exe, AppB\appb.exe}
        let softwares = tree.add_child(root, "Softwares", 0, 0, node_flags::IS_DIR);
        let app_a = tree.add_child(softwares, "AppA", 0, 0, node_flags::IS_DIR);
        let app_a_bin = tree.add_child(app_a, "bin", 0, 0, node_flags::IS_DIR);
        tree.add_child(app_a_bin, "appa.exe", 4096, 0, 0);

        let app_b = tree.add_child(softwares, "AppB", 0, 0, node_flags::IS_DIR);
        tree.add_child(app_b, "appb.exe", 2048, 0, 0);

        // D:\Photos\2025\*.jpg
        let photos = tree.add_child(root, "Photos", 0, 0, node_flags::IS_DIR);
        let y2025 = tree.add_child(photos, "2025", 0, 0, node_flags::IS_DIR);
        tree.add_child(y2025, "a.jpg", 8192, 0, 0);
        tree.add_child(y2025, "b.png", 4096, 0, 0);

        // 自定义用户容器目录：D:\MyVault\SoloTool\solo.exe
        let vault = tree.add_child(root, "MyVault", 0, 0, node_flags::IS_DIR);
        let solo = tree.add_child(vault, "SoloTool", 0, 0, node_flags::IS_DIR);
        tree.add_child(solo, "solo.exe", 1024, 0, 0);

        tree.recompute_aggregates();

        let rules = UserRules {
            container_directories: vec![r"D:\MyVault".to_string()],
            ..UserRules::default()
        };
        let boundaries = analyze_tree_boundaries(&tree, &rules);

        assert_eq!(
            boundaries.kind_of(softwares),
            Some(DirectoryBoundaryKind::MultiAppContainer)
        );
        assert_eq!(
            boundaries.kind_of(app_a),
            Some(DirectoryBoundaryKind::SingleAppRoot),
            "AppA\\bin\\appa.exe 应上收到 AppA 作为单应用根"
        );
        assert_eq!(
            boundaries.kind_of(app_a_bin),
            Some(DirectoryBoundaryKind::InternalAppChild),
            "bin 目录应被吸收进 AppA 内部，不拆碎"
        );
        assert_eq!(
            boundaries.kind_of(app_b),
            Some(DirectoryBoundaryKind::SingleAppRoot)
        );
        assert_eq!(
            boundaries.kind_of(y2025),
            Some(DirectoryBoundaryKind::PersonalSemanticCluster(
                NonAppCategory::MediaAssets
            ))
        );
        assert_eq!(
            boundaries.kind_of(photos),
            Some(DirectoryBoundaryKind::PersonalSemanticCluster(
                NonAppCategory::MediaAssets
            ))
        );
        assert_eq!(
            boundaries.kind_of(vault),
            Some(DirectoryBoundaryKind::MultiAppContainer),
            "用户自定义容器目录应强制保持容器语义"
        );
        assert_eq!(
            boundaries.kind_of(solo),
            Some(DirectoryBoundaryKind::SingleAppRoot)
        );
    }
}
