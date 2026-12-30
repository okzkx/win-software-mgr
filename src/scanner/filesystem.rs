//! 并行文件系统扫描器：安全跳过 Windows 目录联接，按合理粒度采集目录与文件指标。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use rayon::prelude::*;

use crate::format::normalize_path_ref;
use crate::model::{
    FileOwnership, FileSample, FileUnit, NonAppCategory, ScanRootKind, ScanScopeConfig,
};
use crate::scanner::portable_git::{find_primary_executable, inspect_git_repo};
use crate::scanner::shortcut_pe::{is_reparse_point, read_pe_version_info};

/// 待扫描的逻辑根路径描述
#[derive(Debug, Clone)]
pub struct ScanRootSpec {
    pub path: PathBuf,
    pub kind: ScanRootKind,
    pub label: String,
    pub expand_vendor_containers: bool,
    pub only_dot_dirs: bool,
}

/// 常见多应用厂商容器目录名（在这些根下展开一层，避免把多个应用糊在一起）
const MULTI_APP_VENDOR_CONTAINERS: &[&str] = &[
    "microsoft",
    "google",
    "adobe",
    "jetbrains",
    "tencent",
    "bytedance",
    "nvidia corporation",
    "nvidia",
    "intel",
    "amd",
    "valve",
    "apple",
    "common files",
    "mozilla",
    "unity",
    "unity technologies",
    "unrealengine",
    "epic games",
    "atlassian",
    "riot games",
    "hoyoplay",
    "mihoyo",
    "alibaba",
    "netease",
    "kingsoft",
    "electronic arts",
    "ubisoft",
    "blizzard entertainment",
    "asus",
    "logitech",
    "razer",
    "corsair",
    "steelseries",
    "windowsapps",
    "programs",
];

/// 在 AppData\Local 等根下跳过以避免与独立扫描根重复计数的目录名
const SKIP_CHILD_NAMES_IN_APPDATA_LOCAL: &[&str] = &["programs"];

/// 指示软件缓存/日志的目录或扩展名信号
const CACHE_DIR_HINTS: &[&str] = &[
    "cache",
    "gpucache",
    "code cache",
    "dawncache",
    "dxcache",
    "d3dscache",
    "nv_cache",
    "shadercache",
    "crashpad",
    "crashdumps",
    "logs",
    "temp",
    "tmp",
    "local storage",
    "session storage",
    "indexeddb",
    "blob_storage",
    "webstorage",
];

/// 根据配置构建默认 Windows 扫描根列表
pub fn build_scan_roots(config: &ScanScopeConfig) -> Vec<ScanRootSpec> {
    let mut roots = Vec::new();

    if config.scan_program_files {
        if let Ok(pf) = std::env::var("ProgramFiles") {
            push_if_exists(
                &mut roots,
                PathBuf::from(pf),
                ScanRootKind::ProgramFiles,
                "Program Files",
                true,
                false,
            );
        }
        if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
            push_if_exists(
                &mut roots,
                PathBuf::from(pf86),
                ScanRootKind::ProgramFiles,
                "Program Files (x86)",
                true,
                false,
            );
        }
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            push_if_exists(
                &mut roots,
                PathBuf::from(local_app).join("Programs"),
                ScanRootKind::UserPrograms,
                "AppData\\Local\\Programs",
                true,
                false,
            );
        }
        if let Some(home) = dirs::home_dir() {
            push_if_exists(
                &mut roots,
                home.join("scoop").join("apps"),
                ScanRootKind::PackageManagerRoot,
                "Scoop Apps",
                false,
                false,
            );
        }
        // 自动纳入全部 Steam 库的 steamapps\common，既统计已装游戏本体，也能揪出卸载后的游戏残留目录
        for steam_lib in crate::scanner::steam::find_steam_library_roots() {
            let common = steam_lib.join("steamapps").join("common");
            let label = format!("Steam 游戏库 ({})", steam_lib.to_string_lossy());
            push_if_exists(
                &mut roots,
                common,
                ScanRootKind::AppInstallLocation,
                &label,
                false,
                false,
            );
        }
    }

    if config.scan_app_data {
        if let Ok(roaming) = std::env::var("APPDATA") {
            push_if_exists(
                &mut roots,
                PathBuf::from(roaming),
                ScanRootKind::AppDataRoaming,
                "AppData\\Roaming",
                true,
                false,
            );
        }
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            let local_path = PathBuf::from(&local_app);
            push_if_exists(
                &mut roots,
                local_path.clone(),
                ScanRootKind::AppDataLocal,
                "AppData\\Local",
                true,
                false,
            );
            if let Some(app_data_parent) = local_path.parent() {
                push_if_exists(
                    &mut roots,
                    app_data_parent.join("LocalLow"),
                    ScanRootKind::AppDataLocalLow,
                    "AppData\\LocalLow",
                    true,
                    false,
                );
            }
        }
    }

    if config.scan_program_data
        && let Ok(pd) = std::env::var("ProgramData")
    {
        push_if_exists(
            &mut roots,
            PathBuf::from(pd),
            ScanRootKind::ProgramData,
            "ProgramData",
            true,
            false,
        );
    }

    if config.scan_downloads_and_desktop {
        if let Some(downloads) = dirs::download_dir() {
            push_if_exists(
                &mut roots,
                downloads,
                ScanRootKind::Downloads,
                "下载目录 (Downloads)",
                false,
                false,
            );
        }
        if let Some(desktop) = dirs::desktop_dir() {
            push_if_exists(
                &mut roots,
                desktop,
                ScanRootKind::Desktop,
                "桌面 (Desktop)",
                false,
                false,
            );
        }
    }

    if config.scan_start_menu {
        if let Ok(roaming) = std::env::var("APPDATA") {
            push_if_exists(
                &mut roots,
                PathBuf::from(roaming)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs"),
                ScanRootKind::StartMenu,
                "用户开始菜单",
                false,
                false,
            );
        }
        if let Ok(pd) = std::env::var("ProgramData") {
            push_if_exists(
                &mut roots,
                PathBuf::from(pd)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs"),
                ScanRootKind::StartMenu,
                "系统开始菜单",
                false,
                false,
            );
        }
    }

    if config.scan_user_dot_dirs
        && let Some(home) = dirs::home_dir()
    {
        push_if_exists(
            &mut roots,
            home,
            ScanRootKind::UserDotDir,
            "用户点目录 (~/.xxx)",
            false,
            true,
        );
    }

    for custom in &config.custom_directories {
        let trimmed = custom.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = PathBuf::from(trimmed);
        let label = format!(
            "自定义: {}",
            path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| trimmed.to_string())
        );
        push_if_exists(
            &mut roots,
            path,
            ScanRootKind::CustomDirectory,
            &label,
            false,
            false,
        );
    }

    roots
}

fn push_if_exists(
    out: &mut Vec<ScanRootSpec>,
    path: PathBuf,
    kind: ScanRootKind,
    label: &str,
    expand_vendor_containers: bool,
    only_dot_dirs: bool,
) {
    if path.is_dir() {
        out.push(ScanRootSpec {
            path,
            kind,
            label: label.to_string(),
            expand_vendor_containers,
            only_dot_dirs,
        });
    }
}

/// 枚举单个扫描根下的候选单元，并并行计算大小、文件样本、Git 信息与 PE 元数据
pub fn scan_file_units(roots: &[ScanRootSpec], config: &ScanScopeConfig) -> Vec<FileUnit> {
    scan_file_units_with_exclusions(roots, config, &HashSet::new())
}

/// 支持排除嵌套子应用目录的并发扫描（防止启动器如 WeGame/Steam 重复计入其内部游戏本体体积）
pub fn scan_file_units_with_exclusions(
    roots: &[ScanRootSpec],
    config: &ScanScopeConfig,
    excluded_nested_dirs: &HashSet<String>,
) -> Vec<FileUnit> {
    let mut candidates: Vec<(PathBuf, ScanRootKind, String)> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root.path) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if is_reparse_point(&meta) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();

            if root.only_dot_dirs {
                if !meta.is_dir() || !name.starts_with('.') || name == "." || name == ".." {
                    continue;
                }
            } else if matches!(root.kind, ScanRootKind::AppDataLocal)
                && SKIP_CHILD_NAMES_IN_APPDATA_LOCAL.contains(&lower.as_str())
            {
                continue;
            }

            // 忽略桌面隐藏配置文件 desktop.ini
            if lower == "desktop.ini" || lower == "thumbs.db" {
                continue;
            }

            if meta.is_dir()
                && root.expand_vendor_containers
                && is_multi_app_vendor_container(&lower)
                && should_expand_container(&path)
                && let Ok(sub_entries) = std::fs::read_dir(&path)
            {
                let mut pushed_any = false;
                for sub in sub_entries.flatten() {
                    let sub_path = sub.path();
                    let Ok(sub_meta) = std::fs::symlink_metadata(&sub_path) else {
                        continue;
                    };
                    if is_reparse_point(&sub_meta) {
                        continue;
                    }
                    let sub_name = sub.file_name().to_string_lossy().to_ascii_lowercase();
                    if sub_name == "desktop.ini" {
                        continue;
                    }
                    // 在 AppData\Roaming\Microsoft\Windows 下不重复把 Start Menu 展开为孤立目录
                    if matches!(
                        root.kind,
                        ScanRootKind::AppDataRoaming | ScanRootKind::ProgramData
                    ) && lower == "microsoft"
                        && sub_name == "windows"
                    {
                        continue;
                    }
                    let key = normalize_path_ref(&sub_path);
                    if seen_keys.insert(key) {
                        candidates.push((sub_path, root.kind, root.label.clone()));
                        pushed_any = true;
                    }
                }
                if pushed_any {
                    continue;
                }
            }

            let key = normalize_path_ref(&path);
            if seen_keys.insert(key) {
                candidates.push((path, root.kind, root.label.clone()));
            }
        }
    }

    candidates
        .into_par_iter()
        .filter_map(|(path, root_kind, root_label)| {
            inspect_single_unit(
                &path,
                root_kind,
                root_label,
                config.max_walk_depth,
                config.max_files_per_unit,
                excluded_nested_dirs,
            )
        })
        .collect()
}

/// 补充扫描已发现应用位于固定默认根之外的真实安装目录（如 D:\Steam\steamapps\common\*、D:\Games\* 等）
pub fn scan_additional_install_dirs(
    install_dirs: &[(PathBuf, String)],
    already_scanned_keys: &HashSet<String>,
    excluded_nested_dirs: &HashSet<String>,
    config: &ScanScopeConfig,
) -> Vec<FileUnit> {
    let mut unique_targets: Vec<(PathBuf, String)> = Vec::new();
    let mut local_seen: HashSet<String> = HashSet::new();

    for (dir, label) in install_dirs {
        if !dir.is_dir() {
            continue;
        }
        let key = normalize_path_ref(dir);
        if key.len() <= 3 || already_scanned_keys.contains(&key) || !local_seen.insert(key) {
            continue;
        }
        unique_targets.push((dir.clone(), label.clone()));
    }

    unique_targets
        .into_par_iter()
        .filter_map(|(path, label)| {
            inspect_single_unit(
                &path,
                ScanRootKind::AppInstallLocation,
                label,
                config.max_walk_depth,
                config.max_files_per_unit,
                excluded_nested_dirs,
            )
        })
        .collect()
}

fn is_multi_app_vendor_container(lower_name: &str) -> bool {
    MULTI_APP_VENDOR_CONTAINERS.contains(&lower_name)
}

/// 若厂商容器内本身直接放了主程序 .exe，说明它是一个单应用目录而非容器，不展开
fn should_expand_container(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    let mut subdir_count = 0usize;
    for entry in entries.flatten().take(40) {
        let p = entry.path();
        if p.is_file()
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            return false;
        }
        if p.is_dir() {
            subdir_count += 1;
        }
    }
    subdir_count >= 1
}

fn inspect_single_unit(
    path: &Path,
    root_kind: ScanRootKind,
    root_label: String,
    max_walk_depth: usize,
    max_files_per_unit: usize,
    excluded_nested_dirs: &HashSet<String>,
) -> Option<FileUnit> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    let is_dir = meta.is_dir();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());
    let id = normalize_path_ref(path);
    let modified_timestamp = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64);

    if !is_dir {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let size_bytes = meta.len();
        let has_executable = ext == "exe";
        let pe = if ext == "exe" || ext == "dll" {
            read_pe_version_info(path)
        } else {
            None
        };
        let dominant_extension = if ext.is_empty() {
            None
        } else {
            Some(ext.clone())
        };
        let extension_counts = if ext.is_empty() {
            Vec::new()
        } else {
            vec![(ext.clone(), 1)]
        };
        let top_files = vec![FileSample {
            relative_path: name.clone(),
            size_bytes,
            extension: ext.clone(),
        }];
        let has_cache_or_log_signals = matches!(
            ext.as_str(),
            "tmp" | "temp" | "log" | "dmp" | "crdownload" | "part" | "bak"
        );
        let lower_file = name.to_ascii_lowercase();
        let has_save_data_signals = size_bytes > 0 && is_save_file_signal(&lower_file, &ext, false);
        let has_credential_signals = is_credential_file_signal(&lower_file, &ext);

        return Some(FileUnit {
            id,
            name,
            path: path.to_string_lossy().to_string(),
            is_dir: false,
            root_kind,
            root_label,
            size_bytes,
            file_count: 1,
            dir_count: 0,
            modified_timestamp,
            dominant_extension,
            extension_counts,
            top_files,
            git_info: None,
            pe_product_name: pe.as_ref().and_then(|p| p.product_name.clone()),
            pe_company_name: pe.as_ref().and_then(|p| p.company_name.clone()),
            has_executable,
            has_cache_or_log_signals,
            has_save_data_signals,
            has_credential_signals,
            has_access_denied: false,
            ownership: FileOwnership::NonApp {
                category: NonAppCategory::Uncategorized,
                confidence: 0,
                reason: String::new(),
                associated_app: None,
            },
        });
    }

    let git_info = inspect_git_repo(path);
    let effective_max_files = if matches!(root_kind, ScanRootKind::AppInstallLocation) {
        max_files_per_unit.max(60_000)
    } else {
        max_files_per_unit
    };
    let stats = walk_directory_stats(
        path,
        max_walk_depth,
        effective_max_files,
        excluded_nested_dirs,
    );

    // 仅当目录内实际存在 .exe 时读取 PE 元数据，跳过纯缓存/数据目录显著提速
    let pe = if stats.has_executable {
        find_primary_executable(path, &name).and_then(|exe| read_pe_version_info(&exe))
    } else {
        None
    };

    let mut ext_pairs: Vec<(String, u64)> = stats.ext_counts.into_iter().collect();
    ext_pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ext_pairs.truncate(6);
    let dominant_extension = ext_pairs.first().map(|(e, _)| e.clone());

    Some(FileUnit {
        id,
        name,
        path: path.to_string_lossy().to_string(),
        is_dir: true,
        root_kind,
        root_label,
        size_bytes: stats.size_bytes,
        file_count: stats.file_count,
        dir_count: stats.dir_count,
        modified_timestamp: stats.latest_mtime.or(modified_timestamp),
        dominant_extension,
        extension_counts: ext_pairs,
        top_files: stats.top_files,
        git_info,
        pe_product_name: pe.as_ref().and_then(|p| p.product_name.clone()),
        pe_company_name: pe.as_ref().and_then(|p| p.company_name.clone()),
        has_executable: stats.has_executable,
        has_cache_or_log_signals: stats.has_cache_or_log_signals,
        has_save_data_signals: stats.has_save_data_signals,
        has_credential_signals: stats.has_credential_signals,
        has_access_denied: stats.has_access_denied,
        ownership: FileOwnership::NonApp {
            category: NonAppCategory::Uncategorized,
            confidence: 0,
            reason: String::new(),
            associated_app: None,
        },
    })
}

struct DirWalkStats {
    size_bytes: u64,
    file_count: u64,
    dir_count: u64,
    latest_mtime: Option<i64>,
    ext_counts: HashMap<String, u64>,
    top_files: Vec<FileSample>,
    has_executable: bool,
    has_cache_or_log_signals: bool,
    has_save_data_signals: bool,
    has_credential_signals: bool,
    has_access_denied: bool,
}

fn is_save_dir_name(name_lower: &str) -> bool {
    if matches!(
        name_lower,
        "saves"
            | "savegames"
            | "savedata"
            | "save"
            | "saved games"
            | "save_data"
            | "steamsaves"
            | "savesdir"
            | "savefiles"
            | "gamesaves"
            | "yourdata"
    ) || name_lower.ends_with(" saves")
    {
        return true;
    }
    name_lower.starts_with("save")
        && name_lower != "saved"
        && !name_lower.contains("log")
        && !name_lower.contains("cache")
        && !name_lower.contains("temp")
}

fn is_save_file_signal(fname_lower: &str, ext: &str, in_save_dir: bool) -> bool {
    if matches!(
        ext,
        "sav" | "save" | "sl2" | "rws" | "es3" | "ccgs" | "csav" | "mcworld" | "owsett" | "deux"
            | "bac"
    ) {
        return true;
    }
    let is_excluded_non_save_ext = matches!(
        ext,
        "log"
            | "txt"
            | "tmp"
            | "temp"
            | "cache"
            | "ushaderprecache"
            | "upipelinecache"
            | "pma"
            | "vdf"
            | "config"
            | "ini"
            | "old"
            | "bak"
            | "dmp"
            | "mdmp"
    );
    if !is_excluded_non_save_ext
        && (fname_lower == "persistent"
            || fname_lower == "records.json"
            || fname_lower.starts_with("savedata")
            || fname_lower.starts_with("gamesave")
            || matches!(
                fname_lower,
                "save.json" | "save.dat" | "save.bin" | "save.xml" | "saveauto" | "user1.dat"
            )
            || fname_lower.contains("_save_")
            || fname_lower.contains("save_slot")
            || fname_lower.starts_with("slot_")
            || (fname_lower.starts_with("save")
                && fname_lower.len() > 4
                && fname_lower[4..].bytes().all(|b| b.is_ascii_digit())))
    {
        return true;
    }
    if in_save_dir {
        // 存档目录内非日志/非缓存/非纯配置的有效数据文件（跳过 Helldivers2\saves\user_settings.config 或 steam_autocloud.vdf 等纯设置文件）
        return !is_excluded_non_save_ext;
    }
    false
}

fn is_credential_file_signal(fname_lower: &str, ext: &str) -> bool {
    matches!(
        fname_lower,
        "id_rsa"
            | "id_ed25519"
            | "id_ecdsa"
            | "id_dsa"
            | "known_hosts"
            | "adbkey"
            | "adbkey.pub"
            | "trustdb.gpg"
            | "pubring.db"
            | "pubring.kbx"
            | "debug.keystore"
    ) || fname_lower.contains("credential")
        || matches!(ext, "keystore" | "jceks" | "gpg" | "pem" | "p12" | "pfx")
}

fn walk_directory_stats(
    root: &Path,
    max_depth: usize,
    max_files: usize,
    excluded_nested_dirs: &HashSet<String>,
) -> DirWalkStats {
    let root_key = normalize_path_ref(root);
    let mut stats = DirWalkStats {
        size_bytes: 0,
        file_count: 0,
        dir_count: 0,
        latest_mtime: None,
        ext_counts: HashMap::new(),
        top_files: Vec::with_capacity(10),
        has_executable: false,
        has_cache_or_log_signals: false,
        has_save_data_signals: false,
        has_credential_signals: false,
        has_access_denied: false,
    };

    let root_in_save = root
        .file_name()
        .is_some_and(|n| is_save_dir_name(&n.to_string_lossy().to_ascii_lowercase()));
    let mut stack: Vec<(PathBuf, usize, bool)> = vec![(root.to_path_buf(), 0, root_in_save)];
    let mut visited_files = 0usize;

    while let Some((dir, depth, in_save_dir)) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(err) => {
                if err.kind() == std::io::ErrorKind::PermissionDenied {
                    stats.has_access_denied = true;
                }
                continue;
            }
        };
        for entry in entries.flatten() {
            if visited_files >= max_files {
                break;
            }
            // 在 Windows 上 DirEntry::metadata() 直接复用 FindNextFileW 缓冲区，避免为百万文件重复发系统调用
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if is_reparse_point(&meta) {
                continue;
            }
            let raw_name = entry.file_name();
            let fname_lower = raw_name.to_string_lossy().to_ascii_lowercase();

            if meta.is_dir() {
                let child_path = entry.path();
                // 跳过本身已是独立已发现应用安装目录的子树，避免启动器（WeGame/Steam）重复统计其内部游戏体积
                if !excluded_nested_dirs.is_empty() {
                    let child_key = normalize_path_ref(&child_path);
                    if child_key != root_key && excluded_nested_dirs.contains(&child_key) {
                        continue;
                    }
                }
                stats.dir_count += 1;
                if CACHE_DIR_HINTS.iter().any(|h| fname_lower == *h) {
                    stats.has_cache_or_log_signals = true;
                }
                if depth < max_depth {
                    let child_in_save = in_save_dir || is_save_dir_name(&fname_lower);
                    stack.push((child_path, depth + 1, child_in_save));
                }
            } else {
                visited_files += 1;
                stats.file_count += 1;
                let file_len = meta.len();
                stats.size_bytes = stats.size_bytes.saturating_add(file_len);

                if let Some(secs) = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                {
                    stats.latest_mtime = Some(match stats.latest_mtime {
                        Some(prev) => prev.max(secs),
                        None => secs,
                    });
                }

                let ext = fname_lower
                    .rsplit_once('.')
                    .map(|(_, e)| e)
                    .filter(|e| !e.is_empty() && e.len() <= 16)
                    .unwrap_or("");
                if !ext.is_empty() {
                    if let Some(cnt) = stats.ext_counts.get_mut(ext) {
                        *cnt += 1;
                    } else {
                        stats.ext_counts.insert(ext.to_string(), 1);
                    }
                }
                if ext == "exe" {
                    stats.has_executable = true;
                }
                if matches!(ext, "log" | "dmp" | "ldb" | "tmp" | "cache") {
                    stats.has_cache_or_log_signals = true;
                }
                if !stats.has_save_data_signals
                    && file_len > 0
                    && is_save_file_signal(&fname_lower, ext, in_save_dir)
                {
                    stats.has_save_data_signals = true;
                }
                if !stats.has_credential_signals && is_credential_file_signal(&fname_lower, ext) {
                    stats.has_credential_signals = true;
                }

                // 维护体积前 8 的代表性文件（仅在入榜时分配路径字符串）
                if stats.top_files.len() < 8
                    || stats
                        .top_files
                        .last()
                        .is_some_and(|smallest| file_len > smallest.size_bytes)
                {
                    let entry_path = entry.path();
                    let rel = entry_path
                        .strip_prefix(root)
                        .unwrap_or(&entry_path)
                        .to_string_lossy()
                        .to_string();
                    stats.top_files.push(FileSample {
                        relative_path: rel,
                        size_bytes: file_len,
                        extension: ext.to_string(),
                    });
                    stats
                        .top_files
                        .sort_by_key(|item| std::cmp::Reverse(item.size_bytes));
                    stats.top_files.truncate(8);
                }
            }
        }
    }

    stats
}
