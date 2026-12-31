//! 非应用文件分类器：把不属于任何已安装应用的目录与文件合理划分为 11 个语义类别。

use std::collections::HashMap;

use crate::catalog::{
    KNOWN_CREDENTIAL_DOT_DIRS, KNOWN_MICROSOFT_SUBSYSTEM_DIRS, KNOWN_SYSTEM_DIR_NAMES,
    KNOWN_TEMP_AND_CACHE_DIR_NAMES, KNOWN_USER_CONFIG_DOT_DIRS, is_edr_ransomware_decoy_name,
};
use crate::format::normalize_path_key;
use crate::model::{FileOwnership, FileUnit, NonAppCategory, ScanRootKind, UserRules};
use crate::scanner::anchors::FileAssociationInfo;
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
    "msi", "msix", "msixbundle", "appx", "appxbundle", "msp", "iso", "img", "wim", "esd", "dmg",
];

/// 虚拟磁盘镜像扩展名（WSL2 / Docker / Hyper-V / VMware / QEMU 磁盘，绝不可当作可清理安装包）
pub const VIRTUAL_DISK_EXTENSIONS: &[&str] = &["vhd", "vhdx", "vmdk", "qcow2", "vdi"];

const CODE_EXTENSIONS: &[&str] = &[
    "rs", "py", "ts", "tsx", "js", "jsx", "mjs", "cjs", "cs", "cpp", "cc", "cxx", "c", "h", "hpp",
    "go", "java", "kt", "swift", "rb", "php", "lua", "vue", "svelte", "html", "css", "scss",
    "less", "sql", "graphql", "proto", "hlsl", "glsl", "wgsl", "shader", "cmake", "sln", "csproj",
    "vcxproj",
];

const TEMP_EXTENSIONS: &[&str] = &[
    "tmp", "temp", "log", "dmp", "mdmp", "hprof", "snap", "etl", "bak", "old", "orig",
    "crdownload", "part", "download", "cache", "chk", "swp",
];

/// 判断文件名是否为分卷压缩包（如 `foo.7z.001`、`foo.zip.002`、`foo.part1.rar`、`foo.r00`）
pub fn is_split_archive_filename(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    if let Some((stem, ext)) = low.rsplit_once('.') {
        // 形如 .7z.001 / .zip.002 / .rar.001 / .tar.001
        if ext.len() == 3
            && ext.bytes().all(|b| b.is_ascii_digit())
            && (stem.ends_with(".7z")
                || stem.ends_with(".zip")
                || stem.ends_with(".rar")
                || stem.ends_with(".tar")
                || stem.ends_with(".gz"))
        {
            return true;
        }
        // 形如 .r00 / .r01 / .z01 / .z02
        if ext.len() == 3
            && (ext.starts_with('r') || ext.starts_with('z'))
            && ext[1..].bytes().all(|b| b.is_ascii_digit())
        {
            return true;
        }
        // 形如 .part1.rar / .part01.rar
        if ext == "rar"
            && let Some((_, part_seg)) = stem.rsplit_once(".part")
            && !part_seg.is_empty()
            && part_seg.bytes().all(|b| b.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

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

/// 为未归属到任何已安装应用的 FileUnit 进行语义分类（不附带后缀打开软件表）
pub fn classify_non_app_unit(unit: &FileUnit, rules: &UserRules) -> FileOwnership {
    classify_non_app_unit_with_associations(unit, rules, &HashMap::new())
}

/// 为未归属到任何已安装应用的 FileUnit 进行语义分类，并按系统后缀关联附加「常用打开软件」标注
pub fn classify_non_app_unit_with_associations(
    unit: &FileUnit,
    rules: &UserRules,
    file_associations: &HashMap<String, FileAssociationInfo>,
) -> FileOwnership {
    let associated_app = unit
        .dominant_extension
        .as_deref()
        .and_then(|ext| file_associations.get(&ext.to_ascii_lowercase()))
        .map(|info| info.app_name.clone());

    let mut ownership = classify_non_app_core(unit, rules);
    if let FileOwnership::NonApp {
        associated_app: ref mut slot,
        ..
    } = ownership
    {
        *slot = associated_app;
    }
    ownership
}

fn non_app_result(category: NonAppCategory, confidence: u8, reason: String) -> FileOwnership {
    FileOwnership::NonApp {
        category,
        confidence,
        reason,
        associated_app: None,
    }
}

fn classify_non_app_core(unit: &FileUnit, rules: &UserRules) -> FileOwnership {
    let unit_key = normalize_path_key(&unit.path);
    let lower_name = unit.name.to_ascii_lowercase();

    // 1. 用户路径覆盖规则（支持最长前缀目录子树继承）
    if let Some((cat, inherited)) = lookup_path_non_app_override(&unit_key, rules) {
        return non_app_result(
            cat,
            100,
            if inherited {
                "继承父目录用户手动分类规则".to_string()
            } else {
                "由用户手动分类规则指定".to_string()
            },
        );
    }

    // 2. 用户扩展名覆盖规则
    if let Some(ext) = &unit.dominant_extension
        && let Some(&cat) = rules.extension_non_app_overrides.get(ext)
    {
        return non_app_result(cat, 96, format!("由用户扩展名规则（.{ext}）指定"));
    }

    // 3. 本地 Git 仓库（高价值开发资产，优先识别）
    if let Some(git) = &unit.git_info {
        let detail = match &git.remote_url {
            Some(url) => format!("Git 仓库（分支 {}，远端 {}）", git.branch, url),
            None => format!("本地 Git 仓库（分支 {}）", git.branch),
        };
        return non_app_result(NonAppCategory::SourceAndGitRepos, 98, detail);
    }

    // 3B. 终端安全防护软件反勒索诱饵文件/目录（严禁归为孤立残留或尝试清理）
    if is_edr_ransomware_decoy_name(&unit.name) {
        return non_app_result(
            NonAppCategory::SystemAndRuntimes,
            99,
            "终端安全防护软件（如 Cortex XDR）反勒索诱饵文件/目录，严禁修改或清理".to_string(),
        );
    }

    // 4. 明确的临时文件、崩溃转储与着色器缓存（同步识别带前导点的缓存目录，如 ~/.thumbnails）
    let trimmed_dot_name = lower_name.trim_start_matches('.');
    if KNOWN_TEMP_AND_CACHE_DIR_NAMES.contains(&lower_name.as_str())
        || KNOWN_TEMP_AND_CACHE_DIR_NAMES.contains(&trimmed_dot_name)
        || lower_name.contains("cache")
        || lower_name.contains("crashdump")
        || lower_name.contains("shadercache")
        || (!unit.is_dir
            && unit
                .dominant_extension
                .as_deref()
                .is_some_and(|e| TEMP_EXTENSIONS.contains(&e)))
    {
        return non_app_result(
            NonAppCategory::TempAndCache,
            92,
            if unit.is_dir {
                format!("目录名 “{}” 属于系统或软件临时缓存/日志区", unit.name)
            } else {
                format!(
                    "临时/缓存/日志类型文件（.{}）",
                    unit.dominant_extension.as_deref().unwrap_or("tmp")
                )
            },
        );
    }

    // 5. Windows 系统组件、受权限保护的系统服务目录与底层运行库
    if unit.is_dir
        && unit.has_access_denied
        && unit.file_count == 0
        && (unit.root_kind.is_app_data_root() || unit.root_kind.is_install_root())
    {
        return non_app_result(
            NonAppCategory::SystemAndRuntimes,
            95,
            format!(
                "位于 {} 的受系统权限保护目录（无权限枚举内部文件），禁止当作孤立残留清理",
                unit.root_label
            ),
        );
    }
    if is_known_system_unit(unit, &lower_name) {
        return non_app_result(
            NonAppCategory::SystemAndRuntimes,
            90,
            format!(
                "位于 {} 的系统组件、字体或公共运行库文件",
                unit.root_label
            ),
        );
    }

    // 5B. 虚拟磁盘镜像（WSL2 / Docker / 虚拟机数据卷，绝不归入可清理安装包）
    if !unit.is_dir
        && unit
            .dominant_extension
            .as_deref()
            .is_some_and(|e| VIRTUAL_DISK_EXTENSIONS.contains(&e))
    {
        return non_app_result(
            NonAppCategory::SystemAndRuntimes,
            95,
            format!(
                "虚拟磁盘镜像（.{}），通常属于 WSL2、Docker 或虚拟机完整数据卷，受高风险保护",
                unit.dominant_extension.as_deref().unwrap_or("vhdx")
            ),
        );
    }

    // 6. 安装包与磁盘镜像（未关联到已安装应用）
    if !unit.is_dir
        && (looks_like_installer_filename(&unit.name)
            || unit
                .dominant_extension
                .as_deref()
                .is_some_and(|e| INSTALLER_OR_IMAGE_EXTENSIONS.contains(&e)))
    {
        return non_app_result(
            NonAppCategory::InstallersAndImages,
            93,
            "独立的软件安装包或镜像文件，未匹配到当前已安装应用".to_string(),
        );
    }

    // 6B. 分卷压缩包（如 .7z.001/.7z.002/.part1.rar/.r00），归入压缩包与归档避免落入未归类杂项
    if !unit.is_dir && is_split_archive_filename(&unit.name) {
        return non_app_result(
            NonAppCategory::Archives,
            94,
            "分卷压缩归档文件（建议成套核对后处理）".to_string(),
        );
    }

    // 6C. 用户主目录下的密钥、凭证与标准跨工具配置点目录（如 ~/.ssh、~/.gnupg、~/.config、~/.dsh）严禁判为孤立残留
    if unit.is_dir && unit.root_kind == ScanRootKind::UserDotDir {
        if KNOWN_CREDENTIAL_DOT_DIRS.contains(&lower_name.as_str()) {
            return non_app_result(
                NonAppCategory::ScriptsAndConfigs,
                98,
                format!("个人核心密钥与身份凭证目录 “{}”（严禁当作孤立残留清理）", unit.name),
            );
        }
        if KNOWN_USER_CONFIG_DOT_DIRS.contains(&lower_name.as_str()) || unit.has_credential_signals
        {
            return non_app_result(
                NonAppCategory::ScriptsAndConfigs,
                94,
                if unit.has_credential_signals {
                    format!("用户点目录 “{}” 包含本地密钥或账号凭证，默认受保护不视为残留", unit.name)
                } else {
                    format!("标准跨工具配置目录 “{}”，不视为孤立软件残留", unit.name)
                },
            );
        }
    }

    // 6C-2. Windows 下跨工具 XDG 配置目录（AppData\Roaming\xdg.config）与 GTK/FreeDesktop 最近文件清单
    if (unit.is_dir && unit.root_kind == ScanRootKind::AppDataRoaming && lower_name == "xdg.config")
        || (!unit.is_dir
            && unit.root_kind == ScanRootKind::AppDataLocal
            && lower_name == "recently-used.xbel")
    {
        return non_app_result(
            NonAppCategory::ScriptsAndConfigs,
            92,
            format!("跨工具标准配置/桌面状态项 “{}”，不视为孤立软件残留", unit.name),
        );
    }

    // 6D. 位于 AppData / Steam 库等位置但内部包含游戏或应用本地存档文件的目录 → 优先归为「游戏数据与存档」（高风险保护），防止误删本地存档
    if unit.is_dir && unit.has_save_data_signals {
        return non_app_result(
            NonAppCategory::GameDataAndSaves,
            88,
            format!(
                "位于 {} 但目录内检测到游戏/应用本地存档文件，默认受保护（请确认云存档或留档后再决定是否清理）",
                unit.root_label
            ),
        );
    }

    // 7. 位于 AppData / ProgramData / Program Files 且未匹配到任何已安装应用的目录 → 孤立软件残留
    // 跳过明确的多应用厂商共享容器（如 Microsoft/Programs/Packages/NVIDIA Corporation），避免误报整体容器为残留
    if unit.is_dir
        && (unit.root_kind.is_app_data_root()
            || unit.root_kind.is_install_root()
            || unit.root_kind == ScanRootKind::UserDotDir)
        && !crate::classifier::boundary::APP_DATA_VENDOR_CONTAINERS.contains(&lower_name.as_str())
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
        return non_app_result(
            NonAppCategory::OrphanedAppResidue,
            if unit.has_cache_or_log_signals { 86 } else { 78 },
            evidence,
        );
    }

    // 7.5 位于 AppData / ProgramData 顶层的零散残留数据文件（如 GUID 文件、.dat/.db/.pol/.resmoncfg）
    if !unit.is_dir && unit.root_kind.is_app_data_root() {
        let is_guid_or_hash = (lower_name.starts_with('{') && lower_name.ends_with('}'))
            || (lower_name.len() == 32 && lower_name.chars().all(|c| c.is_ascii_hexdigit()));
        if is_guid_or_hash || lower_name.ends_with(".pol") || lower_name.ends_with(".resmoncfg") {
            return non_app_result(
                NonAppCategory::SystemAndRuntimes,
                82,
                format!("位于 {} 的系统配置或注册标记文件", unit.root_label),
            );
        }
        return non_app_result(
            NonAppCategory::OrphanedAppResidue,
            76,
            format!("位于 {} 的零散应用数据文件，未关联到已安装软件", unit.root_label),
        );
    }

    // 8. 游戏数据与存档目录/文件
    if is_game_data_unit(unit, &lower_name) {
        return non_app_result(
            NonAppCategory::GameDataAndSaves,
            85,
            "命中游戏存档、模组或资源包特征".to_string(),
        );
    }

    // 9. 按主导扩展名（单文件或目录内最常见文件类型）判定语义类别
    if let Some(ext) = unit.dominant_extension.as_deref() {
        if CODE_EXTENSIONS.contains(&ext) {
            return non_app_result(
                NonAppCategory::SourceAndGitRepos,
                86,
                format!("以源代码文件（.{ext}）为主"),
            );
        }
        if DOC_EXTENSIONS.contains(&ext) {
            return non_app_result(
                NonAppCategory::PersonalDocuments,
                90,
                format!("个人文档与办公资料（.{ext}）"),
            );
        }
        if MEDIA_EXTENSIONS.contains(&ext) {
            return non_app_result(
                NonAppCategory::MediaAssets,
                90,
                format!("图片、视频、音频或 3D 创作素材（.{ext}）"),
            );
        }
        if ARCHIVE_EXTENSIONS.contains(&ext) {
            return non_app_result(
                NonAppCategory::Archives,
                92,
                format!("压缩归档文件（.{ext}）"),
            );
        }
        if INSTALLER_OR_IMAGE_EXTENSIONS.contains(&ext) {
            return non_app_result(
                NonAppCategory::InstallersAndImages,
                88,
                format!("包含安装包或镜像文件（.{ext}）"),
            );
        }
        if SCRIPT_AND_CONFIG_EXTENSIONS.contains(&ext) {
            return non_app_result(
                NonAppCategory::ScriptsAndConfigs,
                84,
                format!("脚本、配置文件或独立快捷方式（.{ext}）"),
            );
        }
        if TEMP_EXTENSIONS.contains(&ext) {
            return non_app_result(
                NonAppCategory::TempAndCache,
                85,
                format!("以临时或日志文件（.{ext}）为主"),
            );
        }
        if SYSTEM_EXTENSIONS.contains(&ext) {
            return non_app_result(
                NonAppCategory::SystemAndRuntimes,
                82,
                format!("以动态库、字体或系统文件（.{ext}）为主"),
            );
        }
    }

    // 10. 若目录内主要文件都是安装包或未命中上述主导扩展名，检查全部扩展名分布
    for (ext, _) in &unit.extension_counts {
        if DOC_EXTENSIONS.contains(&ext.as_str()) {
            return non_app_result(
                NonAppCategory::PersonalDocuments,
                75,
                format!("目录内包含文档资料（.{ext}）"),
            );
        }
        if MEDIA_EXTENSIONS.contains(&ext.as_str()) {
            return non_app_result(
                NonAppCategory::MediaAssets,
                75,
                format!("目录内包含影音或图像素材（.{ext}）"),
            );
        }
        if CODE_EXTENSIONS.contains(&ext.as_str()) {
            return non_app_result(
                NonAppCategory::SourceAndGitRepos,
                74,
                format!("目录内包含源码文件（.{ext}）"),
            );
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

    non_app_result(NonAppCategory::Uncategorized, 50, reason)
}

fn lookup_path_non_app_override(unit_key: &str, rules: &UserRules) -> Option<(NonAppCategory, bool)> {
    if let Some(&cat) = rules.path_non_app_overrides.get(unit_key) {
        return Some((cat, false));
    }
    let mut best_len = 0usize;
    let mut best_cat = None;
    for (rule_path, &cat) in &rules.path_non_app_overrides {
        let rk = normalize_path_key(rule_path);
        if unit_key.starts_with(&rk)
            && unit_key.as_bytes().get(rk.len()) == Some(&b'\\')
            && rk.len() > best_len
        {
            best_len = rk.len();
            best_cat = Some(cat);
        }
    }
    best_cat.map(|c| (c, true))
}

fn is_known_system_unit(unit: &FileUnit, lower_name: &str) -> bool {
    if KNOWN_SYSTEM_DIR_NAMES.contains(&lower_name) {
        return true;
    }
    let path_lower = unit.path.to_ascii_lowercase();
    if path_lower.contains(r"\microsoft\windows\")
        || path_lower.contains(r"\programdata\microsoft\")
        || path_lower.contains(r"\programdata\asus\")
        || path_lower.contains(r"\windows defender")
        || path_lower.contains(r"\common files\microsoft")
        || path_lower.contains(r"\common files\system")
        || path_lower.contains(r"\common files\designer")
        || path_lower.contains(r"\common files\services")
        || lower_name.starts_with("microsoft.")
        || lower_name.starts_with("windows.")
        || lower_name.starts_with("clipsvc")
        || lower_name.starts_with("clr_v")
        || lower_name.starts_with("pad.console.host.exe_strongname_")
    {
        return true;
    }
    // AppData\{Local,Roaming,LocalLow}\Microsoft\* 下的 Windows / Microsoft 内置子系统目录
    if (path_lower.contains(r"\appdata\local\microsoft\")
        || path_lower.contains(r"\appdata\roaming\microsoft\")
        || path_lower.contains(r"\appdata\locallow\microsoft\"))
        && KNOWN_MICROSOFT_SUBSYSTEM_DIRS.contains(&lower_name)
    {
        return true;
    }
    // Windows ClickOnce 部署容器 AppData\Local\Apps 与标准公共空容器 AppData\Local\Programs\Common
    if unit.is_dir
        && unit.root_kind == ScanRootKind::AppDataLocal
        && (lower_name == "apps" || path_lower.ends_with(r"\appdata\local\programs\common"))
    {
        return true;
    }
    // Program Files 下纯硬件外设驱动 / 主板灯效 HAL 插件目录（不含 .exe，包含 Aac_* HAL、Force Feedback 或 ENE RGB 驱动目录）
    if unit.is_dir
        && unit.root_kind == ScanRootKind::ProgramFiles
        && !unit.has_executable
        && (lower_name.contains("force feedback")
            || lower_name == "ene"
            || unit.top_files.iter().any(|f| {
                let rel = f.relative_path.to_ascii_lowercase();
                rel.contains("aac_") || rel.contains("aachal_") || rel.contains("forcefeedback")
            }))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FileSample;

    fn make_dir_unit(path: &str, name: &str, root_kind: ScanRootKind) -> FileUnit {
        FileUnit {
            id: normalize_path_key(path),
            name: name.to_string(),
            path: path.to_string(),
            is_dir: true,
            root_kind,
            root_label: root_kind.label().to_string(),
            size_bytes: 10 * 1024 * 1024,
            file_count: 10,
            dir_count: 2,
            modified_timestamp: Some(1_760_000_000),
            dominant_extension: None,
            extension_counts: Vec::new(),
            top_files: Vec::new(),
            git_info: None,
            pe_product_name: None,
            pe_company_name: None,
            has_executable: false,
            has_cache_or_log_signals: false,
            has_save_data_signals: false,
            has_credential_signals: false,
            has_access_denied: false,
            ownership: FileOwnership::NonApp {
                category: NonAppCategory::Uncategorized,
                confidence: 0,
                reason: String::new(),
                associated_app: None,
            },
        }
    }

    #[test]
    fn credential_and_config_dot_dirs_are_never_orphaned_residue() {
        let rules = UserRules::default();
        for (name, has_cred) in [(".ssh", true), (".gnupg", true), (".config", false), (".dsh", true)] {
            let mut u = make_dir_unit(&format!(r"C:\Users\demo\{name}"), name, ScanRootKind::UserDotDir);
            u.has_credential_signals = has_cred;
            let own = classify_non_app_unit(&u, &rules);
            assert!(
                matches!(
                    own,
                    FileOwnership::NonApp {
                        category: NonAppCategory::ScriptsAndConfigs,
                        ..
                    }
                ),
                "{name} 不应误判为孤立残留，实际={own:?}"
            );
        }
    }

    #[test]
    fn appdata_dirs_with_saves_are_protected_as_game_data_not_orphan() {
        let rules = UserRules::default();
        let mut saves_dir = make_dir_unit(
            r"C:\Users\demo\AppData\Local\MapleValley",
            "MapleValley",
            ScanRootKind::AppDataLocal,
        );
        saves_dir.has_save_data_signals = true;
        let own = classify_non_app_unit(&saves_dir, &rules);
        assert!(matches!(
            own,
            FileOwnership::NonApp {
                category: NonAppCategory::GameDataAndSaves,
                ..
            }
        ));

        // 而不含存档的纯着色器缓存残留仍正常判为孤立软件残留
        let mut shader_dir = make_dir_unit(
            r"C:\Users\demo\AppData\Local\Borderlands 3",
            "Borderlands 3",
            ScanRootKind::AppDataLocal,
        );
        shader_dir.has_cache_or_log_signals = true;
        let own_shader = classify_non_app_unit(&shader_dir, &rules);
        assert!(matches!(
            own_shader,
            FileOwnership::NonApp {
                category: NonAppCategory::OrphanedAppResidue,
                ..
            }
        ));
    }

    #[test]
    fn winatlas_self_and_hardware_hal_dirs_classify_as_system_not_orphan() {
        let rules = UserRules::default();
        let winatlas = make_dir_unit(
            r"C:\Users\demo\AppData\Local\WinAtlas",
            "WinAtlas",
            ScanRootKind::AppDataLocal,
        );
        assert!(matches!(
            classify_non_app_unit(&winatlas, &rules),
            FileOwnership::NonApp {
                category: NonAppCategory::SystemAndRuntimes,
                ..
            }
        ));

        let mut hal = make_dir_unit(r"C:\Program Files\ENE", "ENE", ScanRootKind::ProgramFiles);
        hal.top_files.push(FileSample {
            relative_path: r"Aac_ENE_EHD_M2_HAL\MKlibrary_Beagle_x64.dll".to_string(),
            size_bytes: 1_000_000,
            extension: "dll".to_string(),
        });
        assert!(matches!(
            classify_non_app_unit(&hal, &rules),
            FileOwnership::NonApp {
                category: NonAppCategory::SystemAndRuntimes,
                ..
            }
        ));
    }

    #[test]
    fn access_denied_microsoft_subsystems_and_dot_thumbnails_are_not_orphan() {
        let rules = UserRules::default();

        let mut denied = make_dir_unit(r"C:\ProgramData\Whesvc", "Whesvc", ScanRootKind::ProgramData);
        denied.file_count = 0;
        denied.size_bytes = 0;
        denied.has_access_denied = true;
        assert!(matches!(
            classify_non_app_unit(&denied, &rules),
            FileOwnership::NonApp {
                category: NonAppCategory::SystemAndRuntimes,
                ..
            }
        ));

        let wlansvc = make_dir_unit(
            r"C:\ProgramData\Microsoft\Wlansvc",
            "Wlansvc",
            ScanRootKind::ProgramData,
        );
        assert!(matches!(
            classify_non_app_unit(&wlansvc, &rules),
            FileOwnership::NonApp {
                category: NonAppCategory::SystemAndRuntimes,
                ..
            }
        ));

        let oneauth = make_dir_unit(
            r"C:\Users\demo\AppData\Local\Microsoft\OneAuth",
            "OneAuth",
            ScanRootKind::AppDataLocal,
        );
        assert!(matches!(
            classify_non_app_unit(&oneauth, &rules),
            FileOwnership::NonApp {
                category: NonAppCategory::SystemAndRuntimes,
                ..
            }
        ));

        let thumbs = make_dir_unit(
            r"C:\Users\demo\.thumbnails",
            ".thumbnails",
            ScanRootKind::UserDotDir,
        );
        assert!(matches!(
            classify_non_app_unit(&thumbs, &rules),
            FileOwnership::NonApp {
                category: NonAppCategory::TempAndCache,
                ..
            }
        ));
    }

    #[test]
    fn edr_decoys_locallow_ms_subsystems_and_xdg_config_are_not_orphan() {
        let rules = UserRules::default();

        for (name, is_dir) in [
            ("!!!!!2673185631", true),
            ("XORXOR10844604.doc", false),
            ("ZZZZZ4234323830.sql", false),
            ("dApfr296082889.pst", false),
        ] {
            let mut u = make_dir_unit(
                &format!(r"C:\Users\demo\AppData\Local\{name}"),
                name,
                ScanRootKind::AppDataLocal,
            );
            u.is_dir = is_dir;
            assert!(
                matches!(
                    classify_non_app_unit(&u, &rules),
                    FileOwnership::NonApp {
                        category: NonAppCategory::SystemAndRuntimes,
                        ..
                    }
                ),
                "反勒索诱饵 {name} 不应判为孤立残留"
            );
        }

        let rms = make_dir_unit(
            r"C:\Users\demo\AppData\LocalLow\Microsoft\RMSLocalStorage",
            "RMSLocalStorage",
            ScanRootKind::AppDataLocalLow,
        );
        assert!(matches!(
            classify_non_app_unit(&rms, &rules),
            FileOwnership::NonApp {
                category: NonAppCategory::SystemAndRuntimes,
                ..
            }
        ));

        let xdg = make_dir_unit(
            r"C:\Users\demo\AppData\Roaming\xdg.config",
            "xdg.config",
            ScanRootKind::AppDataRoaming,
        );
        assert!(matches!(
            classify_non_app_unit(&xdg, &rules),
            FileOwnership::NonApp {
                category: NonAppCategory::ScriptsAndConfigs,
                ..
            }
        ));

        // 含中文字符的名称必须安全返回 false 且不得发生 UTF-8 切片越界
        assert!(!crate::catalog::is_edr_ransomware_decoy_name("架构设计方案.pdf"));
        assert!(!crate::catalog::is_edr_ransomware_decoy_name("冒险岛本地配置"));
    }
}
