//! Windows 桌面安全动作：资源管理器定位、启动程序、通用路径安全守卫、操作审计日志与可撤销归档整理。

pub mod audit_log;
pub mod cleanup_risk;
pub mod organize;
pub mod recycle_bin;
pub mod safety;

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

/// 在 Windows 资源管理器中打开目录或选中指定文件
pub fn reveal_in_explorer(target_path: &str) -> Result<()> {
    let path = Path::new(target_path);
    if !path.exists() {
        bail!("路径不存在: {target_path}");
    }

    #[cfg(target_os = "windows")]
    {
        if path.is_dir() {
            Command::new("explorer.exe")
                .arg(path)
                .spawn()
                .with_context(|| format!("打开资源管理器失败: {target_path}"))?;
        } else {
            // /select,<path> 作为单个参数传给 explorer.exe，避免路径含空格被拆分
            let arg = format!("/select,{}", path.to_string_lossy());
            Command::new("explorer.exe")
                .arg(arg)
                .spawn()
                .with_context(|| format!("定位文件失败: {target_path}"))?;
        }
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Ok(())
    }
}

/// 启动目标应用程序（仅由用户显式点击触发）
pub fn launch_executable(exe_path: &str) -> Result<()> {
    let path = Path::new(exe_path);
    if !path.is_file() {
        bail!("可执行文件不存在: {exe_path}");
    }

    let mut cmd = Command::new(path);
    if let Some(parent) = path.parent() {
        cmd.current_dir(parent);
    }
    cmd.spawn()
        .with_context(|| format!("启动程序失败: {exe_path}"))?;
    Ok(())
}
