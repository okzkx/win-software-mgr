//! WinAtlas（视界清册）桌面程序入口：支持 GPUI 窗口启动与命令行快速诊断摘要模式。

use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;

use win_software_mgr::catalog::git_store::GitCatalogStore;
use win_software_mgr::format::format_bytes;
use win_software_mgr::scanner::run_full_scan;
use win_software_mgr::ui::ActiveView;
use win_software_mgr::ui::app_view::{WinAtlasApp, bind_app_keys};
use win_software_mgr::ui::text_input::bind_input_keys;

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // 命令行诊断模式：快速打印本机真实扫描汇总（用于冒烟验收与脚本联动）
    if args.iter().any(|a| a == "--scan-summary") {
        run_cli_summary(args.iter().any(|a| a == "--verbose"));
        return;
    }

    let initial_view = args
        .windows(2)
        .find(|w| w[0] == "--view")
        .map(|w| ActiveView::from_cli_arg(&w[1]))
        .unwrap_or(ActiveView::Overview);

    application().run(move |cx: &mut App| {
        bind_input_keys(cx);
        bind_app_keys(cx);

        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1260.0), px(780.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("WinAtlas · 视界清册 — Windows 应用与文件归属管理".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |_, cx| cx.new(|cx| WinAtlasApp::new(initial_view, cx)),
        )
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}

fn run_cli_summary(verbose: bool) {
    let store = GitCatalogStore::open_default().ok();
    let config = store
        .as_ref()
        .map(GitCatalogStore::load_config)
        .unwrap_or_default();
    let rules = store
        .as_ref()
        .map(GitCatalogStore::load_rules)
        .unwrap_or_default();

    let report = run_full_scan(&config, &rules);
    println!("=== WinAtlas 本机扫描摘要 ===");
    println!("耗时: {} ms", report.duration_ms);
    println!("扫描根目录数: {}", report.scanned_roots.len());
    println!("识别应用总数: {}", report.apps.len());
    println!(
        "已归属应用文件: {} 个单元 / {}",
        report.total_attributed_units,
        format_bytes(report.total_attributed_bytes)
    );
    println!(
        "非应用文件分类: {} 个单元 / {} (建议核对清理: {})",
        report.total_non_app_units,
        format_bytes(report.total_non_app_bytes),
        format_bytes(report.total_cleanup_candidate_bytes)
    );
    println!("识别 Git 仓库: {}", report.total_git_repos);
    println!("\n--- 功能领域分布 ---");
    for b in &report.function_summaries {
        if b.app_count > 0 || b.unit_count > 0 {
            println!(
                "  {:<12} | {:>3} 应用 | {:>4} 单元 | {:>10}",
                b.category.label(),
                b.app_count,
                b.unit_count,
                format_bytes(b.total_bytes)
            );
        }
    }
    println!("\n--- 非应用文件分类分布 ---");
    for b in &report.non_app_summaries {
        if b.unit_count > 0 {
            println!(
                "  {:<12} | {:>4} 单元 | {:>10}",
                b.category.label(),
                b.unit_count,
                format_bytes(b.total_bytes)
            );
        }
    }
    if verbose {
        use win_software_mgr::model::{FileOwnership, FunctionCategory, NonAppCategory};
        println!("\n--- 调试：系统工具与效率（前15） ---");
        for a in report
            .apps
            .iter()
            .filter(|a| a.function_category == FunctionCategory::SystemUtilities)
            .take(15)
        {
            println!("  {} | {} | {}", a.name, format_bytes(a.display_bytes()), a.function_reason);
        }
        println!("\n--- 调试：游戏与平台（按空间降序） ---");
        for a in report
            .apps
            .iter()
            .filter(|a| a.function_category == FunctionCategory::Gaming)
        {
            println!(
                "  {} | {} | {} 单元 | {:?}",
                a.name,
                format_bytes(a.display_bytes()),
                a.attributed_unit_ids.len(),
                a.install_location
            );
        }
        println!("\n--- 调试：其他应用 ---");
        for a in report
            .apps
            .iter()
            .filter(|a| a.function_category == FunctionCategory::OtherApps)
        {
            println!(
                "  {} | pub={:?} | {}",
                a.name,
                a.publisher,
                format_bytes(a.display_bytes())
            );
        }
        println!("\n--- 调试：孤立软件残留（前20最大） ---");
        for u in report
            .file_units
            .iter()
            .filter(|u| matches!(u.ownership, FileOwnership::NonApp { category: NonAppCategory::OrphanedAppResidue, .. }))
            .take(20)
        {
            println!("  {} | {} | {} | {}", u.name, format_bytes(u.size_bytes), u.root_label, u.path);
        }
        println!("\n--- 调试：未归类杂项 ---");
        for u in report
            .file_units
            .iter()
            .filter(|u| matches!(u.ownership, FileOwnership::NonApp { category: NonAppCategory::Uncategorized, .. }))
            .take(15)
        {
            println!("  {} | {} | ext={:?} | {}", u.name, format_bytes(u.size_bytes), u.dominant_extension, u.path);
        }
    }
}
