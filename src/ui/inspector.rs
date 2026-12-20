//! 右侧详情检视面板：展示应用全部归属文件/功能改判，或文件单元归属证据、最大文件样本与手动改归属操作。

use gpui::{AnyElement, Context, div, prelude::*, px, rgb};

use crate::classifier::bloat::build_app_optimization_advice;
use crate::classifier::convergence::{AttributionDecision, VolumeAttributionGraph};
use crate::format::{
    format_bytes, format_count, format_timestamp, normalize_path_key, tokenize_identifier,
};
use crate::fs_tree::{NodeId, list_local_fixed_drives};
use crate::model::{
    AppRecord, FileOwnership, FileUnit, FunctionCategory, NonAppCategory, ScanReport, UserRules,
};
use crate::ui::app_view::WinAtlasApp;
use crate::ui::{SelectedTarget, badge_pill, color_alpha, color_dot, micro_bar, theme};

pub fn render_inspector(
    report: Option<&ScanReport>,
    selected_target: Option<&SelectedTarget>,
    rules: &UserRules,
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    let Some(report) = report else {
        return empty_inspector("正在等待首次扫描完成...", "扫描完成后点击左侧任意应用或文件单元，即可在此查看归属证据并调整分类。");
    };

    let Some(target) = selected_target else {
        return empty_inspector(
            "选择任意应用或文件查看详情",
            "• 点击应用：查看其主程序、用户数据、缓存、安装包分布，并可一键调整功能分类。\n• 点击非应用文件或目录：查看判定依据、内部大文件样本，并可手动归属到已有应用或切换非应用分类。",
        );
    };

    match target {
        SelectedTarget::App(app_id) => {
            if let Some(app) = report.app_by_id(app_id) {
                render_app_inspector(app, report, cx)
            } else {
                empty_inspector("未找到对应应用", "请重新选择列表中的应用条目。")
            }
        }
        SelectedTarget::FileUnit(unit_id) => {
            if let Some(unit) = report.unit_by_id(unit_id) {
                render_unit_inspector(unit, report, rules, cx)
            } else {
                empty_inspector("未找到对应文件单元", "请重新选择列表中的文件或目录单元。")
            }
        }
        SelectedTarget::TreeNode {
            volume_idx,
            node_id,
        } => {
            if let Some(vg) = report.volume_graphs.get(*volume_idx) {
                render_tree_node_inspector(vg, *node_id, report, rules, cx)
            } else {
                empty_inspector("未找到对应目录树节点", "请先勾选盘符或在左侧目录树重新选择。")
            }
        }
    }
}

fn empty_inspector(title: &str, body: &str) -> AnyElement {
    div()
        .w(px(380.0))
        .flex_none()
        .h_full()
        .bg(rgb(theme::BG_SIDEBAR))
        .border_l_1()
        .border_color(rgb(theme::BORDER_SUBTLE))
        .p(px(20.0))
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(10.0))
        .child(
            div()
                .text_size(px(14.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(theme::TEXT_PRIMARY))
                .child(title.to_string()),
        )
        .child(
            div()
                .text_size(px(12.0))
                .line_height(px(19.0))
                .text_color(rgb(theme::TEXT_MUTED))
                .child(body.to_string()),
        )
        .into_any_element()
}

fn render_app_inspector(
    app: &AppRecord,
    report: &ScanReport,
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    let app_id_for_reset = app.id.clone();
    let open_path = app
        .install_location
        .clone()
        .or_else(|| app.executable_path.clone());
    let launch_exe = app.executable_path.clone();

    let owned_units: Vec<&FileUnit> = app
        .attributed_unit_ids
        .iter()
        .filter_map(|uid| report.unit_by_id(uid))
        .collect();

    let max_role_bytes = app.role_bytes.values().copied().max().unwrap_or(1).max(1);

    let mut content = div()
        .w_full()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(14.0));

    // 标题与基础元信息
    content = content.child(
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(color_dot(app.function_category.accent_hex(), 10.0))
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(theme::TEXT_PRIMARY))
                            .child(app.name.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.0))
                    .child(badge_pill(
                        app.function_category.label(),
                        app.function_category.accent_hex(),
                    ))
                    .child(badge_pill(app.install_source.label(), 0x64748B))
                    .when_some(app.version.clone(), |el, v| {
                        el.child(badge_pill(format!("v{v}"), 0x475569))
                    })
                    .when(app.function_overridden, |el| {
                        el.child(badge_pill("用户手动分类", theme::ACCENT_EMERALD))
                    })
                    .when(
                        app.attributed_bytes == 0
                            && app
                                .install_location
                                .as_deref()
                                .is_some_and(|loc| !std::path::Path::new(loc).exists()),
                        |el| {
                            el.child(badge_pill(
                                "安装目录已失效（残留卸载项）",
                                theme::ACCENT_ROSE,
                            ))
                        },
                    ),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgb(theme::TEXT_SECONDARY))
                    .child(format!(
                        "发行商：{} · 分类依据：{}",
                        app.publisher.as_deref().unwrap_or("未知"),
                        app.function_reason
                    )),
            )
            .when_some(app.install_location.clone(), |el, loc| {
                el.child(
                    div()
                        .font_family(theme::FONT_MONO)
                        .text_size(px(10.5))
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child(loc),
                )
            }),
    );

    // 快捷操作按钮条
    content = content.child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .when_some(open_path.clone(), |el, path| {
                el.child(
                    div()
                        .id("insp-open-app-dir")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::ACCENT_COBALT))
                        .hover(|s| s.opacity(0.9))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(rgb(theme::TEXT_ON_PRIMARY))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.reveal_path(&path, cx);
                        }))
                        .child("打开安装目录"),
                )
            })
            .when_some(open_path, |el, path| {
                el.child(
                    div()
                        .id("insp-locate-in-tree")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_CARD))
                        .border_1()
                        .border_color(rgb(theme::BORDER_STRONG))
                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(rgb(theme::ACCENT_CERULEAN))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.locate_path_in_disk_tree(&path, cx);
                        }))
                        .child("目录树定位"),
                )
            })
            .when_some(launch_exe, |el, exe| {
                el.child(
                    div()
                        .id("insp-launch-app")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_CARD))
                        .border_1()
                        .border_color(rgb(theme::BORDER_STRONG))
                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.launch_app_exe(&exe, cx);
                        }))
                        .child("启动程序"),
                )
            })
            .when(app.function_overridden, |el| {
                el.child(
                    div()
                        .id("insp-reset-func")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_CARD))
                        .border_1()
                        .border_color(rgb(theme::BORDER_SUBTLE))
                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(rgb(theme::TEXT_SECONDARY))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.clear_app_function_override(&app_id_for_reset, cx);
                        }))
                        .child("恢复自动分类"),
                )
            }),
    );

    // 占用总览卡片
    content = content.child(
        div()
            .p(px(12.0))
            .rounded(px(7.0))
            .bg(rgb(theme::BG_PANEL))
            .border_1()
            .border_color(rgb(theme::BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(theme::TEXT_SECONDARY))
                            .child("归属磁盘占用"),
                    )
                    .child(
                        div()
                            .font_family(theme::FONT_MONO)
                            .text_size(px(15.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(theme::TEXT_PRIMARY))
                            .child(format_bytes(app.display_bytes())),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child(format!(
                        "共关联 {} 个目录/文件单元 · {} 个文件{}",
                        app.attributed_unit_ids.len(),
                        format_count(app.attributed_file_count),
                        app.estimated_registry_bytes
                            .map(|b| format!(" · 注册表估算 {}", format_bytes(b)))
                            .unwrap_or_default()
                    )),
            )
            .children(app.role_bytes.iter().map(|(&role, &bytes)| {
                let ratio = bytes as f32 / max_role_bytes as f32;
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .pt(px(2.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(color_dot(role.accent_hex(), 6.5))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgb(theme::TEXT_SECONDARY))
                                    .child(role.label()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(micro_bar(ratio, role.accent_hex(), 72.0))
                            .child(
                                div()
                                    .w(px(68.0))
                                    .text_right()
                                    .font_family(theme::FONT_MONO)
                                    .text_size(px(11.0))
                                    .text_color(rgb(theme::TEXT_PRIMARY))
                                    .child(format_bytes(bytes)),
                            ),
                    )
            })),
    );

    // 只读卸载命令、应用内清理与跨盘空间优化建议卡片（7.4.2）
    let advice = build_app_optimization_advice(app, &list_local_fixed_drives());
    let mut advice_card = div()
        .p(px(12.0))
        .rounded(px(7.0))
        .bg(rgb(theme::BG_PANEL))
        .border_1()
        .border_color(rgb(theme::BORDER_SUBTLE))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(theme::TEXT_PRIMARY))
                .child("卸载与应用内瘦身建议（只读参考）"),
        )
        .child(
            div()
                .text_size(px(11.0))
                .line_height(px(17.0))
                .text_color(rgb(theme::TEXT_SECONDARY))
                .child(advice.uninstall_command_suggestion),
        );
    if let Some(winget_cmd) = advice.winget_alternative {
        advice_card = advice_card.child(
            div()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .bg(rgb(theme::BG_CARD))
                .font_family(theme::FONT_MONO)
                .text_size(px(10.5))
                .text_color(rgb(theme::TEXT_SECONDARY))
                .child(format!("Winget 参考：{winget_cmd}")),
        );
    }
    if let Some(cleanup_tip) = advice.in_app_cleanup_guide {
        advice_card = advice_card.child(
            div()
                .text_size(px(11.0))
                .line_height(px(17.0))
                .text_color(rgb(theme::ACCENT_AMBER))
                .child(format!("应用内清理：{cleanup_tip}")),
        );
    }
    if let Some(mig_tip) = advice.cross_drive_migration_advice {
        advice_card = advice_card.child(
            div()
                .text_size(px(11.0))
                .line_height(px(17.0))
                .text_color(rgb(theme::ACCENT_CERULEAN))
                .child(format!("跨盘搬家：{mig_tip}")),
        );
    }
    content = content.child(advice_card);

    // 调整功能分类（12 类一键切换）
    content = content.child(
        div()
            .p(px(12.0))
            .rounded(px(7.0))
            .bg(rgb(theme::BG_PANEL))
            .border_1()
            .border_color(rgb(theme::BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::TEXT_PRIMARY))
                    .child("调整功能分类（点击立即生效并写入规则）"),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(FunctionCategory::ALL.iter().enumerate().map(|(idx, &cat)| {
                        let active = app.function_category == cat;
                        let app_id_clone = app.id.clone();
                        div()
                            .id(("reassign-func", idx))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .cursor_pointer()
                            .bg(if active {
                                color_alpha(cat.accent_hex(), 0x35)
                            } else {
                                rgb(theme::BG_CARD).into()
                            })
                            .border_1()
                            .border_color(if active {
                                rgb(cat.accent_hex())
                            } else {
                                rgb(theme::BORDER_SUBTLE)
                            })
                            .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                            .text_size(px(11.0))
                            .text_color(if active {
                                rgb(theme::TEXT_PRIMARY)
                            } else {
                                rgb(theme::TEXT_SECONDARY)
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.override_app_function(&app_id_clone, cat, cx);
                            }))
                            .child(cat.short_label())
                    })),
            ),
    );

    // 归属于此应用的全部磁盘目录与文件单元
    content = content.child(
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::TEXT_PRIMARY))
                    .child(format!("归属于本应用的目录与文件 ({})", owned_units.len())),
            )
            .when(owned_units.is_empty(), |el| {
                el.child(
                    div()
                        .p(px(10.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_PANEL))
                        .text_size(px(11.5))
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child("暂未在已启用扫描根中匹配到该应用的独立目录（可能位于未添加的盘符，可在“Git 快照与范围”中添加自定义扫描目录）。"),
                )
            })
            .children(owned_units.into_iter().enumerate().map(|(idx, unit)| {
                let unit_id = unit.id.clone();
                let unit_path = unit.path.clone();
                let (role_label, role_hex, confidence, evidence) = match &unit.ownership {
                    FileOwnership::Attributed {
                        role,
                        confidence,
                        evidence,
                        ..
                    } => (role.label(), role.accent_hex(), *confidence, evidence.clone()),
                    FileOwnership::NonApp { .. } => ("未归属", 0x64748B, 0, String::new()),
                };
                div()
                    .id(("insp-owned-unit", idx))
                    .p(px(9.0))
                    .rounded(px(6.0))
                    .bg(rgb(theme::BG_CARD))
                    .border_1()
                    .border_color(rgb(theme::BORDER_SUBTLE))
                    .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_target(SelectedTarget::FileUnit(unit_id.clone()), cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .min_w_0()
                                    .flex_1()
                                    .child(badge_pill(role_label, role_hex))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(rgb(theme::TEXT_PRIMARY))
                                            .truncate()
                                            .child(unit.name.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .font_family(theme::FONT_MONO)
                                    .text_size(px(11.5))
                                    .text_color(rgb(theme::TEXT_PRIMARY))
                                    .child(format_bytes(unit.size_bytes)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(rgb(theme::TEXT_MUTED))
                                    .truncate()
                                    .child(format!("{confidence}% · {evidence}")),
                            )
                            .child(
                                div()
                                    .id(("insp-locate-owned", idx))
                                    .flex_none()
                                    .text_size(px(10.5))
                                    .text_color(rgb(theme::ACCENT_CERULEAN))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.reveal_path(&unit_path, cx);
                                    }))
                                    .child("定位"),
                            ),
                    )
            })),
    );

    div()
        .id("inspector-app-scroll")
        .w(px(380.0))
        .flex_none()
        .h_full()
        .bg(rgb(theme::BG_SIDEBAR))
        .border_l_1()
        .border_color(rgb(theme::BORDER_SUBTLE))
        .overflow_y_scroll()
        .child(content)
        .into_any_element()
}

fn render_unit_inspector(
    unit: &FileUnit,
    report: &ScanReport,
    rules: &UserRules,
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    let unit_key = normalize_path_key(&unit.path);
    let has_manual_override = rules.path_app_overrides.contains_key(&unit_key)
        || rules.path_non_app_overrides.contains_key(&unit_key);
    let path_for_reveal = unit.path.clone();
    let path_for_clear = unit.path.clone();

    let (accent_hex, owner_title, owner_desc, owner_hint, linked_app_id) = match &unit.ownership {
        FileOwnership::Attributed {
            app_id,
            app_name,
            function_category,
            role,
            confidence,
            source,
            evidence,
        } => (
            function_category.accent_hex(),
            format!("已归属应用：{} ({})", app_name, role.label()),
            format!(
                "功能领域：{} · 置信度 {}% · 来源：{}",
                function_category.label(),
                confidence,
                source.label()
            ),
            evidence.clone(),
            Some(app_id.clone()),
        ),
        FileOwnership::NonApp {
            category,
            confidence,
            reason,
            associated_app,
        } => (
            category.accent_hex(),
            format!("非应用分类：{}", category.label()),
            match associated_app {
                Some(open_app) => format!("置信度 {}% · {} · 常用打开：{}", confidence, reason, open_app),
                None => format!("置信度 {}% · {}", confidence, reason),
            },
            category.cleanability_hint().to_string(),
            None,
        ),
    };

    // 为“手动归属到已有应用”挑选最相关的候选应用（先按词重合度，再补足空间最大的常用应用）
    let candidate_apps = pick_candidate_apps_for_unit(unit, &report.apps);

    let mut content = div()
        .w_full()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(13.0));

    // 标题与路径信息
    content = content.child(
        div()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(color_dot(accent_hex, 10.0))
                    .child(
                        div()
                            .text_size(px(15.5))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(theme::TEXT_PRIMARY))
                            .child(unit.name.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(5.0))
                    .child(badge_pill(
                        if unit.is_dir { "目录单元" } else { "独立文件" },
                        0x64748B,
                    ))
                    .child(badge_pill(unit.root_label.clone(), 0x475569))
                    .when(unit.git_info.is_some(), |el| {
                        el.child(badge_pill("Git 仓库", theme::ACCENT_EMERALD))
                    })
                    .when(has_manual_override, |el| {
                        el.child(badge_pill("手动规则", theme::ACCENT_EMERALD))
                    }),
            )
            .child(
                div()
                    .font_family(theme::FONT_MONO)
                    .text_size(px(10.5))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child(unit.path.clone()),
            )
            .child(
                div()
                    .font_family(theme::FONT_MONO)
                    .text_size(px(11.5))
                    .text_color(rgb(theme::TEXT_SECONDARY))
                    .child(format!(
                        "{} · {} 文件 · {} 子目录 · 更新于 {}",
                        format_bytes(unit.size_bytes),
                        format_count(unit.file_count),
                        format_count(unit.dir_count),
                        format_timestamp(unit.modified_timestamp)
                    )),
            ),
    );

    // 快捷动作按钮
    content = content.child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .child(
                div()
                    .id("insp-reveal-unit")
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(rgb(theme::ACCENT_COBALT))
                    .hover(|s| s.opacity(0.9))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(rgb(theme::TEXT_ON_PRIMARY))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.reveal_path(&path_for_reveal, cx);
                    }))
                    .child("在资源管理器中定位"),
            )
            .child({
                let path_for_tree = unit.path.clone();
                div()
                    .id("insp-locate-unit-tree")
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(rgb(theme::BG_CARD))
                    .border_1()
                    .border_color(rgb(theme::BORDER_STRONG))
                    .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(rgb(theme::ACCENT_CERULEAN))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.locate_path_in_disk_tree(&path_for_tree, cx);
                    }))
                    .child("目录树定位")
            })
            .when_some(linked_app_id, |el, app_id| {
                el.child(
                    div()
                        .id("insp-goto-owner-app")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_CARD))
                        .border_1()
                        .border_color(rgb(theme::BORDER_STRONG))
                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_target(SelectedTarget::App(app_id.clone()), cx);
                        }))
                        .child("查看所属应用"),
                )
            })
            .when(has_manual_override, |el| {
                el.child(
                    div()
                        .id("insp-clear-path-override")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_CARD))
                        .border_1()
                        .border_color(rgb(theme::BORDER_SUBTLE))
                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(rgb(theme::TEXT_SECONDARY))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.clear_path_override(&path_for_clear, cx);
                        }))
                        .child("恢复自动判定"),
                )
            }),
    );

    // 归属/分类依据卡片
    content = content.child(
        div()
            .p(px(12.0))
            .rounded(px(7.0))
            .bg(rgb(theme::BG_PANEL))
            .border_1()
            .border_color(color_alpha(accent_hex, 0x66))
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::TEXT_PRIMARY))
                    .child(owner_title),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgb(theme::TEXT_SECONDARY))
                    .child(owner_desc),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgb(accent_hex))
                    .child(owner_hint),
            )
            .when_some(unit.pe_product_name.clone(), |el, prod| {
                el.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child(format!(
                            "PE 元数据：产品「{prod}」 · 厂商「{}」",
                            unit.pe_company_name.as_deref().unwrap_or("未知")
                        )),
                )
            })
            .when_some(unit.git_info.clone(), |el, git| {
                el.child(
                    div()
                        .pt(px(4.0))
                        .border_t_1()
                        .border_color(rgb(theme::BORDER_SUBTLE))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .font_family(theme::FONT_MONO)
                                .text_size(px(11.0))
                                .text_color(rgb(theme::ACCENT_EMERALD))
                                .child(format!("Git 分支：{}", git.branch)),
                        )
                        .when_some(git.remote_url, |g, url| {
                            g.child(
                                div()
                                    .font_family(theme::FONT_MONO)
                                    .text_size(px(10.5))
                                    .text_color(rgb(theme::TEXT_MUTED))
                                    .child(format!("Origin: {url}")),
                            )
                        })
                        .when_some(git.last_commit_summary, |g, msg| {
                            g.child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(rgb(theme::TEXT_SECONDARY))
                                    .child(format!("最近提交：{msg}")),
                            )
                        }),
                )
            }),
    );

    // 改为任意非应用分类
    let current_non_app = unit.non_app_category();
    content = content.child(
        div()
            .p(px(12.0))
            .rounded(px(7.0))
            .bg(rgb(theme::BG_PANEL))
            .border_1()
            .border_color(rgb(theme::BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap(px(7.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::TEXT_PRIMARY))
                    .child("改为非应用分类（自动保存规则）"),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(NonAppCategory::ALL.iter().enumerate().map(|(idx, &cat)| {
                        let active = current_non_app == Some(cat);
                        let path_clone = unit.path.clone();
                        div()
                            .id(("assign-nonapp", idx))
                            .px(px(7.5))
                            .py(px(3.5))
                            .rounded(px(5.0))
                            .cursor_pointer()
                            .bg(if active {
                                color_alpha(cat.accent_hex(), 0x35)
                            } else {
                                rgb(theme::BG_CARD).into()
                            })
                            .border_1()
                            .border_color(if active {
                                rgb(cat.accent_hex())
                            } else {
                                rgb(theme::BORDER_SUBTLE)
                            })
                            .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                            .text_size(px(11.0))
                            .text_color(if active {
                                rgb(theme::TEXT_PRIMARY)
                            } else {
                                rgb(theme::TEXT_SECONDARY)
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.override_path_non_app(&path_clone, cat, cx);
                            }))
                            .child(cat.short_label())
                    })),
            ),
    );

    // 手动归属到已有应用
    if !candidate_apps.is_empty() {
        let current_app_id = unit.attributed_app_id().map(str::to_string);
        content = content.child(
            div()
                .p(px(12.0))
                .rounded(px(7.0))
                .bg(rgb(theme::BG_PANEL))
                .border_1()
                .border_color(rgb(theme::BORDER_SUBTLE))
                .flex()
                .flex_col()
                .gap(px(7.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .child("手动归属到指定应用"),
                )
                .child(div().flex().flex_wrap().gap(px(5.0)).children(
                    candidate_apps.into_iter().enumerate().map(|(idx, app)| {
                        let active = current_app_id.as_deref() == Some(app.id.as_str());
                        let path_clone = unit.path.clone();
                        let app_id_clone = app.id.clone();
                        div()
                            .id(("assign-to-app", idx))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .cursor_pointer()
                            .bg(if active {
                                rgb(theme::BG_CARD_ACTIVE)
                            } else {
                                rgb(theme::BG_CARD)
                            })
                            .border_1()
                            .border_color(if active {
                                rgb(theme::ACCENT_CERULEAN)
                            } else {
                                rgb(theme::BORDER_SUBTLE)
                            })
                            .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                            .text_size(px(11.0))
                            .text_color(rgb(theme::TEXT_PRIMARY))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.override_path_app(&path_clone, &app_id_clone, cx);
                            }))
                            .child(app.name.clone())
                    }),
                )),
        );
    }

    // 扩展名分布与体积最大的代表文件样本
    if !unit.extension_counts.is_empty() || !unit.top_files.is_empty() {
        content = content.child(
            div()
                .p(px(12.0))
                .rounded(px(7.0))
                .bg(rgb(theme::BG_PANEL))
                .border_1()
                .border_color(rgb(theme::BORDER_SUBTLE))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .child("内部文件构成与最大文件样本"),
                )
                .when(!unit.extension_counts.is_empty(), |el| {
                    el.child(div().flex().flex_wrap().gap(px(5.0)).children(
                        unit.extension_counts.iter().map(|(ext, cnt)| {
                            badge_pill(format!(".{ext} ({cnt})"), theme::ACCENT_CERULEAN)
                        }),
                    ))
                })
                .children(unit.top_files.iter().map(|sample| {
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .py(px(2.0))
                        .child(
                            div()
                                .font_family(theme::FONT_MONO)
                                .text_size(px(10.5))
                                .text_color(rgb(theme::TEXT_SECONDARY))
                                .truncate()
                                .child(sample.relative_path.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_family(theme::FONT_MONO)
                                .text_size(px(10.5))
                                .text_color(rgb(theme::TEXT_PRIMARY))
                                .child(format_bytes(sample.size_bytes)),
                        )
                })),
        );
    }

    div()
        .id("inspector-unit-scroll")
        .w(px(380.0))
        .flex_none()
        .h_full()
        .bg(rgb(theme::BG_SIDEBAR))
        .border_l_1()
        .border_color(rgb(theme::BORDER_SUBTLE))
        .overflow_y_scroll()
        .child(content)
        .into_any_element()
}

fn render_tree_node_inspector(
    graph: &VolumeAttributionGraph,
    node_id: NodeId,
    report: &ScanReport,
    rules: &UserRules,
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    let Some(node) = graph.tree.node(node_id) else {
        return empty_inspector("节点不存在", "请重新选择目录树节点。");
    };
    let name = graph.tree.node_name(node_id).to_string();
    let full_path = graph.tree.full_path(node_id);
    let norm_path = normalize_path_key(&full_path);
    let is_dir = node.is_dir();
    let is_container_marked = rules
        .container_directories
        .iter()
        .any(|p| normalize_path_key(p) == norm_path);
    let has_path_override = rules.path_app_overrides.contains_key(&norm_path)
        || rules.path_non_app_overrides.contains_key(&norm_path);

    let dec = graph.decision_of(node_id);
    let (badge_hex, owner_title, jump_app_id) = match dec {
        Some(AttributionDecision::Attributed {
            app_id,
            app_name,
            function_category,
            role,
            ..
        }) => (
            function_category.accent_hex(),
            format!("{app_name} · {}", role.label()),
            Some(app_id.clone()),
        ),
        Some(AttributionDecision::NonApp { category, .. }) => (
            category.accent_hex(),
            format!("非应用 · {}", category.label()),
            None,
        ),
        Some(AttributionDecision::AccessDenied { .. }) => {
            (0x78716C, "系统无权限保护区".to_string(), None)
        }
        Some(AttributionDecision::RecycleBin { .. }) => {
            (0xD97706, "系统回收站".to_string(), None)
        }
        None => (0x78716C, "未判定".to_string(), None),
    };

    let evidence_chain = graph.explain_node_chain(node_id);
    let candidate_apps = pick_candidate_apps_for_name(&name, &report.apps);

    let path_for_reveal = full_path.clone();
    let path_for_tree = full_path.clone();
    let path_for_container = full_path.clone();
    let path_for_reset = full_path.clone();

    let mut content = div()
        .w_full()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0));

    // 标题与状态徽章
    content = content.child(
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(color_dot(badge_hex, 10.0))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(theme::TEXT_PRIMARY))
                            .truncate()
                            .child(name),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(5.0))
                    .child(badge_pill(owner_title, badge_hex))
                    .child(badge_pill(if is_dir { "目录" } else { "单文件" }, 0x64748B))
                    .when_some(graph.boundary_of(node_id), |el, bk| {
                        el.child(badge_pill(bk.label(), theme::ACCENT_AMBER))
                    })
                    .when_some(graph.fingerprint_of(node_id), |el, fp| {
                        el.child(badge_pill(fp.label(), theme::ACCENT_CERULEAN))
                    }),
            )
            .child(
                div()
                    .font_family(theme::FONT_MONO)
                    .text_size(px(10.5))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child(full_path.clone()),
            ),
    );

    // 快捷操作：打开资源管理器、查看所属应用、标为多应用容器、恢复自动规则
    content = content.child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .child(
                div()
                    .id("insp-tree-reveal")
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(rgb(theme::ACCENT_COBALT))
                    .hover(|s| s.opacity(0.9))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .text_color(rgb(theme::TEXT_ON_PRIMARY))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.reveal_path(&path_for_reveal, cx);
                    }))
                    .child("资源管理器定位"),
            )
            .child(
                div()
                    .id("insp-tree-locate-in-tree")
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(rgb(theme::BG_CARD))
                    .border_1()
                    .border_color(rgb(theme::BORDER_STRONG))
                    .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .text_color(rgb(theme::TEXT_PRIMARY))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.locate_path_in_disk_tree(&path_for_tree, cx);
                    }))
                    .child("目录树定位"),
            )
            .when_some(jump_app_id, |el, aid| {
                el.child(
                    div()
                        .id("insp-tree-jump-app")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_CARD))
                        .border_1()
                        .border_color(rgb(theme::BORDER_STRONG))
                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(rgb(theme::ACCENT_CERULEAN))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.jump_to_app_by_id(&aid, cx);
                        }))
                        .child("查看所属应用"),
                )
            })
            .when(is_dir, |el| {
                el.child(
                    div()
                        .id("insp-tree-toggle-container")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(if is_container_marked {
                            rgb(theme::BG_CARD_ACTIVE)
                        } else {
                            rgb(theme::BG_CARD)
                        })
                        .border_1()
                        .border_color(rgb(theme::BORDER_STRONG))
                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_container_directory(&path_for_container, cx);
                        }))
                        .child(if is_container_marked {
                            "取消容器目录标记"
                        } else {
                            "标为多应用容器"
                        }),
                )
            })
            .when(has_path_override, |el| {
                el.child(
                    div()
                        .id("insp-tree-reset")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_CARD))
                        .border_1()
                        .border_color(rgb(theme::BORDER_SUBTLE))
                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(rgb(theme::TEXT_SECONDARY))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.clear_path_override(&path_for_reset, cx);
                        }))
                        .child("恢复自动归属"),
                )
            }),
    );

    // 体积与计数摘要
    content = content.child(
        div()
            .p(px(11.0))
            .rounded(px(7.0))
            .bg(rgb(theme::BG_PANEL))
            .border_1()
            .border_color(rgb(theme::BORDER_SUBTLE))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(theme::TEXT_SECONDARY))
                    .child(if is_dir {
                        format!(
                            "包含 {} 文件 · {} 子目录",
                            format_count(node.subtree_files as u64),
                            format_count(node.subtree_dirs as u64)
                        )
                    } else if node.is_hardlink_deduped() {
                        "NTFS 硬链接副本（已去重计 0 B）".to_string()
                    } else {
                        format!("最后修改：{}", format_timestamp(Some(node.modified_unix)))
                    }),
            )
            .child(
                div()
                    .font_family(theme::FONT_MONO)
                    .text_size(px(14.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(theme::TEXT_PRIMARY))
                    .child(format_bytes(node.subtree_size)),
            ),
    );

    // 完整归属证据链卡片
    content = content.child(
        div()
            .p(px(11.0))
            .rounded(px(7.0))
            .bg(rgb(theme::BG_PANEL))
            .border_1()
            .border_color(rgb(theme::BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::TEXT_PRIMARY))
                    .child("双向归属证据链"),
            )
            .children(evidence_chain.into_iter().enumerate().map(|(i, line)| {
                div()
                    .text_size(px(11.0))
                    .line_height(px(16.5))
                    .text_color(rgb(theme::TEXT_SECONDARY))
                    .child(format!("{}. {line}", i + 1))
            })),
    );

    // 一键手动归属到应用（子树自动继承）
    if !candidate_apps.is_empty() {
        let path_base = full_path.clone();
        content = content.child(
            div()
                .p(px(11.0))
                .rounded(px(7.0))
                .bg(rgb(theme::BG_PANEL))
                .border_1()
                .border_color(rgb(theme::BORDER_SUBTLE))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .child("手动归属到指定应用（整棵子树生效）"),
                )
                .child(div().flex().flex_wrap().gap(px(5.0)).children(
                    candidate_apps.into_iter().enumerate().map(|(i, app)| {
                        let p = path_base.clone();
                        let aid = app.id.clone();
                        let label: String = if app.name.chars().count() > 14 {
                            format!("{}…", app.name.chars().take(13).collect::<String>())
                        } else {
                            app.name.clone()
                        };
                        div()
                            .id(("tree-assign-app", i))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .bg(rgb(theme::BG_CARD))
                            .border_1()
                            .border_color(rgb(theme::BORDER_SUBTLE))
                            .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(rgb(theme::TEXT_PRIMARY))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.override_path_app(&p, &aid, cx);
                            }))
                            .child(label)
                    }),
                )),
        );
    }

    // 一键改为非应用分类（子树自动继承）
    {
        let path_base = full_path.clone();
        content = content.child(
            div()
                .p(px(11.0))
                .rounded(px(7.0))
                .bg(rgb(theme::BG_PANEL))
                .border_1()
                .border_color(rgb(theme::BORDER_SUBTLE))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .child("改为非应用分类（整棵子树生效）"),
                )
                .child(div().flex().flex_wrap().gap(px(5.0)).children(
                    NonAppCategory::ALL.iter().enumerate().map(|(i, &cat)| {
                        let p = path_base.clone();
                        div()
                            .id(("tree-assign-nonapp", i))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .bg(rgb(theme::BG_CARD))
                            .border_1()
                            .border_color(rgb(theme::BORDER_SUBTLE))
                            .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(rgb(theme::TEXT_SECONDARY))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.override_path_non_app(&p, cat, cx);
                            }))
                            .child(cat.short_label())
                    }),
                )),
        );
    }

    div()
        .id("inspector-tree-scroll")
        .w(px(380.0))
        .flex_none()
        .h_full()
        .bg(rgb(theme::BG_SIDEBAR))
        .border_l_1()
        .border_color(rgb(theme::BORDER_SUBTLE))
        .overflow_y_scroll()
        .child(content)
        .into_any_element()
}

fn pick_candidate_apps_for_name<'a>(name: &str, apps: &'a [AppRecord]) -> Vec<&'a AppRecord> {
    let unit_tokens = tokenize_identifier(name);
    let mut scored: Vec<(usize, u64, &'a AppRecord)> = apps
        .iter()
        .map(|app| {
            let mut overlap = 0usize;
            for tok in &unit_tokens {
                if tok.len() >= 2
                    && app
                        .identity_tokens
                        .iter()
                        .any(|t| t.contains(tok) || tok.contains(t))
                {
                    overlap += 1;
                }
            }
            (overlap, app.display_bytes(), app)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    scored.into_iter().take(8).map(|(_, _, app)| app).collect()
}

fn pick_candidate_apps_for_unit<'a>(unit: &FileUnit, apps: &'a [AppRecord]) -> Vec<&'a AppRecord> {
    let unit_tokens = tokenize_identifier(&unit.name);
    let mut scored: Vec<(usize, u64, &'a AppRecord)> = apps
        .iter()
        .map(|app| {
            let mut overlap = 0usize;
            for tok in &unit_tokens {
                if tok.len() >= 2 && app.identity_tokens.iter().any(|t| t.contains(tok) || tok.contains(t)) {
                    overlap += 1;
                }
            }
            (overlap, app.display_bytes(), app)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    scored.into_iter().take(10).map(|(_, _, app)| app).collect()
}
