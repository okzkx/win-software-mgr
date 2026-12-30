//! 多信号文件归属引擎：将扫描到的每个目录或文件单元归属到具体应用，给出角色、置信度与可解释依据。

use std::collections::HashMap;
use std::path::Path;

use crate::catalog::KNOWN_APP_DATA_ALIASES;
use crate::format::{
    contains_ascii_word_boundary, normalize_path_key, normalize_path_ref, slugify_id,
    tokenize_identifier,
};
use crate::model::{
    AppRecord, AttributionRole, AttributionSource, FileOwnership, FileUnit, ScanRootKind, UserRules,
};
use crate::scanner::anchors::is_forbidden_system_anchor_path;
use crate::scanner::portable_git::looks_like_installer_filename;
use crate::scanner::shortcut_pe::ResolvedShortcut;

/// 尝试将单个 FileUnit 归属到某个已发现应用；若不匹配任何应用返回 None
pub fn attribute_unit_to_app(
    unit: &FileUnit,
    apps: &[AppRecord],
    app_index_by_id: &HashMap<String, usize>,
    shortcut_targets: &HashMap<String, String>,
    rules: &UserRules,
) -> Option<FileOwnership> {
    let unit_key = normalize_path_key(&unit.path);

    // 阶段 1：用户手动规则最高优先级（支持最长前缀目录子树继承，子层精确规则优先于父层）
    let (best_non_app_len, _) = longest_matching_override_len(&unit_key, &rules.path_non_app_overrides);
    let (best_app_len, best_app_target) =
        longest_matching_override_len(&unit_key, &rules.path_app_overrides);

    if best_non_app_len > 0 && best_non_app_len >= best_app_len {
        return None;
    }
    if let Some(target_app_id) = best_app_target
        && let Some(&idx) = app_index_by_id.get(target_app_id)
    {
        let app = &apps[idx];
        let inherited = best_app_len < unit_key.len();
        return Some(FileOwnership::Attributed {
            app_id: app.id.clone(),
            app_name: app.name.clone(),
            function_category: app.function_category,
            role: infer_role_for_unit(unit, None),
            confidence: 100,
            source: AttributionSource::UserOverride,
            evidence: if inherited {
                "继承父目录用户手动归属规则".to_string()
            } else {
                "由用户手动归属规则指定".to_string()
            },
        });
    }

    // 阶段 2：直接安装目录 / 主程序路径精确或子路径匹配
    if let Some((app, exact_match)) = match_direct_install_path(&unit_key, apps) {
        let role = if unit.git_info.is_some() && app.git_info.is_some() {
            AttributionRole::GitRepo
        } else {
            AttributionRole::InstallFiles
        };
        let evidence = if exact_match {
            format!("路径与 {} 的安装位置完全一致", app.name)
        } else {
            format!("路径位于 {} 的安装目录范围内", app.name)
        };
        return Some(FileOwnership::Attributed {
            app_id: app.id.clone(),
            app_name: app.name.clone(),
            function_category: app.function_category,
            role,
            confidence: if exact_match { 99 } else { 95 },
            source: AttributionSource::DirectInstallPath,
            evidence,
        });
    }

    // 阶段 3：快捷方式目标解析归属（桌面与开始菜单 .lnk）
    if !unit.is_dir
        && unit
            .dominant_extension
            .as_deref()
            .is_some_and(|ext| ext == "lnk")
        && let Some(target_key) = shortcut_targets.get(&unit_key)
        && let Some((app, _)) = match_direct_install_path(target_key, apps)
    {
        return Some(FileOwnership::Attributed {
            app_id: app.id.clone(),
            app_name: app.name.clone(),
            function_category: app.function_category,
            role: AttributionRole::Shortcut,
            confidence: 96,
            source: AttributionSource::ShortcutTarget,
            evidence: format!("快捷方式目标指向 {}", app.name),
        });
    }

    // 阶段 4：AppData / ProgramData / 安装根 / 用户点目录的已知别名映射（同时支持单目录名与 `厂商\子目录` 尾部片段）
    if unit.root_kind.is_app_data_root()
        || unit.root_kind.is_install_root()
        || unit.root_kind == ScanRootKind::UserDotDir
    {
        let lower_name = unit.name.to_ascii_lowercase();
        let parent_child_lower = Path::new(&unit.path)
            .parent()
            .and_then(|p| p.file_name())
            .map(|p| format!("{}\\{}", p.to_string_lossy().to_ascii_lowercase(), lower_name));
        for (alias_folder, app_keywords, role_hint) in KNOWN_APP_DATA_ALIASES {
            let matched = if alias_folder.contains('\\') {
                parent_child_lower.as_deref() == Some(*alias_folder)
            } else {
                lower_name == *alias_folder
            };
            if matched && let Some(app) = find_app_by_keywords(apps, app_keywords) {
                let role = infer_role_for_unit(unit, Some(*role_hint));
                return Some(FileOwnership::Attributed {
                    app_id: app.id.clone(),
                    app_name: app.name.clone(),
                    function_category: app.function_category,
                    role,
                    confidence: 92,
                    source: AttributionSource::KnownAliasRule,
                    evidence: format!("已知应用目录 “{}” 映射到 {}", unit.name, app.name),
                });
            }
        }
    }

    // 阶段 5：下载安装包关联（识别 Downloads / Desktop / 自定义目录中已安装应用的安装包）
    if !unit.is_dir
        && looks_like_installer_filename(&unit.name)
        && let Some((app, score, reason)) = match_installer_to_app(unit, apps)
    {
        return Some(FileOwnership::Attributed {
            app_id: app.id.clone(),
            app_name: app.name.clone(),
            function_category: app.function_category,
            role: AttributionRole::Installer,
            confidence: score,
            source: AttributionSource::InstallerNameMatch,
            evidence: reason,
        });
    }

    // 阶段 6：PE 元数据匹配或 AppData/InstallRoot 名称令牌匹配
    // 明确的系统/GPU 着色器缓存与临时目录（如 DXCache / D3DSCache / Temp）交给非应用 TempAndCache 统一呈现清理建议
    let lower_unit_name = unit.name.to_ascii_lowercase();
    if crate::catalog::KNOWN_TEMP_AND_CACHE_DIR_NAMES.contains(&lower_unit_name.as_str()) {
        return None;
    }
    if let Some((app, score, source, evidence)) = match_by_pe_or_tokens(unit, apps) {
        return Some(FileOwnership::Attributed {
            app_id: app.id.clone(),
            app_name: app.name.clone(),
            function_category: app.function_category,
            role: infer_role_for_unit(unit, None),
            confidence: score,
            source,
            evidence,
        });
    }

    None
}

/// 查找规范化路径在用户覆盖规则表中命中的最长前缀长度及对应值（实现目录子树继承）
fn longest_matching_override_len<'a, T>(
    unit_key: &str,
    map: &'a std::collections::BTreeMap<String, T>,
) -> (usize, Option<&'a T>) {
    if let Some(exact) = map.get(unit_key) {
        return (unit_key.len(), Some(exact));
    }
    let mut best_len = 0usize;
    let mut best_val: Option<&'a T> = None;
    for (rule_path, val) in map {
        let rk = normalize_path_key(rule_path);
        if unit_key.starts_with(&rk)
            && unit_key.as_bytes().get(rk.len()) == Some(&b'\\')
            && rk.len() > best_len
        {
            best_len = rk.len();
            best_val = Some(val);
        }
    }
    (best_len, best_val)
}

/// 构建 .lnk 路径 -> 规范化目标路径的查询表
pub fn build_shortcut_target_map(shortcuts: &[ResolvedShortcut]) -> HashMap<String, String> {
    shortcuts
        .iter()
        .map(|s| {
            (
                normalize_path_ref(&s.shortcut_path),
                normalize_path_ref(&s.target_path),
            )
        })
        .collect()
}

fn match_direct_install_path<'a>(
    unit_key: &str,
    apps: &'a [AppRecord],
) -> Option<(&'a AppRecord, bool)> {
    let mut best: Option<(&AppRecord, bool, usize)> = None;

    for app in apps {
        if let Some(loc) = &app.install_location {
            let loc_key = normalize_path_key(loc);
            if is_forbidden_system_anchor_path(&loc_key) {
                continue;
            }
            if unit_key == loc_key {
                return Some((app, true));
            }
            // unit 在安装目录下，或者安装目录是 unit 的直接子目录（如 Program Files\App\bin）
            let unit_inside_loc = unit_key.starts_with(&format!("{loc_key}\\"));
            let loc_inside_unit = loc_key.starts_with(&format!("{unit_key}\\"))
                && !is_broad_system_root(unit_key);
            if unit_inside_loc || loc_inside_unit {
                let score = loc_key.len();
                if best.is_none_or(|(_, _, prev)| score > prev) {
                    best = Some((app, false, score));
                }
            }
        }
        if let Some(exe) = &app.executable_path {
            let exe_key = normalize_path_key(exe);
            if unit_key == exe_key {
                return Some((app, true));
            }
            if let Some(parent) = Path::new(exe).parent() {
                let parent_key = normalize_path_ref(parent);
                if parent_key.len() > 3 && unit_key == parent_key && !is_broad_system_root(unit_key)
                {
                    return Some((app, true));
                }
            }
        }
    }

    best.map(|(app, exact, _)| (app, exact))
}

fn is_broad_system_root(path_key: &str) -> bool {
    path_key.ends_with(r"\program files")
        || path_key.ends_with(r"\program files (x86)")
        || path_key.ends_with(r"\appdata\local")
        || path_key.ends_with(r"\appdata\roaming")
        || path_key.ends_with(r"\appdata\local\programs")
        || path_key.ends_with(r"\programdata")
        || path_key.ends_with(r"\downloads")
        || path_key.ends_with(r"\desktop")
}

fn find_app_by_keywords<'a>(apps: &'a [AppRecord], keywords: &[&str]) -> Option<&'a AppRecord> {
    apps.iter().find(|app| {
        let pub_str = app.publisher.as_deref().unwrap_or("");
        keywords.iter().any(|kw| {
            contains_ascii_word_boundary(&app.name, kw)
                || contains_ascii_word_boundary(pub_str, kw)
        })
    })
}

fn match_installer_to_app<'a>(
    unit: &FileUnit,
    apps: &'a [AppRecord],
) -> Option<(&'a AppRecord, u8, String)> {
    // 优先用 PE ProductName 关联安装包
    if let Some(product) = &unit.pe_product_name {
        let prod_slug = slugify_id(product);
        if prod_slug.len() >= 3
            && let Some(app) = apps.iter().find(|a| {
                let app_slug = slugify_id(&a.name);
                app_slug == prod_slug
                    || (app_slug.len() >= 4 && prod_slug.contains(&app_slug))
                    || (prod_slug.len() >= 4 && app_slug.contains(&prod_slug))
            })
        {
            return Some((
                app,
                88,
                format!("安装包 PE 产品名 “{}” 匹配已安装应用 {}", product, app.name),
            ));
        }
    }

    // 其次用文件名令牌匹配已安装应用
    let file_tokens: Vec<String> = tokenize_identifier(&unit.name)
        .into_iter()
        .filter(|t| {
            t.len() >= 3
                && !matches!(
                    t.as_str(),
                    "exe"
                        | "msi"
                        | "msix"
                        | "setup"
                        | "install"
                        | "installer"
                        | "win"
                        | "win64"
                        | "win32"
                        | "x64"
                        | "x86"
                        | "amd64"
                        | "arm64"
                        | "user"
                        | "system"
                        | "official"
                        | "release"
                        | "stable"
                        | "latest"
                        | "windows"
                )
        })
        .collect();

    if file_tokens.is_empty() {
        return None;
    }

    let mut best: Option<(&AppRecord, usize, String)> = None;
    for app in apps {
        let mut hits = 0usize;
        let mut matched_tok = String::new();
        for tok in &file_tokens {
            if app.identity_tokens.iter().any(|at| at == tok) {
                hits += 1;
                if matched_tok.is_empty() {
                    matched_tok = tok.clone();
                }
            }
        }
        let strong_single = hits == 1 && matched_tok.len() >= 5;
        if (hits >= 2 || strong_single)
            && best.as_ref().is_none_or(|(_, prev, _)| hits > *prev)
        {
            best = Some((app, hits, matched_tok));
        }
    }

    best.map(|(app, hits, tok)| {
        let conf = if hits >= 2 { 86 } else { 80 };
        (
            app,
            conf,
            format!("安装包文件名命中特征词 “{tok}”，关联到 {}", app.name),
        )
    })
}

fn match_by_pe_or_tokens<'a>(
    unit: &FileUnit,
    apps: &'a [AppRecord],
) -> Option<(&'a AppRecord, u8, AttributionSource, String)> {
    // 1. PE 元数据直接匹配（对散落 exe 或未映射目录非常准确）
    if let Some(product) = &unit.pe_product_name {
        let prod_slug = slugify_id(product);
        if prod_slug.len() >= 4
            && !matches!(
                prod_slug.as_str(),
                "microsoft-windows-operating-system" | "windows" | "application"
            )
            && let Some(app) = apps.iter().find(|a| {
                let app_slug = slugify_id(&a.name);
                app_slug == prod_slug || app_slug.contains(&prod_slug) || prod_slug.contains(&app_slug)
            })
        {
            return Some((
                app,
                87,
                AttributionSource::PeMetadataMatch,
                format!("PE 元数据产品名 “{}” 匹配 {}", product, app.name),
            ));
        }
    }

    // 2. 仅在应用数据/安装目录/点目录/开始菜单中启用名称令牌匹配，防止把 Downloads 里的个人 PDF/图片误归为应用
    let allow_name_match = unit.root_kind.is_app_data_root()
        || unit.root_kind.is_install_root()
        || matches!(
            unit.root_kind,
            ScanRootKind::UserDotDir | ScanRootKind::StartMenu
        );
    if !allow_name_match {
        return None;
    }

    let unit_slug = slugify_id(unit.name.trim_start_matches('.'));
    if unit_slug.len() < 3 {
        return None;
    }
    // 跳过太宽泛的系统词，避免误把 Microsoft/Windows/Temp 归属给随机应用
    if matches!(
        unit_slug.as_str(),
        "microsoft" | "windows" | "common" | "temp" | "tmp" | "cache" | "logs" | "packages" | "data"
    ) {
        return None;
    }

    // 精确 slug 匹配、身份令牌精确匹配、反域名后缀匹配（如 com.okzkx.render-cat -> render-cat）或可执行文件名匹配
    let lower_trimmed = unit.name.trim_start_matches('.').to_ascii_lowercase();
    for app in apps {
        let app_slug = slugify_id(&app.name);
        if unit_slug == app_slug {
            return Some((
                app,
                90,
                AttributionSource::PublisherOrNameMatch,
                format!("目录名 “{}” 与应用名称精确匹配", unit.name),
            ));
        }
        if lower_trimmed.len() >= 3
            && app.identity_tokens.iter().any(|tok| {
                tok == &lower_trimmed
                    || (tok.len() >= 4
                        && lower_trimmed.contains('.')
                        && lower_trimmed.ends_with(&format!(".{tok}")))
            })
        {
            return Some((
                app,
                89,
                AttributionSource::PublisherOrNameMatch,
                format!("目录名 “{}” 与 {} 的工具/包标识精确匹配", unit.name, app.name),
            ));
        }
        if let Some(exe) = &app.executable_path
            && let Some(stem) = Path::new(exe).file_stem()
        {
            let stem_slug = slugify_id(&stem.to_string_lossy());
            if stem_slug.len() >= 4 && unit_slug == stem_slug {
                return Some((
                    app,
                    88,
                    AttributionSource::PublisherOrNameMatch,
                    format!("目录名 “{}” 与主程序名 {} 匹配", unit.name, stem.to_string_lossy()),
                ));
            }
        }
    }

    // 多令牌重叠匹配（同时考虑父目录名，例如 AppData\Local\Google\Chrome 中的 Google + Chrome）
    let mut unit_tokens = tokenize_identifier(unit.name.trim_start_matches('.'));
    if let Some(parent_name) = Path::new(&unit.path).parent().and_then(|p| p.file_name()) {
        let p_low = parent_name.to_string_lossy().to_ascii_lowercase();
        if !matches!(
            p_low.as_str(),
            "roaming" | "local" | "locallow" | "programdata" | "program files" | "program files (x86)" | "programs"
        ) {
            for tok in tokenize_identifier(&p_low) {
                if tok.len() >= 3 && !unit_tokens.contains(&tok) {
                    unit_tokens.push(tok);
                }
            }
        }
    }

    let mut best: Option<(&AppRecord, usize, String)> = None;
    for app in apps {
        let mut score = 0usize;
        let mut hit_token = String::new();
        for tok in &unit_tokens {
            if tok.len() < 3 {
                continue;
            }
            if app.identity_tokens.iter().any(|at| at == tok) {
                score += if tok.len() >= 5 { 2 } else { 1 };
                if hit_token.is_empty() {
                    hit_token = tok.clone();
                }
            }
        }
        // 同时检查完整文件夹名包含于应用名中（如 "obsidian" in "Obsidian"）
        if score >= 2 && best.as_ref().is_none_or(|(_, prev, _)| score > *prev) {
            best = Some((app, score, hit_token));
        }
    }

    best.map(|(app, score, tok)| {
        let conf = (78 + (score.min(5) * 2)) as u8;
        (
            app,
            conf,
            AttributionSource::PublisherOrNameMatch,
            format!("目录特征词 “{tok}” 与 {} 的标识令牌匹配", app.name),
        )
    })
}

fn infer_role_for_unit(unit: &FileUnit, alias_hint: Option<&str>) -> AttributionRole {
    let lower_name = unit.name.to_ascii_lowercase();
    if unit.git_info.is_some() {
        return AttributionRole::GitRepo;
    }
    if !unit.is_dir && unit.dominant_extension.as_deref() == Some("lnk") {
        return AttributionRole::Shortcut;
    }
    if !unit.is_dir && looks_like_installer_filename(&unit.name) {
        return AttributionRole::Installer;
    }
    if let Some(hint) = alias_hint {
        match hint {
            "cache" => return AttributionRole::CacheAndLogs,
            "config" => return AttributionRole::Config,
            "data" => return AttributionRole::UserData,
            _ => {}
        }
    }
    if lower_name.contains("cache")
        || lower_name.contains("temp")
        || lower_name.contains("log")
        || lower_name.contains("crash")
    {
        return AttributionRole::CacheAndLogs;
    }
    match unit.root_kind {
        ScanRootKind::ProgramFiles
        | ScanRootKind::UserPrograms
        | ScanRootKind::PackageManagerRoot
        | ScanRootKind::AppInstallLocation => AttributionRole::InstallFiles,
        ScanRootKind::StartMenu => AttributionRole::Shortcut,
        ScanRootKind::UserDotDir | ScanRootKind::AppDataRoaming => AttributionRole::Config,
        ScanRootKind::AppDataLocal
        | ScanRootKind::AppDataLocalLow
        | ScanRootKind::ProgramData => {
            if unit.has_cache_or_log_signals && !unit.has_executable {
                AttributionRole::CacheAndLogs
            } else {
                AttributionRole::UserData
            }
        }
        ScanRootKind::Downloads | ScanRootKind::Desktop | ScanRootKind::CustomDirectory => {
            AttributionRole::UserData
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FunctionCategory, InstallSource, NonAppCategory};

    fn make_app(id: &str, name: &str, publisher: Option<&str>) -> AppRecord {
        AppRecord {
            id: id.to_string(),
            name: name.to_string(),
            version: None,
            publisher: publisher.map(str::to_string),
            install_source: InstallSource::RegistrySystem,
            function_category: FunctionCategory::OtherApps,
            function_overridden: false,
            function_reason: String::new(),
            install_location: None,
            executable_path: None,
            icon_path: None,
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
        }
    }

    fn make_unit(path: &str, name: &str, root_kind: ScanRootKind) -> FileUnit {
        FileUnit {
            id: normalize_path_key(path),
            name: name.to_string(),
            path: path.to_string(),
            is_dir: true,
            root_kind,
            root_label: root_kind.label().to_string(),
            size_bytes: 1024,
            file_count: 3,
            dir_count: 1,
            modified_timestamp: None,
            dominant_extension: None,
            extension_counts: Vec::new(),
            top_files: Vec::new(),
            git_info: None,
            pe_product_name: None,
            pe_company_name: None,
            has_executable: false,
            has_cache_or_log_signals: false,
            has_save_data_signals: false,
            has_credential_signals: false,
            has_access_denied: false,
            ownership: FileOwnership::NonApp {
                category: NonAppCategory::Uncategorized,
                confidence: 0,
                reason: String::new(),
                associated_app: None,
            },
        }
    }

    #[test]
    fn vendor_child_and_short_alias_rules_attribute_known_installed_apps() {
        let apps = vec![
            make_app("uu", "UU加速器", Some("NetEase")),
            make_app("baidu", "百度网盘", Some("Baidu")),
            make_app("msi", "MSI Center", Some("Micro-Star International")),
            make_app("office", "Microsoft Office Professional Plus 2013", Some("Microsoft")),
            make_app("maple", "冒险岛", Some("Shengqu Games")),
        ];
        let app_idx: HashMap<String, usize> = apps
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.clone(), i))
            .collect();
        let shortcuts = HashMap::new();
        let rules = UserRules::default();

        let cases = [
            (r"C:\Users\demo\AppData\Roaming\Netease\UU", "UU", ScanRootKind::AppDataRoaming, "uu"),
            (r"C:\Users\demo\AppData\Roaming\BaiduYunKernel", "BaiduYunKernel", ScanRootKind::AppDataRoaming, "baidu"),
            (r"C:\ProgramData\MSI", "MSI", ScanRootKind::ProgramData, "msi"),
            (r"C:\Users\demo\AppData\Roaming\Microsoft\Templates", "Templates", ScanRootKind::AppDataRoaming, "office"),
            (r"C:\ProgramData\ShengquGames", "ShengquGames", ScanRootKind::ProgramData, "maple"),
        ];

        for (path, name, root, expected_app_id) in cases {
            let unit = make_unit(path, name, root);
            let res = attribute_unit_to_app(&unit, &apps, &app_idx, &shortcuts, &rules);
            match res {
                Some(FileOwnership::Attributed { app_id, .. }) => {
                    assert_eq!(app_id, expected_app_id, "路径 {path} 应归属至 {expected_app_id}");
                }
                other => panic!("路径 {path} 应命中已知别名归属至 {expected_app_id}，实际={other:?}"),
            }
        }
    }

    #[test]
    fn exact_cli_token_and_reverse_dns_suffix_attribute_to_owning_app() {
        let mut cli = make_app("local-bin", "用户 CLI 工具集 (~/.local/bin)", Some("LocalBin"));
        cli.identity_tokens = vec!["rtk".to_string(), "metabot".to_string()];

        let mut plat = make_app("app-platform", "app-platform", Some("okzkx"));
        plat.identity_tokens = vec![
            "app".to_string(),
            "platform".to_string(),
            "render-cat".to_string(),
            "agent-mgr".to_string(),
            "agent-mgr-mcp".to_string(),
        ];

        let apps = vec![cli, plat];
        let app_idx: HashMap<String, usize> = apps
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.clone(), i))
            .collect();
        let shortcuts = HashMap::new();
        let rules = UserRules::default();

        let cases = [
            (r"C:\Users\demo\AppData\Local\rtk", "rtk", ScanRootKind::AppDataLocal, "local-bin"),
            (r"C:\Users\demo\.metabot", ".metabot", ScanRootKind::UserDotDir, "local-bin"),
            (
                r"C:\Users\demo\AppData\Local\com.okzkx.render-cat",
                "com.okzkx.render-cat",
                ScanRootKind::AppDataLocal,
                "app-platform",
            ),
            (
                r"C:\Users\demo\AppData\Local\agent-mgr-mcp",
                "agent-mgr-mcp",
                ScanRootKind::AppDataLocal,
                "app-platform",
            ),
        ];

        for (path, name, root, expected_app_id) in cases {
            let unit = make_unit(path, name, root);
            let res = attribute_unit_to_app(&unit, &apps, &app_idx, &shortcuts, &rules);
            match res {
                Some(FileOwnership::Attributed { app_id, .. }) => {
                    assert_eq!(app_id, expected_app_id, "路径 {path} 应归属至 {expected_app_id}");
                }
                other => panic!("路径 {path} 应通过令牌/反域名后缀归属至 {expected_app_id}，实际={other:?}"),
            }
        }
    }
}
