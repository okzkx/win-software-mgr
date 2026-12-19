//! 非应用文件分类器：把不属于任何已安装应用的目录与文件合理划分为 11 个语义类别。

use crate::catalog::{KNOWN_SYSTEM_DIR_NAMES, KNOWN_TEMP_AND_CACHE_DIR_NAMES};
use crate::format::normalize_path_key;
use crate::model::{FileOwnership, FileUnit, NonAppCategory, ScanRootKind, UserRules};
use crate::scanner::portable_git::looks_like_installer_filename;

const DOC_EXTENSIONS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "md", "markdown", "txt", "csv", "tsv",
    "epub", "mobi", "azw3", "rtf", "odt", "ods", "odp", "xmind", "one", "chm", "djvu", "tex",
];

const MEDIA_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "bmp", "svg", "ico", "tif", "tiff", "heic", "avif",
    "raw", "cr2", "nef", "dng", "psd", "psb", "ai", "eps", "exr", "hdr", "tga", "dds", "mp4",
    "mkv", "avi", "mov", "webm", "flv", "wmv", "m4v", "ts", "mp3", "flac", "wav", "ogg", "m4a",
    "aac", "wma", "opus", "fbx", "obj", "glb", "gltf", "blend", "max", "ma", "mb", "stl", "3ds",
];

const ARCHIVE_EXTENSIONS: &[&str] = &[
    "zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "xz", "zst", "lz4", "lzma", "cab", "jar",
    "war", "whl", "nupkg", "vsix",
];

const INSTALLER_OR_IMAGE_EXTENSIONS: &[&str] = &[
    "msi", "msix", "msixbundle", "appx", "appxbundle", "msp", "iso", "img", "vhd", "vhdx", "wim",
    "esd", "dmg",
];

const CODE_EXTENSIONS: &[&str] = &[
    "rs", "py", "ts", "tsx", "js", "jsx", "mjs", "cjs", "cs", "cpp", "cc", "cxx", "c", "h", "hpp",
    "go", "java", "kt", "swift", "rb", "php", "lua", "vue", "svelte", "html", "css", "scss",
    "less", "sql", "graphql", "proto", "hlsl", "glsl", "wgsl", "shader", "cmake", "sln", "csproj",
    "vcxproj",
];

const TEMP_EXTENSIONS: &[&str] = &[
    "tmp", "temp", "log", "dmp", "mdmp", "etl", "bak", "old", "orig", "crdownload", "part",
    "download", "cache", "chk", "swp",
];

const SYSTEM_EXTENSIONS: &[&str] = &[
    "dll", "sys", "drv", "ocx", "cpl", "ttf", "otf", "ttc", "fon", "cat", "inf", "mui", "winmd",
    "tlb", "lib", "pdb", "manifest",
];

const GAME_EXTENSIONS: &[&str] = &[
    "sav", "save", "pak", "vpk", "unitypackage", "uasset", "umap", "wad", "esp", "esm", "bsa",
    "ba2", "mcworld", "mcpack", "rpf", "bmd", "gma", "rom", "nsp", "xci", "cia",
];

const SCRIPT_AND_CONFIG_EXTENSIONS: &[&str] = &[
    "ps1", "psm1", "bat", "cmd", "sh", "zsh", "bash", "vbs", "wsf", "reg", "ini", "cfg", "conf",
    "toml", "yaml", "yml", "json", "jsonc", "xml", "plist", "env", "properties", "lnk", "url",
    "pem", "crt", "cer", "key", "pub", "ovpn", "rdp",
];

/// 为未归属到任何已安装应用的 FileUnit 进行语义分类
pub fn classify_non_app_unit(unit: &FileUnit, rules: &UserRules) -> FileOwnership {
    let unit_key = normalize_path_key(&unit.path);
    let lower_name = unit.name.to_ascii_lowercase();

    // 1. 用户路径覆盖规则
    if let Some(&cat) = rules.path_non_app_overrides.get(&unit_key) {
        return FileOwnership::NonApp {
            category: cat,
            confidence: 100,
            reason: "由用户手动分类规则指定".to_string(),
        };
    }

    // 2. 用户扩展名覆盖规则
    if let Some(ext) = &unit.dominant_extension
        && let Some(&cat) = rules.extension_non_app_overrides.get(ext)
    {
        return FileOwnership::NonApp {
            category: cat,
            confidence: 96,
            reason: format!("由用户扩展名规则（.{ext}）指定"),
        };
    }

    // 3. 本地 Git 仓库（高价值开发资产，优先识别）
    if let Some(git) = &unit.git_info {
        let detail = match &git.remote_url {
            Some(url) => format!("Git 仓库（分支 {}，远端 {}）", git.branch, url),
            None => format!("本地 Git 仓库（分支 {}）", git.branch),
        };
        return FileOwnership::NonApp {
            category: NonAppCategory::SourceAndGitRepos,
            confidence: 98,
            reason: detail,
        };
    }

    // 4. 明确的临时文件、崩溃转储与着色器缓存
    if KNOWN_TEMP_AND_CACHE_DIR_NAMES.contains(&lower_name.as_str())
        || lower_name.contains("cache")
        || lower_name.contains("crashdump")
        || lower_name.contains("shadercache")
        || (!unit.is_dir
            && unit
                .dominant_extension
                .as_deref()
                .is_some_and(|e| TEMP_EXTENSIONS.contains(&e)))
    {
        return FileOwnership::NonApp {
            category: NonAppCategory::TempAndCache,
            confidence: 92,
            reason: if unit.is_dir {
                format!("目录名 “{}” 属于系统或软件临时缓存/日志区", unit.name)
            } else {
                format!(
                    "临时/缓存/日志类型文件（.{}）",
                    unit.dominant_extension.as_deref().unwrap_or("tmp")
                )
            },
        };
    }

    // 5. Windows 系统组件与底层运行库
    if is_known_system_unit(unit, &lower_name) {
        return FileOwnership::NonApp {
            category: NonAppCategory::SystemAndRuntimes,
            confidence: 90,
            reason: format!(
                "位于 {} 的系统组件、字体或公共运行库文件",
                unit.root_label
            ),
        };
    }

    // 6. 安装包与磁盘镜像（未关联到已安装应用）
    if !unit.is_dir
        && (looks_like_installer_filename(&unit.name)
            || unit
                .dominant_extension
                .as_deref()
                .is_some_and(|e| INSTALLER_OR_IMAGE_EXTENSIONS.contains(&e)))
    {
        return FileOwnership::NonApp {
            category: NonAppCategory::InstallersAndImages,
            confidence: 93,
            reason: "独立的软件安装包或镜像文件，未匹配到当前已安装应用".to_string(),
        };
    }

    // 7. 位于 AppData / ProgramData / Program Files 且未匹配到任何已安装应用的目录 → 孤立软件残留
    if unit.is_dir
        && (unit.root_kind.is_app_data_root()
            || unit.root_kind.is_install_root()
            || unit.root_kind == ScanRootKind::UserDotDir)
    {
        let evidence = if unit.has_cache_or_log_signals {
            format!(
                "位于 {} 且包含缓存/日志结构，但未匹配到当前已安装应用",
                unit.root_label
            )
        } else if unit.has_executable {
            format!(
                "位于 {} 包含可执行程序，但未在注册表中找到对应卸载项",
                unit.root_label
            )
        } else {
            format!(
                "位于 {} 的孤立目录，未关联到任何当前已安装软件",
                unit.root_label
            )
        };
        return FileOwnership::NonApp {
            category: NonAppCategory::OrphanedAppResidue,
            confidence: if unit.has_cache_or_log_signals { 86 } else { 78 },
            reason: evidence,
        };
    }

    // 7.5 位于 AppData / ProgramData 顶层的零散残留数据文件（如 GUID 文件、.dat/.db/.pol/.resmoncfg）
    if !unit.is_dir && unit.root_kind.is_app_data_root() {
        let is_guid_or_hash = (lower_name.starts_with('{') && lower_name.ends_with('}'))
            || (lower_name.len() == 32 && lower_name.chars().all(|c| c.is_ascii_hexdigit()));
        if is_guid_or_hash || lower_name.ends_with(".pol") || lower_name.ends_with(".resmoncfg") {
            return FileOwnership::NonApp {
                category: NonAppCategory::SystemAndRuntimes,
                confidence: 82,
                reason: format!("位于 {} 的系统配置或注册标记文件", unit.root_label),
            };
        }
        return FileOwnership::NonApp {
            category: NonAppCategory::OrphanedAppResidue,
            confidence: 76,
            reason: format!("位于 {} 的零散应用数据文件，未关联到已安装软件", unit.root_label),
        };
    }

    // 8. 游戏数据与存档目录/文件
    if is_game_data_unit(unit, &lower_name) {
        return FileOwnership::NonApp {
            category: NonAppCategory::GameDataAndSaves,
            confidence: 85,
            reason: "命中游戏存档、模组或资源包特征".to_string(),
        };
    }

    // 9. 按主导扩展名（单文件或目录内最常见文件类型）判定语义类别
    if let Some(ext) = unit.dominant_extension.as_deref() {
        if CODE_EXTENSIONS.contains(&ext) {
            return FileOwnership::NonApp {
                category: NonAppCategory::SourceAndGitRepos,
                confidence: 86,
                reason: format!("以源代码文件（.{ext}）为主"),
            };
        }
        if DOC_EXTENSIONS.contains(&ext) {
            return FileOwnership::NonApp {
                category: NonAppCategory::PersonalDocuments,
                confidence: 90,
                reason: format!("个人文档与办公资料（.{ext}）"),
            };
        }
        if MEDIA_EXTENSIONS.contains(&ext) {
            return FileOwnership::NonApp {
                category: NonAppCategory::MediaAssets,
                confidence: 90,
                reason: format!("图片、视频、音频或 3D 创作素材（.{ext}）"),
            };
        }
        if ARCHIVE_EXTENSIONS.contains(&ext) {
            return FileOwnership::NonApp {
                category: NonAppCategory::Archives,
                confidence: 92,
                reason: format!("压缩归档文件（.{ext}）"),
            };
        }
        if INSTALLER_OR_IMAGE_EXTENSIONS.contains(&ext) {
            return FileOwnership::NonApp {
                category: NonAppCategory::InstallersAndImages,
                confidence: 88,
                reason: format!("包含安装包或镜像文件（.{ext}）"),
            };
        }
        if SCRIPT_AND_CONFIG_EXTENSIONS.contains(&ext) {
            return FileOwnership::NonApp {
                category: NonAppCategory::ScriptsAndConfigs,
                confidence: 84,
                reason: format!("脚本、配置文件或独立快捷方式（.{ext}）"),
            };
        }
        if TEMP_EXTENSIONS.contains(&ext) {
            return FileOwnership::NonApp {
                category: NonAppCategory::TempAndCache,
                confidence: 85,
                reason: format!("以临时或日志文件（.{ext}）为主"),
            };
        }
        if SYSTEM_EXTENSIONS.contains(&ext) {
            return FileOwnership::NonApp {
                category: NonAppCategory::SystemAndRuntimes,
                confidence: 82,
                reason: format!("以动态库、字体或系统文件（.{ext}）为主"),
            };
        }
    }

    // 10. 若目录内主要文件都是安装包或未命中上述主导扩展名，检查全部扩展名分布
    for (ext, _) in &unit.extension_counts {
        if DOC_EXTENSIONS.contains(&ext.as_str()) {
            return FileOwnership::NonApp {
                category: NonAppCategory::PersonalDocuments,
                confidence: 75,
                reason: format!("目录内包含文档资料（.{ext}）"),
            };
        }
        if MEDIA_EXTENSIONS.contains(&ext.as_str()) {
            return FileOwnership::NonApp {
                category: NonAppCategory::MediaAssets,
                confidence: 75,
                reason: format!("目录内包含影音或图像素材（.{ext}）"),
            };
        }
        if CODE_EXTENSIONS.contains(&ext.as_str()) {
            return FileOwnership::NonApp {
                category: NonAppCategory::SourceAndGitRepos,
                confidence: 74,
                reason: format!("目录内包含源码文件（.{ext}）"),
            };
        }
    }

    // 11. 最终兜底：未归类杂项（清晰呈现扩展名提示用户可自定义规则）
    let reason = match &unit.dominant_extension {
        Some(ext) => format!("未知类型（主导后缀 .{ext}），可在右侧一键归属或自定义分类"),
        None if unit.is_dir && unit.file_count == 0 => {
            "空目录或受权限保护的目录，可核对后清理或忽略".to_string()
        }
        None => "无扩展名文件或混合目录，可在右侧手动指定归属".to_string(),
    };

    FileOwnership::NonApp {
        category: NonAppCategory::Uncategorized,
        confidence: 50,
        reason,
    }
}

fn is_known_system_unit(unit: &FileUnit, lower_name: &str) -> bool {
    if KNOWN_SYSTEM_DIR_NAMES.contains(&lower_name) {
        return true;
    }
    let path_lower = unit.path.to_ascii_lowercase();
    if path_lower.contains(r"\microsoft\windows\")
        || path_lower.contains(r"\windows defender")
        || path_lower.contains(r"\common files\microsoft")
        || path_lower.contains(r"\common files\system")
        || lower_name.starts_with("microsoft.")
        || lower_name.starts_with("windows.")
        || lower_name.starts_with("clipsvc")
    {
        return true;
    }
    if !unit.is_dir
        && unit
            .dominant_extension
            .as_deref()
            .is_some_and(|e| SYSTEM_EXTENSIONS.contains(&e))
    {
        return true;
    }
    if let Some(company) = &unit.pe_company_name
        && company.to_ascii_lowercase().contains("microsoft corporation")
        && unit.root_kind.is_app_data_root()
    {
        return true;
    }
    false
}

fn is_game_data_unit(unit: &FileUnit, lower_name: &str) -> bool {
    if lower_name.contains("saved games")
        || lower_name.contains("my games")
        || lower_name == "steamapps"
        || lower_name == "mods"
        || lower_name == "saves"
    {
        return true;
    }
    unit.dominant_extension
        .as_deref()
        .is_some_and(|e| GAME_EXTENSIONS.contains(&e))
}
