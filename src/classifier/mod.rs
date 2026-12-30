//! 分类与归属总入口：先按功能给所有应用分类，再将全部文件单元归属到应用或非应用类别，并汇总统计。

pub mod attribution;
pub mod bloat;
pub mod boundary;
pub mod convergence;
pub mod fingerprint;
pub mod function_classifier;
pub mod non_app;

use std::collections::{HashMap, HashSet};

use crate::classifier::attribution::{attribute_unit_to_app, build_shortcut_target_map};
use crate::classifier::function_classifier::classify_app_function;
use crate::classifier::non_app::classify_non_app_unit_with_associations;
use crate::format::normalize_path_key;
use crate::model::{AppRecord, FileOwnership, FileUnit, ScanRootKind, UserRules};
use crate::scanner::anchors::AuthorityAnchorSet;
use crate::scanner::shortcut_pe::ResolvedShortcut;

/// 对全部应用和文件单元执行完整的功能分类、文件归属与占用汇总（兼容入口）
pub fn classify_and_attribute(
    apps: &mut [AppRecord],
    file_units: &mut [FileUnit],
    shortcuts: &[ResolvedShortcut],
    rules: &UserRules,
) {
    classify_and_attribute_with_anchors(
        apps,
        file_units,
        shortcuts,
        &AuthorityAnchorSet::default(),
        rules,
    );
}

/// 携带自上而下权威锚点库与后缀默认打开方式表的完整分类归属入口（同步消除 F-02 重名 0 B 重复子单元）
pub fn classify_and_attribute_with_anchors(
    apps: &mut [AppRecord],
    file_units: &mut [FileUnit],
    shortcuts: &[ResolvedShortcut],
    anchors: &AuthorityAnchorSet,
    rules: &UserRules,
) {
    // 1. 先计算每个应用的功能分类，并重置历史归属聚合字段（支持修改规则后原地重算）
    for app in apps.iter_mut() {
        let (category, overridden, reason) = classify_app_function(app, rules);
        app.function_category = category;
        app.function_overridden = overridden;
        app.function_reason = reason;
        app.attributed_bytes = 0;
        app.attributed_file_count = 0;
        app.attributed_unit_ids.clear();
        app.role_bytes.clear();
    }

    let app_index_by_id: HashMap<String, usize> = apps
        .iter()
        .enumerate()
        .map(|(idx, app)| (app.id.clone(), idx))
        .collect();
    let shortcut_targets = build_shortcut_target_map(shortcuts);

    // 2. 为每个文件单元判定“属于哪个应用”或“属于哪个非应用分类”
    let mut seen_unit_paths: HashSet<String> = HashSet::with_capacity(file_units.len());
    for unit in file_units.iter_mut() {
        let norm_key = normalize_path_key(&unit.path);
        let is_duplicate_path = !seen_unit_paths.insert(norm_key);

        if !is_duplicate_path
            && let Some(attributed) =
                attribute_unit_to_app(unit, apps, &app_index_by_id, &shortcut_targets, rules)
        {
            unit.ownership = attributed;
        } else {
            unit.ownership = classify_non_app_unit_with_associations(
                unit,
                rules,
                &anchors.file_associations,
            );
        }
    }

    // 3. 汇总应用归属清单，并消除 F-02 同应用下 0 B 空壳开始菜单同名重复展示
    // 先记录每个应用已拥有的非空主目录名称，便于过滤同名 0 B 空目录壳
    let mut non_empty_unit_names_by_app: HashMap<String, HashSet<String>> = HashMap::new();
    for unit in file_units.iter() {
        if let FileOwnership::Attributed { ref app_id, .. } = unit.ownership
            && (unit.size_bytes > 0 || unit.file_count > 0)
        {
            non_empty_unit_names_by_app
                .entry(app_id.clone())
                .or_default()
                .insert(unit.name.to_ascii_lowercase());
        }
    }

    let mut seen_ids_per_app: HashMap<String, HashSet<String>> = HashMap::new();
    for unit in file_units.iter_mut() {
        if let FileOwnership::Attributed {
            ref app_id,
            role,
            ref mut evidence,
            ..
        } = unit.ownership
        {
            let is_empty_twin_shell = unit.is_dir
                && unit.size_bytes == 0
                && unit.file_count == 0
                && !unit.has_access_denied
                && matches!(
                    unit.root_kind,
                    ScanRootKind::StartMenu | ScanRootKind::ProgramData | ScanRootKind::AppDataLocal
                )
                && non_empty_unit_names_by_app
                    .get(app_id)
                    .is_some_and(|names| names.contains(&unit.name.to_ascii_lowercase()));

            if is_empty_twin_shell {
                // 不把 0 B 同名空壳目录混入应用归属列表，消除“两条同名冒险岛online”困惑（F-02）；
                // 同时绝不将其改判为 OrphanedAppResidue，避免把已安装应用或系统组件的空辅助目录误报成待清理残留
                let lower = unit.name.to_ascii_lowercase();
                let dedup_category = if crate::catalog::KNOWN_SYSTEM_DIR_NAMES.contains(&lower.as_str()) {
                    crate::model::NonAppCategory::SystemAndRuntimes
                } else {
                    crate::model::NonAppCategory::Uncategorized
                };
                unit.ownership = FileOwnership::NonApp {
                    category: dedup_category,
                    confidence: 70,
                    reason: format!(
                        "位于 {} 的 0 B 空同名辅助目录（已从所属应用归属列表去重）",
                        unit.root_label
                    ),
                    associated_app: None,
                };
                continue;
            }

            // 在证据文本中补充来源位置，方便一眼区分「开始菜单快捷方式目录」与「主程序目录」
            if unit.root_kind == ScanRootKind::StartMenu && !evidence.contains("开始菜单") {
                evidence.push_str("（开始菜单快捷方式目录）");
            }

            if let Some(&idx) = app_index_by_id.get(app_id) {
                let id_set = seen_ids_per_app.entry(app_id.clone()).or_default();
                if id_set.insert(unit.id.clone()) {
                    let app = &mut apps[idx];
                    app.attributed_bytes = app.attributed_bytes.saturating_add(unit.size_bytes);
                    app.attributed_file_count =
                        app.attributed_file_count.saturating_add(unit.file_count);
                    app.attributed_unit_ids.push(unit.id.clone());
                    *app.role_bytes.entry(role).or_insert(0) += unit.size_bytes;
                }
            }
        }
    }
}
