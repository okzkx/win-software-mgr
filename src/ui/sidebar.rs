//! 左侧导航栏：主视图切换、12 大功能领域快捷筛选与 11 类非应用文件快捷筛选。

use gpui::{AnyElement, Context, div, prelude::*, px, rgb};

use crate::format::format_bytes;
use crate::model::{FunctionCategory, NonAppCategory, ScanReport};
use crate::ui::app_view::WinAtlasApp;
use crate::ui::{ActiveView, color_dot, theme};

pub fn render_sidebar(
    active_view: ActiveView,
    selected_function: Option<FunctionCategory>,
    selected_non_app: Option<NonAppCategory>,
    report: Option<&ScanReport>,
    git_commit_count: usize,
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    let app_count = report.map(|r| r.apps.len()).unwrap_or(0);
    let non_app_count = report.map(|r| r.total_non_app_units).unwrap_or(0);
    let all_unit_count = report.map(|r| r.file_units.len()).unwrap_or(0);
    let volume_count = report.map(|r| r.volume_graphs.len()).unwrap_or(0);

    let nav_items: &[(ActiveView, &str, usize, &str)] = &[
        (ActiveView::Overview, "总览仪表盘", 0, "1"),
        (ActiveView::AppsByFunction, "按功能分类应用", app_count, "2"),
        (ActiveView::NonAppFiles, "非应用文件分类", non_app_count, "3"),
        (ActiveView::AllFileUnits, "全部文件归属表", all_unit_count, "4"),
        (ActiveView::DiskTree, "全盘归属目录树", volume_count, "5"),
        (ActiveView::GitAndScope, "Git 快照与范围", git_commit_count, "6"),
    ];

    let mut func_rows = Vec::new();
    if let Some(rep) = report {
        for (idx, bucket) in rep.function_summaries.iter().enumerate() {
            if bucket.app_count == 0 && bucket.unit_count == 0 {
                continue;
            }
            let cat = bucket.category;
            let is_active =
                active_view == ActiveView::AppsByFunction && selected_function == Some(cat);
            func_rows.push(
                div()
                    .id(("side-func", idx))
                    .w_full()
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .bg(if is_active {
                        rgb(theme::BG_CARD_ACTIVE)
                    } else {
                        rgb(theme::BG_SIDEBAR)
                    })
                    .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.jump_to_function(Some(cat), cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .overflow_hidden()
                            .child(color_dot(cat.accent_hex(), 7.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(if is_active {
                                        rgb(theme::TEXT_PRIMARY)
                                    } else {
                                        rgb(theme::TEXT_SECONDARY)
                                    })
                                    .truncate()
                                    .child(cat.label()),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_family(theme::FONT_MONO)
                            .text_size(px(11.0))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child(format!("{}", bucket.app_count)),
                    ),
            );
        }
    }

    let mut non_app_rows = Vec::new();
    if let Some(rep) = report {
        for (idx, bucket) in rep.non_app_summaries.iter().enumerate() {
            if bucket.unit_count == 0 {
                continue;
            }
            let cat = bucket.category;
            let is_active =
                active_view == ActiveView::NonAppFiles && selected_non_app == Some(cat);
            non_app_rows.push(
                div()
                    .id(("side-nonapp", idx))
                    .w_full()
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .bg(if is_active {
                        rgb(theme::BG_CARD_ACTIVE)
                    } else {
                        rgb(theme::BG_SIDEBAR)
                    })
                    .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.jump_to_non_app(Some(cat), cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .overflow_hidden()
                            .child(color_dot(cat.accent_hex(), 7.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(if is_active {
                                        rgb(theme::TEXT_PRIMARY)
                                    } else {
                                        rgb(theme::TEXT_SECONDARY)
                                    })
                                    .truncate()
                                    .child(cat.short_label()),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_family(theme::FONT_MONO)
                            .text_size(px(10.5))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child(format_bytes(bucket.total_bytes)),
                    ),
            );
        }
    }

    div()
        .id("left-sidebar")
        .w(px(236.0))
        .flex_none()
        .h_full()
        .bg(rgb(theme::BG_SIDEBAR))
        .border_r_1()
        .border_color(rgb(theme::BORDER_SUBTLE))
        .overflow_y_scroll()
        .child(
            div()
                .w_full()
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .px(px(8.0))
                                .pb(px(4.0))
                                .text_size(px(11.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(theme::TEXT_MUTED))
                                .child("工作视图"),
                        )
                        .children(nav_items.iter().enumerate().map(|(idx, &(view, label, count, _shortcut))| {
                            let is_active = active_view == view
                                && !(view == ActiveView::AppsByFunction && selected_function.is_some())
                                && !(view == ActiveView::NonAppFiles && selected_non_app.is_some());
                            div()
                                .id(("nav-view", idx))
                                .w_full()
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .bg(if is_active {
                                    rgb(theme::BG_CARD_ACTIVE)
                                } else {
                                    rgb(theme::BG_SIDEBAR)
                                })
                                .border_1()
                                .border_color(if is_active {
                                    rgb(theme::BORDER_STRONG)
                                } else {
                                    rgb(theme::BG_SIDEBAR)
                                })
                                .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                                .flex()
                                .items_center()
                                .justify_between()
                                .on_click(cx.listener(move |this, _, _, cx| match view {
                                    ActiveView::AppsByFunction => this.jump_to_function(None, cx),
                                    ActiveView::NonAppFiles => this.jump_to_non_app(None, cx),
                                    other => this.set_view(other, cx),
                                }))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(if is_active {
                                            gpui::FontWeight::SEMIBOLD
                                        } else {
                                            gpui::FontWeight::NORMAL
                                        })
                                        .text_color(if is_active {
                                            rgb(theme::TEXT_PRIMARY)
                                        } else {
                                            rgb(theme::TEXT_SECONDARY)
                                        })
                                        .child(label),
                                )
                                .when(count > 0, |el| {
                                    el.child(
                                        div()
                                            .font_family(theme::FONT_MONO)
                                            .text_size(px(11.0))
                                            .text_color(if is_active {
                                                rgb(theme::ACCENT_CERULEAN)
                                            } else {
                                                rgb(theme::TEXT_MUTED)
                                            })
                                            .child(format!("{count}")),
                                    )
                                })
                        })),
                )
                .when(!func_rows.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .pt(px(6.0))
                            .border_t_1()
                            .border_color(rgb(theme::BORDER_SUBTLE))
                            .child(
                                div()
                                    .px(px(8.0))
                                    .pb(px(4.0))
                                    .text_size(px(11.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::TEXT_MUTED))
                                    .child("功能领域"),
                            )
                            .children(func_rows),
                    )
                })
                .when(!non_app_rows.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .pt(px(6.0))
                            .border_t_1()
                            .border_color(rgb(theme::BORDER_SUBTLE))
                            .child(
                                div()
                                    .px(px(8.0))
                                    .pb(px(4.0))
                                    .text_size(px(11.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::TEXT_MUTED))
                                    .child("非应用文件分类"),
                            )
                            .children(non_app_rows),
                    )
                }),
        )
        .into_any_element()
}
