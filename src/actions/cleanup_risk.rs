//! 清理四级风险分级器与高危资产保护规则（6.3.1）。
//!
//! 结合通用路径安全守卫、扫描归属结论与文件系统启发式，把任意待清理路径评定为：
//! - `Forbidden`（禁止清理 · 不可绕过硬拦截）
//! - `HighProtected`（高风险保护 · 默认拦截，须针对路径显式放行并附理由）
//! - `MediumReview`（中风险需核对 · 允许进入预览清单，展示归属与核对提示）
//! - `LowRegenerable`（低风险可再生 · 缓存/日志/临时文件）

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::actions::safety::{PathSafetyGuard, PathSafetyVerdict};
use crate::classifier::boundary::{
    DirectoryBoundaryKind, is_app_data_vendor_container, is_regenerable_cache_dir_name,
};
use crate::classifier::convergence::AttributionDecision;
use crate::classifier::non_app::VIRTUAL_DISK_EXTENSIONS;
use crate::format::normalize_path_key;
use crate::model::{AttributionRole, FileOwnership, NonAppCategory, ScanReport};
use crate::scanner::portable_git::is_bare_or_external_git_dir;

/// 清理风险等级（严格四级）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanupRiskLevel {
    LowRegenerable,
    MediumReview,
    HighProtected,
    Forbidden,
}

impl CleanupRiskLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::LowRegenerable => "低风险（可再生缓存/日志）",
            Self::MediumReview => "中风险（需人工核对）",
            Self::HighProtected => "高风险保护（默认拦截）",
            Self::Forbidden => "禁止清理（硬拦截）",
        }
    }

    pub fn is_hard_forbidden(self) -> bool {
        matches!(self, Self::Forbidden)
    }

    pub fn requires_explicit_high_risk_override(self) -> bool {
        matches!(self, Self::HighProtected)
    }
}

/// 单个待清理路径的风险评估结论
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupRiskAssessment {
    pub path: String,
    pub risk_level: CleanupRiskLevel,
    pub risk_label: String,
    pub code: String,
    pub owner_label: String,
    pub reason: String,
    pub review_hint: String,
    /// 在不提供高风险显式豁免的前提下是否允许进入清理计划
    pub allowed_by_default: bool,
}

/// 评估任意待清理路径的风险等级（纯只读离线评估，绝不删除任何文件）
pub fn assess_cleanup_risk(
    raw_path: &str,
    guard: &PathSafetyGuard,
    report: Option<&ScanReport>,
) -> CleanupRiskAssessment {
    let trimmed = raw_path.trim();

    // 1. 通用路径安全守卫（系统目录、应用安装本体及其祖先、盘符根、用户顶层根、WinAtlas 目录、重解析点/目录联接）
    if let PathSafetyVerdict::Blocked { code, reason } = guard.check_source_path(trimmed) {
        return CleanupRiskAssessment {
            path: trimmed.to_string(),
            risk_level: CleanupRiskLevel::Forbidden,
            risk_label: CleanupRiskLevel::Forbidden.label().to_string(),
            code: code.to_string(),
            owner_label: "受保护禁区".to_string(),
            reason,
            review_hint: "系统安全红线已硬拦截，绝不允许通过 AI 清理".to_string(),
            allowed_by_default: false,
        };
    }

    let path_obj = Path::new(trimmed);

    // 1B. 多应用厂商容器目录保护（如 AppData\Local\Microsoft / Programs / Packages / Tencent）
    let norm_key = normalize_path_key(trimmed);
    let leaf_low = path_obj
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if is_app_data_vendor_container(&norm_key, &leaf_low) {
        return CleanupRiskAssessment {
            path: trimmed.to_string(),
            risk_level: CleanupRiskLevel::HighProtected,
            risk_label: CleanupRiskLevel::HighProtected.label().to_string(),
            code: "MULTI_APP_CONTAINER_PROTECTED".to_string(),
            owner_label: "多应用共享容器目录".to_string(),
            reason: "该目录为多应用共享容器（如 Microsoft/Programs/Packages/Tencent），内部包含多个独立软件数据，默认拦截整体清理"
                .to_string(),
            review_hint: "请展开浏览其内部具体子目录或缓存目录，切勿整体清理容器".to_string(),
            allowed_by_default: false,
        };
    }

    // 1C. 虚拟磁盘镜像高风险保护（.vhd/.vhdx/.vmdk/.qcow2/.vdi，严防误删 WSL2/Docker/虚拟机数据卷）
    let ext_low = path_obj
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if VIRTUAL_DISK_EXTENSIONS.contains(&ext_low.as_str()) {
        return CleanupRiskAssessment {
            path: trimmed.to_string(),
            risk_level: CleanupRiskLevel::HighProtected,
            risk_label: CleanupRiskLevel::HighProtected.label().to_string(),
            code: "VIRTUAL_DISK_IMAGE_PROTECTED".to_string(),
            owner_label: format!("虚拟磁盘镜像（.{ext_low}）"),
            reason: format!(
                "虚拟磁盘镜像（.{ext_low}）通常包含 WSL2 Linux 子系统、Docker 容器卷或虚拟机全部数据，默认高风险保护拦截"
            ),
            review_hint: "如需缩容 WSL2/Docker 请使用官方命令；仅在确认虚拟机已废弃时才可显式放行"
                .to_string(),
            allowed_by_default: false,
        };
    }

    // 2. 源码/Git 仓库硬保护检查（即使尚未扫描或位于任意普通目录）
    if contains_git_repository(path_obj) {
        return CleanupRiskAssessment {
            path: trimmed.to_string(),
            risk_level: CleanupRiskLevel::HighProtected,
            risk_label: CleanupRiskLevel::HighProtected.label().to_string(),
            code: "GIT_REPOSITORY_PROTECTED".to_string(),
            owner_label: "非应用 · 源码与 Git 仓库".to_string(),
            reason: "目录本身或直接子项包含 .git 仓库，属于重要研发源码资产，默认拦截清理"
                .to_string(),
            review_hint: "请确认代码已推送远端或确实不再需要；默认保护拒绝直接清理".to_string(),
            allowed_by_default: false,
        };
    }

    // 3. 结合扫描报告的双向交汇归属结论评定风险
    if let Some(rep) = report
        && let Some(assessed) = assess_from_scan_report(trimmed, rep)
    {
        return assessed;
    }

    // 4. 未命中扫描报告时的文件系统特征兜底评级
    assess_by_path_heuristics(trimmed, path_obj)
}

fn assess_from_scan_report(path: &str, report: &ScanReport) -> Option<CleanupRiskAssessment> {
    // 优先查全盘目录树归属图
    for graph in &report.volume_graphs {
        if let Some(nid) = graph.tree.find_node_by_path(path) {
            if graph.boundary_of(nid) == Some(DirectoryBoundaryKind::MultiAppContainer) {
                return Some(CleanupRiskAssessment {
                    path: path.to_string(),
                    risk_level: CleanupRiskLevel::HighProtected,
                    risk_label: CleanupRiskLevel::HighProtected.label().to_string(),
                    code: "MULTI_APP_CONTAINER_PROTECTED".to_string(),
                    owner_label: "多应用共享容器目录".to_string(),
                    reason: "目录边界识别为多应用共享容器，默认拦截整体清理".to_string(),
                    review_hint: "请展开查看内部具体的子目录或缓存项后再决定".to_string(),
                    allowed_by_default: false,
                });
            }
            if let Some(dec) = graph.decision_of(nid) {
                return Some(assess_from_decision(path, dec));
            }
        }
    }

    // 其次查常规 FileUnit（精确匹配或最近祖先匹配）
    let key = normalize_path_key(path);
    let unit = report
        .file_units
        .iter()
        .filter(|u| {
            let uk = normalize_path_key(&u.path);
            key == uk || key.starts_with(&format!(r"{uk}\"))
        })
        .max_by_key(|u| u.path.len())?;

    // 受操作系统权限保护而无法枚举内部文件的目录，严禁允许清理
    if unit.has_access_denied && unit.file_count == 0 {
        return Some(CleanupRiskAssessment {
            path: path.to_string(),
            risk_level: CleanupRiskLevel::Forbidden,
            risk_label: CleanupRiskLevel::Forbidden.label().to_string(),
            code: "ACCESS_DENIED_PROTECTED".to_string(),
            owner_label: "系统无权限保护区".to_string(),
            reason: "扫描时被操作系统拒绝访问，属于系统权限保护目录，禁止清理".to_string(),
            review_hint: "受操作系统保护，不可清理".to_string(),
            allowed_by_default: false,
        });
    }

    // 检测到目录内含本地密钥或账号凭证（如 ~/.dsh/.credentials.yaml、~/.android/adbkey）时强制提升为高风险保护
    if unit.has_credential_signals {
        return Some(CleanupRiskAssessment {
            path: path.to_string(),
            risk_level: CleanupRiskLevel::HighProtected,
            risk_label: CleanupRiskLevel::HighProtected.label().to_string(),
            code: "USER_CREDENTIAL_OR_CONFIG_PROTECTED".to_string(),
            owner_label: "本地密钥与账号凭证目录".to_string(),
            reason: "目录内检测到 SSH/ADB 密钥、证书或账号凭证文件，默认高风险保护拦截"
                .to_string(),
            review_hint: "请先确认已备份密钥或账号登录态，如确需清理须显式放行高风险路径"
                .to_string(),
            allowed_by_default: false,
        });
    }

    Some(match &unit.ownership {
        FileOwnership::Attributed {
            app_name,
            role,
            evidence,
            ..
        } => {
            // 若命中父级应用数据/配置单元，但目标子路径本身是标准可再生缓存目录（如 NVIDIA\DXCache、Unity\cache），自动降级为 CacheAndLogs
            let effective_role = if matches!(role, AttributionRole::UserData | AttributionRole::Config)
                && Path::new(path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| is_regenerable_cache_dir_name(&n.to_ascii_lowercase()))
            {
                AttributionRole::CacheAndLogs
            } else {
                *role
            };
            assess_attributed(path, app_name, effective_role, evidence)
        }
        FileOwnership::NonApp {
            category, reason, ..
        } => assess_non_app(path, *category, reason),
    })
}

fn assess_from_decision(path: &str, dec: &AttributionDecision) -> CleanupRiskAssessment {
    match dec {
        AttributionDecision::Attributed {
            app_name,
            role,
            evidence,
            ..
        } => assess_attributed(path, app_name, *role, evidence),
        AttributionDecision::NonApp {
            category, reason, ..
        } => assess_non_app(path, *category, reason),
        AttributionDecision::AccessDenied { reason } => CleanupRiskAssessment {
            path: path.to_string(),
            risk_level: CleanupRiskLevel::Forbidden,
            risk_label: CleanupRiskLevel::Forbidden.label().to_string(),
            code: "ACCESS_DENIED_PROTECTED".to_string(),
            owner_label: "系统无权限保护区".to_string(),
            reason: format!("属于系统无权限保护区（{reason}），禁止清理"),
            review_hint: "受操作系统保护，不可清理".to_string(),
            allowed_by_default: false,
        },
        AttributionDecision::RecycleBin { reason } => CleanupRiskAssessment {
            path: path.to_string(),
            risk_level: CleanupRiskLevel::Forbidden,
            risk_label: CleanupRiskLevel::Forbidden.label().to_string(),
            code: "RECYCLE_BIN_SYSTEM_MANAGED".to_string(),
            owner_label: "系统回收站".to_string(),
            reason: format!("位于系统回收站内（{reason}），禁止通过清理工具直接操作"),
            review_hint: "请前往 Windows 回收站人工核对并手动清空".to_string(),
            allowed_by_default: false,
        },
    }
}

fn assess_attributed(
    path: &str,
    app_name: &str,
    role: AttributionRole,
    evidence: &str,
) -> CleanupRiskAssessment {
    let owner_label = format!("{app_name} · {}", role.label());
    match role {
        AttributionRole::InstallFiles => CleanupRiskAssessment {
            path: path.to_string(),
            risk_level: CleanupRiskLevel::Forbidden,
            risk_label: CleanupRiskLevel::Forbidden.label().to_string(),
            code: "APP_INSTALL_BODY_FORBIDDEN".to_string(),
            owner_label,
            reason: format!("归属于已安装应用「{app_name}」主程序安装本体（{evidence}），禁止直接清理"),
            review_hint: "如需移除软件请通过系统卸载程序，严禁直接删除主程序目录".to_string(),
            allowed_by_default: false,
        },
        AttributionRole::UserData | AttributionRole::Config | AttributionRole::GitRepo => {
            CleanupRiskAssessment {
                path: path.to_string(),
                risk_level: CleanupRiskLevel::HighProtected,
                risk_label: CleanupRiskLevel::HighProtected.label().to_string(),
                code: "APP_USER_DATA_PROTECTED".to_string(),
                owner_label,
                reason: format!(
                    "归属于应用「{app_name}」的{}（{evidence}），可能包含账号配置、聊天记录或个人数据，默认拦截",
                    role.label()
                ),
                review_hint: "请先确认无需保留该软件配置或个人数据，如确需清理需显式放行高风险路径".to_string(),
                allowed_by_default: false,
            }
        }
        AttributionRole::CacheAndLogs => CleanupRiskAssessment {
            path: path.to_string(),
            risk_level: CleanupRiskLevel::LowRegenerable,
            risk_label: CleanupRiskLevel::LowRegenerable.label().to_string(),
            code: "APP_CACHE_REGENERABLE".to_string(),
            owner_label,
            reason: format!("属于应用「{app_name}」的缓存或日志目录（{evidence}），清理后可自动重建"),
            review_hint: "建议先关闭对应软件后移入回收站，以免文件被占用".to_string(),
            allowed_by_default: true,
        },
        AttributionRole::Installer | AttributionRole::Shortcut => CleanupRiskAssessment {
            path: path.to_string(),
            risk_level: CleanupRiskLevel::MediumReview,
            risk_label: CleanupRiskLevel::MediumReview.label().to_string(),
            code: "APP_AUXILIARY_REVIEW".to_string(),
            owner_label,
            reason: format!("关联到应用「{app_name}」的{}（{evidence}）", role.label()),
            review_hint: "请核对软件已安装就绪且不再需要该安装包或快捷方式".to_string(),
            allowed_by_default: true,
        },
    }
}

fn assess_non_app(
    path: &str,
    category: NonAppCategory,
    reason: &str,
) -> CleanupRiskAssessment {
    let owner_label = format!("非应用 · {}", category.label());
    match category {
        NonAppCategory::SystemAndRuntimes => CleanupRiskAssessment {
            path: path.to_string(),
            risk_level: CleanupRiskLevel::Forbidden,
            risk_label: CleanupRiskLevel::Forbidden.label().to_string(),
            code: "SYSTEM_RUNTIME_FORBIDDEN".to_string(),
            owner_label,
            reason: format!("归类为「系统与运行时文件」（{reason}），禁止通过清理工具移除"),
            review_hint: "系统或共享依赖组件，请勿删除".to_string(),
            allowed_by_default: false,
        },
        NonAppCategory::SourceAndGitRepos
        | NonAppCategory::PersonalDocuments
        | NonAppCategory::MediaAssets
        | NonAppCategory::GameDataAndSaves => CleanupRiskAssessment {
            path: path.to_string(),
            risk_level: CleanupRiskLevel::HighProtected,
            risk_label: CleanupRiskLevel::HighProtected.label().to_string(),
            code: "PERSONAL_ASSET_PROTECTED".to_string(),
            owner_label,
            reason: format!(
                "归类为个人重要资产「{}」（{reason}），默认高风险保护拦截",
                category.label()
            ),
            review_hint: category.cleanability_hint().to_string(),
            allowed_by_default: false,
        },
        NonAppCategory::TempAndCache => CleanupRiskAssessment {
            path: path.to_string(),
            risk_level: CleanupRiskLevel::LowRegenerable,
            risk_label: CleanupRiskLevel::LowRegenerable.label().to_string(),
            code: "TEMP_CACHE_REGENERABLE".to_string(),
            owner_label,
            reason: format!("归类为再生型「临时与缓存文件」（{reason}）"),
            review_hint: category.cleanability_hint().to_string(),
            allowed_by_default: true,
        },
        NonAppCategory::OrphanedAppResidue
        | NonAppCategory::InstallersAndImages
        | NonAppCategory::Archives
        | NonAppCategory::ScriptsAndConfigs
        | NonAppCategory::Uncategorized => CleanupRiskAssessment {
            path: path.to_string(),
            risk_level: CleanupRiskLevel::MediumReview,
            risk_label: CleanupRiskLevel::MediumReview.label().to_string(),
            code: "NON_APP_REVIEW_REQUIRED".to_string(),
            owner_label,
            reason: format!("归类为「{}」（{reason}），建议核对后移入回收站", category.label()),
            review_hint: category.cleanability_hint().to_string(),
            allowed_by_default: true,
        },
    }
}

fn assess_by_path_heuristics(raw: &str, path: &Path) -> CleanupRiskAssessment {
    let name_low = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let ext_low = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let personal_exts = [
        "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "md", "txt", "rtf", "epub", "psd",
        "ai", "fig", "blend", "fbx", "jpg", "jpeg", "png", "webp", "raw", "mp4", "mkv", "mov",
        "mp3", "flac", "wav", "rs", "py", "ts", "tsx", "js", "cs", "cpp", "c", "h", "go", "java",
        "sav", "save",
    ];
    if personal_exts.contains(&ext_low.as_str()) {
        return CleanupRiskAssessment {
            path: raw.to_string(),
            risk_level: CleanupRiskLevel::HighProtected,
            risk_label: CleanupRiskLevel::HighProtected.label().to_string(),
            code: "PERSONAL_FILE_EXT_PROTECTED".to_string(),
            owner_label: format!("未扫描个人资产（.{ext_low}）"),
            reason: format!("扩展名 .{ext_low} 属于个人文档/素材/源码类文件，默认高风险保护拦截"),
            review_hint: "请人工核实内容确实无用，必要时在预览中显式放行高风险路径".to_string(),
            allowed_by_default: false,
        };
    }

    let cache_exts = ["tmp", "temp", "log", "dmp", "bak", "old", "crdownload", "part"];
    let cache_name_hit = name_low.contains("cache")
        || name_low.contains("temp")
        || name_low == "logs"
        || name_low.contains("crashdumps")
        || name_low.contains("shadercache");
    if cache_exts.contains(&ext_low.as_str()) || cache_name_hit {
        return CleanupRiskAssessment {
            path: raw.to_string(),
            risk_level: CleanupRiskLevel::LowRegenerable,
            risk_label: CleanupRiskLevel::LowRegenerable.label().to_string(),
            code: "HEURISTIC_CACHE_OR_TEMP".to_string(),
            owner_label: "临时/缓存/日志特征项".to_string(),
            reason: "路径名称或扩展名命中临时文件、日志或缓存特征，通常可安全移入回收站"
                .to_string(),
            review_hint: "将安全移入 Windows 回收站，随时可还原".to_string(),
            allowed_by_default: true,
        };
    }

    CleanupRiskAssessment {
        path: raw.to_string(),
        risk_level: CleanupRiskLevel::MediumReview,
        risk_label: CleanupRiskLevel::MediumReview.label().to_string(),
        code: "UNSCANNED_REVIEW_REQUIRED".to_string(),
        owner_label: "未命中已知软件归属".to_string(),
        reason: "路径未在当前扫描清册中命中应用本体或个人资产，请核对内容后确认移入回收站"
            .to_string(),
        review_hint: "建议先确认目录内无个人资料，清理后可在 Windows 回收站还原".to_string(),
        allowed_by_default: true,
    }
}

/// 检查目标目录本身或其直接一级子目录是否包含 `.git` 仓库或外置/裸 Git 目录标志
fn contains_git_repository(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    if path.join(".git").exists() || is_bare_or_external_git_dir(path) {
        return true;
    }
    let Ok(rd) = std::fs::read_dir(path) else {
        return false;
    };
    for entry in rd.flatten().take(64) {
        let p = entry.path();
        if p.is_dir() && (p.join(".git").exists() || is_bare_or_external_git_dir(&p)) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FileSample, FileUnit, ScanRootKind, UserRules};
    use crate::scanner::recompute_report;
    use tempfile::TempDir;

    #[test]
    fn risk_classifier_covers_all_four_levels_and_git_protection() {
        let tmp = TempDir::new().unwrap();
        let app_dir = tmp.path().join("InstalledApp");
        let git_repo = tmp.path().join("MyProject");
        let cache_dir = tmp.path().join("ShaderCache");
        let orphan_dir = tmp.path().join("OldToolResidue");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::create_dir_all(git_repo.join(".git")).unwrap();
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::create_dir_all(&orphan_dir).unwrap();

        let mut guard = PathSafetyGuard::new_base();
        guard.add_protected_app_dir(&app_dir.to_string_lossy());

        let orphan_unit = FileUnit {
            id: normalize_path_key(&orphan_dir.to_string_lossy()),
            name: "OldToolResidue".to_string(),
            path: orphan_dir.to_string_lossy().into_owned(),
            is_dir: true,
            root_kind: ScanRootKind::AppDataLocal,
            root_label: ScanRootKind::AppDataLocal.label().to_string(),
            size_bytes: 50 * 1024 * 1024,
            file_count: 5,
            dir_count: 1,
            modified_timestamp: Some(1_700_000_000),
            dominant_extension: Some("dat".to_string()),
            extension_counts: vec![("dat".to_string(), 5)],
            top_files: vec![FileSample {
                relative_path: "a.dat".to_string(),
                size_bytes: 50 * 1024 * 1024,
                extension: "dat".to_string(),
            }],
            git_info: None,
            pe_product_name: None,
            pe_company_name: None,
            has_executable: false,
            has_cache_or_log_signals: false,
            has_save_data_signals: false,
            has_credential_signals: false,
            has_access_denied: false,
            ownership: FileOwnership::NonApp {
                category: NonAppCategory::OrphanedAppResidue,
                confidence: 85,
                reason: "卸载遗留".to_string(),
                associated_app: None,
            },
        };
        let report = recompute_report(vec![], vec![orphan_unit], &[], &UserRules::default(), vec![], 1);

        // 1. Forbidden：系统目录 & 已安装应用目录
        let r_sys = assess_cleanup_risk(r"C:\Windows\System32\drivers", &guard, Some(&report));
        assert_eq!(r_sys.risk_level, CleanupRiskLevel::Forbidden);
        assert!(!r_sys.allowed_by_default);

        let r_app = assess_cleanup_risk(&app_dir.to_string_lossy(), &guard, Some(&report));
        assert_eq!(r_app.risk_level, CleanupRiskLevel::Forbidden);

        // 2. HighProtected：含 .git 的源码工程、外置裸 Git 目录 & 个人 PDF
        let r_git = assess_cleanup_risk(&git_repo.to_string_lossy(), &guard, Some(&report));
        assert_eq!(r_git.risk_level, CleanupRiskLevel::HighProtected);
        assert!(!r_git.allowed_by_default);

        let ext_git = tmp.path().join(".agents-git");
        std::fs::create_dir_all(ext_git.join("objects")).unwrap();
        std::fs::create_dir_all(ext_git.join("refs")).unwrap();
        std::fs::write(ext_git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let r_ext_git = assess_cleanup_risk(&ext_git.to_string_lossy(), &guard, Some(&report));
        assert_eq!(r_ext_git.risk_level, CleanupRiskLevel::HighProtected);
        assert_eq!(r_ext_git.code, "GIT_REPOSITORY_PROTECTED");
        assert!(!r_ext_git.allowed_by_default);

        let r_pdf = assess_cleanup_risk(
            &tmp.path().join("contract.pdf").to_string_lossy(),
            &guard,
            Some(&report),
        );
        assert_eq!(r_pdf.risk_level, CleanupRiskLevel::HighProtected);

        // 3. MediumReview：孤立软件残留
        let r_orphan = assess_cleanup_risk(&orphan_dir.to_string_lossy(), &guard, Some(&report));
        assert_eq!(r_orphan.risk_level, CleanupRiskLevel::MediumReview);
        assert!(r_orphan.allowed_by_default);

        // 4. LowRegenerable：缓存目录
        let r_cache = assess_cleanup_risk(&cache_dir.to_string_lossy(), &guard, Some(&report));
        assert_eq!(r_cache.risk_level, CleanupRiskLevel::LowRegenerable);
        assert!(r_cache.allowed_by_default);
    }
}
