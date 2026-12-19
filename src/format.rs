//! 格式化与路径规范化工具。

use std::path::Path;

use chrono::{DateTime, Local, Utc};

/// 将字节数格式化为紧凑易读字符串（如 "1.42 GB"、"384 MB"）
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;

    let value = bytes as f64;
    if value >= TB {
        format!("{:.2} TB", value / TB)
    } else if value >= GB {
        format!("{:.2} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

/// 格式化带正负号的字节变化量（如 "+1.24 GB"、"-312.5 MB"）
pub fn format_signed_bytes(delta: i64) -> String {
    if delta == 0 {
        return "0 B".to_string();
    }
    let sign = if delta > 0 { "+" } else { "-" };
    format!("{sign}{}", format_bytes(delta.unsigned_abs()))
}

/// 格式化千分位计数（如 "12,480"）
pub fn format_count(count: u64) -> String {
    let digits = count.to_string();
    let mut result = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, ch) in digits.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            result.push(',');
        }
        result.push(ch);
    }
    result.chars().rev().collect()
}

/// 格式化 Unix 秒级时间戳为本地时间字符串
pub fn format_timestamp(ts: Option<i64>) -> String {
    let Some(secs) = ts else {
        return "未知时间".to_string();
    };
    DateTime::<Utc>::from_timestamp(secs, 0)
        .map(|dt| dt.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "未知时间".to_string())
}

/// 规范化 Windows 路径用于忽略大小写与斜杠差异的比对键
pub fn normalize_path_key(path: &str) -> String {
    let trimmed = path
        .trim()
        .trim_matches('"')
        .trim_start_matches(r"\\?\")
        .replace('/', "\\");
    let mut normalized = trimmed.to_ascii_lowercase();
    while normalized.contains("\\\\") {
        normalized = normalized.replace("\\\\", "\\");
    }
    while normalized.len() > 3 && normalized.ends_with('\\') {
        normalized.pop();
    }
    normalized
}

/// 规范化 Path 引用为比对键
pub fn normalize_path_ref(path: &Path) -> String {
    normalize_path_key(&path.to_string_lossy())
}

/// 从路径中提取清洗后的名称令牌，用于应用与目录匹配
pub fn tokenize_identifier(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            for low in ch.to_lowercase() {
                current.push(low);
            }
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// 生成稳定的紧凑 slug（保留英文数字及中文字符）
pub fn slugify_id(raw: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            for low in ch.to_lowercase() {
                out.push(low);
            }
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "unknown-app".to_string()
    } else {
        out
    }
}

/// 截断过长路径以在窄列优雅显示
pub fn truncate_middle(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars || max_chars < 10 {
        return text.to_string();
    }
    let keep_head = max_chars / 2 - 2;
    let keep_tail = max_chars - keep_head - 3;
    let head: String = chars[..keep_head].iter().collect();
    let tail: String = chars[chars.len() - keep_tail..].iter().collect();
    format!("{head}...{tail}")
}
