//! SEP-1865 MCP App 入口工具（`open_winatlas`）与内嵌 UI 桥接工具（`wa_ui_*`）：
//! 100% 薄转发至纯 Rust `WinAtlasService`，确保内嵌模式（app-platform / Antigravity）与独立桌面端完全同源。

use std::collections::HashMap;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::mcp::protocol::APP_RESOURCE_URI;
use crate::model::{FunctionCategory, NonAppCategory, ScanScopeConfig};
use crate::prefs::AppPreferences;
use crate::service::{
    DiskTreeChildrenReq, DiskTreeSearchReq, ListAppFoldersReq, ListAppsReq, ListFileUnitsReq,
    WinAtlasService,
};

const APP_ONLY_TOOL_SPECS: &[(&str, &str)] = &[
    ("wa_ui_bootstrap", "获取工作台引导全量数据、分类元数据与清册状态"),
    ("wa_ui_get_scan_status", "读取后台扫描进度、版本号与状态提示"),
    ("wa_ui_start_scan", "启动后台非阻塞全盘扫描并立即返回状态"),
    ("wa_ui_get_overview", "读取总览仪表盘与专项空间体检汇总"),
    ("wa_ui_list_apps", "按功能/来源/搜索词分页查询已识别应用"),
    ("wa_ui_list_app_folders", "按真实文件夹路径聚合查询应用与孤立残留目录（零用途注释）"),
    ("wa_ui_get_app_icons", "按需批量提取并缓存应用真实图标（Base64 PNG/SVG）"),
    ("wa_ui_list_file_units", "按归属/非应用分类/关键词分页查询文件单元并支持跨卷单文件深搜"),
    ("wa_ui_disk_tree_children", "按需获取全盘归属目录树指定节点的排序子节点"),
    ("wa_ui_disk_tree_search", "在指定盘符目录树中检索文件或目录"),
    ("wa_ui_locate_path_in_tree", "在已索引盘符中查找路径并返回祖先展开链"),
    ("wa_ui_inspect_app", "读取应用详情、归属角色占比、只读卸载/搬家建议与归属目录"),
    ("wa_ui_inspect_file_unit", "读取文件单元归属证据、内部大文件样本与候选应用"),
    ("wa_ui_inspect_tree_node", "读取目录树节点完整归属证据链、容器标记与候选应用"),
    ("wa_ui_override_app_function", "手动修改应用功能分类并零读盘重算"),
    ("wa_ui_clear_app_function_override", "恢复应用的自动功能分类"),
    ("wa_ui_set_app_note", "更新应用备注并持久化到 rules.toml"),
    ("wa_ui_override_path_app", "手动将路径归属到指定应用并零读盘重算"),
    ("wa_ui_override_path_non_app", "手动将路径归入指定非应用分类并零读盘重算"),
    ("wa_ui_clear_path_override", "恢复路径的自动归属判定"),
    ("wa_ui_toggle_container_directory", "标为或取消多应用容器目录并刷新边界"),
    ("wa_ui_get_catalog_state", "读取 Git 清册状态、提交历史、差异与扫描范围"),
    ("wa_ui_update_scope_config", "保存扫描范围配置到 config.toml"),
    ("wa_ui_toggle_full_scan_drive", "勾选或取消指定盘符的全盘索引"),
    ("wa_ui_add_custom_directory", "添加自定义扫描目录"),
    ("wa_ui_remove_custom_directory", "移除自定义扫描目录"),
    ("wa_ui_commit_git_snapshot", "保存并提交中文 Git 快照"),
    ("wa_ui_export_markdown_report", "导出 Markdown 资产盘点清单"),
    ("wa_ui_preview_cleanup", "生成两阶段回收站安全清理预览计划（零改动）"),
    ("wa_ui_execute_cleanup", "凭一次性计划编号、摘要与显式确认执行移入回收站清理"),
    ("wa_ui_reveal_path", "在 Windows 资源管理器中打开目录或定位文件"),
    ("wa_ui_open_in_terminal", "在目标目录打开系统终端（优先 Windows Terminal）"),
    ("wa_ui_launch_app", "启动用户点击的目标应用程序"),
    ("wa_ui_open_catalog_folder", "在资源管理器中打开本地 Git 清册目录"),
    ("wa_ui_get_preferences", "读取当前宿主隔离的界面偏好设置"),
    ("wa_ui_save_preferences", "保存当前宿主隔离的界面偏好设置"),
];

/// 返回 SEP-1865 入口工具 `open_winatlas` 与全部应用内桥接工具定义（供 `tools/list` 合并）
pub fn ui_tool_definitions_json() -> Vec<Value> {
    let mut out = Vec::with_capacity(APP_ONLY_TOOL_SPECS.len() + 1);

    out.push(json!({
        "name": "open_winatlas",
        "title": "电脑应用管理",
        "description": "打开电脑应用管理（WinAtlas）Windows 应用与全盘文件归属可视化工作台（支持按功能管理应用、全盘归属目录树、专项体检、Git 快照对比与两阶段回收站安全清理）。",
        "inputSchema": {
            "type": "object",
            "properties": {
                "initialView": {
                    "type": "string",
                    "enum": ["overview", "apps", "non_app", "files", "tree", "git"],
                    "description": "可选：初始打开的工作台视图"
                }
            }
        },
        "_meta": {
            "ui": {
                "resourceUri": APP_RESOURCE_URI
            },
            "com.google.antigravity/ui": {
                "entrypoints": [
                    {
                        "type": "aux_pane",
                        "title": "电脑应用管理",
                        "hideFloatingComposer": true
                    },
                    {
                        "type": "global",
                        "title": "电脑应用管理"
                    }
                ]
            }
        }
    }));

    for &(name, desc) in APP_ONLY_TOOL_SPECS {
        out.push(json!({
            "name": name,
            "description": desc,
            "inputSchema": {
                "type": "object",
                "additionalProperties": true
            },
            "_meta": {
                "ui": {
                    "visibility": ["app"]
                }
            }
        }));
    }

    out
}

/// 分发 `open_winatlas` 或 `wa_ui_*` 工具调用；非 UI 工具返回 `None` 交回既有 22 工具路由
pub fn dispatch_ui_tool(svc: &WinAtlasService, name: &str, args: &Value) -> Option<Value> {
    if name == "open_winatlas" {
        let initial_view = args
            .get("initialView")
            .and_then(Value::as_str)
            .unwrap_or("overview");
        return Some(json!({
            "isError": false,
            "content": [
                {
                    "type": "text",
                    "text": format!("已打开电脑应用管理（WinAtlas）可视化工作台（视图：{initial_view}）。")
                }
            ],
            "structuredContent": {
                "initialView": initial_view,
                "resourceUri": APP_RESOURCE_URI
            }
        }));
    }

    if !name.starts_with("wa_ui_") {
        return None;
    }

    let result = dispatch_ui_inner(svc, name, args);
    Some(match result {
        Ok(data) => json!({
            "isError": false,
            "content": [{ "type": "text", "text": "ok" }],
            "structuredContent": { "data": data }
        }),
        Err(err) => json!({
            "isError": true,
            "content": [{ "type": "text", "text": err }],
            "structuredContent": { "error": err }
        }),
    })
}

fn dispatch_ui_inner(svc: &WinAtlasService, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "wa_ui_bootstrap" => to_val(svc.bootstrap()),
        "wa_ui_get_scan_status" => to_val(svc.get_scan_status()),
        "wa_ui_start_scan" => to_val(svc.start_scan()),
        "wa_ui_get_overview" => to_val(svc.get_overview()),
        "wa_ui_list_apps" => {
            let req: ListAppsReq = parse_opt_arg(args, "req")?;
            to_val(svc.list_apps(&req))
        }
        "wa_ui_list_app_folders" => {
            let req: ListAppFoldersReq = parse_opt_arg(args, "req")?;
            to_val(svc.list_app_folders(&req))
        }
        "wa_ui_get_app_icons" => {
            let app_ids: Vec<String> = parse_field(args, "appIds")?;
            to_val(svc.get_app_icons(&app_ids))
        }
        "wa_ui_list_file_units" => {
            let req: ListFileUnitsReq = parse_opt_arg(args, "req")?;
            to_val(svc.list_file_units(&req))
        }
        "wa_ui_disk_tree_children" => {
            let req: DiskTreeChildrenReq = parse_opt_arg(args, "req")?;
            to_val(svc.get_disk_tree_children(&req).map_err(|e| e.to_string())?)
        }
        "wa_ui_disk_tree_search" => {
            let req: DiskTreeSearchReq = parse_opt_arg(args, "req")?;
            to_val(svc.search_disk_tree(&req).map_err(|e| e.to_string())?)
        }
        "wa_ui_locate_path_in_tree" => {
            let path = req_str(args, "path")?;
            to_val(svc.locate_path_in_tree(&path))
        }
        "wa_ui_inspect_app" => {
            let app_id = req_str(args, "appId")?;
            to_val(svc.inspect_app(&app_id).map_err(|e| e.to_string())?)
        }
        "wa_ui_inspect_file_unit" => {
            let unit_id = req_str(args, "unitId")?;
            to_val(svc.inspect_file_unit(&unit_id).map_err(|e| e.to_string())?)
        }
        "wa_ui_inspect_tree_node" => {
            let volume_idx = args
                .get("volumeIdx")
                .and_then(Value::as_u64)
                .ok_or_else(|| "缺少 volumeIdx".to_string())? as usize;
            let node_id = args
                .get("nodeId")
                .and_then(Value::as_u64)
                .ok_or_else(|| "缺少 nodeId".to_string())? as u32;
            to_val(
                svc.inspect_tree_node(volume_idx, node_id)
                    .map_err(|e| e.to_string())?,
            )
        }
        "wa_ui_override_app_function" => {
            let app_id = req_str(args, "appId")?;
            let category: FunctionCategory = parse_field(args, "category")?;
            to_val(
                svc.override_app_function(&app_id, category)
                    .map_err(|e| e.to_string())?,
            )
        }
        "wa_ui_clear_app_function_override" => {
            let app_id = req_str(args, "appId")?;
            to_val(
                svc.clear_app_function_override(&app_id)
                    .map_err(|e| e.to_string())?,
            )
        }
        "wa_ui_set_app_note" => {
            let app_id = req_str(args, "appId")?;
            let note = args
                .get("note")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            to_val(svc.set_app_note(&app_id, note).map_err(|e| e.to_string())?)
        }
        "wa_ui_override_path_app" => {
            let path = req_str(args, "path")?;
            let app_id = req_str(args, "appId")?;
            to_val(
                svc.override_path_app(&path, &app_id)
                    .map_err(|e| e.to_string())?,
            )
        }
        "wa_ui_override_path_non_app" => {
            let path = req_str(args, "path")?;
            let category: NonAppCategory = parse_field(args, "category")?;
            to_val(
                svc.override_path_non_app(&path, category)
                    .map_err(|e| e.to_string())?,
            )
        }
        "wa_ui_clear_path_override" => {
            let path = req_str(args, "path")?;
            to_val(svc.clear_path_override(&path).map_err(|e| e.to_string())?)
        }
        "wa_ui_toggle_container_directory" => {
            let path = req_str(args, "path")?;
            to_val(
                svc.toggle_container_directory(&path)
                    .map_err(|e| e.to_string())?,
            )
        }
        "wa_ui_get_catalog_state" => to_val(svc.get_catalog_state()),
        "wa_ui_update_scope_config" => {
            let config: ScanScopeConfig = parse_field(args, "config")?;
            to_val(svc.update_scope_config(config).map_err(|e| e.to_string())?)
        }
        "wa_ui_toggle_full_scan_drive" => {
            let drive_root = req_str(args, "driveRoot")?;
            to_val(
                svc.toggle_full_scan_drive(&drive_root)
                    .map_err(|e| e.to_string())?,
            )
        }
        "wa_ui_add_custom_directory" => {
            let path = req_str(args, "path")?;
            to_val(svc.add_custom_directory(&path).map_err(|e| e.to_string())?)
        }
        "wa_ui_remove_custom_directory" => {
            let path = req_str(args, "path")?;
            to_val(
                svc.remove_custom_directory(&path)
                    .map_err(|e| e.to_string())?,
            )
        }
        "wa_ui_commit_git_snapshot" => {
            let note = args
                .get("note")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            to_val(svc.commit_git_snapshot(note).map_err(|e| e.to_string())?)
        }
        "wa_ui_export_markdown_report" => {
            to_val(svc.export_markdown_report().map_err(|e| e.to_string())?)
        }
        "wa_ui_preview_cleanup" => {
            let paths: Vec<String> = parse_field(args, "paths")?;
            let overrides: HashMap<String, String> = args
                .get("highRiskOverrides")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| format!("解析 highRiskOverrides 失败：{e}"))?
                .unwrap_or_default();
            to_val(
                svc.preview_cleanup(paths, overrides)
                    .map_err(|e| e.to_string())?,
            )
        }
        "wa_ui_execute_cleanup" => {
            let plan_id = req_str(args, "planId")?;
            let digest = req_str(args, "digest")?;
            let user_confirmed = args
                .get("userConfirmed")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let confirmation_note = req_str(args, "confirmationNote")?;
            to_val(
                svc.execute_cleanup(&plan_id, &digest, user_confirmed, &confirmation_note)
                    .map_err(|e| e.to_string())?,
            )
        }
        "wa_ui_reveal_path" => {
            let path = req_str(args, "path")?;
            svc.reveal_path(&path).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "wa_ui_open_in_terminal" => {
            let path = req_str(args, "path")?;
            svc.open_in_terminal(&path).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "wa_ui_launch_app" => {
            let exe_path = req_str(args, "exePath")?;
            svc.launch_app(&exe_path).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "wa_ui_open_catalog_folder" => {
            svc.open_catalog_folder().map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "wa_ui_get_preferences" => to_val(svc.get_preferences()),
        "wa_ui_save_preferences" => {
            let prefs: AppPreferences = parse_field(args, "prefs")?;
            to_val(svc.save_preferences(prefs).map_err(|e| e.to_string())?)
        }
        other => Err(format!("未知 UI 桥接工具：{other}")),
    }
}

fn to_val<T: Serialize>(v: T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| format!("序列化结果失败：{e}"))
}

fn req_str(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .ok_or_else(|| format!("缺少必填字符串参数：{key}"))
}

fn parse_field<T: DeserializeOwned>(args: &Value, key: &str) -> Result<T, String> {
    let raw = args
        .get(key)
        .cloned()
        .ok_or_else(|| format!("缺少必填参数：{key}"))?;
    serde_json::from_value(raw).map_err(|e| format!("参数 {key} 解析失败：{e}"))
}

fn parse_opt_arg<T: DeserializeOwned + Default>(args: &Value, key: &str) -> Result<T, String> {
    if let Some(sub) = args.get(key) {
        return serde_json::from_value(sub.clone()).map_err(|e| format!("参数 {key} 解析失败：{e}"));
    }
    if args.as_object().is_some_and(|m| m.is_empty()) {
        return Ok(T::default());
    }
    serde_json::from_value(args.clone()).map_err(|e| format!("参数解析失败：{e}"))
}
