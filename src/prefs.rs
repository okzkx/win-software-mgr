//! 私有桌面与工作台偏好存储（严禁写入用户业务目录或 Git 清册目录）：
//! - 默认暖纸浮卡浅色主题（`light`），配套深色（`dark`）与清爽浅白（`clean_white`，无损兼容旧 `warm_beige`）；
//! - 支持 80%–150% 原生 WebView 缩放钳位与多屏安全窗口边界校验；
//! - 所有持久化统一原子写入，读写函数接受任意 `data_dir: &Path` 便于桌面端与 MCP 插件端按需共享或隔离。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const MIN_UI_ZOOM: f64 = 0.8;
pub const MAX_UI_ZOOM: f64 = 1.5;
pub const DEFAULT_WINDOW_WIDTH: f32 = 1360.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 840.0;
pub const MIN_WINDOW_WIDTH: f32 = 900.0;
pub const MIN_WINDOW_HEIGHT: f32 = 580.0;

static PREFS_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// 工作台视觉主题（默认 `Light` 暖纸浅色，配套 `Dark` 深色与 `CleanWhite` 浅白模式）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    #[default]
    Light,
    Dark,
    #[serde(alias = "warm_beige")]
    CleanWhite,
}

impl ThemeId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::CleanWhite => "clean_white",
        }
    }
}

/// 工作台六大主视图标识
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActiveViewId {
    #[default]
    Overview,
    Apps,
    NonApp,
    Files,
    Tree,
    Git,
}

impl ActiveViewId {
    pub fn from_cli_arg(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "overview" => Self::Overview,
            "apps" | "apps_by_function" => Self::Apps,
            "non_app" | "non-app" | "nonapp" => Self::NonApp,
            "files" | "all_files" => Self::Files,
            "tree" | "disk_tree" | "disk-tree" => Self::Tree,
            "git" | "scope" | "snapshots" => Self::Git,
            _ => Self::Overview,
        }
    }
}

/// 持久化到私有目录 `preferences.json` 的界面与窗口偏好
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppPreferences {
    pub theme: ThemeId,
    pub ui_zoom: f64,
    pub window_width: f32,
    pub window_height: f32,
    pub window_x: Option<f32>,
    pub window_y: Option<f32>,
    pub maximized: bool,
    pub sidebar_collapsed: bool,
    pub sidebar_width: f32,
    pub inspector_visible: bool,
    pub inspector_width: f32,
    pub default_view: ActiveViewId,
    pub auto_scan_on_start: bool,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            theme: ThemeId::Light,
            ui_zoom: 1.0,
            window_width: DEFAULT_WINDOW_WIDTH,
            window_height: DEFAULT_WINDOW_HEIGHT,
            window_x: None,
            window_y: None,
            maximized: false,
            sidebar_collapsed: false,
            sidebar_width: 244.0,
            inspector_visible: true,
            inspector_width: 380.0,
            default_view: ActiveViewId::Overview,
            auto_scan_on_start: true,
        }
    }
}

impl AppPreferences {
    /// 钳位缩放与布局尺寸，确保加载旧配置或外部手改 JSON 后仍处于安全范围
    pub fn sanitized(mut self) -> Self {
        self.ui_zoom = clamp_ui_zoom(self.ui_zoom);
        if !self.window_width.is_finite() || self.window_width < MIN_WINDOW_WIDTH {
            self.window_width = DEFAULT_WINDOW_WIDTH;
        }
        if !self.window_height.is_finite() || self.window_height < MIN_WINDOW_HEIGHT {
            self.window_height = DEFAULT_WINDOW_HEIGHT;
        }
        self.sidebar_width = if self.sidebar_width.is_finite() {
            self.sidebar_width.clamp(190.0, 360.0)
        } else {
            244.0
        };
        self.inspector_width = if self.inspector_width.is_finite() {
            self.inspector_width.clamp(300.0, 560.0)
        } else {
            380.0
        };
        self
    }
}

/// 逻辑像素坐标系下的显示器矩形（与具体 GUI 框架解耦）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// 经多屏边界校验后可直接应用到主窗口的安全位置与尺寸
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SafeWindowBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// 将界面缩放倍率钳位至 `[0.8, 1.5]` 并按两位小数取整
pub fn clamp_ui_zoom(zoom: f64) -> f64 {
    if !zoom.is_finite() {
        return 1.0;
    }
    ((zoom.clamp(MIN_UI_ZOOM, MAX_UI_ZOOM)) * 100.0).round() / 100.0
}

/// 校验保存的窗口边界是否落在当前可用显示器范围内（防止外接屏拔除后窗口飞到屏幕外）
pub fn sanitize_window_bounds(
    prefs: &AppPreferences,
    displays: &[DisplayRect],
) -> SafeWindowBounds {
    let primary = displays.first().copied().unwrap_or(DisplayRect {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    });

    let max_w = (primary.width - 40.0).max(MIN_WINDOW_WIDTH);
    let max_h = (primary.height - 60.0).max(MIN_WINDOW_HEIGHT);
    let width = if prefs.window_width.is_finite() {
        prefs.window_width.clamp(MIN_WINDOW_WIDTH, max_w)
    } else {
        DEFAULT_WINDOW_WIDTH.min(max_w)
    };
    let height = if prefs.window_height.is_finite() {
        prefs.window_height.clamp(MIN_WINDOW_HEIGHT, max_h)
    } else {
        DEFAULT_WINDOW_HEIGHT.min(max_h)
    };

    if let (Some(x), Some(y)) = (prefs.window_x, prefs.window_y)
        && x.is_finite()
        && y.is_finite()
    {
        // 检查窗口标题栏至少有一块可抓取区域落在某块活跃显示器内
        let hit_display = displays.iter().find(|d| {
            let right = x + width;
            let bottom = y + 48.0;
            right > d.x + 80.0
                && x < d.x + d.width - 80.0
                && bottom > d.y + 24.0
                && y < d.y + d.height - 60.0
        });
        if let Some(d) = hit_display {
            let clamped_w = width.min((d.width - 20.0).max(MIN_WINDOW_WIDTH));
            let clamped_h = height.min((d.height - 40.0).max(MIN_WINDOW_HEIGHT));
            let clamped_x = x.clamp(d.x, (d.x + d.width - clamped_w).max(d.x));
            let clamped_y = y.clamp(d.y, (d.y + d.height - clamped_h).max(d.y));
            return SafeWindowBounds {
                x: clamped_x,
                y: clamped_y,
                width: clamped_w,
                height: clamped_h,
            };
        }
    }

    // 居中落在主显示器
    let centered_x = primary.x + ((primary.width - width) * 0.5).max(0.0);
    let centered_y = primary.y + ((primary.height - height) * 0.5).max(0.0);
    SafeWindowBounds {
        x: centered_x,
        y: centered_y,
        width,
        height,
    }
}

/// 默认桌面私有状态目录（`%LOCALAPPDATA%\WinAtlas\desktop`）
pub fn resolve_default_prefs_dir() -> PathBuf {
    let base = dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("WinAtlas").join("desktop")
}

/// 只读加载指定目录下的 `preferences.json`（缺失或损坏时优雅回退默认暖纸浅色，绝不写盘）
pub fn load_preferences(data_dir: &Path) -> AppPreferences {
    let path = data_dir.join("preferences.json");
    let Ok(raw) = fs::read_to_string(path) else {
        return AppPreferences::default();
    };
    serde_json::from_str::<AppPreferences>(raw.trim_start_matches('\u{feff}'))
        .map(AppPreferences::sanitized)
        .unwrap_or_default()
}

/// 原子保存 `preferences.json` 到指定私有目录并返回规范化后的偏好副本
pub fn save_preferences(data_dir: &Path, prefs: &AppPreferences) -> Result<AppPreferences> {
    fs::create_dir_all(data_dir)
        .with_context(|| format!("创建偏好数据目录失败：{}", data_dir.display()))?;
    let clean = prefs.clone().sanitized();
    let json = serde_json::to_string_pretty(&clean).context("序列化偏好配置失败")?;
    let target = data_dir.join("preferences.json");

    let seq = PREFS_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = data_dir.join(format!(
        "preferences.json.tmp.{}.{}",
        std::process::id(),
        seq
    ));
    {
        let mut file = fs::File::create(&tmp_path)
            .with_context(|| format!("创建临时偏好文件失败：{}", tmp_path.display()))?;
        file.write_all(json.as_bytes())
            .context("写入临时偏好文件失败")?;
        file.write_all(b"\n").context("写入换行失败")?;
        let _ = file.sync_all();
    }

    if let Err(rename_err) = fs::rename(&tmp_path, &target) {
        let _ = fs::remove_file(&target);
        if let Err(retry_err) = fs::rename(&tmp_path, &target) {
            let _ = fs::remove_file(&tmp_path);
            return Err(retry_err)
                .with_context(|| format!("原子落盘偏好配置失败（初次错误：{rename_err}）"));
        }
    }

    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn clamps_zoom_and_defaults_to_light_warm_paper() {
        assert_eq!(AppPreferences::default().theme, ThemeId::Light);
        assert_eq!(clamp_ui_zoom(0.2), 0.8);
        assert_eq!(clamp_ui_zoom(2.8), 1.5);
        assert_eq!(clamp_ui_zoom(f64::NAN), 1.0);
        assert_eq!(clamp_ui_zoom(1.234), 1.23);
    }

    #[test]
    fn sanitizes_offscreen_window_bounds_back_to_primary_monitor() {
        let displays = vec![DisplayRect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        }];
        let prefs = AppPreferences {
            window_x: Some(-3200.0),
            window_y: Some(200.0),
            window_width: 1360.0,
            window_height: 840.0,
            ..Default::default()
        };
        let safe = sanitize_window_bounds(&prefs, &displays);
        assert!(safe.x >= 0.0 && safe.x + safe.width <= 1920.0);
        assert!(safe.y >= 0.0 && safe.y + safe.height <= 1080.0);
    }

    #[test]
    fn saves_and_loads_preferences_atomically_and_tolerates_missing_fields() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().join("private-state");

        // 目录尚不存在时只读加载不创建文件
        let initial = load_preferences(&data_dir);
        assert_eq!(initial.theme, ThemeId::Light);
        assert!(!data_dir.exists());

        // 原子写入并回读
        let custom = AppPreferences {
            theme: ThemeId::Dark,
            ui_zoom: 1.3,
            sidebar_width: 280.0,
            inspector_visible: false,
            ..Default::default()
        };
        let saved = save_preferences(&data_dir, &custom).unwrap();
        assert_eq!(saved.ui_zoom, 1.3);
        let loaded = load_preferences(&data_dir);
        assert_eq!(loaded.theme, ThemeId::Dark);
        assert_eq!(loaded.ui_zoom, 1.3);
        assert_eq!(loaded.sidebar_width, 280.0);
        assert!(!loaded.inspector_visible);

        // 兼容仅有部分字段的旧版 JSON（旧 warm_beige 自动无损升迁为 clean_white）
        fs::write(data_dir.join("preferences.json"), r#"{"theme":"warm_beige"}"#).unwrap();
        let legacy = load_preferences(&data_dir);
        assert_eq!(legacy.theme, ThemeId::CleanWhite);
        assert_eq!(legacy.ui_zoom, 1.0);

        let clean_saved = save_preferences(
            &data_dir,
            &AppPreferences {
                theme: ThemeId::CleanWhite,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(clean_saved.theme.as_str(), "clean_white");
        assert_eq!(load_preferences(&data_dir).theme, ThemeId::CleanWhite);
    }
}
