//! Windows 桌面安全动作：资源管理器定位、启动程序、通用路径安全守卫、操作审计日志与可撤销归档整理。

pub mod audit_log;
pub mod cleanup_risk;
pub mod organize;
pub mod recycle_bin;
pub mod safety;

use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

/// 剥离 Windows 扩展路径前缀 `\\?\`，确保资源管理器与终端接收常规路径
pub fn strip_win_extended_prefix(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.into_owned()
    }
}

/// 在 Windows 资源管理器中打开目录或高亮选中指定文件（切断 stdio 继承，避免 MCP 管道挂起）
pub fn reveal_in_explorer(target_path: &str) -> Result<()> {
    let path = Path::new(target_path);
    if !path.exists() {
        bail!("路径不存在: {target_path}");
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;

        let clean = strip_win_extended_prefix(path);
        let mut cmd = Command::new("explorer.exe");
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if path.is_dir() {
            cmd.arg(&clean);
        } else {
            // 使用 raw_arg 保留 /select,"<path>" 原始引号格式，避免路径含空格或逗号时定位失效
            cmd.raw_arg(format!("/select,\"{clean}\""));
        }
        cmd.spawn()
            .with_context(|| format!("打开资源管理器失败: {target_path}"))?;
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Ok(())
    }
}

/// 在指定目录（若传入文件则自动取其父目录）打开系统终端（优先 Windows Terminal，切断 stdio 继承防注入）
pub fn open_in_terminal(target_path: &str) -> Result<()> {
    let path = Path::new(target_path);
    if !path.exists() {
        bail!("路径不存在: {target_path}");
    }
    let dir = if path.is_dir() {
        path
    } else {
        path.parent()
            .filter(|p| p.is_dir())
            .with_context(|| format!("无法定位父目录: {target_path}"))?
    };

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

        let clean_dir = strip_win_extended_prefix(dir);
        let wt_ok = Command::new("wt.exe")
            .args(["-d", &clean_dir])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok();
        if wt_ok {
            return Ok(());
        }

        for (exe, extra_args) in [
            ("pwsh.exe", &["-NoExit"][..]),
            ("powershell.exe", &["-NoExit"][..]),
            ("cmd.exe", &[][..]),
        ] {
            let mut cmd = Command::new(exe);
            cmd.args(extra_args)
                .current_dir(&clean_dir)
                .creation_flags(CREATE_NEW_CONSOLE)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if cmd.spawn().is_ok() {
                return Ok(());
            }
        }
        bail!("无法启动 Windows Terminal、PowerShell 或命令提示符");
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = dir;
        Ok(())
    }
}

/// 启动目标应用程序（仅由用户显式点击触发，切断 stdio 继承避免挂起 MCP 管道）
pub fn launch_executable(exe_path: &str) -> Result<()> {
    let path = Path::new(exe_path);
    if !path.is_file() {
        bail!("可执行文件不存在: {exe_path}");
    }

    let mut cmd = Command::new(path);
    if let Some(parent) = path.parent() {
        cmd.current_dir(parent);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("启动程序失败: {exe_path}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_windows_extended_path_prefixes() {
        assert_eq!(
            strip_win_extended_prefix(Path::new(r"\\?\C:\Program Files\Git")),
            r"C:\Program Files\Git"
        );
        assert_eq!(
            strip_win_extended_prefix(Path::new(r"\\?\UNC\server\share\dir")),
            r"\\server\share\dir"
        );
        assert_eq!(
            strip_win_extended_prefix(Path::new(r"D:\Workspace\GithubSelf")),
            r"D:\Workspace\GithubSelf"
        );
    }
}
