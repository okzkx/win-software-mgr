//! 按功能分类的应用视图：支持功能域筛选、来源筛选、排序与虚拟化列表浏览。

use gpui::{AnyElement, Context, div, prelude::*, px, rgb, uniform_list};

use crate::format::{format_bytes, truncate_middle};
use crate::model::{FunctionCategory, InstallSource, ScanReport};
use crate::ui::app_view::{AppSortMode, WinAtlasApp};
use crate::ui::{SelectedTarget, badge_pill, color_dot, micro_bar, theme};

pub fn render_apps_pane(
    report: &ScanReport,
    selected_function: Option<FunctionCategory>,
    source_filter: Option<InstallSource>,
    sort_mode: AppSortMode,
    search_query: &str,
    selected_target: Option<&SelectedTarget>,
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    let query_lower = search_query.trim().to_ascii_lowercase();
    let mut filtered_indices: Vec<usize> = report
        .apps
        .iter()
        .enumerate()
        .filter(|(_, app)| {
            if let Some(func) = selected_function
                && app.function_category != func
            {
                return false;
            }
            if let Some(src) = source_filter
                && app.install_source != src
            {
                return false;
            }
            if !query_lower.is_empty() {
                let name_hit = app.name.to_ascii_lowercase().contains(&query_lower);
                let pub_hit = app
                    .publisher
                    .as_deref()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .contains(&query_lower);
                let path_hit = app
                    .install_location
                    .as_deref()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .contains(&query_lower);
                let cat_hit = app
                    .function_category
                    .label()
                    .to_ascii_lowercase()
                    .contains(&query_lower);
                if !(name_hit || pub_hit || path_hit || cat_hit) {
                    return false;
                }
            }
            true
        })
        .map(|(idx, _)| idx)
        .collect();

    match sort_mode {
        AppSortMode::SizeDesc => filtered_indices.sort_by(|&a, &b| {
            report.apps[b]
                .display_bytes()
                .cmp(&report.apps[a].display_bytes())
                .then_with(|| report.apps[a].name.cmp(&report.apps[b].name))
        }),
        AppSortMode::NameAsc => filtered_indices.sort_by(|&a, &b| {
            report.apps[a]
                .name
                .to_lowercase()
                .cmp(&report.apps[b].name.to_lowercase())
        }),
        AppSortMode::UnitsDesc => filtered_indices.sort_by(|&a, &b| {
            report.apps[b]
                .attributed_unit_ids
                .len()
                .cmp(&report.apps[a].attributed_unit_ids.len())
                .then_with(|| {
                    report.apps[b]
                        .display_bytes()
                        .cmp(&report.apps[a].display_bytes())
                })
        }),
    }

    let max_bytes = filtered_indices
        .iter()
        .map(|&idx| report.apps[idx].display_bytes())
        .max()
        .unwrap_or(1)
        .max(1);
    let total_shown_bytes: u64 = filtered_indices
        .iter()
        .map(|&idx| report.apps[idx].display_bytes())
        .sum();

    let header_title = selected_function
        .map(|f| format!("功能领域 · {}", f.label()))
        .unwrap_or_else(|| "全部已识别应用（按功能分类）".to_string());
    let header_desc = selected_function
        .map(|f| f.description().to_string())
        .unwrap_or_else(|| {
            "展示本机通过安装程序、商店、便携解压与 Git 克隆引入的全部应用及其归属文件统计"
                .to_string()
        });

    let selected_app_id = match selected_target {
        Some(SelectedTarget::App(id)) => Some(id.clone()),
        _ => None,
    };

    let source_options: &[(Option<InstallSource>, &str)] = &[
        (None, "全部来源"),
        (Some(InstallSource::RegistrySystem), "系统安装"),
        (Some(InstallSource::RegistryUser), "用户安装"),
        (Some(InstallSource::Portable), "便携绿色"),
        (Some(InstallSource::GitCloned), "Git 工具"),
        (Some(InstallSource::PackageManager), "包管理器"),
    ];

    let sort_options: &[(AppSortMode, &str)] = &[
        (AppSortMode::SizeDesc, "按空间"),
        (AppSortMode::UnitsDesc, "按归属项"),
        (AppSortMode::NameAsc, "按名称"),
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
            .child("当前筛选条件下没有匹配的应用，试试清空搜索词或切换功能领域。")
            .into_any_element()
    } else {
        let indices_for_list = filtered_indices.clone();
        let selected_for_list = selected_app_id.clone();
        uniform_list(
            "apps-uniform-list",
            item_count,
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let Some(report) = this.report.as_ref() else {
                    return Vec::new();
                };
                let mut rows = Vec::with_capacity(range.len());
                for row_ix in range {
                    let app_idx = indices_for_list[row_ix];
                    let app = &report.apps[app_idx];
                    let is_selected = selected_for_list
                        .as_deref()
                        .is_some_and(|id| id == app.id);
                    let app_id_click = app.id.clone();
                    let ratio = app.display_bytes() as f32 / max_bytes as f32;
                    let missing_install_dir = app.attributed_bytes == 0
                        && app
                            .install_location
                            .as_deref()
                            .is_some_and(|loc| !std::path::Path::new(loc).exists());
                    let sub_path = app
                        .install_location
                        .as_deref()
                        .or(app.executable_path.as_deref())
                        .map(|p| truncate_middle(p, 56))
                        .unwrap_or_else(|| "仅注册表记录（未探测到独立安装路径）".to_string());
                    let publisher_str = app.publisher.as_deref().unwrap_or("未知发行商");

                    rows.push(
                        div()
                            .id(("app-row", row_ix))
                            .w_full()
                            .px(px(16.0))
                            .py(px(4.0))
                            .child(
                                div()
                                    .id(("app-card", row_ix))
                                    .w_full()
                                    .h(px(64.0))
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
                                        rgb(theme::ACCENT_CERULEAN)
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
                                            SelectedTarget::App(app_id_click.clone()),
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
                                                    .child(color_dot(
                                                        app.function_category.accent_hex(),
                                                        8.0,
                                                    ))
                                                    .child(
                                                        div()
                                                            .text_size(px(13.5))
                                                            .font_weight(gpui::FontWeight::MEDIUM)
                                                            .text_color(rgb(theme::TEXT_PRIMARY))
                                                            .truncate()
                                                            .child(app.name.clone()),
                                                    )
                                                    .when_some(app.version.clone(), |el, ver| {
                                                        el.child(
                                                            div()
                                                                .flex_none()
                                                                .font_family(theme::FONT_MONO)
                                                                .text_size(px(10.5))
                                                                .text_color(rgb(theme::TEXT_MUTED))
                                                                .child(format!("v{ver}")),
                                                        )
                                                    })
                                                    .child(badge_pill(
                                                        app.function_category.short_label(),
                                                        app.function_category.accent_hex(),
                                                    ))
                                                    .child(badge_pill(
                                                        app.install_source.label(),
                                                        0x64748B,
                                                    ))
                                                    .when(app.function_overridden, |el| {
                                                        el.child(badge_pill(
                                                            "已手动归类",
                                                            theme::ACCENT_EMERALD,
                                                        ))
                                                    })
                                                    .when(missing_install_dir, |el| {
                                                        el.child(badge_pill(
                                                            "目录已失效",
                                                            theme::ACCENT_ROSE,
                                                        ))
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(10.0))
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .flex_none()
                                                            .text_size(px(11.5))
                                                            .text_color(rgb(theme::TEXT_SECONDARY))
                                                            .child(publisher_str.to_string()),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_family(theme::FONT_MONO)
                                                            .text_size(px(11.0))
                                                            .text_color(rgb(theme::TEXT_MUTED))
                                                            .truncate()
                                                            .child(sub_path),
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
                                                            .text_size(px(11.0))
                                                            .text_color(rgb(theme::TEXT_MUTED))
                                                            .child(format!(
                                                                "{} 归属单元",
                                                                app.attributed_unit_ids.len()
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
                                                            .child(format_bytes(
                                                                app.display_bytes(),
                                                            )),
                                                    ),
                                            )
                                            .child(micro_bar(
                                                ratio,
                                                app.function_category.accent_hex(),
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
                                .text_color(rgb(theme::ACCENT_CERULEAN))
                                .child(format!(
                                    "{item_count} 应用 · {}",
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
                            source_options.iter().enumerate().map(|(idx, &(src, label))| {
                                let active = source_filter == src;
                                div()
                                    .id(("src-pill", idx))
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
                                        this.set_source_filter(src, cx);
                                    }))
                                    .child(label)
                            }),
                        ))
                        .child(div().flex().items_center().gap(px(5.0)).children(
                            sort_options.iter().enumerate().map(|(idx, &(mode, label))| {
                                let active = sort_mode == mode;
                                div()
                                    .id(("sort-app-pill", idx))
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
                                    .text_size(px(11.5))
                                    .text_color(if active {
                                        rgb(theme::ACCENT_CERULEAN)
                                    } else {
                                        rgb(theme::TEXT_MUTED)
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_app_sort(mode, cx);
                                    }))
                                    .child(label)
                            }),
                        )),
                ),
        )
        .child(div().flex_1().min_h_0().w_full().py(px(6.0)).child(list_view))
        .into_any_element()
}
