//! WinAtlas MCP（Model Context Protocol）本机 stdio 服务模块。

pub mod protocol;
pub mod resources_prompts;
pub mod server;
pub mod session;
pub mod tools_catalog;
pub mod tools_cleanup;
pub mod tools_organize;
pub mod tools_readonly;
pub mod tools_ui;

use std::io::{self, BufReader};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub use protocol::McpAppRuntimeConfig;
pub use server::McpServer;
pub use session::McpSession;

/// 生成适用于 Agy（Antigravity）及其他标准本地 MCP 客户端的 stdio 配置 JSON 片段
/// （通过 serde_json 严格转义含中文或空格的 Windows 路径，绝不改动用户本机配置文件）
pub fn build_mcp_config_snippet(exe_path: &Path) -> Value {
    let exe_str = exe_path
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();
    json!({
        "mcpServers": {
            "winatlas": {
                "command": exe_str,
                "args": ["--mcp"],
                "description": "电脑应用管理（WinAtlas）本机 Windows 软件与全盘文件归属分析、可撤销归档整理与 Windows 回收站安全清理 MCP 服务（无需管理员权限即可常规分析，绝不静默永久删除）"
            }
        }
    })
}

/// 以标准 stdio 模式运行 MCP 服务器，直到标准输入关闭（EOF）优雅退出
pub fn run_stdio_server(catalog_dir_override: Option<PathBuf>) -> io::Result<()> {
    run_stdio_server_with_config(McpAppRuntimeConfig {
        catalog_dir: catalog_dir_override,
        ..Default::default()
    })
}

/// 按完整 SEP-1865 / CLI 配置运行标准 stdio MCP 服务器（同时支持 AI 治理工具与 app-platform / AGY 右侧内嵌）
pub fn run_stdio_server_with_config(cfg: McpAppRuntimeConfig) -> io::Result<()> {
    let session = match cfg.catalog_dir.clone() {
        Some(dir) => {
            let cache_dir = dir.join("cache");
            McpSession::new_with_dirs(dir, cache_dir)
        }
        None => McpSession::new_default(),
    };
    let mut server = McpServer::new_with_config(session, cfg);
    eprintln!(
        "[WinAtlas MCP] 服务已启动（stdio + SEP-1865 MCP App 模式，版本 {}）",
        env!("CARGO_PKG_VERSION")
    );
    let stdin = io::stdin();
    let stdout = io::stdout();
    let reader = BufReader::new(stdin.lock());
    let writer = stdout.lock();
    server.run_stdio_loop(reader, writer)?;
    eprintln!("[WinAtlas MCP] 标准输入已关闭，服务正常退出");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use serde_json::{Value, json};
    use tempfile::TempDir;

    use super::*;
    use crate::mcp::protocol::error_codes;

    #[test]
    fn mcp_handshake_tools_list_and_errors_follow_jsonrpc() {
        let tmp = TempDir::new().unwrap();
        let catalog_dir = tmp.path().join("nonexistent_catalog");
        let cache_dir = tmp.path().join("nonexistent_cache");
        let mut server = McpServer::new(McpSession::new_with_dirs(
            catalog_dir.clone(),
            cache_dir.clone(),
        ));

        let input = [
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-03-26",
                    "capabilities": {},
                    "clientInfo": { "name": "test-client", "version": "1.0" }
                }
            })
            .to_string(),
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            })
            .to_string(),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "ping"
            })
            .to_string(),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/list"
            })
            .to_string(),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "unknown/method"
            })
            .to_string(),
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {}
            })
            .to_string(),
            "{invalid json".to_string(),
        ]
        .join("\n");

        let mut output = Vec::new();
        server
            .run_stdio_loop(Cursor::new(input.as_bytes()), &mut output)
            .unwrap();

        let out_str = String::from_utf8(output).unwrap();
        let lines: Vec<Value> = out_str
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).expect("stdout 每行必须为合法 JSON-RPC"))
            .collect();

        // 7 条输入含 1 条 notification，应恰好输出 6 条响应
        assert_eq!(lines.len(), 6);
        assert_eq!(lines[0]["id"], 1);
        assert_eq!(lines[0]["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(lines[0]["result"]["serverInfo"]["name"], "winatlas");

        assert_eq!(lines[1]["id"], 2);
        assert!(lines[1]["result"].is_object());

        assert_eq!(lines[2]["id"], 3);
        assert!(lines[2]["result"]["tools"].is_array());

        assert_eq!(lines[3]["id"], 4);
        assert_eq!(lines[3]["error"]["code"], error_codes::METHOD_NOT_FOUND);

        assert_eq!(lines[4]["id"], 5);
        assert_eq!(lines[4]["error"]["code"], error_codes::INVALID_PARAMS);

        assert_eq!(lines[5]["error"]["code"], error_codes::PARSE_ERROR);

        // 严格只读验证：未创建任何清册或缓存目录
        assert!(!catalog_dir.exists());
        assert!(!cache_dir.exists());
    }

    fn build_mock_report() -> crate::model::ScanReport {
        use std::collections::BTreeMap;
        use crate::format::normalize_path_key;
        use crate::model::{
            AppRecord, FileOwnership, FileSample, FileUnit, FunctionCategory, InstallSource,
            NonAppCategory, ScanRootKind, UserRules,
        };
        use crate::scanner::{populate_identity_tokens, recompute_report};

        let mut vscode = AppRecord {
            id: "vs-code".to_string(),
            name: "Visual Studio Code".to_string(),
            version: Some("1.96.0".to_string()),
            publisher: Some("Microsoft Corporation".to_string()),
            install_source: InstallSource::RegistryUser,
            function_category: FunctionCategory::OtherApps,
            function_overridden: false,
            function_reason: String::new(),
            install_location: Some(r"C:\Users\Demo\AppData\Local\Programs\Microsoft VS Code".into()),
            executable_path: Some(
                r"C:\Users\Demo\AppData\Local\Programs\Microsoft VS Code\Code.exe".into(),
            ),
            icon_path: None,
            icon_index: 0,
            uninstall_command: None,
            install_date: Some("20260101".to_string()),
            estimated_registry_bytes: Some(400_000_000),
            attributed_bytes: 0,
            attributed_file_count: 0,
            attributed_unit_ids: Vec::new(),
            role_bytes: BTreeMap::new(),
            shortcuts: vec![r"C:\Users\Demo\Desktop\VS Code.lnk".into()],
            identity_tokens: Vec::new(),
            git_info: None,
        };
        populate_identity_tokens(&mut vscode);

        let mut steam = AppRecord {
            id: "steam".to_string(),
            name: "Steam".to_string(),
            version: Some("2.10".to_string()),
            publisher: Some("Valve".to_string()),
            install_source: InstallSource::RegistrySystem,
            function_category: FunctionCategory::OtherApps,
            function_overridden: false,
            function_reason: String::new(),
            install_location: Some(r"D:\Steam".into()),
            executable_path: Some(r"D:\Steam\steam.exe".into()),
            icon_path: None,
            icon_index: 0,
            uninstall_command: None,
            install_date: None,
            estimated_registry_bytes: None,
            attributed_bytes: 0,
            attributed_file_count: 0,
            attributed_unit_ids: Vec::new(),
            role_bytes: BTreeMap::new(),
            shortcuts: Vec::new(),
            identity_tokens: Vec::new(),
            git_info: None,
        };
        populate_identity_tokens(&mut steam);

        let old_ts = chrono::Utc::now().timestamp() - 90 * 86_400;
        let fresh_ts = chrono::Utc::now().timestamp() - 2 * 86_400;

        let make_unit = |path: &str,
                         name: &str,
                         is_dir: bool,
                         root_kind: ScanRootKind,
                         size: u64,
                         ext: Option<&str>,
                         ts: i64| FileUnit {
            id: normalize_path_key(path),
            name: name.to_string(),
            path: path.to_string(),
            is_dir,
            root_kind,
            root_label: root_kind.label().to_string(),
            size_bytes: size,
            file_count: if is_dir { 20 } else { 1 },
            dir_count: if is_dir { 3 } else { 0 },
            modified_timestamp: Some(ts),
            dominant_extension: ext.map(str::to_string),
            extension_counts: ext.map(|e| vec![(e.to_string(), 10)]).unwrap_or_default(),
            top_files: vec![FileSample {
                relative_path: name.to_string(),
                size_bytes: size,
                extension: ext.unwrap_or("").to_string(),
            }],
            git_info: None,
            pe_product_name: None,
            pe_company_name: None,
            has_executable: ext == Some("exe"),
            has_cache_or_log_signals: name.to_ascii_lowercase().contains("cache"),
            has_save_data_signals: false,
            has_credential_signals: false,
            has_access_denied: false,
            ownership: FileOwnership::NonApp {
                category: NonAppCategory::Uncategorized,
                confidence: 0,
                reason: String::new(),
                associated_app: None,
            },
        };

        let units = vec![
            make_unit(
                r"C:\Users\Demo\AppData\Local\Programs\Microsoft VS Code",
                "Microsoft VS Code",
                true,
                ScanRootKind::UserPrograms,
                350 * 1024 * 1024,
                Some("dll"),
                fresh_ts,
            ),
            make_unit(
                r"D:\Steam",
                "Steam",
                true,
                ScanRootKind::AppInstallLocation,
                900 * 1024 * 1024,
                Some("exe"),
                fresh_ts,
            ),
            make_unit(
                r"C:\Users\Demo\AppData\Local\OldUninstalledTool",
                "OldUninstalledTool",
                true,
                ScanRootKind::AppDataLocal,
                250 * 1024 * 1024,
                Some("dat"),
                old_ts,
            ),
            make_unit(
                r"C:\Users\Demo\Downloads\OldSetup_v1.2.exe",
                "OldSetup_v1.2.exe",
                false,
                ScanRootKind::Downloads,
                180 * 1024 * 1024,
                Some("exe"),
                old_ts,
            ),
            make_unit(
                r"C:\Users\Demo\Downloads\DesignDoc.pdf",
                "DesignDoc.pdf",
                false,
                ScanRootKind::Downloads,
                12 * 1024 * 1024,
                Some("pdf"),
                old_ts,
            ),
        ];

        recompute_report(
            vec![vscode, steam],
            units,
            &[],
            &UserRules::default(),
            vec!["MockRoot".to_string()],
            15,
        )
    }

    fn call_tool(server: &mut McpServer, name: &str, args: Value) -> Value {
        let req = json!({
            "jsonrpc": "2.0",
            "id": 100,
            "method": "tools/call",
            "params": {
                "name": name,
                "arguments": args
            }
        })
        .to_string();
        let resp = server.handle_raw_line(&req).expect("必须返回响应");
        assert!(resp.error.is_none(), "不应返回 JSON-RPC 协议错误: {:?}", resp.error);
        resp.result.expect("必须包含 result")
    }

    #[test]
    fn readonly_space_apps_and_cleanup_tools_match_report_and_paginate() {
        let tmp = TempDir::new().unwrap();
        let catalog_dir = tmp.path().join("cat");
        let cache_dir = tmp.path().join("cache");

        // 1. 未扫描时查询应给出清晰 SCAN_REQUIRED 引导且不崩溃
        let mut empty_server = McpServer::new(McpSession::new_with_dirs(
            catalog_dir.clone(),
            cache_dir.clone(),
        ));
        let guide = call_tool(&mut empty_server, "winatlas_space_overview", json!({}));
        assert_eq!(guide["isError"], true);
        assert_eq!(guide["structuredContent"]["code"], "SCAN_REQUIRED");

        // 盘符状态查询不依赖扫描，可直接返回本机固定盘符信息
        let drives_res = call_tool(&mut empty_server, "winatlas_get_drives_and_status", json!({}));
        assert_eq!(drives_res["isError"], false);
        assert_eq!(drives_res["structuredContent"]["session_scan"]["has_report"], false);

        // 2. 注入模拟报告验证汇总数字、分页、详情与清理候选
        let report = build_mock_report();
        let expected_attr = report.total_attributed_bytes;
        let expected_non_app = report.total_non_app_bytes;
        let mut server = McpServer::new(
            McpSession::new_with_dirs(catalog_dir.clone(), cache_dir.clone()).with_report(report),
        );

        let overview = call_tool(&mut server, "winatlas_space_overview", json!({ "top_n": 2 }));
        assert_eq!(overview["isError"], false);
        let ov = &overview["structuredContent"];
        assert_eq!(ov["total_attributed_bytes"], expected_attr);
        assert_eq!(ov["total_non_app_bytes"], expected_non_app);
        assert_eq!(ov["top_apps"].as_array().unwrap().len(), 2);
        // 按体积降序，Steam (900MB) 应排在 VS Code (350MB) 前面
        assert_eq!(ov["top_apps"][0]["id"], "steam");

        // 分页与排序测试
        let page1 = call_tool(
            &mut server,
            "winatlas_list_apps",
            json!({ "sort_by": "name", "offset": 0, "limit": 1 }),
        );
        assert_eq!(page1["structuredContent"]["total_matched"], 2);
        assert_eq!(page1["structuredContent"]["has_more"], true);
        assert_eq!(page1["structuredContent"]["items"][0]["id"], "steam");

        let dev_only = call_tool(
            &mut server,
            "winatlas_list_apps",
            json!({ "function_category": "development" }),
        );
        assert_eq!(dev_only["structuredContent"]["total_matched"], 1);
        assert_eq!(dev_only["structuredContent"]["items"][0]["id"], "vs-code");

        // 应用详情测试
        let detail = call_tool(
            &mut server,
            "winatlas_get_app_detail",
            json!({ "app_name": "Visual Studio Code" }),
        );
        assert_eq!(detail["isError"], false);
        assert_eq!(detail["structuredContent"]["id"], "vs-code");
        assert_eq!(detail["structuredContent"]["total_attributed_units"], 1);

        // 清理候选测试（默认只返回孤立残留/安装包/缓存，不包含 PDF 文档）
        let candidates = call_tool(
            &mut server,
            "winatlas_find_cleanup_candidates",
            json!({ "min_size_mb": 100, "older_than_days": 30 }),
        );
        assert_eq!(candidates["isError"], false);
        let cand_items = candidates["structuredContent"]["items"].as_array().unwrap();
        assert_eq!(cand_items.len(), 2);
        assert_eq!(cand_items[0]["name"], "OldUninstalledTool");
        assert_eq!(cand_items[1]["name"], "OldSetup_v1.2.exe");

        // 开启 include_all_non_app 且降低阈值后，个人文档也能按需被查出并带有保留提示
        let all_old = call_tool(
            &mut server,
            "winatlas_find_cleanup_candidates",
            json!({ "min_size_mb": 10, "older_than_days": 30, "include_all_non_app": true }),
        );
        assert_eq!(all_old["structuredContent"]["total_candidates"], 3);

        // 全程严格零写入验证
        assert!(!catalog_dir.exists());
        assert!(!cache_dir.exists());
    }

    #[test]
    fn readonly_disk_tree_search_explain_and_git_diff_work_without_writes() {
        use crate::catalog::git_store::GitCatalogStore;
        use crate::classifier::convergence::converge_volume_tree;
        use crate::fs_tree::{FsTree, node_flags};
        use crate::model::{ScanScopeConfig, UserRules};
        use crate::scanner::anchors::AuthorityAnchorSet;

        let tmp = TempDir::new().unwrap();
        let catalog_dir = tmp.path().join("catalog");
        let cache_dir = tmp.path().join("cache");

        // 1. 先构造基线报告并落盘一笔 Git 快照（仅作为前置历史状态）
        let store = GitCatalogStore::open(catalog_dir.clone()).unwrap();
        let baseline_report = build_mock_report();
        store
            .save_snapshot_and_commit(
                &baseline_report,
                &UserRules::default(),
                &ScanScopeConfig::default(),
                Some("初始基线快照"),
            )
            .unwrap();
        let commits_before = store.list_commits(10);
        assert_eq!(commits_before.len(), 1);

        // 2. 构造带紧凑全盘目录树的新报告（多了一个模拟盘符与大文件）
        let mut current_report = build_mock_report();
        let mut tree = FsTree::new(r"Z:\", 1_760_000_000);
        let root = tree.root_id().unwrap();
        let softs = tree.add_child(root, "Softwares", 0, 1_760_000_001, node_flags::IS_DIR);
        let steam_dir = tree.add_child(softs, "Steam", 0, 1_760_000_002, node_flags::IS_DIR);
        tree.add_child(steam_dir, "steam.exe", 50 * 1024 * 1024, 1_760_000_003, 0);
        let docs = tree.add_child(root, "Docs", 0, 1_760_000_004, node_flags::IS_DIR);
        tree.add_child(docs, "Handbook.pdf", 8 * 1024 * 1024, 1_760_000_005, 0);
        tree.recompute_aggregates();

        let mut anchors = AuthorityAnchorSet::default();
        if let Some(assoc) = crate::scanner::file_associations::parse_open_command_association(
            "pdf",
            "MSEdgePDF",
            None,
            Some("Microsoft Edge"),
        ) {
            anchors.file_associations.insert("pdf".to_string(), assoc);
        }
        let graph = converge_volume_tree(
            tree,
            &mut current_report.apps,
            &anchors,
            &UserRules::default(),
        );
        current_report.volume_conservations.push(graph.conservation.clone());
        current_report.volume_graphs.push(graph);
        current_report.total_non_app_bytes += 8 * 1024 * 1024;

        let expected_diff = store.compute_diff_against_latest(&current_report);

        let mut server = McpServer::new(
            McpSession::new_with_dirs(catalog_dir.clone(), cache_dir).with_report(current_report),
        );

        // 3. 测试目录树浏览（大小写不敏感 + 按体积排序 + 占比 + 分页）
        let root_browse = call_tool(
            &mut server,
            "winatlas_browse_disk_tree",
            json!({ "path": "z:\\", "limit": 10 }),
        );
        assert_eq!(root_browse["isError"], false);
        let children = root_browse["structuredContent"]["children"]
            .as_array()
            .unwrap();
        assert_eq!(children.len(), 2);
        assert_eq!(children[0]["name"], "Softwares");
        assert_eq!(children[1]["name"], "Docs");

        let sub_browse = call_tool(
            &mut server,
            "winatlas_browse_disk_tree",
            json!({ "path": "z:\\softwares\\steam" }),
        );
        assert_eq!(sub_browse["isError"], false);
        assert_eq!(sub_browse["structuredContent"]["children"][0]["name"], "steam.exe");

        // 4. 测试跨卷单文件检索
        let search_res = call_tool(
            &mut server,
            "winatlas_search_files",
            json!({ "query": "handbook.pdf", "only_files": true }),
        );
        assert_eq!(search_res["isError"], false);
        let hits = search_res["structuredContent"]["items"].as_array().unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["path"], r"Z:\Docs\Handbook.pdf");

        // 5. 测试单文件归属证据链反查（含默认打开软件标注）
        let explain_res = call_tool(
            &mut server,
            "winatlas_explain_path",
            json!({ "path": r"z:\docs\handbook.pdf" }),
        );
        assert_eq!(explain_res["isError"], false);
        let chain = explain_res["structuredContent"]["evidence_chain"]
            .as_array()
            .unwrap();
        assert!(chain.len() >= 3);
        assert!(
            chain
                .iter()
                .any(|s| s.as_str().is_some_and(|t| t.contains("Microsoft Edge")))
        );

        // 6. 测试 Git 历史与差异对比（与 GitCatalogStore::compute_diff_against_latest 完全一致）
        let git_res = call_tool(
            &mut server,
            "winatlas_git_history_and_diff",
            json!({ "commit_limit": 5 }),
        );
        assert_eq!(git_res["isError"], false);
        assert_eq!(git_res["structuredContent"]["commits"].as_array().unwrap().len(), 1);
        assert_eq!(
            git_res["structuredContent"]["diff_against_latest"]["non_app_bytes_delta"],
            expected_diff.non_app_bytes_delta
        );

        // 确认未新增任何 Git 提交或未提交变更
        assert_eq!(store.list_commits(10).len(), 1);
        assert!(!store.has_uncommitted_changes());
    }

    #[test]
    fn catalog_tools_update_rules_scope_recompute_and_commit_snapshot() {
        use crate::catalog::git_store::GitCatalogStore;

        let tmp = TempDir::new().unwrap();
        let catalog_dir = tmp.path().join("catalog_write");
        let cache_dir = tmp.path().join("cache");

        let mut server = McpServer::new(
            McpSession::new_with_dirs(catalog_dir.clone(), cache_dir)
                .with_report(build_mock_report()),
        );

        // 1. 非法分类或不存在的应用 ID 应报错且不污染 rules.toml
        let bad_cat = call_tool(
            &mut server,
            "winatlas_set_app_category",
            json!({ "app_id": "vs-code", "function_category": "not_a_category" }),
        );
        assert_eq!(bad_cat["isError"], true);
        assert_eq!(bad_cat["structuredContent"]["code"], "INVALID_FUNCTION_CATEGORY");

        let bad_app = call_tool(
            &mut server,
            "winatlas_set_app_category",
            json!({ "app_id": "no-such-app", "function_category": "gaming" }),
        );
        assert_eq!(bad_app["isError"], true);
        assert_eq!(bad_app["structuredContent"]["code"], "APP_NOT_FOUND");
        assert!(!catalog_dir.join("rules.toml").exists());

        // 2. 合法修改分类与备注，立即零读盘刷新内存汇总
        let ok_cat = call_tool(
            &mut server,
            "winatlas_set_app_category",
            json!({
                "app_id": "vs-code",
                "function_category": "ai_and_automation",
                "note": "主力研发与 AI 编辑器"
            }),
        );
        assert_eq!(ok_cat["isError"], false);
        assert_eq!(ok_cat["structuredContent"]["recomputed_in_memory"], true);
        assert_eq!(
            ok_cat["structuredContent"]["current_app"]["function_category"],
            "ai_and_automation"
        );

        let detail = call_tool(&mut server, "winatlas_get_app_detail", json!({ "app_id": "vs-code" }));
        assert_eq!(detail["structuredContent"]["function_category"], "ai_and_automation");
        assert_eq!(detail["structuredContent"]["user_note"], "主力研发与 AI 编辑器");

        // 3. 把原本的孤立软件残留手动归属到 Steam，并标记一个多应用容器目录
        let path_rule = call_tool(
            &mut server,
            "winatlas_set_path_rule",
            json!({
                "action": "assign_app",
                "path": r"C:\Users\Demo\AppData\Local\OldUninstalledTool",
                "app_id": "steam"
            }),
        );
        assert_eq!(path_rule["isError"], false);
        assert!(
            path_rule["structuredContent"]["after_owner"]
                .as_str()
                .unwrap()
                .contains("Steam")
        );

        let container_res = call_tool(
            &mut server,
            "winatlas_set_path_rule",
            json!({ "action": "mark_container", "path": r"D:\Softwares" }),
        );
        assert_eq!(container_res["isError"], false);

        // 4. 更新扫描范围并落盘 config.toml
        let scope_res = call_tool(
            &mut server,
            "winatlas_update_scan_scope",
            json!({
                "add_drives": ["d:"],
                "add_excluded_paths": [r"D:\Backups"],
                "prefer_fast_channel": false
            }),
        );
        assert_eq!(scope_res["isError"], false);
        assert_eq!(scope_res["structuredContent"]["config"]["full_scan_drives"][0], r"D:\");
        assert_eq!(scope_res["structuredContent"]["config"]["prefer_fast_channel"], false);

        // 5. 提交本地 Git 快照并通过 winatlas_git_history_and_diff 可见
        let commit_res = call_tool(
            &mut server,
            "winatlas_commit_snapshot",
            json!({ "note": "AI 协助整理清册规则" }),
        );
        assert_eq!(commit_res["isError"], false);
        assert_eq!(commit_res["structuredContent"]["pushed_to_remote"], false);

        let hist = call_tool(&mut server, "winatlas_git_history_and_diff", json!({}));
        assert_eq!(hist["structuredContent"]["commits"].as_array().unwrap().len(), 1);
        assert!(
            hist["structuredContent"]["commits"][0]["message"]
                .as_str()
                .unwrap()
                .contains("AI 协助整理清册规则")
        );

        // 6. 导出 Markdown 报告
        let export = call_tool(&mut server, "winatlas_export_report", json!({}));
        assert_eq!(export["isError"], false);
        let export_path = export["structuredContent"]["export_path"].as_str().unwrap();
        assert!(std::path::Path::new(export_path).is_file());

        // 校验落盘 rules.toml 真实生效
        let store = GitCatalogStore::open(catalog_dir).unwrap();
        let saved_rules = store.load_rules();
        assert!(saved_rules.app_function_overrides.contains_key("vs-code"));
        assert!(saved_rules.container_directories.contains(&r"d:\softwares".to_string()));
    }

    #[test]
    fn organize_two_phase_plan_execute_guard_and_undo_work_in_sandbox() {
        let tmp = TempDir::new().unwrap();
        let catalog_dir = tmp.path().join("catalog");
        let cache_dir = tmp.path().join("cache");
        let sandbox = tmp.path().join("Downloads");
        let archive = tmp.path().join("Archive");
        std::fs::create_dir_all(&sandbox).unwrap();
        std::fs::create_dir_all(&archive).unwrap();

        // 准备沙箱文件、子目录与一个已存在的同名目标文件
        let f_setup = sandbox.join("old_tool_setup.exe");
        let d_assets = sandbox.join("LooseAssets");
        let f_conflict = sandbox.join("exists.txt");
        let dst_conflict = archive.join("exists.txt");
        std::fs::create_dir_all(&d_assets).unwrap();
        std::fs::write(&f_setup, b"installer-payload").unwrap();
        std::fs::write(d_assets.join("readme.md"), b"hello assets").unwrap();
        std::fs::write(&f_conflict, b"new-content").unwrap();
        std::fs::write(&dst_conflict, b"keep-existing").unwrap();

        let mut server = McpServer::new(McpSession::new_with_dirs(catalog_dir.clone(), cache_dir));

        // 1. 未经预览直接执行必须被拒
        let no_plan = call_tool(
            &mut server,
            "winatlas_execute_organize",
            json!({ "plan_id": "fake-id", "digest": "0000", "user_confirmed": true }),
        );
        assert_eq!(no_plan["isError"], true);
        assert_eq!(no_plan["structuredContent"]["code"], "PLAN_NOT_FOUND");

        // 2. 生成混合预览计划（含合法文件、合法目录、同名冲突文件、系统禁区路径）
        let plan_res = call_tool(
            &mut server,
            "winatlas_plan_organize",
            json!({
                "items": [
                    {
                        "source_path": f_setup.to_string_lossy(),
                        "destination_dir": archive.join("Installers").to_string_lossy()
                    },
                    {
                        "source_path": d_assets.to_string_lossy(),
                        "destination_dir": archive.to_string_lossy()
                    },
                    {
                        "source_path": f_conflict.to_string_lossy(),
                        "destination_dir": archive.to_string_lossy()
                    },
                    {
                        "source_path": r"C:\Windows\System32\notepad.exe",
                        "destination_dir": archive.to_string_lossy()
                    }
                ]
            }),
        );
        assert_eq!(plan_res["isError"], false);
        let plan_data = &plan_res["structuredContent"];
        assert_eq!(plan_data["allowed_count"], 2);
        assert_eq!(plan_data["blocked_count"], 2);
        assert_eq!(plan_data["items"][2]["block_code"], "DESTINATION_EXISTS");
        assert_eq!(plan_data["items"][3]["block_code"], "SYSTEM_PATH_PROTECTED");

        // 预览阶段零改盘
        assert!(f_setup.exists());
        assert!(d_assets.exists());

        let plan_id = plan_data["plan_id"].as_str().unwrap().to_string();
        let digest = plan_data["digest"].as_str().unwrap().to_string();

        // 3. 未确认或摘要不匹配必须拒绝执行
        let unconfirmed = call_tool(
            &mut server,
            "winatlas_execute_organize",
            json!({ "plan_id": plan_id, "digest": digest, "user_confirmed": false }),
        );
        assert_eq!(unconfirmed["isError"], true);
        assert_eq!(unconfirmed["structuredContent"]["code"], "USER_CONFIRMATION_REQUIRED");

        let bad_digest = call_tool(
            &mut server,
            "winatlas_execute_organize",
            json!({ "plan_id": plan_id, "digest": "tampered", "user_confirmed": true }),
        );
        assert_eq!(bad_digest["isError"], true);
        assert_eq!(bad_digest["structuredContent"]["code"], "PLAN_DIGEST_MISMATCH");

        // 4. 正确确认执行
        let exec_res = call_tool(
            &mut server,
            "winatlas_execute_organize",
            json!({ "plan_id": plan_id, "digest": digest, "user_confirmed": true }),
        );
        assert_eq!(exec_res["isError"], false);
        assert_eq!(exec_res["structuredContent"]["succeeded_count"], 2);
        assert_eq!(exec_res["structuredContent"]["skipped_count"], 2);
        assert_eq!(exec_res["structuredContent"]["failed_count"], 0);

        let moved_setup = archive.join("Installers").join("old_tool_setup.exe");
        let moved_assets = archive.join("LooseAssets");
        assert!(!f_setup.exists());
        assert!(moved_setup.is_file());
        assert!(!d_assets.exists());
        assert!(moved_assets.join("readme.md").is_file());
        // 同名冲突目标完好未被覆盖
        assert_eq!(std::fs::read(&dst_conflict).unwrap(), b"keep-existing");
        assert!(f_conflict.exists());

        // 一次性计划不可重放
        let replay = call_tool(
            &mut server,
            "winatlas_execute_organize",
            json!({ "plan_id": plan_id, "digest": digest, "user_confirmed": true }),
        );
        assert_eq!(replay["isError"], true);
        assert_eq!(replay["structuredContent"]["code"], "PLAN_NOT_FOUND");

        // 5. 一键撤销搬回原路径
        let undo_res = call_tool(
            &mut server,
            "winatlas_undo_organize",
            json!({ "batch_id": plan_id }),
        );
        assert_eq!(undo_res["isError"], false);
        assert_eq!(undo_res["structuredContent"]["succeeded_count"], 2);
        assert!(f_setup.is_file());
        assert_eq!(std::fs::read(&f_setup).unwrap(), b"installer-payload");
        assert!(d_assets.join("readme.md").is_file());
        assert!(!moved_setup.exists());
        assert!(!moved_assets.exists());

        // 校验审计日志同时记录了归档与撤销
        let records = server.session().audit_log_store().read_by_batch(&plan_id);
        assert_eq!(records.len(), 4);
    }

    #[test]
    fn cleanup_mcp_tools_enforce_two_phase_guard_recycle_bin_and_audit_query() {
        let tmp = TempDir::new().unwrap();
        let catalog_dir = tmp.path().join("catalog");
        let cache_dir = tmp.path().join("cache");

        let cache_file = tmp.path().join("shader_cache_old.tmp");
        let git_repo = tmp.path().join("ImportantRepo");
        std::fs::write(&cache_file, b"regenerable-cache-payload").unwrap();
        std::fs::create_dir_all(git_repo.join(".git")).unwrap();

        let mut server = McpServer::new(McpSession::new_with_dirs(catalog_dir, cache_dir));

        // 1. 绕过预览直接执行必须被拒
        let bypass = call_tool(
            &mut server,
            "winatlas_execute_cleanup",
            json!({
                "plan_id": "non-existent",
                "digest": "0000",
                "user_confirmed": true,
                "confirmation_note": "尝试绕过"
            }),
        );
        assert_eq!(bypass["isError"], true);
        assert_eq!(bypass["structuredContent"]["code"], "PLAN_NOT_FOUND");

        // 2. 仅包含禁区与未放行高风险资产的计划不可执行
        let blocked_plan = call_tool(
            &mut server,
            "winatlas_plan_cleanup",
            json!({
                "paths": [
                    r"C:\Windows\System32",
                    git_repo.to_string_lossy()
                ]
            }),
        );
        assert_eq!(blocked_plan["isError"], false);
        assert_eq!(blocked_plan["structuredContent"]["allowed_count"], 0);
        assert_eq!(blocked_plan["structuredContent"]["blocked_count"], 2);
        let b_id = blocked_plan["structuredContent"]["plan_id"].as_str().unwrap();
        let b_dg = blocked_plan["structuredContent"]["digest"].as_str().unwrap();
        let exec_blocked = call_tool(
            &mut server,
            "winatlas_execute_cleanup",
            json!({
                "plan_id": b_id,
                "digest": b_dg,
                "user_confirmed": true,
                "confirmation_note": "即使确认也不得清理禁区"
            }),
        );
        assert_eq!(exec_blocked["isError"], true);
        assert_eq!(exec_blocked["structuredContent"]["code"], "NO_ALLOWED_ITEMS");

        // 3. 混合预览（1 个合法缓存 + 1 个系统禁区）
        let plan_res = call_tool(
            &mut server,
            "winatlas_plan_cleanup",
            json!({
                "paths": [
                    cache_file.to_string_lossy(),
                    r"C:\Windows\win.ini"
                ]
            }),
        );
        assert_eq!(plan_res["isError"], false);
        assert_eq!(plan_res["structuredContent"]["allowed_count"], 1);
        assert_eq!(plan_res["structuredContent"]["blocked_count"], 1);
        let plan_id = plan_res["structuredContent"]["plan_id"].as_str().unwrap().to_string();
        let digest = plan_res["structuredContent"]["digest"].as_str().unwrap().to_string();

        // 篡改摘要/缺确认说明/未确认全部拒绝且零文件受损
        let bad_dg = call_tool(
            &mut server,
            "winatlas_execute_cleanup",
            json!({
                "plan_id": plan_id,
                "digest": "tampered",
                "user_confirmed": true,
                "confirmation_note": "确认"
            }),
        );
        assert_eq!(bad_dg["isError"], true);
        assert_eq!(bad_dg["structuredContent"]["code"], "PLAN_DIGEST_MISMATCH");

        let no_note = call_tool(
            &mut server,
            "winatlas_execute_cleanup",
            json!({
                "plan_id": plan_id,
                "digest": digest,
                "user_confirmed": true,
                "confirmation_note": "   "
            }),
        );
        assert_eq!(no_note["isError"], true);
        assert_eq!(no_note["structuredContent"]["code"], "CONFIRMATION_NOTE_REQUIRED");
        assert!(cache_file.exists());

        // 4. 合法两阶段确认执行 -> 真实移入 Windows 回收站
        let exec_ok = call_tool(
            &mut server,
            "winatlas_execute_cleanup",
            json!({
                "plan_id": plan_id,
                "digest": digest,
                "user_confirmed": true,
                "confirmation_note": "用户确认清理沙箱临时缓存到回收站"
            }),
        );
        assert_eq!(exec_ok["isError"], false);
        assert_eq!(exec_ok["structuredContent"]["succeeded_count"], 1);
        assert_eq!(exec_ok["structuredContent"]["skipped_count"], 1);
        assert!(!cache_file.exists());
        assert!(git_repo.exists());

        // 5. 查询审计日志核验记录与释放体积准确
        let log_res = call_tool(
            &mut server,
            "winatlas_cleanup_audit_log",
            json!({ "operation_kind": "recycle_clean", "batch_id": plan_id }),
        );
        assert_eq!(log_res["isError"], false);
        assert_eq!(log_res["structuredContent"]["total_records"], 1);
        assert_eq!(
            log_res["structuredContent"]["items"][0]["target_path"],
            "Windows 回收站"
        );
    }

    #[test]
    fn resources_and_prompts_endpoints_return_safety_policy_and_workflows() {
        let tmp = TempDir::new().unwrap();
        let mut server = McpServer::new(McpSession::new_with_dirs(
            tmp.path().join("cat"),
            tmp.path().join("cache"),
        ));

        let send = |srv: &mut McpServer, method: &str, params: Value| -> Value {
            let req = json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": method,
                "params": params
            })
            .to_string();
            let resp = srv.handle_raw_line(&req).unwrap();
            assert!(resp.error.is_none(), "unexpected error: {:?}", resp.error);
            resp.result.unwrap()
        };

        let r_list = send(&mut server, "resources/list", json!({}));
        let resources = r_list["resources"].as_array().unwrap();
        assert_eq!(resources.len(), 3);
        assert_eq!(resources[0]["uri"], "ui://winatlas/app.html");
        assert_eq!(resources[0]["mimeType"], "text/html;profile=mcp-app");

        let policy = send(
            &mut server,
            "resources/read",
            json!({ "uri": "winatlas://guide/safety-policy" }),
        );
        assert!(
            policy["contents"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Windows 回收站")
        );

        let summary = send(
            &mut server,
            "resources/read",
            json!({ "uri": "winatlas://status/summary" }),
        );
        let summary_json: Value =
            serde_json::from_str(summary["contents"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(summary_json["session_scan"]["has_report"], false);

        let p_list = send(&mut server, "prompts/list", json!({}));
        assert_eq!(p_list["prompts"].as_array().unwrap().len(), 3);

        let p_get = send(
            &mut server,
            "prompts/get",
            json!({
                "name": "smart_organize_folder",
                "arguments": { "target_folder": r"D:\Downloads" }
            }),
        );
        assert!(
            p_get["messages"][0]["content"]["text"]
                .as_str()
                .unwrap()
                .contains(r"D:\Downloads")
        );
    }

    #[test]
    fn mcp_config_snippet_escapes_spaces_and_chinese_paths_validly() {
        let path = Path::new(r"D:\我的 工具\Win Atlas\win-software-mgr.exe");
        let snippet = build_mcp_config_snippet(path);
        let serialized = serde_json::to_string_pretty(&snippet).unwrap();
        let reparsed: Value = serde_json::from_str(&serialized).unwrap();
        assert_eq!(
            reparsed["mcpServers"]["winatlas"]["command"],
            r"D:\我的 工具\Win Atlas\win-software-mgr.exe"
        );
        assert_eq!(reparsed["mcpServers"]["winatlas"]["args"], json!(["--mcp"]));
    }

    #[test]
    fn step7_3_unified_overview_cleanup_dedup_search_bloat_and_slim_payload() {
        use crate::classifier::convergence::converge_volume_tree;
        use crate::fs_tree::{FsTree, node_flags};
        use crate::mcp::protocol::ToolCallResult;
        use crate::model::{AppRecord, FunctionCategory, InstallSource, UserRules};
        use crate::scanner::anchors::AuthorityAnchorSet;
        use crate::scanner::{populate_identity_tokens, recompute_report};

        let now = chrono::Utc::now().timestamp();
        let old_ts = now - 60 * 86_400;

        // 构造模拟 C:\ 树：200 个小 cache_file 排在前面，大体积 NVIDIA\DXCache 与 Unity\cache 排在后面
        let mut tree = FsTree::new(r"C:\", now);
        let root = tree.root_id().unwrap();

        let spam = tree.add_child(root, "TinyCacheSpam", 0, now, node_flags::IS_DIR);
        for i in 0..200 {
            tree.add_child(spam, &format!("cache_item_{i:03}.tmp"), 1024, now, 0);
        }

        let users = tree.add_child(root, "Users", 0, now, node_flags::IS_DIR);
        let demo = tree.add_child(users, "demo", 0, now, node_flags::IS_DIR);
        let appdata = tree.add_child(demo, "AppData", 0, now, node_flags::IS_DIR);
        let local = tree.add_child(appdata, "Local", 0, now, node_flags::IS_DIR);

        let nv = tree.add_child(local, "NVIDIA", 0, now, node_flags::IS_DIR);
        let dxcache = tree.add_child(nv, "DXCache", 0, now, node_flags::IS_DIR);
        tree.add_child(dxcache, "big_shader.bin", 600 * 1024 * 1024, now, 0);

        let unity = tree.add_child(local, "Unity", 0, now, node_flags::IS_DIR);
        let ucache = tree.add_child(unity, "cache", 0, now, node_flags::IS_DIR);
        tree.add_child(ucache, "big_pkg.bin", 550 * 1024 * 1024, now, 0);

        // Unity 沉睡项目 Library/
        let ws = tree.add_child(root, "Workspace", 0, old_ts, node_flags::IS_DIR);
        let uproj = tree.add_child(ws, "DormantGame", 0, old_ts, node_flags::IS_DIR);
        tree.add_child(uproj, "Assets", 0, old_ts, node_flags::IS_DIR);
        tree.add_child(uproj, "ProjectSettings", 0, old_ts, node_flags::IS_DIR);
        let ulib = tree.add_child(uproj, "Library", 0, old_ts, node_flags::IS_DIR);
        tree.add_child(ulib, "shader_db.bin", 120 * 1024 * 1024, old_ts, 0);

        // 回收站独立账本
        let rb = tree.add_child(root, "$Recycle.Bin", 0, now, node_flags::IS_DIR);
        let sid = tree.add_child(rb, "S-1-5-21", 0, now, node_flags::IS_DIR);
        tree.add_child(sid, "$R999.iso", 200 * 1024 * 1024, now, 0);

        tree.recompute_aggregates();

        let mut nv_app = AppRecord {
            id: "nvidia-driver".to_string(),
            name: "NVIDIA Graphics Driver".to_string(),
            version: None,
            publisher: Some("NVIDIA Corporation".to_string()),
            install_source: InstallSource::RegistrySystem,
            function_category: FunctionCategory::SecurityAndDrivers,
            function_overridden: false,
            function_reason: String::new(),
            install_location: Some(r"C:\Program Files\NVIDIA Corporation\Display".to_string()),
            executable_path: None,
            icon_path: None,
            icon_index: 0,
            uninstall_command: None,
            install_date: None,
            estimated_registry_bytes: None,
            attributed_bytes: 0,
            attributed_file_count: 0,
            attributed_unit_ids: Vec::new(),
            role_bytes: Default::default(),
            shortcuts: Vec::new(),
            identity_tokens: Vec::new(),
            git_info: None,
        };
        populate_identity_tokens(&mut nv_app);

        let mut unity_app = AppRecord {
            id: "unity6".to_string(),
            name: "Unity 6000.1.0f1".to_string(),
            version: None,
            publisher: Some("Unity Technologies".to_string()),
            install_source: InstallSource::RegistrySystem,
            function_category: FunctionCategory::CreativeAndDesign,
            function_overridden: false,
            function_reason: String::new(),
            install_location: Some(r"C:\Program Files\Unity\Hub\Editor\6000.1.0f1".to_string()),
            executable_path: None,
            icon_path: None,
            icon_index: 0,
            uninstall_command: None,
            install_date: None,
            estimated_registry_bytes: None,
            attributed_bytes: 0,
            attributed_file_count: 0,
            attributed_unit_ids: Vec::new(),
            role_bytes: Default::default(),
            shortcuts: Vec::new(),
            identity_tokens: Vec::new(),
            git_info: None,
        };
        populate_identity_tokens(&mut unity_app);

        let mut apps = vec![nv_app, unity_app];
        let graph = converge_volume_tree(
            tree,
            &mut apps,
            &AuthorityAnchorSet::default(),
            &UserRules::default(),
        );
        let expected_vol_bytes = graph.conservation.scanned_total_bytes;

        let mut report = recompute_report(apps, vec![], &[], &UserRules::default(), vec![], 5);
        report.volume_conservations.push(graph.conservation.clone());
        report.volume_graphs.push(graph);

        let tmp = TempDir::new().unwrap();
        let mut server = McpServer::new(
            McpSession::new_with_dirs(tmp.path().join("cat"), tmp.path().join("cache"))
                .with_report(report),
        );

        // 1. 全盘总览与 volume_conservations 精确字节一致
        let ov = call_tool(&mut server, "winatlas_space_overview", json!({ "top_n": 5 }));
        assert_eq!(ov["isError"], false);
        assert_eq!(ov["structuredContent"]["scope_mode"], "full_volume");
        assert_eq!(ov["structuredContent"]["total_bytes"], expected_vol_bytes);
        assert_eq!(
            ov["structuredContent"]["total_recycle_bin_bytes"],
            200 * 1024 * 1024
        );

        // 2. 清理候选纳入应用缓存（DXCache/Unity cache）、零 Forbidden、无父子双计
        let cands = call_tool(
            &mut server,
            "winatlas_find_cleanup_candidates",
            json!({ "drive": "C:", "risk_level": "low_regenerable", "min_size_mb": 100 }),
        );
        assert_eq!(cands["isError"], false);
        let items = cands["structuredContent"]["items"].as_array().unwrap();
        assert!(
            items.iter().any(|i| i["path"].as_str().unwrap().ends_with("DXCache")),
            "应包含 NVIDIA\\DXCache 应用缓存: {items:?}"
        );
        assert!(
            items.iter().any(|i| i["path"].as_str().unwrap().ends_with(r"Unity\cache")),
            "应包含 Unity\\cache 应用缓存: {items:?}"
        );
        assert!(
            items.iter().all(|i| i["risk_level"] != "forbidden"),
            "清理候选不得包含 Forbidden 禁区"
        );

        // 3. 搜索先过滤后截断：即使前面有 200 个小 cache_item，搜 cache + only_dirs + min_size_mb=500 必须全部命中
        let search_dirs = call_tool(
            &mut server,
            "winatlas_search_files",
            json!({ "query": "cache", "only_dirs": true, "min_size_mb": 500, "limit": 10 }),
        );
        assert_eq!(search_dirs["isError"], false);
        let s_items = search_dirs["structuredContent"]["items"].as_array().unwrap();
        assert_eq!(s_items.len(), 2, "应准确命中 DXCache 与 Unity\\cache 两个 >=500MB 目录");

        // 4. 空关键词直出全盘 Top 最大单文件排行
        let top_files = call_tool(
            &mut server,
            "winatlas_search_files",
            json!({ "drive": "C:\\", "only_files": true, "limit": 3 }),
        );
        assert_eq!(top_files["isError"], false);
        let t_items = top_files["structuredContent"]["items"].as_array().unwrap();
        assert_eq!(t_items[0]["name"], "big_shader.bin");
        assert_eq!(t_items[1]["name"], "big_pkg.bin");

        // 5. 专项只读工具 winatlas_find_dev_and_duplicate_bloat
        let bloat = call_tool(
            &mut server,
            "winatlas_find_dev_and_duplicate_bloat",
            json!({ "dev_cache_min_mb": 50, "include_duplicates": false }),
        );
        assert_eq!(bloat["isError"], false);
        assert_eq!(bloat["structuredContent"]["dev_caches"].as_array().unwrap().len(), 1);
        assert_eq!(
            bloat["structuredContent"]["summary_totals"]["recycle_bin_total_bytes"],
            200 * 1024 * 1024
        );

        // 6. 响应去重瘦身校验：默认响应体积相对旧版双份 JSON 降幅 >= 40%
        let sample_payload = json!({
            "items": (0..40).map(|i| json!({
                "path": format!(r"D:\Workspace\Project{i}\target\debug\deps\artifact_{i}.rlib"),
                "size_bytes": 104_857_600u64,
                "owner_label": "非应用 · 临时与缓存文件",
                "reason": "开发构建中间缓存，可随时一键重建"
            })).collect::<Vec<_>>()
        });
        let res = ToolCallResult::success("共检索到 40 条开发构建缓存记录。", sample_payload);
        let legacy_len = serde_json::to_string(&res.to_mcp_value_with_mode(true))
            .unwrap()
            .len();
        let slim_len = serde_json::to_string(&res.to_mcp_value_with_mode(false))
            .unwrap()
            .len();
        let reduction_pct = (legacy_len - slim_len) as f64 / legacy_len as f64 * 100.0;
        assert!(
            reduction_pct >= 40.0,
            "响应去重瘦身降幅应 >= 40%，实际：{reduction_pct:.1}% (legacy={legacy_len}, slim={slim_len})"
        );
    }

    #[test]
    fn empty_data_dir_falls_back_to_shared_native_prefs_dir() {
        let tmp = TempDir::new().unwrap();
        let session = McpSession::new_with_dirs(tmp.path().join("cat"), tmp.path().join("cache"));
        let server = McpServer::new_with_config(
            session,
            McpAppRuntimeConfig {
                data_dir: Some(PathBuf::from("   ")),
                ..Default::default()
            },
        );
        assert_eq!(
            server.ui_service().prefs_dir(),
            crate::prefs::resolve_default_prefs_dir().as_path(),
            "空 data_dir 必须回落到共享原生偏好目录，绝不写入当前工作目录"
        );
    }
}
