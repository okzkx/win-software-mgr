//! Windows Installer（MSI）只读产品与文件级组件锚点采集器。
//!
//! 严格通过只读注册表读取 `Installer\UserData\S-1-5-18\Products` 与 `Components`，
//! 绝不调用可能触发 MSI 自修复弹窗的 `MsiGetComponentPath` 接口。

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::format::{normalize_path_key, slugify_id};
use crate::model::AttributionRole;
use crate::scanner::anchors::{AuthorityAnchor, AuthorityAnchorSet, AuthorityAnchorSource};

/// 解析出的单个 MSI 已安装产品信息
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsiProductInfo {
    pub compressed_guid: String,
    pub display_name: String,
    pub publisher: Option<String>,
    pub install_location: Option<String>,
}

/// 采集出的 MSI 锚点汇总
#[derive(Debug, Clone, Default)]
pub struct MsiDiscoveryResult {
    pub products: Vec<MsiProductInfo>,
    pub component_anchors: Vec<AuthorityAnchor>,
}

/// 清洗 MSI Components 注册表值中的路径字符串：
/// - 过滤注册表键路径（形如 `02:\Software\...`、`01:\...`）
/// - 修复 MSI 特殊占位符（形如 `C?\Program Files\...` -> `C:\Program Files\...`）
/// - 文件路径收敛到其所属目录；若落入系统公共顶层根（如 `C:\Windows\System32`）则忽略防误认领
pub fn normalize_msi_component_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.len() < 4 {
        return None;
    }

    // 跳过注册表型组件键（两位数字 + ":\"）
    let bytes = trimmed.as_bytes();
    if bytes[0].is_ascii_digit() && bytes[1].is_ascii_digit() && bytes[2] == b':' {
        return None;
    }

    // 处理 MSI 常见的 "C?\..." 格式
    let fixed = if bytes[0].is_ascii_alphabetic() && bytes[1] == b'?' && bytes[2] == b'\\' {
        format!("{}:{}", trimmed.chars().next()?, &trimmed[2..])
    } else if bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        trimmed.to_string()
    } else {
        return None;
    };

    let dir_path = if fixed.ends_with('\\') {
        fixed.trim_end_matches('\\').to_string()
    } else {
        Path::new(&fixed)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or(fixed)
    };

    let norm = normalize_path_key(&dir_path);
    if !is_specific_msi_anchor_dir(&norm) {
        return None;
    }
    Some(norm)
}

/// 判断目录是否足够具体以作为 MSI 应用锚点（屏蔽系统公共根与一级容器目录）
pub fn is_specific_msi_anchor_dir(norm_dir: &str) -> bool {
    if norm_dir.len() <= 3 {
        return false;
    }
    const FORBIDDEN_EXACT: &[&str] = &[
        r"c:\windows",
        r"c:\windows\system32",
        r"c:\windows\syswow64",
        r"c:\windows\winsxs",
        r"c:\windows\fonts",
        r"c:\windows\installer",
        r"c:\windows\system32\drivers",
        r"c:\program files",
        r"c:\program files (x86)",
        r"c:\program files\common files",
        r"c:\program files (x86)\common files",
        r"c:\programdata",
        r"c:\programdata\microsoft",
        r"c:\programdata\microsoft\windows\start menu\programs",
        r"c:\users",
    ];
    if FORBIDDEN_EXACT.contains(&norm_dir) {
        return false;
    }
    if norm_dir.starts_with(r"c:\windows\system32\")
        || norm_dir.starts_with(r"c:\windows\syswow64\")
        || norm_dir.starts_with(r"c:\windows\winsxs\")
        || norm_dir.starts_with(r"c:\windows\installer\")
        || norm_dir.starts_with(r"c:\windows\assembly\")
    {
        return false;
    }
    // 至少 2 级以上深度（如 c:\program files\vendor\app 或 d:\soft\tool）
    norm_dir.bytes().filter(|&b| b == b'\\').count() >= 2
}

/// 将采集到的 MSI 锚点写入统一 `AuthorityAnchorSet`
pub fn apply_msi_anchors(result: &MsiDiscoveryResult, anchors: &mut AuthorityAnchorSet) {
    for anchor in &result.component_anchors {
        anchors.insert_anchor(anchor.clone());
    }
}

/// 只读枚举本机 Windows Installer 产品及关键目录锚点（带扫描上限以保证耗时 < 150ms）
#[cfg(target_os = "windows")]
pub fn discover_msi_anchors() -> MsiDiscoveryResult {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, REG_EXPAND_SZ, REG_SAM_FLAGS, REG_SZ,
        REG_VALUE_TYPE, RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::{PCWSTR, PWSTR};

    const MAX_COMPONENT_KEYS_TO_SCAN: u32 = 20_000;
    const MAX_DIRS_PER_PRODUCT: usize = 48;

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
        let status = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR(wide.as_ptr()),
                Some(0),
                REG_SAM_FLAGS(KEY_READ.0 | KEY_WOW64_64KEY.0),
                &mut h,
            )
        };
        if status == ERROR_SUCCESS {
            Some(OwnedKey(h))
        } else {
            None
        }
    }

    fn read_str(key: HKEY, name: &str) -> Option<String> {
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
        let s = OsString::from_wide(&u16s[..end])
            .to_string_lossy()
            .trim()
            .to_string();
        if s.is_empty() { None } else { Some(s) }
    }

    let base = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18";
    let mut products_by_guid: HashMap<String, MsiProductInfo> = HashMap::new();
    let mut products: Vec<MsiProductInfo> = Vec::new();
    let mut component_anchors: Vec<AuthorityAnchor> = Vec::new();

    if let Some(prod_root) = open_ro(HKEY_LOCAL_MACHINE, &format!(r"{base}\Products")) {
        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 128];
            let mut name_len = name_buf.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    prod_root.0,
                    idx,
                    Some(PWSTR(name_buf.as_mut_ptr())),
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
            idx += 1;

            let guid = OsString::from_wide(&name_buf[..name_len as usize])
                .to_string_lossy()
                .trim()
                .to_ascii_uppercase();
            if guid.is_empty() {
                continue;
            }
            let Some(props) = open_ro(prod_root.0, &format!(r"{guid}\InstallProperties")) else {
                continue;
            };
            let Some(display_name) = read_str(props.0, "DisplayName") else {
                continue;
            };
            let publisher = read_str(props.0, "Publisher");
            let install_location = read_str(props.0, "InstallLocation");

            if let Some(loc) = &install_location
                && let Some(norm) = normalize_msi_component_path(&format!(r"{loc}\"))
            {
                component_anchors.push(AuthorityAnchor {
                    path_key: norm,
                    app_id_hint: slugify_id(&display_name),
                    app_name: display_name.clone(),
                    source: AuthorityAnchorSource::MsiComponent,
                    role: AttributionRole::InstallFiles,
                    confidence: 95,
                    detail: format!("MSI 产品安装目录（{display_name}）"),
                });
            }

            let info = MsiProductInfo {
                compressed_guid: guid.clone(),
                display_name,
                publisher,
                install_location,
            };
            products.push(info.clone());
            products_by_guid.insert(guid, info);
        }
    }

    if products_by_guid.is_empty() {
        return MsiDiscoveryResult {
            products,
            component_anchors,
        };
    }

    // 扫描 Components 表抽取产品关联目录锚点（每个产品只保留最多 MAX_DIRS_PER_PRODUCT 个独立目录）
    let mut dirs_per_product: HashMap<String, HashSet<String>> = HashMap::new();
    if let Some(comp_root) = open_ro(HKEY_LOCAL_MACHINE, &format!(r"{base}\Components")) {
        let mut comp_idx = 0u32;
        while comp_idx < MAX_COMPONENT_KEYS_TO_SCAN {
            let mut key_buf = [0u16; 128];
            let mut key_len = key_buf.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    comp_root.0,
                    comp_idx,
                    Some(PWSTR(key_buf.as_mut_ptr())),
                    &mut key_len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if status != ERROR_SUCCESS {
                break;
            }
            comp_idx += 1;

            let comp_guid = OsString::from_wide(&key_buf[..key_len as usize])
                .to_string_lossy()
                .into_owned();
            let Some(ckey) = open_ro(comp_root.0, &comp_guid) else {
                continue;
            };

            let mut val_idx = 0u32;
            loop {
                let mut vname_buf = [0u16; 128];
                let mut vname_len = vname_buf.len() as u32;
                let mut vtype: u32 = 0;
                let mut vdata = [0u8; 1024];
                let mut vdata_len = vdata.len() as u32;
                let st = unsafe {
                    RegEnumValueW(
                        ckey.0,
                        val_idx,
                        Some(PWSTR(vname_buf.as_mut_ptr())),
                        &mut vname_len,
                        None,
                        Some(&mut vtype),
                        Some(vdata.as_mut_ptr()),
                        Some(&mut vdata_len),
                    )
                };
                if st != ERROR_SUCCESS {
                    break;
                }
                val_idx += 1;

                if vtype != REG_SZ.0 && vtype != REG_EXPAND_SZ.0 {
                    continue;
                }
                let prod_guid = OsString::from_wide(&vname_buf[..vname_len as usize])
                    .to_string_lossy()
                    .trim()
                    .to_ascii_uppercase();
                let Some(prod) = products_by_guid.get(&prod_guid) else {
                    continue;
                };
                let seen_set = dirs_per_product.entry(prod_guid).or_default();
                if seen_set.len() >= MAX_DIRS_PER_PRODUCT {
                    continue;
                }

                let u16s: Vec<u16> = vdata[..vdata_len as usize]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&c| u16::from_le_bytes(c))
                    .collect();
                let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
                let raw_path = OsString::from_wide(&u16s[..end])
                    .to_string_lossy()
                    .into_owned();

                if let Some(norm_dir) = normalize_msi_component_path(&raw_path)
                    && seen_set.insert(norm_dir.clone())
                {
                    let role = if norm_dir.contains(r"\programdata\") {
                        AttributionRole::UserData
                    } else {
                        AttributionRole::InstallFiles
                    };
                    component_anchors.push(AuthorityAnchor {
                        path_key: norm_dir,
                        app_id_hint: slugify_id(&prod.display_name),
                        app_name: prod.display_name.clone(),
                        source: AuthorityAnchorSource::MsiComponent,
                        role,
                        confidence: 93,
                        detail: format!("MSI 组件登记路径（{}）", prod.display_name),
                    });
                }
            }
        }
    }

    MsiDiscoveryResult {
        products,
        component_anchors,
    }
}

#[cfg(not(target_os = "windows"))]
pub fn discover_msi_anchors() -> MsiDiscoveryResult {
    MsiDiscoveryResult::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msi_component_path_normalization_filters_registry_and_system_roots() {
        assert_eq!(
            normalize_msi_component_path(r"C?\Program Files\Common Files\Vendor\Tool\core.dll")
                .as_deref(),
            Some(r"c:\program files\common files\vendor\tool")
        );
        assert_eq!(
            normalize_msi_component_path(r"D:\ProgramData\MyVendor\Suite\").as_deref(),
            Some(r"d:\programdata\myvendor\suite")
        );
        // 忽略注册表组件项
        assert_eq!(
            normalize_msi_component_path(r"02:\Software\Vendor\App\InstallDir"),
            None
        );
        // 忽略系统公共目录防大面积误认领
        assert_eq!(
            normalize_msi_component_path(r"C:\Windows\System32\vcruntime140.dll"),
            None
        );
        assert_eq!(
            normalize_msi_component_path(r"C:\Program Files\Common Files\shared.dll"),
            None
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn real_machine_msi_discovery_completes_fast_and_safely() {
        let start = std::time::Instant::now();
        let res = discover_msi_anchors();
        let elapsed_ms = start.elapsed().as_millis();
        assert!(
            elapsed_ms < 5000,
            "只读 MSI 锚点采集应在数秒内完成，实际耗时 {elapsed_ms} ms"
        );
        for a in &res.component_anchors {
            assert!(!a.app_name.is_empty());
            assert!(is_specific_msi_anchor_dir(&a.path_key));
        }
    }
}
