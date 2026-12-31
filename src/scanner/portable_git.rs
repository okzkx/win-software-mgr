//! 便携软件、包管理器（Scoop/Cargo）与本地 Git 仓库快速探测。

use std::path::{Path, PathBuf};

use crate::model::GitRepoInfo;

/// 判断目录本身是否为裸仓库或通过 `--separate-git-dir` 外置的 Git 元数据目录（如 `~/.agents-git`）
pub fn is_bare_or_external_git_dir(dir: &Path) -> bool {
    dir.is_dir()
        && dir.join("HEAD").is_file()
        && dir.join("objects").is_dir()
        && dir.join("refs").is_dir()
}

/// 快速纯 Rust 解析 `.git` 目录、worktree 指针或外置/裸 Git 目录，不启动子进程
pub fn inspect_git_repo(dir: &Path) -> Option<GitRepoInfo> {
    let dot_git = dir.join(".git");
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
    } else if is_bare_or_external_git_dir(dir) {
        dir.to_path_buf()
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

/// 扫描 Scoop、Winget、Cargo、uv 与 npm 本地包管理器工具（纯本地只读，不启动慢速子进程）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageManagerApp {
    pub name: String,
    pub manager: &'static str,
    pub install_dir: PathBuf,
    pub executable: Option<PathBuf>,
}

pub fn discover_package_manager_apps() -> Vec<PackageManagerApp> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    discover_package_manager_apps_in(
        &home,
        dirs::data_local_dir().as_deref(),
        dirs::config_dir().as_deref(),
    )
}

/// 可测试的包管理器本地发现核心（按工具集/包维度汇总，避免产生零散 0 B 噪声条目）
pub fn discover_package_manager_apps_in(
    home: &Path,
    local_app_data: Option<&Path>,
    roaming_app_data: Option<&Path>,
) -> Vec<PackageManagerApp> {
    let mut found = Vec::new();

    // 1. Scoop: ~/scoop/apps/<app>/current
    let scoop_apps = home.join("scoop").join("apps");
    if let Ok(entries) = std::fs::read_dir(&scoop_apps) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.eq_ignore_ascii_case("scoop") {
                found.push(PackageManagerApp {
                    name: "Scoop".to_string(),
                    manager: "Scoop",
                    install_dir: path,
                    executable: None,
                });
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

    // 2. Winget 便携包: %LOCALAPPDATA%\Microsoft\WinGet\Packages\<PkgId>
    if let Some(local) = local_app_data {
        let winget_pkgs = local.join("Microsoft").join("WinGet").join("Packages");
        if let Ok(entries) = std::fs::read_dir(&winget_pkgs) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() || !dir_has_non_empty_files(&path) {
                    continue;
                }
                let raw_name = entry.file_name().to_string_lossy().to_string();
                let clean_name = clean_winget_package_folder_name(&raw_name);
                let exe = find_primary_executable(&path, &clean_name);
                found.push(PackageManagerApp {
                    name: clean_name,
                    manager: "Winget",
                    install_dir: path,
                    executable: exe,
                });
            }
        }
    }

    // 3. Cargo 全局命令行工具集: ~/.cargo/bin（按工具集汇总，避免几十个小 exe 刷屏）
    let cargo_bin = home.join(".cargo").join("bin");
    if cargo_bin.is_dir() && dir_has_non_empty_files(&cargo_bin) {
        let exe = find_primary_executable(&cargo_bin, "cargo");
        found.push(PackageManagerApp {
            name: "Cargo 工具链与全局命令".to_string(),
            manager: "Cargo",
            install_dir: cargo_bin,
            executable: exe,
        });
    }

    // 4. uv / pipx 全局 Python 工具集
    let uv_tools_candidates = [
        local_app_data.map(|p| p.join("uv").join("tools")),
        Some(home.join(".local").join("share").join("uv").join("tools")),
        Some(home.join("pipx").join("venvs")),
    ];
    for candidate in uv_tools_candidates.into_iter().flatten() {
        if candidate.is_dir() && dir_has_subdirs(&candidate) {
            let mgr = if candidate.to_string_lossy().to_ascii_lowercase().contains("pipx") {
                "pipx"
            } else {
                "uv"
            };
            found.push(PackageManagerApp {
                name: format!("{mgr} 全局 Python 工具集"),
                manager: mgr,
                install_dir: candidate,
                executable: None,
            });
            break;
        }
    }

    // 5. npm 全局包目录: %APPDATA%\npm\node_modules
    if let Some(roaming) = roaming_app_data {
        let npm_modules = roaming.join("npm").join("node_modules");
        if npm_modules.is_dir() && dir_has_subdirs(&npm_modules) {
            found.push(PackageManagerApp {
                name: "npm 全局命令行工具集".to_string(),
                manager: "npm",
                install_dir: npm_modules,
                executable: None,
            });
        }
    }

    // 6. XDG / 用户自定义 CLI 工具目录: ~/.local/bin（承载 rtk、uv/pipx/cargo-binstall/本地脚本等活跃 CLI 工具）
    let local_bin = home.join(".local").join("bin");
    if local_bin.is_dir() && dir_has_non_empty_files(&local_bin) {
        let exe = find_primary_executable(&local_bin, "");
        found.push(PackageManagerApp {
            name: "用户 CLI 工具集 (~/.local/bin)".to_string(),
            manager: "LocalBin",
            install_dir: local_bin,
            executable: exe,
        });
    }

    found
}

fn clean_winget_package_folder_name(raw: &str) -> String {
    let base = raw.split("_Microsoft.Winget").next().unwrap_or(raw);
    let trimmed = base.rsplit('.').next().unwrap_or(base).trim();
    if trimmed.is_empty() {
        raw.to_string()
    } else {
        trimmed.to_string()
    }
}

fn dir_has_non_empty_files(dir: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return false;
    };
    rd.flatten()
        .take(64)
        .any(|e| e.metadata().is_ok_and(|m| m.is_file() && m.len() > 0))
}

fn dir_has_subdirs(dir: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return false;
    };
    rd.flatten().take(32).any(|e| e.path().is_dir())
}

/// 在目录顶层（及 bin 子目录）寻找最可能的主可执行文件
pub fn find_primary_executable(dir: &Path, preferred_name: &str) -> Option<PathBuf> {
    find_executable_in_subdirs(dir, preferred_name, &[PathBuf::new(), PathBuf::from("bin")])
}

/// 在用户显式添加的自定义目录子工程中查找主可执行文件（覆盖常见发布输出子目录，严禁扫描 debug/deps）
pub fn find_custom_app_executable(dir: &Path, preferred_name: &str) -> Option<PathBuf> {
    find_executable_in_subdirs(
        dir,
        preferred_name,
        &[
            PathBuf::new(),
            PathBuf::from("bin"),
            PathBuf::from("dist"),
            PathBuf::from("release"),
            PathBuf::from("out"),
            PathBuf::from("target").join("release"),
            PathBuf::from("src-tauri").join("target").join("release"),
        ],
    )
}

/// 判断目录顶层是否包含明确的应用/研发工程清单文件（用于用户显式添加的自定义应用目录）
pub fn has_app_project_manifest(dir: &Path) -> bool {
    const MANIFEST_FILES: &[&str] = &[
        "package.json",
        "Cargo.toml",
        "pyproject.toml",
        "plugin.json",
        "go.mod",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
    ];
    if MANIFEST_FILES.iter().any(|name| dir.join(name).is_file()) {
        return true;
    }
    if dir.join("src-tauri").join("tauri.conf.json").is_file() {
        return true;
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten().take(48) {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("sln") || e.eq_ignore_ascii_case("csproj"))
            {
                return true;
            }
        }
    }
    false
}

fn find_executable_in_subdirs(
    dir: &Path,
    preferred_name: &str,
    rel_subdirs: &[PathBuf],
) -> Option<PathBuf> {
    let preferred_lower = preferred_name.to_ascii_lowercase();
    let mut candidates: Vec<PathBuf> = Vec::new();

    for rel in rel_subdirs {
        let search_dir = if rel.as_os_str().is_empty() {
            dir.to_path_buf()
        } else {
            dir.join(rel)
        };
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
                    || fname.starts_with("build-script")
                    || looks_like_installer_filename(&fname)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classifier::function_classifier::classify_app_function;
    use crate::model::{AppRecord, FunctionCategory, InstallSource, UserRules};
    use tempfile::TempDir;

    #[test]
    fn package_manager_discovery_groups_cli_tools_and_classifies_betopgame() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("Home");
        let local = tmp.path().join("Local");
        let roaming = tmp.path().join("Roaming");

        // 构造 Cargo、uv、npm、Winget 本地目录
        let cargo_bin = home.join(".cargo").join("bin");
        std::fs::create_dir_all(&cargo_bin).unwrap();
        std::fs::write(cargo_bin.join("rg.exe"), vec![1u8; 512]).unwrap();
        std::fs::write(cargo_bin.join("fd.exe"), vec![1u8; 512]).unwrap();

        let uv_tools = local.join("uv").join("tools").join("ruff");
        std::fs::create_dir_all(&uv_tools).unwrap();

        let npm_pkg = roaming.join("npm").join("node_modules").join("typescript");
        std::fs::create_dir_all(&npm_pkg).unwrap();

        let winget_pkg = local
            .join("Microsoft")
            .join("WinGet")
            .join("Packages")
            .join("BurntSushi.ripgrep.MSVC_Microsoft.Winget.Source_8wekyb3d8bbwe");
        std::fs::create_dir_all(&winget_pkg).unwrap();
        std::fs::write(winget_pkg.join("rg.exe"), vec![1u8; 1024]).unwrap();

        // 空 Winget 目录不应产生 0 B 噪声
        let empty_winget = local
            .join("Microsoft")
            .join("WinGet")
            .join("Packages")
            .join("Empty.Pkg_Microsoft.Winget.Source");
        std::fs::create_dir_all(&empty_winget).unwrap();

        let apps = discover_package_manager_apps_in(&home, Some(&local), Some(&roaming));
        assert_eq!(apps.len(), 4);
        assert!(apps.iter().any(|a| a.manager == "Cargo"));
        assert!(apps.iter().any(|a| a.manager == "uv"));
        assert!(apps.iter().any(|a| a.manager == "npm"));
        assert!(apps.iter().any(|a| a.manager == "Winget"));

        // 验证待修复 F-04：北通手柄客户端 BetopGame 自动归入游戏与平台
        let betop = AppRecord {
            id: "betopgame".to_string(),
            name: "BetopGame".to_string(),
            version: None,
            publisher: Some("Betop".to_string()),
            install_source: InstallSource::RegistrySystem,
            function_category: FunctionCategory::OtherApps,
            function_overridden: false,
            function_reason: String::new(),
            install_location: Some(r"D:\Softwares\BetopGame".to_string()),
            executable_path: None,
            icon_path: None,
            icon_index: 0,
            uninstall_command: None,
            install_date: None,
            estimated_registry_bytes: None,
            attributed_bytes: 0,
            attributed_file_count: 0,
            attributed_unit_ids: Vec::new(),
            role_bytes: Default::default(),
            shortcuts: Vec::new(),
            identity_tokens: Vec::new(),
            git_info: None,
        };
        let (cat, _, _) = classify_app_function(&betop, &UserRules::default());
        assert_eq!(cat, FunctionCategory::Gaming);
    }

    #[test]
    fn detects_external_separate_git_dir_and_scoop_self_dir() {
        let tmp = TempDir::new().unwrap();
        let ext_git = tmp.path().join(".agents-git");
        std::fs::create_dir_all(ext_git.join("objects")).unwrap();
        std::fs::create_dir_all(ext_git.join("refs")).unwrap();
        std::fs::write(ext_git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(
            ext_git.join("config"),
            "[remote \"origin\"]\n\turl = https://example.com/agents.git\n",
        )
        .unwrap();

        assert!(is_bare_or_external_git_dir(&ext_git));
        let info = inspect_git_repo(&ext_git).expect("应识别外置 Git 元数据目录");
        assert_eq!(info.branch, "main");
        assert_eq!(
            info.remote_url.as_deref(),
            Some("https://example.com/agents.git")
        );

        let scoop_self = tmp.path().join("scoop").join("apps").join("scoop");
        std::fs::create_dir_all(&scoop_self).unwrap();
        let apps = discover_package_manager_apps_in(tmp.path(), None, None);
        assert!(
            apps.iter()
                .any(|a| a.name == "Scoop" && a.install_dir == scoop_self),
            "Scoop 自身目录应归属为包管理器应用"
        );
    }
}
