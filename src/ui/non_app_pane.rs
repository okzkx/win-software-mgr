//! 非应用文件分类视图：展示不属于任何已安装应用的 11 类文件与目录，含清理建议与一键重分类。

use gpui::{AnyElement, Context, div, prelude::*, px, rgb, uniform_list};

use crate::format::{format_bytes, format_count, truncate_middle};
use crate::model::{FileOwnership, NonAppCategory, ScanReport};
use crate::ui::app_view::{FileSortMode, WinAtlasApp};
use crate::ui::{SelectedTarget, badge_pill, color_alpha, color_dot, micro_bar, theme};

pub fn render_non_app_pane(
    report: &ScanReport,
    selected_category: Option<NonAppCategory>,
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
            let FileOwnership::NonApp {
                category, reason, ..
            } = &unit.ownership
            else {
                return false;
            };
            if let Some(target_cat) = selected_category
                && *category != target_cat
            {
                return false;
            }
            if !query_lower.is_empty() {
                let hit = unit.name.to_ascii_lowercase().contains(&query_lower)
                    || unit.path.to_ascii_lowercase().contains(&query_lower)
                    || category.label().to_ascii_lowercase().contains(&query_lower)
                    || reason.to_ascii_lowercase().contains(&query_lower)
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

    let max_bytes = filtered_indices
        .iter()
        .map(|&idx| report.file_units[idx].size_bytes)
        .max()
        .unwrap_or(1)
        .max(1);
    let total_shown_bytes: u64 = filtered_indices
        .iter()
        .map(|&idx| report.file_units[idx].size_bytes)
        .sum();

    let selected_unit_id = match selected_target {
        Some(SelectedTarget::FileUnit(id)) => Some(id.clone()),
        _ => None,
    };

    let header_title = selected_category
        .map(|c| format!("非应用分类 · {}", c.label()))
        .unwrap_or_else(|| "全部非应用文件与目录（11 类语义分类）".to_string());
    let header_desc = selected_category
        .map(|c| format!("{} · {}", c.description(), c.cleanability_hint()))
        .unwrap_or_else(|| {
            "不属于任何当前已安装应用的残留目录、安装包、源码/Git 仓库、文档、素材与缓存已全部合理分类"
                .to_string()
        });

    let sort_options: &[(FileSortMode, &str)] = &[
        (FileSortMode::SizeDesc, "按空间"),
        (FileSortMode::FilesDesc, "按文件数"),
        (FileSortMode::NameAsc, "按名称"),
        (FileSortMode::ModifiedDesc, "按修改时间"),
    ];

    let item_count = filtered_indices.len();
    let list_view = if item_count == 0 {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.0))
            .text_color(rgb(theme::TEXT_MUTED))
            .child("当前分类下没有匹配的非应用文件或目录。")
            .into_any_element()
    } else {
        let indices_for_list = filtered_indices.clone();
        let selected_for_list = selected_unit_id.clone();
        uniform_list(
            "nonapp-uniform-list",
            item_count,
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let Some(report) = this.report.as_ref() else {
                    return Vec::new();
                };
                let mut rows = Vec::with_capacity(range.len());
                for row_ix in range {
                    let unit = &report.file_units[indices_for_list[row_ix]];
                    let FileOwnership::NonApp {
                        category,
                        confidence,
                        reason,
                        ..
                    } = &unit.ownership
                    else {
                        continue;
                    };
                    let is_selected = selected_for_list
                        .as_deref()
                        .is_some_and(|id| id == unit.id);
                    let unit_id_click = unit.id.clone();
                    let ratio = unit.size_bytes as f32 / max_bytes as f32;
                    let kind_badge = if unit.git_info.is_some() {
                        "Git 仓库"
                    } else if unit.is_dir {
                        "目录"
                    } else {
                        "文件"
                    };

                    rows.push(
                        div()
                            .id(("nonapp-row", row_ix))
                            .w_full()
                            .px(px(16.0))
                            .py(px(4.0))
                            .child(
                                div()
                                    .id(("nonapp-card", row_ix))
                                    .w_full()
                                    .h(px(66.0))
                                    .px(px(12.0))
                                    .py(px(8.0))
                                    .rounded(px(7.0))
                                    .bg(if is_selected {
                                        rgb(theme::BG_CARD_ACTIVE)
                                    } else {
                                        rgb(theme::BG_CARD)
                                    })
                                    .border_1()
                                    .border_color(if is_selected {
                                        rgb(category.accent_hex())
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
                                            .gap(px(4.0))
                                            .min_w_0()
                                            .flex_1()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(7.0))
                                                    .min_w_0()
                                                    .child(color_dot(category.accent_hex(), 8.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(13.0))
                                                            .font_weight(gpui::FontWeight::MEDIUM)
                                                            .text_color(rgb(theme::TEXT_PRIMARY))
                                                            .truncate()
                                                            .child(unit.name.clone()),
                                                    )
                                                    .child(badge_pill(
                                                        category.short_label(),
                                                        category.accent_hex(),
                                                    ))
                                                    .child(badge_pill(kind_badge, 0x64748B))
                                                    .child(badge_pill(
                                                        unit.root_label.clone(),
                                                        0x475569,
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(10.0))
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .text_size(px(11.5))
                                                            .text_color(rgb(theme::TEXT_SECONDARY))
                                                            .truncate()
                                                            .child(reason.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_none()
                                                            .font_family(theme::FONT_MONO)
                                                            .text_size(px(10.5))
                                                            .text_color(rgb(theme::TEXT_MUTED))
                                                            .child(truncate_middle(&unit.path, 42)),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .flex()
                                            .flex_col()
                                            .items_end()
                                            .gap(px(5.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .child(
                                                        div()
                                                            .font_family(theme::FONT_MONO)
                                                            .text_size(px(10.5))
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
                                                            .text_size(px(13.0))
                                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                                            .text_color(rgb(theme::TEXT_PRIMARY))
                                                            .child(format_bytes(unit.size_bytes)),
                                                    ),
                                            )
                                            .child(micro_bar(
                                                ratio,
                                                category.accent_hex(),
                                                126.0,
                                            )),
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
                                        .child(header_title),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(rgb(theme::TEXT_SECONDARY))
                                        .truncate()
                                        .child(header_desc),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_family(theme::FONT_MONO)
                                .text_size(px(12.0))
                                .text_color(rgb(theme::ACCENT_AMBER))
                                .child(format!(
                                    "{item_count} 项 · {}",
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
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .id("nonapp-chip-all")
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(5.0))
                                        .cursor_pointer()
                                        .bg(if selected_category.is_none() {
                                            rgb(theme::BG_CARD_ACTIVE)
                                        } else {
                                            rgb(theme::BG_CARD)
                                        })
                                        .border_1()
                                        .border_color(if selected_category.is_none() {
                                            rgb(theme::ACCENT_AMBER)
                                        } else {
                                            rgb(theme::BORDER_SUBTLE)
                                        })
                                        .text_size(px(11.0))
                                        .text_color(rgb(theme::TEXT_PRIMARY))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.jump_to_non_app(None, cx);
                                        }))
                                        .child("全部"),
                                )
                                .children(
                                    report
                                        .non_app_summaries
                                        .iter()
                                        .filter(|b| b.unit_count > 0)
                                        .enumerate()
                                        .map(|(idx, bucket)| {
                                            let cat = bucket.category;
                                            let active = selected_category == Some(cat);
                                            div()
                                                .id(("nonapp-chip", idx))
                                                .px(px(8.0))
                                                .py(px(3.0))
                                                .rounded(px(5.0))
                                                .cursor_pointer()
                                                .bg(if active {
                                                    color_alpha(cat.accent_hex(), 0x30)
                                                } else {
                                                    rgb(theme::BG_CARD).into()
                                                })
                                                .border_1()
                                                .border_color(if active {
                                                    rgb(cat.accent_hex())
                                                } else {
                                                    rgb(theme::BORDER_SUBTLE)
                                                })
                                                .text_size(px(11.0))
                                                .text_color(if active {
                                                    rgb(theme::TEXT_PRIMARY)
                                                } else {
                                                    rgb(theme::TEXT_SECONDARY)
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.jump_to_non_app(Some(cat), cx);
                                                }))
                                                .child(format!(
                                                    "{} ({})",
                                                    cat.short_label(),
                                                    bucket.unit_count
                                                ))
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .children(sort_options.iter().enumerate().map(|(idx, &(mode, label))| {
                                    let active = sort_mode == mode;
                                    div()
                                        .id(("nonapp-sort", idx))
                                        .px(px(8.0))
                                        .py(px(3.0))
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
                                })),
                        ),
                ),
        )
        .child(div().flex_1().min_h_0().w_full().py(px(6.0)).child(list_view))
        .into_any_element()
}

pub fn sort_file_unit_indices(indices: &mut [usize], report: &ScanReport, mode: FileSortMode) {
    match mode {
        FileSortMode::SizeDesc => indices.sort_by(|&a, &b| {
            report.file_units[b]
                .size_bytes
                .cmp(&report.file_units[a].size_bytes)
                .then_with(|| report.file_units[a].name.cmp(&report.file_units[b].name))
        }),
        FileSortMode::FilesDesc => indices.sort_by(|&a, &b| {
            report.file_units[b]
                .file_count
                .cmp(&report.file_units[a].file_count)
                .then_with(|| {
                    report.file_units[b]
                        .size_bytes
                        .cmp(&report.file_units[a].size_bytes)
                })
        }),
        FileSortMode::NameAsc => indices.sort_by(|&a, &b| {
            report.file_units[a]
                .name
                .to_lowercase()
                .cmp(&report.file_units[b].name.to_lowercase())
        }),
        FileSortMode::ModifiedDesc => indices.sort_by(|&a, &b| {
            report.file_units[b]
                .modified_timestamp
                .cmp(&report.file_units[a].modified_timestamp)
        }),
    }
}
