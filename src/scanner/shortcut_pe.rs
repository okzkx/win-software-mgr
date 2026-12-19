//! Windows 快捷方式（.lnk）目标解析与 PE 可执行文件版本元数据读取。

use std::path::{Path, PathBuf};

/// 从 PE 可执行文件或 DLL 版本资源提取的软件身份信息
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PeVersionInfo {
    pub product_name: Option<String>,
    pub company_name: Option<String>,
    pub file_description: Option<String>,
    pub file_version: Option<String>,
}

/// 解析出的 .lnk 快捷方式信息
#[derive(Debug, Clone)]
pub struct ResolvedShortcut {
    pub shortcut_path: PathBuf,
    pub shortcut_name: String,
    pub target_path: PathBuf,
}

#[cfg(target_os = "windows")]
mod imp {
    use super::PeVersionInfo;
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
    use windows::core::{Interface, PCWSTR};

    fn to_wide_null(path: &Path) -> Vec<u16> {
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn str_to_wide_null(s: &str) -> Vec<u16> {
        OsString::from(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    /// 使用 COM IShellLinkW 解析 .lnk 指向的目标路径
    pub fn resolve_lnk_target(lnk_path: &Path) -> Option<PathBuf> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;
            let wide_path = to_wide_null(lnk_path);
            persist.Load(PCWSTR(wide_path.as_ptr()), STGM_READ).ok()?;

            let mut target_buf = vec![0u16; 1024];
            link.GetPath(&mut target_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
                .ok()?;

            let len = target_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(target_buf.len());
            let target_str = OsString::from_wide(&target_buf[..len])
                .to_string_lossy()
                .trim()
                .to_string();
            if target_str.is_empty() {
                return None;
            }
            Some(PathBuf::from(target_str))
        }
    }

    fn query_version_field(data: &[u8], lang: u16, codepage: u16, field: &str) -> Option<String> {
        let sub_block = format!(r"\StringFileInfo\{lang:04x}{codepage:04x}\{field}");
        let wide_block = str_to_wide_null(&sub_block);
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len: u32 = 0;

        let ok = unsafe {
            VerQueryValueW(
                data.as_ptr().cast::<c_void>(),
                PCWSTR(wide_block.as_ptr()),
                &mut ptr,
                &mut len,
            )
            .as_bool()
        };
        if !ok || ptr.is_null() || len == 0 {
            return None;
        }
        let slice = unsafe { std::slice::from_raw_parts(ptr.cast::<u16>(), len as usize) };
        let trimmed_len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let text = OsString::from_wide(&slice[..trimmed_len])
            .to_string_lossy()
            .trim()
            .to_string();
        if text.is_empty() { None } else { Some(text) }
    }

    /// 读取 Windows PE 文件的版本资源（ProductName / CompanyName / FileDescription）
    pub fn read_pe_version_info(path: &Path) -> Option<PeVersionInfo> {
        let wide = to_wide_null(path);
        let mut handle = 0u32;
        let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), Some(&mut handle)) };
        if size == 0 || size > 4 * 1024 * 1024 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        unsafe {
            GetFileVersionInfoW(
                PCWSTR(wide.as_ptr()),
                Some(0),
                size,
                buf.as_mut_ptr().cast::<c_void>(),
            )
            .ok()?;
        }

        // 先读取 Translation 表拿到语言与代码页，失败则回退到英文(0409/04b0)与简体中文(0804/04b0)
        let mut lang_candidates: Vec<(u16, u16)> = Vec::new();
        let trans_block = str_to_wide_null(r"\VarFileInfo\Translation");
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len: u32 = 0;
        let has_trans = unsafe {
            VerQueryValueW(
                buf.as_ptr().cast::<c_void>(),
                PCWSTR(trans_block.as_ptr()),
                &mut ptr,
                &mut len,
            )
            .as_bool()
        };
        if has_trans && !ptr.is_null() && len >= 4 {
            let pair_count = (len as usize) / 4;
            let words = unsafe { std::slice::from_raw_parts(ptr.cast::<u16>(), pair_count * 2) };
            for pair in words.as_chunks::<2>().0 {
                lang_candidates.push((pair[0], pair[1]));
            }
        }
        for fallback in [(0x0409, 0x04B0), (0x0804, 0x04B0), (0x0409, 0x04E4)] {
            if !lang_candidates.contains(&fallback) {
                lang_candidates.push(fallback);
            }
        }

        let mut info = PeVersionInfo::default();
        for (lang, cp) in lang_candidates {
            if info.product_name.is_none() {
                info.product_name = query_version_field(&buf, lang, cp, "ProductName");
            }
            if info.company_name.is_none() {
                info.company_name = query_version_field(&buf, lang, cp, "CompanyName");
            }
            if info.file_description.is_none() {
                info.file_description = query_version_field(&buf, lang, cp, "FileDescription");
            }
            if info.file_version.is_none() {
                info.file_version = query_version_field(&buf, lang, cp, "ProductVersion")
                    .or_else(|| query_version_field(&buf, lang, cp, "FileVersion"));
            }
            if info.product_name.is_some() && info.company_name.is_some() {
                break;
            }
        }

        if info.product_name.is_none()
            && info.company_name.is_none()
            && info.file_description.is_none()
        {
            None
        } else {
            Some(info)
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::PeVersionInfo;
    use std::path::{Path, PathBuf};

    pub fn resolve_lnk_target(_lnk_path: &Path) -> Option<PathBuf> {
        None
    }

    pub fn read_pe_version_info(_path: &Path) -> Option<PeVersionInfo> {
        None
    }
}

pub use imp::{read_pe_version_info, resolve_lnk_target};

/// 递归收集开始菜单与桌面上的 .lnk 快捷方式（限制深度避免异常循环）
pub fn scan_shortcuts_in_dirs(roots: &[PathBuf]) -> Vec<ResolvedShortcut> {
    let mut results = Vec::new();
    for root in roots {
        if root.is_dir() {
            collect_lnk_recursive(root, 0, 3, &mut results);
        }
    }
    results
}

fn collect_lnk_recursive(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<ResolvedShortcut>,
) {
    if depth > max_depth {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if is_reparse_point(&meta) {
            continue;
        }
        if meta.is_dir() {
            collect_lnk_recursive(&path, depth + 1, max_depth, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            && let Some(target_path) = resolve_lnk_target(&path)
        {
            let shortcut_name = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            // 跳过卸载快捷方式本身，避免把卸载入口当成独立应用
            let lower = shortcut_name.to_ascii_lowercase();
            if lower.contains("uninstall") || lower.contains("卸载") {
                continue;
            }
            out.push(ResolvedShortcut {
                shortcut_path: path,
                shortcut_name,
                target_path,
            });
        }
    }
}

#[cfg(target_os = "windows")]
pub fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

#[cfg(not(target_os = "windows"))]
pub fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}
