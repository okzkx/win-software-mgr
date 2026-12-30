//! Windows 注册表扫描：读取 64/32 位卸载项与 App Paths，发现系统与用户安装的应用。

use std::collections::HashMap;
use std::path::Path;

use crate::format::normalize_path_key;
use crate::model::InstallSource;

/// 从注册表直接采集到的原始应用条目
#[derive(Debug, Clone)]
pub struct RawRegistryApp {
    pub registry_key_name: String,
    pub display_name: String,
    pub display_version: Option<String>,
    pub publisher: Option<String>,
    pub install_location: Option<String>,
    pub display_icon_path: Option<String>,
    pub display_icon_index: i32,
    pub uninstall_string: Option<String>,
    pub install_date: Option<String>,
    pub estimated_size_bytes: Option<u64>,
    pub source: InstallSource,
}

/// 从 App Paths 读取到的可执行文件直连映射（小写 exe 名 -> 完整路径）
pub type AppPathsMap = HashMap<String, String>;

#[cfg(target_os = "windows")]
mod imp {
    use super::{AppPathsMap, RawRegistryApp};
    use crate::model::InstallSource;
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
        REG_DWORD, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegEnumKeyExW,
        RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    struct OwnedHkey(HKEY);

    impl Drop for OwnedHkey {
        fn drop(&mut self) {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        OsString::from(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn open_key(root: HKEY, subkey: &str, extra_flags: u32) -> Option<OwnedHkey> {
        let wide = to_wide_null(subkey);
        let mut handle = HKEY::default();
        let access = KEY_READ.0 | extra_flags;
        let status = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR(wide.as_ptr()),
                Some(0),
                windows::Win32::System::Registry::REG_SAM_FLAGS(access),
                &mut handle,
            )
        };
        if status == ERROR_SUCCESS {
            Some(OwnedHkey(handle))
        } else {
            None
        }
    }

    fn query_string(key: HKEY, value_name: &str) -> Option<String> {
        let wide_name = to_wide_null(value_name);
        let name_ptr = if value_name.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(wide_name.as_ptr())
        };
        let mut value_type = REG_VALUE_TYPE(0);
        let mut byte_len: u32 = 0;

        let first = unsafe {
            RegQueryValueExW(
                key,
                name_ptr,
                None,
                Some(&mut value_type),
                None,
                Some(&mut byte_len),
            )
        };
        if first != ERROR_SUCCESS || byte_len == 0 {
            return None;
        }
        if value_type != REG_SZ && value_type != REG_EXPAND_SZ {
            return None;
        }

        let mut buf = vec![0u8; byte_len as usize];
        let second = unsafe {
            RegQueryValueExW(
                key,
                name_ptr,
                None,
                Some(&mut value_type),
                Some(buf.as_mut_ptr()),
                Some(&mut byte_len),
            )
        };
        if second != ERROR_SUCCESS {
            return None;
        }

        let u16_slice: Vec<u16> = buf[..byte_len as usize]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&chunk| u16::from_le_bytes(chunk))
            .collect();
        let trimmed_len = u16_slice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(u16_slice.len());
        let text = OsString::from_wide(&u16_slice[..trimmed_len])
            .to_string_lossy()
            .trim()
            .to_string();
        if text.is_empty() {
            None
        } else {
            Some(expand_basic_env(&text))
        }
    }

    fn query_dword(key: HKEY, value_name: &str) -> Option<u32> {
        let wide_name = to_wide_null(value_name);
        let mut value_type = REG_VALUE_TYPE(0);
        let mut data: u32 = 0;
        let mut byte_len: u32 = std::mem::size_of::<u32>() as u32;
        let status = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(wide_name.as_ptr()),
                None,
                Some(&mut value_type),
                Some((&mut data as *mut u32).cast::<u8>()),
                Some(&mut byte_len),
            )
        };
        if status == ERROR_SUCCESS && value_type == REG_DWORD {
            Some(data)
        } else {
            None
        }
    }

    fn enum_subkeys(key: HKEY) -> Vec<String> {
        let mut names = Vec::new();
        let mut index = 0u32;
        loop {
            let mut buf = vec![0u16; 512];
            let mut len = buf.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    key,
                    index,
                    Some(windows::core::PWSTR(buf.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if status != ERROR_SUCCESS {
                break;
            }
            let name = OsString::from_wide(&buf[..len as usize])
                .to_string_lossy()
                .to_string();
            names.push(name);
            index += 1;
        }
        names
    }

    fn expand_basic_env(input: &str) -> String {
        let mut out = input.to_string();
        for var in [
            "LOCALAPPDATA",
            "APPDATA",
            "USERPROFILE",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramData",
            "SystemRoot",
            "WINDIR",
        ] {
            let token = format!("%{var}%");
            if out.to_ascii_lowercase().contains(&token.to_ascii_lowercase())
                && let Ok(val) = std::env::var(var)
            {
                let lower = out.to_ascii_lowercase();
                let target = token.to_ascii_lowercase();
                if let Some(pos) = lower.find(&target) {
                    out.replace_range(pos..pos + token.len(), &val);
                }
            }
        }
        out
    }

    fn read_uninstall_hive(
        root: HKEY,
        subkey: &str,
        extra_flags: u32,
        source: InstallSource,
        out: &mut Vec<RawRegistryApp>,
    ) {
        let Some(parent) = open_key(root, subkey, extra_flags) else {
            return;
        };
        for child_name in enum_subkeys(parent.0) {
            let Some(child) = open_key(parent.0, &child_name, extra_flags) else {
                continue;
            };
            // 跳过内部系统补丁或父组件子项，减少噪声
            if query_dword(child.0, "SystemComponent").unwrap_or(0) == 1 {
                continue;
            }
            if query_string(child.0, "ParentKeyName").is_some() {
                continue;
            }
            let Some(display_name) = query_string(child.0, "DisplayName") else {
                continue;
            };
            let display_version = query_string(child.0, "DisplayVersion");
            let publisher = query_string(child.0, "Publisher");
            let install_location = query_string(child.0, "InstallLocation")
                .map(|s| s.trim_matches('"').trim().to_string())
                .filter(|s| !s.is_empty());
            let (display_icon_path, display_icon_index) = query_string(child.0, "DisplayIcon")
                .and_then(|s| super::parse_icon_location(&s))
                .map(|(p, idx)| (Some(p), idx))
                .unwrap_or((None, 0));
            let uninstall_string = query_string(child.0, "QuietUninstallString")
                .or_else(|| query_string(child.0, "UninstallString"));
            let install_date = query_string(child.0, "InstallDate");
            // 注册表 EstimatedSize 单位为 KB
            let estimated_size_bytes =
                query_dword(child.0, "EstimatedSize").map(|kb| u64::from(kb) * 1024);

            out.push(RawRegistryApp {
                registry_key_name: child_name,
                display_name,
                display_version,
                publisher,
                install_location,
                display_icon_path,
                display_icon_index,
                uninstall_string,
                install_date,
                estimated_size_bytes,
                source,
            });
        }
    }

    pub fn scan_uninstall_registry() -> Vec<RawRegistryApp> {
        let mut apps = Vec::new();
        let uninstall_subkey = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

        read_uninstall_hive(
            HKEY_LOCAL_MACHINE,
            uninstall_subkey,
            KEY_WOW64_64KEY.0,
            InstallSource::RegistrySystem,
            &mut apps,
        );
        read_uninstall_hive(
            HKEY_LOCAL_MACHINE,
            uninstall_subkey,
            KEY_WOW64_32KEY.0,
            InstallSource::RegistrySystem,
            &mut apps,
        );
        read_uninstall_hive(
            HKEY_CURRENT_USER,
            uninstall_subkey,
            0,
            InstallSource::RegistryUser,
            &mut apps,
        );

        apps
    }

    pub fn scan_app_paths() -> AppPathsMap {
        let mut map = HashMap::new();
        let subkey = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
        for (root, flags) in [
            (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY.0),
            (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY.0),
            (HKEY_CURRENT_USER, 0),
        ] {
            let Some(parent) = open_key(root, subkey, flags) else {
                continue;
            };
            for exe_name in enum_subkeys(parent.0) {
                let Some(child) = open_key(parent.0, &exe_name, flags) else {
                    continue;
                };
                if let Some(raw_path) = query_string(child.0, "") {
                    let cleaned = raw_path.trim_matches('"').trim().to_string();
                    if !cleaned.is_empty() {
                        map.entry(exe_name.to_ascii_lowercase()).or_insert(cleaned);
                    }
                }
            }
        }
        map
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::{AppPathsMap, RawRegistryApp};
    pub fn scan_uninstall_registry() -> Vec<RawRegistryApp> {
        Vec::new()
    }
    pub fn scan_app_paths() -> AppPathsMap {
        AppPathsMap::new()
    }
}

pub use imp::{scan_app_paths, scan_uninstall_registry};

/// 解析注册表 DisplayIcon 字符串，保留路径与末尾 `,N` 图标索引（兼容正负资源 ID）
pub fn parse_icon_location(raw: &str) -> Option<(String, i32)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (path_part, icon_index) = if let Some(comma) = trimmed.rfind(',') {
        let tail = trimmed[comma + 1..].trim();
        if !tail.is_empty()
            && tail
                .strip_prefix('-')
                .unwrap_or(tail)
                .chars()
                .all(|c| c.is_ascii_digit())
            && let Ok(parsed) = tail.parse::<i32>()
        {
            (&trimmed[..comma], parsed)
        } else {
            (trimmed, 0)
        }
    } else {
        (trimmed, 0)
    };
    let cleaned = path_part.trim().trim_matches('"').trim();
    if cleaned.is_empty() {
        None
    } else {
        Some((cleaned.to_string(), icon_index))
    }
}

/// 清理注册表 DisplayIcon 字符串（去除引号和末尾 `,0` 图标索引）
pub fn clean_icon_path(raw: &str) -> Option<String> {
    parse_icon_location(raw).map(|(path, _)| path)
}

/// 从 UninstallString 提取潜在的可执行文件所在目录（仅在不是 msiexec 时使用）
pub fn extract_dir_from_uninstall_command(cmd: &str) -> Option<String> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    let exe_str = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next()?
    } else {
        let lower = trimmed.to_ascii_lowercase();
        let pos = lower.find(".exe")?;
        &trimmed[..pos + 4]
    };
    let exe_lower = exe_str.to_ascii_lowercase();
    if exe_lower.contains("msiexec")
        || exe_lower.contains("rundll32")
        || exe_lower.contains("cmd.exe")
        || exe_lower.contains("powershell")
        || exe_lower.contains("windows\\installer")
        || exe_lower.contains("package cache")
    {
        return None;
    }
    let parent = Path::new(exe_str).parent()?;
    let key = normalize_path_key(&parent.to_string_lossy());
    // 防止误取根目录或系统目录
    if key.len() <= 3 || key.ends_with(r"\system32") || key.ends_with(r"\syswow64") {
        return None;
    }
    Some(parent.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_display_icon_path_and_index() {
        assert_eq!(
            parse_icon_location(r#""C:\Program Files\Demo\app.exe",0"#),
            Some((r"C:\Program Files\Demo\app.exe".to_string(), 0))
        );
        assert_eq!(
            parse_icon_location(r#"C:\Program Files\Demo\icons.dll,-102"#),
            Some((r"C:\Program Files\Demo\icons.dll".to_string(), -102))
        );
        assert_eq!(
            parse_icon_location(r#""C:\Apps\My,App\logo.ico""#),
            Some((r"C:\Apps\My,App\logo.ico".to_string(), 0))
        );
        assert_eq!(
            clean_icon_path(r#""C:\Program Files\Demo\app.exe",3"#).as_deref(),
            Some(r"C:\Program Files\Demo\app.exe")
        );
    }
}
