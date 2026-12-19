//! 本地 Git 资产清册存储：用独立 Git 仓库保存扫描范围、用户分类规则与历史软件快照，支持提交历史与差异对比。

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::Local;

use crate::format::{format_bytes, normalize_path_key};
use crate::model::{
    CatalogSnapshot, FileOwnership, GitCommitEntry, NonAppCategory, ScanReport, ScanScopeConfig,
    SnapshotAppEntry, SnapshotDiff, SnapshotUnitEntry, UserRules,
};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 应用内置的独立 Git 目录管理器（不触碰用户代码仓库）
#[derive(Debug, Clone)]
pub struct GitCatalogStore {
    root_dir: PathBuf,
    git_available: bool,
}

impl GitCatalogStore {
    /// 打开默认本地数据目录（%LOCALAPPDATA%\WinAtlas\catalog）
    pub fn open_default() -> Result<Self> {
        let base = dirs::data_local_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        Self::open(base.join("WinAtlas").join("catalog"))
    }

    /// 打开或初始化指定目录作为 Git 资产清册仓库
    pub fn open(root_dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&root_dir)
            .with_context(|| format!("无法创建清册目录: {}", root_dir.display()))?;

        let git_available = is_git_installed();
        let store = Self {
            root_dir,
            git_available,
        };
        if store.git_available {
            store.ensure_git_repo_initialized()?;
        }
        Ok(store)
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn git_available(&self) -> bool {
        self.git_available
    }

    fn config_path(&self) -> PathBuf {
        self.root_dir.join("config.toml")
    }

    fn rules_path(&self) -> PathBuf {
        self.root_dir.join("rules.toml")
    }

    fn snapshot_path(&self) -> PathBuf {
        self.root_dir.join("snapshot.json")
    }

    fn git_command(&self) -> Command {
        let mut cmd = Command::new("git");
        cmd.arg("-C").arg(&self.root_dir);
        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }

    fn ensure_git_repo_initialized(&self) -> Result<()> {
        if !self.root_dir.join(".git").exists() {
            let output = self
                .git_command()
                .args(["init", "-b", "main"])
                .output()
                .context("执行 git init 失败")?;
            if !output.status.success() {
                // 兼容旧版 Git 不支持 -b 参数的情况
                let fallback = self.git_command().arg("init").output()?;
                if !fallback.status.success() {
                    bail!(
                        "初始化清册 Git 仓库失败: {}",
                        String::from_utf8_lossy(&fallback.stderr)
                    );
                }
            }
            let _ = self
                .git_command()
                .args(["config", "user.name", "WinAtlas"])
                .output();
            let _ = self
                .git_command()
                .args(["config", "user.email", "winatlas@local"])
                .output();
            let _ = self
                .git_command()
                .args(["config", "core.quotepath", "false"])
                .output();
            let _ = self
                .git_command()
                .args(["config", "i18n.commitencoding", "utf-8"])
                .output();
        }
        Ok(())
    }

    pub fn load_config(&self) -> ScanScopeConfig {
        std::fs::read_to_string(self.config_path())
            .ok()
            .and_then(|text| toml::from_str::<ScanScopeConfig>(&text).ok())
            .unwrap_or_default()
    }

    pub fn save_config(&self, config: &ScanScopeConfig) -> Result<()> {
        let text = toml::to_string_pretty(config).context("序列化扫描配置失败")?;
        atomic_write_bytes(&self.config_path(), text.as_bytes()).context("原子写入 config.toml 失败")
    }

    pub fn load_rules(&self) -> UserRules {
        std::fs::read_to_string(self.rules_path())
            .ok()
            .and_then(|text| toml::from_str::<UserRules>(&text).ok())
            .unwrap_or_default()
    }

    pub fn save_rules(&self, rules: &UserRules) -> Result<()> {
        let text = toml::to_string_pretty(rules).context("序列化用户规则失败")?;
        atomic_write_bytes(&self.rules_path(), text.as_bytes()).context("原子写入 rules.toml 失败")
    }

    pub fn load_latest_snapshot(&self) -> Option<CatalogSnapshot> {
        let text = std::fs::read_to_string(self.snapshot_path()).ok()?;
        serde_json::from_str::<CatalogSnapshot>(&text).ok()
    }

    pub fn has_uncommitted_changes(&self) -> bool {
        if !self.git_available {
            return false;
        }
        self.git_command()
            .args(["status", "--porcelain"])
            .output()
            .ok()
            .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
            .unwrap_or(false)
    }

    /// 列出最近的 Git 快照提交历史
    pub fn list_commits(&self, limit: usize) -> Vec<GitCommitEntry> {
        if !self.git_available {
            return Vec::new();
        }
        let output = match self
            .git_command()
            .args([
                "log",
                "--format=%h\x1f%ci\x1f%s",
                "-n",
                &limit.to_string(),
            ])
            .output()
        {
            Ok(out) if out.status.success() => out,
            _ => return Vec::new(),
        };

        let text = String::from_utf8_lossy(&output.stdout);
        text.lines()
            .filter_map(|line| {
                let mut parts = line.splitn(3, '\x1f');
                let short_hash = parts.next()?.trim().to_string();
                let timestamp = parts
                    .next()?
                    .trim()
                    .chars()
                    .take(19)
                    .collect::<String>();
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

    /// 将当前扫描结果、规则与配置保存并生成一次带中文说明的 Git 快照提交
    pub fn save_snapshot_and_commit(
        &self,
        report: &ScanReport,
        rules: &UserRules,
        config: &ScanScopeConfig,
        custom_note: Option<&str>,
    ) -> Result<GitCommitEntry> {
        self.save_config(config)?;
        self.save_rules(rules)?;

        let snapshot = build_snapshot_from_report(report);
        let json = serde_json::to_string_pretty(&snapshot).context("序列化快照 JSON 失败")?;
        atomic_write_bytes(&self.snapshot_path(), json.as_bytes())
            .context("原子写入 snapshot.json 失败")?;

        let default_msg = format!(
            "snapshot: {} 个应用 · 已归属 {} · 非应用 {}",
            snapshot.total_apps,
            format_bytes(snapshot.total_attributed_bytes),
            format_bytes(snapshot.total_non_app_bytes)
        );
        let message = custom_note
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|note| format!("snapshot: {note}"))
            .unwrap_or(default_msg);

        if !self.git_available {
            return Ok(GitCommitEntry {
                short_hash: "local".to_string(),
                timestamp: snapshot.created_at,
                message,
            });
        }

        // 等待可能正在进行的桌面端/MCP 进程 Git 操作释放 index.lock（最多重试 3 次，不粗暴删锁）
        let lock_file = self.root_dir.join(".git").join("index.lock");
        for attempt in 0..3 {
            if !lock_file.exists() {
                break;
            }
            if attempt == 2 {
                bail!(
                    "本地清册 Git 仓库当前被另一进程锁定（存在 .git/index.lock），请等待片刻后重试，避免并发写冲突"
                );
            }
            std::thread::sleep(Duration::from_millis(120));
        }

        let add_out = self
            .git_command()
            .args(["add", "config.toml", "rules.toml", "snapshot.json"])
            .output()
            .context("执行 git add 失败")?;
        if !add_out.status.success() {
            let err_text = String::from_utf8_lossy(&add_out.stderr);
            if err_text.contains("index.lock") {
                bail!("本地清册 Git 仓库正被其他进程写入锁定，请稍后重试（{err_text}）");
            }
            bail!("git add 失败: {err_text}");
        }

        // 通过 UTF-8 无 BOM 独立临时文件传递中文提交说明，规避并发覆盖与 Windows 编码损坏
        let msg_seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let msg_file = self
            .root_dir
            .join(".git")
            .join(format!("WINATLAS_COMMIT_MSG_{}_{}", std::process::id(), msg_seq));
        std::fs::write(&msg_file, message.as_bytes()).context("写入临时提交说明文件失败")?;

        let commit_out = self
            .git_command()
            .args(["commit", "-F"])
            .arg(&msg_file)
            .output()
            .context("执行 git commit 失败")?;
        let _ = std::fs::remove_file(&msg_file);

        if !commit_out.status.success() {
            let err_text = String::from_utf8_lossy(&commit_out.stderr);
            if err_text.contains("index.lock") {
                bail!("本地清册 Git 仓库正被其他进程写入锁定，请稍后重试（{err_text}）");
            }
            bail!("git commit 失败: {err_text}");
        }

        let latest = self.list_commits(1).into_iter().next().unwrap_or(GitCommitEntry {
            short_hash: "HEAD".to_string(),
            timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            message,
        });
        Ok(latest)
    }

    /// 对比当前扫描报告与最新 Git 快照之间的应用增减、功能调整和空间变化
    pub fn compute_diff_against_latest(&self, report: &ScanReport) -> SnapshotDiff {
        let Some(prev) = self.load_latest_snapshot() else {
            return SnapshotDiff::default();
        };
        diff_snapshots(&prev, &build_snapshot_from_report(report))
    }

    /// 导出可读 Markdown 盘点清单到清册目录
    pub fn export_markdown_report(&self, report: &ScanReport) -> Result<PathBuf> {
        let file_name = format!(
            "inventory-{}.md",
            Local::now().format("%Y%m%d-%H%M%S")
        );
        let out_path = self.root_dir.join(file_name);
        let mut md = String::new();
        md.push_str("# WinAtlas Windows 个人应用与文件归属盘点报告\n\n");
        md.push_str(&format!("- 扫描时间：{}\n", report.scanned_at));
        md.push_str(&format!("- 应用总数：{}\n", report.apps.len()));
        md.push_str(&format!(
            "- 已归属应用文件：{} 个单元，共 {}\n",
            report.total_attributed_units,
            format_bytes(report.total_attributed_bytes)
        ));
        md.push_str(&format!(
            "- 非应用文件：{} 个单元，共 {}（其中建议核对清理 {}）\n\n",
            report.total_non_app_units,
            format_bytes(report.total_non_app_bytes),
            format_bytes(report.total_cleanup_candidate_bytes)
        ));

        md.push_str("## 一、按功能分类的应用汇总\n\n");
        md.push_str("| 功能领域 | 应用数 | 归属目录/文件单元 | 占用空间 |\n");
        md.push_str("|---|---:|---:|---:|\n");
        for bucket in &report.function_summaries {
            if bucket.app_count == 0 && bucket.unit_count == 0 {
                continue;
            }
            md.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                bucket.category.label(),
                bucket.app_count,
                bucket.unit_count,
                format_bytes(bucket.total_bytes)
            ));
        }

        md.push_str("\n## 二、非应用文件分类汇总\n\n");
        md.push_str("| 非应用分类 | 单元数 | 文件数 | 占用空间 | 建议 |\n");
        md.push_str("|---|---:|---:|---:|---|\n");
        for bucket in &report.non_app_summaries {
            if bucket.unit_count == 0 {
                continue;
            }
            md.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                bucket.category.label(),
                bucket.unit_count,
                bucket.file_count,
                format_bytes(bucket.total_bytes),
                bucket.category.cleanability_hint()
            ));
        }

        std::fs::write(&out_path, md.as_bytes()).context("写出 Markdown 清单失败")?;
        Ok(out_path)
    }
}

pub fn build_snapshot_from_report(report: &ScanReport) -> CatalogSnapshot {
    let apps = report
        .apps
        .iter()
        .map(|app| SnapshotAppEntry {
            id: app.id.clone(),
            name: app.name.clone(),
            version: app.version.clone(),
            function_category: app.function_category,
            install_source: app.install_source,
            total_bytes: app.display_bytes(),
        })
        .collect();

    let mut non_app_totals: BTreeMap<NonAppCategory, u64> = BTreeMap::new();
    for bucket in &report.non_app_summaries {
        non_app_totals.insert(bucket.category, bucket.total_bytes);
    }

    // 采集体积前 25 的大目录/文件与前 30 条孤立软件残留，用于跨时间大文件/残留对比
    let mut large_candidates: Vec<SnapshotUnitEntry> = report
        .file_units
        .iter()
        .filter(|u| u.size_bytes > 0)
        .map(|u| SnapshotUnitEntry {
            path: u.path.clone(),
            name: u.name.clone(),
            size_bytes: u.size_bytes,
            owner_label: match &u.ownership {
                FileOwnership::Attributed { app_name, role, .. } => {
                    format!("{app_name} · {}", role.label())
                }
                FileOwnership::NonApp { category, .. } => {
                    format!("非应用 · {}", category.label())
                }
            },
        })
        .collect();
    large_candidates.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
    let mut seen_large = std::collections::HashSet::new();
    let top_large_units: Vec<SnapshotUnitEntry> = large_candidates
        .into_iter()
        .filter(|e| seen_large.insert(normalize_path_key(&e.path)))
        .take(25)
        .collect();

    let mut orphan_candidates: Vec<SnapshotUnitEntry> = report
        .file_units
        .iter()
        .filter(|u| {
            matches!(
                u.ownership,
                FileOwnership::NonApp {
                    category: NonAppCategory::OrphanedAppResidue,
                    ..
                }
            )
        })
        .map(|u| SnapshotUnitEntry {
            path: u.path.clone(),
            name: u.name.clone(),
            size_bytes: u.size_bytes,
            owner_label: "孤立软件残留".to_string(),
        })
        .collect();
    orphan_candidates.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
    orphan_candidates.truncate(30);

    CatalogSnapshot {
        created_at: report.scanned_at.clone(),
        total_apps: report.apps.len(),
        total_attributed_bytes: report.total_attributed_bytes,
        total_non_app_bytes: report.total_non_app_bytes,
        total_cleanup_candidate_bytes: report.total_cleanup_candidate_bytes,
        apps,
        non_app_totals,
        top_large_units,
        orphan_residues: orphan_candidates,
    }
}

pub fn diff_snapshots(previous: &CatalogSnapshot, current: &CatalogSnapshot) -> SnapshotDiff {
    let prev_map: HashMap<&str, &SnapshotAppEntry> =
        previous.apps.iter().map(|a| (a.id.as_str(), a)).collect();
    let curr_map: HashMap<&str, &SnapshotAppEntry> =
        current.apps.iter().map(|a| (a.id.as_str(), a)).collect();

    let mut added_apps = Vec::new();
    let mut recategorized_apps = Vec::new();
    for app in &current.apps {
        match prev_map.get(app.id.as_str()) {
            None => added_apps.push(app.clone()),
            Some(old) if old.function_category != app.function_category => {
                recategorized_apps.push((
                    app.name.clone(),
                    old.function_category,
                    app.function_category,
                ));
            }
            _ => {}
        }
    }

    let mut removed_apps = Vec::new();
    for old in &previous.apps {
        if !curr_map.contains_key(old.id.as_str()) {
            removed_apps.push(old.clone());
        }
    }

    let prev_large_keys: std::collections::HashSet<String> = previous
        .top_large_units
        .iter()
        .map(|e| normalize_path_key(&e.path))
        .collect();
    let new_large_units: Vec<SnapshotUnitEntry> = if previous.top_large_units.is_empty() {
        Vec::new()
    } else {
        current
            .top_large_units
            .iter()
            .filter(|e| !prev_large_keys.contains(&normalize_path_key(&e.path)))
            .cloned()
            .collect()
    };

    let prev_orphan_keys: std::collections::HashSet<String> = previous
        .orphan_residues
        .iter()
        .map(|e| normalize_path_key(&e.path))
        .collect();
    let curr_orphan_keys: std::collections::HashSet<String> = current
        .orphan_residues
        .iter()
        .map(|e| normalize_path_key(&e.path))
        .collect();

    let added_orphans: Vec<SnapshotUnitEntry> = current
        .orphan_residues
        .iter()
        .filter(|e| !prev_orphan_keys.contains(&normalize_path_key(&e.path)))
        .cloned()
        .collect();
    let removed_orphans: Vec<SnapshotUnitEntry> = previous
        .orphan_residues
        .iter()
        .filter(|e| !curr_orphan_keys.contains(&normalize_path_key(&e.path)))
        .cloned()
        .collect();

    SnapshotDiff {
        baseline_created_at: Some(previous.created_at.clone()),
        added_apps,
        removed_apps,
        recategorized_apps,
        attributed_bytes_delta: current.total_attributed_bytes as i64
            - previous.total_attributed_bytes as i64,
        non_app_bytes_delta: current.total_non_app_bytes as i64
            - previous.total_non_app_bytes as i64,
        cleanup_bytes_delta: current.total_cleanup_candidate_bytes as i64
            - previous.total_cleanup_candidate_bytes as i64,
        new_large_units,
        added_orphans,
        removed_orphans,
    }
}

fn is_git_installed() -> bool {
    let mut cmd = Command::new("git");
    cmd.arg("--version");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.output().map(|o| o.status.success()).unwrap_or(false)
}

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// 原子写入文件：先写入同目录临时文件并刷盘，再通过原子替换落位，防止桌面端与 MCP 并存时写坏配置
pub fn atomic_write_bytes(target_path: &Path, data: &[u8]) -> Result<()> {
    let parent = target_path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("目标文件缺少父目录: {}", target_path.display()))?;
    std::fs::create_dir_all(parent)
        .with_context(|| format!("创建父目录失败: {}", parent.display()))?;

    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = target_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let tmp_path = parent.join(format!(
        ".{file_name}.winatlas_{}_{}.tmp",
        std::process::id(),
        seq
    ));

    {
        let mut f = std::fs::File::create(&tmp_path)
            .with_context(|| format!("创建原子临时文件失败: {}", tmp_path.display()))?;
        f.write_all(data)
            .with_context(|| format!("写入原子临时文件失败: {}", tmp_path.display()))?;
        f.sync_all()
            .with_context(|| format!("刷盘原子临时文件失败: {}", tmp_path.display()))?;
    }

    if let Err(err) = replace_file_atomic(&tmp_path, target_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn replace_file_atomic(tmp_path: &Path, target_path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    use windows::core::PCWSTR;

    let src_w: Vec<u16> = tmp_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let dst_w: Vec<u16> = target_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // 针对双进程瞬时读锁做短暂重试（最多 5 次）
    let mut last_err = None;
    for attempt in 0..5 {
        let res = unsafe {
            MoveFileExW(
                PCWSTR(src_w.as_ptr()),
                PCWSTR(dst_w.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        match res {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if attempt < 4 {
                    std::thread::sleep(Duration::from_millis(30 * (attempt + 1) as u64));
                }
            }
        }
    }

    bail!(
        "原子替换文件 {} 失败（可能被其他进程持续锁定）: {:?}",
        target_path.display(),
        last_err
    )
}

#[cfg(not(target_os = "windows"))]
fn replace_file_atomic(tmp_path: &Path, target_path: &Path) -> Result<()> {
    std::fs::rename(tmp_path, target_path)
        .with_context(|| format!("原子替换文件 {} 失败", target_path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn concurrent_atomic_writes_never_corrupt_toml_files() {
        let tmp = TempDir::new().unwrap();
        let store = GitCatalogStore::open(tmp.path().to_path_buf()).unwrap();

        std::thread::scope(|s| {
            for worker in 0..4 {
                let st = store.clone();
                s.spawn(move || {
                    for iter in 0..15 {
                        let cfg = ScanScopeConfig {
                            max_walk_depth: 8 + worker + (iter % 3),
                            full_scan_drives: vec![format!("{}:\\", (b'C' + (worker as u8)) as char)],
                            ..Default::default()
                        };
                        st.save_config(&cfg).unwrap();

                        let loaded = st.load_config();
                        assert!(loaded.max_walk_depth >= 8);
                        assert_eq!(loaded.full_scan_drives.len(), 1);
                    }
                });
            }
        });

        let final_text = std::fs::read_to_string(tmp.path().join("config.toml")).unwrap();
        assert!(toml::from_str::<ScanScopeConfig>(&final_text).is_ok());
    }
}
