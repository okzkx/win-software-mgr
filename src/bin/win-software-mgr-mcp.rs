//! 电脑应用管理（WinAtlas）纯 Rust 无头 MCP + CLI 统一入口（零 Tauri / 零 WebView2 / 零 GPUI 依赖）：
//! - 默认或传入 `--mcp`：启动标准 stdio JSON-RPC 2.0 MCP 与 SEP-1865 MCP App 服务；
//! - 支持 `--help`、`--version`、`--self-check [--json]`、`--mcp-config-snippet`；
//! - 支持纯无头 CLI 子命令：`scan [--json]`、`apps [--json]`、`folders [--filter all|apps|residue|custom] [--json]`，
//!   同时兼容历史 `--scan-summary [--verbose]` 与 `--scan-volume <盘符>` 诊断参数。

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::json;

use win_software_mgr::catalog::git_store::GitCatalogStore;
use win_software_mgr::format::format_bytes;
use win_software_mgr::fs_tree::{list_local_fixed_drives, probe_fast_channels};
use win_software_mgr::prefs::resolve_default_prefs_dir;
use win_software_mgr::scanner::run_full_scan;
use win_software_mgr::service::folder_groups::query_app_folders;
use win_software_mgr::service::{ListAppFoldersReq, ListAppsReq, WinAtlasService};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--help" || a == "-h" || a == "help") {
        print_help();
        return ExitCode::SUCCESS;
    }

    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("win-software-mgr-mcp {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    let as_json = args.iter().any(|a| a == "--json");
    let data_dir = extract_arg_value(&args, "--data_dir")
        .or_else(|| extract_arg_value(&args, "--data-dir"))
        .or_else(|| extract_arg_value(&args, "--state-dir"))
        .map(PathBuf::from);
    let catalog_dir = extract_arg_value(&args, "--catalog-dir").map(PathBuf::from);

    if args.iter().any(|a| a == "--self-check") {
        return run_cli_self_check(catalog_dir, data_dir, as_json);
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

    // 业务子命令分流（位于首个非 `--` 位置参数）
    if let Some(subcmd) = first_positional_arg(&args) {
        match subcmd {
            "scan" => {
                return run_cli_scan(catalog_dir, data_dir, as_json, args.iter().any(|a| a == "--verbose"));
            }
            "apps" => {
                return run_cli_apps(&args, catalog_dir, data_dir, as_json);
            }
            "folders" => {
                return run_cli_folders(&args, catalog_dir, data_dir, as_json);
            }
            other => {
                eprintln!("[WinAtlas CLI] 未知子命令: {other}（运行 --help 查看可用命令）");
                return ExitCode::FAILURE;
            }
        }
    }

    // 兼容历史命令行诊断参数：快速打印本机真实扫描汇总
    if args.iter().any(|a| a == "--scan-summary") {
        return run_cli_scan(catalog_dir, data_dir, as_json, args.iter().any(|a| a == "--verbose"));
    }

    // 命令行全盘目录树测速与空间守恒诊断模式：--scan-volume <路径或盘符>
    if let Some(target) = extract_arg_value(&args, "--scan-volume") {
        run_cli_volume_scan(&target);
        return ExitCode::SUCCESS;
    }

    // 默认或显式 --mcp：进入标准 stdio MCP + SEP-1865 MCP App 服务模式
    let cfg = win_software_mgr::mcp::McpAppRuntimeConfig {
        plugin_root: extract_arg_value(&args, "--plugin-root").map(PathBuf::from),
        data_dir,
        catalog_dir,
        app_html_override: extract_arg_value(&args, "--app-html").map(PathBuf::from),
    };
    if let Err(err) = win_software_mgr::mcp::run_stdio_server_with_config(cfg) {
        eprintln!("[WinAtlas MCP] 服务异常退出: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn print_help() {
    println!(
        "电脑应用管理（WinAtlas）纯 Rust 无头 MCP & CLI v{}\n\n\
用法:\n\
  win-software-mgr-mcp [--mcp] [--plugin-root <DIR>] [--data_dir <DIR>] [--catalog-dir <DIR>]\n\
  win-software-mgr-mcp --self-check [--json] [--data-dir <DIR>] [--catalog-dir <DIR>]\n\
  win-software-mgr-mcp scan [--json] [--verbose] [--catalog-dir <DIR>]\n\
  win-software-mgr-mcp apps [--query <KW>] [--limit <N>] [--json]\n\
  win-software-mgr-mcp folders [--filter all|apps|residue|custom] [--query <KW>] [--sort size_desc|count_desc|path_asc] [--json]\n\
  win-software-mgr-mcp --mcp-config-snippet\n\
  win-software-mgr-mcp --scan-volume <DRIVE_OR_DIR>\n\n\
通用选项:\n\
  -h, --help            打印本帮助信息\n\
  -V, --version         打印版本号\n\
  --self-check          检查数据目录、Git 清册、本地盘符与极速通道状态\n\
  --json                以机器可读 JSON 输出子命令结果\n\
  --data-dir / --state-dir <DIR>  覆盖偏好存储目录（默认共享 %LOCALAPPDATA%\\WinAtlas\\desktop）\n\
  --catalog-dir <DIR>   覆盖 Git 清册目录（默认共享 %LOCALAPPDATA%\\WinAtlas\\catalog）",
        env!("CARGO_PKG_VERSION")
    );
}

fn first_positional_arg(args: &[String]) -> Option<&str> {
    const FLAGS_WITH_VALUE: &[&str] = &[
        "--plugin-root",
        "--data_dir",
        "--data-dir",
        "--state-dir",
        "--catalog-dir",
        "--app-html",
        "--scan-volume",
        "--filter",
        "--query",
        "--sort",
        "--limit",
    ];
    let mut i = 1usize;
    while i < args.len() {
        let a = args[i].as_str();
        if FLAGS_WITH_VALUE.contains(&a) {
            i += 2;
            continue;
        }
        if a.starts_with('-') {
            i += 1;
            continue;
        }
        return Some(a);
    }
    None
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

fn run_cli_self_check(
    catalog_dir: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    as_json: bool,
) -> ExitCode {
    let Ok(svc) = WinAtlasService::new(catalog_dir, None, data_dir) else {
        eprintln!("[WinAtlas CLI] 初始化业务服务失败");
        return ExitCode::FAILURE;
    };
    let drives = list_local_fixed_drives();
    let fast = probe_fast_channels(drives.first().map(|d| d.root_path.as_str()));
    let prefs = svc.get_preferences();
    let default_prefs = resolve_default_prefs_dir();
    let sharing_native = svc.prefs_dir() == default_prefs.as_path();

    if as_json {
        let payload = json!({
            "ok": true,
            "version": env!("CARGO_PKG_VERSION"),
            "catalogDir": svc.catalog_dir().to_string_lossy(),
            "cacheDir": svc.cache_dir().to_string_lossy(),
            "prefsDir": svc.prefs_dir().to_string_lossy(),
            "sharingNativePrefs": sharing_native,
            "theme": prefs.theme.as_str(),
            "uiZoom": prefs.ui_zoom,
            "fixedDrives": drives.iter().map(|d| &d.root_path).collect::<Vec<_>>(),
            "fastChannel": fast,
        });
        println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
    } else {
        println!("WinAtlas 自检通过 (v{})", env!("CARGO_PKG_VERSION"));
        println!("  Git 清册目录 : {}", svc.catalog_dir().display());
        println!("  索引缓存目录 : {}", svc.cache_dir().display());
        println!(
            "  偏好配置目录 : {} ({})",
            svc.prefs_dir().display(),
            if sharing_native { "共享原生目录" } else { "自定义隔离目录" }
        );
        println!(
            "  当前偏好     : theme={}, uiZoom={:.0}%",
            prefs.theme.as_str(),
            prefs.ui_zoom * 100.0
        );
        println!("  固定磁盘数   : {}", drives.len());
        println!("  扫描通道     : {}", fast.summary_label);
    }
    ExitCode::SUCCESS
}

fn load_scope_and_rules(
    catalog_dir: Option<&Path>,
) -> (
    win_software_mgr::model::ScanScopeConfig,
    win_software_mgr::model::UserRules,
) {
    let store = match catalog_dir {
        Some(dir) => GitCatalogStore::open(dir.to_path_buf()).ok(),
        None => GitCatalogStore::open_default().ok(),
    };
    let config = store
        .as_ref()
        .map(GitCatalogStore::load_config)
        .unwrap_or_default();
    let rules = store
        .as_ref()
        .map(GitCatalogStore::load_rules)
        .unwrap_or_default();
    (config, rules)
}

fn run_cli_scan(
    catalog_dir: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    as_json: bool,
    verbose: bool,
) -> ExitCode {
    let (config, rules) = load_scope_and_rules(catalog_dir.as_deref());
    let report = run_full_scan(&config, &rules);

    if as_json {
        let Ok(svc) = WinAtlasService::new(catalog_dir, None, data_dir) else {
            return ExitCode::FAILURE;
        };
        svc.inject_report_for_test(report);
        let overview = svc.get_overview();
        println!(
            "{}",
            serde_json::to_string_pretty(&overview).unwrap_or_else(|_| "null".to_string())
        );
        return ExitCode::SUCCESS;
    }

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
    ExitCode::SUCCESS
}

fn run_cli_apps(
    args: &[String],
    catalog_dir: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    as_json: bool,
) -> ExitCode {
    let (config, rules) = load_scope_and_rules(catalog_dir.as_deref());
    let report = run_full_scan(&config, &rules);
    let Ok(svc) = WinAtlasService::new(catalog_dir, None, data_dir) else {
        return ExitCode::FAILURE;
    };
    svc.inject_report_for_test(report);
    let limit = extract_arg_value(args, "--limit")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(50);
    let res = svc.list_apps(&ListAppsReq {
        query: extract_arg_value(args, "--query"),
        limit: Some(limit),
        ..Default::default()
    });
    if as_json {
        println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
    } else {
        println!(
            "=== 已识别应用（共 {} 个 · {}）===",
            res.total_matched,
            format_bytes(res.total_bytes)
        );
        for app in &res.items {
            println!(
                "  {:<28} | {:>10} | {}",
                app.name,
                format_bytes(app.display_bytes),
                app.install_location.as_deref().unwrap_or("仅注册表记录")
            );
        }
    }
    ExitCode::SUCCESS
}

fn run_cli_folders(
    args: &[String],
    catalog_dir: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    as_json: bool,
) -> ExitCode {
    let _ = data_dir;
    let (config, rules) = load_scope_and_rules(catalog_dir.as_deref());
    let report = run_full_scan(&config, &rules);
    let req = ListAppFoldersReq {
        kind_filter: extract_arg_value(args, "--filter"),
        folder_key: None,
        query: extract_arg_value(args, "--query"),
        sort_by: extract_arg_value(args, "--sort"),
    };
    let res = query_app_folders(&report, &config, &rules, &req);
    if as_json {
        println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
    } else {
        println!(
            "=== 按文件夹分类（{} 个文件夹 · {} 应用 · {} 残留）===",
            res.total_folders, res.total_apps, res.total_residue_units
        );
        for g in &res.groups {
            println!(
                "\n[{}] {} 应用 / {} 残留 · {}",
                g.folder_path,
                g.app_count,
                g.residue_count,
                format_bytes(g.total_bytes)
            );
            for a in g.apps.iter().take(12) {
                println!("  • {} ({})", a.name, format_bytes(a.display_bytes));
            }
            for u in g.residue_units.iter().take(12) {
                println!("  ! [残留] {} ({})", u.name, format_bytes(u.size_bytes));
            }
        }
    }
    ExitCode::SUCCESS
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
