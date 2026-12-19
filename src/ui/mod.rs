//! GPUI 桌面工作台模块：主题色板、公共组件与各视图渲染入口。

pub mod app_view;
pub mod apps_pane;
pub mod attribution_bar;
pub mod disk_tree_pane;
pub mod files_pane;
pub mod git_pane;
pub mod inspector;
pub mod non_app_pane;
pub mod overview_pane;
pub mod sidebar;
pub mod text_input;

use gpui::{AnyElement, Hsla, SharedString, div, prelude::*, px, rgb, rgba};

/// 浅白淡黄色（温润象牙白 + 柔和淡黄分层 + 深炭棕墨色高对比）固定主题色板
pub mod theme {
    pub const BG_CANVAS: u32 = 0xFBF8EC;
    pub const BG_TOPBAR: u32 = 0xF5EED8;
    pub const BG_SIDEBAR: u32 = 0xF6F0DC;
    pub const BG_PANEL: u32 = 0xFFFDF6;
    pub const BG_CARD: u32 = 0xFFFAEB;
    pub const BG_CARD_HOVER: u32 = 0xF3E8C8;
    pub const BG_CARD_ACTIVE: u32 = 0xEEE0B6;
    pub const BG_INPUT: u32 = 0xFFFFFF;
    pub const BG_TRACK: u32 = 0xE9DFC3;

    pub const BORDER_SUBTLE: u32 = 0xE3D8B8;
    pub const BORDER_STRONG: u32 = 0xC6B483;

    pub const TEXT_PRIMARY: u32 = 0x262118;
    pub const TEXT_SECONDARY: u32 = 0x5B5140;
    pub const TEXT_MUTED: u32 = 0x877B64;
    pub const TEXT_ON_PRIMARY: u32 = 0xFFFDF7;

    pub const ACCENT_CERULEAN: u32 = 0x1D6FA5;
    pub const ACCENT_COBALT: u32 = 0x245FA6;
    pub const ACCENT_AMBER: u32 = 0xB4690E;
    pub const ACCENT_ORANGE: u32 = 0xC2560C;
    pub const ACCENT_ROSE: u32 = 0xC82D4B;
    pub const ACCENT_EMERALD: u32 = 0x16805A;

    pub const FONT_UI: &str = "Microsoft YaHei UI";
    pub const FONT_MONO: &str = "Cascadia Mono";
}

/// 将 24-bit RGB 整数与不透明度转为 GPUI Hsla
pub fn color_alpha(hex: u32, alpha_byte: u8) -> Hsla {
    let packed = (hex << 8) | u32::from(alpha_byte);
    rgba(packed).into()
}

/// 语义小圆点指示器
pub fn color_dot(hex: u32, size_px: f32) -> AnyElement {
    div()
        .w(px(size_px))
        .h(px(size_px))
        .rounded_full()
        .flex_none()
        .bg(rgb(hex))
        .into_any_element()
}

/// 语义标签胶囊（浅白淡黄模式下的轻底色 + 1px 细边 + 高对比深色文字）
pub fn badge_pill(label: impl Into<SharedString>, hex: u32) -> AnyElement {
    div()
        .flex_none()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .bg(color_alpha(hex, 0x1A))
        .border_1()
        .border_color(color_alpha(hex, 0x45))
        .text_size(px(11.0))
        .text_color(rgb(hex))
        .child(label.into())
        .into_any_element()
}

/// 紧凑型比例微柱条，用于直观呈现磁盘占用权重
pub fn micro_bar(ratio: f32, hex: u32, width_px: f32) -> AnyElement {
    let clamped = ratio.clamp(0.0, 1.0);
    let fill_px = if clamped > 0.0 {
        (width_px * clamped).max(3.0)
    } else {
        0.0
    };
    div()
        .w(px(width_px))
        .h(px(6.0))
        .rounded(px(3.0))
        .bg(rgb(theme::BG_TRACK))
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(px(fill_px))
                .rounded(px(3.0))
                .bg(rgb(hex)),
        )
        .into_any_element()
}

/// 导航与视图模式枚举
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveView {
    Overview,
    AppsByFunction,
    NonAppFiles,
    AllFileUnits,
    DiskTree,
    GitAndScope,
}

impl ActiveView {
    pub fn from_cli_arg(raw: &str) -> Self {
        match raw.to_ascii_lowercase().as_str() {
            "overview" => Self::Overview,
            "apps" | "apps_by_function" => Self::AppsByFunction,
            "non_app" | "non-app" | "nonapp" => Self::NonAppFiles,
            "files" | "all_files" => Self::AllFileUnits,
            "tree" | "disk_tree" | "disk-tree" => Self::DiskTree,
            "git" | "scope" | "snapshots" => Self::GitAndScope,
            _ => Self::Overview,
        }
    }
}

/// 右侧检视面板的选中目标
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectedTarget {
    App(String),
    FileUnit(String),
    TreeNode {
        volume_idx: usize,
        node_id: crate::fs_tree::NodeId,
    },
}
