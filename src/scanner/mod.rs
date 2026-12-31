//! 扫描总控模块：聚合注册表、快捷方式、包管理器、便携目录与文件系统单元，再交给分类归属引擎。

pub mod anchors;
pub mod app_icon;
pub mod appx;
pub mod authenticode;
pub mod file_associations;
pub mod filesystem;
pub mod game_launchers;
pub mod msi;
pub mod portable_git;
pub mod services_startup;
pub mod shortcut_pe;
pub mod steam;
pub mod windows_registry;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use chrono::Local;

use crate::classifier;
use crate::classifier::convergence::{VolumeAttributionGraph, converge_volume_tree};
use crate::format::{normalize_path_key, normalize_path_ref, slugify_id, tokenize_identifier};
use crate::fs_tree::{
    ScanProgressTracker, ScanStage, WalkOptions, default_cache_dir, is_volume_root_path,
    scan_root_smart_with_progress,
};
use crate::model::{
    AppRecord, AttributionRole, FileUnit, FunctionCategory, InstallSource, ScanReport,
    ScanRootKind, ScanScopeConfig, UserRules,
};
use crate::scanner::anchors::{AuthorityAnchor, AuthorityAnchorSet, AuthorityAnchorSource};
use crate::scanner::appx::{AppxPackageRecord, discover_appx_packages};
use crate::scanner::file_associations::discover_file_associations;
use crate::scanner::game_launchers::{GameLauncherEntry, discover_game_launcher_entries};
use crate::scanner::msi::{apply_msi_anchors, discover_msi_anchors};
use crate::scanner::filesystem::{
    build_scan_roots, scan_additional_install_dirs, scan_file_units_with_exclusions,
};
use crate::scanner::portable_git::{
    discover_package_manager_apps, find_custom_app_executable, find_primary_executable,
    has_app_project_manifest, looks_like_installer_filename,
};
use crate::scanner::services_startup::{ServiceOrStartupEntry, discover_services_and_startup};
use crate::scanner::shortcut_pe::{ResolvedShortcut, scan_shortcuts_in_dirs};
use crate::scanner::steam::{SteamAppManifest, discover_steam_manifests};
use crate::scanner::windows_registry::{
    AppPathsMap, extract_dir_from_uninstall_command, scan_app_paths, scan_uninstall_registry,
};

/// 执行一次端到端的 Windows 应用发现、文件扫描、功能分类与归属计算
pub fn run_full_scan(config: &ScanScopeConfig, rules: &UserRules) -> ScanReport {
    run_full_scan_with_progress(config, rules, None)
}

/// 带实时进度回调的完整扫描入口（含阶段 1 权威锚点、阶段 2 全盘紧凑索引、阶段 3 双向交汇）
pub fn run_full_scan_with_progress(
    config: &ScanScopeConfig,
    rules: &UserRules,
    progress: Option<&ScanProgressTracker>,
) -> ScanReport {
    let start = Instant::now();

    if let Some(p) = progress {
        p.set_stage(ScanStage::DiscoveringAnchors, "注册表 / 商店 / MSI / 服务 / 游戏平台");
    }

    let raw_registry_apps = scan_uninstall_registry();
    let app_paths = scan_app_paths();
    let shortcuts = collect_standard_shortcuts(config);
    let pkg_apps = discover_package_manager_apps();
    let steam_manifests = discover_steam_manifests();
    let game_launcher_entries = discover_game_launcher_entries();
    let appx_packages = discover_appx_packages();
    let msi_result = discover_msi_anchors();
    let services_startup = discover_services_and_startup();
    let mut anchors = AuthorityAnchorSet::default();
    apply_msi_anchors(&msi_result, &mut anchors);
    anchors.file_associations = discover_file_associations();

    let mut apps = build_canonical_apps(
        DiscoveryInputs {
            raw_registry_apps,
            app_paths: &app_paths,
            shortcuts: &shortcuts,
            pkg_apps,
            steam_manifests: &steam_manifests,
            game_launcher_entries: &game_launcher_entries,
            appx_packages: &appx_packages,
            services_startup: &services_startup,
        },
        &mut anchors,
    );

    if let Some(p) = progress {
        p.set_stage(ScanStage::IndexingVolumes, "常规应用与系统目录单元");
    }

    // 收集所有已发现应用的有效安装目录以及 Steam common 根目录作为嵌套排除边界（避免启动器重复累加内部游戏大小）
    let mut known_app_install_keys: HashSet<String> = apps
        .iter()
        .filter_map(|a| a.install_location.as_deref())
        .map(normalize_path_key)
        .filter(|k| is_safe_app_install_dir(k))
        .collect();
    for steam_lib in steam::find_steam_library_roots() {
        known_app_install_keys.insert(normalize_path_ref(
            &steam_lib.join("steamapps").join("common"),
        ));
    }

    let scan_roots = build_scan_roots(config);
    let scanned_root_labels: Vec<String> = scan_roots
        .iter()
        .map(|r| format!("{} ({})", r.label, r.path.to_string_lossy()))
        .collect();
    let mut file_units =
        scan_file_units_with_exclusions(&scan_roots, config, &known_app_install_keys);

    // 补充扫描位于 C 盘默认根之外的应用与游戏本体目录（例如 D:\Steam\steamapps\common\*、D:\Games\* 等）
    let already_scanned_keys: HashSet<String> = file_units.iter().map(|u| u.id.clone()).collect();
    let extra_install_targets: Vec<(PathBuf, String)> = apps
        .iter()
        .filter_map(|app| {
            let loc = app.install_location.as_deref()?;
            let key = normalize_path_key(loc);
            if !is_safe_app_install_dir(&key) || already_scanned_keys.contains(&key) {
                return None;
            }
            let p = PathBuf::from(loc);
            if !p.is_dir() {
                return None;
            }
            let label = format_install_root_label(&p);
            Some((p, label))
        })
        .collect();
    let extra_units = scan_additional_install_dirs(
        &extra_install_targets,
        &already_scanned_keys,
        &known_app_install_keys,
        config,
    );
    file_units.extend(extra_units);

    promote_portable_and_git_apps(&file_units, &mut apps);

    // 扫描用户勾选的全盘盘符紧凑目录树（使用本地二进制缓存 + 极速通道自动降级）
    let cache_dir_buf = if config.enable_index_cache {
        Some(default_cache_dir())
    } else {
        None
    };
    let mut raw_trees = Vec::new();
    for drive in &config.full_scan_drives {
        let drive_path = PathBuf::from(drive);
        if !drive_path.exists() {
            continue;
        }
        let opts = if is_volume_root_path(drive) {
            WalkOptions::for_volume().with_exclusions(config.excluded_paths.iter().map(String::as_str))
        } else {
            WalkOptions::default().with_exclusions(config.excluded_paths.iter().map(String::as_str))
        };
        let tree = scan_root_smart_with_progress(
            &drive_path,
            &opts,
            cache_dir_buf.as_deref(),
            config.prefer_fast_channel,
            progress,
        );
        raw_trees.push(tree);
    }

    if let Some(p) = progress {
        p.set_stage(ScanStage::ConvergingOwnership, "执行双向交汇与全盘字节守恒校验");
    }

    // 先完成一次常规 FileUnit 分类归属，再对勾选盘符执行全盘三步双向交汇
    classifier::classify_and_attribute_with_anchors(
        &mut apps,
        &mut file_units,
        &shortcuts,
        &anchors,
        rules,
    );

    let mut volume_graphs: Vec<VolumeAttributionGraph> = Vec::with_capacity(raw_trees.len());
    for tree in raw_trees {
        let graph = converge_volume_tree(tree, &mut apps, &anchors, rules);
        volume_graphs.push(graph);
    }

    let duration_ms = start.elapsed().as_millis() as u64;
    if let Some(p) = progress {
        p.set_stage(ScanStage::Completed, format!("耗时 {duration_ms} ms"));
    }

    assemble_report_full(
        apps,
        file_units,
        scanned_root_labels,
        duration_ms,
        volume_graphs,
        anchors,
    )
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

/// 规则变更后的零读盘原地重算：同时重算传统 FileUnit 视图与全部已加载全盘目录树归属图
pub fn recompute_report_full(old: ScanReport, rules: &UserRules) -> ScanReport {
    let mut apps = old.apps;
    let mut file_units = old.file_units;
    let anchors = old.authority_anchors;
    classifier::classify_and_attribute_with_anchors(&mut apps, &mut file_units, &[], &anchors, rules);

    let mut volume_graphs = Vec::with_capacity(old.volume_graphs.len());
    for old_graph in old.volume_graphs {
        let new_graph = converge_volume_tree(old_graph.tree, &mut apps, &anchors, rules);
        volume_graphs.push(new_graph);
    }

    assemble_report_full(
        apps,
        file_units,
        old.scanned_roots,
        old.duration_ms,
        volume_graphs,
        anchors,
    )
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

struct DiscoveryInputs<'a> {
    raw_registry_apps: Vec<windows_registry::RawRegistryApp>,
    app_paths: &'a AppPathsMap,
    shortcuts: &'a [ResolvedShortcut],
    pkg_apps: Vec<portable_git::PackageManagerApp>,
    steam_manifests: &'a HashMap<String, SteamAppManifest>,
    game_launcher_entries: &'a [GameLauncherEntry],
    appx_packages: &'a [AppxPackageRecord],
    services_startup: &'a [ServiceOrStartupEntry],
}

fn build_canonical_apps(
    inputs: DiscoveryInputs<'_>,
    anchors: &mut AuthorityAnchorSet,
) -> Vec<AppRecord> {
    let DiscoveryInputs {
        raw_registry_apps,
        app_paths,
        shortcuts,
        pkg_apps,
        steam_manifests,
        game_launcher_entries,
        appx_packages,
        services_startup,
    } = inputs;
    let mut by_key: HashMap<String, AppRecord> = HashMap::new();
    let mut matched_steam_appids: HashSet<String> = HashSet::new();

    for raw in raw_registry_apps {
        let canonical_name = raw.display_name.trim().to_string();
        if canonical_name.is_empty() {
            continue;
        }
        let mut install_location = raw.install_location.clone();
        let mut executable_path: Option<String> = None;
        let mut estimated_size_bytes = raw.estimated_size_bytes;

        // 优先使用 Steam appmanifest_<appid>.acf 补全真实跨盘游戏本体路径与体积
        if let Some(steam_appid) = raw.registry_key_name.strip_prefix("Steam App ")
            && let Some(manifest) = steam_manifests.get(steam_appid.trim())
        {
            matched_steam_appids.insert(manifest.appid.clone());
            if manifest.install_dir.is_dir() || install_location.is_none() {
                install_location = Some(manifest.install_dir.to_string_lossy().to_string());
            }
            if estimated_size_bytes.is_none() {
                estimated_size_bytes = manifest.size_on_disk;
            }
        }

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
                // 避免把 Steam 的公共图标缓存目录 ...\steam\games 误当成游戏本体路径
                if is_safe_app_install_dir(&parent_key) {
                    install_location = Some(parent_str);
                }
            }
        }

        if install_location.is_none()
            && let Some(uninstall) = &raw.uninstall_string
        {
            install_location = extract_dir_from_uninstall_command(uninstall);
        }

        // 若注册表仍指向无效的 Steam 图标缓存目录，直接清空避免误导
        if let Some(loc) = &install_location
            && !is_safe_app_install_dir(&normalize_path_key(loc))
        {
            install_location = None;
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
                        let p_str = parent.to_string_lossy().to_string();
                        if is_safe_app_install_dir(&normalize_path_key(&p_str)) {
                            install_location = Some(p_str);
                        }
                    }
                    break;
                }
            }
        }

        // 若尚未拿到主可执行文件，尝试在真实安装目录中探测主 exe，方便一键启动与精准归属
        if executable_path.is_none()
            && let Some(loc) = &install_location
        {
            let loc_path = Path::new(loc);
            if loc_path.is_dir()
                && let Some(exe) = find_primary_executable(loc_path, &canonical_name)
            {
                executable_path = Some(exe.to_string_lossy().to_string());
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
            icon_path: raw.display_icon_path.clone().or_else(|| executable_path.clone()),
            icon_index: if raw.display_icon_path.is_some() {
                raw.display_icon_index
            } else {
                0
            },
            uninstall_command: raw.uninstall_string.clone(),
            install_date: raw.install_date.clone(),
            estimated_registry_bytes: estimated_size_bytes,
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
        if entry.icon_path.is_none() && raw.display_icon_path.is_some() {
            entry.icon_path = raw.display_icon_path;
            entry.icon_index = raw.display_icon_index;
        }
        if entry.publisher.is_none() && raw.publisher.is_some() {
            entry.publisher = raw.publisher;
        }
        if entry.version.is_none() && raw.display_version.is_some() {
            entry.version = raw.display_version;
        }
        if entry.estimated_registry_bytes.is_none() && estimated_size_bytes.is_some() {
            entry.estimated_registry_bytes = estimated_size_bytes;
        }
    }

    // 补充仅存在于 Steam appmanifest_*.acf 而未写入注册表的 Steam 游戏/应用
    for manifest in steam_manifests.values() {
        if matched_steam_appids.contains(&manifest.appid) || !manifest.install_dir.is_dir() {
            continue;
        }
        let id = format!("steam-{}", manifest.appid);
        let exe = find_primary_executable(&manifest.install_dir, &manifest.name)
            .map(|p| p.to_string_lossy().to_string());
        by_key.entry(id.clone()).or_insert_with(|| AppRecord {
            id,
            name: manifest.name.clone(),
            version: None,
            publisher: Some("Steam".to_string()),
            install_source: InstallSource::RegistrySystem,
            function_category: FunctionCategory::OtherApps,
            function_overridden: false,
            function_reason: String::new(),
            install_location: Some(manifest.install_dir.to_string_lossy().to_string()),
            executable_path: exe.clone(),
            icon_path: exe,
            icon_index: 0,
            uninstall_command: None,
            install_date: None,
            estimated_registry_bytes: manifest.size_on_disk,
            attributed_bytes: 0,
            attributed_file_count: 0,
            attributed_unit_ids: Vec::new(),
            role_bytes: Default::default(),
            shortcuts: Vec::new(),
            identity_tokens: Vec::new(),
            git_info: None,
        });
    }

    // 合并 Epic / WeGame / HoYoPlay / 战网跨盘游戏清单，并登记高置信度锚点
    for game in game_launcher_entries {
        let dir_key = normalize_path_ref(&game.install_dir);
        let existing_match = by_key.values().find(|app| {
            app.install_location
                .as_deref()
                .is_some_and(|loc| normalize_path_key(loc) == dir_key)
        });
        let (target_id, target_name) = if let Some(app) = existing_match {
            (app.id.clone(), app.name.clone())
        } else {
            let id = format!("{}-{}", game.platform.id_prefix(), slugify_id(&game.game_id));
            let exe = game.executable.clone().or_else(|| {
                find_primary_executable(&game.install_dir, &game.name)
            });
            let exe_str = exe.map(|p| p.to_string_lossy().into_owned());
            let entry = by_key.entry(id.clone()).or_insert_with(|| AppRecord {
                id: id.clone(),
                name: game.name.clone(),
                version: None,
                publisher: Some(game.platform.label().to_string()),
                install_source: InstallSource::RegistrySystem,
                function_category: FunctionCategory::Gaming,
                function_overridden: false,
                function_reason: format!("来自 {} 本地游戏清单", game.platform.label()),
                install_location: Some(game.install_dir.to_string_lossy().into_owned()),
                executable_path: exe_str.clone(),
                icon_path: exe_str,
                icon_index: 0,
                uninstall_command: None,
                install_date: None,
                estimated_registry_bytes: game.estimated_bytes,
                attributed_bytes: 0,
                attributed_file_count: 0,
                attributed_unit_ids: Vec::new(),
                role_bytes: Default::default(),
                shortcuts: Vec::new(),
                identity_tokens: Vec::new(),
                git_info: None,
            });
            (entry.id.clone(), entry.name.clone())
        };
        anchors.insert_anchor(AuthorityAnchor {
            path_key: dir_key,
            app_id_hint: target_id,
            app_name: target_name,
            source: AuthorityAnchorSource::GameLauncherManifest,
            role: AttributionRole::InstallFiles,
            confidence: 97,
            detail: format!("{} 清单锚点（{}）", game.platform.label(), game.name),
        });
    }

    // 合并微软商店 AppX/MSIX 应用，并登记安装目录与 AppData\Local\Packages 沙箱锚点
    for pkg in appx_packages {
        if pkg.is_framework {
            continue;
        }
        // 只收录有有效沙箱目录或非微软纯系统壳组件的应用，保持清册清爽准确
        if pkg.sandbox_dir.is_none()
            && pkg.package_name.starts_with("Microsoft.Windows.")
        {
            continue;
        }
        let id = format!("appx-{}", slugify_id(&pkg.package_name));
        let entry = by_key.entry(id.clone()).or_insert_with(|| AppRecord {
            id: id.clone(),
            name: pkg.display_name.clone(),
            version: pkg.version.clone(),
            publisher: pkg.publisher.clone(),
            install_source: InstallSource::StorePackage,
            function_category: FunctionCategory::OtherApps,
            function_overridden: false,
            function_reason: String::new(),
            install_location: pkg
                .install_location
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            executable_path: None,
            icon_path: pkg
                .logo_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            icon_index: 0,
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
        // 将 PackageFamilyName 写入身份令牌，方便直接匹配 Packages 沙箱目录
        let family_low = pkg.package_family_name.to_ascii_lowercase();
        if !entry.identity_tokens.contains(&family_low) {
            entry.identity_tokens.push(family_low);
        }
        if let Some(install_dir) = &pkg.install_location {
            anchors.insert_anchor(AuthorityAnchor {
                path_key: install_dir.to_string_lossy().into_owned(),
                app_id_hint: entry.id.clone(),
                app_name: entry.name.clone(),
                source: AuthorityAnchorSource::StorePackageInstall,
                role: AttributionRole::InstallFiles,
                confidence: 98,
                detail: format!("AppX 包 {} 安装目录", pkg.package_family_name),
            });
        }
        if let Some(sandbox) = &pkg.sandbox_dir {
            anchors.insert_anchor(AuthorityAnchor {
                path_key: sandbox.to_string_lossy().into_owned(),
                app_id_hint: entry.id.clone(),
                app_name: entry.name.clone(),
                source: AuthorityAnchorSource::StorePackageSandbox,
                role: AttributionRole::UserData,
                confidence: 98,
                detail: format!("AppX 沙箱目录 {}", pkg.package_family_name),
            });
        }
    }

    // 合并第三方 Windows 服务、计划任务与开机自启发现（已存在同目录应用则仅挂接锚点不重复建条）
    for svc in services_startup {
        let dir_key = normalize_path_ref(&svc.install_dir);
        if !is_safe_app_install_dir(&dir_key) {
            continue;
        }
        let existing_match = by_key.values().find(|app| {
            app.install_location
                .as_deref()
                .is_some_and(|loc| {
                    let lk = normalize_path_key(loc);
                    dir_key == lk || dir_key.starts_with(&format!(r"{lk}\"))
                })
        });
        let (target_id, target_name) = if let Some(app) = existing_match {
            (app.id.clone(), app.name.clone())
        } else {
            let id = format!("svc-{}", slugify_id(&svc.name));
            let entry = by_key.entry(id.clone()).or_insert_with(|| AppRecord {
                id: id.clone(),
                name: svc.name.clone(),
                version: None,
                publisher: None,
                install_source: InstallSource::RegistrySystem,
                function_category: FunctionCategory::OtherApps,
                function_overridden: false,
                function_reason: String::new(),
                install_location: Some(svc.install_dir.to_string_lossy().into_owned()),
                executable_path: Some(svc.executable_path.to_string_lossy().into_owned()),
                icon_path: Some(svc.executable_path.to_string_lossy().into_owned()),
                icon_index: 0,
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
            (entry.id.clone(), entry.name.clone())
        };
        anchors.insert_anchor(AuthorityAnchor {
            path_key: dir_key,
            app_id_hint: target_id,
            app_name: target_name,
            source: AuthorityAnchorSource::WindowsServiceOrStartup,
            role: AttributionRole::InstallFiles,
            confidence: 92,
            detail: format!("{}（{}）", svc.kind.label(), svc.name),
        });
    }

    // 合并 Scoop / Winget / Cargo / uv / npm 包管理器应用，并登记锚点
    for pkg in pkg_apps {
        let id = slugify_id(&pkg.name);
        let dir_str = pkg.install_dir.to_string_lossy().to_string();
        let exe_str = pkg.executable.map(|p| p.to_string_lossy().to_string());
        let entry = by_key.entry(id.clone()).or_insert_with(|| AppRecord {
            id: id.clone(),
            name: pkg.name.clone(),
            version: None,
            publisher: Some(pkg.manager.to_string()),
            install_source: InstallSource::PackageManager,
            function_category: FunctionCategory::OtherApps,
            function_overridden: false,
            function_reason: String::new(),
            install_location: Some(dir_str.clone()),
            executable_path: exe_str.clone(),
            icon_path: exe_str,
            icon_index: 0,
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
        anchors.insert_anchor(AuthorityAnchor {
            path_key: dir_str,
            app_id_hint: entry.id.clone(),
            app_name: entry.name.clone(),
            source: AuthorityAnchorSource::PackageManagerTool,
            role: AttributionRole::InstallFiles,
            confidence: 95,
            detail: format!("{} 包管理器目录", pkg.manager),
        });
    }

    // 合并指向完全相同安装目录且名称互为前缀/包含的重复注册表条目（如“冒险岛”与“冒险岛online”）
    let mut apps = merge_same_install_location_duplicates(by_key.into_values().collect());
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
                    icon_path: Some(shortcut.shortcut_path.to_string_lossy().to_string()),
                    icon_index: 0,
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
        if !unit.is_dir {
            continue;
        }
        // 只在安装根、下载目录、桌面或自定义目录里把未知可执行目录识别为便携应用；AppData 里的保持作为归属/残留判定
        let is_custom_root = unit.root_kind == ScanRootKind::CustomDirectory;
        let eligible_root = is_custom_root
            || matches!(
                unit.root_kind,
                ScanRootKind::ProgramFiles
                    | ScanRootKind::UserPrograms
                    | ScanRootKind::Downloads
                    | ScanRootKind::Desktop
            );
        if !eligible_root {
            continue;
        }
        if !unit.has_executable
            && !(is_custom_root
                && (unit.git_info.is_some() || has_app_project_manifest(Path::new(&unit.path))))
        {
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

        let main_exe = if is_custom_root {
            find_custom_app_executable(Path::new(&unit.path), &unit.name)
        } else {
            find_primary_executable(Path::new(&unit.path), &unit.name)
        };
        if let Some(ref exe) = main_exe {
            let exe_name = exe
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if looks_like_installer_filename(&exe_name) {
                continue;
            }
        } else if !(is_custom_root
            && (unit.git_info.is_some() || has_app_project_manifest(Path::new(&unit.path))))
        {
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

        let exe_str = main_exe.map(|p| p.to_string_lossy().to_string());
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
            executable_path: exe_str.clone(),
            icon_path: exe_str,
            icon_index: 0,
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
        // 若 Program Files 下的便携目录是工具套件（如 ReverseTools 内含 Ghidra/Dependencies/ILSpy/x64dbg），
        // 补充收录一级子工具目录令牌，使对应的 AppData\<tool> 缓存能准确归属到该套件而非误判孤立残留
        if unit.root_kind == ScanRootKind::ProgramFiles
            && let Ok(rd) = std::fs::read_dir(&unit.path)
        {
            for sub in rd.flatten().take(48) {
                let sub_path = sub.path();
                if !sub_path.is_dir() {
                    continue;
                }
                let sub_name = sub.file_name().to_string_lossy().to_ascii_lowercase();
                if sub_name.starts_with('.')
                    || sub_name.len() < 4
                    || matches!(
                        sub_name.as_str(),
                        "bin"
                            | "bin64"
                            | "lib"
                            | "libs"
                            | "docs"
                            | "doc"
                            | "data"
                            | "locales"
                            | "locale"
                            | "resources"
                            | "assets"
                            | "plugins"
                            | "scripts"
                            | "config"
                            | "logs"
                            | "temp"
                            | "cache"
                    )
                {
                    continue;
                }
                if !is_generic_stopword(&sub_name) && !app.identity_tokens.contains(&sub_name) {
                    app.identity_tokens.push(sub_name);
                }
            }
        }
        existing_ids.insert(id);
        existing_install_keys.insert(unit_key);
        apps.push(app);
    }
}

pub fn is_safe_app_install_dir(path_key: &str) -> bool {
    if path_key.len() <= 3 {
        return false;
    }
    const FORBIDDEN_SUFFIXES: &[&str] = &[
        r"\program files",
        r"\program files (x86)",
        r"\programdata",
        r"\windows",
        r"\system32",
        r"\syswow64",
        r"\steam\games",
        r"\steam\steam\games",
        r"\downloads",
        r"\desktop",
        r"\appdata\local",
        r"\appdata\roaming",
        r"\appdata\local\programs",
    ];
    if FORBIDDEN_SUFFIXES.iter().any(|s| path_key.ends_with(s)) {
        return false;
    }
    if path_key.contains(r"\windows\installer") || path_key.contains(r"\package cache") {
        return false;
    }
    true
}

fn format_install_root_label(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let lower = raw.to_ascii_lowercase();
    if lower.contains(r"\steamapps\common\") {
        return "Steam 游戏库".to_string();
    }
    if lower.contains(r"\wegameapps\") || lower.contains(r"\rail_apps\") {
        return "WeGame 游戏库".to_string();
    }
    if lower.contains(r"\epic games\") {
        return "Epic 游戏库".to_string();
    }
    if let Some(prefix) = raw.get(..2)
        && prefix.ends_with(':')
    {
        return format!("应用安装目录 ({prefix}\\)");
    }
    "应用安装目录".to_string()
}

/// 合并同一安装目录下名称包含重叠的重复卸载条目，避免产生 0 B 重复幽灵项
fn merge_same_install_location_duplicates(apps: Vec<AppRecord>) -> Vec<AppRecord> {
    let mut merged: Vec<AppRecord> = Vec::with_capacity(apps.len());
    for app in apps {
        let Some(loc) = app.install_location.as_deref() else {
            merged.push(app);
            continue;
        };
        let loc_key = normalize_path_key(loc);
        if !is_safe_app_install_dir(&loc_key) {
            merged.push(app);
            continue;
        }
        let app_name_low = app.name.to_ascii_lowercase();
        if let Some(existing) = merged.iter_mut().find(|other| {
            other
                .install_location
                .as_deref()
                .is_some_and(|ol| normalize_path_key(ol) == loc_key)
                && {
                    let other_low = other.name.to_ascii_lowercase();
                    other_low.contains(&app_name_low) || app_name_low.contains(&other_low)
                }
        }) {
            // 保留信息更全的一侧字段
            if existing.version.is_none() && app.version.is_some() {
                existing.version = app.version;
            }
            if existing.publisher.is_none() && app.publisher.is_some() {
                existing.publisher = app.publisher;
            }
            if existing.executable_path.is_none() && app.executable_path.is_some() {
                existing.executable_path = app.executable_path;
            }
            if existing.icon_path.is_none() && app.icon_path.is_some() {
                existing.icon_path = app.icon_path;
                existing.icon_index = app.icon_index;
            }
            if existing.estimated_registry_bytes.is_none() && app.estimated_registry_bytes.is_some()
            {
                existing.estimated_registry_bytes = app.estimated_registry_bytes;
            }
            for s in app.shortcuts {
                if !existing.shortcuts.contains(&s) {
                    existing.shortcuts.push(s);
                }
            }
        } else {
            merged.push(app);
        }
    }
    merged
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

    // 为包管理器工具集（~/.local/bin、~/.cargo/bin、npm/node_modules、uv/tools）收录已安装的命令与包名令牌，
    // 使对应 CLI 的数据目录（如 AppData\Local\rtk、~/.lark-cli、AppData\Roaming\openspec）能准确归属而非误判孤立残留
    if app.install_source == InstallSource::PackageManager
        && let Some(loc) = &app.install_location
        && let Ok(rd) = std::fs::read_dir(loc)
    {
        for entry in rd.flatten().take(256) {
            let p = entry.path();
            if p.is_file() {
                let Some(ext) = p.extension().and_then(|e| e.to_str()) else {
                    continue;
                };
                if !ext.eq_ignore_ascii_case("exe")
                    && !ext.eq_ignore_ascii_case("bat")
                    && !ext.eq_ignore_ascii_case("cmd")
                {
                    continue;
                }
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    let low = stem.to_ascii_lowercase();
                    if low.len() >= 3 {
                        push_unique(low.clone());
                    }
                    if let Some(sub) = low.strip_prefix("cargo-")
                        && sub.len() >= 3
                    {
                        push_unique(sub.to_string());
                    }
                }
            } else if p.is_dir() {
                let dname = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if dname.starts_with('@') {
                    // 展开 scoped npm 包（如 @scope/pkg），收录有意义的子包名
                    if let Ok(scoped_rd) = std::fs::read_dir(&p) {
                        for sub in scoped_rd.flatten().take(32) {
                            if sub.path().is_dir() {
                                let sname = sub.file_name().to_string_lossy().to_ascii_lowercase();
                                if sname.len() >= 4
                                    && !matches!(sname.as_str(), "cli" | "core" | "sdk" | "utils")
                                {
                                    push_unique(sname);
                                }
                            }
                        }
                    }
                } else if !dname.starts_with('.') && dname.len() >= 3 {
                    push_unique(dname);
                }
            }
        }

        // npm 全局可执行 shim（如 lark-cli.cmd、openspec.cmd、wrangler.cmd）位于 node_modules 的父目录 AppData\Roaming\npm 下
        let loc_path = Path::new(loc);
        if loc_path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("node_modules"))
            && let Some(npm_bin_dir) = loc_path.parent()
            && let Ok(bin_rd) = std::fs::read_dir(npm_bin_dir)
        {
            for entry in bin_rd.flatten().take(256) {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let Some(ext) = p.extension().and_then(|e| e.to_str()) else {
                    continue;
                };
                if !ext.eq_ignore_ascii_case("cmd") && !ext.eq_ignore_ascii_case("ps1") {
                    continue;
                }
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    let low = stem.to_ascii_lowercase();
                    if !low.starts_with('.') && low.len() >= 3 {
                        push_unique(low);
                    }
                }
            }
        }
    }

    // 若本机已安装 app-platform 且存在其受管应用清单 registry.json，收录受管本地工作台应用标识（如 render-cat、agent-mgr）
    if slugify_id(&app.name) == "app-platform"
        && let Some(local_dir) = dirs::data_local_dir()
    {
        let reg_path = local_dir.join("app-platform").join("registry.json");
        if let Ok(raw) = std::fs::read_to_string(reg_path)
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(list) = val.get("apps").and_then(|v| v.as_array())
        {
            if let Some(pub_str) = &app.publisher {
                let pub_low = pub_str.trim().to_ascii_lowercase();
                if pub_low.len() >= 3 {
                    push_unique(pub_low);
                }
            }
            for item in list {
                if let Some(root) = item.get("rootPath").and_then(|v| v.as_str())
                    && let Some(folder) = Path::new(root).file_name().and_then(|n| n.to_str())
                {
                    let low = folder.to_ascii_lowercase();
                    if low.len() >= 3 {
                        push_unique(low.clone());
                        push_unique(format!("{low}-mcp"));
                    }
                }
                if let Some(srv) = item
                    .get("mcp")
                    .and_then(|m| m.get("serverName"))
                    .and_then(|v| v.as_str())
                {
                    let low = srv.trim().to_ascii_lowercase();
                    if low.len() >= 3 {
                        push_unique(low);
                    }
                }
            }
        }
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
    apps: Vec<AppRecord>,
    file_units: Vec<FileUnit>,
    scanned_roots: Vec<String>,
    duration_ms: u64,
) -> ScanReport {
    assemble_report_full(
        apps,
        file_units,
        scanned_roots,
        duration_ms,
        Vec::new(),
        AuthorityAnchorSet::default(),
    )
}

fn assemble_report_full(
    mut apps: Vec<AppRecord>,
    mut file_units: Vec<FileUnit>,
    scanned_roots: Vec<String>,
    duration_ms: u64,
    volume_graphs: Vec<VolumeAttributionGraph>,
    authority_anchors: AuthorityAnchorSet,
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

    let volume_conservations = volume_graphs
        .iter()
        .map(|g| g.conservation.clone())
        .collect();

    // 预计算零读盘专项空间体检摘要（开发构建缓存 / 分卷与已解压压缩包 / 回收站 / 系统保留 / 应用健康提示），供桌面端零延迟展示
    let bloat_summary = if volume_graphs.is_empty() {
        crate::classifier::bloat::BloatDiagnosticReport::default()
    } else {
        crate::classifier::bloat::run_bloat_diagnostics(
            &volume_graphs,
            crate::classifier::bloat::BloatDiagnosticOptions {
                include_duplicate_hash: false,
                limit_per_section: 16,
                ..Default::default()
            },
        )
    };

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
        volume_graphs,
        volume_conservations,
        authority_anchors,
        bloat_summary,
    }
}
