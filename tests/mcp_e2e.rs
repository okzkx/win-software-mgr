//! 真实子进程 `win-software-mgr --mcp` 端到端集成测试（6.4.3）。
//!
//! 真正拉起编译后的 `win-software-mgr.exe --mcp --catalog-dir <temp>` 子进程，
//! 通过标准输入/输出管道完整走通：
//! 握手 -> 资源/提示词 -> 盘符状态 -> 扫描与空间总览 -> 目录树钻取与单文件反查
//! -> 改归属规则并提交本地 Git 快照 -> 两阶段文件归档与一键撤销
//! -> 两阶段清理预览与确认移入回收站 -> 审计日志与 Git 历史对比 -> EOF 优雅退出。

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};
use tempfile::TempDir;

struct McpChildClient {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl McpChildClient {
    fn spawn(catalog_dir: &std::path::Path) -> Self {
        let bin = env!("CARGO_BIN_EXE_win-software-mgr-mcp");
        let mut child = Command::new(bin)
            .args(["--mcp", "--catalog-dir"])
            .arg(catalog_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("启动 win-software-mgr-mcp --mcp 子进程失败");

        let stdin = child.stdin.take().expect("获取子进程 stdin 失败");
        let stdout = BufReader::new(child.stdout.take().expect("获取子进程 stdout 失败"));
        Self {
            child,
            stdin: Some(stdin),
            stdout,
            next_id: 1,
        }
    }

    fn send_notification(&mut self, method: &str, params: Value) {
        let line = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        })
        .to_string();
        let stdin = self.stdin.as_mut().expect("stdin 已关闭");
        writeln!(stdin, "{line}").expect("写入通知失败");
        stdin.flush().expect("flush 失败");
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let (result, _notifs) = self.request_collecting_notifications(method, params);
        result
    }

    fn request_collecting_notifications(&mut self, method: &str, params: Value) -> (Value, Vec<Value>) {
        let id = self.next_id;
        self.next_id += 1;
        let line = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        })
        .to_string();
        let stdin = self.stdin.as_mut().expect("stdin 已关闭");
        writeln!(stdin, "{line}").expect("写入请求失败");
        stdin.flush().expect("flush 失败");

        let mut notifications = Vec::new();
        loop {
            let mut resp_line = String::new();
            let n = self
                .stdout
                .read_line(&mut resp_line)
                .expect("读取子进程 stdout 响应失败");
            assert!(n > 0, "子进程在响应 method={method} 前提前关闭了 stdout");

            let parsed: Value = serde_json::from_str(resp_line.trim()).unwrap_or_else(|e| {
                panic!("stdout 必须为纯净 JSON-RPC 帧，解析失败: {e}; 原始输出: {resp_line:?}")
            });
            assert_eq!(parsed["jsonrpc"], "2.0");

            // 服务端在长操作期间发出的 notifications/progress 帧没有 id 字段
            if parsed.get("id").is_none() {
                notifications.push(parsed);
                continue;
            }

            assert_eq!(parsed["id"], id);
            assert!(
                parsed.get("error").is_none(),
                "method={method} 返回了意外的 JSON-RPC 错误: {:?}",
                parsed["error"]
            );
            return (parsed["result"].clone(), notifications);
        }
    }

    fn call_tool(&mut self, name: &str, args: Value) -> Value {
        self.request(
            "tools/call",
            json!({
                "name": name,
                "arguments": args
            }),
        )
    }

    fn shutdown_and_wait(mut self) -> std::process::ExitStatus {
        // 关闭 stdin 触发服务端 EOF 优雅退出
        drop(self.stdin.take());
        self.child.wait().expect("等待 MCP 子进程退出失败")
    }
}

#[test]
fn real_mcp_subprocess_runs_full_governance_lifecycle_and_exits_cleanly() {
    let tmp = TempDir::new().unwrap();
    let catalog_dir = tmp.path().join("isolated_catalog");
    let sandbox_root = tmp.path().join("SandboxDisk");
    let archive_dir = tmp.path().join("SandboxArchive");
    std::fs::create_dir_all(&sandbox_root).unwrap();
    std::fs::create_dir_all(&archive_dir).unwrap();

    // 在沙箱内布置典型样本：待归档安装包、待清理缓存文件、受保护 Git 源码仓库
    let setup_file = sandbox_root.join("OldDemoSetup.exe");
    let cache_file = sandbox_root.join("shader_dump.tmp");
    let git_repo = sandbox_root.join("MyLocalRepo");
    std::fs::write(&setup_file, b"demo-installer-binary").unwrap();
    std::fs::write(&cache_file, b"temporary-shader-cache-bytes").unwrap();
    std::fs::create_dir_all(git_repo.join(".git")).unwrap();
    std::fs::write(git_repo.join("main.rs"), b"fn main() {}").unwrap();

    let mut client = McpChildClient::spawn(&catalog_dir);

    // 1. 握手与能力发现
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "agy-e2e-harness", "version": "1.0.0" }
        }),
    );
    assert_eq!(init["serverInfo"]["name"], "winatlas");
    assert!(init["capabilities"]["tools"].is_object());
    assert!(init["capabilities"]["resources"].is_object());
    assert!(init["capabilities"]["prompts"].is_object());
    client.send_notification("notifications/initialized", json!({}));

    let tools_list = client.request("tools/list", json!({}));
    let all_tools = tools_list["tools"].as_array().unwrap();
    let ai_tools_count = all_tools
        .iter()
        .filter(|t| {
            t["name"]
                .as_str()
                .is_some_and(|n| n.starts_with("winatlas_"))
        })
        .count();
    assert_eq!(
        ai_tools_count,
        22,
        "应完整保留全部 22 个 AI 磁盘治理工具（含 7.3.2 专项侦察工具）"
    );
    assert!(
        all_tools.iter().any(|t| {
            t["name"] == "open_winatlas"
                && t["_meta"]["ui"]["resourceUri"] == "ui://winatlas/app.html"
        }),
        "应注册 SEP-1865 入口工具 open_winatlas"
    );
    assert!(
        all_tools.iter().any(|t| t["name"] == "wa_ui_bootstrap"),
        "应注册应用内桥接工具 wa_ui_bootstrap"
    );

    // 2. 读取内置安全红线 Resource 与工作流 Prompt
    let policy = client.request(
        "resources/read",
        json!({ "uri": "winatlas://guide/safety-policy" }),
    );
    assert!(
        policy["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("两阶段确认")
    );
    let prompt = client.request(
        "prompts/get",
        json!({
            "name": "safe_cleanup_residues",
            "arguments": { "min_size_mb": "10" }
        }),
    );
    assert!(
        prompt["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("winatlas_plan_cleanup")
    );

    // 3. 查询盘符状态并针对沙箱目录树执行扫描（关闭缓存持久化、禁用加速通道确保测试确定性）
    let drives = client.call_tool("winatlas_get_drives_and_status", json!({}));
    assert_eq!(drives["isError"], false);

    let (scan, progress_notifs) = client.request_collecting_notifications(
        "tools/call",
        json!({
            "name": "winatlas_scan",
            "arguments": {
                "drives": [sandbox_root.to_string_lossy()],
                "use_cache": false,
                "prefer_fast_channel": false
            },
            "_meta": {
                "progressToken": "e2e-scan-progress-1"
            }
        }),
    );
    assert_eq!(scan["isError"], false);
    assert!(
        !progress_notifs.is_empty(),
        "传入 progressToken 后扫描应至少发出一条标准 notifications/progress 心跳"
    );
    assert!(
        progress_notifs.iter().all(|n| {
            n["method"] == "notifications/progress"
                && n["params"]["progressToken"] == "e2e-scan-progress-1"
        })
    );
    assert_eq!(
        scan["structuredContent"]["volume_conservations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        scan["structuredContent"]["volume_conservations"][0]["is_exact"],
        true
    );

    // 4. 空间总览（全盘口径一致）、目录树钻取、单文件检索（含无关键词 Top 排行）、专项侦察与归属证据链反查
    let overview = client.call_tool("winatlas_space_overview", json!({ "top_n": 5 }));
    assert_eq!(overview["isError"], false);
    assert_eq!(overview["structuredContent"]["scope_mode"], "full_volume");
    assert_eq!(
        overview["structuredContent"]["total_bytes"],
        scan["structuredContent"]["volume_conservations"][0]["scanned_total_bytes"]
    );
    // 验证响应报文瘦身：content[0].text 不再重复塞入整份 JSON 代码块
    assert!(
        !overview["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("```json"),
        "默认响应不应在 content[0].text 中重复序列化整份 JSON"
    );

    let top_files = client.call_tool(
        "winatlas_search_files",
        json!({ "only_files": true, "limit": 5 }),
    );
    assert_eq!(top_files["isError"], false);
    assert!(!top_files["structuredContent"]["items"].as_array().unwrap().is_empty());

    let bloat_res = client.call_tool(
        "winatlas_find_dev_and_duplicate_bloat",
        json!({ "dev_cache_min_mb": 1, "include_duplicates": false }),
    );
    assert_eq!(bloat_res["isError"], false);

    let tree = client.call_tool(
        "winatlas_browse_disk_tree",
        json!({ "path": sandbox_root.to_string_lossy() }),
    );
    assert_eq!(tree["isError"], false);
    assert!(
        tree["structuredContent"]["children"]
            .as_array()
            .unwrap()
            .len()
            >= 3
    );

    let search = client.call_tool(
        "winatlas_search_files",
        json!({ "query": "shader_dump.tmp", "only_files": true }),
    );
    assert_eq!(search["isError"], false);
    assert!(!search["structuredContent"]["items"].as_array().unwrap().is_empty());

    let explain = client.call_tool(
        "winatlas_explain_path",
        json!({ "path": cache_file.to_string_lossy() }),
    );
    assert_eq!(explain["isError"], false);
    assert!(!explain["structuredContent"]["evidence_chain"].as_array().unwrap().is_empty());

    // 5. 清册规则修改与本地 Git 快照提交
    let rule_res = client.call_tool(
        "winatlas_set_path_rule",
        json!({
            "action": "assign_non_app",
            "path": setup_file.to_string_lossy(),
            "non_app_category": "installers_and_images"
        }),
    );
    assert_eq!(rule_res["isError"], false);
    assert_eq!(rule_res["structuredContent"]["recomputed_in_memory"], true);

    let snap_res = client.call_tool(
        "winatlas_commit_snapshot",
        json!({ "note": "E2E 清理前基线快照" }),
    );
    assert_eq!(snap_res["isError"], false);

    // 6. 两阶段文件归档移动与一键撤销
    let org_plan = client.call_tool(
        "winatlas_plan_organize",
        json!({
            "items": [
                {
                    "source_path": setup_file.to_string_lossy(),
                    "destination_dir": archive_dir.to_string_lossy()
                },
                {
                    "source_path": r"C:\Windows\win.ini",
                    "destination_dir": archive_dir.to_string_lossy()
                }
            ]
        }),
    );
    assert_eq!(org_plan["isError"], false);
    assert_eq!(org_plan["structuredContent"]["allowed_count"], 1);
    assert_eq!(org_plan["structuredContent"]["blocked_count"], 1);

    let org_id = org_plan["structuredContent"]["plan_id"]
        .as_str()
        .unwrap()
        .to_string();
    let org_digest = org_plan["structuredContent"]["digest"]
        .as_str()
        .unwrap()
        .to_string();

    let org_exec = client.call_tool(
        "winatlas_execute_organize",
        json!({
            "plan_id": org_id,
            "digest": org_digest,
            "user_confirmed": true
        }),
    );
    assert_eq!(org_exec["isError"], false);
    assert_eq!(org_exec["structuredContent"]["succeeded_count"], 1);
    assert!(!setup_file.exists());
    assert!(archive_dir.join("OldDemoSetup.exe").is_file());

    let undo_res = client.call_tool("winatlas_undo_organize", json!({ "batch_id": org_id }));
    assert_eq!(undo_res["isError"], false);
    assert_eq!(undo_res["structuredContent"]["succeeded_count"], 1);
    assert!(setup_file.is_file());
    assert!(!archive_dir.join("OldDemoSetup.exe").exists());

    // 7. 两阶段安全清理到 Windows 回收站（.git 仓库被高风险保护拦截，缓存文件安全移入回收站）
    let clean_plan = client.call_tool(
        "winatlas_plan_cleanup",
        json!({
            "paths": [
                cache_file.to_string_lossy(),
                git_repo.to_string_lossy()
            ]
        }),
    );
    assert_eq!(clean_plan["isError"], false);
    assert_eq!(clean_plan["structuredContent"]["allowed_count"], 1);
    assert_eq!(clean_plan["structuredContent"]["blocked_count"], 1);

    let clean_id = clean_plan["structuredContent"]["plan_id"]
        .as_str()
        .unwrap()
        .to_string();
    let clean_digest = clean_plan["structuredContent"]["digest"]
        .as_str()
        .unwrap()
        .to_string();

    let clean_exec = client.call_tool(
        "winatlas_execute_cleanup",
        json!({
            "plan_id": clean_id,
            "digest": clean_digest,
            "user_confirmed": true,
            "confirmation_note": "E2E 自动测试确认移入回收站"
        }),
    );
    assert_eq!(clean_exec["isError"], false);
    assert_eq!(clean_exec["structuredContent"]["succeeded_count"], 1);
    assert!(!cache_file.exists());
    assert!(git_repo.join("main.rs").is_file());

    // 8. 审计日志与 Git 历史核验
    let audit = client.call_tool("winatlas_cleanup_audit_log", json!({ "limit": 20 }));
    assert_eq!(audit["isError"], false);
    // 1 条归档 + 1 条撤销 + 1 条回收站清理 = 3 条记录
    assert_eq!(audit["structuredContent"]["total_records"], 3);

    let git_hist = client.call_tool("winatlas_git_history_and_diff", json!({ "commit_limit": 10 }));
    assert_eq!(git_hist["isError"], false);
    assert!(!git_hist["structuredContent"]["commits"].as_array().unwrap().is_empty());

    // 9. 关闭标准输入，验证子进程优雅退出返回码 0
    let status = client.shutdown_and_wait();
    assert!(status.success(), "MCP 子进程退出码应为 0，实际: {status:?}");
}

#[test]
fn real_binary_mcp_config_snippet_outputs_valid_json() {
    let bin = env!("CARGO_BIN_EXE_win-software-mgr-mcp");
    let output = Command::new(bin)
        .arg("--mcp-config-snippet")
        .output()
        .expect("执行 --mcp-config-snippet 失败");
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).expect("输出应为 UTF-8");
    let parsed: Value = serde_json::from_str(&text).expect("配置片段应为严格合法 JSON");
    assert_eq!(parsed["mcpServers"]["winatlas"]["args"], json!(["--mcp"]));
    let cmd = parsed["mcpServers"]["winatlas"]["command"]
        .as_str()
        .unwrap();
    assert!(cmd.ends_with("win-software-mgr-mcp.exe"));
}

#[test]
fn real_mcp_subprocess_supports_sep1865_app_embed_and_isolated_data_dir() {
    let tmp = TempDir::new().unwrap();
    let plugin_root = tmp.path().join("plugin_root");
    let data_dir = tmp.path().join("isolated_plugin_data");
    let catalog_dir = tmp.path().join("isolated_catalog");
    std::fs::create_dir_all(plugin_root.join("dist")).unwrap();
    std::fs::write(
        plugin_root.join("dist").join("agy-app.html"),
        "<!doctype html><html><body>WINATLAS_EMBED_OK</body></html>",
    )
    .unwrap();

    // 校验仓库根目录 mcp_config.json 与 plugin.json 符合 app-platform 探测规范
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mcp_cfg: Value = serde_json::from_str(
        &std::fs::read_to_string(repo_root.join("mcp_config.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        mcp_cfg["mcpServers"]["winatlas"]["command"],
        "./target/release/win-software-mgr-mcp.exe"
    );
    let plugin_meta: Value = serde_json::from_str(
        &std::fs::read_to_string(repo_root.join("plugin.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(plugin_meta["id"], "win-software-mgr");

    let bin = env!("CARGO_BIN_EXE_win-software-mgr-mcp");
    let mut child = Command::new(bin)
        .args([
            "--mcp",
            &format!("--plugin-root={}", plugin_root.to_string_lossy()),
            &format!("--data_dir={}", data_dir.to_string_lossy()),
            &format!("--catalog-dir={}", catalog_dir.to_string_lossy()),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("启动 SEP-1865 MCP 子进程失败");

    let mut client = McpChildClient {
        stdin: Some(child.stdin.take().unwrap()),
        stdout: BufReader::new(child.stdout.take().unwrap()),
        child,
        next_id: 1,
    };

    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-11-21",
            "capabilities": {},
            "clientInfo": { "name": "app-platform", "version": "0.1.0" }
        }),
    );
    assert_eq!(init["protocolVersion"], "2025-11-21");
    client.send_notification("notifications/initialized", json!({}));

    // 1. resources/list 首位为 ui://winatlas/app.html，resources/read 精准返回单文件 HTML
    let res_list = client.request("resources/list", json!({}));
    assert_eq!(res_list["resources"][0]["uri"], "ui://winatlas/app.html");
    assert_eq!(
        res_list["resources"][0]["mimeType"],
        "text/html;profile=mcp-app"
    );

    let ui_html = client.request(
        "resources/read",
        json!({ "uri": "ui://winatlas/app.html" }),
    );
    assert!(
        ui_html["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("WINATLAS_EMBED_OK")
    );

    // 2. open_winatlas 与 wa_ui_* 工具调用并将偏好严格隔离到 --data_dir
    let open_res = client.call_tool("open_winatlas", json!({ "initialView": "tree" }));
    assert_eq!(open_res["isError"], false);
    assert_eq!(
        open_res["structuredContent"]["resourceUri"],
        "ui://winatlas/app.html"
    );

    let boot = client.call_tool("wa_ui_bootstrap", json!({}));
    assert_eq!(boot["isError"], false);
    let mut prefs = boot["structuredContent"]["data"]["preferences"].clone();
    assert_eq!(prefs["theme"], "light");

    prefs["theme"] = json!("dark");
    prefs["uiZoom"] = json!(1.2);
    let saved = client.call_tool("wa_ui_save_preferences", json!({ "prefs": prefs }));
    assert_eq!(saved["isError"], false);
    assert_eq!(saved["structuredContent"]["data"]["theme"], "dark");
    assert!(
        data_dir.join("preferences.json").is_file(),
        "内嵌模式偏好必须隔离写入 --data_dir"
    );

    let status = client.shutdown_and_wait();
    assert!(status.success());
}

#[test]
fn real_binary_headless_cli_help_version_self_check_and_empty_data_dir_guard() {
    let bin = env!("CARGO_BIN_EXE_win-software-mgr-mcp");
    let tmp = TempDir::new().unwrap();

    // 1. --help 与 --version
    let help = Command::new(bin).arg("--help").output().unwrap();
    assert!(help.status.success());
    let help_txt = String::from_utf8(help.stdout).unwrap();
    assert!(help_txt.contains("folders") && help_txt.contains("--self-check"));

    let ver = Command::new(bin).arg("--version").output().unwrap();
    assert!(ver.status.success());
    assert!(String::from_utf8(ver.stdout).unwrap().contains("win-software-mgr-mcp"));

    // 2. --self-check --json + 空 --data_dir= 绝不向当前工作目录写 preferences.json
    let empty_cwd = tmp.path().join("clean_cwd");
    std::fs::create_dir_all(&empty_cwd).unwrap();
    let check = Command::new(bin)
        .current_dir(&empty_cwd)
        .args(["--self-check", "--json", "--data_dir="])
        .output()
        .unwrap();
    assert!(check.status.success());
    let parsed: Value = serde_json::from_slice(&check.stdout).unwrap();
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["sharingNativePrefs"], true);
    assert!(
        !empty_cwd.join("preferences.json").exists(),
        "空 --data_dir= 严禁向工作目录写入 preferences.json"
    );

    // 3. 显式 --data-dir 隔离检查
    let iso_dir = tmp.path().join("iso_prefs");
    let check_iso = Command::new(bin)
        .args([
            "--self-check",
            "--json",
            &format!("--data-dir={}", iso_dir.to_string_lossy()),
        ])
        .output()
        .unwrap();
    assert!(check_iso.status.success());
    let parsed_iso: Value = serde_json::from_slice(&check_iso.stdout).unwrap();
    assert_eq!(parsed_iso["sharingNativePrefs"], false);
}
