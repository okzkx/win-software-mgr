//! 扫描总控模块：聚合注册表、快捷方式、包管理器、便携目录与文件系统单元，再交给分类归属引擎。

pub mod filesystem;
pub mod portable_git;
pub mod shortcut_pe;
pub mod windows_registry;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use chrono::Local;

use crate::classifier;
use crate::format::{normalize_path_key, normalize_path_ref, slugify_id, tokenize_identifier};
use crate::model::{
    AppRecord, FileUnit, FunctionCategory, InstallSource, ScanReport, ScanRootKind,
    ScanScopeConfig, UserRules,
};
use crate::scanner::filesystem::{build_scan_roots, scan_file_units};
use crate::scanner::portable_git::{
    discover_package_manager_apps, find_primary_executable, looks_like_installer_filename,
};
use crate::scanner::shortcut_pe::{ResolvedShortcut, scan_shortcuts_in_dirs};
use crate::scanner::windows_registry::{
    AppPathsMap, extract_dir_from_uninstall_command, scan_app_paths, scan_uninstall_registry,
};

/// 执行一次端到端的 Windows 应用发现、文件扫描、功能分类与归属计算
pub fn run_full_scan(config: &ScanScopeConfig, rules: &UserRules) -> ScanReport {
    let start = Instant::now();

    let raw_registry_apps = scan_uninstall_registry();
    let app_paths = scan_app_paths();
    let shortcuts = collect_standard_shortcuts(config);
    let pkg_apps = discover_package_manager_apps();

    let scan_roots = build_scan_roots(config);
    let scanned_root_labels: Vec<String> = scan_roots
        .iter()
        .map(|r| format!("{} ({})", r.label, r.path.to_string_lossy()))
        .collect();
    let mut file_units = scan_file_units(&scan_roots, config);

    let mut apps = build_canonical_apps(raw_registry_apps, &app_paths, &shortcuts, pkg_apps);
    promote_portable_and_git_apps(&file_units, &mut apps);

    classifier::classify_and_attribute(&mut apps, &mut file_units, &shortcuts, rules);

    let duration_ms = start.elapsed().as_millis() as u64;
    assemble_report(apps, file_units, scanned_root_labels, duration_ms)
}

/// 使用给定的模拟数据或预扫描数据构建报告（便于单元/集成测试与规则变更后快速重算）
pub fn recompute_report(
    mut apps: Vec<AppRecord>,
    mut file_units: Vec<FileUnit>,
    shortcuts: &[ResolvedShortcut],
    rules: &UserRules,
    scanned_roots: Vec<String>,
    duration_ms: u64,
) -> ScanReport {
    classifier::classify_and_attribute(&mut apps, &mut file_units, shortcuts, rules);
    assemble_report(apps, file_units, scanned_roots, duration_ms)
}

fn collect_standard_shortcuts(config: &ScanScopeConfig) -> Vec<ResolvedShortcut> {
    let mut dirs_to_scan = Vec::new();
    if config.scan_start_menu {
        if let Ok(roaming) = std::env::var("APPDATA") {
            dirs_to_scan.push(
                PathBuf::from(roaming)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs"),
            );
        }
        if let Ok(pd) = std::env::var("ProgramData") {
            dirs_to_scan.push(
                PathBuf::from(pd)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs"),
            );
        }
    }
    if config.scan_downloads_and_desktop
        && let Some(desktop) = dirs::desktop_dir()
    {
        dirs_to_scan.push(desktop);
    }
    scan_shortcuts_in_dirs(&dirs_to_scan)
}

fn build_canonical_apps(
    raw_registry_apps: Vec<windows_registry::RawRegistryApp>,
    app_paths: &AppPathsMap,
    shortcuts: &[ResolvedShortcut],
    pkg_apps: Vec<portable_git::PackageManagerApp>,
) -> Vec<AppRecord> {
    let mut by_key: HashMap<String, AppRecord> = HashMap::new();

    for raw in raw_registry_apps {
        let canonical_name = raw.display_name.trim().to_string();
        if canonical_name.is_empty() {
            continue;
        }
        let mut install_location = raw.install_location.clone();
        let mut executable_path: Option<String> = None;

        if let Some(icon) = &raw.display_icon_path {
            let p = Path::new(icon);
            if p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                executable_path = Some(icon.clone());
            }
            if install_location.is_none()
                && let Some(parent) = p.parent()
            {
                let parent_str = parent.to_string_lossy().to_string();
                let parent_key = normalize_path_key(&parent_str);
                if parent_key.len() > 3
                    && !parent_key.contains(r"\windows\installer")
                    && !parent_key.ends_with(r"\system32")
                {
                    install_location = Some(parent_str);
                }
            }
        }

        if install_location.is_none()
            && let Some(uninstall) = &raw.uninstall_string
        {
            install_location = extract_dir_from_uninstall_command(uninstall);
        }

        // 用 App Paths 补全主程序路径
        if executable_path.is_none() {
            let slug = slugify_id(&canonical_name);
            for (exe_name, full_path) in app_paths {
                let stem = exe_name.strip_suffix(".exe").unwrap_or(exe_name);
                if stem.len() >= 3
                    && (slug == stem
                        || slug.contains(stem)
                        || canonical_name.to_ascii_lowercase().contains(stem))
                {
                    executable_path = Some(full_path.clone());
                    if install_location.is_none()
                        && let Some(parent) = Path::new(full_path).parent()
                    {
                        install_location = Some(parent.to_string_lossy().to_string());
                    }
                    break;
                }
            }
        }

        let dedup_key = slugify_id(&canonical_name);
        let entry = by_key.entry(dedup_key.clone()).or_insert_with(|| AppRecord {
            id: dedup_key.clone(),
            name: canonical_name.clone(),
            version: raw.display_version.clone(),
            publisher: raw.publisher.clone(),
            install_source: raw.source,
            function_category: FunctionCategory::OtherApps,
            function_overridden: false,
            function_reason: String::new(),
            install_location: install_location.clone(),
            executable_path: executable_path.clone(),
            uninstall_command: raw.uninstall_string.clone(),
            install_date: raw.install_date.clone(),
            estimated_registry_bytes: raw.estimated_size_bytes,
            attributed_bytes: 0,
            attributed_file_count: 0,
            attributed_unit_ids: Vec::new(),
            role_bytes: Default::default(),
            shortcuts: Vec::new(),
            identity_tokens: Vec::new(),
            git_info: None,
        });

        // 合并重复注册表项中的补充字段
        if entry.install_location.is_none() && install_location.is_some() {
            entry.install_location = install_location;
        }
        if entry.executable_path.is_none() && executable_path.is_some() {
            entry.executable_path = executable_path;
        }
        if entry.publisher.is_none() && raw.publisher.is_some() {
            entry.publisher = raw.publisher;
        }
        if entry.version.is_none() && raw.display_version.is_some() {
            entry.version = raw.display_version;
        }
        if entry.estimated_registry_bytes.is_none() && raw.estimated_size_bytes.is_some() {
            entry.estimated_registry_bytes = raw.estimated_size_bytes;
        }
    }

    // 合并 Scoop / 包管理器应用
    for pkg in pkg_apps {
        let id = slugify_id(&pkg.name);
        by_key.entry(id.clone()).or_insert_with(|| AppRecord {
            id,
            name: pkg.name.clone(),
            version: None,
            publisher: Some(pkg.manager.to_string()),
            install_source: InstallSource::PackageManager,
            function_category: FunctionCategory::OtherApps,
            function_overridden: false,
            function_reason: String::new(),
            install_location: Some(pkg.install_dir.to_string_lossy().to_string()),
            executable_path: pkg.executable.map(|p| p.to_string_lossy().to_string()),
            uninstall_command: None,
            install_date: None,
            estimated_registry_bytes: None,
            attributed_bytes: 0,
            attributed_file_count: 0,
            attributed_unit_ids: Vec::new(),
            role_bytes: Default::default(),
            shortcuts: Vec::new(),
            identity_tokens: Vec::new(),
            git_info: None,
        });
    }

    // 将快捷方式挂载到对应应用，若指向未知便携程序则补充为便携应用
    let mut apps: Vec<AppRecord> = by_key.into_values().collect();
    for shortcut in shortcuts {
        let target_key = normalize_path_ref(&shortcut.target_path);
        let target_dir_key = shortcut
            .target_path
            .parent()
            .map(normalize_path_ref)
            .unwrap_or_default();

        let matched = apps.iter_mut().find(|app| {
            if let Some(exe) = &app.executable_path
                && normalize_path_key(exe) == target_key
            {
                return true;
            }
            if let Some(loc) = &app.install_location {
                let loc_key = normalize_path_key(loc);
                if !loc_key.is_empty()
                    && (target_key.starts_with(&loc_key) || target_dir_key == loc_key)
                {
                    return true;
                }
            }
            slugify_id(&app.name) == slugify_id(&shortcut.shortcut_name)
        });

        if let Some(app) = matched {
            let shortcut_str = shortcut.shortcut_path.to_string_lossy().to_string();
            if !app.shortcuts.contains(&shortcut_str) {
                app.shortcuts.push(shortcut_str);
            }
            if app.executable_path.is_none()
                && shortcut
                    .target_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                app.executable_path = Some(shortcut.target_path.to_string_lossy().to_string());
            }
            if app.install_location.is_none()
                && let Some(parent) = shortcut.target_path.parent()
            {
                let p_key = normalize_path_ref(parent);
                if !p_key.contains(r"\windows\system32") && !p_key.contains(r"\windows\syswow64") {
                    app.install_location = Some(parent.to_string_lossy().to_string());
                }
            }
        } else if shortcut.target_path.is_file()
            && shortcut
                .target_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            && !target_key.contains(r"\windows\system32")
            && !target_key.contains(r"\windows\syswow64")
        {
            let id = format!("portable-{}", slugify_id(&shortcut.shortcut_name));
            if !apps.iter().any(|a| a.id == id) {
                apps.push(AppRecord {
                    id,
                    name: shortcut.shortcut_name.clone(),
                    version: None,
                    publisher: None,
                    install_source: InstallSource::Portable,
                    function_category: FunctionCategory::OtherApps,
                    function_overridden: false,
                    function_reason: String::new(),
                    install_location: shortcut
                        .target_path
                        .parent()
                        .map(|p| p.to_string_lossy().to_string()),
                    executable_path: Some(shortcut.target_path.to_string_lossy().to_string()),
                    uninstall_command: None,
                    install_date: None,
                    estimated_registry_bytes: None,
                    attributed_bytes: 0,
                    attributed_file_count: 0,
                    attributed_unit_ids: Vec::new(),
                    role_bytes: Default::default(),
                    shortcuts: vec![shortcut.shortcut_path.to_string_lossy().to_string()],
                    identity_tokens: Vec::new(),
                    git_info: None,
                });
            }
        }
    }

    for app in &mut apps {
        populate_identity_tokens(app);
    }

    apps
}

/// 将在 Program Files / 用户程序 / 下载目录 / 自定义目录中发现的未注册便携程序或 Git 可执行工具提升为受管应用
fn promote_portable_and_git_apps(file_units: &[FileUnit], apps: &mut Vec<AppRecord>) {
    let mut existing_install_keys: HashSet<String> = HashSet::new();
    let mut existing_ids: HashSet<String> = HashSet::new();
    for app in apps.iter() {
        existing_ids.insert(app.id.clone());
        if let Some(loc) = &app.install_location {
            existing_install_keys.insert(normalize_path_key(loc));
        }
    }

    for unit in file_units {
        if !unit.is_dir || !unit.has_executable {
            continue;
        }
        // 只在安装根、下载目录、桌面或自定义目录里把未知可执行目录识别为便携应用；AppData 里的保持作为归属/残留判定
        let eligible_root = matches!(
            unit.root_kind,
            ScanRootKind::ProgramFiles
                | ScanRootKind::UserPrograms
                | ScanRootKind::Downloads
                | ScanRootKind::Desktop
                | ScanRootKind::CustomDirectory
        );
        if !eligible_root {
            continue;
        }

        let unit_key = normalize_path_key(&unit.path);
        let already_covered = existing_install_keys.iter().any(|existing| {
            !existing.is_empty()
                && (unit_key == *existing
                    || unit_key.starts_with(&format!("{existing}\\"))
                    || existing.starts_with(&format!("{unit_key}\\")))
        });
        if already_covered {
            continue;
        }

        let Some(main_exe) = find_primary_executable(Path::new(&unit.path), &unit.name) else {
            continue;
        };
        let exe_name = main_exe
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if looks_like_installer_filename(&exe_name) {
            continue;
        }

        let display_name = unit
            .pe_product_name
            .clone()
            .filter(|s| s.len() >= 2 && !s.eq_ignore_ascii_case("application"))
            .unwrap_or_else(|| unit.name.clone());
        let id = format!(
            "{}-{}",
            if unit.git_info.is_some() {
                "git"
            } else {
                "portable"
            },
            slugify_id(&display_name)
        );
        if existing_ids.contains(&id) || apps.iter().any(|a| slugify_id(&a.name) == slugify_id(&display_name)) {
            continue;
        }

        let mut app = AppRecord {
            id: id.clone(),
            name: display_name,
            version: None,
            publisher: unit.pe_company_name.clone(),
            install_source: if unit.git_info.is_some() {
                InstallSource::GitCloned
            } else {
                InstallSource::Portable
            },
            function_category: FunctionCategory::OtherApps,
            function_overridden: false,
            function_reason: String::new(),
            install_location: Some(unit.path.clone()),
            executable_path: Some(main_exe.to_string_lossy().to_string()),
            uninstall_command: None,
            install_date: None,
            estimated_registry_bytes: None,
            attributed_bytes: 0,
            attributed_file_count: 0,
            attributed_unit_ids: Vec::new(),
            role_bytes: Default::default(),
            shortcuts: Vec::new(),
            identity_tokens: Vec::new(),
            git_info: unit.git_info.clone(),
        };
        populate_identity_tokens(&mut app);
        existing_ids.insert(id);
        existing_install_keys.insert(unit_key);
        apps.push(app);
    }
}

pub fn populate_identity_tokens(app: &mut AppRecord) {
    let mut tokens: Vec<String> = Vec::new();
    let mut push_unique = |tok: String| {
        if tok.len() >= 2 && !is_generic_stopword(&tok) && !tokens.contains(&tok) {
            tokens.push(tok);
        }
    };

    for tok in tokenize_identifier(&app.name) {
        push_unique(tok);
    }
    if let Some(loc) = &app.install_location
        && let Some(folder) = Path::new(loc).file_name()
    {
        for tok in tokenize_identifier(&folder.to_string_lossy()) {
            push_unique(tok);
        }
    }
    if let Some(exe) = &app.executable_path
        && let Some(stem) = Path::new(exe).file_stem()
    {
        push_unique(stem.to_string_lossy().to_ascii_lowercase());
    }
    app.identity_tokens = tokens;
}

fn is_generic_stopword(token: &str) -> bool {
    matches!(
        token,
        "app"
            | "application"
            | "software"
            | "program"
            | "programs"
            | "windows"
            | "microsoft"
            | "inc"
            | "ltd"
            | "corp"
            | "corporation"
            | "technologies"
            | "technology"
            | "version"
            | "x64"
            | "x86"
            | "64"
            | "32"
            | "bit"
            | "for"
            | "and"
            | "the"
            | "client"
            | "desktop"
            | "setup"
            | "installer"
            | "runtime"
            | "bin"
            | "current"
            | "common"
            | "files"
            | "data"
            | "user"
    )
}

fn assemble_report(
    mut apps: Vec<AppRecord>,
    mut file_units: Vec<FileUnit>,
    scanned_roots: Vec<String>,
    duration_ms: u64,
) -> ScanReport {
    use crate::model::{
        FileOwnership, FunctionBucketSummary, NonAppBucketSummary, NonAppCategory,
    };

    // 按占用空间降序排列应用和文件单元
    apps.sort_by(|a, b| {
        b.display_bytes()
            .cmp(&a.display_bytes())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    file_units.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    let mut total_attributed_bytes = 0u64;
    let mut total_non_app_bytes = 0u64;
    let mut total_cleanup_candidate_bytes = 0u64;
    let mut total_attributed_units = 0usize;
    let mut total_non_app_units = 0usize;
    let mut total_git_repos = 0usize;

    let mut func_map: HashMap<FunctionCategory, FunctionBucketSummary> = FunctionCategory::ALL
        .iter()
        .map(|&cat| {
            (
                cat,
                FunctionBucketSummary {
                    category: cat,
                    app_count: 0,
                    unit_count: 0,
                    total_bytes: 0,
                    file_count: 0,
                },
            )
        })
        .collect();

    for app in &apps {
        if let Some(bucket) = func_map.get_mut(&app.function_category) {
            bucket.app_count += 1;
        }
    }

    let mut non_app_map: HashMap<NonAppCategory, NonAppBucketSummary> = NonAppCategory::ALL
        .iter()
        .map(|&cat| {
            (
                cat,
                NonAppBucketSummary {
                    category: cat,
                    unit_count: 0,
                    total_bytes: 0,
                    file_count: 0,
                },
            )
        })
        .collect();

    for unit in &file_units {
        if unit.git_info.is_some() {
            total_git_repos += 1;
        }
        match &unit.ownership {
            FileOwnership::Attributed {
                function_category, ..
            } => {
                total_attributed_bytes = total_attributed_bytes.saturating_add(unit.size_bytes);
                total_attributed_units += 1;
                if let Some(bucket) = func_map.get_mut(function_category) {
                    bucket.unit_count += 1;
                    bucket.total_bytes = bucket.total_bytes.saturating_add(unit.size_bytes);
                    bucket.file_count = bucket.file_count.saturating_add(unit.file_count);
                }
            }
            FileOwnership::NonApp { category, .. } => {
                total_non_app_bytes = total_non_app_bytes.saturating_add(unit.size_bytes);
                total_non_app_units += 1;
                if category.is_cleanup_candidate() {
                    total_cleanup_candidate_bytes =
                        total_cleanup_candidate_bytes.saturating_add(unit.size_bytes);
                }
                if let Some(bucket) = non_app_map.get_mut(category) {
                    bucket.unit_count += 1;
                    bucket.total_bytes = bucket.total_bytes.saturating_add(unit.size_bytes);
                    bucket.file_count = bucket.file_count.saturating_add(unit.file_count);
                }
            }
        }
    }

    let mut function_summaries: Vec<FunctionBucketSummary> = func_map.into_values().collect();
    function_summaries.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then_with(|| b.app_count.cmp(&a.app_count))
    });

    let mut non_app_summaries: Vec<NonAppBucketSummary> = non_app_map.into_values().collect();
    non_app_summaries.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then_with(|| b.unit_count.cmp(&a.unit_count))
    });

    ScanReport {
        scanned_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        duration_ms,
        apps,
        file_units,
        function_summaries,
        non_app_summaries,
        total_attributed_bytes,
        total_non_app_bytes,
        total_cleanup_candidate_bytes,
        total_attributed_units,
        total_non_app_units,
        total_git_repos,
        scanned_roots,
    }
}
