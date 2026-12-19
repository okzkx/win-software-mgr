//! 微软商店 AppX / MSIX 应用发现：只读读取当前用户的 AppModel 注册表，
//! 提取商店应用安装目录并配对 `%LOCALAPPDATA%\Packages\<PackageFamilyName>` 沙箱数据目录。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::format::normalize_path_key;

/// 解析出的微软商店 AppX / MSIX 应用记录
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppxPackageRecord {
    pub package_full_name: String,
    pub package_family_name: String,
    pub package_name: String,
    pub display_name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub install_location: Option<PathBuf>,
    pub sandbox_dir: Option<PathBuf>,
    pub is_framework: bool,
}

/// 从 `PackageFullName` 拆出 `(package_name, version, package_family_name)`
///
/// 典型格式：`<Name>_<Version>_<Arch>_<ResourceId>_<PublisherId>`
/// 例如：`Microsoft.WindowsTerminal_1.21.2911.0_x64__8wekyb3d8bbwe`
/// -> `("Microsoft.WindowsTerminal", Some("1.21.2911.0"), "Microsoft.WindowsTerminal_8wekyb3d8bbwe")`
pub fn parse_package_full_name(full_name: &str) -> Option<(String, Option<String>, String)> {
    let trimmed = full_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split('_').collect();
    if parts.len() < 2 {
        return None;
    }
    let pkg_name = parts[0].trim();
    let pub_id = parts.last()?.trim();
    if pkg_name.is_empty() || pub_id.is_empty() {
        return None;
    }
    let version = parts
        .get(1)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && s.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(ToString::to_string);
    let family = format!("{pkg_name}_{pub_id}");
    Some((pkg_name.to_string(), version, family))
}

/// 判断是否为商店底层运行框架/语言资源包（归类为运行时组件，避免混作普通应用）
pub fn is_framework_package(package_name: &str) -> bool {
    let lower = package_name.to_ascii_lowercase();
    const FRAMEWORK_PREFIXES: &[&str] = &[
        "microsoft.vclibs",
        "microsoft.ui.xaml",
        "microsoft.net.native",
        "microsoft.windowsappruntime",
        "microsoft.services.store.engagement",
        "microsoft.directx",
        "microsoft.advertising",
        "microsoft.windows.appruntime",
        "microsoft.winget.source",
        "microsoft.desktopappinstaller",
        "microsoft.languages.",
        "microsoft.heifimageextension",
        "microsoft.hevcvideoextension",
        "microsoft.vp9videoextensions",
        "microsoft.webpimageextension",
        "microsoft.av1videoextension",
        "microsoft.mpeg2videoextension",
        "microsoft.rawimageextension",
        "microsoft.webmediaextensions",
    ];
    FRAMEWORK_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
        || lower.contains(".framework")
        || lower.ends_with(".vclibs")
}

/// 清洗间接资源名（如 `@{Microsoft.WindowsTerminal_...}`）并生成易读显示名
pub fn clean_appx_display_name(raw_display: Option<&str>, package_name: &str) -> String {
    if let Some(raw) = raw_display {
        let t = raw.trim();
        if !t.is_empty() && !t.starts_with("@{") && !t.starts_with("ms-resource:") {
            return t.to_string();
        }
    }

    // 从包名生成友好名称（如 Microsoft.WindowsTerminal -> Windows Terminal）
    let stripped = package_name
        .strip_prefix("Microsoft.")
        .or_else(|| package_name.strip_prefix("MicrosoftWindows."))
        .or_else(|| package_name.strip_prefix("Windows."))
        .unwrap_or(package_name);

    let last_seg = stripped.rsplit('.').next().unwrap_or(stripped);
    let mut friendly = String::with_capacity(last_seg.len() + 8);
    let mut prev_lower = false;
    for ch in last_seg.chars() {
        if ch == '.' || ch == '_' || ch == '-' {
            if !friendly.ends_with(' ') && !friendly.is_empty() {
                friendly.push(' ');
            }
            prev_lower = false;
            continue;
        }
        if ch.is_ascii_uppercase() && prev_lower {
            friendly.push(' ');
        }
        friendly.push(ch);
        prev_lower = ch.is_ascii_lowercase();
    }
    let result = friendly.trim().to_string();
    if result.is_empty() {
        package_name.to_string()
    } else {
        result
    }
}

/// 推断商店应用的厂商前缀
pub fn infer_publisher_from_package_name(package_name: &str) -> Option<String> {
    let lower = package_name.to_ascii_lowercase();
    if lower.starts_with("microsoft.") || lower.starts_with("microsoftwindows.") {
        return Some("Microsoft Corporation".to_string());
    }
    if lower.starts_with("nvidia") {
        return Some("NVIDIA Corporation".to_string());
    }
    if lower.starts_with("intel") {
        return Some("Intel Corporation".to_string());
    }
    if lower.starts_with("realtek") {
        return Some("Realtek Semiconductor".to_string());
    }
    if lower.starts_with("appleinc.") {
        return Some("Apple Inc.".to_string());
    }
    if lower.starts_with("adobe") {
        return Some("Adobe Inc.".to_string());
    }
    let first = package_name.split('.').next()?.trim();
    if first.len() >= 3 && !first.chars().all(|c| c.is_ascii_digit()) {
        Some(first.to_string())
    } else {
        None
    }
}

/// 根据 `PackageFamilyName` 拼出 `%LOCALAPPDATA%\Packages\<Family>` 沙箱路径
pub fn resolve_sandbox_dir(local_app_data: &Path, family_name: &str) -> PathBuf {
    local_app_data.join("Packages").join(family_name)
}

/// 只读采集当前用户已安装的微软商店 AppX/MSIX 应用列表（绝不修改权限或触发提权）
#[cfg(target_os = "windows")]
pub fn discover_appx_packages() -> Vec<AppxPackageRecord> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
        RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    struct OwnedKey(HKEY);
    impl Drop for OwnedKey {
        fn drop(&mut self) {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsString::from(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn open_ro(root: HKEY, subkey: &str) -> Option<OwnedKey> {
        let wide = to_wide(subkey);
        let mut h = HKEY::default();
        let status =
            unsafe { RegOpenKeyExW(root, PCWSTR(wide.as_ptr()), Some(0), KEY_READ, &mut h) };
        if status == ERROR_SUCCESS {
            Some(OwnedKey(h))
        } else {
            None
        }
    }

    fn read_reg_str(key: HKEY, name: &str) -> Option<String> {
        let wide = to_wide(name);
        let mut ty = REG_VALUE_TYPE(0);
        let mut len: u32 = 0;
        let first = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(wide.as_ptr()),
                None,
                Some(&mut ty),
                None,
                Some(&mut len),
            )
        };
        if first != ERROR_SUCCESS || len == 0 || (ty != REG_SZ && ty != REG_EXPAND_SZ) {
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        let second = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(wide.as_ptr()),
                None,
                Some(&mut ty),
                Some(buf.as_mut_ptr()),
                Some(&mut len),
            )
        };
        if second != ERROR_SUCCESS {
            return None;
        }
        let u16s: Vec<u16> = buf[..len as usize]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect();
        let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
        let text = OsString::from_wide(&u16s[..end])
            .to_string_lossy()
            .trim()
            .to_string();
        if text.is_empty() { None } else { Some(text) }
    }

    let local_app_data = dirs::data_local_dir();
    let repo_subkey =
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let Some(repo_key) = open_ro(HKEY_CURRENT_USER, repo_subkey) else {
        return Vec::new();
    };

    let mut records = Vec::new();
    let mut seen_families: HashSet<String> = HashSet::new();
    let mut index: u32 = 0;

    loop {
        let mut name_buf = [0u16; 512];
        let mut name_len = name_buf.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                repo_key.0,
                index,
                Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            break;
        }
        index += 1;

        let full_name = OsString::from_wide(&name_buf[..name_len as usize])
            .to_string_lossy()
            .trim()
            .to_string();

        let Some((package_name, version, family_name)) = parse_package_full_name(&full_name) else {
            continue;
        };

        // 跳过纯资源语言包（如 `_neutral_split.scale-125_` 或 `.language-zh`）
        let lower_full = full_name.to_ascii_lowercase();
        if lower_full.contains("_neutral_split.") || lower_full.contains(".language-") {
            continue;
        }

        let family_key = normalize_path_key(&family_name);
        if !seen_families.insert(family_key) {
            continue;
        }

        let Some(pkg_key) = open_ro(repo_key.0, &full_name) else {
            continue;
        };

        let raw_display = read_reg_str(pkg_key.0, "DisplayName");
        let root_folder = read_reg_str(pkg_key.0, "PackageRootFolder").map(PathBuf::from);
        let display_name = clean_appx_display_name(raw_display.as_deref(), &package_name);
        let publisher = infer_publisher_from_package_name(&package_name);
        let is_framework = is_framework_package(&package_name);

        let sandbox_dir = local_app_data
            .as_deref()
            .map(|base| resolve_sandbox_dir(base, &family_name))
            .filter(|p| p.is_dir());

        records.push(AppxPackageRecord {
            package_full_name: full_name,
            package_family_name: family_name,
            package_name,
            display_name,
            publisher,
            version,
            install_location: root_folder,
            sandbox_dir,
            is_framework,
        });
    }

    records
}

#[cfg(not(target_os = "windows"))]
pub fn discover_appx_packages() -> Vec<AppxPackageRecord> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appx_full_name_display_and_sandbox_resolution_work() {
        let (pkg, ver, family) =
            parse_package_full_name("Microsoft.WindowsTerminal_1.21.2911.0_x64__8wekyb3d8bbwe")
                .expect("应正确解析商店包全名");
        assert_eq!(pkg, "Microsoft.WindowsTerminal");
        assert_eq!(ver.as_deref(), Some("1.21.2911.0"));
        assert_eq!(family, "Microsoft.WindowsTerminal_8wekyb3d8bbwe");
        assert!(!is_framework_package(&pkg));
        assert_eq!(
            clean_appx_display_name(Some("@{Microsoft.WindowsTerminal_1.21?ms-resource://title}"), &pkg),
            "Windows Terminal"
        );
        assert_eq!(
            resolve_sandbox_dir(Path::new(r"C:\Users\Demo\AppData\Local"), &family),
            PathBuf::from(
                r"C:\Users\Demo\AppData\Local\Packages\Microsoft.WindowsTerminal_8wekyb3d8bbwe"
            )
        );

        assert!(is_framework_package("Microsoft.VCLibs.140.00.UWPDesktop"));
        assert!(is_framework_package("Microsoft.UI.Xaml.2.8"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn real_machine_appx_discovery_does_not_crash() {
        let pkgs = discover_appx_packages();
        // 普通 Windows 10/11 均存在系统内置或商店应用；不强依赖特定软件，但应能安全枚举不崩溃
        for p in &pkgs {
            assert!(!p.package_family_name.is_empty());
            assert!(!p.display_name.is_empty());
        }
    }
}
