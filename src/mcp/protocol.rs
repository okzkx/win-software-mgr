//! MCP JSON-RPC 2.0 协议类型、SEP-1865 MCP App 常量与 `ui://winatlas/app.html` 安全读取器。

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// 默认协议版本（广泛兼容 Agy、app-platform、Claude Desktop、Cursor 等客户端）
pub const DEFAULT_PROTOCOL_VERSION: &str = "2024-11-05";

/// 服务端支持的 MCP 协议版本列表
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] =
    &["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-21"];

/// SEP-1865 单文件 UI 资源 URI
pub const APP_RESOURCE_URI: &str = "ui://winatlas/app.html";
/// SEP-1865 MCP App MIME 类型
pub const APP_RESOURCE_MIME: &str = "text/html;profile=mcp-app";
/// app-platform 与 Antigravity 宿主允许的单文件 HTML 体积上限（10 MiB）
pub const MAX_APP_HTML_BYTES: usize = 10 * 1024 * 1024;
/// 支持热更新或测试覆盖前端单文件的环境变量名
pub const ENV_APP_HTML: &str = "WINATLAS_APP_HTML";

/// MCP Server 运行期路径配置（支持 `--plugin-root`、`--data_dir`、`--catalog-dir`、`--app-html`）
#[derive(Debug, Clone, Default)]
pub struct McpAppRuntimeConfig {
    pub plugin_root: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    pub catalog_dir: Option<PathBuf>,
    pub app_html_override: Option<PathBuf>,
}

/// 解析单文件 UI 资源路径（优先 `WINATLAS_APP_HTML` -> `--app-html` -> `<plugin_root>/dist/agy-app.html` -> 可执行文件祖先目录 -> 当前工作目录 -> 源码目录）
pub fn resolve_app_html_path(cfg: &McpAppRuntimeConfig) -> Result<PathBuf> {
    if let Ok(env_val) = std::env::var(ENV_APP_HTML) {
        let trimmed = env_val.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }
    if let Some(ref explicit) = cfg.app_html_override {
        return Ok(explicit.clone());
    }
    if let Some(ref root) = cfg.plugin_root {
        let candidate = root.join("dist").join("agy-app.html");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(5) {
            let candidate = ancestor.join("dist").join("agy-app.html");
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let candidate = cwd.join("dist").join("agy-app.html");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    let manifest_candidate = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("dist")
        .join("agy-app.html");
    if manifest_candidate.is_file() {
        return Ok(manifest_candidate);
    }

    bail!(
        "未找到单文件内嵌界面 dist/agy-app.html（请先执行 `npm run build:agy` 或设置环境变量 {ENV_APP_HTML}）"
    )
}

/// 读取并校验单文件 HTML：必须存在、非空、合法 UTF-8 且严格不超过 10 MiB
pub fn read_validated_app_html(path: &Path) -> Result<String> {
    if !path.is_file() {
        bail!("单文件界面不存在：{}", path.display());
    }
    let meta = fs::metadata(path)
        .with_context(|| format!("读取单文件界面元信息失败：{}", path.display()))?;
    let len = usize::try_from(meta.len()).unwrap_or(usize::MAX);
    if len == 0 {
        bail!("单文件界面为空：{}", path.display());
    }
    if len > MAX_APP_HTML_BYTES {
        bail!(
            "单文件界面体积超限（{} bytes > 上限 {} bytes）",
            len,
            MAX_APP_HTML_BYTES
        );
    }
    let bytes = fs::read(path)
        .with_context(|| format!("读取单文件界面失败：{}", path.display()))?;
    if bytes.is_empty() || bytes.len() > MAX_APP_HTML_BYTES {
        bail!("单文件界面体积异常：{} bytes", bytes.len());
    }
    let text = String::from_utf8(bytes)
        .with_context(|| format!("单文件界面不是合法 UTF-8：{}", path.display()))?;
    if text.trim().is_empty() {
        bail!("单文件界面正文为空：{}", path.display());
    }
    Ok(text)
}

pub fn resolve_and_read_app_html(cfg: &McpAppRuntimeConfig) -> Result<String> {
    let path = resolve_app_html_path(cfg)?;
    read_validated_app_html(&path)
}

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

    /// 序列化为符合 MCP `tools/call` 规范的结果对象（7.3.4 去重瘦身：默认 `content[0].text` 仅放简洁中文摘要，完整结构化数据仅存 `structuredContent`，削减约 45%～55% 报文体积；若兼容旧客户端可设环境变量 `WINATLAS_MCP_DUPLICATE_TEXT_JSON=1`）
    pub fn to_mcp_value(&self) -> Value {
        let duplicate_json_in_text = std::env::var("WINATLAS_MCP_DUPLICATE_TEXT_JSON")
            .ok()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        self.to_mcp_value_with_mode(duplicate_json_in_text)
    }

    /// 按显式模式序列化 MCP 返回体（供兼容旧客户端与体积瘦身单测复用）
    pub fn to_mcp_value_with_mode(&self, duplicate_json_in_text: bool) -> Value {
        let text = if duplicate_json_in_text {
            let json_compact =
                serde_json::to_string(&self.structured_data).unwrap_or_else(|_| "{}".into());
            if self.summary_text.is_empty() {
                json_compact
            } else {
                format!("{}\n\n```json\n{}\n```", self.summary_text, json_compact)
            }
        } else if !self.summary_text.is_empty() {
            self.summary_text.clone()
        } else {
            serde_json::to_string(&self.structured_data).unwrap_or_else(|_| "{}".into())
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn validates_app_html_non_empty_and_10mib_limit() {
        let tmp = TempDir::new().unwrap();

        let empty = tmp.path().join("empty.html");
        fs::write(&empty, b"").unwrap();
        assert!(read_validated_app_html(&empty).is_err());

        let ok = tmp.path().join("ok.html");
        fs::write(&ok, b"<!doctype html><html><body>WINATLAS_OK</body></html>").unwrap();
        assert!(read_validated_app_html(&ok).unwrap().contains("WINATLAS_OK"));

        let huge = tmp.path().join("huge.html");
        fs::write(&huge, vec![b'x'; MAX_APP_HTML_BYTES + 1]).unwrap();
        assert!(read_validated_app_html(&huge).unwrap_err().to_string().contains("超限"));
    }
}
