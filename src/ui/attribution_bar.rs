//! 标志性视觉组件：存储归属全景条（按功能应用、非应用资产、清理候选比例分段，点击即联动筛选）。

use gpui::{AnyElement, Context, div, prelude::*, px, rgb};

use crate::format::{format_bytes, format_count};
use crate::fs_tree::{ScanProgressSnapshot, ScanStage};
use crate::model::{FunctionCategory, NonAppCategory, ScanReport};
use crate::ui::app_view::WinAtlasApp;
use crate::ui::{ActiveView, color_dot, theme};

struct AttributionSegment {
    bytes: u64,
    color_hex: u32,
    func_cat: Option<FunctionCategory>,
    non_app_cat: Option<NonAppCategory>,
}

/// 渲染顶部交互式存储归属全景条（扫描中实时切换为三阶段进度指示条）
pub fn render_attribution_bar(
    report: Option<&ScanReport>,
    is_scanning: bool,
    progress: Option<&ScanProgressSnapshot>,
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    if is_scanning {
        let stage = progress
            .map(|p| p.stage)
            .unwrap_or(ScanStage::DiscoveringAnchors);
        let stage_idx = match stage {
            ScanStage::DiscoveringAnchors => 0usize,
            ScanStage::IndexingVolumes => 1,
            ScanStage::ConvergingOwnership => 2,
            ScanStage::Completed => 3,
        };
        let stage_labels = [
            "1/3 采集权威软件锚点",
            "2/3 全盘目录树索引",
            "3/3 双向归属交汇",
        ];
        let detail_text = if let Some(p) = progress {
            let target = if p.current_target.is_empty() {
                stage.label().to_string()
            } else {
                format!("{} · {}", stage.label(), p.current_target)
            };
            if p.scanned_files > 0 || p.scanned_dirs > 0 {
                format!(
                    "{target} ｜ 已扫 {} 文件 / {} 目录（{}）· 通道 {} · {:.1}s",
                    format_count(p.scanned_files),
                    format_count(p.scanned_dirs),
                    format_bytes(p.scanned_bytes),
                    p.backend_name,
                    p.elapsed_ms as f64 / 1000.0
                )
            } else {
                format!("{target} · {:.1}s", p.elapsed_ms as f64 / 1000.0)
            }
        } else {
            "正在并发扫描 Windows 注册表、商店/游戏平台锚点与磁盘文件归属...".to_string()
        };

        return div()
            .w_full()
            .px(px(16.0))
            .py(px(8.0))
            .bg(rgb(theme::BG_TOPBAR))
            .border_b_1()
            .border_color(rgb(theme::BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .w_full()
                    .h(px(7.0))
                    .rounded(px(4.0))
                    .bg(rgb(theme::BG_TRACK))
                    .overflow_hidden()
                    .flex()
                    .gap(px(3.0))
                    .children(stage_labels.iter().enumerate().map(|(i, _)| {
                        let color = if i < stage_idx {
                            theme::ACCENT_EMERALD
                        } else if i == stage_idx {
                            theme::ACCENT_COBALT
                        } else {
                            theme::BG_TRACK
                        };
                        div().flex_1().h_full().bg(rgb(color))
                    })),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(color_dot(theme::ACCENT_AMBER, 7.5))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(theme::TEXT_PRIMARY))
                                    .truncate()
                                    .child(detail_text),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .children(stage_labels.iter().enumerate().map(|(i, label)| {
                                let text_col = if i < stage_idx {
                                    theme::ACCENT_EMERALD
                                } else if i == stage_idx {
                                    theme::ACCENT_COBALT
                                } else {
                                    theme::TEXT_MUTED
                                };
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(if i == stage_idx {
                                        gpui::FontWeight::SEMIBOLD
                                    } else {
                                        gpui::FontWeight::NORMAL
                                    })
                                    .text_color(rgb(text_col))
                                    .child(*label)
                            })),
                    ),
            )
            .into_any_element();
    }

    let Some(report) = report else {
        return div()
            .w_full()
            .h(px(40.0))
            .px(px(16.0))
            .bg(rgb(theme::BG_TOPBAR))
            .border_b_1()
            .border_color(rgb(theme::BORDER_SUBTLE))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(theme::TEXT_SECONDARY))
                    .child("准备就绪，点击右上角“重新扫描”开始盘点本机应用与文件归属"),
            )
            .into_any_element();
    };

    let total = report.total_bytes().max(1);
    let attr_pct = (report.total_attributed_bytes as f64 / total as f64) * 100.0;
    let non_app_keep_bytes = report
        .total_non_app_bytes
        .saturating_sub(report.total_cleanup_candidate_bytes);
    let keep_pct = (non_app_keep_bytes as f64 / total as f64) * 100.0;
    let cleanup_pct = (report.total_cleanup_candidate_bytes as f64 / total as f64) * 100.0;

    // 构成分段条：前 5 大功能应用域 + 其余应用域 + 非应用保留资产 + 孤立/安装包/缓存清理候选
    let mut segments: Vec<AttributionSegment> = Vec::new();
    let mut top_func_bytes = 0u64;
    for bucket in report.function_summaries.iter().take(5) {
        if bucket.total_bytes > 0 {
            top_func_bytes += bucket.total_bytes;
            segments.push(AttributionSegment {
                bytes: bucket.total_bytes,
                color_hex: bucket.category.accent_hex(),
                func_cat: Some(bucket.category),
                non_app_cat: None,
            });
        }
    }
    let other_func_bytes = report.total_attributed_bytes.saturating_sub(top_func_bytes);
    if other_func_bytes > 0 {
        segments.push(AttributionSegment {
            bytes: other_func_bytes,
            color_hex: 0x1D6FA5,
            func_cat: None,
            non_app_cat: None,
        });
    }
    if non_app_keep_bytes > 0 {
        segments.push(AttributionSegment {
            bytes: non_app_keep_bytes,
            color_hex: theme::ACCENT_AMBER,
            func_cat: None,
            non_app_cat: Some(NonAppCategory::PersonalDocuments),
        });
    }
    if report.total_cleanup_candidate_bytes > 0 {
        segments.push(AttributionSegment {
            bytes: report.total_cleanup_candidate_bytes,
            color_hex: theme::ACCENT_ROSE,
            func_cat: None,
            non_app_cat: Some(NonAppCategory::OrphanedAppResidue),
        });
    }

    let track_items = segments
        .into_iter()
        .enumerate()
        .map(|(idx, seg)| {
            let weight = ((seg.bytes as f32 / total as f32) * 1000.0).max(8.0);
            let func_cat = seg.func_cat;
            let non_app_cat = seg.non_app_cat;
            div()
                .id(("attr-seg", idx))
                .h_full()
                .flex_grow(1.0)
                .flex_basis(px(weight))
                .bg(rgb(seg.color_hex))
                .cursor_pointer()
                .hover(|s| s.opacity(0.85))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(fc) = func_cat {
                        this.jump_to_function(Some(fc), cx);
                    } else if let Some(nac) = non_app_cat {
                        this.jump_to_non_app(Some(nac), cx);
                    } else {
                        this.jump_to_function(None, cx);
                    }
                }))
        })
        .collect::<Vec<_>>();

    div()
        .w_full()
        .px(px(16.0))
        .py(px(8.0))
        .bg(rgb(theme::BG_TOPBAR))
        .border_b_1()
        .border_color(rgb(theme::BORDER_SUBTLE))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .w_full()
                .h(px(8.0))
                .rounded(px(4.0))
                .bg(rgb(theme::BG_TRACK))
                .overflow_hidden()
                .flex()
                .gap(px(1.5))
                .children(track_items),
        )
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(16.0))
                        .child(
                            div()
                                .id("legend-attributed")
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.85))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.jump_to_function(None, cx);
                                }))
                                .child(color_dot(theme::ACCENT_CERULEAN, 7.0))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(rgb(theme::TEXT_SECONDARY))
                                        .child(format!(
                                            "已归属应用 {:.1}%",
                                            attr_pct
                                        )),
                                )
                                .child(
                                    div()
                                        .font_family(theme::FONT_MONO)
                                        .text_size(px(11.5))
                                        .text_color(rgb(theme::TEXT_PRIMARY))
                                        .child(format_bytes(report.total_attributed_bytes)),
                                ),
                        )
                        .child(
                            div()
                                .id("legend-non-app")
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.85))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.jump_to_non_app(None, cx);
                                }))
                                .child(color_dot(theme::ACCENT_AMBER, 7.0))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(rgb(theme::TEXT_SECONDARY))
                                        .child(format!("非应用保留资产 {:.1}%", keep_pct)),
                                )
                                .child(
                                    div()
                                        .font_family(theme::FONT_MONO)
                                        .text_size(px(11.5))
                                        .text_color(rgb(theme::TEXT_PRIMARY))
                                        .child(format_bytes(non_app_keep_bytes)),
                                ),
                        )
                        .child(
                            div()
                                .id("legend-cleanup")
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.85))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.jump_to_non_app(
                                        Some(NonAppCategory::OrphanedAppResidue),
                                        cx,
                                    );
                                }))
                                .child(color_dot(theme::ACCENT_ROSE, 7.0))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(rgb(theme::TEXT_SECONDARY))
                                        .child(format!(
                                            "残留/安装包/缓存 {:.1}%",
                                            cleanup_pct
                                        )),
                                )
                                .child(
                                    div()
                                        .font_family(theme::FONT_MONO)
                                        .text_size(px(11.5))
                                        .text_color(rgb(theme::ACCENT_ROSE))
                                        .child(format_bytes(report.total_cleanup_candidate_bytes)),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("legend-total-units")
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_view(ActiveView::AllFileUnits, cx);
                        }))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(rgb(theme::TEXT_MUTED))
                                .child(format!(
                                    "已识别 {} 应用 · {} 个磁盘单元 · {} 个 Git 仓库",
                                    report.apps.len(),
                                    report.file_units.len(),
                                    report.total_git_repos
                                )),
                        ),
                ),
        )
        .into_any_element()
}
