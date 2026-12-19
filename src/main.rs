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

    // 打印可直接粘贴进 Agy（Antigravity）及其他标准本地 MCP 客户端的配置 JSON 片段
    if args.iter().any(|a| a == "--mcp-config-snippet") {
        let exe = std::env::current_exe()
            .unwrap_or_else(|_| std::path::PathBuf::from("win-software-mgr.exe"));
        let snippet = win_software_mgr::mcp::build_mcp_config_snippet(&exe);
        match serde_json::to_string_pretty(&snippet) {
            Ok(text) => println!("{text}"),
            Err(err) => {
                eprintln!("[WinAtlas MCP] 生成配置片段失败: {err}");
                std::process::exit(1);
            }
        }
        return;
    }

    // 标准 MCP stdio 服务模式（无桌面窗口，stdout 专用于 JSON-RPC 2.0 报文，日志仅输出到 stderr）
    if args.iter().any(|a| a == "--mcp") {
        let catalog_dir = args
            .windows(2)
            .find(|w| w[0] == "--catalog-dir")
            .map(|w| std::path::PathBuf::from(&w[1]));
        if let Err(err) = win_software_mgr::mcp::run_stdio_server(catalog_dir) {
            eprintln!("[WinAtlas MCP] 服务异常退出: {err}");
            std::process::exit(1);
        }
        return;
    }

    // 命令行诊断模式：快速打印本机真实扫描汇总（用于冒烟验收与脚本联动）
    if args.iter().any(|a| a == "--scan-summary") {
        run_cli_summary(args.iter().any(|a| a == "--verbose"));
        return;
    }

    // 命令行全盘目录树测速与空间守恒诊断模式：--scan-volume <路径或盘符>
    if let Some(target) = args
        .windows(2)
        .find(|w| w[0] == "--scan-volume")
        .map(|w| w[1].clone())
    {
        run_cli_volume_scan(&target);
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

fn run_cli_volume_scan(target: &str) {
    use std::path::Path;
    use win_software_mgr::fs_tree::{
        WalkOptions, compute_volume_accounting, list_local_fixed_drives, walk_directory_to_tree,
    };

    println!("=== WinAtlas 全盘紧凑目录树测速与空间守恒诊断 ===");
    println!("本机固定磁盘:");
    for d in list_local_fixed_drives() {
        println!(
            "  {} [{} / {}] 已用 {} / 总计 {} (可用 {})",
            d.root_path,
            if d.label.is_empty() { "未命名" } else { &d.label },
            if d.file_system.is_empty() { "未知" } else { &d.file_system },
            format_bytes(d.used_bytes),
            format_bytes(d.total_bytes),
            format_bytes(d.free_bytes),
        );
    }

    let opts = if win_software_mgr::fs_tree::is_volume_root_path(target) {
        WalkOptions::for_volume()
    } else {
        WalkOptions::default()
    };
    let tree = walk_directory_to_tree(Path::new(target), &opts);
    let acc = compute_volume_accounting(&tree);
    println!("\n扫描目标: {}", acc.root_path);
    println!("扫描后端: {}", acc.backend_name);
    println!("总耗时: {} ms", acc.scan_duration_ms);
    println!(
        "节点总数: {} (文件 {}, 目录 {})",
        acc.total_nodes, acc.total_files, acc.total_dirs
    );
    println!(
        "紧凑树内存占用: {} (单节点平均 {:.1} B)",
        format_bytes(acc.memory_footprint_bytes as u64),
        if acc.total_nodes > 0 {
            acc.memory_footprint_bytes as f64 / acc.total_nodes as f64
        } else {
            0.0
        }
    );
    println!("实测扫描总量: {}", format_bytes(acc.scanned_bytes));
    println!(
        "硬链接去重: {} 份重复引用，避免虚高 {}",
        acc.hardlink_dedup_count,
        format_bytes(acc.hardlink_saved_bytes)
    );
    println!(
        "跳过目录联接/重解析点: {} 处，无权限受保护目录: {} 处",
        acc.reparse_skipped_count, acc.access_denied_dirs
    );
    if acc.is_volume_root {
        println!(
            "卷空间核对: 卷已用 {} = 实测扫描 {} + 无权限/元数据差额 {}{}",
            format_bytes(acc.volume_used_bytes),
            format_bytes(acc.scanned_bytes),
            format_bytes(acc.protected_or_metadata_bytes),
            if acc.sparse_or_compressed_excess_bytes > 0 {
                format!(
                    "（稀疏/压缩逻辑超出 {}）",
                    format_bytes(acc.sparse_or_compressed_excess_bytes)
                )
            } else {
                String::new()
            }
        );
    }
    if let Some(root_id) = tree.root_id() {
        println!("\n顶层占用前 10 项:");
        for child_id in tree.children_sorted_by_size(root_id).into_iter().take(10) {
            if let Some(node) = tree.node(child_id) {
                println!(
                    "  {:>10} | {:>7} 文件 | {}",
                    format_bytes(node.subtree_size),
                    node.subtree_files,
                    tree.node_name(child_id)
                );
            }
        }
    }
}
