//! 结构化操作审计日志：将磁盘归档移动、一键撤销与回收站安全清理逐条记入清册 `operations.jsonl`，
//! 并支持纳入 WinAtlas 本地独立 Git 仓库追踪。

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use chrono::Local;
use serde::{Deserialize, Serialize};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 审计操作类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditOperationKind {
    OrganizeMove,
    OrganizeUndo,
    RecycleClean,
}

impl AuditOperationKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::OrganizeMove => "文件归档移动",
            Self::OrganizeUndo => "归档一键撤销",
            Self::RecycleClean => "移入回收站清理",
        }
    }
}

/// 单条执行状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditRecordStatus {
    Succeeded,
    Skipped,
    Failed,
}

/// 单条操作审计记录（JSONL 每行一条）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationAuditRecord {
    pub batch_id: String,
    pub timestamp: String,
    pub operation_kind: AuditOperationKind,
    pub source_path: String,
    pub target_path: Option<String>,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub original_owner_label: String,
    pub status: AuditRecordStatus,
    pub detail: String,
}

impl OperationAuditRecord {
    pub fn now_timestamp() -> String {
        Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
    }
}

/// 基于 `operations.jsonl` 的操作审计日志存储
#[derive(Debug, Clone)]
pub struct AuditLogStore {
    catalog_dir: PathBuf,
}

impl AuditLogStore {
    pub fn new(catalog_dir: PathBuf) -> Self {
        Self { catalog_dir }
    }

    pub fn log_path(&self) -> PathBuf {
        self.catalog_dir.join("operations.jsonl")
    }

    /// 追加一批操作记录到 `operations.jsonl`（UTF-8 无 BOM）
    pub fn append_records(&self, records: &[OperationAuditRecord]) -> Result<()> {
        if records.is_empty() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.catalog_dir)
            .with_context(|| format!("创建审计日志目录失败: {}", self.catalog_dir.display()))?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.log_path())
            .with_context(|| format!("打开审计日志失败: {}", self.log_path().display()))?;

        for rec in records {
            let line = serde_json::to_string(rec).context("序列化审计日志条目失败")?;
            writeln!(file, "{line}").context("写入审计日志失败")?;
        }
        file.flush().context("刷盘审计日志失败")?;
        let _ = file.sync_all();
        Ok(())
    }

    /// 读取全部审计记录（若文件尚不存在返回空列表；遇到损坏行安全跳过）
    pub fn read_all(&self) -> Vec<OperationAuditRecord> {
        let Ok(content) = std::fs::read_to_string(self.log_path()) else {
            return Vec::new();
        };
        content
            .lines()
            .filter_map(|line| {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    return None;
                }
                serde_json::from_str::<OperationAuditRecord>(trimmed).ok()
            })
            .collect()
    }

    /// 按批次号读取记录（保持写入顺序）
    pub fn read_by_batch(&self, batch_id: &str) -> Vec<OperationAuditRecord> {
        self.read_all()
            .into_iter()
            .filter(|r| r.batch_id == batch_id)
            .collect()
    }

    /// 读取最近 `limit` 条记录（最新的在前）
    pub fn read_recent(&self, limit: usize) -> Vec<OperationAuditRecord> {
        let mut all = self.read_all();
        all.reverse();
        all.truncate(limit);
        all
    }

    /// 将 `operations.jsonl` 提交到清册本地 Git 仓库（若 Git 仓库已初始化且有变化；绝不推送远端）
    pub fn commit_to_local_git(&self, commit_summary: &str) -> Option<String> {
        if !self.catalog_dir.join(".git").exists() || !self.log_path().exists() {
            return None;
        }
        let add_ok = git_cmd(&self.catalog_dir)
            .args(["add", "operations.jsonl"])
            .output()
            .ok()
            .is_some_and(|o| o.status.success());
        if !add_ok {
            return None;
        }

        // 检查是否有已暂存改动，避免空提交报错
        let diff_status = git_cmd(&self.catalog_dir)
            .args(["diff", "--cached", "--quiet", "--", "operations.jsonl"])
            .status()
            .ok()?;
        if diff_status.success() {
            return None;
        }

        let msg_file = self.catalog_dir.join(".git").join("WINATLAS_AUDIT_MSG");
        std::fs::write(&msg_file, commit_summary.as_bytes()).ok()?;
        let commit_out = git_cmd(&self.catalog_dir)
            .args(["commit", "-F"])
            .arg(&msg_file)
            .output()
            .ok();
        let _ = std::fs::remove_file(&msg_file);

        let out = commit_out?;
        if !out.status.success() {
            return None;
        }

        git_cmd(&self.catalog_dir)
            .args(["rev-parse", "--short", "HEAD"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    }
}

fn git_cmd(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::git_store::GitCatalogStore;
    use tempfile::TempDir;

    #[test]
    fn audit_log_appends_reads_by_batch_and_commits_utf8_to_git() {
        let tmp = TempDir::new().unwrap();
        let store_git = GitCatalogStore::open(tmp.path().to_path_buf()).unwrap();
        let log = AuditLogStore::new(tmp.path().to_path_buf());

        let rec1 = OperationAuditRecord {
            batch_id: "org-001".to_string(),
            timestamp: OperationAuditRecord::now_timestamp(),
            operation_kind: AuditOperationKind::OrganizeMove,
            source_path: r"D:\Downloads\安装程序.exe".to_string(),
            target_path: Some(r"D:\Archive\Installers\安装程序.exe".to_string()),
            is_dir: false,
            size_bytes: 1024 * 1024,
            original_owner_label: "非应用 · 安装包与镜像".to_string(),
            status: AuditRecordStatus::Succeeded,
            detail: "同卷原子移动成功".to_string(),
        };
        let rec2 = OperationAuditRecord {
            batch_id: "clean-002".to_string(),
            timestamp: OperationAuditRecord::now_timestamp(),
            operation_kind: AuditOperationKind::RecycleClean,
            source_path: r"D:\Temp\旧缓存".to_string(),
            target_path: Some("Windows 回收站".to_string()),
            is_dir: true,
            size_bytes: 4096,
            original_owner_label: "非应用 · 临时与缓存文件".to_string(),
            status: AuditRecordStatus::Succeeded,
            detail: "已安全移入回收站".to_string(),
        };

        log.append_records(std::slice::from_ref(&rec1)).unwrap();
        log.append_records(std::slice::from_ref(&rec2)).unwrap();

        assert_eq!(log.read_all().len(), 2);
        let b1 = log.read_by_batch("org-001");
        assert_eq!(b1.len(), 1);
        assert_eq!(b1[0].source_path, rec1.source_path);

        let recent = log.read_recent(1);
        assert_eq!(recent[0].batch_id, "clean-002");

        if store_git.git_available() {
            let sha = log.commit_to_local_git("audit: 记录归档与清理批次");
            assert!(sha.is_some());
            let commits = store_git.list_commits(5);
            assert!(commits.iter().any(|c| c.message.contains("记录归档与清理批次")));
        }
    }
}
