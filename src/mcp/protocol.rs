//! MCP JSON-RPC 2.0 协议类型与编解码定义（严格面向本机 stdio 通信）。

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// 默认协议版本（广泛兼容 Agy、Claude Desktop、Cursor 等客户端）
pub const DEFAULT_PROTOCOL_VERSION: &str = "2024-11-05";

/// 服务端支持的 MCP 协议版本列表
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2024-11-05", "2025-03-26", "2025-06-18"];

/// JSON-RPC 2.0 标准错误码
pub mod error_codes {
    pub const PARSE_ERROR: i32 = -32700;
    pub const INVALID_REQUEST: i32 = -32600;
    pub const METHOD_NOT_FOUND: i32 = -32601;
    pub const INVALID_PARAMS: i32 = -32602;
    pub const INTERNAL_ERROR: i32 = -32603;
}

/// 传入的 JSON-RPC 2.0 请求或通知
#[derive(Debug, Clone, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Option<Value>,
}

/// 传出的 JSON-RPC 2.0 响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcResponse {
    pub fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: Value, code: i32, message: impl Into<String>, data: Option<Value>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data,
            }),
        }
    }
}

/// MCP 工具元数据定义（用于 `tools/list`）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub annotations: Option<ToolAnnotations>,
}

/// MCP 工具安全注解（辅助客户端判断只读/破坏性行为）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolAnnotations {
    pub read_only_hint: bool,
    pub destructive_hint: bool,
    pub idempotent_hint: bool,
    pub open_world_hint: bool,
}

impl ToolAnnotations {
    pub fn read_only() -> Self {
        Self {
            read_only_hint: true,
            destructive_hint: false,
            idempotent_hint: true,
            open_world_hint: false,
        }
    }

    pub fn catalog_write() -> Self {
        Self {
            read_only_hint: false,
            destructive_hint: false,
            idempotent_hint: true,
            open_world_hint: false,
        }
    }

    pub fn filesystem_write(destructive: bool) -> Self {
        Self {
            read_only_hint: false,
            destructive_hint: destructive,
            idempotent_hint: false,
            open_world_hint: false,
        }
    }
}

/// 工具调用的业务返回结果
#[derive(Debug, Clone)]
pub struct ToolCallResult {
    pub summary_text: String,
    pub structured_data: Value,
    pub is_error: bool,
}

impl ToolCallResult {
    pub fn success(summary_text: impl Into<String>, structured_data: Value) -> Self {
        Self {
            summary_text: summary_text.into(),
            structured_data,
            is_error: false,
        }
    }

    pub fn business_error(message: impl Into<String>, details: Value) -> Self {
        Self {
            summary_text: message.into(),
            structured_data: details,
            is_error: true,
        }
    }

    /// 序列化为符合 MCP `tools/call` 规范的结果对象
    pub fn to_mcp_value(&self) -> Value {
        let json_pretty =
            serde_json::to_string_pretty(&self.structured_data).unwrap_or_else(|_| "{}".into());
        let text = if self.summary_text.is_empty() {
            json_pretty
        } else {
            format!("{}\n\n```json\n{}\n```", self.summary_text, json_pretty)
        };
        json!({
            "content": [
                {
                    "type": "text",
                    "text": text
                }
            ],
            "structuredContent": self.structured_data,
            "isError": self.is_error
        })
    }
}

/// 根据客户端请求的协议版本协商兼容版本
pub fn negotiate_protocol_version(requested: Option<&str>) -> String {
    if let Some(ver) = requested
        && SUPPORTED_PROTOCOL_VERSIONS.contains(&ver)
    {
        return ver.to_string();
    }
    DEFAULT_PROTOCOL_VERSION.to_string()
}
