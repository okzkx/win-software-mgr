//! WinAtlas MCP（Model Context Protocol）本机 stdio 服务模块。

pub mod protocol;
pub mod server;
pub mod session;

use std::io::{self, BufReader};
use std::path::PathBuf;

pub use server::McpServer;
pub use session::McpSession;

/// 以标准 stdio 模式运行 MCP 服务器，直到标准输入关闭（EOF）优雅退出
pub fn run_stdio_server(catalog_dir_override: Option<PathBuf>) -> io::Result<()> {
    let session = match catalog_dir_override {
        Some(dir) => {
            let cache_dir = dir.join("cache");
            McpSession::new_with_dirs(dir, cache_dir)
        }
        None => McpSession::new_default(),
    };
    let mut server = McpServer::new(session);
    eprintln!(
        "[WinAtlas MCP] 服务已启动（stdio 模式，版本 {}）",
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
}
