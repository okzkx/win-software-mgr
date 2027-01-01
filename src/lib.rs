//! 电脑应用管理（WinAtlas）纯 Rust 核心库入口：
//! 聚合领域模型、多源扫描器、全盘紧凑目录树、双向交汇归属引擎、专项体检、Git 清册、私有偏好与 MCP 协议服务。
//! 严禁在本库中引入任何 `tauri::*` 或桌面 GUI 框架依赖。

pub mod actions;
pub mod catalog;
pub mod classifier;
pub mod format;
pub mod fs_tree;
pub mod mcp;
pub mod model;
pub mod prefs;
pub mod scanner;
pub mod service;

/// 在 Windows `windows_subsystem = "windows"` 模式下，命令行参数模式临时附着父控制台以便在终端可见输出。
pub fn attach_parent_console_if_needed() {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}
