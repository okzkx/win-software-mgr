//! Steam 库与游戏清单解析：读取 libraryfolders.vdf 与 appmanifest_*.acf，补全跨盘符 Steam 游戏真实本体路径与体积。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::format::normalize_path_ref;

/// 从 Steam appmanifest_<appid>.acf 解析出的已安装条目
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamAppManifest {
    pub appid: String,
    pub name: String,
    pub install_dir: PathBuf,
    pub size_on_disk: Option<u64>,
}

/// 扫描本机全部 Steam 库目录并返回按 appid 索引的已安装清单
pub fn discover_steam_manifests() -> HashMap<String, SteamAppManifest> {
    let mut manifests = HashMap::new();
    let library_roots = find_steam_library_roots();

    for library in library_roots {
        let steamapps = library.join("steamapps");
        let Ok(entries) = std::fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !(fname.starts_with("appmanifest_") && fname.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Some(manifest) = parse_appmanifest_acf(&text, &steamapps) {
                manifests.entry(manifest.appid.clone()).or_insert(manifest);
            }
        }
    }

    manifests
}

/// 解析单个 Steam `appmanifest_<appid>.acf` 文本
pub fn parse_appmanifest_acf(content: &str, steamapps_dir: &Path) -> Option<SteamAppManifest> {
    let mut appid: Option<String> = None;
    let mut name: Option<String> = None;
    let mut installdir: Option<String> = None;
    let mut size_on_disk: Option<u64> = None;

    for line in content.lines() {
        let Some((key, value)) = parse_vdf_kv_line(line) else {
            continue;
        };
        match key.to_ascii_lowercase().as_str() {
            "appid" if appid.is_none() => appid = Some(value),
            "name" if name.is_none() => name = Some(value),
            "installdir" if installdir.is_none() => installdir = Some(value),
            "sizeondisk" if size_on_disk.is_none() => {
                size_on_disk = value.parse::<u64>().ok().filter(|&v| v > 0);
            }
            _ => {}
        }
    }

    let appid = appid?;
    let installdir = installdir.filter(|s| !s.trim().is_empty())?;
    let name = name.unwrap_or_else(|| installdir.clone());
    let install_dir = steamapps_dir.join("common").join(&installdir);

    Some(SteamAppManifest {
        appid,
        name,
        install_dir,
        size_on_disk,
    })
}

/// 解析 Steam `libraryfolders.vdf` 中列出的全部库根路径
pub fn parse_library_folders_vdf(content: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut seen = HashSet::new();

    for line in content.lines() {
        let Some((key, value)) = parse_vdf_kv_line(line) else {
            continue;
        };
        if key.eq_ignore_ascii_case("path") {
            let unescaped = value.replace("\\\\", "\\");
            let pb = PathBuf::from(&unescaped);
            let norm = normalize_path_ref(&pb);
            if !norm.is_empty() && seen.insert(norm) {
                paths.push(pb);
            }
        }
    }
    paths
}

/// 返回本机全部 Steam 库根目录（含主安装盘与跨盘符扩展库）
pub fn find_steam_library_roots() -> Vec<PathBuf> {
    let mut candidate_steam_roots: Vec<PathBuf> = Vec::new();
    if let Some(reg_path) = read_steam_path_from_registry() {
        candidate_steam_roots.push(reg_path);
    }
    if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
        candidate_steam_roots.push(PathBuf::from(pf86).join("Steam"));
    }
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidate_steam_roots.push(PathBuf::from(pf).join("Steam"));
    }

    let mut libraries = Vec::new();
    let mut seen = HashSet::new();

    for steam_root in candidate_steam_roots {
        if !steam_root.is_dir() {
            continue;
        }
        let norm = normalize_path_ref(&steam_root);
        if seen.insert(norm) {
            libraries.push(steam_root.clone());
        }
        let vdf_path = steam_root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(content) = std::fs::read_to_string(&vdf_path) {
            for lib in parse_library_folders_vdf(&content) {
                if lib.is_dir() && seen.insert(normalize_path_ref(&lib)) {
                    libraries.push(lib);
                }
            }
        }
    }

    libraries
}

/// 解析 VDF/ACF 中形如 `"key"    "value"` 的双引号键值对
fn parse_vdf_kv_line(line: &str) -> Option<(String, String)> {
    let mut quotes: Vec<String> = Vec::with_capacity(2);
    let mut chars = line.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '"' {
            let mut buf = String::new();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    if let Some(&next_c) = chars.peek()
                        && (next_c == '"' || next_c == '\\')
                    {
                        buf.push(chars.next().unwrap());
                        continue;
                    }
                    buf.push(c);
                } else if c == '"' {
                    break;
                } else {
                    buf.push(c);
                }
            }
            quotes.push(buf);
            if quotes.len() == 2 {
                break;
            }
        }
    }

    if quotes.len() == 2 {
        Some((quotes[0].clone(), quotes[1].clone()))
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
fn read_steam_path_from_registry() -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let subkey: Vec<u16> = OsString::from(r"Software\Valve\Steam")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let value_name: Vec<u16> = OsString::from("SteamPath")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }

    let mut value_type = REG_VALUE_TYPE(0);
    let mut byte_len = 0u32;
    let first = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut byte_len),
        )
    };
    if first != ERROR_SUCCESS || value_type != REG_SZ || byte_len == 0 {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }

    let mut buf = vec![0u8; byte_len as usize];
    let second = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(buf.as_mut_ptr()),
            Some(&mut byte_len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if second != ERROR_SUCCESS {
        return None;
    }

    let u16_slice: Vec<u16> = buf[..byte_len as usize]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&chunk| u16::from_le_bytes(chunk))
        .collect();
    let trimmed = u16_slice
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(u16_slice.len());
    let text = OsString::from_wide(&u16_slice[..trimmed])
        .to_string_lossy()
        .trim()
        .replace('/', "\\");
    if text.is_empty() {
        None
    } else {
        Some(PathBuf::from(text))
    }
}

#[cfg(not(target_os = "windows"))]
fn read_steam_path_from_registry() -> Option<PathBuf> {
    None
}
