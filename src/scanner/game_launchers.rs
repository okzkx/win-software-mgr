//! 多游戏平台本地清单解析：支持 Epic Games、WeGame、米哈游启动器（HoYoPlay）与战网（Battle.net），
//! 严格只读解析本地清单文件，不登录任何平台账号，也不读取账号凭据。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::format::{normalize_path_key, normalize_path_ref};

/// 支持的第三方游戏启动器平台
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamePlatform {
    EpicGames,
    WeGame,
    HoYoPlay,
    BattleNet,
}

impl GamePlatform {
    pub fn label(self) -> &'static str {
        match self {
            Self::EpicGames => "Epic Games",
            Self::WeGame => "WeGame",
            Self::HoYoPlay => "HoYoPlay",
            Self::BattleNet => "Battle.net",
        }
    }

    pub fn id_prefix(self) -> &'static str {
        match self {
            Self::EpicGames => "epic",
            Self::WeGame => "wegame",
            Self::HoYoPlay => "hoyo",
            Self::BattleNet => "bnet",
        }
    }
}

/// 从各游戏平台本地清单解析出的已安装游戏锚点
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameLauncherEntry {
    pub platform: GamePlatform,
    pub game_id: String,
    pub name: String,
    pub install_dir: PathBuf,
    pub executable: Option<PathBuf>,
    pub estimated_bytes: Option<u64>,
}

/// 扫描本机全部常见游戏平台清单（未安装对应平台时静默跳过，零报错）
pub fn discover_game_launcher_entries() -> Vec<GameLauncherEntry> {
    let mut entries = Vec::new();
    let mut seen_dirs: HashSet<String> = HashSet::new();

    let mut push_unique = |item: GameLauncherEntry| {
        if !item.install_dir.is_dir() {
            return;
        }
        let key = normalize_path_ref(&item.install_dir);
        if key.len() <= 3 || !seen_dirs.insert(key) {
            return;
        }
        entries.push(item);
    };

    for e in discover_epic_manifests() {
        push_unique(e);
    }
    for e in discover_wegame_games() {
        push_unique(e);
    }
    for e in discover_hoyoplay_games() {
        push_unique(e);
    }
    for e in discover_battlenet_games() {
        push_unique(e);
    }

    entries
}

#[derive(Debug, Deserialize)]
struct EpicManifestItem {
    #[serde(rename = "DisplayName")]
    display_name: Option<String>,
    #[serde(rename = "InstallLocation")]
    install_location: Option<String>,
    #[serde(rename = "LaunchExecutable")]
    launch_executable: Option<String>,
    #[serde(rename = "AppName")]
    app_name: Option<String>,
    #[serde(rename = "InstallSize")]
    install_size: Option<u64>,
}

/// 解析单个 Epic Games `*.item` JSON 清单文本
pub fn parse_epic_manifest_json(json_text: &str) -> Option<GameLauncherEntry> {
    let parsed: EpicManifestItem = serde_json::from_str(json_text).ok()?;
    let install_loc = parsed.install_location?.trim().to_string();
    if install_loc.is_empty() {
        return None;
    }
    let install_dir = PathBuf::from(&install_loc);
    let name = parsed
        .display_name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            install_dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })?;
    let game_id = parsed
        .app_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| name.clone());
    let executable = parsed
        .launch_executable
        .filter(|s| !s.trim().is_empty())
        .map(|rel| install_dir.join(rel));

    Some(GameLauncherEntry {
        platform: GamePlatform::EpicGames,
        game_id,
        name,
        install_dir,
        executable,
        estimated_bytes: parsed.install_size.filter(|&v| v > 0),
    })
}

fn discover_epic_manifests() -> Vec<GameLauncherEntry> {
    let Ok(pd) = std::env::var("ProgramData") else {
        return Vec::new();
    };
    let manifests_dir = PathBuf::from(pd)
        .join("Epic")
        .join("EpicGamesLauncher")
        .join("Data")
        .join("Manifests");
    let Ok(rd) = std::fs::read_dir(&manifests_dir) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("item"))
            && let Ok(text) = std::fs::read_to_string(&path)
            && let Some(item) = parse_epic_manifest_json(&text)
        {
            out.push(item);
        }
    }
    out
}

/// 扫描指定 WeGameApps 目录下的已安装游戏子目录
pub fn scan_wegame_apps_dir(wegame_apps_dir: &Path) -> Vec<GameLauncherEntry> {
    let Ok(rd) = std::fs::read_dir(wegame_apps_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().into_owned();
        let low = dir_name.to_ascii_lowercase();
        if low.is_empty()
            || low == "rail_apps"
            || low == "temp"
            || low == "download"
            || low == "cache"
            || low.starts_with('.')
        {
            continue;
        }
        out.push(GameLauncherEntry {
            platform: GamePlatform::WeGame,
            game_id: dir_name.clone(),
            name: dir_name,
            install_dir: path,
            executable: None,
            estimated_bytes: None,
        });
    }
    out
}

fn discover_wegame_games() -> Vec<GameLauncherEntry> {
    let mut candidate_roots: Vec<PathBuf> = Vec::new();
    for drive in crate::fs_tree::list_local_fixed_drives() {
        let root = PathBuf::from(&drive.root_path);
        candidate_roots.push(root.join("WeGameApps"));
        candidate_roots.push(root.join("WeGame").join("WeGameApps"));
        candidate_roots.push(root.join("Games").join("WeGameApps"));
        candidate_roots.push(root.join("Program Files").join("WeGameApps"));
        candidate_roots.push(root.join("Program Files (x86)").join("WeGame").join("WeGameApps"));
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for dir in candidate_roots {
        if dir.is_dir() && seen.insert(normalize_path_ref(&dir)) {
            out.extend(scan_wegame_apps_dir(&dir));
        }
    }
    out
}

/// 解析米哈游启动器（HoYoPlay）`config.ini` 或 JSON 中记录的游戏安装路径
pub fn parse_hoyoplay_config_text(text: &str) -> Vec<GameLauncherEntry> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    // 1. 尝试按 JSON 解析（HoYoPlay 2.x 常见 game_install_path 字段）
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(text) {
        collect_hoyo_paths_from_json(&val, &mut out, &mut seen);
        if !out.is_empty() {
            return out;
        }
    }

    // 2. 兼容 INI 格式（game_install_path=D:/Games/Genshin Impact）
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            if key == "game_install_path" || key == "install_path" {
                let cleaned = v.trim().trim_matches('"').replace('/', "\\");
                if !cleaned.is_empty() && seen.insert(normalize_path_key(&cleaned)) {
                    let pb = PathBuf::from(&cleaned);
                    let name = pb
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "HoYoPlay Game".to_string());
                    out.push(GameLauncherEntry {
                        platform: GamePlatform::HoYoPlay,
                        game_id: name.clone(),
                        name,
                        install_dir: pb,
                        executable: None,
                        estimated_bytes: None,
                    });
                }
            }
        }
    }
    out
}

fn collect_hoyo_paths_from_json(
    val: &serde_json::Value,
    out: &mut Vec<GameLauncherEntry>,
    seen: &mut HashSet<String>,
) {
    match val {
        serde_json::Value::Object(map) => {
            if let Some(path_val) = map
                .get("game_install_path")
                .or_else(|| map.get("install_path"))
                .and_then(|v| v.as_str())
            {
                let cleaned = path_val.trim().replace('/', "\\");
                if !cleaned.is_empty() && seen.insert(normalize_path_key(&cleaned)) {
                    let pb = PathBuf::from(&cleaned);
                    let name = map
                        .get("game_name")
                        .or_else(|| map.get("name"))
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                        .map(ToString::to_string)
                        .or_else(|| {
                            pb.file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                        })
                        .unwrap_or_else(|| "HoYoPlay Game".to_string());
                    out.push(GameLauncherEntry {
                        platform: GamePlatform::HoYoPlay,
                        game_id: name.clone(),
                        name,
                        install_dir: pb,
                        executable: None,
                        estimated_bytes: None,
                    });
                }
            }
            for child in map.values() {
                collect_hoyo_paths_from_json(child, out, seen);
            }
        }
        serde_json::Value::Array(arr) => {
            for child in arr {
                collect_hoyo_paths_from_json(child, out, seen);
            }
        }
        _ => {}
    }
}

fn discover_hoyoplay_games() -> Vec<GameLauncherEntry> {
    let mut config_files = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        let base = PathBuf::from(appdata);
        config_files.push(base.join("Cognosphere").join("HYP").join("config.ini"));
        config_files.push(base.join("miHoYo").join("HYP").join("config.ini"));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let base = PathBuf::from(local);
        config_files.push(base.join("miHoYo").join("HYP").join("config.ini"));
    }

    let mut out = Vec::new();
    for file in config_files {
        if let Ok(text) = std::fs::read_to_string(&file) {
            out.extend(parse_hoyoplay_config_text(&text));
        }
    }
    out
}

/// 解析战网（Battle.net）`Battle.net.config` 中的默认与游戏安装目录
pub fn parse_battlenet_config_json(json_text: &str) -> Vec<GameLauncherEntry> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    if let Some(games) = val.get("Games").and_then(|g| g.as_object()) {
        for (game_key, info) in games {
            if let Some(path_str) = info
                .get("InstallPath")
                .or_else(|| info.get("install_path"))
                .and_then(|v| v.as_str())
            {
                let cleaned = path_str.trim().replace('/', "\\");
                if !cleaned.is_empty() && seen.insert(normalize_path_key(&cleaned)) {
                    let pb = PathBuf::from(&cleaned);
                    let display = battlenet_friendly_name(game_key, &pb);
                    out.push(GameLauncherEntry {
                        platform: GamePlatform::BattleNet,
                        game_id: game_key.clone(),
                        name: display,
                        install_dir: pb,
                        executable: None,
                        estimated_bytes: None,
                    });
                }
            }
        }
    }
    out
}

fn battlenet_friendly_name(code: &str, install_dir: &Path) -> String {
    match code.to_ascii_lowercase().as_str() {
        "wow" | "wow_classic" => "World of Warcraft".to_string(),
        "pro" | "prometheus" => "Overwatch 2".to_string(),
        "hs_beta" | "wtcg" => "Hearthstone".to_string(),
        "d3" => "Diablo III".to_string(),
        "fenris" => "Diablo IV".to_string(),
        "osi" => "Diablo II: Resurrected".to_string(),
        "s2" => "StarCraft II".to_string(),
        "hero" => "Heroes of the Storm".to_string(),
        _ => install_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| code.to_string()),
    }
}

fn discover_battlenet_games() -> Vec<GameLauncherEntry> {
    let Ok(appdata) = std::env::var("APPDATA") else {
        return Vec::new();
    };
    let cfg = PathBuf::from(appdata)
        .join("Battle.net")
        .join("Battle.net.config");
    let Ok(text) = std::fs::read_to_string(&cfg) else {
        return Vec::new();
    };
    parse_battlenet_config_json(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn multi_platform_game_manifest_parsers_handle_valid_and_malformed_inputs() {
        // 1. Epic Games .item JSON
        let epic_json = r#"{
            "DisplayName": "Alan Wake 2",
            "InstallLocation": "D:\\Games\\Epic\\AlanWake2",
            "LaunchExecutable": "AlanWake2.exe",
            "AppName": "dabb52a328834da7bbe99691e374cb84",
            "InstallSize": 92345678901
        }"#;
        let epic = parse_epic_manifest_json(epic_json).expect("应解析出 Epic 游戏");
        assert_eq!(epic.platform, GamePlatform::EpicGames);
        assert_eq!(epic.name, "Alan Wake 2");
        assert_eq!(epic.install_dir, PathBuf::from(r"D:\Games\Epic\AlanWake2"));
        assert_eq!(epic.estimated_bytes, Some(92_345_678_901));
        assert!(parse_epic_manifest_json("{invalid json").is_none());

        // 2. HoYoPlay INI 与 JSON
        let hoyo_ini = "game_install_path=D:/Games/Star Rail\n";
        let hoyo_items = parse_hoyoplay_config_text(hoyo_ini);
        assert_eq!(hoyo_items.len(), 1);
        assert_eq!(hoyo_items[0].name, "Star Rail");

        let hoyo_json = r#"{"games":[{"game_name":"绝区零","game_install_path":"D:\\Games\\ZenlessZoneZero"}]}"#;
        let hoyo_json_items = parse_hoyoplay_config_text(hoyo_json);
        assert_eq!(hoyo_json_items.len(), 1);
        assert_eq!(hoyo_json_items[0].name, "绝区零");

        // 3. Battle.net config JSON
        let bnet_json = r#"{
            "Games": {
                "fenris": { "InstallPath": "D:/Games/Diablo IV" },
                "hs_beta": { "InstallPath": "D:/Games/Hearthstone" }
            }
        }"#;
        let bnet_items = parse_battlenet_config_json(bnet_json);
        assert_eq!(bnet_items.len(), 2);
        assert!(bnet_items.iter().any(|g| g.name == "Diablo IV"));
        assert!(bnet_items.iter().any(|g| g.name == "Hearthstone"));
        assert!(parse_battlenet_config_json("not json").is_empty());

        // 4. WeGameApps 目录扫描（忽略 temp/cache 等内部辅助目录）
        let tmp = TempDir::new().unwrap();
        std::fs::create_dir_all(tmp.path().join("DeltaForce")).unwrap();
        std::fs::create_dir_all(tmp.path().join("cache")).unwrap();
        let wegame = scan_wegame_apps_dir(tmp.path());
        assert_eq!(wegame.len(), 1);
        assert_eq!(wegame[0].name, "DeltaForce");
    }
}
