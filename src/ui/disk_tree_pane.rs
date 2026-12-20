//! 虚拟化全盘归属目录树视图：类似 TreeSize 逐层展开任意盘符目录与单文件，
//! 仅渲染当前展开可见行（GPUI uniform_list），展示归属色标、占比微柱条与全盘守恒核对。

use std::collections::HashSet;

use gpui::{AnyElement, Context, div, prelude::*, px, rgb, uniform_list};

use crate::classifier::boundary::DirectoryBoundaryKind;
use crate::classifier::convergence::{AttributionDecision, VolumeAttributionGraph};
use crate::format::{format_bytes, format_count};
use crate::fs_tree::{LocalDriveInfo, NodeId};
use crate::ui::app_view::WinAtlasApp;
use crate::ui::{SelectedTarget, badge_pill, color_alpha, color_dot, micro_bar, theme};

/// 展平后的单个可见目录树行（供 GPUI uniform_list 虚拟化渲染）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleTreeRow {
    pub volume_idx: usize,
    pub node_id: NodeId,
    pub depth: usize,
    pub is_dir: bool,
    pub is_expanded: bool,
    pub has_children: bool,
    pub parent_bytes: u64,
}

/// 根据当前展开节点集合，按每层体积降序展平出可见行列表（绝不展开未打开的百万级子树）
pub fn flatten_visible_tree_rows(
    graph: &VolumeAttributionGraph,
    volume_idx: usize,
    expanded: &HashSet<(usize, NodeId)>,
) -> Vec<VisibleTreeRow> {
    let Some(root_id) = graph.tree.root_id() else {
        return Vec::new();
    };
    let mut rows = Vec::with_capacity(256);
    let root_bytes = graph
        .tree
        .node(root_id)
        .map(|n| n.subtree_size)
        .unwrap_or(1)
        .max(1);
    push_visible_subtree(
        graph,
        volume_idx,
        root_id,
        0,
        root_bytes,
        expanded,
        &mut rows,
    );
    rows
}

fn push_visible_subtree(
    graph: &VolumeAttributionGraph,
    volume_idx: usize,
    node_id: NodeId,
    depth: usize,
    parent_bytes: u64,
    expanded: &HashSet<(usize, NodeId)>,
    out: &mut Vec<VisibleTreeRow>,
) {
    let Some(node) = graph.tree.node(node_id) else {
        return;
    };
    let is_dir = node.is_dir();
    let has_children = is_dir && node.first_child != crate::fs_tree::NO_NODE;
    let is_expanded = is_dir && expanded.contains(&(volume_idx, node_id));

    out.push(VisibleTreeRow {
        volume_idx,
        node_id,
        depth,
        is_dir,
        is_expanded,
        has_children,
        parent_bytes: parent_bytes.max(1),
    });

    if is_expanded && has_children {
        let my_bytes = node.subtree_size.max(1);
        for child_id in graph.tree.children_sorted_by_size(node_id) {
            push_visible_subtree(
                graph,
                volume_idx,
                child_id,
                depth + 1,
                my_bytes,
                expanded,
                out,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_disk_tree_pane(
    volume_graphs: &[VolumeAttributionGraph],
    available_drives: &[LocalDriveInfo],
    selected_volume_idx: usize,
    expanded_nodes: &HashSet<(usize, NodeId)>,
    search_query: &str,
    selected_target: Option<&SelectedTarget>,
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    if volume_graphs.is_empty() {
        return render_empty_disk_tree_state(available_drives, cx);
    }

    let vol_idx = selected_volume_idx.min(volume_graphs.len().saturating_sub(1));
    let graph = &volume_graphs[vol_idx];
    let query_trimmed = search_query.trim();
    let is_search_mode = !query_trimmed.is_empty();

    let (visible_rows, search_hits): (Vec<VisibleTreeRow>, Vec<NodeId>) = if is_search_mode {
        (Vec::new(), graph.search_nodes(query_trimmed, 200))
    } else {
        (
            flatten_visible_tree_rows(graph, vol_idx, expanded_nodes),
            Vec::new(),
        )
    };

    let selected_node = match selected_target {
        Some(SelectedTarget::TreeNode {
            volume_idx: sv,
            node_id,
        }) if *sv == vol_idx => Some(*node_id),
        _ => None,
    };

    let cons = &graph.conservation;
    let total_scanned = cons.scanned_total_bytes.max(1);
    let attr_pct = (cons.attributed_bytes as f64 / total_scanned as f64) * 100.0;
    let non_app_pct = (cons.non_app_bytes as f64 / total_scanned as f64) * 100.0;
    let rb_pct = (cons.recycle_bin_bytes as f64 / total_scanned as f64) * 100.0;

    // 顶部盘符切换条 + 守恒核对信息
    let volume_tabs = volume_graphs.iter().enumerate().map(|(i, vg)| {
        let active = i == vol_idx;
        div()
            .id(("vol-tab", i))
            .px(px(12.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .bg(if active {
                rgb(theme::BG_CARD_ACTIVE)
            } else {
                rgb(theme::BG_CARD)
            })
            .border_1()
            .border_color(if active {
                rgb(theme::BORDER_STRONG)
            } else {
                rgb(theme::BORDER_SUBTLE)
            })
            .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
            .text_size(px(12.0))
            .font_weight(if active {
                gpui::FontWeight::SEMIBOLD
            } else {
                gpui::FontWeight::NORMAL
            })
            .text_color(rgb(theme::TEXT_PRIMARY))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_volume_tab(i, cx);
            }))
            .child(format!(
                "{} · {} ({} 节点)",
                vg.tree.root_path,
                format_bytes(vg.conservation.scanned_total_bytes),
                format_count(vg.tree.stats.total_nodes)
            ))
    });

    let header = div()
        .w_full()
        .px(px(16.0))
        .py(px(12.0))
        .bg(rgb(theme::BG_PANEL))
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
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(theme::TEXT_PRIMARY))
                                .child("全盘归属目录树"),
                        )
                        .child(badge_pill(
                            if cons.is_exact() {
                                "全盘字节守恒 0 B 误差"
                            } else {
                                "存在守恒差额"
                            },
                            if cons.is_exact() {
                                theme::ACCENT_EMERALD
                            } else {
                                theme::ACCENT_ROSE
                            },
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .children(volume_tabs),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(14.0))
                .text_size(px(11.5))
                .text_color(rgb(theme::TEXT_SECONDARY))
                .child(format!(
                    "已归属应用 {:.1}% ({})",
                    attr_pct,
                    format_bytes(cons.attributed_bytes)
                ))
                .child(format!(
                    "非应用文件 {:.1}% ({})",
                    non_app_pct,
                    format_bytes(cons.non_app_bytes)
                ))
                .child(format!(
                    "系统回收站 {:.1}% ({})",
                    rb_pct,
                    format_bytes(cons.recycle_bin_bytes)
                ))
                .child(format!(
                    "无权限目录 {} 处 · 硬链接省 {} · 反向晋升 {} 便携应用",
                    graph.accounting.access_denied_dirs,
                    format_bytes(graph.accounting.hardlink_saved_bytes),
                    cons.promoted_portable_apps
                )),
        );

    let list_body = if is_search_mode {
        let hit_count = search_hits.len();
        if hit_count == 0 {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .text_color(rgb(theme::TEXT_MUTED))
                .child(format!("在 {} 中未找到匹配 “{}” 的文件或目录。", graph.tree.root_path, query_trimmed))
                .into_any_element()
        } else {
            let hits_arc = std::sync::Arc::new(search_hits);
            uniform_list(
                "disk-tree-search-list",
                hit_count,
                cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                    let Some(rep) = this.report.as_ref() else {
                        return Vec::new();
                    };
                    let Some(vg) = rep.volume_graphs.get(vol_idx) else {
                        return Vec::new();
                    };
                    let max_sz = hits_arc
                        .first()
                        .and_then(|&id| vg.tree.node(id))
                        .map(|n| n.subtree_size)
                        .unwrap_or(1)
                        .max(1);
                    let mut out = Vec::with_capacity(range.len());
                    for row_ix in range {
                        let nid = hits_arc[row_ix];
                        out.push(render_search_hit_row(
                            row_ix,
                            vol_idx,
                            nid,
                            vg,
                            max_sz,
                            selected_node == Some(nid),
                            cx,
                        ));
                    }
                    out
                }),
            )
            .flex_1()
            .size_full()
            .into_any_element()
        }
    } else {
        let row_count = visible_rows.len();
        let rows_arc = std::sync::Arc::new(visible_rows);
        uniform_list(
            "disk-tree-uniform-list",
            row_count,
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let Some(rep) = this.report.as_ref() else {
                    return Vec::new();
                };
                let Some(vg) = rep.volume_graphs.get(vol_idx) else {
                    return Vec::new();
                };
                let mut out = Vec::with_capacity(range.len());
                for row_ix in range {
                    let row = &rows_arc[row_ix];
                    out.push(render_tree_row(
                        row_ix,
                        row,
                        vg,
                        selected_node == Some(row.node_id),
                        cx,
                    ));
                }
                out
            }),
        )
        .flex_1()
        .size_full()
        .into_any_element()
    };

    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(theme::BG_CANVAS))
        .child(header)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .py(px(6.0))
                .child(list_body),
        )
        .into_any_element()
}

fn render_tree_row(
    row_ix: usize,
    row: &VisibleTreeRow,
    graph: &VolumeAttributionGraph,
    is_selected: bool,
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    let Some(node) = graph.tree.node(row.node_id) else {
        return div().into_any_element();
    };
    let name = graph.tree.node_name(row.node_id).to_string();
    let dec = graph.decision_of(row.node_id);
    let ratio = (node.subtree_size as f32 / row.parent_bytes as f32).clamp(0.0, 1.0);
    let indent_px = (row.depth.min(12) as f32) * 18.0;

    let (badge_text, badge_hex, jump_app_id) = match dec {
        Some(AttributionDecision::Attributed {
            app_id,
            app_name,
            function_category,
            role,
            ..
        }) => {
            let short_app: String = if app_name.chars().count() > 16 {
                format!("{}…", app_name.chars().take(15).collect::<String>())
            } else {
                app_name.clone()
            };
            (
                format!("{short_app} · {}", role.label()),
                function_category.accent_hex(),
                Some(app_id.clone()),
            )
        }
        Some(AttributionDecision::NonApp {
            category,
            associated_app,
            ..
        }) => {
            let text = match associated_app {
                Some(open_app) if !row.is_dir => {
                    format!("{} · {}", category.short_label(), open_app)
                }
                _ => category.short_label().to_string(),
            };
            (text, category.accent_hex(), None)
        }
        Some(AttributionDecision::AccessDenied { .. }) => {
            ("无权限系统保护区".to_string(), 0x78716C, None)
        }
        Some(AttributionDecision::RecycleBin { .. }) => {
            ("系统回收站".to_string(), 0xD97706, None)
        }
        None => ("未判定".to_string(), 0x78716C, None),
    };

    let boundary_hint = if row.is_dir {
        match graph.boundary_of(row.node_id) {
            Some(DirectoryBoundaryKind::MultiAppContainer) if row.depth > 0 => Some("容器"),
            Some(DirectoryBoundaryKind::SingleAppRoot) => Some("应用根"),
            _ => None,
        }
    } else {
        None
    };

    let vol_idx = row.volume_idx;
    let nid = row.node_id;
    let is_dir = row.is_dir;
    let has_children = row.has_children;

    let arrow_text = if !is_dir {
        "·"
    } else if !has_children {
        "○"
    } else if row.is_expanded {
        "▾"
    } else {
        "▸"
    };

    div()
        .id(("dt-row-wrap", row_ix))
        .w_full()
        .px(px(14.0))
        .py(px(2.0))
        .child(
            div()
                .id(("dt-row", row_ix))
                .w_full()
                .h(px(34.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .bg(if is_selected {
                    rgb(theme::BG_CARD_ACTIVE)
                } else {
                    rgb(theme::BG_PANEL)
                })
                .border_1()
                .border_color(if is_selected {
                    rgb(theme::BORDER_STRONG)
                } else {
                    rgb(theme::BORDER_SUBTLE)
                })
                .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_target(
                        SelectedTarget::TreeNode {
                            volume_idx: vol_idx,
                            node_id: nid,
                        },
                        cx,
                    );
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .flex_1()
                        .min_w_0()
                        .pl(px(indent_px))
                        .child(
                            div()
                                .id(("dt-exp", row_ix))
                                .w(px(18.0))
                                .h(px(22.0))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.0))
                                .hover(|s| s.bg(color_alpha(theme::BORDER_STRONG, 0x35)))
                                .text_size(px(12.0))
                                .text_color(rgb(theme::TEXT_MUTED))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if is_dir && has_children {
                                        this.toggle_tree_node_expand(vol_idx, nid, cx);
                                    }
                                    this.select_target(
                                        SelectedTarget::TreeNode {
                                            volume_idx: vol_idx,
                                            node_id: nid,
                                        },
                                        cx,
                                    );
                                }))
                                .child(arrow_text),
                        )
                        .child(color_dot(badge_hex, 7.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(if is_dir {
                                    gpui::FontWeight::MEDIUM
                                } else {
                                    gpui::FontWeight::NORMAL
                                })
                                .text_color(if node.is_access_denied() {
                                    rgb(theme::TEXT_MUTED)
                                } else {
                                    rgb(theme::TEXT_PRIMARY)
                                })
                                .truncate()
                                .child(name),
                        )
                        .when_some(boundary_hint, |el, hint| {
                            el.child(badge_pill(hint, 0x78716C))
                        }),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id(("dt-badge", row_ix))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(ref aid) = jump_app_id {
                                        this.jump_to_app_by_id(aid, cx);
                                    }
                                }))
                                .child(badge_pill(badge_text, badge_hex)),
                        )
                        .child(micro_bar(ratio, badge_hex, 58.0))
                        .child(
                            div()
                                .w(px(74.0))
                                .flex_none()
                                .font_family(theme::FONT_MONO)
                                .text_size(px(11.5))
                                .text_color(rgb(theme::TEXT_PRIMARY))
                                .flex()
                                .justify_end()
                                .child(format_bytes(node.subtree_size)),
                        ),
                ),
        )
        .into_any_element()
}

fn render_search_hit_row(
    row_ix: usize,
    vol_idx: usize,
    node_id: NodeId,
    graph: &VolumeAttributionGraph,
    max_bytes: u64,
    is_selected: bool,
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    let Some(node) = graph.tree.node(node_id) else {
        return div().into_any_element();
    };
    let name = graph.tree.node_name(node_id).to_string();
    let full_path = graph.tree.full_path(node_id);
    let dec = graph.decision_of(node_id);
    let ratio = (node.subtree_size as f32 / max_bytes.max(1) as f32).clamp(0.0, 1.0);
    let (badge_text, badge_hex) = match dec {
        Some(AttributionDecision::Attributed {
            app_name,
            function_category,
            ..
        }) => (app_name.clone(), function_category.accent_hex()),
        Some(AttributionDecision::NonApp {
            category,
            associated_app,
            ..
        }) => match associated_app {
            Some(open_app) => (
                format!("{} · {}", category.short_label(), open_app),
                category.accent_hex(),
            ),
            None => (category.label().to_string(), category.accent_hex()),
        },
        Some(AttributionDecision::AccessDenied { .. }) => ("无权限保护区".to_string(), 0x78716C),
        Some(AttributionDecision::RecycleBin { .. }) => ("系统回收站".to_string(), 0xD97706),
        None => ("未判定".to_string(), 0x78716C),
    };

    div()
        .id(("dt-hit-wrap", row_ix))
        .w_full()
        .px(px(14.0))
        .py(px(3.0))
        .child(
            div()
                .id(("dt-hit", row_ix))
                .w_full()
                .px(px(12.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .bg(if is_selected {
                    rgb(theme::BG_CARD_ACTIVE)
                } else {
                    rgb(theme::BG_PANEL)
                })
                .border_1()
                .border_color(if is_selected {
                    rgb(theme::BORDER_STRONG)
                } else {
                    rgb(theme::BORDER_SUBTLE)
                })
                .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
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
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(color_dot(badge_hex, 7.0))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(rgb(theme::TEXT_PRIMARY))
                                        .truncate()
                                        .child(name),
                                )
                                .child(badge_pill(badge_text, badge_hex)),
                        )
                        .child(
                            div()
                                .font_family(theme::FONT_MONO)
                                .text_size(px(10.5))
                                .text_color(rgb(theme::TEXT_MUTED))
                                .truncate()
                                .child(full_path),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(micro_bar(ratio, badge_hex, 54.0))
                        .child(
                            div()
                                .w(px(74.0))
                                .font_family(theme::FONT_MONO)
                                .text_size(px(11.5))
                                .text_color(rgb(theme::TEXT_PRIMARY))
                                .flex()
                                .justify_end()
                                .child(format_bytes(node.subtree_size)),
                        ),
                ),
        )
        .into_any_element()
}

fn render_empty_disk_tree_state(
    available_drives: &[LocalDriveInfo],
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    let drive_cards = available_drives.iter().enumerate().map(|(idx, d)| {
        let drive_root = d.root_path.clone();
        let used_ratio = if d.total_bytes > 0 {
            d.used_bytes as f32 / d.total_bytes as f32
        } else {
            0.0
        };
        div()
            .id(("empty-drive-card", idx))
            .w(px(260.0))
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
                            .text_size(px(14.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(theme::TEXT_PRIMARY))
                            .child(format!(
                                "{} {}",
                                d.root_path,
                                if d.label.is_empty() {
                                    "本地磁盘"
                                } else {
                                    d.label.as_str()
                                }
                            )),
                    )
                    .child(badge_pill(
                        if d.file_system.is_empty() {
                            "NTFS"
                        } else {
                            d.file_system.as_str()
                        },
                        theme::ACCENT_CERULEAN,
                    )),
            )
            .child(micro_bar(used_ratio, theme::ACCENT_AMBER, 230.0))
            .child(
                div()
                    .font_family(theme::FONT_MONO)
                    .text_size(px(11.0))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child(format!(
                        "已用 {} / 共 {}",
                        format_bytes(d.used_bytes),
                        format_bytes(d.total_bytes)
                    )),
            )
            .child(
                div()
                    .id(("btn-index-drive", idx))
                    .w_full()
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .bg(rgb(theme::ACCENT_CERULEAN))
                    .hover(|s| s.opacity(0.9))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(theme::TEXT_ON_PRIMARY))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_full_scan_drive(&drive_root, true, cx);
                    }))
                    .child(format!("勾选并索引 {}", d.root_path)),
            )
    });

    div()
        .size_full()
        .p(px(28.0))
        .bg(rgb(theme::BG_CANVAS))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(14.0))
        .child(
            div()
                .text_size(px(17.0))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(theme::TEXT_PRIMARY))
                .child("尚未勾选全盘索引盘符"),
        )
        .child(
            div()
                .max_w(px(560.0))
                .text_size(px(12.5))
                .line_height(px(19.0))
                .text_color(rgb(theme::TEXT_SECONDARY))
                .child("点击下方任意本地磁盘即可开启百万级全盘紧凑目录树索引（支持本地二进制缓存增量复扫，下次打开秒级加载），随时在“Git 快照与范围”中勾选或取消。"),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(px(12.0))
                .children(drive_cards),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classifier::convergence::converge_volume_tree;
    use crate::fs_tree::{FsTree, node_flags};
    use crate::model::UserRules;
    use crate::scanner::anchors::AuthorityAnchorSet;

    #[test]
    fn visible_tree_rows_expand_collapse_and_sort_descending_by_size() {
        let mut tree = FsTree::new(r"D:\", 0);
        let root = tree.root_id().unwrap();
        let small = tree.add_child(root, "Small", 0, 0, node_flags::IS_DIR);
        tree.add_child(small, "a.txt", 100, 0, 0);
        let big = tree.add_child(root, "Big", 0, 0, node_flags::IS_DIR);
        let big_file = tree.add_child(big, "huge.pak", 9000, 0, 0);
        tree.recompute_aggregates();

        let mut apps = Vec::new();
        let graph = converge_volume_tree(tree, &mut apps, &AuthorityAnchorSet::default(), &UserRules::default());

        // 仅展开根节点时应只渲染 root + Big + Small，且 Big 排在 Small 之前
        let mut expanded = HashSet::new();
        expanded.insert((0usize, root));
        let rows = flatten_visible_tree_rows(&graph, 0, &expanded);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].node_id, root);
        assert_eq!(rows[1].node_id, big);
        assert_eq!(rows[2].node_id, small);

        // 再展开 Big 后应出现 big_file（深度 2）
        expanded.insert((0usize, big));
        let rows2 = flatten_visible_tree_rows(&graph, 0, &expanded);
        assert_eq!(rows2.len(), 4);
        assert_eq!(rows2[2].node_id, big_file);
        assert_eq!(rows2[2].depth, 2);
    }
}
