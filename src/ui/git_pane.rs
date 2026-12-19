//! Git 快照追踪与扫描范围管理视图：保存快照、查看提交历史、对比应用增减变化、配置扫描目录与自定义规则。

use gpui::{AnyElement, Context, Entity, div, prelude::*, px, rgb};

use crate::format::{format_bytes, format_signed_bytes, normalize_path_key};
use crate::fs_tree::{FastChannelStatus, LocalDriveInfo};
use crate::model::{GitCommitEntry, ScanScopeConfig, SnapshotDiff, UserRules};
use crate::ui::app_view::WinAtlasApp;
use crate::ui::text_input::TextInput;
use crate::ui::{badge_pill, color_dot, theme};

#[allow(clippy::too_many_arguments)]
pub fn render_git_pane(
    catalog_dir: &str,
    git_available: bool,
    has_uncommitted: bool,
    commits: &[GitCommitEntry],
    diff: &SnapshotDiff,
    scope_config: &ScanScopeConfig,
    rules: &UserRules,
    available_drives: &[LocalDriveInfo],
    fast_channel_status: &FastChannelStatus,
    snapshot_note_input: &Entity<TextInput>,
    custom_dir_input: &Entity<TextInput>,
    cx: &mut Context<WinAtlasApp>,
) -> AnyElement {
    let scope_toggles: &[(&str, &str, bool, usize)] = &[
        (
            "Program Files / 用户程序 / Scoop",
            "扫描系统安装程序、用户程序目录与 Scoop 便携软件",
            scope_config.scan_program_files,
            0,
        ),
        (
            "AppData (Roaming / Local / LocalLow)",
            "扫描软件配置、用户数据、缓存并识别卸载后的孤立残留目录",
            scope_config.scan_app_data,
            1,
        ),
        (
            "ProgramData",
            "扫描系统级共享应用数据与公共运行缓存",
            scope_config.scan_program_data,
            2,
        ),
        (
            "下载目录与桌面 (Downloads / Desktop)",
            "识别下载安装包、便携程序、文档、压缩包与影音素材",
            scope_config.scan_downloads_and_desktop,
            3,
        ),
        (
            "开始菜单快捷方式 (Start Menu)",
            "解析 .lnk 入口，补全未写入注册表的绿色软件路径",
            scope_config.scan_start_menu,
            4,
        ),
        (
            "用户配置点目录 (~/.xxx)",
            "识别 .vscode、.cargo、.rustup、.gemini、.ollama 等研发工具目录",
            scope_config.scan_user_dot_dirs,
            5,
        ),
    ];

    let git_card = div()
        .w_full()
        .p(px(16.0))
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
                        .child(color_dot(theme::ACCENT_EMERALD, 9.0))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(theme::TEXT_PRIMARY))
                                .child("Git 资产清册与快照版本控制"),
                        )
                        .child(badge_pill(
                            if git_available {
                                if has_uncommitted {
                                    "有未提交变更"
                                } else {
                                    "Git 已就绪"
                                }
                            } else {
                                "未检测到 Git"
                            },
                            if has_uncommitted {
                                theme::ACCENT_AMBER
                            } else {
                                theme::ACCENT_EMERALD
                            },
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-export-md")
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
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.export_markdown_report(cx);
                                }))
                                .child("导出 Markdown 清单"),
                        )
                        .child(
                            div()
                                .id("btn-open-catalog")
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
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_catalog_folder(cx);
                                }))
                                .child("打开清册目录"),
                        ),
                ),
        )
        .child(
            div()
                .font_family(theme::FONT_MONO)
                .text_size(px(11.5))
                .text_color(rgb(theme::TEXT_MUTED))
                .child(format!("本地 Git 仓库路径：{catalog_dir}")),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().child(snapshot_note_input.clone()))
                .child(
                    div()
                        .id("btn-commit-snapshot")
                        .flex_none()
                        .px(px(14.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::ACCENT_COBALT))
                        .hover(|s| s.opacity(0.9))
                        .cursor_pointer()
                        .text_size(px(12.5))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(theme::TEXT_ON_PRIMARY))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.commit_git_snapshot(cx);
                        }))
                        .child("保存并提交 Git 快照"),
                ),
        );

    // 对比上次快照的差异面板
    let diff_card = div()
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
                        .child("相对上次 Git 快照的变化"),
                )
                .when_some(diff.baseline_created_at.clone(), |el, ts| {
                    el.child(
                        div()
                            .font_family(theme::FONT_MONO)
                            .text_size(px(11.0))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child(format!("基线: {ts}")),
                    )
                }),
        )
        .child(if diff.baseline_created_at.is_none() {
            div()
                .py(px(12.0))
                .text_size(px(12.0))
                .text_color(rgb(theme::TEXT_MUTED))
                .child("尚未创建基线快照。点击上方“保存并提交 Git 快照”后，下次扫描即可自动追踪新装/卸载软件与空间增长。")
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .gap(px(12.0))
                        .child(diff_stat_box(
                            "已归属空间变化",
                            format_signed_bytes(diff.attributed_bytes_delta),
                            theme::ACCENT_CERULEAN,
                        ))
                        .child(diff_stat_box(
                            "非应用空间变化",
                            format_signed_bytes(diff.non_app_bytes_delta),
                            theme::ACCENT_AMBER,
                        ))
                        .child(diff_stat_box(
                            "清理候选变化",
                            format_signed_bytes(diff.cleanup_bytes_delta),
                            theme::ACCENT_ROSE,
                        )),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgb(theme::TEXT_SECONDARY))
                        .child(format!(
                            "新增应用 {} · 移除应用 {} · 重分类 {} · 新增大项 {} · 残留 +{} / -{}",
                            diff.added_apps.len(),
                            diff.removed_apps.len(),
                            diff.recategorized_apps.len(),
                            diff.new_large_units.len(),
                            diff.added_orphans.len(),
                            diff.removed_orphans.len()
                        )),
                )
                .children(diff.added_apps.iter().take(4).map(|a| {
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(theme::ACCENT_EMERALD))
                        .child(format!(
                            "+ 新增应用：{} ({} · {})",
                            a.name,
                            a.function_category.short_label(),
                            format_bytes(a.total_bytes)
                        ))
                }))
                .children(diff.removed_apps.iter().take(4).map(|a| {
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(theme::ACCENT_ROSE))
                        .child(format!("- 移除应用：{}", a.name))
                }))
                .children(diff.new_large_units.iter().take(4).map(|u| {
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(theme::ACCENT_AMBER))
                        .truncate()
                        .child(format!(
                            "▲ 新增大体积占用：{} ({} · {})",
                            u.name,
                            format_bytes(u.size_bytes),
                            u.owner_label
                        ))
                }))
                .children(diff.added_orphans.iter().take(4).map(|u| {
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(theme::ACCENT_ROSE))
                        .truncate()
                        .child(format!(
                            "! 新增孤立残留：{} ({})",
                            u.name,
                            format_bytes(u.size_bytes)
                        ))
                }))
                .children(diff.removed_orphans.iter().take(4).map(|u| {
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(theme::ACCENT_EMERALD))
                        .truncate()
                        .child(format!(
                            "✓ 已消除孤立残留：{} ({})",
                            u.name,
                            format_bytes(u.size_bytes)
                        ))
                }))
                .into_any_element()
        });

    // Git 提交历史列表
    let commits_card = div()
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
                .text_size(px(13.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(theme::TEXT_PRIMARY))
                .child(format!("Git 快照提交历史 ({})", commits.len())),
        )
        .child(if commits.is_empty() {
            div()
                .py(px(12.0))
                .text_size(px(12.0))
                .text_color(rgb(theme::TEXT_MUTED))
                .child("暂无提交记录，保存第一份快照后将在此显示 Git 版本时间线。")
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .children(commits.iter().take(8).map(|commit| {
                    div()
                        .w_full()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_CARD))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .flex_none()
                                        .font_family(theme::FONT_MONO)
                                        .text_size(px(11.0))
                                        .text_color(rgb(theme::ACCENT_EMERALD))
                                        .child(commit.short_hash.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(rgb(theme::TEXT_PRIMARY))
                                        .truncate()
                                        .child(commit.message.clone()),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_family(theme::FONT_MONO)
                                .text_size(px(10.5))
                                .text_color(rgb(theme::TEXT_MUTED))
                                .child(commit.timestamp.clone()),
                        )
                }))
                .into_any_element()
        });

    // 5.2.2 本机固定盘符全盘索引勾选卡片与极速只读通道状态（仅列固定磁盘，不自动勾选网络盘/U盘）
    let full_drives_card = div()
        .w_full()
        .p(px(16.0))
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
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(color_dot(theme::ACCENT_CERULEAN, 8.5))
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(rgb(theme::TEXT_PRIMARY))
                                        .child("本机固定盘符全盘索引（支持百万级目录树与单文件反查）"),
                                )
                                .child(badge_pill(
                                    fast_channel_status.recommended_backend.label(),
                                    theme::ACCENT_CERULEAN,
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(rgb(theme::TEXT_MUTED))
                                .child(fast_channel_status.summary_label.clone()),
                        ),
                )
                .child(
                    div()
                        .id("btn-scan-selected-drives")
                        .flex_none()
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::ACCENT_COBALT))
                        .hover(|s| s.opacity(0.9))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(theme::TEXT_ON_PRIMARY))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start_scan(cx);
                        }))
                        .child(format!(
                            "按已选盘符扫描 ({})",
                            scope_config.full_scan_drives.len()
                        )),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .gap(px(10.0))
                .children(available_drives.iter().enumerate().map(|(i, drive)| {
                    let norm_root = normalize_path_key(&drive.root_path);
                    let is_checked = scope_config
                        .full_scan_drives
                        .iter()
                        .any(|d| normalize_path_key(d) == norm_root);
                    let drive_root = drive.root_path.clone();
                    let used_ratio = if drive.total_bytes > 0 {
                        (drive.used_bytes as f32 / drive.total_bytes as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    div()
                        .id(("git-drive-card", i))
                        .w(px(268.0))
                        .p(px(11.0))
                        .rounded(px(7.0))
                        .bg(if is_checked {
                            rgb(theme::BG_CARD_ACTIVE)
                        } else {
                            rgb(theme::BG_CARD)
                        })
                        .border_1()
                        .border_color(if is_checked {
                            rgb(theme::ACCENT_CERULEAN)
                        } else {
                            rgb(theme::BORDER_SUBTLE)
                        })
                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_full_scan_drive(&drive_root, false, cx);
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
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(rgb(theme::TEXT_PRIMARY))
                                                .child(if drive.label.is_empty() {
                                                    drive.root_path.clone()
                                                } else {
                                                    format!(
                                                        "{} {}",
                                                        drive.root_path, drive.label
                                                    )
                                                }),
                                        )
                                        .child(badge_pill(
                                            drive.file_system.clone(),
                                            0x64748B,
                                        )),
                                )
                                .child(badge_pill(
                                    if is_checked { "已勾选" } else { "未勾选" },
                                    if is_checked {
                                        theme::ACCENT_CERULEAN
                                    } else {
                                        0x94A3B8
                                    },
                                )),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(6.0))
                                .rounded(px(3.0))
                                .bg(rgb(theme::BG_TRACK))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(px((used_ratio * 244.0).max(4.0)))
                                        .bg(rgb(if used_ratio > 0.85 {
                                            theme::ACCENT_ROSE
                                        } else {
                                            theme::ACCENT_CERULEAN
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .font_family(theme::FONT_MONO)
                                .text_size(px(10.5))
                                .text_color(rgb(theme::TEXT_SECONDARY))
                                .child(format!(
                                    "已用 {} / {} · 可用 {}",
                                    format_bytes(drive.used_bytes),
                                    format_bytes(drive.total_bytes),
                                    format_bytes(drive.free_bytes)
                                )),
                        )
                })),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.0))
                .pt(px(2.0))
                .child(
                    div()
                        .id("toggle-index-cache")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(if scope_config.enable_index_cache {
                            rgb(theme::BG_CARD_ACTIVE)
                        } else {
                            rgb(theme::BG_INPUT)
                        })
                        .border_1()
                        .border_color(if scope_config.enable_index_cache {
                            rgb(theme::ACCENT_EMERALD)
                        } else {
                            rgb(theme::BORDER_SUBTLE)
                        })
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_index_cache(cx);
                        }))
                        .child(if scope_config.enable_index_cache {
                            "本地增量索引缓存：已启用（二次启动秒级复扫）"
                        } else {
                            "本地增量索引缓存：已关闭（每次全量扫描）"
                        }),
                )
                .child(
                    div()
                        .id("toggle-fast-channel")
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(if scope_config.prefer_fast_channel {
                            rgb(theme::BG_CARD_ACTIVE)
                        } else {
                            rgb(theme::BG_INPUT)
                        })
                        .border_1()
                        .border_color(if scope_config.prefer_fast_channel {
                            rgb(theme::ACCENT_CERULEAN)
                        } else {
                            rgb(theme::BORDER_SUBTLE)
                        })
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_fast_channel(cx);
                        }))
                        .child(if scope_config.prefer_fast_channel {
                            "极速只读通道（Everything/MFT）：优先尝试"
                        } else {
                            "极速只读通道：仅使用免管理员并发扫描"
                        }),
                ),
        );

    // 扫描范围与自定义目录配置
    let scope_card = div()
        .w_full()
        .p(px(16.0))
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
                        .text_size(px(14.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .child("扫描范围与自定义目录（例如 D:\\Tools、D:\\Software）"),
                )
                .child(
                    div()
                        .id("btn-apply-rescan")
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_CARD_ACTIVE))
                        .border_1()
                        .border_color(rgb(theme::ACCENT_CERULEAN))
                        .hover(|s| s.opacity(0.9))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start_scan(cx);
                        }))
                        .child("按当前配置重新扫描"),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .children(scope_toggles.chunks(2).enumerate().map(|(row_idx, pair)| {
                    div()
                        .id(("scope-row", row_idx))
                        .w_full()
                        .flex()
                        .gap(px(8.0))
                        .children(pair.iter().map(|&(label, desc, enabled, idx)| {
                            div()
                                .id(("scope-toggle", idx))
                                .flex_1()
                                .min_w_0()
                                .p(px(10.0))
                                .rounded(px(6.0))
                                .bg(if enabled {
                                    rgb(theme::BG_CARD)
                                } else {
                                    rgb(theme::BG_INPUT)
                                })
                                .border_1()
                                .border_color(if enabled {
                                    rgb(theme::ACCENT_CERULEAN)
                                } else {
                                    rgb(theme::BORDER_SUBTLE)
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_scope_flag(idx, cx);
                                }))
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(rgb(theme::TEXT_PRIMARY))
                                                .truncate()
                                                .child(label),
                                        )
                                        .child(badge_pill(
                                            if enabled { "已启用" } else { "已关闭" },
                                            if enabled {
                                                theme::ACCENT_CERULEAN
                                            } else {
                                                0x64748B
                                            },
                                        )),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(rgb(theme::TEXT_MUTED))
                                        .child(desc),
                                )
                        }))
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .pt(px(4.0))
                .child(div().flex_1().child(custom_dir_input.clone()))
                .child(
                    div()
                        .id("btn-add-custom-dir")
                        .flex_none()
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(rgb(theme::BG_CARD))
                        .border_1()
                        .border_color(rgb(theme::BORDER_STRONG))
                        .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.add_custom_directory_from_input(cx);
                        }))
                        .child("添加自定义目录"),
                ),
        )
        .when(!scope_config.custom_directories.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.0))
                    .children(scope_config.custom_directories.iter().enumerate().map(
                        |(idx, path)| {
                            let path_clone = path.clone();
                            div()
                                .id(("custom-dir-chip", idx))
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(5.0))
                                .bg(rgb(theme::BG_CARD))
                                .border_1()
                                .border_color(rgb(theme::BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .font_family(theme::FONT_MONO)
                                        .text_size(px(11.5))
                                        .text_color(rgb(theme::TEXT_PRIMARY))
                                        .child(path.clone()),
                                )
                                .child(
                                    div()
                                        .id(("rm-custom-dir", idx))
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .text_color(rgb(theme::ACCENT_ROSE))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.remove_custom_directory(&path_clone, cx);
                                        }))
                                        .child("移除"),
                                )
                        },
                    )),
            )
        });

    let rules_summary_card = div()
        .w_full()
        .p(px(14.0))
        .rounded(px(8.0))
        .bg(rgb(theme::BG_PANEL))
        .border_1()
        .border_color(rgb(theme::BORDER_SUBTLE))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .child("已持久化的自定义分类与归属规则 (rules.toml)"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgb(theme::TEXT_SECONDARY))
                        .child(format!(
                            "功能分类覆盖 {} 条 · 路径归属覆盖 {} 条 · 非应用分类覆盖 {} 条 · 多应用容器 {} 条 · 扩展名规则 {} 条",
                            rules.app_function_overrides.len(),
                            rules.path_app_overrides.len(),
                            rules.path_non_app_overrides.len(),
                            rules.container_directories.len(),
                            rules.extension_non_app_overrides.len()
                        )),
                ),
        )
        .child(badge_pill("随 Git 快照一起版本管理", theme::ACCENT_EMERALD));

    div()
        .id("git-pane-scroll")
        .size_full()
        .overflow_y_scroll()
        .child(
            div()
                .w_full()
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(git_card)
                .child(
                    div()
                        .w_full()
                        .flex()
                        .gap(px(14.0))
                        .child(diff_card)
                        .child(commits_card),
                )
                .child(full_drives_card)
                .child(scope_card)
                .child(rules_summary_card),
        )
        .into_any_element()
}

fn diff_stat_box(label: &str, value: String, color: u32) -> AnyElement {
    div()
        .flex_1()
        .p(px(8.0))
        .rounded(px(6.0))
        .bg(rgb(theme::BG_CARD))
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(
            div()
                .text_size(px(10.5))
                .text_color(rgb(theme::TEXT_MUTED))
                .child(label.to_string()),
        )
        .child(
            div()
                .font_family(theme::FONT_MONO)
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .child(value),
        )
        .into_any_element()
}
