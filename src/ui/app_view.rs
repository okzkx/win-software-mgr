//! 主工作台视图 WinAtlasApp：协调后台异步扫描、搜索筛选、即时规则重算、Git 快照与五视图切换。

use std::collections::HashSet;
use std::path::PathBuf;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, KeyBinding, Window, actions, div, prelude::*, px,
    rgb,
};

use crate::actions::{launch_executable, reveal_in_explorer};
use crate::catalog::git_store::GitCatalogStore;
use crate::format::{format_bytes, format_count, normalize_path_key};
use crate::fs_tree::{
    FastChannelStatus, LocalDriveInfo, NO_NODE, NodeId, ScanProgressSnapshot, ScanProgressTracker,
    list_local_fixed_drives, probe_fast_channels,
};
use crate::model::{
    FunctionCategory, GitCommitEntry, InstallSource, NonAppCategory, ScanReport, ScanScopeConfig,
    SnapshotDiff, UserRules,
};
use crate::scanner::{recompute_report_full, run_full_scan_with_progress};
use crate::ui::apps_pane::render_apps_pane;
use crate::ui::attribution_bar::render_attribution_bar;
use crate::ui::disk_tree_pane::render_disk_tree_pane;
use crate::ui::files_pane::render_files_pane;
use crate::ui::git_pane::render_git_pane;
use crate::ui::inspector::render_inspector;
use crate::ui::non_app_pane::render_non_app_pane;
use crate::ui::overview_pane::render_overview_pane;
use crate::ui::sidebar::render_sidebar;
use crate::ui::text_input::{TextInput, TextInputEvent};
use crate::ui::{ActiveView, SelectedTarget, color_dot, theme};

actions!(
    winatlas_nav,
    [
        ViewOverview,
        ViewApps,
        ViewNonApp,
        ViewFiles,
        ViewDiskTree,
        ViewGit,
        TriggerRescan,
        QuickSnapshot,
        QuitApp,
    ]
);

pub fn bind_app_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-1", ViewOverview, None),
        KeyBinding::new("ctrl-2", ViewApps, None),
        KeyBinding::new("ctrl-3", ViewNonApp, None),
        KeyBinding::new("ctrl-4", ViewFiles, None),
        KeyBinding::new("ctrl-5", ViewDiskTree, None),
        KeyBinding::new("ctrl-6", ViewGit, None),
        KeyBinding::new("ctrl-r", TriggerRescan, None),
        KeyBinding::new("ctrl-s", QuickSnapshot, None),
        KeyBinding::new("ctrl-q", QuitApp, None),
    ]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppSortMode {
    SizeDesc,
    UnitsDesc,
    NameAsc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileSortMode {
    SizeDesc,
    FilesDesc,
    NameAsc,
    ModifiedDesc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnershipFilter {
    All,
    AttributedOnly,
    NonAppOnly,
    GitReposOnly,
    CleanupCandidatesOnly,
}

pub struct WinAtlasApp {
    focus_handle: FocusHandle,
    store: GitCatalogStore,
    pub report: Option<ScanReport>,
    is_scanning: bool,
    active_view: ActiveView,
    selected_function: Option<FunctionCategory>,
    selected_non_app: Option<NonAppCategory>,
    source_filter: Option<InstallSource>,
    ownership_filter: OwnershipFilter,
    app_sort: AppSortMode,
    file_sort: FileSortMode,
    selected_target: Option<SelectedTarget>,
    show_inspector: bool,
    scope_config: ScanScopeConfig,
    rules: UserRules,
    commits: Vec<GitCommitEntry>,
    snapshot_diff: SnapshotDiff,
    has_uncommitted_catalog: bool,
    status_notice: String,
    search_query: String,
    search_input: Entity<TextInput>,
    snapshot_note_input: Entity<TextInput>,
    custom_dir_input: Entity<TextInput>,
    selected_volume_idx: usize,
    expanded_tree_nodes: HashSet<(usize, NodeId)>,
    available_drives: Vec<LocalDriveInfo>,
    fast_channel_status: FastChannelStatus,
    scan_progress: Option<ScanProgressSnapshot>,
}

impl WinAtlasApp {
    pub fn new(initial_view: ActiveView, cx: &mut Context<Self>) -> Self {
        let store = GitCatalogStore::open_default().unwrap_or_else(|_| {
            GitCatalogStore::open(PathBuf::from("./data/catalog"))
                .expect("无法初始化本地清册目录")
        });
        let scope_config = store.load_config();
        let rules = store.load_rules();
        let commits = store.list_commits(20);
        let has_uncommitted_catalog = store.has_uncommitted_changes();

        let search_input =
            cx.new(|cx| TextInput::new("搜索应用、单个文件名（如 .pak/.exe）、路径或扩展名...", cx));
        let snapshot_note_input =
            cx.new(|cx| TextInput::new("可选：输入本次 Git 快照备注（如：清理旧安装包后）", cx));
        let custom_dir_input =
            cx.new(|cx| TextInput::new("输入要纳入扫描的目录路径（如 D:\\Tools）后按回车", cx));

        cx.subscribe(&search_input, |this, _, event: &TextInputEvent, cx| {
            match event {
                TextInputEvent::Changed(text) | TextInputEvent::Submitted(text) => {
                    this.search_query = text.clone();
                    cx.notify();
                }
            }
        })
        .detach();

        cx.subscribe(
            &snapshot_note_input,
            |this, _, event: &TextInputEvent, cx| {
                if matches!(event, TextInputEvent::Submitted(_)) {
                    this.commit_git_snapshot(cx);
                }
            },
        )
        .detach();

        cx.subscribe(&custom_dir_input, |this, _, event: &TextInputEvent, cx| {
            if matches!(event, TextInputEvent::Submitted(_)) {
                this.add_custom_directory_from_input(cx);
            }
        })
        .detach();

        let available_drives = list_local_fixed_drives();
        let fast_channel_status =
            probe_fast_channels(available_drives.first().map(|d| d.root_path.as_str()));

        let mut app = Self {
            focus_handle: cx.focus_handle(),
            store,
            report: None,
            is_scanning: false,
            active_view: initial_view,
            selected_function: None,
            selected_non_app: None,
            source_filter: None,
            ownership_filter: OwnershipFilter::All,
            app_sort: AppSortMode::SizeDesc,
            file_sort: FileSortMode::SizeDesc,
            selected_target: None,
            show_inspector: true,
            scope_config,
            rules,
            commits,
            snapshot_diff: SnapshotDiff::default(),
            has_uncommitted_catalog,
            status_notice: "正在自动扫描本机已安装应用与磁盘归属...".to_string(),
            search_query: String::new(),
            search_input,
            snapshot_note_input,
            custom_dir_input,
            selected_volume_idx: 0,
            expanded_tree_nodes: HashSet::new(),
            available_drives,
            fast_channel_status,
            scan_progress: None,
        };

        app.start_scan(cx);
        app
    }

    /// 后台线程执行完整扫描，不阻塞 GPUI 主渲染循环
    pub fn start_scan(&mut self, cx: &mut Context<Self>) {
        if self.is_scanning {
            return;
        }
        self.is_scanning = true;
        let tracker = std::sync::Arc::new(ScanProgressTracker::new(None));
        self.scan_progress = Some(tracker.snapshot());
        self.status_notice = "阶段 1/3：正在采集 Windows 注册表、商店、游戏平台与便携应用锚点..."
            .to_string();
        cx.notify();

        let config = self.scope_config.clone();
        let rules = self.rules.clone();

        // 从主线程拉起标准优先级 OS 线程执行扫描与 Rayon 并行遍历，避免 GPUI background_executor 的
        // Windows EcoQoS 低优先级被 Rayon 线程池继承导致扫描变慢 3 倍以上
        let result_slot = std::sync::Arc::new(std::sync::Mutex::new(None));
        let worker_slot = std::sync::Arc::clone(&result_slot);
        let worker_tracker = std::sync::Arc::clone(&tracker);
        std::thread::Builder::new()
            .name("winatlas-scanner".to_string())
            .spawn(move || {
                let report = run_full_scan_with_progress(&config, &rules, Some(&worker_tracker));
                if let Ok(mut guard) = worker_slot.lock() {
                    *guard = Some(report);
                }
            })
            .ok();

        cx.spawn(async move |this, cx| {
            let report = loop {
                if let Ok(mut guard) = result_slot.lock()
                    && let Some(rep) = guard.take()
                {
                    break rep;
                }
                let snap = tracker.snapshot();
                let _ = this.update(cx, |this, cx| {
                    if this.scan_progress.as_ref() != Some(&snap) {
                        let target_suffix = if snap.current_target.is_empty() {
                            String::new()
                        } else {
                            format!(" · {}", snap.current_target)
                        };
                        this.status_notice = if snap.scanned_files > 0 || snap.scanned_dirs > 0 {
                            format!(
                                "{}{} ｜ 已扫 {} 文件 / {} 目录（{}）",
                                snap.stage.label(),
                                target_suffix,
                                format_count(snap.scanned_files),
                                format_count(snap.scanned_dirs),
                                format_bytes(snap.scanned_bytes)
                            )
                        } else {
                            format!("{}{}", snap.stage.label(), target_suffix)
                        };
                        this.scan_progress = Some(snap);
                        cx.notify();
                    }
                });
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(80))
                    .await;
            };

            let _ = this.update(cx, |this, cx| {
                this.snapshot_diff = this.store.compute_diff_against_latest(&report);
                // 默认展开每个已扫盘符的根节点，确保目录树视图打开即见顶层结构
                for vol_idx in 0..report.volume_graphs.len() {
                    this.expanded_tree_nodes.insert((vol_idx, 0));
                }
                if this.selected_volume_idx >= report.volume_graphs.len() {
                    this.selected_volume_idx = 0;
                }
                // 默认选中第一条有效对象，方便首屏右侧检视器直接呈现真实细节
                if this.selected_target.is_none() {
                    if this.active_view == ActiveView::DiskTree {
                        if !report.volume_graphs.is_empty() {
                            this.selected_target = Some(SelectedTarget::TreeNode {
                                volume_idx: this.selected_volume_idx,
                                node_id: 0,
                            });
                        }
                    } else if this.active_view == ActiveView::NonAppFiles {
                        if let Some(first_non_app) =
                            report.file_units.iter().find(|u| !u.is_attributed())
                        {
                            this.selected_target =
                                Some(SelectedTarget::FileUnit(first_non_app.id.clone()));
                        }
                    } else if this.active_view == ActiveView::AllFileUnits {
                        if let Some(first_unit) = report.file_units.first() {
                            this.selected_target =
                                Some(SelectedTarget::FileUnit(first_unit.id.clone()));
                        }
                    } else if let Some(first_app) = report.apps.first() {
                        this.selected_target = Some(SelectedTarget::App(first_app.id.clone()));
                    }
                }
                this.status_notice = format!(
                    "扫描完成（{} ms）：{} 个应用 · {} 个文件单元 · 共 {}",
                    report.duration_ms,
                    report.apps.len(),
                    report.file_units.len(),
                    format_bytes(report.total_bytes())
                );
                this.report = Some(report);
                this.is_scanning = false;
                this.scan_progress = None;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_view(&mut self, view: ActiveView, cx: &mut Context<Self>) {
        self.active_view = view;
        cx.notify();
    }

    pub fn jump_to_function(&mut self, cat: Option<FunctionCategory>, cx: &mut Context<Self>) {
        self.active_view = ActiveView::AppsByFunction;
        self.selected_function = cat;
        cx.notify();
    }

    pub fn jump_to_non_app(&mut self, cat: Option<NonAppCategory>, cx: &mut Context<Self>) {
        self.active_view = ActiveView::NonAppFiles;
        self.selected_non_app = cat;
        cx.notify();
    }

    pub fn set_source_filter(&mut self, src: Option<InstallSource>, cx: &mut Context<Self>) {
        self.source_filter = src;
        cx.notify();
    }

    pub fn set_ownership_filter(&mut self, filter: OwnershipFilter, cx: &mut Context<Self>) {
        self.ownership_filter = filter;
        cx.notify();
    }

    pub fn set_app_sort(&mut self, sort: AppSortMode, cx: &mut Context<Self>) {
        self.app_sort = sort;
        cx.notify();
    }

    pub fn set_file_sort(&mut self, sort: FileSortMode, cx: &mut Context<Self>) {
        self.file_sort = sort;
        cx.notify();
    }

    pub fn select_target(&mut self, target: SelectedTarget, cx: &mut Context<Self>) {
        self.selected_target = Some(target);
        self.show_inspector = true;
        cx.notify();
    }

    pub fn select_volume_tab(&mut self, volume_idx: usize, cx: &mut Context<Self>) {
        self.selected_volume_idx = volume_idx;
        self.expanded_tree_nodes.insert((volume_idx, 0));
        self.selected_target = Some(SelectedTarget::TreeNode {
            volume_idx,
            node_id: 0,
        });
        cx.notify();
    }

    pub fn toggle_tree_node_expand(
        &mut self,
        volume_idx: usize,
        node_id: NodeId,
        cx: &mut Context<Self>,
    ) {
        let key = (volume_idx, node_id);
        if !self.expanded_tree_nodes.remove(&key) {
            self.expanded_tree_nodes.insert(key);
        }
        cx.notify();
    }

    pub fn jump_to_app_by_id(&mut self, app_id: &str, cx: &mut Context<Self>) {
        self.active_view = ActiveView::AppsByFunction;
        self.selected_function = None;
        self.source_filter = None;
        self.selected_target = Some(SelectedTarget::App(app_id.to_string()));
        self.show_inspector = true;
        cx.notify();
    }

    /// 双向跳转：从应用详情或任意路径定位到全盘归属目录树并沿父链展开全部祖先节点
    pub fn locate_path_in_disk_tree(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(report) = self.report.as_ref() else {
            return;
        };
        for (vol_idx, vg) in report.volume_graphs.iter().enumerate() {
            if let Some(node_id) = vg.tree.find_node_by_path(path) {
                let mut cur = node_id;
                while cur != NO_NODE {
                    if let Some(n) = vg.tree.node(cur) {
                        if n.is_dir() && cur != node_id {
                            self.expanded_tree_nodes.insert((vol_idx, cur));
                        }
                        cur = n.parent;
                    } else {
                        break;
                    }
                }
                self.expanded_tree_nodes.insert((vol_idx, 0));
                self.selected_volume_idx = vol_idx;
                self.active_view = ActiveView::DiskTree;
                self.selected_target = Some(SelectedTarget::TreeNode { volume_idx: vol_idx, node_id });
                self.show_inspector = true;
                self.status_notice = format!("已在目录树中定位：{path}");
                cx.notify();
                return;
            }
        }
        let drive_hint = path.get(..3).unwrap_or("对应盘符");
        self.status_notice = format!(
            "路径 {path} 所在盘符（{drive_hint}）尚未开启全盘索引，请先在「全盘归属目录树」或「Git 快照与范围」中勾选该盘符"
        );
        cx.notify();
    }

    /// 勾选或取消某个本地盘符的全盘索引，保存 config.toml 并按需触发扫描
    pub fn toggle_full_scan_drive(
        &mut self,
        drive_root: &str,
        rescan_immediately: bool,
        cx: &mut Context<Self>,
    ) {
        let target_norm = normalize_path_key(drive_root);
        let existing_pos = self
            .scope_config
            .full_scan_drives
            .iter()
            .position(|d| normalize_path_key(d) == target_norm);

        if let Some(pos) = existing_pos {
            self.scope_config.full_scan_drives.remove(pos);
            self.status_notice = format!("已取消全盘索引盘符 {drive_root}");
        } else {
            self.scope_config
                .full_scan_drives
                .push(drive_root.to_string());
            self.status_notice = format!("已启用全盘索引盘符 {drive_root} 并写入配置");
        }
        let _ = self.store.save_config(&self.scope_config);
        self.has_uncommitted_catalog = self.store.has_uncommitted_changes();
        cx.notify();
        if rescan_immediately {
            self.start_scan(cx);
        }
    }

    pub fn toggle_index_cache(&mut self, cx: &mut Context<Self>) {
        self.scope_config.enable_index_cache = !self.scope_config.enable_index_cache;
        let _ = self.store.save_config(&self.scope_config);
        self.has_uncommitted_catalog = self.store.has_uncommitted_changes();
        self.status_notice = if self.scope_config.enable_index_cache {
            "已启用本地增量索引缓存并写入 config.toml".to_string()
        } else {
            "已关闭本地增量索引缓存，下次扫描将全量重建树".to_string()
        };
        cx.notify();
    }

    pub fn toggle_fast_channel(&mut self, cx: &mut Context<Self>) {
        self.scope_config.prefer_fast_channel = !self.scope_config.prefer_fast_channel;
        let _ = self.store.save_config(&self.scope_config);
        self.has_uncommitted_catalog = self.store.has_uncommitted_changes();
        self.status_notice = if self.scope_config.prefer_fast_channel {
            "已开启优先尝试极速只读通道（不可用时自动无感回退）".to_string()
        } else {
            "已切换为仅使用免管理员并发扫描通道".to_string()
        };
        cx.notify();
    }

    /// 将目录树中的某个文件夹标为/取消「多应用容器目录」，写入 rules.toml 并即时重算归属图
    pub fn toggle_container_directory(&mut self, path: &str, cx: &mut Context<Self>) {
        let key = normalize_path_key(path);
        if let Some(pos) = self
            .rules
            .container_directories
            .iter()
            .position(|p| normalize_path_key(p) == key)
        {
            self.rules.container_directories.remove(pos);
            self.persist_rules_and_recompute(
                format!("已取消容器目录标记：{path}"),
                cx,
            );
        } else {
            self.rules.container_directories.push(key);
            self.persist_rules_and_recompute(
                format!("已标为「多应用容器目录」并刷新子树边界：{path}"),
                cx,
            );
        }
    }

    /// 修改应用功能分类并立即重算当前报告 + 写入 rules.toml
    pub fn override_app_function(
        &mut self,
        app_id: &str,
        category: FunctionCategory,
        cx: &mut Context<Self>,
    ) {
        self.rules
            .app_function_overrides
            .insert(app_id.to_string(), category);
        self.persist_rules_and_recompute(
            format!("已调整功能分类为「{}」并写入本地规则", category.label()),
            cx,
        );
    }

    pub fn clear_app_function_override(&mut self, app_id: &str, cx: &mut Context<Self>) {
        self.rules.app_function_overrides.remove(app_id);
        self.persist_rules_and_recompute("已恢复该应用的自动功能分类".to_string(), cx);
    }

    pub fn override_path_non_app(
        &mut self,
        path: &str,
        category: NonAppCategory,
        cx: &mut Context<Self>,
    ) {
        let key = normalize_path_key(path);
        self.rules.path_app_overrides.remove(&key);
        self.rules.path_non_app_overrides.insert(key, category);
        self.persist_rules_and_recompute(
            format!("已将该路径归入非应用分类「{}」", category.label()),
            cx,
        );
    }

    pub fn override_path_app(&mut self, path: &str, app_id: &str, cx: &mut Context<Self>) {
        let key = normalize_path_key(path);
        self.rules.path_non_app_overrides.remove(&key);
        self.rules
            .path_app_overrides
            .insert(key, app_id.to_string());
        let app_name = self
            .report
            .as_ref()
            .and_then(|r| r.app_by_id(app_id))
            .map(|a| a.name.clone())
            .unwrap_or_else(|| app_id.to_string());
        self.persist_rules_and_recompute(format!("已手动归属到应用「{app_name}」"), cx);
    }

    pub fn clear_path_override(&mut self, path: &str, cx: &mut Context<Self>) {
        let key = normalize_path_key(path);
        self.rules.path_app_overrides.remove(&key);
        self.rules.path_non_app_overrides.remove(&key);
        self.persist_rules_and_recompute("已恢复该路径的自动归属判定".to_string(), cx);
    }

    fn persist_rules_and_recompute(&mut self, ok_msg: String, cx: &mut Context<Self>) {
        if let Err(err) = self.store.save_rules(&self.rules) {
            self.status_notice = format!("保存规则失败：{err}");
            cx.notify();
            return;
        }
        self.has_uncommitted_catalog = self.store.has_uncommitted_changes();
        if let Some(old) = self.report.take() {
            let new_report = recompute_report_full(old, &self.rules);
            self.snapshot_diff = self.store.compute_diff_against_latest(&new_report);
            self.report = Some(new_report);
        }
        self.status_notice = ok_msg;
        cx.notify();
    }

    pub fn commit_git_snapshot(&mut self, cx: &mut Context<Self>) {
        let Some(report) = self.report.as_ref() else {
            self.status_notice = "请等待扫描完成后再保存 Git 快照".to_string();
            cx.notify();
            return;
        };
        let note = self.snapshot_note_input.read(cx).text().to_string();
        match self.store.save_snapshot_and_commit(
            report,
            &self.rules,
            &self.scope_config,
            if note.trim().is_empty() {
                None
            } else {
                Some(note.as_str())
            },
        ) {
            Ok(commit) => {
                self.commits = self.store.list_commits(20);
                self.has_uncommitted_catalog = self.store.has_uncommitted_changes();
                self.snapshot_diff = self.store.compute_diff_against_latest(report);
                self.snapshot_note_input
                    .update(cx, |input, cx| input.clear(cx));
                self.status_notice =
                    format!("已保存并提交 Git 快照 [{}] {}", commit.short_hash, commit.message);
            }
            Err(err) => {
                self.status_notice = format!("保存 Git 快照失败：{err}");
            }
        }
        cx.notify();
    }

    pub fn export_markdown_report(&mut self, cx: &mut Context<Self>) {
        let Some(report) = self.report.as_ref() else {
            self.status_notice = "暂无扫描结果可导出".to_string();
            cx.notify();
            return;
        };
        match self.store.export_markdown_report(report) {
            Ok(path) => {
                self.status_notice = format!("已导出 Markdown 清单：{}", path.display());
                let _ = reveal_in_explorer(&path.to_string_lossy());
            }
            Err(err) => {
                self.status_notice = format!("导出 Markdown 失败：{err}");
            }
        }
        cx.notify();
    }

    pub fn open_catalog_folder(&mut self, cx: &mut Context<Self>) {
        let dir = self.store.root_dir().to_string_lossy().to_string();
        self.reveal_path(&dir, cx);
    }

    pub fn toggle_scope_flag(&mut self, idx: usize, cx: &mut Context<Self>) {
        match idx {
            0 => self.scope_config.scan_program_files = !self.scope_config.scan_program_files,
            1 => self.scope_config.scan_app_data = !self.scope_config.scan_app_data,
            2 => self.scope_config.scan_program_data = !self.scope_config.scan_program_data,
            3 => {
                self.scope_config.scan_downloads_and_desktop =
                    !self.scope_config.scan_downloads_and_desktop
            }
            4 => self.scope_config.scan_start_menu = !self.scope_config.scan_start_menu,
            5 => self.scope_config.scan_user_dot_dirs = !self.scope_config.scan_user_dot_dirs,
            _ => return,
        }
        let _ = self.store.save_config(&self.scope_config);
        self.has_uncommitted_catalog = self.store.has_uncommitted_changes();
        self.status_notice = "扫描范围已更新，点击“按当前配置重新扫描”生效".to_string();
        cx.notify();
    }

    pub fn add_custom_directory_from_input(&mut self, cx: &mut Context<Self>) {
        let raw = self.custom_dir_input.read(cx).text().trim().to_string();
        if raw.is_empty() {
            return;
        }
        let path = PathBuf::from(&raw);
        if !path.is_dir() {
            self.status_notice = format!("目录不存在或无法访问：{raw}");
            cx.notify();
            return;
        }
        let norm = normalize_path_key(&raw);
        if !self
            .scope_config
            .custom_directories
            .iter()
            .any(|p| normalize_path_key(p) == norm)
        {
            self.scope_config.custom_directories.push(raw.clone());
            let _ = self.store.save_config(&self.scope_config);
            self.has_uncommitted_catalog = self.store.has_uncommitted_changes();
            self.custom_dir_input.update(cx, |i, cx| i.clear(cx));
            self.status_notice = format!("已添加自定义扫描目录：{raw}，正在重新扫描...");
            self.start_scan(cx);
        } else {
            self.status_notice = "该目录已在自定义扫描列表中".to_string();
            cx.notify();
        }
    }

    pub fn remove_custom_directory(&mut self, target: &str, cx: &mut Context<Self>) {
        let key = normalize_path_key(target);
        self.scope_config
            .custom_directories
            .retain(|p| normalize_path_key(p) != key);
        let _ = self.store.save_config(&self.scope_config);
        self.has_uncommitted_catalog = self.store.has_uncommitted_changes();
        self.status_notice = format!("已移除自定义扫描目录：{target}");
        cx.notify();
    }

    pub fn reveal_path(&mut self, path: &str, cx: &mut Context<Self>) {
        if let Err(err) = reveal_in_explorer(path) {
            self.status_notice = format!("无法打开路径：{err}");
            cx.notify();
        }
    }

    pub fn launch_app_exe(&mut self, exe_path: &str, cx: &mut Context<Self>) {
        match launch_executable(exe_path) {
            Ok(()) => self.status_notice = format!("已启动：{exe_path}"),
            Err(err) => self.status_notice = format!("启动失败：{err}"),
        }
        cx.notify();
    }
}

impl Focusable for WinAtlasApp {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for WinAtlasApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let catalog_dir = self.store.root_dir().to_string_lossy().to_string();
        let git_available = self.store.git_available();
        let has_query = !self.search_query.trim().is_empty();

        let topbar = div()
            .w_full()
            .h(px(50.0))
            .px(px(16.0))
            .bg(rgb(theme::BG_TOPBAR))
            .border_b_1()
            .border_color(rgb(theme::BORDER_SUBTLE))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(14.0))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .child(
                        div()
                            .w(px(26.0))
                            .h(px(26.0))
                            .rounded(px(6.0))
                            .bg(rgb(theme::ACCENT_COBALT))
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_family(theme::FONT_MONO)
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(theme::TEXT_ON_PRIMARY))
                            .child("W"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(theme::TEXT_PRIMARY))
                                    .child("WinAtlas · 视界清册"),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(rgb(theme::TEXT_MUTED))
                                    .child("Windows 应用与文件归属管理"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .max_w(px(460.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().flex_1().child(self.search_input.clone()))
                    .when(has_query, |el| {
                        el.child(
                            div()
                                .id("btn-clear-search")
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(5.0))
                                .bg(rgb(theme::BG_CARD))
                                .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                                .cursor_pointer()
                                .text_size(px(11.5))
                                .text_color(rgb(theme::TEXT_SECONDARY))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.search_input.update(cx, |i, cx| i.clear(cx));
                                }))
                                .child("清空"),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("top-btn-rescan")
                            .px(px(11.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(rgb(theme::BG_CARD))
                            .border_1()
                            .border_color(rgb(theme::BORDER_STRONG))
                            .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .text_color(rgb(theme::TEXT_PRIMARY))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.start_scan(cx);
                            }))
                            .child(if self.is_scanning {
                                "扫描中..."
                            } else {
                                "重新扫描"
                            }),
                    )
                    .child(
                        div()
                            .id("top-btn-snapshot")
                            .px(px(11.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(rgb(theme::ACCENT_COBALT))
                            .hover(|s| s.opacity(0.9))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(theme::TEXT_ON_PRIMARY))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.commit_git_snapshot(cx);
                            }))
                            .child("Git 快照"),
                    )
                    .child(
                        div()
                            .id("top-btn-toggle-inspector")
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(if self.show_inspector {
                                rgb(theme::BG_CARD_ACTIVE)
                            } else {
                                rgb(theme::BG_CARD)
                            })
                            .border_1()
                            .border_color(rgb(theme::BORDER_SUBTLE))
                            .hover(|s| s.bg(rgb(theme::BG_CARD_HOVER)))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(rgb(theme::TEXT_SECONDARY))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_inspector = !this.show_inspector;
                                cx.notify();
                            }))
                            .child(if self.show_inspector {
                                "隐藏检视"
                            } else {
                                "显示检视"
                            }),
                    ),
            );

        let attribution_bar = render_attribution_bar(
            self.report.as_ref(),
            self.is_scanning,
            self.scan_progress.as_ref(),
            cx,
        );

        let sidebar = render_sidebar(
            self.active_view,
            self.selected_function,
            self.selected_non_app,
            self.report.as_ref(),
            self.commits.len(),
            cx,
        );

        let center_pane = if self.active_view == ActiveView::GitAndScope {
            render_git_pane(
                &catalog_dir,
                git_available,
                self.has_uncommitted_catalog,
                &self.commits,
                &self.snapshot_diff,
                &self.scope_config,
                &self.rules,
                &self.available_drives,
                &self.fast_channel_status,
                &self.snapshot_note_input,
                &self.custom_dir_input,
                cx,
            )
        } else if let Some(report) = self.report.as_ref() {
            match self.active_view {
                ActiveView::Overview => render_overview_pane(report, cx),
                ActiveView::AppsByFunction => render_apps_pane(
                    report,
                    self.selected_function,
                    self.source_filter,
                    self.app_sort,
                    &self.search_query,
                    self.selected_target.as_ref(),
                    cx,
                ),
                ActiveView::NonAppFiles => render_non_app_pane(
                    report,
                    self.selected_non_app,
                    self.file_sort,
                    &self.search_query,
                    self.selected_target.as_ref(),
                    cx,
                ),
                ActiveView::AllFileUnits => render_files_pane(
                    report,
                    self.ownership_filter,
                    self.file_sort,
                    &self.search_query,
                    self.selected_target.as_ref(),
                    cx,
                ),
                ActiveView::DiskTree => render_disk_tree_pane(
                    &report.volume_graphs,
                    &self.available_drives,
                    self.selected_volume_idx,
                    &self.expanded_tree_nodes,
                    &self.search_query,
                    self.selected_target.as_ref(),
                    cx,
                ),
                ActiveView::GitAndScope => unreachable!(),
            }
        } else {
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::TEXT_PRIMARY))
                        .child("正在盘点本机应用与文件归属..."),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(rgb(theme::TEXT_SECONDARY))
                        .child("正在并行读取注册表、快捷方式、PE 元数据、便携程序与磁盘空间分布"),
                )
                .into_any_element()
        };

        let inspector_el = if self.show_inspector && self.active_view != ActiveView::GitAndScope {
            Some(render_inspector(
                self.report.as_ref(),
                self.selected_target.as_ref(),
                &self.rules,
                cx,
            ))
        } else {
            None
        };

        let status_bar = div()
            .w_full()
            .h(px(28.0))
            .px(px(14.0))
            .bg(rgb(theme::BG_TOPBAR))
            .border_t_1()
            .border_color(rgb(theme::BORDER_SUBTLE))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .min_w_0()
                    .child(color_dot(
                        if self.is_scanning {
                            theme::ACCENT_AMBER
                        } else {
                            theme::ACCENT_EMERALD
                        },
                        6.5,
                    ))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(theme::TEXT_SECONDARY))
                            .truncate()
                            .child(self.status_notice.clone()),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .font_family(theme::FONT_MONO)
                    .text_size(px(10.5))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child(format!(
                        "Git 快照: {} 条{} · 快捷键 Ctrl+1~6 切视图 / Ctrl+R 重扫 / Ctrl+S 快照",
                        self.commits.len(),
                        if self.has_uncommitted_catalog {
                            " (待提交)"
                        } else {
                            ""
                        }
                    )),
            );

        div()
            .size_full()
            .bg(rgb(theme::BG_CANVAS))
            .font_family(theme::FONT_UI)
            .text_color(rgb(theme::TEXT_PRIMARY))
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &ViewOverview, _, cx| {
                this.set_view(ActiveView::Overview, cx);
            }))
            .on_action(cx.listener(|this, _: &ViewApps, _, cx| {
                this.jump_to_function(None, cx);
            }))
            .on_action(cx.listener(|this, _: &ViewNonApp, _, cx| {
                this.jump_to_non_app(None, cx);
            }))
            .on_action(cx.listener(|this, _: &ViewFiles, _, cx| {
                this.set_view(ActiveView::AllFileUnits, cx);
            }))
            .on_action(cx.listener(|this, _: &ViewDiskTree, _, cx| {
                this.set_view(ActiveView::DiskTree, cx);
            }))
            .on_action(cx.listener(|this, _: &ViewGit, _, cx| {
                this.set_view(ActiveView::GitAndScope, cx);
            }))
            .on_action(cx.listener(|this, _: &TriggerRescan, _, cx| {
                this.start_scan(cx);
            }))
            .on_action(cx.listener(|this, _: &QuickSnapshot, _, cx| {
                this.commit_git_snapshot(cx);
            }))
            .on_action(|_: &QuitApp, _, cx| {
                cx.quit();
            })
            .flex()
            .flex_col()
            .child(topbar)
            .child(attribution_bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .child(sidebar)
                    .child(div().flex_1().min_w_0().h_full().child(center_pane))
                    .children(inspector_el),
            )
            .child(status_bar)
    }
}
