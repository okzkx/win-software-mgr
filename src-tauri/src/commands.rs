//! Tauri 薄转发命令层：全部阻塞 I/O 与扫描操作放入 `spawn_blocking`，不在此层编写业务规则。

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tauri::State;

use win_software_mgr::actions::recycle_bin::{CleanupExecutionReport, CleanupPlan};
use win_software_mgr::model::{FunctionCategory, NonAppCategory, ScanScopeConfig};
use win_software_mgr::prefs::{ActiveViewId, AppPreferences};
use win_software_mgr::service::{
    AppInspectorDto, BootstrapDto, CommitResultDto, DiskTreeChildrenDto, DiskTreeChildrenReq,
    DiskTreeSearchDto, DiskTreeSearchReq, ExportReportDto, FileUnitInspectorDto,
    GitCatalogStateDto, ListAppFoldersDto, ListAppFoldersReq, ListAppsDto, ListAppsReq,
    ListFileUnitsDto, ListFileUnitsReq, LocatePathDto, MutationRefreshDto, OverviewDto,
    ScanStatusDto, TreeNodeInspectorDto,
};

use crate::AppState;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopLaunchHintsDto {
    pub initial_view: Option<ActiveViewId>,
    pub open_settings_tab: Option<String>,
    pub auto_scan: bool,
}

#[tauri::command]
pub async fn wa_get_launch_hints(
    state: State<'_, AppState>,
) -> Result<DesktopLaunchHintsDto, String> {
    Ok(state.launch_hints.clone())
}

#[tauri::command]
pub async fn wa_bootstrap(state: State<'_, AppState>) -> Result<BootstrapDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.bootstrap())
        .await
        .map_err(|e| format!("引导初始化失败：{e}"))
}

#[tauri::command]
pub async fn wa_get_scan_status(state: State<'_, AppState>) -> Result<ScanStatusDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.get_scan_status())
        .await
        .map_err(|e| format!("读取扫描状态失败：{e}"))
}

#[tauri::command]
pub async fn wa_start_scan(state: State<'_, AppState>) -> Result<ScanStatusDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.start_scan())
        .await
        .map_err(|e| format!("启动后台扫描失败：{e}"))
}

#[tauri::command]
pub async fn wa_get_overview(state: State<'_, AppState>) -> Result<Option<OverviewDto>, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.get_overview())
        .await
        .map_err(|e| format!("读取总览失败：{e}"))
}

#[tauri::command]
pub async fn wa_list_apps(
    state: State<'_, AppState>,
    req: ListAppsReq,
) -> Result<ListAppsDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.list_apps(&req))
        .await
        .map_err(|e| format!("查询应用列表失败：{e}"))
}

#[tauri::command]
pub async fn wa_list_app_folders(
    state: State<'_, AppState>,
    req: ListAppFoldersReq,
) -> Result<ListAppFoldersDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.list_app_folders(&req))
        .await
        .map_err(|e| format!("按文件夹查询应用与残留失败：{e}"))
}

#[tauri::command]
pub async fn wa_get_app_icons(
    state: State<'_, AppState>,
    app_ids: Vec<String>,
) -> Result<HashMap<String, Option<String>>, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.get_app_icons(&app_ids))
        .await
        .map_err(|e| format!("批量提取应用图标失败：{e}"))
}

#[tauri::command]
pub async fn wa_list_file_units(
    state: State<'_, AppState>,
    req: ListFileUnitsReq,
) -> Result<ListFileUnitsDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.list_file_units(&req))
        .await
        .map_err(|e| format!("查询文件归属列表失败：{e}"))
}

#[tauri::command]
pub async fn wa_disk_tree_children(
    state: State<'_, AppState>,
    req: DiskTreeChildrenReq,
) -> Result<DiskTreeChildrenDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.get_disk_tree_children(&req))
        .await
        .map_err(|e| format!("读取目录树子节点失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_disk_tree_search(
    state: State<'_, AppState>,
    req: DiskTreeSearchReq,
) -> Result<DiskTreeSearchDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.search_disk_tree(&req))
        .await
        .map_err(|e| format!("检索目录树失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_locate_path_in_tree(
    state: State<'_, AppState>,
    path: String,
) -> Result<LocatePathDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.locate_path_in_tree(&path))
        .await
        .map_err(|e| format!("定位目录树路径失败：{e}"))
}

#[tauri::command]
pub async fn wa_inspect_app(
    state: State<'_, AppState>,
    app_id: String,
) -> Result<AppInspectorDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.inspect_app(&app_id))
        .await
        .map_err(|e| format!("加载应用详情失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_inspect_file_unit(
    state: State<'_, AppState>,
    unit_id: String,
) -> Result<FileUnitInspectorDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.inspect_file_unit(&unit_id))
        .await
        .map_err(|e| format!("加载文件单元详情失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_inspect_tree_node(
    state: State<'_, AppState>,
    volume_idx: usize,
    node_id: u32,
) -> Result<TreeNodeInspectorDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.inspect_tree_node(volume_idx, node_id))
        .await
        .map_err(|e| format!("加载目录树节点详情失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_override_app_function(
    state: State<'_, AppState>,
    app_id: String,
    category: FunctionCategory,
) -> Result<MutationRefreshDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.override_app_function(&app_id, category))
        .await
        .map_err(|e| format!("修改应用功能分类失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_clear_app_function_override(
    state: State<'_, AppState>,
    app_id: String,
) -> Result<MutationRefreshDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.clear_app_function_override(&app_id))
        .await
        .map_err(|e| format!("恢复应用自动分类失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_set_app_note(
    state: State<'_, AppState>,
    app_id: String,
    note: Option<String>,
) -> Result<MutationRefreshDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.set_app_note(&app_id, note))
        .await
        .map_err(|e| format!("更新应用备注失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_override_path_app(
    state: State<'_, AppState>,
    path: String,
    app_id: String,
) -> Result<MutationRefreshDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.override_path_app(&path, &app_id))
        .await
        .map_err(|e| format!("修改路径应用归属失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_override_path_non_app(
    state: State<'_, AppState>,
    path: String,
    category: NonAppCategory,
) -> Result<MutationRefreshDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.override_path_non_app(&path, category))
        .await
        .map_err(|e| format!("修改路径非应用分类失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_clear_path_override(
    state: State<'_, AppState>,
    path: String,
) -> Result<MutationRefreshDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.clear_path_override(&path))
        .await
        .map_err(|e| format!("恢复路径自动判定失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_toggle_container_directory(
    state: State<'_, AppState>,
    path: String,
) -> Result<MutationRefreshDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.toggle_container_directory(&path))
        .await
        .map_err(|e| format!("切换容器目录标记失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_get_catalog_state(
    state: State<'_, AppState>,
) -> Result<GitCatalogStateDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.get_catalog_state())
        .await
        .map_err(|e| format!("读取清册状态失败：{e}"))
}

#[tauri::command]
pub async fn wa_update_scope_config(
    state: State<'_, AppState>,
    config: ScanScopeConfig,
) -> Result<GitCatalogStateDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.update_scope_config(config))
        .await
        .map_err(|e| format!("保存扫描范围失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_toggle_full_scan_drive(
    state: State<'_, AppState>,
    drive_root: String,
) -> Result<GitCatalogStateDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.toggle_full_scan_drive(&drive_root))
        .await
        .map_err(|e| format!("切换盘符索引失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_add_custom_directory(
    state: State<'_, AppState>,
    path: String,
) -> Result<GitCatalogStateDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.add_custom_directory(&path))
        .await
        .map_err(|e| format!("添加自定义扫描目录失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_remove_custom_directory(
    state: State<'_, AppState>,
    path: String,
) -> Result<GitCatalogStateDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.remove_custom_directory(&path))
        .await
        .map_err(|e| format!("移除自定义扫描目录失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_commit_git_snapshot(
    state: State<'_, AppState>,
    note: Option<String>,
) -> Result<CommitResultDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.commit_git_snapshot(note))
        .await
        .map_err(|e| format!("提交 Git 快照失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_export_markdown_report(
    state: State<'_, AppState>,
) -> Result<ExportReportDto, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.export_markdown_report())
        .await
        .map_err(|e| format!("导出 Markdown 清单失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_preview_cleanup(
    state: State<'_, AppState>,
    paths: Vec<String>,
    high_risk_overrides: Option<HashMap<String, String>>,
) -> Result<CleanupPlan, String> {
    let svc = state.service.clone();
    let overrides = high_risk_overrides.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || svc.preview_cleanup(paths, overrides))
        .await
        .map_err(|e| format!("生成清理预览计划失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_execute_cleanup(
    state: State<'_, AppState>,
    plan_id: String,
    digest: String,
    user_confirmed: bool,
    confirmation_note: String,
) -> Result<CleanupExecutionReport, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || {
        svc.execute_cleanup(&plan_id, &digest, user_confirmed, &confirmation_note)
    })
    .await
    .map_err(|e| format!("执行回收站清理失败：{e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_reveal_path(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.reveal_path(&path))
        .await
        .map_err(|e| format!("定位文件失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_open_in_terminal(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.open_in_terminal(&path))
        .await
        .map_err(|e| format!("打开终端失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_launch_app(state: State<'_, AppState>, exe_path: String) -> Result<(), String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.launch_app(&exe_path))
        .await
        .map_err(|e| format!("启动应用失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_open_catalog_folder(state: State<'_, AppState>) -> Result<(), String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.open_catalog_folder())
        .await
        .map_err(|e| format!("打开清册目录失败：{e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn wa_get_preferences(state: State<'_, AppState>) -> Result<AppPreferences, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.get_preferences())
        .await
        .map_err(|e| format!("读取偏好设置失败：{e}"))
}

#[tauri::command]
pub async fn wa_save_preferences(
    state: State<'_, AppState>,
    prefs: AppPreferences,
) -> Result<AppPreferences, String> {
    let svc = state.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.save_preferences(prefs))
        .await
        .map_err(|e| format!("保存偏好设置失败：{e}"))?
        .map_err(|e| e.to_string())
}
