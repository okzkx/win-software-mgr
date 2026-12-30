//! 按真实磁盘文件夹路径聚合应用与孤立软件残留（零文件夹用途注释）：
//! - 通过「自定义目录 / 标准系统容器最长前缀折叠 + 真实父目录归一化」，
//!   把全部已识别应用与 `OrphanedAppResidue` 残留统一按所在文件夹归组，
//!   既能直接看清 `C:\Program Files`、`D:\Workspace\GithubSelf` 等目录里放了哪些应用，
//!   也能一眼看到 `AppData\Local` / `AppData\Roaming` / `ProgramData` 等目录里的卸载残留。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::format::normalize_path_key;
use crate::model::{
    AppRecord, AttributionRole, FileOwnership, NonAppCategory, ScanReport, ScanScopeConfig,
    UserRules,
};
use crate::service::dto::{
    AppFolderGroupDto, AppListItemDto, FileUnitListItemDto, FolderBucketDto, FolderGroupKind,
    ListAppFoldersDto, ListAppFoldersReq,
};
use crate::service::{build_app_list_item, build_file_unit_item};

pub const REGISTRY_ONLY_FOLDER_KEY: &str = "__registry_only__";
pub const REGISTRY_ONLY_FOLDER_LABEL: &str = "仅注册表记录（无本地安装目录）";

/// 当应用安装路径直接落到内部二进制子目录（如 `D:\Tools\Foo\bin`）时，自动向上跳过以归组到外层容器 `D:\Tools`
const INTERNAL_BIN_LEAVES: &[&str] = &[
    "bin",
    "bin64",
    "bin32",
    "binaries",
    "x64",
    "x86",
    "win64",
    "win32",
    "current",
    "app",
    "application",
];

/// 按顺序声明的标准容器路径锚点（长前缀优先，保留磁盘原始大小写，用于跨机与离线数据准确折叠）
const WELL_KNOWN_CONTAINER_ANCHORS: &[&str] = &[
    r"\appdata\local\microsoft\winget\packages\",
    r"\program files\windowsapps\",
    r"\appdata\local\programs\",
    r"\appdata\local\packages\",
    r"\program files (x86)\",
    r"\steamapps\common\",
    r"\appdata\roaming\",
    r"\appdata\locallow\",
    r"\appdata\local\",
    r"\program files\",
    r"\programdata\",
    r"\scoop\apps\",
];

#[derive(Debug, Clone)]
struct ContainerRootEntry {
    key: String,
    display_path: String,
    is_custom: bool,
}

struct GroupAccumulator {
    folder_key: String,
    folder_path: String,
    is_custom_directory: bool,
    apps: Vec<AppListItemDto>,
    residue_units: Vec<FileUnitListItemDto>,
}

/// 收集当前环境的容器根清单（用户自定义目录、手动容器目录、系统标准根与 Steam 库），按路径长度降序匹配
fn collect_container_roots(
    scope_config: &ScanScopeConfig,
    rules: &UserRules,
) -> Vec<ContainerRootEntry> {
    let mut map: HashMap<String, ContainerRootEntry> = HashMap::new();

    let mut insert_root = |raw: &str, is_custom: bool| {
        let display = clean_display_dir_path(raw);
        let key = normalize_path_key(&display);
        if key.is_empty() {
            return;
        }
        map.entry(key.clone())
            .and_modify(|e| {
                if is_custom {
                    e.is_custom = true;
                    e.display_path = display.clone();
                }
            })
            .or_insert(ContainerRootEntry {
                key,
                display_path: display,
                is_custom,
            });
    };

    for custom in &scope_config.custom_directories {
        insert_root(custom, true);
    }
    for container in &rules.container_directories {
        insert_root(container, false);
    }

    if let Ok(pf) = std::env::var("ProgramFiles") {
        let win_apps = PathBuf::from(&pf).join("WindowsApps");
        insert_root(&win_apps.to_string_lossy(), false);
        insert_root(&pf, false);
    }
    if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
        insert_root(&pf86, false);
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let local_pb = PathBuf::from(&local);
        insert_root(
            &local_pb
                .join("Microsoft")
                .join("WinGet")
                .join("Packages")
                .to_string_lossy(),
            false,
        );
        insert_root(&local_pb.join("Programs").to_string_lossy(), false);
        insert_root(&local_pb.join("Packages").to_string_lossy(), false);
        insert_root(&local, false);
        if let Some(parent) = local_pb.parent() {
            insert_root(&parent.join("LocalLow").to_string_lossy(), false);
        }
    }
    if let Ok(roaming) = std::env::var("APPDATA") {
        insert_root(&roaming, false);
    }
    if let Ok(pd) = std::env::var("ProgramData") {
        insert_root(&pd, false);
    }
    if let Some(home) = dirs::home_dir() {
        insert_root(&home.join("scoop").join("apps").to_string_lossy(), false);
        insert_root(&home.join(".cargo").join("bin").to_string_lossy(), false);
    }
    if let Some(downloads) = dirs::download_dir() {
        insert_root(&downloads.to_string_lossy(), false);
    }
    if let Some(desktop) = dirs::desktop_dir() {
        insert_root(&desktop.to_string_lossy(), false);
    }

    let mut roots: Vec<ContainerRootEntry> = map.into_values().collect();
    // 长路径优先，确保 `AppData\Local\Programs` 先于 `AppData\Local`、`Program Files\WindowsApps` 先于 `Program Files`
    roots.sort_by(|a, b| b.key.len().cmp(&a.key.len()).then_with(|| a.key.cmp(&b.key)));
    roots
}

/// 将任意应用安装目录或残留路径归入其真实所在容器文件夹（返回 `(folder_key, folder_path, is_custom)`）
fn resolve_container_folder(
    target_path: &str,
    roots: &[ContainerRootEntry],
    is_app_install_dir: bool,
) -> Option<(String, String, bool)> {
    let cleaned = clean_display_dir_path(target_path);
    let norm = normalize_path_key(&cleaned);
    if norm.is_empty() {
        return None;
    }

    // 1. 优先最长前缀匹配自定义目录与当前机标准容器根（要求严格位于该容器内部）
    for root in roots {
        if norm.len() > root.key.len()
            && norm.starts_with(&root.key)
            && norm.as_bytes().get(root.key.len()) == Some(&b'\\')
        {
            return Some((root.key.clone(), root.display_path.clone(), root.is_custom));
        }
    }

    // 2. 按跨机通用的 Windows 标准容器锚点折叠（保留目标路径自身大小写）
    let cleaned_slash = cleaned.replace('/', "\\");
    let lower_slash = cleaned_slash.to_ascii_lowercase();
    for anchor in WELL_KNOWN_CONTAINER_ANCHORS {
        if let Some(pos) = lower_slash.find(anchor) {
            let end_excl = pos + anchor.len() - 1; // 去掉末尾 '\'
            if let Some(prefix) = cleaned_slash.get(..end_excl) {
                let display = clean_display_dir_path(prefix);
                let key = normalize_path_key(&display);
                if !key.is_empty() && key != norm {
                    return Some((key, display, false));
                }
            }
        }
    }

    // 3. 回退到真实父目录（应用安装目录若以 bin/x64/current 等内部子目录结尾，向上跳过一层）
    let mut current = Path::new(&cleaned_slash);
    if is_app_install_dir
        && let Some(leaf) = current
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
        && INTERNAL_BIN_LEAVES.contains(&leaf.as_str())
        && let Some(up) = current.parent()
    {
        current = up;
    }

    let parent = current.parent()?;
    let display = clean_display_dir_path(&parent.to_string_lossy());
    let key = normalize_path_key(&display);
    if key.is_empty() {
        return None;
    }
    Some((key, display, false))
}

fn clean_display_dir_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').replace('/', "\\");
    if trimmed.len() <= 3 {
        if trimmed.len() == 2 && trimmed.ends_with(':') {
            return format!("{trimmed}\\");
        }
        return trimmed;
    }
    trimmed.trim_end_matches('\\').to_string()
}

/// 解析应用归组用的主目录路径（优先安装目录，其次主程序所在目录，最后归属的 InstallFiles 单元）
fn resolve_app_primary_dir(app: &AppRecord, report: &ScanReport) -> Option<String> {
    if let Some(loc) = app
        .install_location
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(loc.to_string());
    }
    if let Some(exe) = app
        .executable_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Some(parent) = Path::new(exe).parent()
    {
        let p_str = parent.to_string_lossy();
        if !p_str.is_empty() {
            return Some(p_str.into_owned());
        }
    }
    for uid in &app.attributed_unit_ids {
        if let Some(unit) = report.unit_by_id(uid)
            && matches!(
                unit.ownership,
                FileOwnership::Attributed {
                    role: AttributionRole::InstallFiles,
                    ..
                }
            )
        {
            return Some(unit.path.clone());
        }
    }
    None
}

/// 构建全量按文件夹聚合分组（供 `list_app_folders` 与 `OverviewDto.folder_buckets` 共用）
fn build_all_folder_groups(
    report: &ScanReport,
    scope_config: &ScanScopeConfig,
    rules: &UserRules,
) -> Vec<AppFolderGroupDto> {
    let roots = collect_container_roots(scope_config, rules);
    let custom_keys: HashSet<String> = scope_config
        .custom_directories
        .iter()
        .map(|d| normalize_path_key(&clean_display_dir_path(d)))
        .filter(|k| !k.is_empty())
        .collect();

    let mut groups: HashMap<String, GroupAccumulator> = HashMap::new();

    // 预先确保用户显式添加且当前存在的自定义目录可见（即使暂未扫出子应用也便于核对与管理）
    for custom in &scope_config.custom_directories {
        let display = clean_display_dir_path(custom);
        let key = normalize_path_key(&display);
        if !key.is_empty() && Path::new(&display).is_dir() {
            groups.entry(key.clone()).or_insert_with(|| GroupAccumulator {
                folder_key: key,
                folder_path: display,
                is_custom_directory: true,
                apps: Vec::new(),
                residue_units: Vec::new(),
            });
        }
    }

    // 1. 聚合全部已识别应用到各自真实文件夹
    for app in &report.apps {
        let item = build_app_list_item(app);
        let resolved = resolve_app_primary_dir(app, report)
            .and_then(|dir| resolve_container_folder(&dir, &roots, true));

        let (key, path, is_custom) = match resolved {
            Some((k, p, c)) => {
                let custom = c || custom_keys.contains(&k);
                (k, p, custom)
            }
            None => (
                REGISTRY_ONLY_FOLDER_KEY.to_string(),
                REGISTRY_ONLY_FOLDER_LABEL.to_string(),
                false,
            ),
        };

        groups
            .entry(key.clone())
            .or_insert_with(|| GroupAccumulator {
                folder_key: key,
                folder_path: path,
                is_custom_directory: is_custom,
                apps: Vec::new(),
                residue_units: Vec::new(),
            })
            .apps
            .push(item);
    }

    // 2. 聚合全部孤立软件残留（OrphanedAppResidue）到各自真实文件夹
    for unit in &report.file_units {
        if !matches!(
            unit.ownership,
            FileOwnership::NonApp {
                category: NonAppCategory::OrphanedAppResidue,
                ..
            }
        ) {
            continue;
        }
        let Some((key, path, is_custom)) = resolve_container_folder(&unit.path, &roots, false)
        else {
            continue;
        };
        let is_custom_final = is_custom || custom_keys.contains(&key);
        groups
            .entry(key.clone())
            .or_insert_with(|| GroupAccumulator {
                folder_key: key,
                folder_path: path,
                is_custom_directory: is_custom_final,
                apps: Vec::new(),
                residue_units: Vec::new(),
            })
            .residue_units
            .push(build_file_unit_item(unit));
    }

    groups
        .into_values()
        .map(|mut acc| {
            acc.apps.sort_by(|a, b| {
                b.display_bytes
                    .cmp(&a.display_bytes)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
            acc.residue_units.sort_by(|a, b| {
                b.size_bytes
                    .cmp(&a.size_bytes)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });

            let app_count = acc.apps.len();
            let residue_count = acc.residue_units.len();
            let app_bytes: u64 = acc.apps.iter().map(|a| a.display_bytes).sum();
            let residue_bytes: u64 = acc.residue_units.iter().map(|u| u.size_bytes).sum();
            let group_kind = if acc.folder_key == REGISTRY_ONLY_FOLDER_KEY {
                FolderGroupKind::RegistryOnly
            } else if app_count > 0 && residue_count > 0 {
                FolderGroupKind::Mixed
            } else if residue_count > 0 {
                FolderGroupKind::Residue
            } else {
                FolderGroupKind::Apps
            };

            AppFolderGroupDto {
                folder_key: acc.folder_key,
                folder_path: acc.folder_path,
                group_kind,
                is_custom_directory: acc.is_custom_directory,
                app_count,
                residue_count,
                app_bytes,
                residue_bytes,
                total_bytes: app_bytes.saturating_add(residue_bytes),
                apps: acc.apps,
                residue_units: acc.residue_units,
            }
        })
        .collect()
}

/// 生成用于总览与左侧栏的轻量化文件夹汇总列表（按空间降序，纯注册表尾桶置底）
pub fn build_folder_buckets(
    report: &ScanReport,
    scope_config: &ScanScopeConfig,
    rules: &UserRules,
) -> Vec<FolderBucketDto> {
    let mut all = build_all_folder_groups(report, scope_config, rules);
    sort_folder_groups(&mut all, "size_desc");
    all.into_iter()
        .map(|g| FolderBucketDto {
            folder_key: g.folder_key,
            folder_path: g.folder_path,
            group_kind: g.group_kind,
            is_custom_directory: g.is_custom_directory,
            app_count: g.app_count,
            residue_count: g.residue_count,
            total_bytes: g.total_bytes,
        })
        .collect()
}

/// 按请求条件过滤、搜索并排序文件夹分组（不修改原始扫描报告）
pub fn query_app_folders(
    report: &ScanReport,
    scope_config: &ScanScopeConfig,
    rules: &UserRules,
    req: &ListAppFoldersReq,
) -> ListAppFoldersDto {
    let kind_filter = req.kind_filter.as_deref().unwrap_or("all");
    let target_key = req
        .folder_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let query_low = req
        .query
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();

    let mut groups: Vec<AppFolderGroupDto> = build_all_folder_groups(report, scope_config, rules)
        .into_iter()
        .filter_map(|mut g| {
            if let Some(fk) = target_key
                && g.folder_key != fk
            {
                return None;
            }
            match kind_filter {
                "apps" if g.app_count == 0 && !g.is_custom_directory => return None,
                "residue" if g.residue_count == 0 => return None,
                "custom" if !g.is_custom_directory => return None,
                _ => {}
            }

            if !query_low.is_empty() {
                let folder_hit = g.folder_path.to_ascii_lowercase().contains(&query_low);
                if !folder_hit {
                    g.apps.retain(|a| {
                        a.name.to_ascii_lowercase().contains(&query_low)
                            || a.publisher
                                .as_deref()
                                .unwrap_or("")
                                .to_ascii_lowercase()
                                .contains(&query_low)
                            || a.install_location
                                .as_deref()
                                .unwrap_or("")
                                .to_ascii_lowercase()
                                .contains(&query_low)
                    });
                    g.residue_units.retain(|u| {
                        u.name.to_ascii_lowercase().contains(&query_low)
                            || u.path.to_ascii_lowercase().contains(&query_low)
                    });
                    if g.apps.is_empty() && g.residue_units.is_empty() {
                        return None;
                    }
                    g.app_count = g.apps.len();
                    g.residue_count = g.residue_units.len();
                    g.app_bytes = g.apps.iter().map(|a| a.display_bytes).sum();
                    g.residue_bytes = g.residue_units.iter().map(|u| u.size_bytes).sum();
                    g.total_bytes = g.app_bytes.saturating_add(g.residue_bytes);
                }
            }
            Some(g)
        })
        .collect();

    sort_folder_groups(&mut groups, req.sort_by.as_deref().unwrap_or("size_desc"));

    let total_folders = groups.len();
    let total_apps: usize = groups.iter().map(|g| g.app_count).sum();
    let total_residue_units: usize = groups.iter().map(|g| g.residue_count).sum();
    let total_app_bytes: u64 = groups.iter().map(|g| g.app_bytes).sum();
    let total_residue_bytes: u64 = groups.iter().map(|g| g.residue_bytes).sum();
    let max_item_bytes = groups
        .iter()
        .flat_map(|g| {
            g.apps
                .iter()
                .map(|a| a.display_bytes)
                .chain(g.residue_units.iter().map(|u| u.size_bytes))
        })
        .max()
        .unwrap_or(1)
        .max(1);

    ListAppFoldersDto {
        groups,
        total_folders,
        total_apps,
        total_residue_units,
        total_app_bytes,
        total_residue_bytes,
        max_item_bytes,
    }
}

fn sort_folder_groups(groups: &mut [AppFolderGroupDto], sort_by: &str) {
    groups.sort_by(|a, b| {
        // 「仅注册表记录」尾桶始终沉底，避免混在真实磁盘路径前列
        let a_reg = a.group_kind == FolderGroupKind::RegistryOnly;
        let b_reg = b.group_kind == FolderGroupKind::RegistryOnly;
        a_reg.cmp(&b_reg).then_with(|| match sort_by {
            "count_desc" => (b.app_count + b.residue_count)
                .cmp(&(a.app_count + a.residue_count))
                .then_with(|| b.total_bytes.cmp(&a.total_bytes)),
            "path_asc" => a
                .folder_path
                .to_ascii_lowercase()
                .cmp(&b.folder_path.to_ascii_lowercase()),
            _ => b
                .total_bytes
                .cmp(&a.total_bytes)
                .then_with(|| {
                    (b.app_count + b.residue_count).cmp(&(a.app_count + a.residue_count))
                })
                .then_with(|| {
                    a.folder_path
                        .to_ascii_lowercase()
                        .cmp(&b.folder_path.to_ascii_lowercase())
                }),
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    use crate::model::{FileUnit, FunctionCategory, InstallSource, ScanRootKind};
    use crate::scanner::{populate_identity_tokens, recompute_report};

    fn dummy_app(id: &str, name: &str, loc: Option<&str>, bytes: u64) -> AppRecord {
        let mut a = AppRecord {
            id: id.to_string(),
            name: name.to_string(),
            version: None,
            publisher: None,
            install_source: InstallSource::RegistrySystem,
            function_category: FunctionCategory::Development,
            function_overridden: false,
            function_reason: String::new(),
            install_location: loc.map(str::to_string),
            executable_path: None,
            icon_path: None,
            icon_index: 0,
            uninstall_command: None,
            install_date: None,
            estimated_registry_bytes: Some(bytes),
            attributed_bytes: bytes,
            attributed_file_count: 10,
            attributed_unit_ids: Vec::new(),
            role_bytes: BTreeMap::new(),
            shortcuts: Vec::new(),
            identity_tokens: Vec::new(),
            git_info: None,
        };
        populate_identity_tokens(&mut a);
        a
    }

    fn dummy_residue(path: &str, name: &str, root: ScanRootKind, bytes: u64) -> FileUnit {
        FileUnit {
            id: normalize_path_key(path),
            name: name.to_string(),
            path: path.to_string(),
            is_dir: true,
            root_kind: root,
            root_label: root.label().to_string(),
            size_bytes: bytes,
            file_count: 5,
            dir_count: 1,
            modified_timestamp: None,
            dominant_extension: None,
            extension_counts: Vec::new(),
            top_files: Vec::new(),
            git_info: None,
            pe_product_name: None,
            pe_company_name: None,
            has_executable: false,
            has_cache_or_log_signals: true,
            has_save_data_signals: false,
            has_credential_signals: false,
            has_access_denied: false,
            ownership: FileOwnership::NonApp {
                category: NonAppCategory::OrphanedAppResidue,
                confidence: 85,
                reason: "卸载残留".to_string(),
                associated_app: None,
            },
        }
    }

    #[test]
    fn groups_apps_and_residues_by_real_container_folders_without_role_annotations() {
        let apps = vec![
            dummy_app("git", "Git", Some(r"C:\Program Files\Git"), 400_000_000),
            dummy_app(
                "rider",
                "JetBrains Rider",
                Some(r"C:\Program Files\JetBrains\JetBrains Rider 2025"),
                1_200_000_000,
            ),
            dummy_app(
                "steam-x86",
                "Steam",
                Some(r"C:\Program Files (x86)\Steam"),
                800_000_000,
            ),
            dummy_app(
                "my-tool",
                "WinAtlas",
                Some(r"D:\Workspace\GithubSelf\win-software-mgr"),
                250_000_000,
            ),
            dummy_app(
                "oss-tool",
                "Ripgrep",
                Some(r"D:\Workspace\Github\ripgrep\bin"),
                90_000_000,
            ),
            dummy_app(
                "cursor",
                "Cursor",
                Some(r"C:\Users\Demo\AppData\Local\Programs\cursor"),
                500_000_000,
            ),
            dummy_app("reg-only", "Legacy Driver", None, 10_000_000),
        ];

        let units = vec![
            dummy_residue(
                r"C:\Program Files\RemovedVendorApp",
                "RemovedVendorApp",
                ScanRootKind::ProgramFiles,
                150_000_000,
            ),
            dummy_residue(
                r"C:\Users\Demo\AppData\Roaming\OldChatClient",
                "OldChatClient",
                ScanRootKind::AppDataRoaming,
                320_000_000,
            ),
        ];

        let report = recompute_report(apps, units, &[], &UserRules::default(), vec![], 10);
        let scope = ScanScopeConfig {
            custom_directories: vec![
                r"D:\Workspace\GithubSelf".to_string(),
                r"D:\Workspace\Github".to_string(),
            ],
            ..Default::default()
        };

        let all = query_app_folders(&report, &scope, &UserRules::default(), &ListAppFoldersReq::default());

        // 1. C:\Program Files 折叠了 Git + JetBrains\Rider + RemovedVendorApp（混合目录）
        let pf = all
            .groups
            .iter()
            .find(|g| g.folder_path.eq_ignore_ascii_case(r"C:\Program Files"))
            .expect("应归组出 C:\\Program Files");
        assert_eq!(pf.app_count, 2);
        assert_eq!(pf.residue_count, 1);
        assert_eq!(pf.group_kind, FolderGroupKind::Mixed);

        // 2. D:\Workspace\GithubSelf 与 D:\Workspace\Github 各自独立归组（不折叠在一起）
        let self_dir = all
            .groups
            .iter()
            .find(|g| g.folder_path.eq_ignore_ascii_case(r"D:\Workspace\GithubSelf"))
            .expect("应归组出 D:\\Workspace\\GithubSelf");
        assert_eq!(self_dir.app_count, 1);
        assert!(self_dir.is_custom_directory);

        let oss_dir = all
            .groups
            .iter()
            .find(|g| g.folder_path.eq_ignore_ascii_case(r"D:\Workspace\Github"))
            .expect("应归组出 D:\\Workspace\\Github");
        assert_eq!(oss_dir.app_count, 1);

        // 3. C:\Users\Demo\AppData\Roaming 为纯残留目录
        let roaming = all
            .groups
            .iter()
            .find(|g| g.folder_path.eq_ignore_ascii_case(r"C:\Users\Demo\AppData\Roaming"))
            .expect("应归组出 AppData\\Roaming 残留目录");
        assert_eq!(roaming.group_kind, FolderGroupKind::Residue);
        assert_eq!(roaming.residue_count, 1);

        // 4. 仅注册表记录排在最末位
        assert_eq!(
            all.groups.last().map(|g| g.group_kind),
            Some(FolderGroupKind::RegistryOnly)
        );

        // 5. 仅筛选残留文件夹只返回含残留的目录
        let residue_only = query_app_folders(
            &report,
            &scope,
            &UserRules::default(),
            &ListAppFoldersReq {
                kind_filter: Some("residue".to_string()),
                ..Default::default()
            },
        );
        assert_eq!(residue_only.groups.len(), 2);
        assert!(residue_only.groups.iter().all(|g| g.residue_count > 0));
    }
}
