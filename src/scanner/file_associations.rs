//! 系统文件后缀默认打开方式只读读取器：查询 UserChoice / ProgID 与 shell\open\command，
//! 生成「小写扩展名 -> 默认打开软件」映射表，供步骤 4 为非应用个人作品补充常用打开软件标注。

use std::collections::HashMap;
use std::path::Path;

use crate::scanner::anchors::FileAssociationInfo;
use crate::scanner::services_startup::extract_executable_from_command;

/// 优先查询的常见个人文档、设计工程、开发与影音扩展名
const CURATED_EXTENSIONS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "md", "txt", "rtf", "epub", "png", "jpg",
    "jpeg", "webp", "gif", "bmp", "svg", "psd", "ai", "fig", "blend", "fbx", "obj", "glb", "gltf",
    "rdc", "mp4", "mkv", "mov", "avi", "mp3", "flac", "wav", "zip", "7z", "rar", "tar", "rs",
    "py", "ts", "tsx", "js", "json", "toml", "yaml", "yml", "html", "css", "cs", "cpp", "h",
    "sln", "uproject", "unitypackage", "log", "csv",
];

/// 从 `shell\open\command` 命令模板与 ProgID 推断易读软件名和可执行路径
pub fn parse_open_command_association(
    extension: &str,
    prog_id: &str,
    open_command: Option<&str>,
    friendly_override: Option<&str>,
) -> Option<FileAssociationInfo> {
    let ext = extension
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    if ext.is_empty() {
        return None;
    }

    let executable_path = open_command
        .and_then(extract_executable_from_command)
        .map(|p| p.to_string_lossy().into_owned());

    let app_name = friendly_override
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('@'))
        .map(ToString::to_string)
        .or_else(|| {
            executable_path
                .as_deref()
                .and_then(|p| friendly_name_from_exe_path(Path::new(p)))
        })
        .or_else(|| friendly_name_from_prog_id(prog_id))?;

    Some(FileAssociationInfo {
        extension: ext,
        prog_id: prog_id.to_string(),
        app_name,
        executable_path,
    })
}

fn friendly_name_from_exe_path(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_string_lossy().trim().to_string();
    if stem.is_empty() {
        return None;
    }
    let mapped = match stem.to_ascii_lowercase().as_str() {
        "msedge" => "Microsoft Edge",
        "chrome" => "Google Chrome",
        "firefox" => "Mozilla Firefox",
        "code" => "Visual Studio Code",
        "devenv" => "Visual Studio",
        "notepad" => "Windows 记事本",
        "notepad++" => "Notepad++",
        "blender" => "Blender",
        "photoshop" => "Adobe Photoshop",
        "illustrator" => "Adobe Illustrator",
        "acrobat" | "acrord32" => "Adobe Acrobat",
        "wps" | "et" | "wpp" => "WPS Office",
        "winword" => "Microsoft Word",
        "excel" => "Microsoft Excel",
        "powerpnt" => "Microsoft PowerPoint",
        "potplayermini64" | "potplayermini" => "PotPlayer",
        "vlc" => "VLC Media Player",
        "7zfm" => "7-Zip",
        "winrar" => "WinRAR",
        "bandizip" => "Bandizip",
        "qrenderdoc" => "RenderDoc",
        "sumatrapdf" => "SumatraPDF",
        "typora" => "Typora",
        "obsidian" => "Obsidian",
        "cursor" => "Cursor",
        "zed" => "Zed",
        "mspaint" => "画图",
        "photosapp" => "Windows 照片",
        _ => return Some(stem),
    };
    Some(mapped.to_string())
}

fn friendly_name_from_prog_id(prog_id: &str) -> Option<String> {
    let trimmed = prog_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    let low = trimmed.to_ascii_lowercase();
    if low.starts_with("msedge") {
        return Some("Microsoft Edge".to_string());
    }
    if low.starts_with("chromehtml") {
        return Some("Google Chrome".to_string());
    }
    if low.contains("vscode") {
        return Some("Visual Studio Code".to_string());
    }
    if low.contains("blender") {
        return Some("Blender".to_string());
    }
    if low.contains("photoshop") {
        return Some("Adobe Photoshop".to_string());
    }
    if low.contains("potplayer") {
        return Some("PotPlayer".to_string());
    }
    if low.contains("wps") {
        return Some("WPS Office".to_string());
    }
    if low.contains("notepad") {
        return Some("Windows 记事本".to_string());
    }
    if low.contains("photos") {
        return Some("Windows 照片".to_string());
    }
    if low.starts_with("appx") {
        // 避免直接把无意义的 AppX 哈希串作为名称
        return None;
    }
    Some(trimmed.split('.').next().unwrap_or(trimmed).to_string())
}

/// 只读查询本机常见文件后缀的默认打开方式映射（绝不修改任何注册表）
#[cfg(target_os = "windows")]
pub fn discover_file_associations() -> HashMap<String, FileAssociationInfo> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, KEY_READ, REG_EXPAND_SZ, REG_SZ,
        REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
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
        let st = unsafe { RegOpenKeyExW(root, PCWSTR(wide.as_ptr()), Some(0), KEY_READ, &mut h) };
        if st == ERROR_SUCCESS {
            Some(OwnedKey(h))
        } else {
            None
        }
    }

    fn read_str(key: HKEY, name: &str) -> Option<String> {
        let wide = to_wide(name);
        let ptr = if name.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(wide.as_ptr())
        };
        let mut ty = REG_VALUE_TYPE(0);
        let mut len: u32 = 0;
        let st1 = unsafe { RegQueryValueExW(key, ptr, None, Some(&mut ty), None, Some(&mut len)) };
        if st1 != ERROR_SUCCESS || len == 0 || (ty != REG_SZ && ty != REG_EXPAND_SZ) {
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        let st2 = unsafe {
            RegQueryValueExW(
                key,
                ptr,
                None,
                Some(&mut ty),
                Some(buf.as_mut_ptr()),
                Some(&mut len),
            )
        };
        if st2 != ERROR_SUCCESS {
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

    let mut map = HashMap::new();

    for &ext in CURATED_EXTENSIONS {
        let dot_ext = format!(".{ext}");
        let user_choice_sub = format!(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{dot_ext}\UserChoice"
        );
        let prog_id = open_ro(HKEY_CURRENT_USER, &user_choice_sub)
            .and_then(|k| read_str(k.0, "ProgId"))
            .or_else(|| open_ro(HKEY_CLASSES_ROOT, &dot_ext).and_then(|k| read_str(k.0, "")));

        let Some(prog_id) = prog_id else {
            continue;
        };

        let open_cmd = open_ro(HKEY_CLASSES_ROOT, &format!(r"{prog_id}\shell\open\command"))
            .and_then(|k| read_str(k.0, ""))
            .or_else(|| {
                open_ro(HKEY_CLASSES_ROOT, &format!(r"{prog_id}\shell\edit\command"))
                    .and_then(|k| read_str(k.0, ""))
            });

        let friendly = open_ro(HKEY_CLASSES_ROOT, &format!(r"{prog_id}\Application"))
            .and_then(|k| read_str(k.0, "ApplicationName"))
            .or_else(|| open_ro(HKEY_CLASSES_ROOT, &prog_id).and_then(|k| read_str(k.0, "")));

        if let Some(info) = parse_open_command_association(
            ext,
            &prog_id,
            open_cmd.as_deref(),
            friendly.as_deref(),
        ) {
            map.insert(info.extension.clone(), info);
        }
    }

    map
}

#[cfg(not(target_os = "windows"))]
pub fn discover_file_associations() -> HashMap<String, FileAssociationInfo> {
    HashMap::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_command_template_parsing_extracts_executable_and_friendly_name() {
        let assoc = parse_open_command_association(
            ".blend",
            "blendfile",
            Some(r#""D:\Softwares\Blender\blender.exe" "%1""#),
            None,
        )
        .expect("应解析出 Blender 关联");
        assert_eq!(assoc.extension, "blend");
        assert_eq!(assoc.app_name, "Blender");
        assert_eq!(
            assoc.executable_path.as_deref(),
            Some(r"D:\Softwares\Blender\blender.exe")
        );

        let pdf = parse_open_command_association(
            "PDF",
            "MSEdgePDF",
            Some(r#""C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe" --single-argument %1"#),
            None,
        )
        .expect("应解析出 Edge PDF 关联");
        assert_eq!(pdf.extension, "pdf");
        assert_eq!(pdf.app_name, "Microsoft Edge");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn real_machine_file_associations_reads_common_extensions() {
        let assocs = discover_file_associations();
        assert!(
            !assocs.is_empty(),
            "Windows 本机应至少解析出常见后缀默认打开方式"
        );
        assert!(
            assocs.contains_key("txt") || assocs.contains_key("pdf") || assocs.contains_key("png"),
            "应覆盖 .txt / .pdf / .png 等常见扩展名"
        );
    }
}
