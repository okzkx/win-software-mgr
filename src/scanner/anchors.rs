//! 自上而下软件权威锚点集：汇总商店包沙箱、MSI 组件路径、系统服务/自启、游戏平台清单与文件后缀关联，供步骤 4 双向交汇直接认领。

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::format::normalize_path_key;
use crate::model::AttributionRole;

/// 权威锚点来源类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorityAnchorSource {
    StorePackageInstall,
    StorePackageSandbox,
    MsiComponent,
    WindowsServiceOrStartup,
    GameLauncherManifest,
    PackageManagerTool,
    RegistryInstall,
}

impl AuthorityAnchorSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::StorePackageInstall => "微软商店安装锚点",
            Self::StorePackageSandbox => "微软商店沙箱锚点",
            Self::MsiComponent => "MSI 安装组件锚点",
            Self::WindowsServiceOrStartup => "系统服务/自启锚点",
            Self::GameLauncherManifest => "游戏平台清单锚点",
            Self::PackageManagerTool => "包管理器锚点",
            Self::RegistryInstall => "注册表安装锚点",
        }
    }
}

/// 单条「磁盘路径 -> 权威软件实体」强锚点
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityAnchor {
    pub path_key: String,
    pub app_id_hint: String,
    pub app_name: String,
    pub source: AuthorityAnchorSource,
    pub role: AttributionRole,
    pub confidence: u8,
    pub detail: String,
}

/// 默认文件后缀打开方式（仅作为非应用个人作品的辅助标注，绝不计入软件本体占用）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileAssociationInfo {
    pub extension: String,
    pub prog_id: String,
    pub app_name: String,
    pub executable_path: Option<String>,
}

/// 聚合后的全机自上而下权威锚点库
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuthorityAnchorSet {
    /// 规范化小写路径 -> 最高优先级锚点
    pub by_path: HashMap<String, AuthorityAnchor>,
    /// 小写扩展名（不含点，如 `pdf`、`blend`）-> 默认打开软件
    pub file_associations: HashMap<String, FileAssociationInfo>,
}

/// 判断规范化路径是否为 Windows 系统根或公共顶层容器（禁止任何软件安装锚点认领）
pub fn is_forbidden_system_anchor_path(norm: &str) -> bool {
    if norm.len() <= 3 {
        return true;
    }
    let Some(rest) = norm.get(3..) else {
        return true;
    };
    const FORBIDDEN_EXACT: &[&str] = &[
        "windows",
        r"windows\system32",
        r"windows\syswow64",
        r"windows\winsxs",
        r"windows\fonts",
        r"windows\installer",
        r"windows\temp",
        r"windows\assembly",
        r"windows\system32\drivers",
        "program files",
        "program files (x86)",
        r"program files\common files",
        r"program files (x86)\common files",
        "programdata",
        r"programdata\microsoft",
        "users",
        "$recycle.bin",
        "system volume information",
        "recovery",
        "boot",
        "efi",
        "perflogs",
    ];
    if FORBIDDEN_EXACT.contains(&rest) {
        return true;
    }
    rest.starts_with(r"windows\system32\")
        || rest.starts_with(r"windows\syswow64\")
        || rest.starts_with(r"windows\winsxs\")
        || rest.starts_with(r"windows\installer\")
        || rest.starts_with(r"windows\assembly\")
        || rest.starts_with(r"$recycle.bin\")
}

impl AuthorityAnchorSet {
    pub fn insert_anchor(&mut self, anchor: AuthorityAnchor) {
        let key = normalize_path_key(&anchor.path_key);
        if is_forbidden_system_anchor_path(&key) {
            return;
        }
        let mut entry = anchor;
        entry.path_key = key.clone();
        match self.by_path.get(&key) {
            Some(existing) if existing.confidence >= entry.confidence => {}
            _ => {
                self.by_path.insert(key, entry);
            }
        }
    }

    /// 最长前缀匹配：查找路径本身或其最近祖先目录命中的权威锚点
    pub fn match_longest_prefix(&self, path: &str) -> Option<&AuthorityAnchor> {
        let norm = normalize_path_key(path);
        if norm.is_empty() {
            return None;
        }
        if let Some(exact) = self.by_path.get(&norm) {
            return Some(exact);
        }
        let mut cur = norm.as_str();
        while let Some(pos) = cur.rfind('\\') {
            if pos <= 2 {
                break;
            }
            cur = &cur[..pos];
            if let Some(hit) = self.by_path.get(cur) {
                return Some(hit);
            }
        }
        None
    }

    pub fn lookup_association(&self, ext_without_dot: &str) -> Option<&FileAssociationInfo> {
        self.file_associations
            .get(&ext_without_dot.trim().trim_start_matches('.').to_ascii_lowercase())
    }
}
