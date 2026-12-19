//! MCP 进程内扫描会话状态容器：管理清册只读/读写上下文、常驻扫描报告与缓存状态。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Result;

use crate::actions::audit_log::AuditLogStore;
use crate::actions::organize::OrganizePlan;
use crate::actions::recycle_bin::CleanupPlan;
use crate::actions::safety::PathSafetyGuard;
use crate::catalog::git_store::{GitCatalogStore, build_snapshot_from_report, diff_snapshots};
use crate::fs_tree::default_cache_dir;
use crate::model::{
    CatalogSnapshot, GitCommitEntry, ScanReport, ScanScopeConfig, SnapshotDiff, UserRules,
};
use crate::scanner::recompute_report_full;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// MCP 服务进程内常驻会话
#[derive(Debug)]
pub struct McpSession {
    /// 清册数据目录（默认 `%LOCALAPPDATA%\WinAtlas\catalog`，测试可指定临时目录）
    catalog_dir: PathBuf,
    /// 本地全盘索引缓存目录（默认 `%LOCALAPPDATA%\WinAtlas\cache`）
    cache_dir: PathBuf,
    /// 内存中缓存的当前扫描配置
    config: ScanScopeConfig,
    /// 内存中缓存的当前用户规则
    rules: UserRules,
    /// 最近一次完整扫描报告（含全盘归属图与权威锚点，供多次工具调用零重扫复用）
    report: Option<ScanReport>,
    /// 待确认的一次性归档预览计划表（执行后立即消耗防重放）
    organize_plans: HashMap<String, OrganizePlan>,
    /// 待确认的一次性清理预览计划表（执行后立即消耗防重放）
    cleanup_plans: HashMap<String, CleanupPlan>,
}

impl McpSession {
    /// 使用默认数据目录创建只读就绪会话（绝不主动创建目录或修改磁盘文件）
    pub fn new_default() -> Self {
        let base = dirs::data_local_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let catalog_dir = base.join("WinAtlas").join("catalog");
        let cache_dir = default_cache_dir();
        Self::new_with_dirs(catalog_dir, cache_dir)
    }

    /// 使用指定清册与缓存目录创建会话（纯只读加载已有配置，不存在时保持默认且零写入）
    pub fn new_with_dirs(catalog_dir: PathBuf, cache_dir: PathBuf) -> Self {
        let config = load_toml_readonly::<ScanScopeConfig>(&catalog_dir.join("config.toml"))
            .unwrap_or_default();
        let rules =
            load_toml_readonly::<UserRules>(&catalog_dir.join("rules.toml")).unwrap_or_default();
        Self {
            catalog_dir,
            cache_dir,
            config,
            rules,
            report: None,
            organize_plans: HashMap::new(),
            cleanup_plans: HashMap::new(),
        }
    }

    /// 供单元测试与集成测试直接注入模拟扫描报告
    pub fn with_report(mut self, report: ScanReport) -> Self {
        self.report = Some(report);
        self
    }

    pub fn catalog_dir(&self) -> &Path {
        &self.catalog_dir
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    pub fn config(&self) -> &ScanScopeConfig {
        &self.config
    }

    pub fn rules(&self) -> &UserRules {
        &self.rules
    }

    pub fn config_mut(&mut self) -> &mut ScanScopeConfig {
        &mut self.config
    }

    pub fn rules_mut(&mut self) -> &mut UserRules {
        &mut self.rules
    }

    pub fn report(&self) -> Option<&ScanReport> {
        self.report.as_ref()
    }

    pub fn set_report(&mut self, report: ScanReport) {
        self.report = Some(report);
    }

    pub fn take_report(&mut self) -> Option<ScanReport> {
        self.report.take()
    }

    /// 懒打开可写清册仓库（仅在写清册或提交快照时调用，保证只读工具零写入）
    pub fn open_writable_catalog(&self) -> Result<GitCatalogStore> {
        GitCatalogStore::open(self.catalog_dir.clone())
    }

    /// 持久化当前 `UserRules` 到 `rules.toml`，并在内存已有扫描报告时零读盘原地重算归属图
    pub fn persist_rules_and_recompute(&mut self) -> Result<bool> {
        let store = self.open_writable_catalog()?;
        store.save_rules(&self.rules)?;
        if let Some(old_report) = self.report.take() {
            let refreshed = recompute_report_full(old_report, &self.rules);
            self.report = Some(refreshed);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// 持久化当前 `ScanScopeConfig` 到 `config.toml`
    pub fn persist_config(&self) -> Result<()> {
        let store = self.open_writable_catalog()?;
        store.save_config(&self.config)
    }

    /// 构建包含当前扫描应用本体与清册/缓存目录保护的路径安全守卫
    pub fn build_safety_guard(&self) -> PathSafetyGuard {
        PathSafetyGuard::from_context(
            self.report.as_ref(),
            Some(&self.catalog_dir),
            Some(&self.cache_dir),
        )
    }

    /// 返回绑定到当前清册目录的操作审计日志存储
    pub fn audit_log_store(&self) -> AuditLogStore {
        AuditLogStore::new(self.catalog_dir.clone())
    }

    pub fn store_organize_plan(&mut self, plan: OrganizePlan) {
        self.organize_plans.insert(plan.plan_id.clone(), plan);
    }

    pub fn take_organize_plan(&mut self, plan_id: &str) -> Option<OrganizePlan> {
        self.organize_plans.remove(plan_id)
    }

    pub fn get_organize_plan(&self, plan_id: &str) -> Option<&OrganizePlan> {
        self.organize_plans.get(plan_id)
    }

    pub fn store_cleanup_plan(&mut self, plan: CleanupPlan) {
        self.cleanup_plans.insert(plan.plan_id.clone(), plan);
    }

    pub fn take_cleanup_plan(&mut self, plan_id: &str) -> Option<CleanupPlan> {
        self.cleanup_plans.remove(plan_id)
    }

    pub fn get_cleanup_plan(&self, plan_id: &str) -> Option<&CleanupPlan> {
        self.cleanup_plans.get(plan_id)
    }

    /// 从磁盘只读重新加载最新配置与规则（若桌面端有更新）
    pub fn reload_readonly_catalog(&mut self) {
        if let Some(cfg) =
            load_toml_readonly::<ScanScopeConfig>(&self.catalog_dir.join("config.toml"))
        {
            self.config = cfg;
        }
        if let Some(rules) = load_toml_readonly::<UserRules>(&self.catalog_dir.join("rules.toml")) {
            self.rules = rules;
        }
    }

    /// 只读读取最近一次保存的快照文件（绝不创建目录或初始化 Git）
    pub fn load_latest_snapshot_readonly(&self) -> Option<CatalogSnapshot> {
        let text = std::fs::read_to_string(self.catalog_dir.join("snapshot.json")).ok()?;
        serde_json::from_str::<CatalogSnapshot>(&text).ok()
    }

    /// 只读计算当前内存扫描报告与最近一次落盘快照的差异
    pub fn compute_diff_against_latest_readonly(&self, report: &ScanReport) -> SnapshotDiff {
        let Some(prev) = self.load_latest_snapshot_readonly() else {
            return SnapshotDiff::default();
        };
        diff_snapshots(&prev, &build_snapshot_from_report(report))
    }

    /// 只读查询清册 Git 仓库最近提交记录（若目录或 `.git` 不存在则返回空列表，绝不触发 `git init`）
    pub fn list_commits_readonly(&self, limit: usize) -> Vec<GitCommitEntry> {
        if limit == 0 || !self.catalog_dir.join(".git").exists() {
            return Vec::new();
        }
        let mut cmd = Command::new("git");
        cmd.arg("-C").arg(&self.catalog_dir).args([
            "log",
            "--format=%h\x1f%ci\x1f%s",
            "-n",
            &limit.to_string(),
        ]);
        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let Ok(output) = cmd.output() else {
            return Vec::new();
        };
        if !output.status.success() {
            return Vec::new();
        }
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| {
                let mut parts = line.splitn(3, '\x1f');
                let short_hash = parts.next()?.trim().to_string();
                let timestamp = parts.next()?.trim().chars().take(19).collect::<String>();
                let message = parts.next()?.trim().to_string();
                if short_hash.is_empty() {
                    None
                } else {
                    Some(GitCommitEntry {
                        short_hash,
                        timestamp,
                        message,
                    })
                }
            })
            .collect()
    }

    /// 只读判断清册 Git 仓库是否存在未提交变更
    pub fn has_uncommitted_changes_readonly(&self) -> bool {
        if !self.catalog_dir.join(".git").exists() {
            return false;
        }
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(&self.catalog_dir)
            .args(["status", "--porcelain"]);
        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);

        cmd.output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
            .unwrap_or(false)
    }
}

fn load_toml_readonly<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    toml::from_str::<T>(&text).ok()
}
