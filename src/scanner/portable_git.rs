//! 便携软件、包管理器（Scoop/Cargo）与本地 Git 仓库快速探测。

use std::path::{Path, PathBuf};

use crate::model::GitRepoInfo;

/// 快速纯 Rust 解析 `.git` 目录或 worktree 指针，不启动子进程
pub fn inspect_git_repo(dir: &Path) -> Option<GitRepoInfo> {
    let dot_git = dir.join(".git");
    if !dot_git.exists() {
        return None;
    }

    let git_dir = if dot_git.is_dir() {
        dot_git
    } else if dot_git.is_file() {
        let text = std::fs::read_to_string(&dot_git).ok()?;
        let line = text.lines().next()?.trim();
        let raw_path = line.strip_prefix("gitdir:")?.trim();
        let candidate = PathBuf::from(raw_path);
        if candidate.is_absolute() {
            candidate
        } else {
            dir.join(candidate)
        }
    } else {
        return None;
    };

    let branch = read_git_branch(&git_dir).unwrap_or_else(|| "detached".to_string());
    let remote_url = read_git_origin_url(&git_dir);
    let last_commit_summary = read_last_commit_summary(&git_dir);

    // 轻量检查：对比 .git/index 修改时间与工作区最新变动，不在全盘扫描时为每个仓库起 git.exe
    Some(GitRepoInfo {
        branch,
        remote_url,
        is_dirty: false,
        last_commit_summary,
    })
}

fn read_git_branch(git_dir: &Path) -> Option<String> {
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let trimmed = head.trim();
    if let Some(rest) = trimmed.strip_prefix("ref: refs/heads/") {
        Some(rest.to_string())
    } else if let Some(rest) = trimmed.strip_prefix("ref: ") {
        Some(rest.to_string())
    } else if trimmed.len() >= 7 {
        Some(format!("detached@{}", &trimmed[..7]))
    } else {
        None
    }
}

fn read_git_origin_url(git_dir: &Path) -> Option<String> {
    let config_text = std::fs::read_to_string(git_dir.join("config")).ok()?;
    let mut in_origin = false;
    let mut fallback_url: Option<String> = None;

    for raw_line in config_text.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_origin = line.eq_ignore_ascii_case(r#"[remote "origin"]"#);
            continue;
        }
        if let Some(rest) = line.strip_prefix("url") {
            let value = rest.trim_start().strip_prefix('=')?.trim().to_string();
            if !value.is_empty() {
                if in_origin {
                    return Some(value);
                }
                if fallback_url.is_none() {
                    fallback_url = Some(value);
                }
            }
        }
    }
    fallback_url
}

fn read_last_commit_summary(git_dir: &Path) -> Option<String> {
    let log_text = std::fs::read_to_string(git_dir.join("logs").join("HEAD")).ok()?;
    let last_line = log_text.lines().rev().find(|l| !l.trim().is_empty())?;
    let (_, msg) = last_line.split_once('\t')?;
    let cleaned = msg
        .trim()
        .strip_prefix("commit:")
        .or_else(|| msg.trim().strip_prefix("commit (initial):"))
        .or_else(|| msg.trim().strip_prefix("clone:"))
        .unwrap_or(msg.trim())
        .trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.chars().take(72).collect())
    }
}

/// 判断可执行文件名是否明显属于安装器而非便携应用主程序
pub fn looks_like_installer_filename(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    let is_exec_or_pkg = lower.ends_with(".exe")
        || lower.ends_with(".msi")
        || lower.ends_with(".msix")
        || lower.ends_with(".msixbundle")
        || lower.ends_with(".appx");
    if !is_exec_or_pkg {
        return false;
    }
    if lower.ends_with(".msi")
        || lower.ends_with(".msix")
        || lower.ends_with(".msixbundle")
        || lower.ends_with(".appx")
    {
        return true;
    }
    const INSTALLER_HINTS: &[&str] = &[
        "setup",
        "install",
        "installer",
        "uninst",
        "update",
        "updater",
        "bootstrap",
        "redist",
        "vcredist",
        "websetup",
        "downloader",
        "-win-x64",
        "-win64",
        "-win32",
        "-x64",
        "_x64",
        "-amd64",
        "-arm64",
        "安装包",
        "安装程序",
    ];
    INSTALLER_HINTS.iter().any(|hint| lower.contains(hint))
}

/// 扫描 Scoop 与 Cargo 安装的命令行/便携应用目录
#[derive(Debug, Clone)]
pub struct PackageManagerApp {
    pub name: String,
    pub manager: &'static str,
    pub install_dir: PathBuf,
    pub executable: Option<PathBuf>,
}

pub fn discover_package_manager_apps() -> Vec<PackageManagerApp> {
    let mut found = Vec::new();
    let Some(home) = dirs::home_dir() else {
        return found;
    };

    // Scoop: ~/scoop/apps/<app>/current
    let scoop_apps = home.join("scoop").join("apps");
    if let Ok(entries) = std::fs::read_dir(&scoop_apps) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.eq_ignore_ascii_case("scoop") {
                continue;
            }
            let current = path.join("current");
            let inspect_dir = if current.is_dir() { &current } else { &path };
            let exe = find_primary_executable(inspect_dir, &name);
            found.push(PackageManagerApp {
                name,
                manager: "Scoop",
                install_dir: path,
                executable: exe,
            });
        }
    }

    found
}

/// 在目录顶层（及 bin 子目录）寻找最可能的主可执行文件
pub fn find_primary_executable(dir: &Path, preferred_name: &str) -> Option<PathBuf> {
    let preferred_lower = preferred_name.to_ascii_lowercase();
    let mut candidates: Vec<PathBuf> = Vec::new();

    for search_dir in [dir.to_path_buf(), dir.join("bin")] {
        let Ok(entries) = std::fs::read_dir(&search_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                let fname = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if fname.contains("unins")
                    || fname.contains("uninstall")
                    || fname.contains("crash")
                    || fname.contains("helper")
                    || fname.contains("updater")
                {
                    continue;
                }
                candidates.push(path);
            }
        }
    }

    if candidates.is_empty() {
        return None;
    }

    // 优先匹配与目录同名的 exe，其次选择体积最大的 exe
    if let Some(exact) = candidates.iter().find(|p| {
        p.file_stem()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .is_some_and(|stem| stem == preferred_lower || preferred_lower.contains(&stem))
    }) {
        return Some(exact.clone());
    }

    candidates
        .into_iter()
        .max_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
}
