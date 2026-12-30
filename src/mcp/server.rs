//! MCP 标准 stdio 服务端循环与 JSON-RPC 2.0 路由分发器。

use std::io::{BufRead, Write};

use serde_json::{Value, json};

use crate::mcp::protocol::{
    JsonRpcRequest, JsonRpcResponse, McpAppRuntimeConfig, ToolCallResult, ToolDefinition,
    error_codes, negotiate_protocol_version,
};
use crate::mcp::resources_prompts;
use crate::mcp::session::McpSession;
use crate::mcp::tools_catalog::{catalog_tool_definitions, dispatch_catalog_tool};
use crate::mcp::tools_cleanup::{cleanup_tool_definitions, dispatch_cleanup_tool};
use crate::mcp::tools_organize::{dispatch_organize_tool, organize_tool_definitions};
use crate::mcp::tools_readonly::{
    dispatch_readonly_tool_with_progress, readonly_tool_definitions,
};
use crate::mcp::tools_ui::{dispatch_ui_tool, ui_tool_definitions_json};
use crate::service::WinAtlasService;

/// MCP 服务器实例（同时承载既有 22 个 AI 磁盘治理工具与 SEP-1865 MCP App 内嵌 UI 桥接服务）
pub struct McpServer {
    session: McpSession,
    ui_service: WinAtlasService,
    app_cfg: McpAppRuntimeConfig,
    initialized: bool,
}

impl McpServer {
    pub fn new(session: McpSession) -> Self {
        Self::new_with_config(session, McpAppRuntimeConfig::default())
    }

    pub fn new_with_config(session: McpSession, app_cfg: McpAppRuntimeConfig) -> Self {
        // 过滤空路径（如宿主把 ${PLUGIN_DATA} 展开为空串）；未显式传隔离目录时默认共享原生 %LOCALAPPDATA%\WinAtlas\desktop
        let prefs_dir = app_cfg
            .data_dir
            .clone()
            .filter(|p| !p.as_os_str().to_string_lossy().trim().is_empty());
        let ui_service = WinAtlasService::new(
            Some(session.catalog_dir().to_path_buf()),
            Some(session.cache_dir().to_path_buf()),
            prefs_dir,
        )
        .expect("初始化 WinAtlas MCP UI 服务门面失败");
        Self {
            session,
            ui_service,
            app_cfg,
            initialized: false,
        }
    }

    pub fn new_default() -> Self {
        Self::new(McpSession::new_default())
    }

    pub fn session(&self) -> &McpSession {
        &self.session
    }

    pub fn session_mut(&mut self) -> &mut McpSession {
        &mut self.session
    }

    pub fn ui_service(&self) -> &WinAtlasService {
        &self.ui_service
    }

    /// 返回既有 22 个 AI 磁盘治理工具定义
    pub fn list_tools(&self) -> Vec<ToolDefinition> {
        let mut tools = readonly_tool_definitions();
        tools.extend(catalog_tool_definitions());
        tools.extend(organize_tool_definitions());
        tools.extend(cleanup_tool_definitions());
        tools
    }

    /// 返回合并后的全部工具清单 JSON（既有 22 个 AI 工具 + SEP-1865 `open_winatlas` 与 `wa_ui_*` 应用内桥接工具）
    pub fn list_tools_json(&self) -> Vec<Value> {
        let mut out: Vec<Value> = self
            .list_tools()
            .into_iter()
            .filter_map(|t| serde_json::to_value(t).ok())
            .collect();
        out.extend(ui_tool_definitions_json());
        out
    }

    /// 按行读取 JSON-RPC 2.0 请求并将响应逐行写入 `writer`；遇到 EOF 时优雅退出。
    ///
    /// 注意：协议帧严格独占 `writer`（即 stdout），任何诊断日志只允许写入 `stderr`。
    pub fn run_stdio_loop<R: BufRead, W: Write>(
        &mut self,
        reader: R,
        mut writer: W,
    ) -> std::io::Result<()> {
        for line_res in reader.lines() {
            let line = line_res?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(resp) = self.handle_raw_line_with_writer(trimmed, &mut writer) {
                let encoded = serde_json::to_string(&resp).unwrap_or_else(|e| {
                    eprintln!("[WinAtlas MCP] 序列化响应失败: {e}");
                    r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"内部响应序列化失败"}}"#
                        .to_string()
                });
                writeln!(writer, "{encoded}")?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    /// 处理单行原始 JSON-RPC 报文；通知消息返回 `None`，请求消息返回 `Some(JsonRpcResponse)`
    pub fn handle_raw_line(&mut self, line: &str) -> Option<JsonRpcResponse> {
        let mut sink = std::io::sink();
        self.handle_raw_line_with_writer(line, &mut sink)
    }

    /// 带实时进度通知写出通道的单行 JSON-RPC 报文处理器
    pub fn handle_raw_line_with_writer<W: Write>(
        &mut self,
        line: &str,
        writer: &mut W,
    ) -> Option<JsonRpcResponse> {
        let req: JsonRpcRequest = match serde_json::from_str(line) {
            Ok(r) => r,
            Err(err) => {
                return Some(JsonRpcResponse::err(
                    Value::Null,
                    error_codes::PARSE_ERROR,
                    format!("JSON 解析失败: {err}"),
                    None,
                ));
            }
        };

        if req.jsonrpc != "2.0" {
            let id = req.id.unwrap_or(Value::Null);
            return Some(JsonRpcResponse::err(
                id,
                error_codes::INVALID_REQUEST,
                "jsonrpc 字段必须为 \"2.0\"",
                None,
            ));
        }

        // 无 id 的消息视为 JSON-RPC 通知，按规范不得回写响应
        let Some(id) = req.id else {
            self.handle_notification(&req.method, req.params.as_ref());
            return None;
        };

        Some(self.handle_request(id, &req.method, req.params, writer))
    }

    fn handle_notification(&mut self, method: &str, _params: Option<&Value>) {
        if method == "notifications/initialized" {
            self.initialized = true;
            eprintln!("[WinAtlas MCP] 客户端握手确认完成");
        }
    }

    fn handle_request<W: Write>(
        &mut self,
        id: Value,
        method: &str,
        params: Option<Value>,
        writer: &mut W,
    ) -> JsonRpcResponse {
        match method {
            "initialize" => self.handle_initialize(id, params),
            "ping" => JsonRpcResponse::ok(id, json!({})),
            "tools/list" => {
                let tools = self.list_tools_json();
                JsonRpcResponse::ok(id, json!({ "tools": tools }))
            }
            "tools/call" => self.handle_tools_call(id, params, writer),
            "resources/list" => JsonRpcResponse::ok(id, resources_prompts::list_resources()),
            "resources/read" => self.handle_resources_read(id, params),
            "prompts/list" => JsonRpcResponse::ok(id, resources_prompts::list_prompts()),
            "prompts/get" => self.handle_prompts_get(id, params),
            _ => JsonRpcResponse::err(
                id,
                error_codes::METHOD_NOT_FOUND,
                format!("不支持的 MCP 方法: {method}"),
                None,
            ),
        }
    }

    fn handle_initialize(&mut self, id: Value, params: Option<Value>) -> JsonRpcResponse {
        let requested_version = params
            .as_ref()
            .and_then(|v| v.get("protocolVersion"))
            .and_then(Value::as_str);
        let negotiated = negotiate_protocol_version(requested_version);
        self.initialized = true;

        JsonRpcResponse::ok(
            id,
            json!({
                "protocolVersion": negotiated,
                "capabilities": {
                    "tools": {
                        "listChanged": false
                    },
                    "resources": {
                        "subscribe": false,
                        "listChanged": false
                    },
                    "prompts": {
                        "listChanged": false
                    }
                },
                "serverInfo": {
                    "name": "winatlas",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": "电脑应用管理（WinAtlas）本机 Windows 软件与全盘文件归属分析 MCP 服务。请优先通过只读工具核实空间占比、目录树与文件归属证据链。"
            }),
        )
    }

    fn handle_tools_call<W: Write>(
        &mut self,
        id: Value,
        params: Option<Value>,
        writer: &mut W,
    ) -> JsonRpcResponse {
        let Some(params_obj) = params.as_ref().and_then(Value::as_object) else {
            return JsonRpcResponse::err(
                id,
                error_codes::INVALID_PARAMS,
                "tools/call 缺少 params 对象",
                None,
            );
        };
        let Some(name) = params_obj.get("name").and_then(Value::as_str) else {
            return JsonRpcResponse::err(
                id,
                error_codes::INVALID_PARAMS,
                "tools/call 缺少必填字段 name",
                None,
            );
        };
        let args = params_obj
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        if !args.is_object() {
            return JsonRpcResponse::err(
                id,
                error_codes::INVALID_PARAMS,
                "tools/call 的 arguments 必须为 JSON 对象",
                None,
            );
        }

        let progress_token = params_obj
            .get("_meta")
            .and_then(|m| m.get("progressToken"))
            .cloned()
            .filter(|v| !v.is_null());

        let mut on_progress = |progress: u64, total: u64, message: String| {
            if let Some(ref token) = progress_token {
                let notif = json!({
                    "jsonrpc": "2.0",
                    "method": "notifications/progress",
                    "params": {
                        "progressToken": token,
                        "progress": progress,
                        "total": total,
                        "message": message
                    }
                });
                if let Ok(encoded) = serde_json::to_string(&notif) {
                    let _ = writeln!(writer, "{encoded}");
                    let _ = writer.flush();
                }
            }
        };

        if let Some(ui_val) = dispatch_ui_tool(&self.ui_service, name, &args) {
            return JsonRpcResponse::ok(id, ui_val);
        }

        match self.dispatch_tool(name, &args, &mut on_progress) {
            Some(result) => JsonRpcResponse::ok(id, result.to_mcp_value()),
            None => JsonRpcResponse::err(
                id,
                error_codes::METHOD_NOT_FOUND,
                format!("未知工具: {name}"),
                None,
            ),
        }
    }

    fn handle_resources_read(&self, id: Value, params: Option<Value>) -> JsonRpcResponse {
        let Some(uri) = params
            .as_ref()
            .and_then(|v| v.get("uri"))
            .and_then(Value::as_str)
        else {
            return JsonRpcResponse::err(
                id,
                error_codes::INVALID_PARAMS,
                "resources/read 缺少必填字段 uri",
                None,
            );
        };
        match resources_prompts::read_resource_with_config(&self.session, &self.app_cfg, uri) {
            Ok(val) => JsonRpcResponse::ok(id, val),
            Err(msg) => JsonRpcResponse::err(id, error_codes::INVALID_PARAMS, msg, None),
        }
    }

    fn handle_prompts_get(&self, id: Value, params: Option<Value>) -> JsonRpcResponse {
        let Some(name) = params
            .as_ref()
            .and_then(|v| v.get("name"))
            .and_then(Value::as_str)
        else {
            return JsonRpcResponse::err(
                id,
                error_codes::INVALID_PARAMS,
                "prompts/get 缺少必填字段 name",
                None,
            );
        };
        let args = params.as_ref().and_then(|v| v.get("arguments"));
        match resources_prompts::get_prompt(name, args) {
            Ok(val) => JsonRpcResponse::ok(id, val),
            Err(msg) => JsonRpcResponse::err(id, error_codes::INVALID_PARAMS, msg, None),
        }
    }

    fn dispatch_tool(
        &mut self,
        name: &str,
        args: &Value,
        on_progress: &mut dyn FnMut(u64, u64, String),
    ) -> Option<ToolCallResult> {
        if let Some(res) =
            dispatch_readonly_tool_with_progress(&mut self.session, name, args, on_progress)
        {
            return Some(res);
        }
        if let Some(res) = dispatch_catalog_tool(&mut self.session, name, args) {
            return Some(res);
        }
        if let Some(res) = dispatch_organize_tool(&mut self.session, name, args) {
            return Some(res);
        }
        dispatch_cleanup_tool(&mut self.session, name, args)
    }
}
