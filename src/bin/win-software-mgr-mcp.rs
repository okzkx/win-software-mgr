//! 电脑应用管理（WinAtlas）纯 Rust 无头入口（零 Tauri / 零 WebView2 / 零 GPUI 依赖）：
//! - `--mcp` 或无 CLI 诊断子命令时启动标准 stdio JSON-RPC 2.0 MCP 服务；
//! - 支持 `--mcp-config-snippet`、`--scan-summary [--verbose]`、`--scan-volume <盘符>`、`--version`。

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use win_software_mgr::catalog::git_store::GitCatalogStore;
use win_software_mgr::format::format_bytes;
use win_software_mgr::scanner::run_full_scan;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("win-software-mgr-mcp {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    // 打印可直接粘贴进 Agy（Antigravity）及其他标准本地 MCP 客户端的配置 JSON 片段
    if args.iter().any(|a| a == "--mcp-config-snippet") {
        let exe = std::env::current_exe()
            .unwrap_or_else(|_| PathBuf::from("win-software-mgr-mcp.exe"));
        let snippet = win_software_mgr::mcp::build_mcp_config_snippet(&exe);
        match serde_json::to_string_pretty(&snippet) {
            Ok(text) => {
                println!("{text}");
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("[WinAtlas MCP] 生成配置片段失败: {err}");
                return ExitCode::FAILURE;
            }
        }
    }

    // 命令行诊断模式：快速打印本机真实扫描汇总
    if args.iter().any(|a| a == "--scan-summary") {
        run_cli_summary(args.iter().any(|a| a == "--verbose"));
        return ExitCode::SUCCESS;
    }

    // 命令行全盘目录树测速与空间守恒诊断模式：--scan-volume <路径或盘符>
    if let Some(target) = extract_arg_value(&args, "--scan-volume") {
        run_cli_volume_scan(&target);
        return ExitCode::SUCCESS;
    }

    // 默认或显式 --mcp：进入标准 stdio MCP + SEP-1865 MCP App 服务模式
    let cfg = win_software_mgr::mcp::McpAppRuntimeConfig {
        plugin_root: extract_arg_value(&args, "--plugin-root").map(PathBuf::from),
        data_dir: extract_arg_value(&args, "--data_dir")
            .or_else(|| extract_arg_value(&args, "--data-dir"))
            .or_else(|| extract_arg_value(&args, "--state-dir"))
            .map(PathBuf::from),
        catalog_dir: extract_arg_value(&args, "--catalog-dir").map(PathBuf::from),
        app_html_override: extract_arg_value(&args, "--app-html").map(PathBuf::from),
    };
    if let Err(err) = win_software_mgr::mcp::run_stdio_server_with_config(cfg) {
        eprintln!("[WinAtlas MCP] 服务异常退出: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// 解析命令行键值参数，自动过滤宿主展开后的空串（如 `--data_dir=`）防止误写当前工作目录
fn extract_arg_value(args: &[String], flag: &str) -> Option<String> {
    let prefix = format!("{flag}=");
    for i in 0..args.len() {
        if args[i] == flag {
            let next = args.get(i + 1)?.trim();
            if !next.is_empty() && !next.starts_with("--") {
                return Some(next.to_string());
            }
            return None;
        }
        if let Some(rest) = args[i].strip_prefix(&prefix) {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
            return None;
        }
    }
    None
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
        println!("\n--- 调试：孤立软件残留（前20最大） ---");
        for u in report
            .file_units
            .iter()
            .filter(|u| {
                matches!(
                    u.ownership,
                    FileOwnership::NonApp {
                        category: NonAppCategory::OrphanedAppResidue,
                        ..
                    }
                )
            })
            .take(20)
        {
            println!(
                "  {} | {} | {} | {}",
                u.name,
                format_bytes(u.size_bytes),
                u.root_label,
                u.path
            );
        }
    }
}

fn run_cli_volume_scan(target: &str) {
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
}
