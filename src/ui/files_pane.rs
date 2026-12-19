//! 全部文件归属表视图：统一检索所有已扫描磁盘单元，一目了然看到每个文件/目录属于哪个应用或哪个非应用分类。

use gpui::{AnyElement, Context, div, prelude::*, px, rgb, uniform_list};

use crate::classifier::convergence::{SingleFileSearchHit, search_all_volumes};
use crate::format::{format_bytes, format_count, truncate_middle};
use crate::model::{FileOwnership, ScanReport};
use crate::ui::app_view::{FileSortMode, OwnershipFilter, WinAtlasApp};
use crate::ui::non_app_pane::sort_file_unit_indices;
use crate::ui::{SelectedTarget, badge_pill, color_dot, theme};

pub fn render_files_pane(
    report: &ScanReport,
    ownership_filter: OwnershipFilter,
    sort_mode: FileSortMode,
    search_query: &str,
    selected_target: Option<&SelectedTarget>,
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    let query_lower = search_query.trim().to_ascii_lowercase();
    let mut filtered_indices: Vec<usize> = report
        .file_units
        .iter()
        .enumerate()
        .filter(|(_, unit)| {
            match ownership_filter {
                OwnershipFilter::All => {}
                OwnershipFilter::AttributedOnly => {
                    if !unit.is_attributed() {
                        return false;
                    }
                }
                OwnershipFilter::NonAppOnly => {
                    if unit.is_attributed() {
                        return false;
                    }
                }
                OwnershipFilter::GitReposOnly => {
                    if unit.git_info.is_none() {
                        return false;
                    }
                }
                OwnershipFilter::CleanupCandidatesOnly => {
                    let is_cleanup = matches!(
                        unit.ownership,
                        FileOwnership::NonApp { category, .. } if category.is_cleanup_candidate()
                    );
                    if !is_cleanup {
                        return false;
                    }
                }
            }
            if !query_lower.is_empty() {
                let owner_text = match &unit.ownership {
                    FileOwnership::Attributed {
                        app_name,
                        function_category,
                        evidence,
                        ..
                    } => format!(
                        "{} {} {}",
                        app_name.to_ascii_lowercase(),
                        function_category.label().to_ascii_lowercase(),
                        evidence.to_ascii_lowercase()
                    ),
                    FileOwnership::NonApp {
                        category, reason, ..
                    } => format!(
                        "{} {}",
                        category.label().to_ascii_lowercase(),
                        reason.to_ascii_lowercase()
                    ),
                };
                let hit = unit.name.to_ascii_lowercase().contains(&query_lower)
                    || unit.path.to_ascii_lowercase().contains(&query_lower)
                    || unit.root_label.to_ascii_lowercase().contains(&query_lower)
                    || owner_text.contains(&query_lower)
                    || unit
                        .dominant_extension
                        .as_deref()
                        .unwrap_or("")
                        .contains(&query_lower);
                if !hit {
                    return false;
                }
            }
            true
        })
        .map(|(idx, _)| idx)
        .collect();

    sort_file_unit_indices(&mut filtered_indices, report, sort_mode);

    let total_shown_bytes: u64 = filtered_indices
        .iter()
        .map(|&idx| report.file_units[idx].size_bytes)
        .sum();
    let selected_unit_id = match selected_target {
        Some(SelectedTarget::FileUnit(id)) => Some(id.clone()),
        _ => None,
    };
    let selected_tree_node = match selected_target {
        Some(SelectedTarget::TreeNode {
            volume_idx,
            node_id,
        }) => Some((*volume_idx, *node_id)),
        _ => None,
    };

    // 5.2.1 百万级单文件即时反查：有搜索词且已索引至少一个盘符时，同步在全盘紧凑树中检索深层单文件/目录
    let deep_file_hits: Vec<SingleFileSearchHit> =
        if !query_lower.is_empty() && !report.volume_graphs.is_empty() {
            search_all_volumes(&report.volume_graphs, search_query, 100)
        } else {
            Vec::new()
        };
    let deep_hits_count = deep_file_hits.len();

    let filter_pills: &[(OwnershipFilter, &str)] = &[
        (OwnershipFilter::All, "全部单元"),
        (OwnershipFilter::AttributedOnly, "已归属应用"),
        (OwnershipFilter::NonAppOnly, "非应用文件"),
        (OwnershipFilter::GitReposOnly, "Git 仓库"),
        (OwnershipFilter::CleanupCandidatesOnly, "清理候选"),
    ];

    let sort_options: &[(FileSortMode, &str)] = &[
        (FileSortMode::SizeDesc, "按空间"),
        (FileSortMode::FilesDesc, "按文件数"),
        (FileSortMode::NameAsc, "按名称"),
        (FileSortMode::ModifiedDesc, "按时间"),
    ];

    let item_count = filtered_indices.len();
    let deep_hits_panel = if deep_hits_count > 0 {
        let panel_h = if item_count == 0 { px(420.0) } else { px(210.0) };
        Some(
            div()
                .w_full()
                .px(px(16.0))
                .pt(px(8.0))
                .pb(px(4.0))
                .child(
                    div()
                        .w_full()
                        .rounded(px(8.0))
                        .bg(rgb(theme::BG_PANEL))
                        .border_1()
                        .border_color(rgb(theme::ACCENT_CERULEAN))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px(px(12.0))
                                .py(px(7.0))
                                .border_b_1()
                                .border_color(rgb(theme::BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(color_dot(theme::ACCENT_CERULEAN, 7.5))
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(rgb(theme::TEXT_PRIMARY))
                                                .child(format!(
                                                    "全盘单文件反查命中（{} 条，点击查看完整归属证据链）",
                                                    deep_hits_count
                                                )),
                                        ),
                                )
                                .child(badge_pill("跨卷即时反查", theme::ACCENT_CERULEAN)),
                        )
                        .child(
                            div()
                                .id("deep-single-file-hits-scroll")
                                .w_full()
                                .max_h(panel_h)
                                .overflow_y_scroll()
                                .p(px(6.0))
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .children(deep_file_hits.into_iter().enumerate().map(|(i, hit)| {
                                    let is_sel = selected_tree_node
                                        == Some((hit.volume_idx, hit.node_id));
                                    let vol_idx = hit.volume_idx;
                                    let node_id = hit.node_id;
                                    div()
                                        .id(("deep-hit-row", i))
                                        .w_full()
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(5.0))
                                        .bg(if is_sel {
                                            rgb(theme::BG_CARD_ACTIVE)
                                        } else {
                                            rgb(theme::BG_CARD)
                                        })
                                        .border_1()
                                        .border_color(if is_sel {
                                            rgb(hit.accent_hex)
                                        } else {
                                            rgb(theme::BORDER_SUBTLE)
                                        })
                                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(10.0))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.select_target(
                                                SelectedTarget::TreeNode {
                                                    volume_idx: vol_idx,
                                                    node_id,
                                                },
                                                cx,
                                            );
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .min_w_0()
                                                .flex_1()
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(6.0))
                                                        .min_w_0()
                                                        .child(color_dot(hit.accent_hex, 7.0))
                                                        .child(
                                                            div()
                                                                .text_size(px(12.5))
                                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                                .text_color(rgb(theme::TEXT_PRIMARY))
                                                                .truncate()
                                                                .child(hit.name),
                                                        )
                                                        .child(badge_pill(
                                                            if hit.is_dir { "目录" } else { "单文件" },
                                                            0x64748B,
                                                        ))
                                                        .child(badge_pill(
                                                            hit.owner_label,
                                                            hit.accent_hex,
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .font_family(theme::FONT_MONO)
                                                        .text_size(px(10.5))
                                                        .text_color(rgb(theme::TEXT_MUTED))
                                                        .truncate()
                                                        .child(truncate_middle(&hit.full_path, 74)),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .font_family(theme::FONT_MONO)
                                                .text_size(px(12.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(rgb(theme::TEXT_PRIMARY))
                                                .child(format_bytes(hit.size_bytes)),
                                        )
                                })),
                        ),
                ),
        )
    } else {
        None
    };

    let list_view = if item_count == 0 {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.0))
            .text_color(rgb(theme::TEXT_MUTED))
            .child(if deep_hits_count > 0 {
                "顶层文件单元无匹配项；已在上方列出全盘单文件反查命中结果。"
            } else {
                "当前筛选条件下没有匹配的目录或文件单元。"
            })
            .into_any_element()
    } else {
        let indices_for_list = filtered_indices.clone();
        let selected_for_list = selected_unit_id.clone();
        uniform_list(
            "all-files-uniform-list",
            item_count,
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let Some(report) = this.report.as_ref() else {
                    return Vec::new();
                };
                let mut rows = Vec::with_capacity(range.len());
                for row_ix in range {
                    let unit = &report.file_units[indices_for_list[row_ix]];
                    let is_selected = selected_for_list
                        .as_deref()
                        .is_some_and(|id| id == unit.id);
                    let unit_id_click = unit.id.clone();

                    let (dot_hex, owner_badge_label, owner_badge_hex, sub_badge, confidence) =
                        match &unit.ownership {
                            FileOwnership::Attributed {
                                app_name,
                                function_category,
                                role,
                                confidence,
                                ..
                            } => {
                                let short_app = if app_name.chars().count() > 22 {
                                    let head: String = app_name.chars().take(20).collect();
                                    format!("{head}…")
                                } else {
                                    app_name.clone()
                                };
                                (
                                    function_category.accent_hex(),
                                    format!("{short_app} · {}", role.label()),
                                    function_category.accent_hex(),
                                    function_category.short_label(),
                                    confidence,
                                )
                            }
                            FileOwnership::NonApp {
                                category,
                                confidence,
                                ..
                            } => (
                                category.accent_hex(),
                                format!("非应用 · {}", category.label()),
                                category.accent_hex(),
                                "非应用",
                                confidence,
                            ),
                        };

                    rows.push(
                        div()
                            .id(("all-unit-row", row_ix))
                            .w_full()
                            .px(px(16.0))
                            .py(px(3.0))
                            .child(
                                div()
                                    .id(("all-unit-card", row_ix))
                                    .w_full()
                                    .h(px(58.0))
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .rounded(px(6.0))
                                    .bg(if is_selected {
                                        rgb(theme::BG_CARD_ACTIVE)
                                    } else {
                                        rgb(theme::BG_CARD)
                                    })
                                    .border_1()
                                    .border_color(if is_selected {
                                        rgb(dot_hex)
                                    } else {
                                        rgb(theme::BORDER_SUBTLE)
                                    })
                                    .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(12.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_target(
                                            SelectedTarget::FileUnit(unit_id_click.clone()),
                                            cx,
                                        );
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(3.0))
                                            .min_w_0()
                                            .flex_1()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(7.0))
                                                    .min_w_0()
                                                    .child(color_dot(dot_hex, 7.5))
                                                    .child(
                                                        div()
                                                            .text_size(px(13.0))
                                                            .font_weight(gpui::FontWeight::MEDIUM)
                                                            .text_color(rgb(theme::TEXT_PRIMARY))
                                                            .truncate()
                                                            .child(unit.name.clone()),
                                                    )
                                                    .child(badge_pill(
                                                        owner_badge_label,
                                                        owner_badge_hex,
                                                    ))
                                                    .child(badge_pill(sub_badge, 0x64748B)),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .flex_none()
                                                            .text_size(px(11.0))
                                                            .text_color(rgb(theme::TEXT_SECONDARY))
                                                            .child(unit.root_label.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_family(theme::FONT_MONO)
                                                            .text_size(px(10.5))
                                                            .text_color(rgb(theme::TEXT_MUTED))
                                                            .truncate()
                                                            .child(truncate_middle(&unit.path, 62)),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .gap(px(10.0))
                                            .child(
                                                div()
                                                    .font_family(theme::FONT_MONO)
                                                    .text_size(px(11.0))
                                                    .text_color(rgb(theme::TEXT_MUTED))
                                                    .child(format!(
                                                        "{} 文件 · {}%",
                                                        format_count(unit.file_count),
                                                        confidence
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .w(px(76.0))
                                                    .text_right()
                                                    .font_family(theme::FONT_MONO)
                                                    .text_size(px(12.5))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(rgb(theme::TEXT_PRIMARY))
                                                    .child(format_bytes(unit.size_bytes)),
                                            ),
                                    ),
                            ),
                    );
                }
                rows
            }),
        )
        .size_full()
        .into_any_element()
    };

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .px(px(16.0))
                .py(px(12.0))
                .border_b_1()
                .border_color(rgb(theme::BORDER_SUBTLE))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(16.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(rgb(theme::TEXT_PRIMARY))
                                        .truncate()
                                        .child("全部文件与目录归属明细表"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(rgb(theme::TEXT_SECONDARY))
                                        .truncate()
                                        .child(
                                            "集中检视已归属应用与非应用文件单元，点击任意行可在右侧调整归属或打开目录",
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_family(theme::FONT_MONO)
                                .text_size(px(12.0))
                                .text_color(rgb(theme::ACCENT_CERULEAN))
                                .child(format!(
                                    "{item_count} 单元 · {}",
                                    format_bytes(total_shown_bytes)
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(div().flex().items_center().gap(px(5.0)).children(
                            filter_pills.iter().enumerate().map(|(idx, &(filter, label))| {
                                let active = ownership_filter == filter;
                                div()
                                    .id(("own-filter", idx))
                                    .px(px(9.0))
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
                                    .text_size(px(11.5))
                                    .text_color(if active {
                                        rgb(theme::TEXT_PRIMARY)
                                    } else {
                                        rgb(theme::TEXT_SECONDARY)
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_ownership_filter(filter, cx);
                                    }))
                                    .child(label)
                            }),
                        ))
                        .child(div().flex().items_center().gap(px(4.0)).children(
                            sort_options.iter().enumerate().map(|(idx, &(mode, label))| {
                                let active = sort_mode == mode;
                                div()
                                    .id(("all-sort", idx))
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .bg(if active {
                                        rgb(theme::BG_CARD_ACTIVE)
                                    } else {
                                        rgb(theme::BG_PANEL)
                                    })
                                    .border_1()
                                    .border_color(if active {
                                        rgb(theme::BORDER_STRONG)
                                    } else {
                                        rgb(theme::BORDER_SUBTLE)
                                    })
                                    .text_size(px(11.0))
                                    .text_color(if active {
                                        rgb(theme::ACCENT_CERULEAN)
                                    } else {
                                        rgb(theme::TEXT_MUTED)
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_file_sort(mode, cx);
                                    }))
                                    .child(label)
                            }),
                        )),
                ),
        )
        .children(deep_hits_panel)
        .child(div().flex_1().min_h_0().w_full().py(px(6.0)).child(list_view))
        .into_any_element()
}
