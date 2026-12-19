//! 分类与归属总入口：先按功能给所有应用分类，再将全部文件单元归属到应用或非应用类别，并汇总统计。

pub mod attribution;
pub mod boundary;
pub mod convergence;
pub mod fingerprint;
pub mod function_classifier;
pub mod non_app;

use std::collections::HashMap;

use crate::classifier::attribution::{attribute_unit_to_app, build_shortcut_target_map};
use crate::classifier::function_classifier::classify_app_function;
use crate::classifier::non_app::classify_non_app_unit;
use crate::model::{AppRecord, FileOwnership, FileUnit, UserRules};
use crate::scanner::shortcut_pe::ResolvedShortcut;

/// 对全部应用和文件单元执行完整的功能分类、文件归属与占用汇总
pub fn classify_and_attribute(
    apps: &mut [AppRecord],
    file_units: &mut [FileUnit],
    shortcuts: &[ResolvedShortcut],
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
    for unit in file_units.iter_mut() {
        if let Some(attributed) =
            attribute_unit_to_app(unit, apps, &app_index_by_id, &shortcut_targets, rules)
        {
            if let FileOwnership::Attributed {
                ref app_id, role, ..
            } = attributed
                && let Some(&idx) = app_index_by_id.get(app_id)
            {
                let app = &mut apps[idx];
                app.attributed_bytes = app.attributed_bytes.saturating_add(unit.size_bytes);
                app.attributed_file_count =
                    app.attributed_file_count.saturating_add(unit.file_count);
                app.attributed_unit_ids.push(unit.id.clone());
                *app.role_bytes.entry(role).or_insert(0) += unit.size_bytes;
            }
            unit.ownership = attributed;
        } else {
            unit.ownership = classify_non_app_unit(unit, rules);
        }
    }
}
