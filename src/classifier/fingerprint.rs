//! 零磁盘 IO 目录结构指纹识别器：仅基于步骤 2 紧凑树中已有的目录与子文件名，
//! 识别 Electron、Unity、Unreal、JVM、Python 虚拟环境、Node 工程、Git 仓库与缓存/数据库目录结构。

use serde::{Deserialize, Serialize};

use crate::fs_tree::{FsTree, NodeId};

/// 识别出的 8 类目录结构语义指纹
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StructureFingerprint {
    ElectronApp,
    UnityGameOrApp,
    UnrealEngineApp,
    JvmApp,
    PythonVenv,
    NodeProject,
    GitRepository,
    SoftwareCacheOrDb,
}

impl StructureFingerprint {
    pub fn label(self) -> &'static str {
        match self {
            Self::ElectronApp => "Electron 桌面应用",
            Self::UnityGameOrApp => "Unity 游戏/应用",
            Self::UnrealEngineApp => "Unreal 引擎应用",
            Self::JvmApp => "Java / JVM 应用",
            Self::PythonVenv => "Python 虚拟环境",
            Self::NodeProject => "Node.js 前端工程",
            Self::GitRepository => "Git 代码仓库",
            Self::SoftwareCacheOrDb => "软件缓存/本地数据库",
        }
    }

    /// 是否强烈指示这是一个独立可执行应用/游戏根目录
    pub fn is_app_root_signal(self) -> bool {
        matches!(
            self,
            Self::ElectronApp | Self::UnityGameOrApp | Self::UnrealEngineApp | Self::JvmApp
        )
    }
}

/// 仅凭 `FsTree` 内存中的节点名结构（零额外读盘 IO）识别目录结构指纹
pub fn detect_directory_fingerprint(tree: &FsTree, dir_id: NodeId) -> Option<StructureFingerprint> {
    let node = tree.node(dir_id)?;
    if !node.is_dir() {
        return None;
    }

    let dir_name_low = tree.node_name(dir_id).to_ascii_lowercase();

    let mut has_exe = false;
    let mut has_unity_player = false;
    let mut has_unity_data_dir = false;
    let mut has_mono_bleeding_edge = false;

    let mut has_electron_core = 0u8;
    let mut has_resources_asar = false;

    let mut has_uproject = false;
    let mut has_engine_dir = false;
    let mut has_unreal_shipping_exe = false;
    let mut has_content_paks = false;

    let mut has_jre_dir = false;
    let mut has_jar = false;
    let mut has_lib_jar = false;

    let mut has_pyvenv_cfg = false;
    let mut has_scripts_python = false;
    let mut has_lib_site_packages = false;

    let mut has_package_json = false;
    let mut has_node_lock_or_modules = false;

    let mut has_dot_git = false;

    let mut has_leveldb_current = false;
    let mut has_leveldb_data = false;

    for child in tree.children(dir_id) {
        let Some(cn) = tree.node(child) else {
            continue;
        };
        let cname_low = tree.node_name(child).to_ascii_lowercase();

        if cname_low == ".git" {
            has_dot_git = true;
        }

        if cn.is_dir() {
            if cname_low.ends_with("_data") {
                has_unity_data_dir = true;
            } else if cname_low == "monobleedingedge" {
                has_mono_bleeding_edge = true;
            } else if cname_low == "resources" {
                if has_child_named(tree, child, "app.asar")
                    || has_child_named(tree, child, "electron.asar")
                    || has_child_named(tree, child, "default_app.asar")
                {
                    has_resources_asar = true;
                }
            } else if cname_low == "engine" {
                has_engine_dir = true;
            } else if cname_low == "content" {
                if has_child_named(tree, child, "paks") {
                    has_content_paks = true;
                }
            } else if matches!(cname_low.as_str(), "jre" | "jdk" | "jbr" | "runtime") {
                has_jre_dir = true;
            } else if cname_low == "lib" {
                if has_child_with_ext(tree, child, ".jar") {
                    has_lib_jar = true;
                }
                if has_child_named(tree, child, "site-packages") {
                    has_lib_site_packages = true;
                }
            } else if cname_low == "scripts" {
                if has_child_named(tree, child, "python.exe") {
                    has_scripts_python = true;
                }
            } else if cname_low == "node_modules" {
                has_node_lock_or_modules = true;
            }
        } else {
            if cname_low.ends_with(".exe") {
                has_exe = true;
                if cname_low.contains("win64-shipping.exe") || cname_low.contains("win32-shipping.exe")
                {
                    has_unreal_shipping_exe = true;
                }
            } else if cname_low == "unityplayer.dll" || cname_low == "gameassembly.dll" {
                has_unity_player = true;
            } else if matches!(
                cname_low.as_str(),
                "icudtl.dat"
                    | "chrome_100_percent.pak"
                    | "chrome_200_percent.pak"
                    | "v8_context_snapshot.bin"
                    | "snapshot_blob.bin"
                    | "libegl.dll"
                    | "libglesv2.dll"
            ) {
                has_electron_core = has_electron_core.saturating_add(1);
            } else if cname_low.ends_with(".uproject") {
                has_uproject = true;
            } else if cname_low.ends_with(".jar") {
                has_jar = true;
            } else if cname_low == "pyvenv.cfg" {
                has_pyvenv_cfg = true;
            } else if cname_low == "package.json" {
                has_package_json = true;
            } else if matches!(
                cname_low.as_str(),
                "package-lock.json" | "pnpm-lock.yaml" | "yarn.lock" | "bun.lockb" | "bun.lock"
            ) {
                has_node_lock_or_modules = true;
            } else if cname_low == "current" {
                has_leveldb_current = true;
            } else if cname_low.ends_with(".ldb")
                || cname_low.starts_with("manifest-")
                || cname_low.ends_with(".sst")
            {
                has_leveldb_data = true;
            }
        }
    }

    // 按结构区分度从高到低依次判定：代码仓库/开发工程优先于可执行应用指纹，防止源码仓库被误判为便携应用
    if has_dot_git {
        return Some(StructureFingerprint::GitRepository);
    }
    if has_pyvenv_cfg || (has_scripts_python && has_lib_site_packages) {
        return Some(StructureFingerprint::PythonVenv);
    }
    if has_package_json && has_node_lock_or_modules {
        return Some(StructureFingerprint::NodeProject);
    }
    if has_resources_asar || (has_exe && has_electron_core >= 2) {
        return Some(StructureFingerprint::ElectronApp);
    }
    if has_unity_player || (has_exe && (has_unity_data_dir || has_mono_bleeding_edge)) {
        return Some(StructureFingerprint::UnityGameOrApp);
    }
    if has_unreal_shipping_exe
        || (has_engine_dir && (has_uproject || has_content_paks))
        || (has_uproject && has_content_paks)
    {
        return Some(StructureFingerprint::UnrealEngineApp);
    }
    if (has_jre_dir && (has_jar || has_lib_jar)) || (has_exe && has_lib_jar) {
        return Some(StructureFingerprint::JvmApp);
    }
    if (has_leveldb_current && has_leveldb_data) || is_cache_or_db_dir_name(&dir_name_low) {
        return Some(StructureFingerprint::SoftwareCacheOrDb);
    }

    None
}

fn has_child_named(tree: &FsTree, parent: NodeId, lower_target: &str) -> bool {
    tree.children(parent)
        .any(|c| tree.node_name(c).eq_ignore_ascii_case(lower_target))
}

fn has_child_with_ext(tree: &FsTree, parent: NodeId, lower_ext: &str) -> bool {
    tree.children(parent).any(|c| {
        tree.node(c).is_some_and(|n| !n.is_dir())
            && tree.node_name(c).to_ascii_lowercase().ends_with(lower_ext)
    })
}

fn is_cache_or_db_dir_name(lower: &str) -> bool {
    matches!(
        lower,
        "cache"
            | "caches"
            | "gpucache"
            | "code cache"
            | "dawncache"
            | "dxcache"
            | "d3dscache"
            | "nv_cache"
            | "glcache"
            | "shadercache"
            | "crashpad"
            | "crashdumps"
            | "indexeddb"
            | "leveldb"
            | "local storage"
            | "session storage"
            | "blob_storage"
            | "webstorage"
            | "service worker"
            | "logs"
            | "temp"
            | "tmp"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_tree::node_flags;

    #[test]
    fn detects_all_eight_structure_fingerprints_with_zero_false_positives_on_personal_folders() {
        let mut tree = FsTree::new(r"D:\", 0);
        let root = tree.root_id().unwrap();

        // 1. Electron
        let elec = tree.add_child(root, "MyElectronApp", 0, 0, node_flags::IS_DIR);
        tree.add_child(elec, "app.exe", 1024, 0, 0);
        let res = tree.add_child(elec, "resources", 0, 0, node_flags::IS_DIR);
        tree.add_child(res, "app.asar", 2048, 0, 0);

        // 2. Unity
        let unity = tree.add_child(root, "HollowGame", 0, 0, node_flags::IS_DIR);
        tree.add_child(unity, "Hollow.exe", 1024, 0, 0);
        tree.add_child(unity, "UnityPlayer.dll", 2048, 0, 0);
        tree.add_child(unity, "Hollow_Data", 0, 0, node_flags::IS_DIR);

        // 3. Unreal
        let ue = tree.add_child(root, "ShooterUE", 0, 0, node_flags::IS_DIR);
        tree.add_child(ue, "Engine", 0, 0, node_flags::IS_DIR);
        let content = tree.add_child(ue, "Content", 0, 0, node_flags::IS_DIR);
        tree.add_child(content, "Paks", 0, 0, node_flags::IS_DIR);

        // 4. JVM
        let jvm = tree.add_child(root, "IdeaTool", 0, 0, node_flags::IS_DIR);
        tree.add_child(jvm, "jbr", 0, 0, node_flags::IS_DIR);
        let lib = tree.add_child(jvm, "lib", 0, 0, node_flags::IS_DIR);
        tree.add_child(lib, "app.jar", 4096, 0, 0);

        // 5. Python Venv
        let venv = tree.add_child(root, ".venv", 0, 0, node_flags::IS_DIR);
        tree.add_child(venv, "pyvenv.cfg", 128, 0, 0);

        // 6. Node project
        let nodep = tree.add_child(root, "web-ui", 0, 0, node_flags::IS_DIR);
        tree.add_child(nodep, "package.json", 512, 0, 0);
        tree.add_child(nodep, "node_modules", 0, 0, node_flags::IS_DIR);

        // 7. Git repo
        let gitp = tree.add_child(root, "my-rust-repo", 0, 0, node_flags::IS_DIR);
        tree.add_child(gitp, ".git", 0, 0, node_flags::IS_DIR);

        // 8. Cache / LevelDB
        let ldb = tree.add_child(root, "StorageBox", 0, 0, node_flags::IS_DIR);
        tree.add_child(ldb, "CURRENT", 16, 0, 0);
        tree.add_child(ldb, "000003.ldb", 4096, 0, 0);

        // 9. 普通个人照片文件夹（零误报）
        let photos = tree.add_child(root, "Vacation2026", 0, 0, node_flags::IS_DIR);
        tree.add_child(photos, "IMG_001.jpg", 4096, 0, 0);
        tree.add_child(photos, "IMG_002.png", 4096, 0, 0);
        tree.add_child(photos, "notes.pdf", 2048, 0, 0);

        assert_eq!(
            detect_directory_fingerprint(&tree, elec),
            Some(StructureFingerprint::ElectronApp)
        );
        assert_eq!(
            detect_directory_fingerprint(&tree, unity),
            Some(StructureFingerprint::UnityGameOrApp)
        );
        assert_eq!(
            detect_directory_fingerprint(&tree, ue),
            Some(StructureFingerprint::UnrealEngineApp)
        );
        assert_eq!(
            detect_directory_fingerprint(&tree, jvm),
            Some(StructureFingerprint::JvmApp)
        );
        assert_eq!(
            detect_directory_fingerprint(&tree, venv),
            Some(StructureFingerprint::PythonVenv)
        );
        assert_eq!(
            detect_directory_fingerprint(&tree, nodep),
            Some(StructureFingerprint::NodeProject)
        );
        assert_eq!(
            detect_directory_fingerprint(&tree, gitp),
            Some(StructureFingerprint::GitRepository)
        );
        assert_eq!(
            detect_directory_fingerprint(&tree, ldb),
            Some(StructureFingerprint::SoftwareCacheOrDb)
        );
        assert_eq!(detect_directory_fingerprint(&tree, photos), None);
    }
}
