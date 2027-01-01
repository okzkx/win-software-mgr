//! 电脑应用管理（WinAtlas）Tauri v2 桌面薄壳入口：
//! 组装纯 Rust `WinAtlasService`、在 `setup()` 无闪烁恢复多屏安全窗口边界与原生 WebView 缩放、
//! 注册扫描进度事件推送与薄命令转发。

mod commands;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{Emitter, LogicalPosition, LogicalSize, Manager, WindowEvent};

use win_software_mgr::prefs::{
    ActiveViewId, DisplayRect, clamp_ui_zoom, resolve_default_prefs_dir, sanitize_window_bounds,
};
use win_software_mgr::service::WinAtlasService;

use crate::commands::DesktopLaunchHintsDto;

/// 桌面启动命令行参数（便于快捷键启动、安装包自检冒烟与自动化真机验收隔离状态目录）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesktopCliOptions {
    pub state_dir: Option<PathBuf>,
    pub catalog_dir: Option<PathBuf>,
    pub initial_view: Option<ActiveViewId>,
    pub open_settings_tab: Option<String>,
    pub no_auto_scan: bool,
    pub show_version: bool,
    pub self_check: bool,
}

impl DesktopCliOptions {
    pub fn parse_from<I: IntoIterator<Item = String>>(iter: I) -> Self {
        let args: Vec<String> = iter.into_iter().collect();
        let mut opts = Self::default();
        let mut i = 1usize;
        while i < args.len() {
            let a = &args[i];
            if a == "--version" || a == "-V" {
                opts.show_version = true;
                i += 1;
                continue;
            }
            if a == "--self-check" {
                opts.self_check = true;
                i += 1;
                continue;
            }
            if a == "--state-dir" && i + 1 < args.len() {
                opts.state_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
                continue;
            }
            if let Some(v) = a.strip_prefix("--state-dir=") {
                opts.state_dir = Some(PathBuf::from(v));
                i += 1;
                continue;
            }
            if a == "--catalog-dir" && i + 1 < args.len() {
                opts.catalog_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
                continue;
            }
            if let Some(v) = a.strip_prefix("--catalog-dir=") {
                opts.catalog_dir = Some(PathBuf::from(v));
                i += 1;
                continue;
            }
            if a == "--view" && i + 1 < args.len() {
                opts.initial_view = Some(ActiveViewId::from_cli_arg(&args[i + 1]));
                i += 2;
                continue;
            }
            if let Some(v) = a.strip_prefix("--view=") {
                opts.initial_view = Some(ActiveViewId::from_cli_arg(v));
                i += 1;
                continue;
            }
            if a == "--open-settings" && i + 1 < args.len() {
                opts.open_settings_tab = Some(args[i + 1].clone());
                i += 2;
                continue;
            }
            if let Some(v) = a.strip_prefix("--open-settings=") {
                opts.open_settings_tab = Some(v.to_string());
                i += 1;
                continue;
            }
            if a == "--no-auto-scan" {
                opts.no_auto_scan = true;
            }
            i += 1;
        }
        opts
    }
}

/// 生成桌面可执行文件无头自检报告（用于 NSIS 安装冒烟与终端快速排查，不弹窗口）
pub fn format_desktop_self_check(opts: &DesktopCliOptions) -> String {
    let prefs_dir = opts
        .state_dir
        .clone()
        .unwrap_or_else(resolve_default_prefs_dir);
    format!(
        "win-software-mgr v{}\narch: {}\nstate_dir: {}\noverride: {}\nstatus: ok",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        prefs_dir.display(),
        opts.state_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<default>".to_string()),
    )
}

pub struct AppState {
    pub service: WinAtlasService,
    pub launch_hints: DesktopLaunchHintsDto,
}

#[tauri::command]
fn set_ui_zoom(app: tauri::AppHandle, zoom: f64) -> Result<f64, String> {
    let clamped = clamp_ui_zoom(zoom);
    if let Some(win) = app.get_webview_window("main") {
        win.set_zoom(clamped)
            .map_err(|e| format!("设置原生界面缩放失败：{e}"))?;
    }
    Ok(clamped)
}

#[tauri::command]
fn force_close_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        win.destroy()
            .map_err(|e| format!("关闭窗口失败：{e}"))?;
    }
    Ok(())
}

pub fn run(opts: DesktopCliOptions) {
    let prefs_dir = opts.state_dir.clone();
    let catalog_dir = opts.catalog_dir.clone();
    let service = WinAtlasService::new(catalog_dir, None, prefs_dir)
        .expect("初始化 WinAtlas 核心业务服务失败");

    let saved_prefs = service.get_preferences();
    let launch_hints = DesktopLaunchHintsDto {
        initial_view: opts.initial_view,
        open_settings_tab: opts.open_settings_tab,
        auto_scan: !opts.no_auto_scan && saved_prefs.auto_scan_on_start,
    };

    let svc_for_setup = service.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            service,
            launch_hints,
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            svc_for_setup.set_scan_event_callback(Arc::new(move |status| {
                let _ = handle.emit("wa://scan-progress", &status);
            }));

            if let Some(window) = app.get_webview_window("main") {
                restore_window_bounds(&window, &svc_for_setup);
                let _ = window.show();

                let svc_ev = svc_for_setup.clone();
                let win_ev = window.clone();
                window.on_window_event(move |event| {
                    if matches!(
                        event,
                        WindowEvent::CloseRequested { .. }
                            | WindowEvent::Destroyed
                            | WindowEvent::Moved(_)
                            | WindowEvent::Resized(_)
                    ) {
                        persist_window_bounds(&win_ev, &svc_ev);
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            set_ui_zoom,
            force_close_window,
            commands::wa_get_launch_hints,
            commands::wa_bootstrap,
            commands::wa_get_scan_status,
            commands::wa_start_scan,
            commands::wa_get_overview,
            commands::wa_list_apps,
            commands::wa_list_app_folders,
            commands::wa_get_app_icons,
            commands::wa_list_file_units,
            commands::wa_disk_tree_children,
            commands::wa_disk_tree_search,
            commands::wa_locate_path_in_tree,
            commands::wa_inspect_app,
            commands::wa_inspect_file_unit,
            commands::wa_inspect_tree_node,
            commands::wa_override_app_function,
            commands::wa_clear_app_function_override,
            commands::wa_set_app_note,
            commands::wa_override_path_app,
            commands::wa_override_path_non_app,
            commands::wa_clear_path_override,
            commands::wa_toggle_container_directory,
            commands::wa_get_catalog_state,
            commands::wa_update_scope_config,
            commands::wa_toggle_full_scan_drive,
            commands::wa_add_custom_directory,
            commands::wa_remove_custom_directory,
            commands::wa_commit_git_snapshot,
            commands::wa_export_markdown_report,
            commands::wa_preview_cleanup,
            commands::wa_execute_cleanup,
            commands::wa_reveal_path,
            commands::wa_open_in_terminal,
            commands::wa_launch_app,
            commands::wa_open_catalog_folder,
            commands::wa_get_preferences,
            commands::wa_save_preferences,
        ])
        .run(tauri::generate_context!())
        .expect("运行 WinAtlas Tauri 桌面应用失败");
}

fn restore_window_bounds(window: &tauri::WebviewWindow, svc: &WinAtlasService) {
    let saved = svc.get_preferences();
    let displays: Vec<DisplayRect> = window
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let scale = m.scale_factor().max(0.5);
            let pos = m.position();
            let size = m.size();
            DisplayRect {
                x: (pos.x as f64 / scale) as f32,
                y: (pos.y as f64 / scale) as f32,
                width: (size.width as f64 / scale) as f32,
                height: (size.height as f64 / scale) as f32,
            }
        })
        .collect();

    let safe = sanitize_window_bounds(&saved, &displays);
    let _ = window.set_size(LogicalSize::new(
        f64::from(safe.width),
        f64::from(safe.height),
    ));
    let _ = window.set_position(LogicalPosition::new(
        f64::from(safe.x),
        f64::from(safe.y),
    ));
    if saved.maximized {
        let _ = window.maximize();
    }
    let clamped_zoom = clamp_ui_zoom(saved.ui_zoom);
    if (clamped_zoom - 1.0).abs() > f64::EPSILON {
        let _ = window.set_zoom(clamped_zoom);
    }
}

fn persist_window_bounds(window: &tauri::WebviewWindow, svc: &WinAtlasService) {
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let mut prefs = svc.get_preferences();
    let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    let maximized = window.is_maximized().unwrap_or(false);
    prefs.maximized = maximized;
    if !maximized {
        if let Ok(pos) = window.outer_position() {
            prefs.window_x = Some((pos.x as f64 / scale) as f32);
            prefs.window_y = Some((pos.y as f64 / scale) as f32);
        }
        if let Ok(size) = window.inner_size() {
            let w = (size.width as f64 / scale) as f32;
            let h = (size.height as f64 / scale) as f32;
            if w >= 400.0 && h >= 300.0 {
                prefs.window_width = w;
                prefs.window_height = h;
            }
        }
    }
    let _ = svc.save_preferences(prefs);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_cli_parses_version_and_self_check_flags() {
        let opts = DesktopCliOptions::parse_from([
            "win-software-mgr.exe".to_string(),
            "--state-dir".to_string(),
            r"C:\Temp\wa-test".to_string(),
            "--self-check".to_string(),
        ]);
        assert_eq!(opts.state_dir, Some(PathBuf::from(r"C:\Temp\wa-test")));
        assert!(opts.self_check);
        assert!(!opts.show_version);

        let report = format_desktop_self_check(&opts);
        assert!(report.contains(env!("CARGO_PKG_VERSION")));
        assert!(report.contains("status: ok"));
        assert!(report.contains(r"C:\Temp\wa-test"));

        let opts2 = DesktopCliOptions::parse_from([
            "win-software-mgr.exe".to_string(),
            "-V".to_string(),
        ]);
        assert!(opts2.show_version);
        assert!(!opts2.self_check);
    }
}
