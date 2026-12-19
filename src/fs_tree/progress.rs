//! 全盘扫描阶段与实时进度回报：使用原子计数器与节流快照，供后台线程向桌面 UI 平滑汇报进度。

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::{Deserialize, Serialize};

/// 扫描主流程阶段
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanStage {
    DiscoveringAnchors = 0,
    IndexingVolumes = 1,
    ConvergingOwnership = 2,
    Completed = 3,
}

impl ScanStage {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::DiscoveringAnchors,
            1 => Self::IndexingVolumes,
            2 => Self::ConvergingOwnership,
            _ => Self::Completed,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::DiscoveringAnchors => "阶段 1/3：采集系统与平台软件锚点",
            Self::IndexingVolumes => "阶段 2/3：索引勾选盘符与文件目录树",
            Self::ConvergingOwnership => "阶段 3/3：自下而上指纹提取与双向归属交汇",
            Self::Completed => "扫描与双向归属已完成",
        }
    }
}

/// 供界面轮询或回调消费的只读进度快照
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanProgressSnapshot {
    pub stage: ScanStage,
    pub current_target: String,
    pub scanned_files: u64,
    pub scanned_dirs: u64,
    pub scanned_bytes: u64,
    pub backend_name: String,
    pub elapsed_ms: u64,
}

type ProgressListener = Arc<dyn Fn(ScanProgressSnapshot) + Send + Sync>;

/// 线程安全、低锁竞争的扫描进度追踪器
pub struct ScanProgressTracker {
    started_at: Instant,
    stage: AtomicU8,
    scanned_files: AtomicU64,
    scanned_dirs: AtomicU64,
    scanned_bytes: AtomicU64,
    last_emit_ms: AtomicU64,
    current_target: Mutex<String>,
    backend_name: Mutex<String>,
    listener: Option<ProgressListener>,
    throttle_ms: u64,
}

impl ScanProgressTracker {
    pub fn new(listener: Option<ProgressListener>) -> Self {
        Self {
            started_at: Instant::now(),
            stage: AtomicU8::new(ScanStage::DiscoveringAnchors as u8),
            scanned_files: AtomicU64::new(0),
            scanned_dirs: AtomicU64::new(0),
            scanned_bytes: AtomicU64::new(0),
            last_emit_ms: AtomicU64::new(0),
            current_target: Mutex::new(String::new()),
            backend_name: Mutex::new("win32_parallel_walk".to_string()),
            listener,
            throttle_ms: 80,
        }
    }

    /// 设置自定义节流间隔（毫秒，单元测试可设为 0 确保每次增量都触发）
    pub fn with_throttle_ms(mut self, throttle_ms: u64) -> Self {
        self.throttle_ms = throttle_ms;
        self
    }

    pub fn set_stage(&self, stage: ScanStage, target: impl Into<String>) {
        self.stage.store(stage as u8, Ordering::Relaxed);
        if let Ok(mut guard) = self.current_target.lock() {
            *guard = target.into();
        }
        self.emit_now();
    }

    pub fn set_backend(&self, backend_name: impl Into<String>) {
        if let Ok(mut guard) = self.backend_name.lock() {
            *guard = backend_name.into();
        }
    }

    /// 原子累加本批已扫文件数、目录数与字节数，并按节流频率通知监听方
    pub fn add_counts(&self, files: u64, dirs: u64, bytes: u64) {
        if files > 0 {
            self.scanned_files.fetch_add(files, Ordering::Relaxed);
        }
        if dirs > 0 {
            self.scanned_dirs.fetch_add(dirs, Ordering::Relaxed);
        }
        if bytes > 0 {
            self.scanned_bytes.fetch_add(bytes, Ordering::Relaxed);
        }
        self.emit_if_due();
    }

    pub fn snapshot(&self) -> ScanProgressSnapshot {
        let stage = ScanStage::from_u8(self.stage.load(Ordering::Relaxed));
        let current_target = self
            .current_target
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let backend_name = self
            .backend_name
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        ScanProgressSnapshot {
            stage,
            current_target,
            scanned_files: self.scanned_files.load(Ordering::Relaxed),
            scanned_dirs: self.scanned_dirs.load(Ordering::Relaxed),
            scanned_bytes: self.scanned_bytes.load(Ordering::Relaxed),
            backend_name,
            elapsed_ms: self.started_at.elapsed().as_millis() as u64,
        }
    }

    pub fn emit_now(&self) {
        let now_ms = self.started_at.elapsed().as_millis() as u64;
        self.last_emit_ms.store(now_ms, Ordering::Relaxed);
        if let Some(cb) = &self.listener {
            cb(self.snapshot());
        }
    }

    fn emit_if_due(&self) {
        let Some(cb) = &self.listener else {
            return;
        };
        let now_ms = self.started_at.elapsed().as_millis() as u64;
        if self.throttle_ms == 0 {
            cb(self.snapshot());
            return;
        }
        let prev = self.last_emit_ms.load(Ordering::Relaxed);
        if now_ms.saturating_sub(prev) >= self.throttle_ms
            && self
                .last_emit_ms
                .compare_exchange(prev, now_ms, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            cb(self.snapshot());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_tree::{WalkOptions, walk_directory_to_tree_with_progress};
    use crate::model::ScanScopeConfig;
    use tempfile::TempDir;

    #[test]
    fn progress_events_are_monotonic_and_legacy_config_is_compatible() {
        // 1. 验证旧版 config.toml 缺少新增字段时可无缝反序列化
        let legacy_toml = r#"
scan_program_files = true
scan_app_data = true
scan_program_data = true
scan_downloads_and_desktop = true
scan_start_menu = true
scan_user_dot_dirs = true
custom_directories = []
max_walk_depth = 10
max_files_per_unit = 25000
"#;
        let cfg: ScanScopeConfig =
            toml::from_str(legacy_toml).expect("旧版 config.toml 必须完全向后兼容");
        assert!(cfg.full_scan_drives.is_empty());
        assert!(cfg.excluded_paths.is_empty());
        assert!(cfg.enable_index_cache);
        assert!(cfg.prefer_fast_channel);

        // 2. 验证扫描进度回调产出单调递增计数
        let tmp = TempDir::new().unwrap();
        for i in 0..4 {
            let sub = tmp.path().join(format!("sub_{i}"));
            std::fs::create_dir_all(&sub).unwrap();
            std::fs::write(sub.join("data.bin"), vec![1u8; 512]).unwrap();
        }

        let events: Arc<Mutex<Vec<ScanProgressSnapshot>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let tracker = ScanProgressTracker::new(Some(Arc::new(move |snap| {
            sink.lock().unwrap().push(snap);
        })))
        .with_throttle_ms(0);

        let tree = walk_directory_to_tree_with_progress(
            tmp.path(),
            &WalkOptions::default(),
            Some(&tracker),
        );
        assert_eq!(tree.stats.total_bytes, 2048);

        let recorded = events.lock().unwrap();
        assert!(!recorded.is_empty(), "应至少产生进度事件");
        for pair in recorded.windows(2) {
            assert!(pair[1].scanned_files >= pair[0].scanned_files);
            assert!(pair[1].scanned_bytes >= pair[0].scanned_bytes);
        }
        assert_eq!(recorded.last().unwrap().scanned_files, 4);
        assert_eq!(recorded.last().unwrap().scanned_bytes, 2048);
    }
}
