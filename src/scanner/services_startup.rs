//! 第三方 Windows 服务、计划任务与开机自启发现：严格只读提取非系统内置可执行路径，
//! 将后台驱动服务、代理与自启工具并入应用锚点库并过滤 Windows 系统自带服务。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::format::normalize_path_key;
use crate::scanner::shortcut_pe::resolve_lnk_target;

/// 自启或服务来源分类
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupEntryKind {
    WindowsService,
    RegistryRun,
    StartupFolder,
    ScheduledTask,
}

impl StartupEntryKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::WindowsService => "Windows 服务",
            Self::RegistryRun => "开机自启注册表",
            Self::StartupFolder => "启动文件夹",
            Self::ScheduledTask => "计划任务",
        }
    }
}

/// 采集到的第三方服务或开机自启条目
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceOrStartupEntry {
    pub name: String,
    pub kind: StartupEntryKind,
    pub executable_path: PathBuf,
    pub install_dir: PathBuf,
}

/// 从服务 ImagePath、Run 命令行或计划任务命令中稳健抽取可执行文件完整路径
pub fn extract_executable_from_command(raw: &str) -> Option<PathBuf> {
    let mut s = raw.trim();
    if s.is_empty() {
        return None;
    }

    // 展开常见 Windows 环境变量与内核路径前缀
    let expanded = expand_windows_command_vars(s);
    s = expanded.trim();

    // 处理 `\??\C:\...` 前缀
    let s = s.strip_prefix(r"\??\").unwrap_or(s).trim();

    // 情况 1：双引号包裹的可执行路径
    if let Some(after_quote) = s.strip_prefix('"')
        && let Some(end_quote) = after_quote.find('"')
    {
        let candidate = after_quote[..end_quote].trim();
        return normalize_candidate_exe(candidate);
    }

    // 情况 2：未加引号但包含 .exe/.sys/.com/.bat/.cmd（优先定位扩展名边界以正确处理带空格路径）
    let lower = s.to_ascii_lowercase();
    for ext in [".exe", ".sys", ".com", ".msc"] {
        if let Some(pos) = lower.find(ext) {
            let end = pos + ext.len();
            // 确保扩展名后是结尾、空白、引号或参数分隔符
            let boundary_ok = s[end..]
                .chars()
                .next()
                .is_none_or(|c| c.is_whitespace() || c == '"' || c == ',' || c == '/');
            if boundary_ok {
                let candidate = s[..end].trim().trim_matches('"');
                return normalize_candidate_exe(candidate);
            }
        }
    }

    // 情况 3：按首空格切分兜底
    let first_tok = s.split_whitespace().next()?.trim_matches('"');
    normalize_candidate_exe(first_tok)
}

fn normalize_candidate_exe(candidate: &str) -> Option<PathBuf> {
    let trimmed = candidate.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());

    let resolved = if lower.starts_with(r"\systemroot\") {
        format!(r"{}\{}", sys_root.trim_end_matches('\\'), &trimmed[12..])
    } else if lower.starts_with(r"system32\") || lower.starts_with(r"syswow64\") {
        format!(r"{}\{}", sys_root.trim_end_matches('\\'), trimmed)
    } else if trimmed.len() >= 3
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
    {
        trimmed.to_string()
    } else {
        return None;
    };

    Some(PathBuf::from(resolved))
}

fn expand_windows_command_vars(input: &str) -> String {
    let mut out = input.to_string();
    for var in [
        "SystemRoot",
        "WINDIR",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "ProgramData",
        "LOCALAPPDATA",
        "APPDATA",
        "USERPROFILE",
    ] {
        if let Ok(val) = std::env::var(var) {
            let token = format!("%{var}%");
            out = replace_ascii_case_insensitive(&out, &token, &val);
        }
    }
    out
}

fn replace_ascii_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    let low_h = haystack.to_ascii_lowercase();
    let low_n = needle.to_ascii_lowercase();
    if !low_h.contains(&low_n) {
        return haystack.to_string();
    }
    let mut out = String::with_capacity(haystack.len());
    let mut start = 0usize;
    while let Some(rel) = low_h[start..].find(&low_n) {
        let abs = start + rel;
        out.push_str(&haystack[start..abs]);
        out.push_str(replacement);
        start = abs + needle.len();
    }
    out.push_str(&haystack[start..]);
    out
}

/// 判断可执行文件路径是否属于 Windows 系统自带服务/宿主进程（自动过滤防刷屏）
pub fn is_builtin_windows_binary(path: &Path) -> bool {
    let norm = normalize_path_key(&path.to_string_lossy());
    if norm.starts_with(r"c:\windows\system32\")
        || norm.starts_with(r"c:\windows\syswow64\")
        || norm.starts_with(r"c:\windows\winsxs\")
        || norm.starts_with(r"c:\windows\servicing\")
        || norm.starts_with(r"c:\windows\microsoft.net\")
        || norm.starts_with(r"c:\windows\systemapps\")
        || norm.starts_with(r"c:\windows\immersivecontrolpanel\")
        || norm.starts_with(r"c:\programdata\microsoft\windows defender\")
        || norm.starts_with(r"c:\program files\windows defender\")
        || norm.starts_with(r"c:\program files\windows security\")
    {
        return true;
    }
    let fname = path
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        fname.as_str(),
        "svchost.exe"
            | "rundll32.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "conhost.exe"
            | "wscript.exe"
            | "cscript.exe"
            | "msiexec.exe"
            | "taskhostw.exe"
            | "explorer.exe"
            | "regsvr32.exe"
            | "dllhost.exe"
    )
}

/// 从 Windows 计划任务 XML 文本（支持 UTF-16LE 与 UTF-8）提取 `<Command>...</Command>` 路径
pub fn parse_scheduled_task_xml_command(raw_bytes: &[u8]) -> Option<PathBuf> {
    let text = if raw_bytes.len() >= 2 && raw_bytes[0] == 0xFF && raw_bytes[1] == 0xFE {
        let words: Vec<u16> = raw_bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect();
        String::from_utf16_lossy(&words)
    } else if raw_bytes.len() >= 2 && raw_bytes[1] == 0 {
        let words: Vec<u16> = raw_bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect();
        String::from_utf16_lossy(&words)
    } else {
        String::from_utf8_lossy(raw_bytes).into_owned()
    };

    let lower = text.to_ascii_lowercase();
    let start_tag = "<command>";
    let end_tag = "</command>";
    let start = lower.find(start_tag)? + start_tag.len();
    let end = lower[start..].find(end_tag)? + start;
    let cmd = text[start..end].trim();
    extract_executable_from_command(cmd)
}

/// 只读采集本机全部第三方 Windows 服务、开机自启注册表、启动文件夹与计划任务
pub fn discover_services_and_startup() -> Vec<ServiceOrStartupEntry> {
    let mut results = Vec::new();
    let mut seen_exe_keys: HashSet<String> = HashSet::new();

    let mut push_entry = |name: String, kind: StartupEntryKind, exe: PathBuf| {
        if is_builtin_windows_binary(&exe) {
            return;
        }
        // 只保留磁盘上真实存在的第三方可执行文件（避免历史已卸载脏服务污染应用列表）
        if !exe.is_file() {
            return;
        }
        let Some(install_dir) = exe.parent().map(Path::to_path_buf) else {
            return;
        };
        let exe_key = normalize_path_key(&exe.to_string_lossy());
        if !seen_exe_keys.insert(exe_key) {
            return;
        }
        let clean_name = if name.trim().is_empty() || name.starts_with('@') {
            exe.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "后台服务工具".to_string())
        } else {
            name.trim().to_string()
        };
        results.push(ServiceOrStartupEntry {
            name: clean_name,
            kind,
            executable_path: exe,
            install_dir,
        });
    };

    #[cfg(target_os = "windows")]
    {
        for (name, exe) in scan_registry_services() {
            push_entry(name, StartupEntryKind::WindowsService, exe);
        }
        for (name, exe) in scan_registry_run_keys() {
            push_entry(name, StartupEntryKind::RegistryRun, exe);
        }
    }

    // 扫描用户与公共启动文件夹
    for (name, exe) in scan_startup_folders() {
        push_entry(name, StartupEntryKind::StartupFolder, exe);
    }

    // 扫描 System32\Tasks 根下第三方计划任务 XML（跳过 Microsoft 子目录）
    for (name, exe) in scan_user_scheduled_tasks() {
        push_entry(name, StartupEntryKind::ScheduledTask, exe);
    }

    results
}

fn scan_startup_folders() -> Vec<(String, PathBuf)> {
    let mut dirs_list = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        dirs_list.push(
            PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Startup"),
        );
    }
    if let Ok(pd) = std::env::var("ProgramData") {
        dirs_list.push(
            PathBuf::from(pd)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Startup"),
        );
    }

    let mut found = Vec::new();
    for dir in dirs_list {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if ext == "lnk" {
                if let Some(target) = resolve_lnk_target(&path) {
                    found.push((stem, target));
                }
            } else if ext == "exe" {
                found.push((stem, path));
            }
        }
    }
    found
}

fn scan_user_scheduled_tasks() -> Vec<(String, PathBuf)> {
    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    let tasks_dir = PathBuf::from(sys_root).join("System32").join("Tasks");
    let Ok(entries) = std::fs::read_dir(&tasks_dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten().take(200) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.eq_ignore_ascii_case("Microsoft") || path.is_dir() {
            continue;
        }
        if let Ok(bytes) = std::fs::read(&path)
            && bytes.len() <= 256 * 1024
            && let Some(exe) = parse_scheduled_task_xml_command(&bytes)
        {
            found.push((name, exe));
        }
    }
    found
}

#[cfg(target_os = "windows")]
fn scan_registry_services() -> Vec<(String, PathBuf)> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
        RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::{PCWSTR, PWSTR};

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

    fn read_str(key: HKEY, val: &str) -> Option<String> {
        let wide = to_wide(val);
        let mut ty = REG_VALUE_TYPE(0);
        let mut len: u32 = 0;
        let st1 = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(wide.as_ptr()),
                None,
                Some(&mut ty),
                None,
                Some(&mut len),
            )
        };
        if st1 != ERROR_SUCCESS || len == 0 || (ty != REG_SZ && ty != REG_EXPAND_SZ) {
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        let st2 = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(wide.as_ptr()),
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

    let Some(root) = open_ro(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services") else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut name_buf = [0u16; 256];
        let mut name_len = name_buf.len() as u32;
        let st = unsafe {
            RegEnumKeyExW(
                root.0,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        };
        if st != ERROR_SUCCESS {
            break;
        }
        idx += 1;
        let svc_key_name = OsString::from_wide(&name_buf[..name_len as usize])
            .to_string_lossy()
            .into_owned();
        let Some(svc_key) = open_ro(root.0, &svc_key_name) else {
            continue;
        };
        let Some(image_path) = read_str(svc_key.0, "ImagePath") else {
            continue;
        };
        if let Some(exe) = extract_executable_from_command(&image_path) {
            let display = read_str(svc_key.0, "DisplayName").unwrap_or(svc_key_name);
            found.push((display, exe));
        }
    }
    found
}

#[cfg(target_os = "windows")]
fn scan_registry_run_keys() -> Vec<(String, PathBuf)> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, RegCloseKey,
        RegEnumValueW, RegOpenKeyExW,
    };
    use windows::core::{PCWSTR, PWSTR};

    let sources: &[(HKEY, &str)] = &[
        (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Run",
        ),
        (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
        ),
    ];

    let mut found = Vec::new();
    for &(hive, subkey) in sources {
        let wide: Vec<u16> = OsString::from(subkey)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut h = HKEY::default();
        let st = unsafe { RegOpenKeyExW(hive, PCWSTR(wide.as_ptr()), Some(0), KEY_READ, &mut h) };
        if st != ERROR_SUCCESS {
            continue;
        }
        let mut idx = 0u32;
        loop {
            let mut vname = [0u16; 256];
            let mut vname_len = vname.len() as u32;
            let mut vtype: u32 = 0;
            let mut vdata = [0u8; 2048];
            let mut vdata_len = vdata.len() as u32;
            let res = unsafe {
                RegEnumValueW(
                    h,
                    idx,
                    Some(PWSTR(vname.as_mut_ptr())),
                    &mut vname_len,
                    None,
                    Some(&mut vtype),
                    Some(vdata.as_mut_ptr()),
                    Some(&mut vdata_len),
                )
            };
            if res != ERROR_SUCCESS {
                break;
            }
            idx += 1;
            if vtype != REG_SZ.0 && vtype != REG_EXPAND_SZ.0 {
                continue;
            }
            let entry_name = OsString::from_wide(&vname[..vname_len as usize])
                .to_string_lossy()
                .into_owned();
            let u16s: Vec<u16> = vdata[..vdata_len as usize]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&c| u16::from_le_bytes(c))
                .collect();
            let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
            let cmd = OsString::from_wide(&u16s[..end])
                .to_string_lossy()
                .into_owned();
            if let Some(exe) = extract_executable_from_command(&cmd) {
                found.push((entry_name, exe));
            }
        }
        unsafe {
            let _ = RegCloseKey(h);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_extraction_handles_quotes_prefixes_and_filters_system_binaries() {
        assert_eq!(
            extract_executable_from_command(
                r#""C:\Program Files\Clash Verge\clash-verge-service.exe" --daemon"#
            ),
            Some(PathBuf::from(
                r"C:\Program Files\Clash Verge\clash-verge-service.exe"
            ))
        );
        assert_eq!(
            extract_executable_from_command(r"\??\D:\Tools\FanControl\FanControl.exe -minimized"),
            Some(PathBuf::from(r"D:\Tools\FanControl\FanControl.exe"))
        );
        let sys = extract_executable_from_command(r"\SystemRoot\System32\svchost.exe -k netsvcs")
            .expect("应解析出 SystemRoot 路径");
        assert!(is_builtin_windows_binary(&sys));
        assert!(!is_builtin_windows_binary(Path::new(
            r"D:\Tools\FanControl\FanControl.exe"
        )));

        // 验证 UTF-8 计划任务 XML 解析
        let xml = b"<Task><Actions><Exec><Command>\"D:\\Tools\\Backup\\sync.exe\"</Command></Exec></Actions></Task>";
        assert_eq!(
            parse_scheduled_task_xml_command(xml),
            Some(PathBuf::from(r"D:\Tools\Backup\sync.exe"))
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn real_machine_services_and_startup_discovery_filters_system_items() {
        let items = discover_services_and_startup();
        for item in &items {
            assert!(!is_builtin_windows_binary(&item.executable_path));
            assert!(item.executable_path.is_file());
        }
    }
}
