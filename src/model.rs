//! 核心领域模型：功能分类、非应用文件分类、应用记录、文件归属单元与 Git 快照结构。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 以功能为单位的应用分类（12 大领域）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FunctionCategory {
    Development,
    BrowserAndNetwork,
    ProductivityAndOffice,
    Communication,
    CreativeAndDesign,
    MediaAndAudio,
    Gaming,
    SystemUtilities,
    SecurityAndDrivers,
    AiAndAutomation,
    RuntimesAndFrameworks,
    OtherApps,
}

impl FunctionCategory {
    pub const ALL: &'static [FunctionCategory] = &[
        Self::Development,
        Self::BrowserAndNetwork,
        Self::ProductivityAndOffice,
        Self::Communication,
        Self::CreativeAndDesign,
        Self::MediaAndAudio,
        Self::Gaming,
        Self::SystemUtilities,
        Self::SecurityAndDrivers,
        Self::AiAndAutomation,
        Self::RuntimesAndFrameworks,
        Self::OtherApps,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::BrowserAndNetwork => "browser_and_network",
            Self::ProductivityAndOffice => "productivity_and_office",
            Self::Communication => "communication",
            Self::CreativeAndDesign => "creative_and_design",
            Self::MediaAndAudio => "media_and_audio",
            Self::Gaming => "gaming",
            Self::SystemUtilities => "system_utilities",
            Self::SecurityAndDrivers => "security_and_drivers",
            Self::AiAndAutomation => "ai_and_automation",
            Self::RuntimesAndFrameworks => "runtimes_and_frameworks",
            Self::OtherApps => "other_apps",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Development => "开发与编程",
            Self::BrowserAndNetwork => "浏览器与网络",
            Self::ProductivityAndOffice => "办公与知识管理",
            Self::Communication => "即时通讯与社交",
            Self::CreativeAndDesign => "创作、设计与 3D",
            Self::MediaAndAudio => "影音与娱乐",
            Self::Gaming => "游戏与平台",
            Self::SystemUtilities => "系统工具与效率",
            Self::SecurityAndDrivers => "安全、驱动与硬件",
            Self::AiAndAutomation => "AI 与自动化",
            Self::RuntimesAndFrameworks => "运行时与基础组件",
            Self::OtherApps => "其他应用",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Development => "开发",
            Self::BrowserAndNetwork => "网络",
            Self::ProductivityAndOffice => "办公",
            Self::Communication => "通讯",
            Self::CreativeAndDesign => "创作",
            Self::MediaAndAudio => "影音",
            Self::Gaming => "游戏",
            Self::SystemUtilities => "工具",
            Self::SecurityAndDrivers => "驱动",
            Self::AiAndAutomation => "AI",
            Self::RuntimesAndFrameworks => "运行时",
            Self::OtherApps => "其他",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Development => "代码编辑器、编译器、终端、调试器与研发工具链",
            Self::BrowserAndNetwork => "网页浏览器、代理客户端、下载器与远程连接工具",
            Self::ProductivityAndOffice => "文档套件、笔记知识库、协同办公与阅读翻译工具",
            Self::Communication => "微信、QQ、会议、社区与团队聊天客户端",
            Self::CreativeAndDesign => "游戏引擎、3D 建模、图像处理、剪辑与录屏软件",
            Self::MediaAndAudio => "音视频播放器、音乐客户端与电子书工具",
            Self::Gaming => "游戏启动平台、游戏本体与配套工具",
            Self::SystemUtilities => "搜索、压缩、截图、磁盘分析与桌面效率工具",
            Self::SecurityAndDrivers => "显卡与外设驱动、硬件监控、安全防护与密码管理",
            Self::AiAndAutomation => "本地大模型运行环境、AI 助手与自动化工作流工具",
            Self::RuntimesAndFrameworks => "VC++ 运行库、.NET、JDK、WebView2 与系统框架",
            Self::OtherApps => "暂未自动识别功能的个人软件，可手动调整分类",
        }
    }

    pub fn accent_hex(self) -> u32 {
        match self {
            Self::Development => 0x1D6FA5,
            Self::BrowserAndNetwork => 0x2563EB,
            Self::ProductivityAndOffice => 0x15803D,
            Self::Communication => 0x0F766E,
            Self::CreativeAndDesign => 0x7E22CE,
            Self::MediaAndAudio => 0xBE185D,
            Self::Gaming => 0x4338CA,
            Self::SystemUtilities => 0xB45309,
            Self::SecurityAndDrivers => 0x475569,
            Self::AiAndAutomation => 0x6D28D9,
            Self::RuntimesAndFrameworks => 0x52606D,
            Self::OtherApps => 0x78716C,
        }
    }
}

/// 不属于任何已安装应用的文件分类（11 类）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NonAppCategory {
    OrphanedAppResidue,
    InstallersAndImages,
    SourceAndGitRepos,
    PersonalDocuments,
    MediaAssets,
    Archives,
    SystemAndRuntimes,
    TempAndCache,
    GameDataAndSaves,
    ScriptsAndConfigs,
    Uncategorized,
}

impl NonAppCategory {
    pub const ALL: &'static [NonAppCategory] = &[
        Self::OrphanedAppResidue,
        Self::InstallersAndImages,
        Self::SourceAndGitRepos,
        Self::PersonalDocuments,
        Self::MediaAssets,
        Self::Archives,
        Self::SystemAndRuntimes,
        Self::TempAndCache,
        Self::GameDataAndSaves,
        Self::ScriptsAndConfigs,
        Self::Uncategorized,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::OrphanedAppResidue => "orphaned_app_residue",
            Self::InstallersAndImages => "installers_and_images",
            Self::SourceAndGitRepos => "source_and_git_repos",
            Self::PersonalDocuments => "personal_documents",
            Self::MediaAssets => "media_assets",
            Self::Archives => "archives",
            Self::SystemAndRuntimes => "system_and_runtimes",
            Self::TempAndCache => "temp_and_cache",
            Self::GameDataAndSaves => "game_data_and_saves",
            Self::ScriptsAndConfigs => "scripts_and_configs",
            Self::Uncategorized => "uncategorized",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OrphanedAppResidue => "孤立软件残留",
            Self::InstallersAndImages => "安装包与镜像",
            Self::SourceAndGitRepos => "源码与 Git 仓库",
            Self::PersonalDocuments => "个人文档与资料",
            Self::MediaAssets => "影音与图片素材",
            Self::Archives => "压缩包与归档",
            Self::SystemAndRuntimes => "系统与运行时文件",
            Self::TempAndCache => "临时与缓存文件",
            Self::GameDataAndSaves => "游戏资源与存档",
            Self::ScriptsAndConfigs => "脚本与配置文件",
            Self::Uncategorized => "未归类杂项",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::OrphanedAppResidue => "孤立残留",
            Self::InstallersAndImages => "安装包",
            Self::SourceAndGitRepos => "源码/Git",
            Self::PersonalDocuments => "个人文档",
            Self::MediaAssets => "影音素材",
            Self::Archives => "压缩包",
            Self::SystemAndRuntimes => "系统组件",
            Self::TempAndCache => "临时缓存",
            Self::GameDataAndSaves => "游戏数据",
            Self::ScriptsAndConfigs => "脚本配置",
            Self::Uncategorized => "未归类",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::OrphanedAppResidue => {
                "位于应用数据或程序目录但未匹配到已安装软件，可能是卸载遗留目录"
            }
            Self::InstallersAndImages => "未关联到当前应用的安装程序、MSI、MSIX 与系统镜像文件",
            Self::SourceAndGitRepos => "包含 .git 的本地代码仓库及独立源代码工程文件",
            Self::PersonalDocuments => "PDF、Office 文档、Markdown、表格与电子书等个人资料",
            Self::MediaAssets => "图片、设计源文件、视频与音频素材",
            Self::Archives => "ZIP、7Z、RAR、TAR 等压缩归档包",
            Self::SystemAndRuntimes => "Windows 底层组件、驱动缓存、字体与公共运行库文件",
            Self::TempAndCache => "临时文件、下载中断残留、日志、崩溃转储与着色器缓存",
            Self::GameDataAndSaves => "未绑定到已安装游戏本体的存档、模组与资源包",
            Self::ScriptsAndConfigs => "批处理/PowerShell 脚本、配置文件、证书与独立快捷方式",
            Self::Uncategorized => "暂未命中内置规则的文件或目录，可在右侧手动指定归属或分类",
        }
    }

    pub fn cleanability_hint(self) -> &'static str {
        match self {
            Self::OrphanedAppResidue => "建议核对后清理或手动关联回对应应用",
            Self::InstallersAndImages => "软件装好后通常可归档或删除以释放空间",
            Self::TempAndCache => "属于再生型缓存/日志，通常可安全评估清理",
            Self::SourceAndGitRepos => "开发资产，建议保留并通过 Git 管理版本",
            Self::PersonalDocuments | Self::MediaAssets | Self::GameDataAndSaves => {
                "个人重要数据，建议保留或定期备份"
            }
            Self::SystemAndRuntimes => "系统或共享依赖，非必要请勿删除",
            Self::Archives | Self::ScriptsAndConfigs | Self::Uncategorized => {
                "按需检查内容后决定保留、归档或重分类"
            }
        }
    }

    pub fn accent_hex(self) -> u32 {
        match self {
            Self::OrphanedAppResidue => 0xC82D4B,
            Self::InstallersAndImages => 0xC2560C,
            Self::SourceAndGitRepos => 0x16805A,
            Self::PersonalDocuments => 0x1D6FA5,
            Self::MediaAssets => 0xA21CAF,
            Self::Archives => 0xA16207,
            Self::SystemAndRuntimes => 0x475569,
            Self::TempAndCache => 0xDC2626,
            Self::GameDataAndSaves => 0x4338CA,
            Self::ScriptsAndConfigs => 0x0F766E,
            Self::Uncategorized => 0x57534E,
        }
    }

    pub fn is_cleanup_candidate(self) -> bool {
        matches!(
            self,
            Self::OrphanedAppResidue | Self::InstallersAndImages | Self::TempAndCache
        )
    }
}

/// 应用来源方式
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallSource {
    RegistrySystem,
    RegistryUser,
    StorePackage,
    Portable,
    DownloadedInstaller,
    PackageManager,
    GitCloned,
}

impl InstallSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::RegistrySystem => "系统安装",
            Self::RegistryUser => "用户安装",
            Self::StorePackage => "商店应用",
            Self::Portable => "便携绿色版",
            Self::DownloadedInstaller => "下载安装包",
            Self::PackageManager => "包管理器",
            Self::GitCloned => "Git 克隆工具",
        }
    }
}

/// 文件在所属应用中的角色
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttributionRole {
    InstallFiles,
    UserData,
    Config,
    CacheAndLogs,
    Shortcut,
    Installer,
    GitRepo,
}

impl AttributionRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::InstallFiles => "主程序目录",
            Self::UserData => "用户数据",
            Self::Config => "配置与扩展",
            Self::CacheAndLogs => "缓存与日志",
            Self::Shortcut => "快捷方式",
            Self::Installer => "对应安装包",
            Self::GitRepo => "Git 仓库",
        }
    }

    pub fn accent_hex(self) -> u32 {
        match self {
            Self::InstallFiles => 0x1D6FA5,
            Self::UserData => 0x16805A,
            Self::Config => 0x6D28D9,
            Self::CacheAndLogs => 0xB45309,
            Self::Shortcut => 0x52606D,
            Self::Installer => 0xC2560C,
            Self::GitRepo => 0x0F766E,
        }
    }
}

/// 归属判定来源，用于向用户解释“为什么判定属于此应用”
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttributionSource {
    UserOverride,
    DirectInstallPath,
    ShortcutTarget,
    KnownAliasRule,
    PublisherOrNameMatch,
    InstallerNameMatch,
    PeMetadataMatch,
    GitRepositoryMatch,
}

impl AttributionSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::UserOverride => "手动规则",
            Self::DirectInstallPath => "安装路径直连",
            Self::ShortcutTarget => "快捷方式解析",
            Self::KnownAliasRule => "内置别名映射",
            Self::PublisherOrNameMatch => "名称/厂商匹配",
            Self::InstallerNameMatch => "安装包关联",
            Self::PeMetadataMatch => "PE 元数据识别",
            Self::GitRepositoryMatch => "Git 仓库识别",
        }
    }
}

/// 扫描到的 Git 仓库基础信息
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitRepoInfo {
    pub branch: String,
    pub remote_url: Option<String>,
    pub is_dirty: bool,
    pub last_commit_summary: Option<String>,
}

/// 目录内代表性大文件样本
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSample {
    pub relative_path: String,
    pub size_bytes: u64,
    pub extension: String,
}

/// 文件单元的归属判定结果
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileOwnership {
    Attributed {
        app_id: String,
        app_name: String,
        function_category: FunctionCategory,
        role: AttributionRole,
        confidence: u8,
        source: AttributionSource,
        evidence: String,
    },
    NonApp {
        category: NonAppCategory,
        confidence: u8,
        reason: String,
        /// 关联默认打开软件（仅作为辅助标注，绝不将个人作品体积计入该软件本体占用）
        #[serde(default)]
        associated_app: Option<String>,
    },
}

/// 扫描根目录类型，用于辅助判断目录语义（如 AppData 下未匹配目录倾向孤立残留）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanRootKind {
    ProgramFiles,
    UserPrograms,
    AppDataRoaming,
    AppDataLocal,
    AppDataLocalLow,
    ProgramData,
    Downloads,
    Desktop,
    StartMenu,
    UserDotDir,
    PackageManagerRoot,
    AppInstallLocation,
    CustomDirectory,
}

impl ScanRootKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::ProgramFiles => "Program Files",
            Self::UserPrograms => "用户程序目录",
            Self::AppDataRoaming => "AppData\\Roaming",
            Self::AppDataLocal => "AppData\\Local",
            Self::AppDataLocalLow => "AppData\\LocalLow",
            Self::ProgramData => "ProgramData",
            Self::Downloads => "下载目录",
            Self::Desktop => "桌面",
            Self::StartMenu => "开始菜单",
            Self::UserDotDir => "用户配置点目录",
            Self::PackageManagerRoot => "包管理器目录",
            Self::AppInstallLocation => "应用安装目录",
            Self::CustomDirectory => "自定义扫描目录",
        }
    }

    pub fn is_app_data_root(self) -> bool {
        matches!(
            self,
            Self::AppDataRoaming | Self::AppDataLocal | Self::AppDataLocalLow | Self::ProgramData
        )
    }

    pub fn is_install_root(self) -> bool {
        matches!(
            self,
            Self::ProgramFiles
                | Self::UserPrograms
                | Self::PackageManagerRoot
                | Self::AppInstallLocation
        )
    }
}

/// 磁盘上的一个目录或独立文件单元
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileUnit {
    pub id: String,
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub root_kind: ScanRootKind,
    pub root_label: String,
    pub size_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub modified_timestamp: Option<i64>,
    pub dominant_extension: Option<String>,
    pub extension_counts: Vec<(String, u64)>,
    pub top_files: Vec<FileSample>,
    pub git_info: Option<GitRepoInfo>,
    pub pe_product_name: Option<String>,
    pub pe_company_name: Option<String>,
    pub has_executable: bool,
    pub has_cache_or_log_signals: bool,
    /// 目录内是否检测到游戏/应用本地存档文件（如 .sav/.sl2/.rws 或 Saves/SaveGames 下有效数据）
    #[serde(default)]
    pub has_save_data_signals: bool,
    /// 目录内是否检测到本地密钥或账号凭证文件（如 id_rsa/adbkey/.credentials*/.keystore/.gpg）
    #[serde(default)]
    pub has_credential_signals: bool,
    /// 扫描该目录时是否遇到操作系统权限拒绝（PermissionDenied），防止把受保护系统目录误判为 0 B 孤立残留
    #[serde(default)]
    pub has_access_denied: bool,
    pub ownership: FileOwnership,
}

impl FileUnit {
    pub fn is_attributed(&self) -> bool {
        matches!(self.ownership, FileOwnership::Attributed { .. })
    }

    pub fn attributed_app_id(&self) -> Option<&str> {
        match &self.ownership {
            FileOwnership::Attributed { app_id, .. } => Some(app_id.as_str()),
            FileOwnership::NonApp { .. } => None,
        }
    }

    pub fn non_app_category(&self) -> Option<NonAppCategory> {
        match &self.ownership {
            FileOwnership::NonApp { category, .. } => Some(*category),
            FileOwnership::Attributed { .. } => None,
        }
    }
}

/// 归并后的应用记录
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppRecord {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub install_source: InstallSource,
    pub function_category: FunctionCategory,
    pub function_overridden: bool,
    pub function_reason: String,
    pub install_location: Option<String>,
    pub executable_path: Option<String>,
    /// 图标源路径（保留注册表 DisplayIcon、商店 Logo、主程序或快捷方式路径）
    #[serde(default)]
    pub icon_path: Option<String>,
    /// 图标资源索引（来自注册表 DisplayIcon 末尾 `,N`，默认为 0）
    #[serde(default)]
    pub icon_index: i32,
    pub uninstall_command: Option<String>,
    pub install_date: Option<String>,
    pub estimated_registry_bytes: Option<u64>,
    pub attributed_bytes: u64,
    pub attributed_file_count: u64,
    pub attributed_unit_ids: Vec<String>,
    pub role_bytes: BTreeMap<AttributionRole, u64>,
    pub shortcuts: Vec<String>,
    pub identity_tokens: Vec<String>,
    pub git_info: Option<GitRepoInfo>,
}

impl AppRecord {
    /// 展示用占用空间：优先使用实测归属磁盘大小，若未扫到安装目录则回退到注册表估算值
    pub fn display_bytes(&self) -> u64 {
        if self.attributed_bytes > 0 {
            self.attributed_bytes
        } else {
            self.estimated_registry_bytes.unwrap_or(0)
        }
    }
}

fn default_true() -> bool {
    true
}

/// 扫描范围配置（持久化到 config.toml）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanScopeConfig {
    pub scan_program_files: bool,
    pub scan_app_data: bool,
    pub scan_program_data: bool,
    pub scan_downloads_and_desktop: bool,
    pub scan_start_menu: bool,
    pub scan_user_dot_dirs: bool,
    pub custom_directories: Vec<String>,
    /// 单目录内统计大小的最大递归深度，避免极端深层 node_modules 卡死
    pub max_walk_depth: usize,
    /// 单目录最多遍历的文件上限，保证首屏扫描数秒完成
    pub max_files_per_unit: usize,
    /// 勾选进行全盘紧凑目录树索引的盘符列表（例如 `["D:\\"]`）
    #[serde(default)]
    pub full_scan_drives: Vec<String>,
    /// 全盘扫描时需要排除的目录路径列表（如备份目录或临时镜像目录）
    #[serde(default)]
    pub excluded_paths: Vec<String>,
    /// 是否启用本地索引缓存与增量复扫（落盘于 `%LOCALAPPDATA%\WinAtlas\cache`）
    #[serde(default = "default_true")]
    pub enable_index_cache: bool,
    /// 是否优先尝试 Everything 等极速只读通道（不可用时自动无缝回退）
    #[serde(default = "default_true")]
    pub prefer_fast_channel: bool,
}

impl Default for ScanScopeConfig {
    fn default() -> Self {
        Self {
            scan_program_files: true,
            scan_app_data: true,
            scan_program_data: true,
            scan_downloads_and_desktop: true,
            scan_start_menu: true,
            scan_user_dot_dirs: true,
            custom_directories: Vec::new(),
            max_walk_depth: 10,
            max_files_per_unit: 80_000,
            full_scan_drives: Vec::new(),
            excluded_paths: Vec::new(),
            enable_index_cache: true,
            prefer_fast_channel: true,
        }
    }
}

/// 用户自定义的分类与归属规则（持久化到 Git 管理的 rules.toml）
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserRules {
    /// app_id -> 自定义功能分类
    #[serde(default)]
    pub app_function_overrides: BTreeMap<String, FunctionCategory>,
    /// 规范化小写路径 -> app_id（强制归属到指定应用）
    #[serde(default)]
    pub path_app_overrides: BTreeMap<String, String>,
    /// 规范化小写路径 -> 非应用分类（强制归为某非应用分类）
    #[serde(default)]
    pub path_non_app_overrides: BTreeMap<String, NonAppCategory>,
    /// 小写扩展名（不含点，如 "unitypackage"） -> 非应用分类
    #[serde(default)]
    pub extension_non_app_overrides: BTreeMap<String, NonAppCategory>,
    /// app_id -> 用户备注
    #[serde(default)]
    pub app_notes: BTreeMap<String, String>,
    /// 用户声明为“多应用容器目录”的规范化小写路径列表（阻止自下而上继续合并内部软件）
    #[serde(default)]
    pub container_directories: Vec<String>,
}

/// 按功能汇总统计
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionBucketSummary {
    pub category: FunctionCategory,
    pub app_count: usize,
    pub unit_count: usize,
    pub total_bytes: u64,
    pub file_count: u64,
}

/// 按非应用分类汇总统计
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NonAppBucketSummary {
    pub category: NonAppCategory,
    pub unit_count: usize,
    pub total_bytes: u64,
    pub file_count: u64,
}

/// 一次完整扫描与归类分析的输出结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    pub scanned_at: String,
    pub duration_ms: u64,
    pub apps: Vec<AppRecord>,
    pub file_units: Vec<FileUnit>,
    pub function_summaries: Vec<FunctionBucketSummary>,
    pub non_app_summaries: Vec<NonAppBucketSummary>,
    pub total_attributed_bytes: u64,
    pub total_non_app_bytes: u64,
    pub total_cleanup_candidate_bytes: u64,
    pub total_attributed_units: usize,
    pub total_non_app_units: usize,
    pub total_git_repos: usize,
    pub scanned_roots: Vec<String>,
    /// 全盘双向交汇归属图（按勾选盘符各持有一棵紧凑树与压缩决策池）
    #[serde(skip)]
    pub volume_graphs: Vec<crate::classifier::convergence::VolumeAttributionGraph>,
    /// 各卷全盘字节守恒摘要（可序列化留档）
    #[serde(default)]
    pub volume_conservations: Vec<crate::classifier::convergence::VolumeConservationSummary>,
    /// 保留权威锚点库与后缀打开方式表，用于规则变更后零读盘原地重算
    #[serde(skip)]
    pub authority_anchors: crate::scanner::anchors::AuthorityAnchorSet,
    /// 步骤 7 专项空间体检预计算摘要（零磁盘 IO 缓存，供桌面端总览与目录树 O(1) 渲染复用）
    #[serde(skip)]
    pub bloat_summary: crate::classifier::bloat::BloatDiagnosticReport,
}

impl ScanReport {
    pub fn total_bytes(&self) -> u64 {
        self.total_attributed_bytes
            .saturating_add(self.total_non_app_bytes)
    }

    pub fn app_by_id(&self, id: &str) -> Option<&AppRecord> {
        self.apps.iter().find(|app| app.id == id)
    }

    pub fn unit_by_id(&self, id: &str) -> Option<&FileUnit> {
        self.file_units.iter().find(|unit| unit.id == id)
    }
}

/// 写入 Git 目录的轻量快照，便于跨时间对比和版本追踪
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogSnapshot {
    pub created_at: String,
    pub total_apps: usize,
    pub total_attributed_bytes: u64,
    pub total_non_app_bytes: u64,
    pub total_cleanup_candidate_bytes: u64,
    pub apps: Vec<SnapshotAppEntry>,
    pub non_app_totals: BTreeMap<NonAppCategory, u64>,
    /// 体积前 N 的大目录/大文件摘要（兼容旧快照文件，缺省为空）
    #[serde(default)]
    pub top_large_units: Vec<SnapshotUnitEntry>,
    /// 孤立软件残留清单摘要（兼容旧快照文件，缺省为空）
    #[serde(default)]
    pub orphan_residues: Vec<SnapshotUnitEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotAppEntry {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub function_category: FunctionCategory,
    pub install_source: InstallSource,
    pub total_bytes: u64,
}

/// 快照中记录的大体积目录/文件或孤立残留条目
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotUnitEntry {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub owner_label: String,
}

/// Git 提交历史条目
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommitEntry {
    pub short_hash: String,
    pub timestamp: String,
    pub message: String,
}

/// 当前扫描与上次 Git 快照之间的对比差异
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SnapshotDiff {
    pub baseline_created_at: Option<String>,
    pub added_apps: Vec<SnapshotAppEntry>,
    pub removed_apps: Vec<SnapshotAppEntry>,
    pub recategorized_apps: Vec<(String, FunctionCategory, FunctionCategory)>,
    pub attributed_bytes_delta: i64,
    pub non_app_bytes_delta: i64,
    pub cleanup_bytes_delta: i64,
    /// 相对上次快照新增进入大体积榜单的目录或文件
    #[serde(default)]
    pub new_large_units: Vec<SnapshotUnitEntry>,
    /// 相对上次快照新增的孤立软件残留
    #[serde(default)]
    pub added_orphans: Vec<SnapshotUnitEntry>,
    /// 相对上次快照已消失/被归属的孤立软件残留
    #[serde(default)]
    pub removed_orphans: Vec<SnapshotUnitEntry>,
}
