//! 统一线程安全纯 Rust 业务门面 `WinAtlasService`（零 `tauri::*` 依赖）：
//! 同时被 Tauri 桌面壳与 SEP-1865 MCP App 服务端直接复用，保证两宿能力、数据口径与安全护栏 100% 一致。

pub mod dto;
pub mod folder_groups;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use anyhow::{Context, Result, bail};
use rayon::prelude::*;

use crate::actions::audit_log::AuditLogStore;
use crate::actions::recycle_bin::{
    CleanupExecutionReport, CleanupPlan, DEFAULT_CLEANUP_PLAN_TTL_SECS, create_cleanup_plan,
    execute_cleanup_plan,
};
use crate::actions::safety::PathSafetyGuard;
use crate::actions::{launch_executable, open_in_terminal, reveal_in_explorer};
use crate::catalog::git_store::GitCatalogStore;
use crate::classifier::bloat::build_app_optimization_advice;
use crate::classifier::boundary::DirectoryBoundaryKind;
use crate::classifier::convergence::{
    AttributionDecision, VolumeAttributionGraph, search_all_volumes,
};
use crate::format::{normalize_path_key, tokenize_identifier};
use crate::fs_tree::{
    NO_NODE, NodeId, ScanProgressSnapshot, ScanProgressTracker, ScanStage, default_cache_dir,
    list_local_fixed_drives, probe_fast_channels,
};
use crate::mcp::build_mcp_config_snippet;
use crate::model::{
    AppRecord, FileOwnership, FileUnit, FunctionCategory, NonAppCategory, ScanReport,
    ScanScopeConfig, SnapshotDiff, UserRules,
};
use crate::prefs::{
    AppPreferences, load_preferences, resolve_default_prefs_dir, save_preferences,
};
use crate::scanner::app_icon::{AppIconSource, extract_app_icon_data_uri};
use crate::scanner::{recompute_report_full, run_full_scan_with_progress};

pub use dto::*;

pub type ScanEventCallback = Arc<dyn Fn(ScanStatusDto) + Send + Sync>;

struct ServiceInner {
    catalog_dir: PathBuf,
    cache_dir: PathBuf,
    prefs_dir: PathBuf,
    report: RwLock<Option<ScanReport>>,
    scope_config: RwLock<ScanScopeConfig>,
    rules: RwLock<UserRules>,
    preferences: RwLock<AppPreferences>,
    progress_tracker: Mutex<Option<Arc<ScanProgressTracker>>>,
    is_scanning: AtomicBool,
    revision: AtomicU64,
    last_error: Mutex<Option<String>>,
    status_notice: Mutex<String>,
    cleanup_plans: Mutex<HashMap<String, CleanupPlan>>,
    icon_cache: RwLock<HashMap<String, Option<String>>>,
    scan_event_cb: RwLock<Option<ScanEventCallback>>,
}

/// 线程安全、可低成本克隆的 WinAtlas 统一业务服务
#[derive(Clone)]
pub struct WinAtlasService {
    inner: Arc<ServiceInner>,
}

impl WinAtlasService {
    /// 使用指定目录创建服务（`None` 时走 `%LOCALAPPDATA%\WinAtlas\...` 默认目录）
    pub fn new(
        catalog_dir: Option<PathBuf>,
        cache_dir: Option<PathBuf>,
        prefs_dir: Option<PathBuf>,
    ) -> Result<Self> {
        let base_local = dirs::data_local_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let resolved_catalog =
            catalog_dir.unwrap_or_else(|| base_local.join("WinAtlas").join("catalog"));
        let resolved_cache = cache_dir.unwrap_or_else(default_cache_dir);
        let resolved_prefs = prefs_dir.unwrap_or_else(resolve_default_prefs_dir);

        // 纯只读加载初始配置、规则与偏好（不主动创建未请求目录）
        let scope_config =
            load_toml_readonly::<ScanScopeConfig>(&resolved_catalog.join("config.toml"))
                .unwrap_or_default();
        let rules = load_toml_readonly::<UserRules>(&resolved_catalog.join("rules.toml"))
            .unwrap_or_default();
        let preferences = load_preferences(&resolved_prefs);

        Ok(Self {
            inner: Arc::new(ServiceInner {
                catalog_dir: resolved_catalog,
                cache_dir: resolved_cache,
                prefs_dir: resolved_prefs,
                report: RwLock::new(None),
                scope_config: RwLock::new(scope_config),
                rules: RwLock::new(rules),
                preferences: RwLock::new(preferences),
                progress_tracker: Mutex::new(None),
                is_scanning: AtomicBool::new(false),
                revision: AtomicU64::new(1),
                last_error: Mutex::new(None),
                status_notice: Mutex::new("准备就绪，可开始全盘应用与文件归属扫描".to_string()),
                cleanup_plans: Mutex::new(HashMap::new()),
                icon_cache: RwLock::new(HashMap::new()),
                scan_event_cb: RwLock::new(None),
            }),
        })
    }

    /// 供单元测试直接注入模拟扫描报告
    pub fn inject_report_for_test(&self, report: ScanReport) {
        if let Ok(mut guard) = self.inner.report.write() {
            *guard = Some(report);
        }
        if let Ok(mut cache) = self.inner.icon_cache.write() {
            cache.clear();
        }
        self.inner.revision.fetch_add(1, Ordering::SeqCst);
    }

    pub fn catalog_dir(&self) -> &Path {
        &self.inner.catalog_dir
    }

    pub fn cache_dir(&self) -> &Path {
        &self.inner.cache_dir
    }

    pub fn prefs_dir(&self) -> &Path {
        &self.inner.prefs_dir
    }

    pub fn set_scan_event_callback(&self, cb: ScanEventCallback) {
        if let Ok(mut guard) = self.inner.scan_event_cb.write() {
            *guard = Some(cb);
        }
    }

    fn emit_scan_event(&self) {
        let cb = self
            .inner
            .scan_event_cb
            .read()
            .ok()
            .and_then(|g| g.clone());
        if let Some(cb) = cb {
            cb(self.get_scan_status());
        }
    }

    fn set_notice(&self, msg: impl Into<String>) {
        if let Ok(mut g) = self.inner.status_notice.lock() {
            *g = msg.into();
        }
    }

    fn bump_revision(&self) -> u64 {
        self.inner.revision.fetch_add(1, Ordering::SeqCst) + 1
    }

    // ------------------------------------------------------------------------
    // 启动引导、扫描进度与偏好设置
    // ------------------------------------------------------------------------

    pub fn bootstrap(&self) -> BootstrapDto {
        let prefs = self.get_preferences();
        let scan_status = self.get_scan_status();
        let overview = self.get_overview();
        let catalog_state = self.get_catalog_state();

        let mcp_exe = resolve_mcp_exe_for_snippet();
        let snippet_val = build_mcp_config_snippet(&mcp_exe);
        let mcp_config_snippet =
            serde_json::to_string_pretty(&snippet_val).unwrap_or_else(|_| "{}".to_string());

        BootstrapDto {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            catalog_dir: self.inner.catalog_dir.to_string_lossy().into_owned(),
            cache_dir: self.inner.cache_dir.to_string_lossy().into_owned(),
            prefs_dir: self.inner.prefs_dir.to_string_lossy().into_owned(),
            preferences: prefs,
            scan_status,
            overview,
            catalog_state,
            function_categories: FunctionCategory::ALL
                .iter()
                .map(|&c| CategoryMetaDto {
                    id: c.id().to_string(),
                    label: c.label().to_string(),
                    short_label: c.short_label().to_string(),
                    description: c.description().to_string(),
                    accent_hex: hex_color_string(c.accent_hex()),
                })
                .collect(),
            non_app_categories: NonAppCategory::ALL
                .iter()
                .map(|&c| NonAppCategoryMetaDto {
                    id: c.id().to_string(),
                    label: c.label().to_string(),
                    short_label: c.short_label().to_string(),
                    description: c.description().to_string(),
                    cleanability_hint: c.cleanability_hint().to_string(),
                    is_cleanup_candidate: c.is_cleanup_candidate(),
                    accent_hex: hex_color_string(c.accent_hex()),
                })
                .collect(),
            mcp_config_snippet,
        }
    }

    pub fn get_preferences(&self) -> AppPreferences {
        self.inner
            .preferences
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn save_preferences(&self, prefs: AppPreferences) -> Result<AppPreferences> {
        let saved = save_preferences(&self.inner.prefs_dir, &prefs)?;
        if let Ok(mut g) = self.inner.preferences.write() {
            *g = saved.clone();
        }
        Ok(saved)
    }

    pub fn get_scan_status(&self) -> ScanStatusDto {
        let is_scanning = self.inner.is_scanning.load(Ordering::SeqCst);
        let revision = self.inner.revision.load(Ordering::SeqCst);
        let (has_report, last_scan_duration_ms, last_scanned_at) = self
            .inner
            .report
            .read()
            .ok()
            .and_then(|g| {
                g.as_ref()
                    .map(|r| (true, Some(r.duration_ms), Some(r.scanned_at.clone())))
            })
            .unwrap_or((false, None, None));

        let progress = if is_scanning {
            self.inner
                .progress_tracker
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|t| progress_to_dto(&t.snapshot())))
        } else {
            None
        };

        let last_error = self.inner.last_error.lock().ok().and_then(|g| g.clone());
        let status_notice = self
            .inner
            .status_notice
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        ScanStatusDto {
            is_scanning,
            has_report,
            revision,
            progress,
            last_scan_duration_ms,
            last_scanned_at,
            last_error,
            status_notice,
        }
    }

    /// 异步启动后台全盘扫描（使用 `compare_exchange` 防重入，标准 OS 线程避免低优先级继承，立即返回状态供前端轮询/事件推送）
    pub fn start_scan(&self) -> ScanStatusDto {
        if self
            .inner
            .is_scanning
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return self.get_scan_status();
        }

        if let Ok(mut err_g) = self.inner.last_error.lock() {
            *err_g = None;
        }
        self.set_notice("阶段 1/3：正在采集 Windows 注册表、商店、游戏平台与便携应用锚点...");

        let svc_cb = self.clone();
        let tracker = Arc::new(ScanProgressTracker::new(Some(Arc::new(move |snap| {
            let notice = format_progress_notice(&snap);
            svc_cb.set_notice(notice);
            svc_cb.emit_scan_event();
        }))));

        if let Ok(mut pt) = self.inner.progress_tracker.lock() {
            *pt = Some(Arc::clone(&tracker));
        }

        let config = self
            .inner
            .scope_config
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let rules = self
            .inner
            .rules
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();

        self.emit_scan_event();

        let svc_worker = self.clone();
        let worker_tracker = Arc::clone(&tracker);
        let _ = std::thread::Builder::new()
            .name("winatlas-scanner".to_string())
            .spawn(move || {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run_full_scan_with_progress(&config, &rules, Some(&worker_tracker))
                }));
                match outcome {
                    Ok(report) => {
                        let notice = format!(
                            "扫描完成（{} ms）：{} 个应用 · {} 个文件单元 · 共 {}",
                            report.duration_ms,
                            report.apps.len(),
                            report.file_units.len(),
                            crate::format::format_bytes(report.total_bytes())
                        );
                        if let Ok(mut rg) = svc_worker.inner.report.write() {
                            *rg = Some(report);
                        }
                        if let Ok(mut ic) = svc_worker.inner.icon_cache.write() {
                            ic.clear();
                        }
                        svc_worker.set_notice(notice);
                        svc_worker.bump_revision();
                    }
                    Err(_) => {
                        let msg = "后台扫描线程意外中断，请重试".to_string();
                        if let Ok(mut eg) = svc_worker.inner.last_error.lock() {
                            *eg = Some(msg.clone());
                        }
                        svc_worker.set_notice(msg);
                    }
                }
                if let Ok(mut pt) = svc_worker.inner.progress_tracker.lock() {
                    *pt = None;
                }
                svc_worker.inner.is_scanning.store(false, Ordering::SeqCst);
                svc_worker.emit_scan_event();
            });

        self.get_scan_status()
    }

    // ------------------------------------------------------------------------
    // 六大视图只读查询
    // ------------------------------------------------------------------------

    pub fn get_overview(&self) -> Option<OverviewDto> {
        let rev = self.inner.revision.load(Ordering::SeqCst);
        let guard = self.inner.report.read().ok()?;
        let report = guard.as_ref()?;
        let scope = self
            .inner
            .scope_config
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let rules = self
            .inner
            .rules
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        Some(build_overview_dto(report, &scope, &rules, rev))
    }

    pub fn list_app_folders(&self, req: &ListAppFoldersReq) -> ListAppFoldersDto {
        let Ok(guard) = self.inner.report.read() else {
            return empty_list_app_folders();
        };
        let Some(report) = guard.as_ref() else {
            return empty_list_app_folders();
        };
        let scope = self
            .inner
            .scope_config
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let rules = self
            .inner
            .rules
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        folder_groups::query_app_folders(report, &scope, &rules, req)
    }

    pub fn list_apps(&self, req: &ListAppsReq) -> ListAppsDto {
        let Ok(guard) = self.inner.report.read() else {
            return empty_list_apps();
        };
        let Some(report) = guard.as_ref() else {
            return empty_list_apps();
        };

        let query_low = req
            .query
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();

        let mut indices: Vec<usize> = report
            .apps
            .iter()
            .enumerate()
            .filter(|(_, app)| {
                if let Some(fc) = req.function_category
                    && app.function_category != fc
                {
                    return false;
                }
                if let Some(src) = req.install_source
                    && app.install_source != src
                {
                    return false;
                }
                if !query_low.is_empty() {
                    let hit = app.name.to_ascii_lowercase().contains(&query_low)
                        || app
                            .publisher
                            .as_deref()
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .contains(&query_low)
                        || app
                            .install_location
                            .as_deref()
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .contains(&query_low)
                        || app
                            .function_category
                            .label()
                            .to_ascii_lowercase()
                            .contains(&query_low);
                    if !hit {
                        return false;
                    }
                }
                true
            })
            .map(|(idx, _)| idx)
            .collect();

        match req.sort_by.as_deref().unwrap_or("size_desc") {
            "name_asc" => indices.sort_by(|&a, &b| {
                report.apps[a]
                    .name
                    .to_lowercase()
                    .cmp(&report.apps[b].name.to_lowercase())
            }),
            "units_desc" => indices.sort_by(|&a, &b| {
                report.apps[b]
                    .attributed_unit_ids
                    .len()
                    .cmp(&report.apps[a].attributed_unit_ids.len())
                    .then_with(|| {
                        report.apps[b]
                            .display_bytes()
                            .cmp(&report.apps[a].display_bytes())
                    })
            }),
            _ => indices.sort_by(|&a, &b| {
                report.apps[b]
                    .display_bytes()
                    .cmp(&report.apps[a].display_bytes())
                    .then_with(|| report.apps[a].name.cmp(&report.apps[b].name))
            }),
        }

        let total_matched = indices.len();
        let total_bytes: u64 = indices
            .iter()
            .map(|&i| report.apps[i].display_bytes())
            .sum();
        let max_item_bytes = indices
            .iter()
            .map(|&i| report.apps[i].display_bytes())
            .max()
            .unwrap_or(1)
            .max(1);

        let offset = req.offset.unwrap_or(0).min(total_matched);
        let limit = req.limit.unwrap_or(300).clamp(1, 2000);
        let has_more = offset + limit < total_matched;

        let items = indices
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|i| build_app_list_item(&report.apps[i]))
            .collect();

        ListAppsDto {
            items,
            total_matched,
            total_bytes,
            max_item_bytes,
            has_more,
        }
    }

    pub fn list_file_units(&self, req: &ListFileUnitsReq) -> ListFileUnitsDto {
        let Ok(guard) = self.inner.report.read() else {
            return empty_list_file_units();
        };
        let Some(report) = guard.as_ref() else {
            return empty_list_file_units();
        };

        let query_raw = req.query.as_deref().unwrap_or("").trim();
        let query_low = query_raw.to_ascii_lowercase();
        let own_filter = req.ownership_filter.as_deref().unwrap_or("all");

        let mut indices: Vec<usize> = report
            .file_units
            .iter()
            .enumerate()
            .filter(|(_, unit)| {
                match own_filter {
                    "attributed" => {
                        if !unit.is_attributed() {
                            return false;
                        }
                    }
                    "non_app" => {
                        if unit.is_attributed() {
                            return false;
                        }
                    }
                    "git_repos" => {
                        if unit.git_info.is_none() {
                            return false;
                        }
                    }
                    "cleanup_candidates" => {
                        let is_c = matches!(
                            unit.ownership,
                            FileOwnership::NonApp { category, .. } if category.is_cleanup_candidate()
                        );
                        if !is_c {
                            return false;
                        }
                    }
                    _ => {}
                }
                if let Some(target_cat) = req.non_app_category {
                    match &unit.ownership {
                        FileOwnership::NonApp { category, .. } if *category == target_cat => {}
                        _ => return false,
                    }
                }
                if !query_low.is_empty() {
                    let owner_text = match &unit.ownership {
                        FileOwnership::Attributed {
                            app_name,
                            function_category,
                            evidence,
                            ..
                        } => format!(
                            "{} {} {}",
                            app_name.to_ascii_lowercase(),
                            function_category.label().to_ascii_lowercase(),
                            evidence.to_ascii_lowercase()
                        ),
                        FileOwnership::NonApp {
                            category, reason, ..
                        } => format!(
                            "{} {}",
                            category.label().to_ascii_lowercase(),
                            reason.to_ascii_lowercase()
                        ),
                    };
                    let hit = unit.name.to_ascii_lowercase().contains(&query_low)
                        || unit.path.to_ascii_lowercase().contains(&query_low)
                        || unit.root_label.to_ascii_lowercase().contains(&query_low)
                        || owner_text.contains(&query_low)
                        || unit
                            .dominant_extension
                            .as_deref()
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .contains(&query_low);
                    if !hit {
                        return false;
                    }
                }
                true
            })
            .map(|(i, _)| i)
            .collect();

        match req.sort_by.as_deref().unwrap_or("size_desc") {
            "files_desc" => indices.sort_by(|&a, &b| {
                report.file_units[b]
                    .file_count
                    .cmp(&report.file_units[a].file_count)
                    .then_with(|| {
                        report.file_units[b]
                            .size_bytes
                            .cmp(&report.file_units[a].size_bytes)
                    })
            }),
            "name_asc" => indices.sort_by(|&a, &b| {
                report.file_units[a]
                    .name
                    .to_lowercase()
                    .cmp(&report.file_units[b].name.to_lowercase())
            }),
            "modified_desc" => indices.sort_by(|&a, &b| {
                report.file_units[b]
                    .modified_timestamp
                    .cmp(&report.file_units[a].modified_timestamp)
            }),
            _ => indices.sort_by(|&a, &b| {
                report.file_units[b]
                    .size_bytes
                    .cmp(&report.file_units[a].size_bytes)
                    .then_with(|| report.file_units[a].name.cmp(&report.file_units[b].name))
            }),
        }

        let total_matched = indices.len();
        let total_bytes: u64 = indices
            .iter()
            .map(|&i| report.file_units[i].size_bytes)
            .sum();
        let max_item_bytes = indices
            .iter()
            .map(|&i| report.file_units[i].size_bytes)
            .max()
            .unwrap_or(1)
            .max(1);

        let offset = req.offset.unwrap_or(0).min(total_matched);
        let limit = req.limit.unwrap_or(300).clamp(1, 2000);
        let has_more = offset + limit < total_matched;

        let items = indices
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|i| build_file_unit_item(&report.file_units[i]))
            .collect();

        let deep_hits = if req.include_deep_hits.unwrap_or(false)
            && !query_raw.is_empty()
            && !report.volume_graphs.is_empty()
        {
            search_all_volumes(&report.volume_graphs, query_raw, 100)
                .into_iter()
                .map(|h| DeepSearchHitDto {
                    volume_idx: h.volume_idx,
                    node_id: h.node_id,
                    name: h.name,
                    full_path: h.full_path,
                    is_dir: h.is_dir,
                    size_bytes: h.size_bytes,
                    owner_label: h.owner_label,
                    accent_hex: hex_color_string(h.accent_hex),
                })
                .collect()
        } else {
            Vec::new()
        };

        ListFileUnitsDto {
            items,
            total_matched,
            total_bytes,
            max_item_bytes,
            has_more,
            deep_hits,
        }
    }

    pub fn get_disk_tree_children(&self, req: &DiskTreeChildrenReq) -> Result<DiskTreeChildrenDto> {
        let guard = self
            .inner
            .report
            .read()
            .map_err(|_| anyhow::anyhow!("扫描报告锁异常"))?;
        let Some(report) = guard.as_ref() else {
            bail!("尚未完成扫描，请先执行扫描");
        };
        let Some(graph) = report.volume_graphs.get(req.volume_idx) else {
            bail!("指定盘符索引不存在：{}", req.volume_idx);
        };
        let parent_id = req
            .parent_node_id
            .or_else(|| graph.tree.root_id())
            .unwrap_or(0);
        let Some(parent_raw) = graph.tree.node(parent_id) else {
            bail!("目录树节点不存在：{parent_id}");
        };
        let parent_bytes = parent_raw.subtree_size.max(1);
        let grand_parent_bytes = if parent_raw.parent != NO_NODE {
            graph
                .tree
                .node(parent_raw.parent)
                .map(|n| n.subtree_size.max(1))
                .unwrap_or(parent_bytes)
        } else {
            parent_bytes
        };

        let parent_node = Some(build_tree_node_dto(
            graph,
            req.volume_idx,
            parent_id,
            grand_parent_bytes,
        ));

        let sorted_children = graph.tree.children_sorted_by_size(parent_id);
        let total_children = sorted_children.len();
        let limit = req.limit.unwrap_or(300).clamp(1, 2000);
        let has_more = total_children > limit;

        let children = sorted_children
            .into_iter()
            .take(limit)
            .map(|cid| build_tree_node_dto(graph, req.volume_idx, cid, parent_bytes))
            .collect();

        Ok(DiskTreeChildrenDto {
            volume_idx: req.volume_idx,
            parent_node,
            children,
            total_children,
            has_more,
        })
    }

    pub fn search_disk_tree(&self, req: &DiskTreeSearchReq) -> Result<DiskTreeSearchDto> {
        let guard = self
            .inner
            .report
            .read()
            .map_err(|_| anyhow::anyhow!("扫描报告锁异常"))?;
        let Some(report) = guard.as_ref() else {
            bail!("尚未完成扫描");
        };
        let Some(graph) = report.volume_graphs.get(req.volume_idx) else {
            bail!("指定盘符索引不存在：{}", req.volume_idx);
        };
        let limit = req.limit.unwrap_or(200).clamp(1, 500);
        let hit_ids = graph.search_nodes(req.query.trim(), limit);
        let max_sz = hit_ids
            .first()
            .and_then(|&id| graph.tree.node(id))
            .map(|n| n.subtree_size)
            .unwrap_or(1)
            .max(1);
        let hits = hit_ids
            .into_iter()
            .map(|nid| build_tree_node_dto(graph, req.volume_idx, nid, max_sz))
            .collect();

        Ok(DiskTreeSearchDto {
            volume_idx: req.volume_idx,
            query: req.query.clone(),
            hits,
        })
    }

    pub fn locate_path_in_tree(&self, path: &str) -> LocatePathDto {
        let Ok(guard) = self.inner.report.read() else {
            return LocatePathDto {
                found: false,
                volume_idx: 0,
                node_id: 0,
                ancestor_ids: Vec::new(),
                message: "报告状态不可读".to_string(),
            };
        };
        let Some(report) = guard.as_ref() else {
            return LocatePathDto {
                found: false,
                volume_idx: 0,
                node_id: 0,
                ancestor_ids: Vec::new(),
                message: "请先完成一次扫描".to_string(),
            };
        };

        for (vol_idx, vg) in report.volume_graphs.iter().enumerate() {
            if let Some(node_id) = vg.tree.find_node_by_path(path) {
                let mut ancestors = Vec::new();
                let mut cur = vg.tree.node(node_id).map(|n| n.parent).unwrap_or(NO_NODE);
                while cur != NO_NODE {
                    ancestors.push(cur);
                    cur = vg.tree.node(cur).map(|n| n.parent).unwrap_or(NO_NODE);
                }
                ancestors.reverse();
                return LocatePathDto {
                    found: true,
                    volume_idx: vol_idx,
                    node_id,
                    ancestor_ids: ancestors,
                    message: format!("已在目录树中定位：{path}"),
                };
            }
        }
        let drive_hint = path.get(..3).unwrap_or("对应盘符");
        LocatePathDto {
            found: false,
            volume_idx: 0,
            node_id: 0,
            ancestor_ids: Vec::new(),
            message: format!(
                "路径 {path} 所在盘符（{drive_hint}）尚未开启全盘索引，请先在「全盘归属目录树」或「Git 快照与范围」中勾选该盘符"
            ),
        }
    }

    // ------------------------------------------------------------------------
    // 右侧检视器（应用 / 文件单元 / 目录树节点三态）
    // ------------------------------------------------------------------------

    pub fn inspect_app(&self, app_id: &str) -> Result<AppInspectorDto> {
        let guard = self
            .inner
            .report
            .read()
            .map_err(|_| anyhow::anyhow!("报告锁异常"))?;
        let Some(report) = guard.as_ref() else {
            bail!("尚未完成扫描");
        };
        let Some(app) = report.app_by_id(app_id) else {
            bail!("未找到对应应用：{app_id}");
        };
        let rules = self
            .inner
            .rules
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();

        let max_role = app.role_bytes.values().copied().max().unwrap_or(1).max(1);
        let role_breakdown = app
            .role_bytes
            .iter()
            .map(|(&role, &bytes)| RoleBreakdownDto {
                role_label: role.label().to_string(),
                accent_hex: hex_color_string(role.accent_hex()),
                bytes,
                ratio: (bytes as f32 / max_role as f32).clamp(0.0, 1.0),
            })
            .collect();

        let owned_units = app
            .attributed_unit_ids
            .iter()
            .filter_map(|uid| report.unit_by_id(uid))
            .map(|unit| {
                let (role_label, role_hex, confidence, evidence) = match &unit.ownership {
                    FileOwnership::Attributed {
                        role,
                        confidence,
                        evidence,
                        ..
                    } => (
                        role.label().to_string(),
                        hex_color_string(role.accent_hex()),
                        *confidence,
                        evidence.clone(),
                    ),
                    FileOwnership::NonApp { .. } => {
                        ("未归属".to_string(), "#64748b".to_string(), 0, String::new())
                    }
                };
                OwnedUnitRowDto {
                    id: unit.id.clone(),
                    name: unit.name.clone(),
                    path: unit.path.clone(),
                    size_bytes: unit.size_bytes,
                    role_label,
                    role_hex,
                    confidence,
                    evidence,
                }
            })
            .collect();

        let missing_install_dir = app.attributed_bytes == 0
            && app
                .install_location
                .as_deref()
                .is_some_and(|loc| !Path::new(loc).exists());

        let advice = build_app_optimization_advice(app, &list_local_fixed_drives());

        Ok(AppInspectorDto {
            id: app.id.clone(),
            name: app.name.clone(),
            version: app.version.clone(),
            publisher: app.publisher.clone(),
            install_source_label: app.install_source.label().to_string(),
            function_category: app.function_category,
            function_label: app.function_category.label().to_string(),
            accent_hex: hex_color_string(app.function_category.accent_hex()),
            function_overridden: app.function_overridden,
            function_reason: app.function_reason.clone(),
            install_location: app.install_location.clone(),
            executable_path: app.executable_path.clone(),
            display_bytes: app.display_bytes(),
            attributed_bytes: app.attributed_bytes,
            estimated_registry_bytes: app.estimated_registry_bytes,
            attributed_file_count: app.attributed_file_count,
            attributed_unit_count: app.attributed_unit_ids.len(),
            missing_install_dir,
            user_note: rules.app_notes.get(&app.id).cloned(),
            role_breakdown,
            advice,
            owned_units,
        })
    }

    pub fn inspect_file_unit(&self, unit_id: &str) -> Result<FileUnitInspectorDto> {
        let guard = self
            .inner
            .report
            .read()
            .map_err(|_| anyhow::anyhow!("报告锁异常"))?;
        let Some(report) = guard.as_ref() else {
            bail!("尚未完成扫描");
        };
        let Some(unit) = report.unit_by_id(unit_id) else {
            bail!("未找到对应文件单元：{unit_id}");
        };
        let rules = self
            .inner
            .rules
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();

        let unit_key = normalize_path_key(&unit.path);
        let has_manual_override = rules.path_app_overrides.contains_key(&unit_key)
            || rules.path_non_app_overrides.contains_key(&unit_key);

        let (accent_hex, owner_title, owner_desc, owner_hint, linked_app_id, non_app_category) =
            match &unit.ownership {
                FileOwnership::Attributed {
                    app_id,
                    app_name,
                    function_category,
                    role,
                    confidence,
                    source,
                    evidence,
                } => (
                    hex_color_string(function_category.accent_hex()),
                    format!("已归属应用：{} ({})", app_name, role.label()),
                    format!(
                        "功能领域：{} · 置信度 {}% · 来源：{}",
                        function_category.label(),
                        confidence,
                        source.label()
                    ),
                    evidence.clone(),
                    Some(app_id.clone()),
                    None,
                ),
                FileOwnership::NonApp {
                    category,
                    confidence,
                    reason,
                    associated_app,
                } => (
                    hex_color_string(category.accent_hex()),
                    format!("非应用分类：{}", category.label()),
                    match associated_app {
                        Some(open_app) => {
                            format!("置信度 {}% · {} · 常用打开：{}", confidence, reason, open_app)
                        }
                        None => format!("置信度 {}% · {}", confidence, reason),
                    },
                    category.cleanability_hint().to_string(),
                    None,
                    Some(*category),
                ),
            };

        let candidate_apps = pick_candidate_apps(&unit.name, &unit.path, &report.apps);

        Ok(FileUnitInspectorDto {
            id: unit.id.clone(),
            name: unit.name.clone(),
            path: unit.path.clone(),
            is_dir: unit.is_dir,
            root_label: unit.root_label.clone(),
            size_bytes: unit.size_bytes,
            file_count: unit.file_count,
            dir_count: unit.dir_count,
            modified_timestamp: unit.modified_timestamp,
            is_git_repo: unit.git_info.is_some(),
            git_info: unit.git_info.clone(),
            pe_product_name: unit.pe_product_name.clone(),
            pe_company_name: unit.pe_company_name.clone(),
            has_manual_override,
            accent_hex,
            owner_title,
            owner_desc,
            owner_hint,
            linked_app_id,
            non_app_category,
            top_files: unit.top_files.clone(),
            candidate_apps,
        })
    }

    pub fn inspect_tree_node(
        &self,
        volume_idx: usize,
        node_id: NodeId,
    ) -> Result<TreeNodeInspectorDto> {
        let guard = self
            .inner
            .report
            .read()
            .map_err(|_| anyhow::anyhow!("报告锁异常"))?;
        let Some(report) = guard.as_ref() else {
            bail!("尚未完成扫描");
        };
        let Some(graph) = report.volume_graphs.get(volume_idx) else {
            bail!("盘符索引不存在：{volume_idx}");
        };
        let Some(node) = graph.tree.node(node_id) else {
            bail!("目录树节点不存在：{node_id}");
        };
        let rules = self
            .inner
            .rules
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();

        let name = graph.tree.node_name(node_id).to_string();
        let full_path = graph.tree.full_path(node_id);
        let key = normalize_path_key(&full_path);
        let is_container_dir = rules
            .container_directories
            .iter()
            .any(|p| normalize_path_key(p) == key);
        let has_manual_override = rules.path_app_overrides.contains_key(&key)
            || rules.path_non_app_overrides.contains_key(&key);

        let dec = graph.decision_of(node_id);
        let (accent_hex, owner_title, owner_desc, linked_app_id, non_app_category, is_recycle_bin) =
            match dec {
                Some(AttributionDecision::Attributed {
                    app_id,
                    app_name,
                    function_category,
                    role,
                    confidence,
                    source,
                    evidence,
                }) => (
                    hex_color_string(function_category.accent_hex()),
                    format!("已归属应用：{} ({})", app_name, role.label()),
                    format!(
                        "功能领域：{} · 置信度 {}% · 来源：{} · {}",
                        function_category.label(),
                        confidence,
                        source.label(),
                        evidence
                    ),
                    Some(app_id.clone()),
                    None,
                    false,
                ),
                Some(AttributionDecision::NonApp {
                    category,
                    confidence,
                    reason,
                    associated_app,
                }) => (
                    hex_color_string(category.accent_hex()),
                    format!("非应用分类：{}", category.label()),
                    match associated_app {
                        Some(open_app) => {
                            format!("置信度 {}% · {} · 默认打开：{}", confidence, reason, open_app)
                        }
                        None => format!("置信度 {}% · {}", confidence, reason),
                    },
                    None,
                    Some(*category),
                    false,
                ),
                Some(AttributionDecision::AccessDenied { reason }) => (
                    "#78716c".to_string(),
                    "无权限系统保护区".to_string(),
                    reason.clone(),
                    None,
                    None,
                    false,
                ),
                Some(AttributionDecision::RecycleBin { reason }) => (
                    "#d97706".to_string(),
                    "Windows 系统回收站".to_string(),
                    reason.clone(),
                    None,
                    None,
                    true,
                ),
                None => (
                    "#78716c".to_string(),
                    "未判定".to_string(),
                    "暂未生成归属结论".to_string(),
                    None,
                    None,
                    false,
                ),
            };

        let boundary_label = graph
            .boundary_of(node_id)
            .map(|b| b.label().to_string());
        let fingerprint_label = graph
            .fingerprint_of(node_id)
            .map(|f| f.label().to_string());
        let evidence_chain = graph.explain_node_chain(node_id);
        let candidate_apps = pick_candidate_apps(&name, &full_path, &report.apps);

        Ok(TreeNodeInspectorDto {
            volume_idx,
            node_id,
            name,
            full_path,
            is_dir: node.is_dir(),
            size_bytes: node.subtree_size,
            file_count: node.subtree_files as u64,
            dir_count: node.subtree_dirs as u64,
            modified_timestamp: (node.modified_unix > 0).then_some(node.modified_unix),
            is_access_denied: node.is_access_denied(),
            is_recycle_bin,
            is_container_dir,
            has_manual_override,
            accent_hex,
            owner_title,
            owner_desc,
            linked_app_id,
            non_app_category,
            boundary_label,
            fingerprint_label,
            evidence_chain,
            candidate_apps,
        })
    }

    // ------------------------------------------------------------------------
    // 规则修改（零读盘原地重算）与扫描范围 / Git 快照
    // ------------------------------------------------------------------------

    fn persist_rules_and_recompute(&self, notice: String) -> Result<MutationRefreshDto> {
        let rules_clone = self
            .inner
            .rules
            .read()
            .map_err(|_| anyhow::anyhow!("规则锁异常"))?
            .clone();
        let store = GitCatalogStore::open(self.inner.catalog_dir.clone())?;
        store.save_rules(&rules_clone)?;

        if let Ok(mut report_guard) = self.inner.report.write()
            && let Some(old_report) = report_guard.take()
        {
            let refreshed = recompute_report_full(old_report, &rules_clone);
            *report_guard = Some(refreshed);
        }

        self.bump_revision();
        self.set_notice(&notice);
        Ok(MutationRefreshDto {
            notice,
            overview: self.get_overview(),
            catalog_state: self.get_catalog_state(),
        })
    }

    pub fn override_app_function(
        &self,
        app_id: &str,
        category: FunctionCategory,
    ) -> Result<MutationRefreshDto> {
        {
            let mut rules = self
                .inner
                .rules
                .write()
                .map_err(|_| anyhow::anyhow!("规则锁异常"))?;
            rules
                .app_function_overrides
                .insert(app_id.to_string(), category);
        }
        self.persist_rules_and_recompute(format!(
            "已调整功能分类为「{}」并写入本地规则",
            category.label()
        ))
    }

    pub fn clear_app_function_override(&self, app_id: &str) -> Result<MutationRefreshDto> {
        {
            let mut rules = self
                .inner
                .rules
                .write()
                .map_err(|_| anyhow::anyhow!("规则锁异常"))?;
            rules.app_function_overrides.remove(app_id);
        }
        self.persist_rules_and_recompute("已恢复该应用的自动功能分类".to_string())
    }

    pub fn set_app_note(&self, app_id: &str, note: Option<String>) -> Result<MutationRefreshDto> {
        {
            let mut rules = self
                .inner
                .rules
                .write()
                .map_err(|_| anyhow::anyhow!("规则锁异常"))?;
            match note.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
                Some(clean) => {
                    rules.app_notes.insert(app_id.to_string(), clean);
                }
                None => {
                    rules.app_notes.remove(app_id);
                }
            }
        }
        self.persist_rules_and_recompute("已更新应用备注".to_string())
    }

    pub fn override_path_app(&self, path: &str, app_id: &str) -> Result<MutationRefreshDto> {
        let key = normalize_path_key(path);
        let app_name = self
            .inner
            .report
            .read()
            .ok()
            .and_then(|g| {
                g.as_ref()
                    .and_then(|r| r.app_by_id(app_id).map(|a| a.name.clone()))
            })
            .unwrap_or_else(|| app_id.to_string());
        {
            let mut rules = self
                .inner
                .rules
                .write()
                .map_err(|_| anyhow::anyhow!("规则锁异常"))?;
            rules.path_non_app_overrides.remove(&key);
            rules.path_app_overrides.insert(key, app_id.to_string());
        }
        self.persist_rules_and_recompute(format!("已手动归属到应用「{app_name}」"))
    }

    pub fn override_path_non_app(
        &self,
        path: &str,
        category: NonAppCategory,
    ) -> Result<MutationRefreshDto> {
        let key = normalize_path_key(path);
        {
            let mut rules = self
                .inner
                .rules
                .write()
                .map_err(|_| anyhow::anyhow!("规则锁异常"))?;
            rules.path_app_overrides.remove(&key);
            rules.path_non_app_overrides.insert(key, category);
        }
        self.persist_rules_and_recompute(format!(
            "已将该路径归入非应用分类「{}」",
            category.label()
        ))
    }

    pub fn clear_path_override(&self, path: &str) -> Result<MutationRefreshDto> {
        let key = normalize_path_key(path);
        {
            let mut rules = self
                .inner
                .rules
                .write()
                .map_err(|_| anyhow::anyhow!("规则锁异常"))?;
            rules.path_app_overrides.remove(&key);
            rules.path_non_app_overrides.remove(&key);
        }
        self.persist_rules_and_recompute("已恢复该路径的自动归属判定".to_string())
    }

    pub fn toggle_container_directory(&self, path: &str) -> Result<MutationRefreshDto> {
        let key = normalize_path_key(path);
        let added = {
            let mut rules = self
                .inner
                .rules
                .write()
                .map_err(|_| anyhow::anyhow!("规则锁异常"))?;
            if let Some(pos) = rules
                .container_directories
                .iter()
                .position(|p| normalize_path_key(p) == key)
            {
                rules.container_directories.remove(pos);
                false
            } else {
                rules.container_directories.push(key);
                true
            }
        };
        let msg = if added {
            format!("已标为「多应用容器目录」并刷新子树边界：{path}")
        } else {
            format!("已取消容器目录标记：{path}")
        };
        self.persist_rules_and_recompute(msg)
    }

    pub fn update_scope_config(&self, config: ScanScopeConfig) -> Result<GitCatalogStateDto> {
        let store = GitCatalogStore::open(self.inner.catalog_dir.clone())?;
        store.save_config(&config)?;
        if let Ok(mut cg) = self.inner.scope_config.write() {
            *cg = config;
        }
        self.bump_revision();
        self.set_notice("扫描范围配置已保存至 config.toml");
        Ok(self.get_catalog_state())
    }

    pub fn toggle_full_scan_drive(&self, drive_root: &str) -> Result<GitCatalogStateDto> {
        let mut cfg = self
            .inner
            .scope_config
            .read()
            .map_err(|_| anyhow::anyhow!("配置锁异常"))?
            .clone();
        let target_norm = normalize_path_key(drive_root);
        if let Some(pos) = cfg
            .full_scan_drives
            .iter()
            .position(|d| normalize_path_key(d) == target_norm)
        {
            cfg.full_scan_drives.remove(pos);
            self.set_notice(format!("已取消全盘索引盘符 {drive_root}"));
        } else {
            cfg.full_scan_drives.push(drive_root.to_string());
            self.set_notice(format!("已启用全盘索引盘符 {drive_root} 并写入配置"));
        }
        self.update_scope_config(cfg)
    }

    pub fn add_custom_directory(&self, raw_path: &str) -> Result<GitCatalogStateDto> {
        let trimmed = raw_path.trim();
        if trimmed.is_empty() {
            bail!("目录路径不能为空");
        }
        if !Path::new(trimmed).is_dir() {
            bail!("目录不存在或无法访问：{trimmed}");
        }
        let mut cfg = self
            .inner
            .scope_config
            .read()
            .map_err(|_| anyhow::anyhow!("配置锁异常"))?
            .clone();
        let norm = normalize_path_key(trimmed);
        if !cfg
            .custom_directories
            .iter()
            .any(|p| normalize_path_key(p) == norm)
        {
            cfg.custom_directories.push(trimmed.to_string());
        }
        self.update_scope_config(cfg)
    }

    pub fn remove_custom_directory(&self, target_path: &str) -> Result<GitCatalogStateDto> {
        let mut cfg = self
            .inner
            .scope_config
            .read()
            .map_err(|_| anyhow::anyhow!("配置锁异常"))?
            .clone();
        let key = normalize_path_key(target_path);
        cfg.custom_directories
            .retain(|p| normalize_path_key(p) != key);
        self.update_scope_config(cfg)
    }

    pub fn get_catalog_state(&self) -> GitCatalogStateDto {
        let scope_config = self
            .inner
            .scope_config
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let rules = self
            .inner
            .rules
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();

        let available_drives = list_local_fixed_drives();
        let fast_channel_status =
            probe_fast_channels(available_drives.first().map(|d| d.root_path.as_str()));

        // 纯只读访问 Git 历史与快照差异，避免打开不存在目录时意外写盘
        let (git_available, has_uncommitted, commits, snapshot_diff) =
            if self.inner.catalog_dir.join(".git").exists() {
                match GitCatalogStore::open(self.inner.catalog_dir.clone()) {
                    Ok(store) => {
                        let diff = self
                            .inner
                            .report
                            .read()
                            .ok()
                            .and_then(|g| {
                                g.as_ref()
                                    .map(|r| store.compute_diff_against_latest(r))
                            })
                            .unwrap_or_default();
                        (
                            store.git_available(),
                            store.has_uncommitted_changes(),
                            store.list_commits(30),
                            diff,
                        )
                    }
                    Err(_) => (false, false, Vec::new(), SnapshotDiff::default()),
                }
            } else {
                (true, false, Vec::new(), SnapshotDiff::default())
            };

        let audit_store = AuditLogStore::new(self.inner.catalog_dir.clone());
        let mut recent_audit_records = audit_store.read_all();
        recent_audit_records.reverse();
        recent_audit_records.truncate(50);

        let rules_summary = RulesSummaryDto {
            app_function_override_count: rules.app_function_overrides.len(),
            path_app_override_count: rules.path_app_overrides.len(),
            path_non_app_override_count: rules.path_non_app_overrides.len(),
            container_directory_count: rules.container_directories.len(),
            container_directories: rules.container_directories.clone(),
        };

        GitCatalogStateDto {
            catalog_dir: self.inner.catalog_dir.to_string_lossy().into_owned(),
            cache_dir: self.inner.cache_dir.to_string_lossy().into_owned(),
            git_available,
            has_uncommitted,
            commits,
            snapshot_diff,
            scope_config,
            available_drives,
            fast_channel_status,
            rules_summary,
            recent_audit_records,
        }
    }

    pub fn commit_git_snapshot(&self, note: Option<String>) -> Result<CommitResultDto> {
        let report_clone = self
            .inner
            .report
            .read()
            .map_err(|_| anyhow::anyhow!("报告锁异常"))?
            .as_ref()
            .cloned()
            .context("请等待扫描完成后再保存 Git 快照")?;
        let rules = self
            .inner
            .rules
            .read()
            .map_err(|_| anyhow::anyhow!("规则锁异常"))?
            .clone();
        let config = self
            .inner
            .scope_config
            .read()
            .map_err(|_| anyhow::anyhow!("配置锁异常"))?
            .clone();

        let store = GitCatalogStore::open(self.inner.catalog_dir.clone())?;
        let clean_note = note
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let commit = store.save_snapshot_and_commit(&report_clone, &rules, &config, clean_note)?;
        self.set_notice(format!(
            "已保存并提交 Git 快照 [{}] {}",
            commit.short_hash, commit.message
        ));
        Ok(CommitResultDto {
            commit,
            catalog_state: self.get_catalog_state(),
        })
    }

    pub fn export_markdown_report(&self) -> Result<ExportReportDto> {
        let report_clone = self
            .inner
            .report
            .read()
            .map_err(|_| anyhow::anyhow!("报告锁异常"))?
            .as_ref()
            .cloned()
            .context("暂无扫描结果可导出")?;
        let store = GitCatalogStore::open(self.inner.catalog_dir.clone())?;
        let export_path = store.export_markdown_report(&report_clone)?;
        let path_str = export_path.to_string_lossy().into_owned();
        self.set_notice(format!("已导出 Markdown 清单：{path_str}"));
        let _ = reveal_in_explorer(&path_str);
        Ok(ExportReportDto {
            export_path: path_str,
        })
    }

    // ------------------------------------------------------------------------
    // 两阶段安全清理（回收站 + 审计留痕，严禁静默硬删）与系统定位
    // ------------------------------------------------------------------------

    pub fn preview_cleanup(
        &self,
        paths: Vec<String>,
        high_risk_overrides: HashMap<String, String>,
    ) -> Result<CleanupPlan> {
        let guard_report = self
            .inner
            .report
            .read()
            .map_err(|_| anyhow::anyhow!("报告锁异常"))?;
        let safety_guard = PathSafetyGuard::from_context(
            guard_report.as_ref(),
            Some(&self.inner.catalog_dir),
            Some(&self.inner.cache_dir),
        );
        let norm_overrides: HashMap<String, String> = high_risk_overrides
            .into_iter()
            .map(|(k, v)| (normalize_path_key(&k), v))
            .collect();

        let plan = create_cleanup_plan(
            &paths,
            &norm_overrides,
            &safety_guard,
            guard_report.as_ref(),
            DEFAULT_CLEANUP_PLAN_TTL_SECS,
        );
        if let Ok(mut map) = self.inner.cleanup_plans.lock() {
            map.insert(plan.plan_id.clone(), plan.clone());
        }
        Ok(plan)
    }

    pub fn execute_cleanup(
        &self,
        plan_id: &str,
        digest: &str,
        user_confirmed: bool,
        confirmation_note: &str,
    ) -> Result<CleanupExecutionReport> {
        let plan = self
            .inner
            .cleanup_plans
            .lock()
            .map_err(|_| anyhow::anyhow!("清理计划锁异常"))?
            .remove(plan_id)
            .with_context(|| format!("未找到或已消耗清理预览计划：{plan_id}"))?;

        let guard_report = self
            .inner
            .report
            .read()
            .map_err(|_| anyhow::anyhow!("报告锁异常"))?;
        let safety_guard = PathSafetyGuard::from_context(
            guard_report.as_ref(),
            Some(&self.inner.catalog_dir),
            Some(&self.inner.cache_dir),
        );
        let audit_store = AuditLogStore::new(self.inner.catalog_dir.clone());
        let exec = execute_cleanup_plan(
            &plan,
            digest,
            user_confirmed,
            confirmation_note,
            &safety_guard,
            &audit_store,
        )?;
        self.set_notice(format!(
            "安全清理完成：成功 {} 项（释放 {}），可在 Windows 回收站还原",
            exec.succeeded_count,
            crate::format::format_bytes(exec.reclaimed_bytes)
        ));
        Ok(exec)
    }

    /// 按需并发提取并缓存指定应用 ID 列表的真实图标（单次最多 128 个，返回 Base64 Data URI）
    pub fn get_app_icons(&self, app_ids: &[String]) -> HashMap<String, Option<String>> {
        let mut requested: Vec<String> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        for id in app_ids {
            let trimmed = id.trim();
            if !trimmed.is_empty() && seen.insert(trimmed) {
                requested.push(trimmed.to_string());
                if requested.len() >= 128 {
                    break;
                }
            }
        }
        if requested.is_empty() {
            return HashMap::new();
        }

        let mut result: HashMap<String, Option<String>> = HashMap::with_capacity(requested.len());
        let mut missing_ids: Vec<String> = Vec::new();
        if let Ok(cache) = self.inner.icon_cache.read() {
            for id in requested {
                if let Some(hit) = cache.get(&id) {
                    result.insert(id, hit.clone());
                } else {
                    missing_ids.push(id);
                }
            }
        } else {
            missing_ids = requested;
        }

        if missing_ids.is_empty() {
            return result;
        }

        let sources: Vec<(String, Option<AppIconSource>)> =
            if let Ok(guard) = self.inner.report.read() {
                if let Some(report) = guard.as_ref() {
                    missing_ids
                        .into_iter()
                        .map(|id| {
                            let src = report.app_by_id(&id).map(AppIconSource::from_app);
                            (id, src)
                        })
                        .collect()
                } else {
                    return result;
                }
            } else {
                return result;
            };

        let extracted: Vec<(String, Option<String>)> = sources
            .into_par_iter()
            .map(|(id, src)| {
                let uri = src.as_ref().and_then(extract_app_icon_data_uri);
                (id, uri)
            })
            .collect();

        if let Ok(mut cache) = self.inner.icon_cache.write() {
            for (id, uri) in &extracted {
                cache.insert(id.clone(), uri.clone());
            }
        }
        for (id, uri) in extracted {
            result.insert(id, uri);
        }
        result
    }

    pub fn reveal_path(&self, path: &str) -> Result<()> {
        reveal_in_explorer(path)
    }

    pub fn open_in_terminal(&self, path: &str) -> Result<()> {
        open_in_terminal(path)
    }

    pub fn launch_app(&self, exe_path: &str) -> Result<()> {
        launch_executable(exe_path)
    }

    pub fn open_catalog_folder(&self) -> Result<()> {
        let store = GitCatalogStore::open(self.inner.catalog_dir.clone())?;
        reveal_in_explorer(&store.root_dir().to_string_lossy())
    }
}

// ============================================================================
// 内部转换辅助函数
// ============================================================================

fn load_toml_readonly<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    toml::from_str::<T>(&text).ok()
}

fn resolve_mcp_exe_for_snippet() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("win-software-mgr-mcp.exe");
        if sibling.is_file() {
            return sibling;
        }
        return exe;
    }
    PathBuf::from("win-software-mgr-mcp.exe")
}

fn progress_to_dto(snap: &ScanProgressSnapshot) -> ScanProgressDto {
    let stage_index = match snap.stage {
        ScanStage::DiscoveringAnchors => 0,
        ScanStage::IndexingVolumes => 1,
        ScanStage::ConvergingOwnership => 2,
        ScanStage::Completed => 3,
    };
    ScanProgressDto {
        stage: snap.stage,
        stage_index,
        stage_label: snap.stage.label().to_string(),
        current_target: snap.current_target.clone(),
        scanned_files: snap.scanned_files,
        scanned_dirs: snap.scanned_dirs,
        scanned_bytes: snap.scanned_bytes,
        backend_name: snap.backend_name.clone(),
        elapsed_ms: snap.elapsed_ms,
    }
}

fn format_progress_notice(snap: &ScanProgressSnapshot) -> String {
    let target_suffix = if snap.current_target.is_empty() {
        String::new()
    } else {
        format!(" · {}", snap.current_target)
    };
    if snap.scanned_files > 0 || snap.scanned_dirs > 0 {
        format!(
            "{}{} ｜ 已扫 {} 文件 / {} 目录（{}）",
            snap.stage.label(),
            target_suffix,
            crate::format::format_count(snap.scanned_files),
            crate::format::format_count(snap.scanned_dirs),
            crate::format::format_bytes(snap.scanned_bytes)
        )
    } else {
        format!("{}{}", snap.stage.label(), target_suffix)
    }
}

fn empty_list_apps() -> ListAppsDto {
    ListAppsDto {
        items: Vec::new(),
        total_matched: 0,
        total_bytes: 0,
        max_item_bytes: 1,
        has_more: false,
    }
}

fn empty_list_app_folders() -> ListAppFoldersDto {
    ListAppFoldersDto {
        groups: Vec::new(),
        total_folders: 0,
        total_apps: 0,
        total_residue_units: 0,
        total_app_bytes: 0,
        total_residue_bytes: 0,
        max_item_bytes: 1,
    }
}

fn empty_list_file_units() -> ListFileUnitsDto {
    ListFileUnitsDto {
        items: Vec::new(),
        total_matched: 0,
        total_bytes: 0,
        max_item_bytes: 1,
        has_more: false,
        deep_hits: Vec::new(),
    }
}

pub(crate) fn build_app_list_item(app: &AppRecord) -> AppListItemDto {
    let missing_install_dir = app.attributed_bytes == 0
        && app
            .install_location
            .as_deref()
            .is_some_and(|loc| !Path::new(loc).exists());
    AppListItemDto {
        id: app.id.clone(),
        name: app.name.clone(),
        version: app.version.clone(),
        publisher: app.publisher.clone(),
        install_source: app.install_source,
        install_source_label: app.install_source.label().to_string(),
        function_category: app.function_category,
        function_label: app.function_category.label().to_string(),
        function_short_label: app.function_category.short_label().to_string(),
        accent_hex: hex_color_string(app.function_category.accent_hex()),
        function_overridden: app.function_overridden,
        install_location: app.install_location.clone(),
        executable_path: app.executable_path.clone(),
        display_bytes: app.display_bytes(),
        attributed_bytes: app.attributed_bytes,
        attributed_unit_count: app.attributed_unit_ids.len(),
        attributed_file_count: app.attributed_file_count,
        missing_install_dir,
    }
}

pub(crate) fn build_file_unit_item(unit: &FileUnit) -> FileUnitListItemDto {
    let (
        is_attributed,
        owner_label,
        owner_sub_label,
        owner_reason,
        confidence,
        accent_hex,
        app_id,
        non_app_category,
        is_cleanup_candidate,
    ) = match &unit.ownership {
        FileOwnership::Attributed {
            app_id,
            app_name,
            function_category,
            role,
            confidence,
            evidence,
            ..
        } => (
            true,
            format!("{app_name} · {}", role.label()),
            function_category.short_label().to_string(),
            evidence.clone(),
            *confidence,
            hex_color_string(function_category.accent_hex()),
            Some(app_id.clone()),
            None,
            false,
        ),
        FileOwnership::NonApp {
            category,
            confidence,
            reason,
            ..
        } => (
            false,
            category.label().to_string(),
            category.short_label().to_string(),
            reason.clone(),
            *confidence,
            hex_color_string(category.accent_hex()),
            None,
            Some(*category),
            category.is_cleanup_candidate(),
        ),
    };

    FileUnitListItemDto {
        id: unit.id.clone(),
        name: unit.name.clone(),
        path: unit.path.clone(),
        is_dir: unit.is_dir,
        root_label: unit.root_label.clone(),
        size_bytes: unit.size_bytes,
        file_count: unit.file_count,
        dir_count: unit.dir_count,
        modified_timestamp: unit.modified_timestamp,
        dominant_extension: unit.dominant_extension.clone(),
        is_git_repo: unit.git_info.is_some(),
        is_attributed,
        owner_label,
        owner_sub_label,
        owner_reason,
        confidence,
        accent_hex,
        app_id,
        non_app_category,
        is_cleanup_candidate,
    }
}

fn build_overview_dto(
    report: &ScanReport,
    scope_config: &ScanScopeConfig,
    rules: &UserRules,
    revision: u64,
) -> OverviewDto {
    use crate::model::InstallSource;

    let portable_count = report
        .apps
        .iter()
        .filter(|a| a.install_source == InstallSource::Portable)
        .count();
    let git_app_count = report
        .apps
        .iter()
        .filter(|a| a.install_source == InstallSource::GitCloned)
        .count();

    let function_buckets = report
        .function_summaries
        .iter()
        .filter(|b| b.app_count > 0 || b.unit_count > 0)
        .map(|b| FunctionBucketDto {
            category: b.category,
            id: b.category.id().to_string(),
            label: b.category.label().to_string(),
            short_label: b.category.short_label().to_string(),
            accent_hex: hex_color_string(b.category.accent_hex()),
            app_count: b.app_count,
            unit_count: b.unit_count,
            total_bytes: b.total_bytes,
            file_count: b.file_count,
        })
        .collect();

    let non_app_buckets = report
        .non_app_summaries
        .iter()
        .filter(|b| b.unit_count > 0)
        .map(|b| NonAppBucketDto {
            category: b.category,
            id: b.category.id().to_string(),
            label: b.category.label().to_string(),
            short_label: b.category.short_label().to_string(),
            accent_hex: hex_color_string(b.category.accent_hex()),
            is_cleanup_candidate: b.category.is_cleanup_candidate(),
            unit_count: b.unit_count,
            total_bytes: b.total_bytes,
            file_count: b.file_count,
        })
        .collect();

    let top_apps = report.apps.iter().take(8).map(build_app_list_item).collect();
    let top_non_app_units = report
        .file_units
        .iter()
        .filter(|u| matches!(u.ownership, FileOwnership::NonApp { .. }))
        .take(8)
        .map(build_file_unit_item)
        .collect();

    let volumes = report
        .volume_graphs
        .iter()
        .enumerate()
        .map(|(idx, vg)| VolumeSummaryDto {
            volume_idx: idx,
            root_path: vg.tree.root_path.clone(),
            total_nodes: vg.tree.stats.total_nodes,
            total_files: vg.tree.stats.total_files,
            total_dirs: vg.tree.stats.total_dirs,
            access_denied_dirs: vg.accounting.access_denied_dirs,
            hardlink_saved_bytes: vg.accounting.hardlink_saved_bytes,
            backend_name: vg.accounting.backend_name.clone(),
            conservation: vg.conservation.clone(),
        })
        .collect();

    let bloat = (!report.volume_graphs.is_empty()).then(|| report.bloat_summary.clone());

    OverviewDto {
        scanned_at: report.scanned_at.clone(),
        duration_ms: report.duration_ms,
        revision,
        total_apps: report.apps.len(),
        portable_count,
        git_app_count,
        total_git_repos: report.total_git_repos,
        total_attributed_bytes: report.total_attributed_bytes,
        total_attributed_units: report.total_attributed_units,
        total_non_app_bytes: report.total_non_app_bytes,
        total_non_app_units: report.total_non_app_units,
        total_cleanup_candidate_bytes: report.total_cleanup_candidate_bytes,
        total_bytes: report.total_bytes(),
        total_file_units: report.file_units.len(),
        function_buckets,
        non_app_buckets,
        folder_buckets: folder_groups::build_folder_buckets(report, scope_config, rules),
        top_apps,
        top_non_app_units,
        volume_count: report.volume_graphs.len(),
        volumes,
        bloat,
    }
}

fn build_tree_node_dto(
    graph: &VolumeAttributionGraph,
    volume_idx: usize,
    node_id: NodeId,
    parent_bytes: u64,
) -> DiskTreeNodeDto {
    let Some(node) = graph.tree.node(node_id) else {
        return DiskTreeNodeDto {
            volume_idx,
            node_id,
            parent_node_id: None,
            name: String::new(),
            full_path: String::new(),
            is_dir: false,
            has_children: false,
            size_bytes: 0,
            file_count: 0,
            ratio_of_parent: 0.0,
            badge_text: "未判定".to_string(),
            badge_hex: "#78716c".to_string(),
            jump_app_id: None,
            boundary_hint: None,
            is_access_denied: false,
            is_recycle_bin: false,
        };
    };

    let is_dir = node.is_dir();
    let has_children = is_dir && node.first_child != NO_NODE;
    let name = graph.tree.node_name(node_id).to_string();
    let full_path = graph.tree.full_path(node_id);
    let ratio_of_parent = (node.subtree_size as f32 / parent_bytes.max(1) as f32).clamp(0.0, 1.0);

    let (badge_text, badge_hex, jump_app_id, is_recycle_bin) = match graph.decision_of(node_id) {
        Some(AttributionDecision::Attributed {
            app_id,
            app_name,
            function_category,
            role,
            ..
        }) => {
            let short_app = if app_name.chars().count() > 18 {
                format!("{}…", app_name.chars().take(17).collect::<String>())
            } else {
                app_name.clone()
            };
            (
                format!("{short_app} · {}", role.label()),
                hex_color_string(function_category.accent_hex()),
                Some(app_id.clone()),
                false,
            )
        }
        Some(AttributionDecision::NonApp {
            category,
            associated_app,
            ..
        }) => {
            let text = match associated_app {
                Some(open_app) if !is_dir => {
                    format!("{} · {}", category.short_label(), open_app)
                }
                _ => category.short_label().to_string(),
            };
            (text, hex_color_string(category.accent_hex()), None, false)
        }
        Some(AttributionDecision::AccessDenied { .. }) => (
            "无权限系统保护区".to_string(),
            "#78716c".to_string(),
            None,
            false,
        ),
        Some(AttributionDecision::RecycleBin { .. }) => {
            ("系统回收站".to_string(), "#d97706".to_string(), None, true)
        }
        None => ("未判定".to_string(), "#78716c".to_string(), None, false),
    };

    let boundary_hint = if is_dir && node.parent != NO_NODE {
        match graph.boundary_of(node_id) {
            Some(DirectoryBoundaryKind::MultiAppContainer) => Some("容器".to_string()),
            Some(DirectoryBoundaryKind::SingleAppRoot) => Some("应用根".to_string()),
            _ => None,
        }
    } else {
        None
    };

    DiskTreeNodeDto {
        volume_idx,
        node_id,
        parent_node_id: (node.parent != NO_NODE).then_some(node.parent),
        name,
        full_path,
        is_dir,
        has_children,
        size_bytes: node.subtree_size,
        file_count: node.subtree_files as u64,
        ratio_of_parent,
        badge_text,
        badge_hex,
        jump_app_id,
        boundary_hint,
        is_access_denied: node.is_access_denied(),
        is_recycle_bin,
    }
}

fn pick_candidate_apps(name: &str, path: &str, apps: &[AppRecord]) -> Vec<CandidateAppDto> {
    let tokens: HashSet<String> = tokenize_identifier(&format!("{name} {path}"))
        .into_iter()
        .collect();

    let mut scored: Vec<(usize, u64, &AppRecord)> = apps
        .iter()
        .map(|app| {
            let overlap = app
                .identity_tokens
                .iter()
                .filter(|t| tokens.contains(*t))
                .count();
            (overlap, app.display_bytes(), app)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

    scored
        .into_iter()
        .take(10)
        .map(|(_, _, app)| CandidateAppDto {
            id: app.id.clone(),
            name: app.name.clone(),
            function_short_label: app.function_category.short_label().to_string(),
            accent_hex: hex_color_string(app.function_category.accent_hex()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use tempfile::TempDir;

    use crate::classifier::convergence::converge_volume_tree;
    use crate::fs_tree::{FsTree, node_flags};
    use crate::model::{FileSample, InstallSource, ScanRootKind};
    use crate::prefs::ThemeId;
    use crate::scanner::anchors::AuthorityAnchorSet;
    use crate::scanner::{populate_identity_tokens, recompute_report};

    fn make_service_with_mock_report() -> (TempDir, WinAtlasService) {
        let tmp = TempDir::new().unwrap();
        let svc = WinAtlasService::new(
            Some(tmp.path().join("catalog")),
            Some(tmp.path().join("cache")),
            Some(tmp.path().join("prefs")),
        )
        .unwrap();

        let mut vscode = AppRecord {
            id: "vs-code".to_string(),
            name: "Visual Studio Code".to_string(),
            version: Some("1.96.0".to_string()),
            publisher: Some("Microsoft".to_string()),
            install_source: InstallSource::RegistryUser,
            function_category: FunctionCategory::Development,
            function_overridden: false,
            function_reason: "开发工具".to_string(),
            install_location: Some(r"Z:\Apps\VSCode".to_string()),
            executable_path: Some(r"Z:\Apps\VSCode\Code.exe".to_string()),
            icon_path: None,
            icon_index: 0,
            uninstall_command: None,
            install_date: None,
            estimated_registry_bytes: Some(200_000_000),
            attributed_bytes: 0,
            attributed_file_count: 0,
            attributed_unit_ids: Vec::new(),
            role_bytes: BTreeMap::new(),
            shortcuts: Vec::new(),
            identity_tokens: Vec::new(),
            git_info: None,
        };
        populate_identity_tokens(&mut vscode);

        let unit = FileUnit {
            id: normalize_path_key(r"D:\Downloads\OldSetup.exe"),
            name: "OldSetup.exe".to_string(),
            path: r"D:\Downloads\OldSetup.exe".to_string(),
            is_dir: false,
            root_kind: ScanRootKind::Downloads,
            root_label: "下载目录".to_string(),
            size_bytes: 64 * 1024 * 1024,
            file_count: 1,
            dir_count: 0,
            modified_timestamp: Some(1_760_000_000),
            dominant_extension: Some("exe".to_string()),
            extension_counts: vec![("exe".to_string(), 1)],
            top_files: vec![FileSample {
                relative_path: "OldSetup.exe".to_string(),
                size_bytes: 64 * 1024 * 1024,
                extension: "exe".to_string(),
            }],
            git_info: None,
            pe_product_name: None,
            pe_company_name: None,
            has_executable: true,
            has_cache_or_log_signals: false,
            has_save_data_signals: false,
            has_credential_signals: false,
            has_access_denied: false,
            ownership: FileOwnership::NonApp {
                category: NonAppCategory::InstallersAndImages,
                confidence: 90,
                reason: "安装包".to_string(),
                associated_app: None,
            },
        };

        let mut report = recompute_report(
            vec![vscode],
            vec![unit],
            &[],
            &UserRules::default(),
            vec!["Mock".to_string()],
            12,
        );

        let mut tree = FsTree::new(r"Z:\", 1_760_000_000);
        let root = tree.root_id().unwrap();
        let apps_dir = tree.add_child(root, "Apps", 0, 1_760_000_001, node_flags::IS_DIR);
        let vsc = tree.add_child(apps_dir, "VSCode", 0, 1_760_000_002, node_flags::IS_DIR);
        tree.add_child(vsc, "Code.exe", 12 * 1024 * 1024, 1_760_000_003, 0);
        tree.recompute_aggregates();
        let graph = converge_volume_tree(
            tree,
            &mut report.apps,
            &AuthorityAnchorSet::default(),
            &UserRules::default(),
        );
        report.volume_conservations.push(graph.conservation.clone());
        report.volume_graphs.push(graph);

        svc.inject_report_for_test(report);
        (tmp, svc)
    }

    #[test]
    fn service_queries_tree_navigation_rules_override_and_prefs_work_end_to_end() {
        let (_tmp, svc) = make_service_with_mock_report();

        // 1. Bootstrap & Preferences
        let boot = svc.bootstrap();
        assert_eq!(boot.function_categories.len(), 12);
        assert_eq!(boot.non_app_categories.len(), 11);
        assert!(boot.overview.is_some());
        assert_eq!(boot.preferences.theme, ThemeId::Light);

        let mut new_prefs = boot.preferences.clone();
        new_prefs.theme = ThemeId::Dark;
        new_prefs.ui_zoom = 1.3;
        let saved = svc.save_preferences(new_prefs).unwrap();
        assert_eq!(saved.theme, ThemeId::Dark);
        assert_eq!(saved.ui_zoom, 1.3);

        // 2. Apps / AppFolders / FileUnits / DiskTree / Locate
        let apps = svc.list_apps(&ListAppsReq::default());
        assert_eq!(apps.total_matched, 1);
        assert_eq!(apps.items[0].id, "vs-code");

        let folders = svc.list_app_folders(&ListAppFoldersReq::default());
        assert_eq!(folders.total_folders, 1);
        assert_eq!(folders.total_apps, 1);
        assert_eq!(folders.groups[0].folder_path, r"Z:\Apps");
        assert_eq!(
            boot.overview.as_ref().unwrap().folder_buckets.len(),
            1,
            "总览应包含按文件夹轻量化汇总"
        );

        let units = svc.list_file_units(&ListFileUnitsReq {
            include_deep_hits: Some(true),
            query: Some("code.exe".to_string()),
            ..Default::default()
        });
        assert_eq!(units.deep_hits.len(), 1);
        assert_eq!(units.deep_hits[0].name, "Code.exe");

        let loc = svc.locate_path_in_tree(r"Z:\Apps\VSCode\Code.exe");
        assert!(loc.found);
        assert_eq!(loc.ancestor_ids.len(), 3);

        let root_children = svc
            .get_disk_tree_children(&DiskTreeChildrenReq {
                volume_idx: 0,
                parent_node_id: Some(0),
                limit: Some(50),
            })
            .unwrap();
        assert_eq!(root_children.children.len(), 1);
        assert_eq!(root_children.children[0].name, "Apps");

        // 3. Zero-rescan Rule Override & Inspector
        let refreshed = svc
            .override_app_function("vs-code", FunctionCategory::AiAndAutomation)
            .unwrap();
        assert!(refreshed.overview.is_some());
        let app_detail = svc.inspect_app("vs-code").unwrap();
        assert_eq!(app_detail.function_category, FunctionCategory::AiAndAutomation);
        assert!(app_detail.function_overridden);

        let tree_detail = svc.inspect_tree_node(0, loc.node_id).unwrap();
        assert!(!tree_detail.evidence_chain.is_empty());

        // 4. Git Snapshot Commit
        let commit_res = svc
            .commit_git_snapshot(Some("服务层单测快照".to_string()))
            .unwrap();
        assert!(commit_res.commit.message.contains("服务层单测快照"));
        assert_eq!(commit_res.catalog_state.commits.len(), 1);

        // 5. On-demand App Icon Extraction & Cache
        let icons = svc.get_app_icons(&["vs-code".to_string(), "vs-code".to_string()]);
        assert_eq!(icons.len(), 1);
        assert!(icons.contains_key("vs-code"));
        assert_eq!(icons.get("vs-code").and_then(|v| v.as_deref()), None);
    }

    #[test]
    fn get_app_icons_extracts_svg_and_caches_result() {
        let tmp = TempDir::new().unwrap();
        let app_dir = tmp.path().join("MyIconApp");
        std::fs::create_dir_all(app_dir.join("assets")).unwrap();
        let svg_path = app_dir.join("assets").join("logo.svg");
        std::fs::write(
            &svg_path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6" fill="#1b568e"/></svg>"##,
        )
        .unwrap();

        let svc = WinAtlasService::new(
            Some(tmp.path().join("catalog")),
            Some(tmp.path().join("cache")),
            Some(tmp.path().join("prefs")),
        )
        .unwrap();
        let mut app = AppRecord {
            id: "my-icon-app".to_string(),
            name: "MyIconApp".to_string(),
            version: None,
            publisher: None,
            install_source: InstallSource::Portable,
            function_category: FunctionCategory::Development,
            function_overridden: false,
            function_reason: String::new(),
            install_location: Some(app_dir.to_string_lossy().into_owned()),
            executable_path: None,
            icon_path: None,
            icon_index: 0,
            uninstall_command: None,
            install_date: None,
            estimated_registry_bytes: None,
            attributed_bytes: 0,
            attributed_file_count: 0,
            attributed_unit_ids: Vec::new(),
            role_bytes: BTreeMap::new(),
            shortcuts: Vec::new(),
            identity_tokens: Vec::new(),
            git_info: None,
        };
        populate_identity_tokens(&mut app);
        let report = recompute_report(vec![app], Vec::new(), &[], &UserRules::default(), vec![], 1);
        svc.inject_report_for_test(report);

        let first = svc.get_app_icons(&["my-icon-app".to_string()]);
        let uri = first
            .get("my-icon-app")
            .and_then(|v| v.as_deref())
            .expect("应成功提取目录内 SVG 图标");
        assert!(uri.starts_with("data:image/svg+xml;base64,"));

        // 删除源文件后再次查询，应直接命中进程内图标缓存
        std::fs::remove_file(&svg_path).unwrap();
        let second = svc.get_app_icons(&["my-icon-app".to_string()]);
        assert_eq!(
            second.get("my-icon-app").and_then(|v| v.as_deref()),
            Some(uri)
        );
    }
}
