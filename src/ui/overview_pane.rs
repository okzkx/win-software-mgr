//! 总览仪表盘视图：核心指标、按功能领域分布、非应用分类分布与空间占用前列速览。

use gpui::{AnyElement, Context, div, prelude::*, px, rgb};

use crate::format::{format_bytes, format_count};
use crate::model::{FileOwnership, InstallSource, ScanReport};
use crate::ui::app_view::WinAtlasApp;
use crate::ui::{SelectedTarget, badge_pill, color_dot, theme};

pub fn render_overview_pane(report: &ScanReport, cx: &mut Context<WinAtlasApp>) -> AnyElement {
    let total_bytes = report.total_bytes().max(1);
    let portable_count = report
        .apps
        .iter()
        .filter(|a| a.install_source == InstallSource::Portable)
        .count();
    let git_app_count = report
        .apps
        .iter()
        .filter(|a| a.install_source == InstallSource::GitCloned)
        .count();
    let max_func_bytes = report
        .function_summaries
        .iter()
        .map(|b| b.total_bytes)
        .max()
        .unwrap_or(1)
        .max(1);
    let max_non_app_bytes = report
        .non_app_summaries
        .iter()
        .map(|b| b.total_bytes)
        .max()
        .unwrap_or(1)
        .max(1);

    let kpi_row = div()
        .w_full()
        .flex()
        .gap(px(12.0))
        .child(kpi_card(
            "已识别应用",
            format!("{}", report.apps.len()),
            format!("便携 {portable_count} · Git 工具 {git_app_count}"),
            theme::ACCENT_CERULEAN,
        ))
        .child(kpi_card(
            "已归属应用文件",
            format_bytes(report.total_attributed_bytes),
            format!(
                "{} 个单元 · 占扫描空间 {:.1}%",
                report.total_attributed_units,
                (report.total_attributed_bytes as f64 / total_bytes as f64) * 100.0
            ),
            theme::ACCENT_EMERALD,
        ))
        .child(kpi_card(
            "非应用文件分类",
            format_bytes(report.total_non_app_bytes),
            format!(
                "{} 个单元 · 已分入 11 类语义目录",
                report.total_non_app_units
            ),
            theme::ACCENT_AMBER,
        ))
        .child(kpi_card(
            "建议核对清理空间",
            format_bytes(report.total_cleanup_candidate_bytes),
            "含孤立残留、独立安装包与临时缓存".to_string(),
            theme::ACCENT_ROSE,
        ));

    // 左栏：功能领域分布
    let func_panel = div()
        .flex_1()
        .min_w_0()
        .p(px(14.0))
        .rounded(px(8.0))
        .bg(rgb(theme::BG_PANEL))
        .border_1()
        .border_color(rgb(theme::BORDER_SUBTLE))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .child("按功能领域分类（点击进入）"),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child("应用数 / 归属磁盘占用"),
                ),
        )
        .children(
            report
                .function_summaries
                .iter()
                .filter(|b| b.app_count > 0 || b.unit_count > 0)
                .enumerate()
                .map(|(idx, bucket)| {
                    let cat = bucket.category;
                    let ratio = (bucket.total_bytes as f32 / max_func_bytes as f32).clamp(0.0, 1.0);
                    let pct_w = if ratio > 0.0 {
                        (ratio * 100.0).max(2.0)
                    } else {
                        0.0
                    };
                    div()
                        .id(("ov-func", idx))
                        .w_full()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_CARD))
                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.jump_to_function(Some(cat), cx);
                        }))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(7.0))
                                        .min_w_0()
                                        .flex_1()
                                        .child(color_dot(cat.accent_hex(), 7.5))
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(rgb(theme::TEXT_PRIMARY))
                                                .truncate()
                                                .child(cat.label()),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .font_family(theme::FONT_MONO)
                                                .text_size(px(10.5))
                                                .text_color(rgb(theme::TEXT_MUTED))
                                                .child(format!("{} 应用", bucket.app_count)),
                                        )
                                        .child(
                                            div()
                                                .w(px(68.0))
                                                .text_right()
                                                .font_family(theme::FONT_MONO)
                                                .text_size(px(11.5))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(rgb(theme::TEXT_PRIMARY))
                                                .child(format_bytes(bucket.total_bytes)),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(4.5))
                                .rounded(px(2.5))
                                .bg(rgb(theme::BG_TRACK))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(pct_w / 100.0))
                                        .rounded(px(2.5))
                                        .bg(rgb(cat.accent_hex())),
                                ),
                        )
                }),
        );

    // 右栏：非应用文件分类分布
    let non_app_panel = div()
        .flex_1()
        .min_w_0()
        .p(px(14.0))
        .rounded(px(8.0))
        .bg(rgb(theme::BG_PANEL))
        .border_1()
        .border_color(rgb(theme::BORDER_SUBTLE))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .child("非应用文件语义分类（点击进入）"),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child("单元数 / 空间占用"),
                ),
        )
        .children(
            report
                .non_app_summaries
                .iter()
                .filter(|b| b.unit_count > 0)
                .enumerate()
                .map(|(idx, bucket)| {
                    let cat = bucket.category;
                    let ratio =
                        (bucket.total_bytes as f32 / max_non_app_bytes as f32).clamp(0.0, 1.0);
                    let pct_w = if ratio > 0.0 {
                        (ratio * 100.0).max(2.0)
                    } else {
                        0.0
                    };
                    div()
                        .id(("ov-nonapp", idx))
                        .w_full()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_CARD))
                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.jump_to_non_app(Some(cat), cx);
                        }))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(7.0))
                                        .min_w_0()
                                        .flex_1()
                                        .child(color_dot(cat.accent_hex(), 7.5))
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(rgb(theme::TEXT_PRIMARY))
                                                .truncate()
                                                .child(cat.label()),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .font_family(theme::FONT_MONO)
                                                .text_size(px(10.5))
                                                .text_color(rgb(theme::TEXT_MUTED))
                                                .child(format!("{} 项", bucket.unit_count)),
                                        )
                                        .child(
                                            div()
                                                .w(px(68.0))
                                                .text_right()
                                                .font_family(theme::FONT_MONO)
                                                .text_size(px(11.5))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(if cat.is_cleanup_candidate() {
                                                    rgb(theme::ACCENT_ROSE)
                                                } else {
                                                    rgb(theme::TEXT_PRIMARY)
                                                })
                                                .child(format_bytes(bucket.total_bytes)),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(4.5))
                                .rounded(px(2.5))
                                .bg(rgb(theme::BG_TRACK))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(pct_w / 100.0))
                                        .rounded(px(2.5))
                                        .bg(rgb(cat.accent_hex())),
                                ),
                        )
                }),
        );

    // 底部：空间占用前 6 的应用 + 空间占用前 6 的非应用单元
    let top_apps = div()
        .flex_1()
        .min_w_0()
        .p(px(14.0))
        .rounded(px(8.0))
        .bg(rgb(theme::BG_PANEL))
        .border_1()
        .border_color(rgb(theme::BORDER_SUBTLE))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(theme::TEXT_PRIMARY))
                .pb(px(2.0))
                .child("体积最大的已识别应用"),
        )
        .children(report.apps.iter().take(6).enumerate().map(|(idx, app)| {
            let app_id = app.id.clone();
            div()
                .id(("ov-top-app", idx))
                .w_full()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(6.0))
                .bg(rgb(theme::BG_CARD))
                .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_target(SelectedTarget::App(app_id.clone()), cx);
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .min_w_0()
                        .flex_1()
                        .child(color_dot(app.function_category.accent_hex(), 7.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(rgb(theme::TEXT_PRIMARY))
                                .truncate()
                                .child(app.name.clone()),
                        )
                        .child(badge_pill(
                            app.function_category.short_label(),
                            app.function_category.accent_hex(),
                        )),
                )
                .child(
                    div()
                        .flex_none()
                        .font_family(theme::FONT_MONO)
                        .text_size(px(12.0))
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .child(format_bytes(app.display_bytes())),
                )
        }));

    let top_non_app = div()
        .flex_1()
        .min_w_0()
        .p(px(14.0))
        .rounded(px(8.0))
        .bg(rgb(theme::BG_PANEL))
        .border_1()
        .border_color(rgb(theme::BORDER_SUBTLE))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(theme::TEXT_PRIMARY))
                .pb(px(2.0))
                .child("体积最大的非应用目录/文件"),
        )
        .children(
            report
                .file_units
                .iter()
                .filter(|u| matches!(u.ownership, FileOwnership::NonApp { .. }))
                .take(6)
                .enumerate()
                .map(|(idx, unit)| {
                    let unit_id = unit.id.clone();
                    let cat = unit.non_app_category().unwrap();
                    div()
                        .id(("ov-top-nonapp", idx))
                        .w_full()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_CARD))
                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_target(SelectedTarget::FileUnit(unit_id.clone()), cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .min_w_0()
                                .flex_1()
                                .child(color_dot(cat.accent_hex(), 7.0))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(rgb(theme::TEXT_PRIMARY))
                                        .truncate()
                                        .child(unit.name.clone()),
                                )
                                .child(badge_pill(cat.short_label(), cat.accent_hex())),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .font_family(theme::FONT_MONO)
                                        .text_size(px(11.0))
                                        .text_color(rgb(theme::TEXT_MUTED))
                                        .child(format!("{} 文件", format_count(unit.file_count))),
                                )
                                .child(
                                    div()
                                        .font_family(theme::FONT_MONO)
                                        .text_size(px(12.0))
                                        .text_color(rgb(theme::TEXT_PRIMARY))
                                        .child(format_bytes(unit.size_bytes)),
                                ),
                        )
                }),
        );

    // 专项空间体检卡片行（当存在全盘目录树索引时，与 MCP 口径一致展示回收站、开发构建缓存、已解压压缩包与系统保留）
    let bloat = &report.bloat_summary;
    let bloat_section = if !report.volume_graphs.is_empty() {
        let first_rb_path = bloat
            .recycle_bins
            .iter()
            .filter(|r| r.total_bytes > 0)
            .max_by_key(|r| r.total_bytes)
            .and_then(|r| r.recycle_bin_path.clone());
        let first_dev_path = bloat.dev_caches.first().map(|e| e.path.clone());
        let first_arch_path = bloat
            .extracted_archive_candidates
            .first()
            .map(|e| e.archive_path.clone())
            .or_else(|| {
                bloat
                    .split_archive_groups
                    .first()
                    .and_then(|g| g.parts.first().cloned())
            });

        let mut panel = div()
            .w_full()
            .p(px(14.0))
            .rounded(px(8.0))
            .bg(rgb(theme::BG_PANEL))
            .border_1()
            .border_color(rgb(theme::BORDER_SUBTLE))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::TEXT_PRIMARY))
                                    .child("全盘专项空间体检（与 MCP 同口径 · 严格只读）"),
                            )
                            .child(badge_pill(
                                format!("已索引 {} 卷", report.volume_graphs.len()),
                                theme::ACCENT_CERULEAN,
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child("点击任意条目可直接定位到全盘目录树查看归属证据"),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(10.0))
                    .child(diagnostic_mini_card(
                        "ov-diag-rb",
                        "系统回收站独立占用",
                        format_bytes(bloat.recycle_bin_total_bytes),
                        format!(
                            "{} 个已删文件（独立隔离，不污染应用归属）",
                            format_count(bloat.recycle_bin_total_files)
                        ),
                        theme::ACCENT_AMBER,
                        first_rb_path,
                        cx,
                    ))
                    .child(diagnostic_mini_card(
                        "ov-diag-dev",
                        "开发构建缓存与转储",
                        format_bytes(bloat.dev_cache_total_bytes),
                        format!(
                            "{} 项 · 沉睡项目 {} 可重建",
                            bloat.dev_caches.len(),
                            format_bytes(bloat.dormant_dev_cache_bytes)
                        ),
                        theme::ACCENT_ROSE,
                        first_dev_path,
                        cx,
                    ))
                    .child(diagnostic_mini_card(
                        "ov-diag-arch",
                        "已解压待核对压缩包",
                        format_bytes(bloat.extracted_archive_total_bytes),
                        format!(
                            "{} 组对照 · {} 组分卷归档",
                            bloat.extracted_archive_candidates.len(),
                            bloat.split_archive_groups.len()
                        ),
                        theme::ACCENT_CERULEAN,
                        first_arch_path,
                        cx,
                    ))
                    .child(diagnostic_mini_card(
                        "ov-diag-sys",
                        "系统保留核心文件",
                        format_bytes(bloat.system_reserved_total_bytes),
                        format!(
                            "{} 项（pagefile / hiberfil 等系统占用）",
                            bloat.system_reserved_files.len()
                        ),
                        0x475569,
                        None,
                        cx,
                    )),
            );

        // 展示前 4 条高价值开发缓存或应用内清理健康提示快捷跳转行
        let mut highlights: Vec<(String, String, u64, u32, String)> = Vec::new();
        for dc in bloat.dev_caches.iter().take(2) {
            highlights.push((
                format!("{} · {}", dc.kind_label, dc.activity_label),
                dc.path.clone(),
                dc.size_bytes,
                theme::ACCENT_ROSE,
                dc.path.clone(),
            ));
        }
        for tip in bloat.app_health_tips.iter().take(2) {
            highlights.push((
                format!("健康提示 · {}", tip.app_or_area),
                tip.safe_action_guide.clone(),
                tip.size_bytes,
                theme::ACCENT_AMBER,
                tip.path.clone(),
            ));
        }
        if !highlights.is_empty() {
            panel = panel.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .children(highlights.into_iter().enumerate().map(
                        |(idx, (title, desc, bytes, accent, target_path))| {
                            div()
                                .id(("ov-diag-hl", idx))
                                .w_full()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(rgb(theme::BG_CARD))
                                .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.locate_path_in_disk_tree(&target_path, cx);
                                }))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(color_dot(accent, 6.5))
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .font_weight(gpui::FontWeight::MEDIUM)
                                                        .text_color(rgb(theme::TEXT_PRIMARY))
                                                        .truncate()
                                                        .child(title),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(rgb(theme::TEXT_MUTED))
                                                .truncate()
                                                .child(desc),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .font_family(theme::FONT_MONO)
                                        .text_size(px(12.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(rgb(theme::TEXT_PRIMARY))
                                        .child(format_bytes(bytes)),
                                )
                        },
                    )),
            );
        }
        Some(panel)
    } else {
        None
    };

    div()
        .id("overview-scroll")
        .size_full()
        .overflow_y_scroll()
        .child(
            div()
                .w_full()
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(kpi_row)
                .children(bloat_section)
                .child(
                    div()
                        .w_full()
                        .flex()
                        .gap(px(14.0))
                        .child(func_panel)
                        .child(non_app_panel),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .gap(px(14.0))
                        .child(top_apps)
                        .child(top_non_app),
                ),
        )
        .into_any_element()
}

fn diagnostic_mini_card(
    id: &'static str,
    title: &str,
    value: String,
    subtitle: String,
    accent_hex: u32,
    jump_path: Option<String>,
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    let clickable = jump_path.is_some();
    let mut card = div()
        .id(id)
        .flex_1()
        .min_w_0()
        .p(px(10.0))
        .rounded(px(6.0))
        .bg(rgb(theme::BG_CARD))
        .border_1()
        .border_color(rgb(theme::BORDER_SUBTLE))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(color_dot(accent_hex, 6.5))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(theme::TEXT_SECONDARY))
                        .truncate()
                        .child(title.to_string()),
                ),
        )
        .child(
            div()
                .font_family(theme::FONT_MONO)
                .text_size(px(16.5))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(theme::TEXT_PRIMARY))
                .child(value),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(rgb(theme::TEXT_MUTED))
                .truncate()
                .child(subtitle),
        );

    if clickable {
        card = card
            .cursor_pointer()
            .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)));
        if let Some(target) = jump_path {
            card = card.on_click(cx.listener(move |this, _, _, cx| {
                this.locate_path_in_disk_tree(&target, cx);
            }));
        }
    }

    card.into_any_element()
}

fn kpi_card(title: &str, value: String, subtitle: String, accent_hex: u32) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .p(px(14.0))
        .rounded(px(8.0))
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
                .gap(px(6.0))
                .child(color_dot(accent_hex, 7.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(theme::TEXT_SECONDARY))
                        .child(title.to_string()),
                ),
        )
        .child(
            div()
                .font_family(theme::FONT_MONO)
                .text_size(px(21.0))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(theme::TEXT_PRIMARY))
                .child(value),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(rgb(theme::TEXT_MUTED))
                .truncate()
                .child(subtitle),
        )
        .into_any_element()
}
