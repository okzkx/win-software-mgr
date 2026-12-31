//! 通用路径安全守卫（供 6.2 文件归档整理与 6.3 回收站安全清理共享）。
//!
//! 硬编码拦截系统核心目录、盘符根目录、用户主目录/关键顶层文件夹本体、WinAtlas 自身数据目录、
//! 已识别应用安装本体及其祖先目录、相对路径与 `..` 逃逸，以及 Windows 重解析点/目录联接。

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use crate::catalog::{KNOWN_CREDENTIAL_DOT_DIRS, is_edr_ransomware_decoy_name};
use crate::format::normalize_path_key;
use crate::model::ScanReport;

#[cfg(target_os = "windows")]
use std::os::windows::fs::MetadataExt;

#[cfg(target_os = "windows")]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;

/// 路径安全检查结论
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathSafetyVerdict {
    Allowed {
        normalized_key: String,
    },
    Blocked {
        code: &'static str,
        reason: String,
    },
}

impl PathSafetyVerdict {
    pub fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed { .. })
    }

    pub fn block_reason(&self) -> Option<&str> {
        match self {
            Self::Blocked { reason, .. } => Some(reason.as_str()),
            Self::Allowed { .. } => None,
        }
    }

    pub fn block_code(&self) -> Option<&'static str> {
        match self {
            Self::Blocked { code, .. } => Some(code),
            Self::Allowed { .. } => None,
        }
    }
}

/// 路径安全守卫上下文
#[derive(Debug, Clone, Default)]
pub struct PathSafetyGuard {
    /// 已识别有效应用的安装目录（规范化小写键）
    protected_app_dirs: Vec<String>,
    /// WinAtlas 自身数据与缓存目录（规范化小写键）
    winatlas_data_dirs: Vec<String>,
    /// 用户主目录下核心密钥与身份凭证目录（如 ~/.ssh、~/.gnupg、~/.aws，禁止自身及内部任何路径被清理/搬动）
    protected_credential_dirs: Vec<String>,
    /// 受保护的用户主目录及其顶层容器本体（仅禁止移动/删除该文件夹本身，允许操作其内部具体子项）
    protected_exact_roots: HashSet<String>,
    /// 受保护的系统级根目录（禁止操作其本身及任意后代）
    system_prefixes: Vec<String>,
}

impl PathSafetyGuard {
    /// 从当前扫描报告与 WinAtlas 清册/缓存目录构建默认安全守卫
    pub fn from_context(
        report: Option<&ScanReport>,
        catalog_dir: Option<&Path>,
        cache_dir: Option<&Path>,
    ) -> Self {
        let mut guard = Self::new_base();

        if let Some(dir) = catalog_dir {
            guard.add_winatlas_data_dir(dir);
        }
        if let Some(dir) = cache_dir {
            guard.add_winatlas_data_dir(dir);
        }
        if let Some(local_app_data) = dirs::data_local_dir() {
            guard.add_winatlas_data_dir(&local_app_data.join("WinAtlas"));
            guard.add_winatlas_data_dir(&local_app_data.join("com.okzkx.win-software-mgr"));
        }

        if let Some(rep) = report {
            for app in &rep.apps {
                if let Some(loc) = &app.install_location {
                    guard.add_protected_app_dir(loc);
                }
            }
        }
        guard
    }

    /// 构建基础守卫（含本机系统禁区与用户主目录保护，便于单元测试自定义扩展）
    pub fn new_base() -> Self {
        let mut guard = Self::default();

        if let Ok(sys_root) = std::env::var("SystemRoot") {
            let key = normalize_path_key(&sys_root);
            if !key.is_empty() {
                guard.system_prefixes.push(key);
            }
        }
        if let Some(home) = dirs::home_dir() {
            let home_key = normalize_path_key(&home.to_string_lossy());
            if !home_key.is_empty() {
                guard.protected_exact_roots.insert(home_key.clone());
                for sub in [
                    "desktop",
                    "downloads",
                    "documents",
                    "pictures",
                    "videos",
                    "music",
                    "appdata",
                    r"appdata\local",
                    r"appdata\local\virtualstore",
                    r"appdata\local\.identityservice",
                    r"appdata\roaming",
                    r"appdata\locallow",
                    ".config",
                ] {
                    guard
                        .protected_exact_roots
                        .insert(format!(r"{home_key}\{sub}"));
                }
                for cred in KNOWN_CREDENTIAL_DOT_DIRS {
                    guard
                        .protected_credential_dirs
                        .push(format!(r"{home_key}\{cred}"));
                }
            }
        }

        guard
    }

    pub fn add_protected_app_dir(&mut self, dir: &str) {
        let key = normalize_path_key(dir);
        if key.len() > 3 && !is_generic_root_key(&key) && !self.protected_app_dirs.contains(&key) {
            self.protected_app_dirs.push(key);
        }
    }

    pub fn add_winatlas_data_dir(&mut self, dir: &Path) {
        let key = normalize_path_key(&dir.to_string_lossy());
        if key.len() > 3 && !self.winatlas_data_dirs.contains(&key) {
            self.winatlas_data_dirs.push(key);
        }
    }

    /// 校验待移动/待清理的「源路径」是否允许操作
    pub fn check_source_path(&self, raw_path: &str) -> PathSafetyVerdict {
        self.check_common(raw_path, true)
    }

    /// 校验归档「目标路径」是否安全（不能落入系统区、应用本体区、WinAtlas 数据区或穿越重解析点）
    pub fn check_destination_path(&self, raw_path: &str) -> PathSafetyVerdict {
        self.check_common(raw_path, false)
    }

    fn check_common(&self, raw_path: &str, is_source: bool) -> PathSafetyVerdict {
        let trimmed = raw_path.trim().trim_matches('"');
        if trimmed.is_empty() {
            return PathSafetyVerdict::Blocked {
                code: "EMPTY_PATH",
                reason: "路径不能为空".to_string(),
            };
        }

        // 禁止 UNC 网络路径与设备路径
        if trimmed.starts_with(r"\\") && !trimmed.starts_with(r"\\?\") {
            return PathSafetyVerdict::Blocked {
                code: "UNC_PATH_PROTECTED",
                reason: format!("禁止操作网络共享路径：{trimmed}"),
            };
        }

        let cleaned = trimmed.trim_start_matches(r"\\?\");
        // 必须具备明确 Windows 盘符前缀（如 C:\...）
        if !has_windows_drive_prefix(cleaned) {
            return PathSafetyVerdict::Blocked {
                code: "RELATIVE_PATH_NOT_ALLOWED",
                reason: format!("必须使用带盘符的绝对路径，拒绝相对路径或非法格式：{trimmed}"),
            };
        }

        // 严禁包含 `..` 路径穿越成分
        let path_obj = Path::new(cleaned);
        for comp in path_obj.components() {
            if matches!(comp, Component::ParentDir) {
                return PathSafetyVerdict::Blocked {
                    code: "PATH_TRAVERSAL_BLOCKED",
                    reason: format!("路径包含不允许的父目录跳转 `..`：{trimmed}"),
                };
            }
        }

        let key = normalize_path_key(cleaned);
        // 盘符根目录（如 c:\ 或 c:）硬拦截
        if is_drive_root_key(&key) {
            return PathSafetyVerdict::Blocked {
                code: "DRIVE_ROOT_PROTECTED",
                reason: format!("严禁直接操作盘符根目录：{trimmed}"),
            };
        }

        // 1. 通用系统禁区（跨盘符匹配，覆盖 Windows / Program Files / ProgramData / 回收站等）
        if let Some(reason) = match_system_protected_path(&key, &self.system_prefixes) {
            return PathSafetyVerdict::Blocked {
                code: "SYSTEM_PATH_PROTECTED",
                reason,
            };
        }

        // 1B. 终端安全防护软件植入的反勒索诱饵文件/目录硬拦截（触碰将触发 EDR 勒索隔离）
        if path_obj
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(is_edr_ransomware_decoy_name)
        {
            return PathSafetyVerdict::Blocked {
                code: "EDR_DECOY_PROTECTED",
                reason: format!(
                    "路径命中终端安全防护软件反勒索诱饵特征（Cortex XDR 等），严禁移动或清理：{trimmed}"
                ),
            };
        }

        // 2. 用户根目录及主目录顶层容器本体保护（如 C:\Users、C:\Users\<me>、整个桌面/下载目录本体）
        if is_source && self.is_protected_user_root_exact(&key) {
            return PathSafetyVerdict::Blocked {
                code: "USER_ROOT_PROTECTED",
                reason: format!("严禁移动或清理用户主目录或系统个人顶层目录本体：{trimmed}"),
            };
        }

        // 2B. 用户密钥与身份凭证目录硬拦截（~/.ssh、~/.gnupg、~/.aws、~/.kube 等）
        for cred_dir in &self.protected_credential_dirs {
            if key == *cred_dir
                || is_descendant_of(&key, cred_dir)
                || (is_source && is_descendant_of(cred_dir, &key))
            {
                return PathSafetyVerdict::Blocked {
                    code: "CREDENTIAL_DIR_PROTECTED",
                    reason: format!("严禁移动或清理包含 SSH/GPG/云凭证的个人密钥目录：{trimmed}"),
                };
            }
        }

        // 3. WinAtlas 自身清册与缓存目录硬拦截
        for data_dir in &self.winatlas_data_dirs {
            if key == *data_dir || is_descendant_of(&key, data_dir) || (is_source && is_descendant_of(data_dir, &key)) {
                return PathSafetyVerdict::Blocked {
                    code: "WINATLAS_DATA_PROTECTED",
                    reason: format!("严禁触碰 WinAtlas 自身清册或缓存数据目录：{trimmed}"),
                };
            }
        }

        // 4. 已识别应用安装本体硬拦截（自身、其子路径，以及源操作时包含它的祖先目录）
        for app_dir in &self.protected_app_dirs {
            if key == *app_dir || is_descendant_of(&key, app_dir) {
                return PathSafetyVerdict::Blocked {
                    code: "APP_INSTALL_PROTECTED",
                    reason: format!(
                        "路径位于已安装软件本体目录（{app_dir}）内，严禁直接搬动或清理：{trimmed}"
                    ),
                };
            }
            if is_source && is_descendant_of(app_dir, &key) {
                return PathSafetyVerdict::Blocked {
                    code: "APP_INSTALL_ANCESTOR_PROTECTED",
                    reason: format!(
                        "目标目录包含已安装软件本体（{app_dir}），严禁整体搬动或清理：{trimmed}"
                    ),
                };
            }
        }

        // 5. Windows 重解析点 / 目录联接 / 符号链接检查（检查自身与每个存在的祖先目录）
        if let Some(reparse_path) = find_reparse_point_in_chain(path_obj) {
            return PathSafetyVerdict::Blocked {
                code: "REPARSE_POINT_PROTECTED",
                reason: format!(
                    "路径涉及 Windows 重解析点/目录联接/符号链接（{}），为防止穿透破坏真实目标已硬拦截：{trimmed}",
                    reparse_path.display()
                ),
            };
        }

        PathSafetyVerdict::Allowed {
            normalized_key: key,
        }
    }

    fn is_protected_user_root_exact(&self, key: &str) -> bool {
        if self.protected_exact_roots.contains(key) {
            return true;
        }
        // 匹配任意盘符下的 `X:\users`、`X:\users\public`、`X:\users\default` 或 `X:\users\<username>` 本体
        if key.len() > 3 && key.as_bytes()[1] == b':' && key.as_bytes()[2] == b'\\' {
            let rest = &key[3..];
            if rest == "users" || rest == r"users\public" || rest == r"users\default" {
                return true;
            }
            if let Some(after_users) = rest.strip_prefix(r"users\")
                && !after_users.contains('\\')
            {
                return true;
            }
        }
        false
    }
}

/// 判断 `child` 是否严格位于 `parent` 目录之下
pub fn is_descendant_of(child: &str, parent: &str) -> bool {
    if parent.is_empty() || child.len() <= parent.len() {
        return false;
    }
    if parent.ends_with('\\') {
        child.starts_with(parent)
    } else {
        child.starts_with(parent) && child.as_bytes().get(parent.len()) == Some(&b'\\')
    }
}

fn has_windows_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes.len() == 2 || bytes[2] == b'\\' || bytes[2] == b'/')
}

fn is_drive_root_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return true;
    }
    bytes.len() == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\'
}

fn is_generic_root_key(key: &str) -> bool {
    if is_drive_root_key(key) {
        return true;
    }
    let rest = key.get(3..).unwrap_or("");
    matches!(
        rest,
        "windows"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "users"
    )
}

fn match_system_protected_path(key: &str, extra_prefixes: &[String]) -> Option<String> {
    for prefix in extra_prefixes {
        if key == prefix || is_descendant_of(key, prefix) {
            return Some(format!("路径属于 Windows 系统核心目录（{prefix}），已硬拦截"));
        }
    }

    let rest = key.get(3..)?;
    let protected_tops = [
        ("windows", "Windows 系统目录"),
        ("program files", "Program Files 程序安装区"),
        ("program files (x86)", "Program Files (x86) 程序安装区"),
        ("programdata", "ProgramData 系统公共数据区"),
        ("$recycle.bin", "系统回收站目录"),
        ("system volume information", "系统卷恢复信息目录"),
        ("recovery", "系统恢复分区目录"),
        ("boot", "系统引导目录"),
        ("efi", "EFI 启动目录"),
        ("perflogs", "系统性能日志目录"),
        ("msocache", "Office 安装缓存系统目录"),
    ];
    for (dir_name, label) in protected_tops {
        if rest == dir_name || rest.starts_with(&format!(r"{dir_name}\")) {
            return Some(format!("路径位于受保护的「{label}」，严禁直接搬动或清理"));
        }
    }

    let protected_root_files = [
        "pagefile.sys",
        "hiberfil.sys",
        "swapfile.sys",
        "bootmgr",
        "bootnxt",
        "ntldr",
    ];
    if protected_root_files.contains(&rest) {
        return Some(format!("路径为 Windows 系统核心启动/分页文件（{rest}），已硬拦截"));
    }

    None
}

/// 检查路径自身及其每个存在的祖先是否为 Windows 重解析点（符号链接 / 目录联接 / 挂载点）
pub fn find_reparse_point_in_chain(path: &Path) -> Option<PathBuf> {
    let mut cur: Option<&Path> = Some(path);
    while let Some(p) = cur {
        // 跳过盘符根（如 C:\）
        let norm = normalize_path_key(&p.to_string_lossy());
        if is_drive_root_key(&norm) {
            break;
        }
        if is_path_reparse_point(p) {
            return Some(p.to_path_buf());
        }
        cur = p.parent();
    }
    None
}

pub fn is_path_reparse_point(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(target_os = "windows")]
    {
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn safety_guard_blocks_system_roots_traversal_apps_and_winatlas_dirs() {
        let tmp = TempDir::new().unwrap();
        let catalog = tmp.path().join("winatlas_catalog");
        let app_dir = tmp.path().join("MyApps").join("MyEditor");
        std::fs::create_dir_all(&catalog).unwrap();
        std::fs::create_dir_all(&app_dir).unwrap();

        let mut guard = PathSafetyGuard::new_base();
        guard.add_winatlas_data_dir(&catalog);
        guard.add_protected_app_dir(&app_dir.to_string_lossy());

        // 盘符根与系统目录大小写、斜杠变体全部拦截
        assert_eq!(
            guard.check_source_path(r"C:\").block_code(),
            Some("DRIVE_ROOT_PROTECTED")
        );
        assert_eq!(
            guard.check_source_path("d:/").block_code(),
            Some("DRIVE_ROOT_PROTECTED")
        );
        assert_eq!(
            guard.check_source_path(r"c:\WINDOWS\System32\cmd.exe").block_code(),
            Some("SYSTEM_PATH_PROTECTED")
        );
        assert_eq!(
            guard.check_source_path(r"D:\Program Files\SomeApp\app.exe").block_code(),
            Some("SYSTEM_PATH_PROTECTED")
        );
        assert_eq!(
            guard.check_source_path(r"C:\$Recycle.Bin\S-1-5").block_code(),
            Some("SYSTEM_PATH_PROTECTED")
        );
        assert_eq!(
            guard.check_source_path(r"C:\Users\Demo").block_code(),
            Some("USER_ROOT_PROTECTED")
        );

        // 相对路径与 .. 逃逸拦截
        assert_eq!(
            guard.check_source_path(r"relative\file.txt").block_code(),
            Some("RELATIVE_PATH_NOT_ALLOWED")
        );
        assert_eq!(
            guard.check_source_path(r"D:\Temp\..\Windows\win.ini").block_code(),
            Some("PATH_TRAVERSAL_BLOCKED")
        );

        // WinAtlas 自身数据目录拦截
        assert_eq!(
            guard
                .check_source_path(&catalog.join("rules.toml").to_string_lossy())
                .block_code(),
            Some("WINATLAS_DATA_PROTECTED")
        );

        // 应用安装本体及其子目录和父容器均被拦截
        assert_eq!(
            guard
                .check_source_path(&app_dir.join("editor.exe").to_string_lossy())
                .block_code(),
            Some("APP_INSTALL_PROTECTED")
        );
        assert_eq!(
            guard
                .check_source_path(&tmp.path().join("MyApps").to_string_lossy())
                .block_code(),
            Some("APP_INSTALL_ANCESTOR_PROTECTED")
        );

        // 普通沙箱目录内文件应放行
        let safe_file = tmp.path().join("SandboxDownloads").join("old_setup.exe");
        assert!(guard.check_source_path(&safe_file.to_string_lossy()).is_allowed());

        // 终端安全软件反勒索诱饵硬拦截
        assert_eq!(
            guard
                .check_source_path(&tmp.path().join("!!!!!2673185631").to_string_lossy())
                .block_code(),
            Some("EDR_DECOY_PROTECTED")
        );
        assert_eq!(
            guard
                .check_source_path(&tmp.path().join("XORXOR10844604.doc").to_string_lossy())
                .block_code(),
            Some("EDR_DECOY_PROTECTED")
        );
        assert_eq!(
            guard
                .check_source_path(&tmp.path().join("ZZZZZ4234323830.sql").to_string_lossy())
                .block_code(),
            Some("EDR_DECOY_PROTECTED")
        );
        assert_eq!(
            guard
                .check_source_path(&tmp.path().join("dApfr296082889.pst").to_string_lossy())
                .block_code(),
            Some("EDR_DECOY_PROTECTED")
        );

        // 用户密钥点目录与 .config 顶层容器硬拦截
        if let Some(home) = dirs::home_dir() {
            assert_eq!(
                guard
                    .check_source_path(&home.join(".ssh").to_string_lossy())
                    .block_code(),
                Some("CREDENTIAL_DIR_PROTECTED")
            );
            assert_eq!(
                guard
                    .check_source_path(&home.join(".ssh").join("id_rsa").to_string_lossy())
                    .block_code(),
                Some("CREDENTIAL_DIR_PROTECTED")
            );
            assert_eq!(
                guard
                    .check_source_path(&home.join(".gnupg").to_string_lossy())
                    .block_code(),
                Some("CREDENTIAL_DIR_PROTECTED")
            );
            assert_eq!(
                guard
                    .check_source_path(&home.join(".config").to_string_lossy())
                    .block_code(),
                Some("USER_ROOT_PROTECTED")
            );
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn safety_guard_blocks_windows_directory_junction() {
        let tmp = TempDir::new().unwrap();
        let real_target = tmp.path().join("RealData");
        let junction_path = tmp.path().join("LinkedData");
        std::fs::create_dir_all(&real_target).unwrap();
        std::fs::write(real_target.join("important.txt"), b"keep").unwrap();

        let status = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junction_path.to_string_lossy(),
                &real_target.to_string_lossy(),
            ])
            .output()
            .unwrap();
        assert!(status.status.success(), "创建测试目录联接失败");

        let guard = PathSafetyGuard::new_base();
        assert_eq!(
            guard
                .check_source_path(&junction_path.to_string_lossy())
                .block_code(),
            Some("REPARSE_POINT_PROTECTED")
        );
        assert_eq!(
            guard
                .check_source_path(&junction_path.join("important.txt").to_string_lossy())
                .block_code(),
            Some("REPARSE_POINT_PROTECTED")
        );
    }
}
