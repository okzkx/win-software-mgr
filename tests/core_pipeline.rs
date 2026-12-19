//! 核心端到端测试：验证功能分类、多信号文件归属、非应用 11 类划分、Git 仓库识别与 Git 快照对比。

use std::collections::BTreeMap;
use std::path::PathBuf;

use tempfile::TempDir;

use win_software_mgr::catalog::git_store::{
    GitCatalogStore, build_snapshot_from_report, diff_snapshots,
};
use win_software_mgr::classifier::function_classifier::classify_app_function;
use win_software_mgr::format::{format_bytes, format_signed_bytes, normalize_path_key};
use win_software_mgr::model::{
    AppRecord, AttributionRole, AttributionSource, FileOwnership, FileSample, FileUnit,
    FunctionCategory, GitRepoInfo, InstallSource, NonAppCategory, ScanRootKind, ScanScopeConfig,
    UserRules,
};
use win_software_mgr::scanner::filesystem::{ScanRootSpec, scan_file_units};
use win_software_mgr::scanner::portable_git::{inspect_git_repo, looks_like_installer_filename};
use win_software_mgr::scanner::shortcut_pe::ResolvedShortcut;
use win_software_mgr::scanner::windows_registry::{
    clean_icon_path, extract_dir_from_uninstall_command,
};
use win_software_mgr::scanner::{populate_identity_tokens, recompute_report};

fn make_app(
    id: &str,
    name: &str,
    publisher: Option<&str>,
    install_location: Option<&str>,
    exe: Option<&str>,
    source: InstallSource,
) -> AppRecord {
    let mut app = AppRecord {
        id: id.to_string(),
        name: name.to_string(),
        version: Some("1.0.0".to_string()),
        publisher: publisher.map(str::to_string),
        install_source: source,
        function_category: FunctionCategory::OtherApps,
        function_overridden: false,
        function_reason: String::new(),
        install_location: install_location.map(str::to_string),
        executable_path: exe.map(str::to_string),
        uninstall_command: None,
        install_date: None,
        estimated_registry_bytes: None,
        attributed_bytes: 0,
        attributed_file_count: 0,
        attributed_unit_ids: Vec::new(),
        role_bytes: BTreeMap::new(),
        shortcuts: Vec::new(),
        identity_tokens: Vec::new(),
        git_info: None,
    };
    populate_identity_tokens(&mut app);
    app
}

fn make_unit(
    path: &str,
    name: &str,
    is_dir: bool,
    root_kind: ScanRootKind,
    size_bytes: u64,
    ext: Option<&str>,
) -> FileUnit {
    FileUnit {
        id: normalize_path_key(path),
        name: name.to_string(),
        path: path.to_string(),
        is_dir,
        root_kind,
        root_label: root_kind.label().to_string(),
        size_bytes,
        file_count: if is_dir { 12 } else { 1 },
        dir_count: if is_dir { 3 } else { 0 },
        modified_timestamp: Some(1_760_000_000),
        dominant_extension: ext.map(str::to_string),
        extension_counts: ext.map(|e| vec![(e.to_string(), 10)]).unwrap_or_default(),
        top_files: vec![FileSample {
            relative_path: name.to_string(),
            size_bytes,
            extension: ext.unwrap_or("").to_string(),
        }],
        git_info: None,
        pe_product_name: None,
        pe_company_name: None,
        has_executable: ext == Some("exe"),
        has_cache_or_log_signals: false,
        ownership: FileOwnership::NonApp {
            category: NonAppCategory::Uncategorized,
            confidence: 0,
            reason: String::new(),
            associated_app: None,
        },
    }
}

#[test]
fn function_classification_handles_chinese_and_ambiguous_names() {
    let rules = UserRules::default();

    let cases = [
        (
            make_app(
                "vcredist",
                "Microsoft Visual C++ 2022 X64 Minimum Runtime",
                Some("Microsoft Corporation"),
                None,
                None,
                InstallSource::RegistrySystem,
            ),
            FunctionCategory::RuntimesAndFrameworks,
        ),
        (
            make_app(
                "webview2",
                "Microsoft Edge WebView2 Runtime",
                Some("Microsoft Corporation"),
                None,
                None,
                InstallSource::RegistrySystem,
            ),
            FunctionCategory::RuntimesAndFrameworks,
        ),
        (
            make_app(
                "vscode",
                "Microsoft Visual Studio Code",
                Some("Microsoft Corporation"),
                Some(r"C:\Users\demo\AppData\Local\Programs\Microsoft VS Code"),
                Some(r"C:\Users\demo\AppData\Local\Programs\Microsoft VS Code\Code.exe"),
                InstallSource::RegistryUser,
            ),
            FunctionCategory::Development,
        ),
        (
            make_app(
                "vs2022",
                "Visual Studio Community 2022",
                Some("Microsoft Corporation"),
                Some(r"C:\Program Files\Microsoft Visual Studio\2022\Community"),
                None,
                InstallSource::RegistrySystem,
            ),
            FunctionCategory::Development,
        ),
        (
            make_app(
                "unity6",
                "Unity 6000.1.0f1",
                Some("Unity Technologies ApS"),
                Some(r"C:\Program Files\Unity\Hub\Editor\6000.1.0f1"),
                None,
                InstallSource::RegistrySystem,
            ),
            FunctionCategory::CreativeAndDesign,
        ),
        (
            make_app(
                "wechat",
                "微信",
                Some("Tencent"),
                Some(r"C:\Program Files\Tencent\WeChat"),
                None,
                InstallSource::RegistrySystem,
            ),
            FunctionCategory::Communication,
        ),
        (
            make_app(
                "jianying",
                "剪映专业版",
                Some("ByteDance"),
                None,
                None,
                InstallSource::RegistryUser,
            ),
            FunctionCategory::CreativeAndDesign,
        ),
        (
            make_app(
                "ollama",
                "Ollama",
                Some("Ollama"),
                None,
                None,
                InstallSource::RegistryUser,
            ),
            FunctionCategory::AiAndAutomation,
        ),
        (
            make_app(
                "everything",
                "Everything 1.4.1",
                Some("voidtools"),
                None,
                None,
                InstallSource::RegistrySystem,
            ),
            FunctionCategory::SystemUtilities,
        ),
        (
            make_app(
                "steam",
                "Steam",
                Some("Valve Corporation"),
                None,
                None,
                InstallSource::RegistrySystem,
            ),
            FunctionCategory::Gaming,
        ),
        (
            make_app(
                "chrome",
                "Google Chrome",
                Some("Google LLC"),
                None,
                None,
                InstallSource::RegistrySystem,
            ),
            FunctionCategory::BrowserAndNetwork,
        ),
        (
            make_app(
                "nvidia",
                "NVIDIA Graphics Driver",
                Some("NVIDIA Corporation"),
                None,
                None,
                InstallSource::RegistrySystem,
            ),
            FunctionCategory::SecurityAndDrivers,
        ),
    ];

    for (app, expected) in cases {
        let (actual, overridden, _) = classify_app_function(&app, &rules);
        assert_eq!(actual, expected, "应用 {} 分类不符", app.name);
        assert!(!overridden);
    }

    // 验证用户手动覆盖规则优先级最高
    let mut override_rules = UserRules::default();
    override_rules
        .app_function_overrides
        .insert("wechat".to_string(), FunctionCategory::ProductivityAndOffice);
    let wechat = make_app(
        "wechat",
        "微信",
        Some("Tencent"),
        None,
        None,
        InstallSource::RegistrySystem,
    );
    let (actual, overridden, _) = classify_app_function(&wechat, &override_rules);
    assert_eq!(actual, FunctionCategory::ProductivityAndOffice);
    assert!(overridden);
}

#[test]
fn attribution_and_non_app_classification_end_to_end() {
    let apps = vec![
        make_app(
            "vscode",
            "Microsoft Visual Studio Code",
            Some("Microsoft Corporation"),
            Some(r"C:\Users\demo\AppData\Local\Programs\Microsoft VS Code"),
            Some(r"C:\Users\demo\AppData\Local\Programs\Microsoft VS Code\Code.exe"),
            InstallSource::RegistryUser,
        ),
        make_app(
            "obsidian",
            "Obsidian",
            Some("Obsidian"),
            Some(r"C:\Users\demo\AppData\Local\Programs\Obsidian"),
            Some(r"C:\Users\demo\AppData\Local\Programs\Obsidian\Obsidian.exe"),
            InstallSource::RegistryUser,
        ),
    ];

    // 1. 直接安装目录 -> VS Code InstallFiles
    let u_install = make_unit(
        r"C:\Users\demo\AppData\Local\Programs\Microsoft VS Code",
        "Microsoft VS Code",
        true,
        ScanRootKind::UserPrograms,
        500_000_000,
        Some("dll"),
    );
    // 2. AppData 别名目录 -> VS Code Config
    let u_appdata = make_unit(
        r"C:\Users\demo\AppData\Roaming\Code",
        "Code",
        true,
        ScanRootKind::AppDataRoaming,
        120_000_000,
        Some("json"),
    );
    // 3. 快捷方式目标解析 -> Obsidian Shortcut
    let u_shortcut = make_unit(
        r"C:\Users\demo\Desktop\Obsidian.lnk",
        "Obsidian.lnk",
        false,
        ScanRootKind::Desktop,
        2_048,
        Some("lnk"),
    );
    // 4. 下载目录中匹配已安装应用的安装包 -> Obsidian Installer
    let mut u_matched_installer = make_unit(
        r"C:\Users\demo\Downloads\Obsidian-1.7.4-setup.exe",
        "Obsidian-1.7.4-setup.exe",
        false,
        ScanRootKind::Downloads,
        85_000_000,
        Some("exe"),
    );
    u_matched_installer.pe_product_name = Some("Obsidian".to_string());

    // 5. 未安装软件的 AppData 残留 -> OrphanedAppResidue
    let mut u_orphan = make_unit(
        r"C:\Users\demo\AppData\Roaming\OldUninstalledTool",
        "OldUninstalledTool",
        true,
        ScanRootKind::AppDataRoaming,
        45_000_000,
        Some("ldb"),
    );
    u_orphan.has_cache_or_log_signals = true;

    // 6. 下载目录中的未安装软件安装包 -> InstallersAndImages
    let u_standalone_iso = make_unit(
        r"C:\Users\demo\Downloads\ubuntu-24.04.iso",
        "ubuntu-24.04.iso",
        false,
        ScanRootKind::Downloads,
        2_500_000_000,
        Some("iso"),
    );

    // 7. 个人文档 PDF -> PersonalDocuments
    let u_pdf = make_unit(
        r"C:\Users\demo\Downloads\架构设计文档.pdf",
        "架构设计文档.pdf",
        false,
        ScanRootKind::Downloads,
        4_000_000,
        Some("pdf"),
    );

    // 8. 本地 Git 仓库 -> SourceAndGitRepos
    let mut u_git = make_unit(
        r"D:\Workspace\my-tool",
        "my-tool",
        true,
        ScanRootKind::CustomDirectory,
        18_000_000,
        Some("rs"),
    );
    u_git.git_info = Some(GitRepoInfo {
        branch: "main".to_string(),
        remote_url: Some("https://github.com/example/my-tool.git".to_string()),
        is_dirty: false,
        last_commit_summary: Some("init".to_string()),
    });

    // 9. 系统 Shader 缓存 -> TempAndCache（不能误报成孤立残留）
    let u_dxcache = make_unit(
        r"C:\Users\demo\AppData\Local\D3DSCache",
        "D3DSCache",
        true,
        ScanRootKind::AppDataLocal,
        30_000_000,
        Some("bin"),
    );

    let shortcuts = vec![ResolvedShortcut {
        shortcut_path: PathBuf::from(r"C:\Users\demo\Desktop\Obsidian.lnk"),
        shortcut_name: "Obsidian".to_string(),
        target_path: PathBuf::from(r"C:\Users\demo\AppData\Local\Programs\Obsidian\Obsidian.exe"),
    }];

    let report = recompute_report(
        apps,
        vec![
            u_install,
            u_appdata,
            u_shortcut,
            u_matched_installer,
            u_orphan,
            u_standalone_iso,
            u_pdf,
            u_git,
            u_dxcache,
        ],
        &shortcuts,
        &UserRules::default(),
        vec!["test".to_string()],
        12,
    );

    // 验证 VS Code 正确汇总安装目录 + AppData\Roaming\Code
    let vscode = report.app_by_id("vscode").expect("vscode 应存在");
    assert_eq!(vscode.attributed_bytes, 620_000_000);
    assert_eq!(vscode.attributed_unit_ids.len(), 2);
    assert_eq!(
        vscode.role_bytes.get(&AttributionRole::InstallFiles),
        Some(&500_000_000)
    );
    assert_eq!(
        vscode.role_bytes.get(&AttributionRole::Config),
        Some(&120_000_000)
    );

    // 验证快捷方式与安装包归属到 Obsidian
    let obsidian = report.app_by_id("obsidian").expect("obsidian 应存在");
    assert_eq!(obsidian.attributed_unit_ids.len(), 2);
    assert_eq!(
        obsidian.role_bytes.get(&AttributionRole::Installer),
        Some(&85_000_000)
    );

    // 验证非应用分类各得其所
    let orphan = report
        .unit_by_id(&normalize_path_key(
            r"C:\Users\demo\AppData\Roaming\OldUninstalledTool",
        ))
        .unwrap();
    assert_eq!(
        orphan.non_app_category(),
        Some(NonAppCategory::OrphanedAppResidue)
    );

    let iso = report
        .unit_by_id(&normalize_path_key(
            r"C:\Users\demo\Downloads\ubuntu-24.04.iso",
        ))
        .unwrap();
    assert_eq!(
        iso.non_app_category(),
        Some(NonAppCategory::InstallersAndImages)
    );

    let pdf = report
        .unit_by_id(&normalize_path_key(
            r"C:\Users\demo\Downloads\架构设计文档.pdf",
        ))
        .unwrap();
    assert_eq!(
        pdf.non_app_category(),
        Some(NonAppCategory::PersonalDocuments)
    );

    let git_unit = report
        .unit_by_id(&normalize_path_key(r"D:\Workspace\my-tool"))
        .unwrap();
    assert_eq!(
        git_unit.non_app_category(),
        Some(NonAppCategory::SourceAndGitRepos)
    );

    let dxcache = report
        .unit_by_id(&normalize_path_key(
            r"C:\Users\demo\AppData\Local\D3DSCache",
        ))
        .unwrap();
    assert_eq!(
        dxcache.non_app_category(),
        Some(NonAppCategory::TempAndCache)
    );

    // 验证手动规则把孤立残留绑定回 VS Code
    let mut manual_rules = UserRules::default();
    manual_rules.path_app_overrides.insert(
        normalize_path_key(r"C:\Users\demo\AppData\Roaming\OldUninstalledTool"),
        "vscode".to_string(),
    );
    let report_manual = recompute_report(
        report.apps.clone(),
        report.file_units.clone(),
        &shortcuts,
        &manual_rules,
        vec!["test".to_string()],
        5,
    );
    let rebound = report_manual
        .unit_by_id(&normalize_path_key(
            r"C:\Users\demo\AppData\Roaming\OldUninstalledTool",
        ))
        .unwrap();
    match &rebound.ownership {
        FileOwnership::Attributed {
            app_id,
            source,
            confidence,
            ..
        } => {
            assert_eq!(app_id, "vscode");
            assert_eq!(*source, AttributionSource::UserOverride);
            assert_eq!(*confidence, 100);
        }
        other => panic!("期望被手动归属到 vscode，实际为 {other:?}"),
    }
}

#[test]
fn git_catalog_store_roundtrip_commit_and_diff() {
    let tmp = TempDir::new().expect("创建临时目录失败");
    let store = GitCatalogStore::open(tmp.path().join("catalog")).expect("初始化 Git 清册失败");
    assert!(store.git_available(), "环境应安装了 git");

    let mut rules = UserRules::default();
    rules
        .app_function_overrides
        .insert("custom-tool".to_string(), FunctionCategory::SystemUtilities);
    let config = ScanScopeConfig {
        custom_directories: vec![r"D:\Tools".to_string()],
        ..Default::default()
    };

    let report_v1 = recompute_report(
        vec![make_app(
            "vscode",
            "Visual Studio Code",
            Some("Microsoft"),
            Some(r"C:\Apps\VSCode"),
            None,
            InstallSource::RegistryUser,
        )],
        vec![make_unit(
            r"C:\Apps\VSCode",
            "VSCode",
            true,
            ScanRootKind::UserPrograms,
            100_000,
            Some("exe"),
        )],
        &[],
        &rules,
        vec!["v1".to_string()],
        10,
    );

    let commit1 = store
        .save_snapshot_and_commit(&report_v1, &rules, &config, Some("首次盘点基线"))
        .expect("第一次 Git 快照提交失败");
    assert!(commit1.message.contains("首次盘点基线"));
    assert!(!store.has_uncommitted_changes());

    // 校验 config/rules 持久化读取一致
    assert_eq!(store.load_config(), config);
    assert_eq!(store.load_rules(), rules);

    // 第二次扫描新增一个应用且体积增长，校验差异对比
    let report_v2 = recompute_report(
        vec![
            make_app(
                "vscode",
                "Visual Studio Code",
                Some("Microsoft"),
                Some(r"C:\Apps\VSCode"),
                None,
                InstallSource::RegistryUser,
            ),
            make_app(
                "blender",
                "Blender 4.3",
                Some("Blender Foundation"),
                Some(r"C:\Apps\Blender"),
                None,
                InstallSource::RegistrySystem,
            ),
        ],
        vec![
            make_unit(
                r"C:\Apps\VSCode",
                "VSCode",
                true,
                ScanRootKind::UserPrograms,
                100_000,
                Some("exe"),
            ),
            make_unit(
                r"C:\Apps\Blender",
                "Blender",
                true,
                ScanRootKind::ProgramFiles,
                400_000,
                Some("exe"),
            ),
        ],
        &[],
        &rules,
        vec!["v2".to_string()],
        15,
    );

    let diff = store.compute_diff_against_latest(&report_v2);
    assert_eq!(diff.added_apps.len(), 1);
    assert_eq!(diff.added_apps[0].id, "blender");
    assert_eq!(diff.removed_apps.len(), 0);
    assert_eq!(diff.attributed_bytes_delta, 400_000);

    let snap1 = build_snapshot_from_report(&report_v1);
    let snap2 = build_snapshot_from_report(&report_v2);
    let direct_diff = diff_snapshots(&snap1, &snap2);
    assert_eq!(direct_diff.added_apps.len(), 1);

    let commits = store.list_commits(10);
    assert_eq!(commits.len(), 1);

    let md_path = store
        .export_markdown_report(&report_v2)
        .expect("导出 Markdown 报告失败");
    let md_text = std::fs::read_to_string(&md_path).expect("读取 Markdown 报告失败");
    assert!(md_text.contains("WinAtlas"));
    assert!(md_text.contains("按功能分类的应用汇总"));
}

#[test]
fn snapshot_backward_compat_and_large_item_orphan_diff_work() {
    // 1. 旧版 snapshot.json（无 top_large_units 与 orphan_residues 字段）必须向后兼容反序列化
    let legacy_json = r#"{
        "created_at": "2026-01-01 10:00:00",
        "total_apps": 1,
        "total_attributed_bytes": 100000,
        "total_non_app_bytes": 50000,
        "total_cleanup_candidate_bytes": 20000,
        "apps": [],
        "non_app_totals": {}
    }"#;
    let legacy: win_software_mgr::model::CatalogSnapshot =
        serde_json::from_str(legacy_json).expect("旧版快照 JSON 必须能正常反序列化");
    assert!(legacy.top_large_units.is_empty());
    assert!(legacy.orphan_residues.is_empty());

    // 2. 新版快照对比：追踪新增大体积占用项 + 新增/消除孤立残留
    let mut old_orphan = make_unit(
        r"C:\Users\demo\AppData\Roaming\LegacyTool",
        "LegacyTool",
        true,
        ScanRootKind::AppDataRoaming,
        30_000_000,
        Some("ldb"),
    );
    old_orphan.has_cache_or_log_signals = true;

    let report_v1 = recompute_report(
        vec![make_app(
            "vscode",
            "Visual Studio Code",
            Some("Microsoft"),
            Some(r"C:\Apps\VSCode"),
            None,
            InstallSource::RegistryUser,
        )],
        vec![
            make_unit(
                r"C:\Apps\VSCode",
                "VSCode",
                true,
                ScanRootKind::UserPrograms,
                200_000_000,
                Some("exe"),
            ),
            old_orphan,
        ],
        &[],
        &UserRules::default(),
        vec!["v1".to_string()],
        10,
    );

    let mut new_orphan = make_unit(
        r"C:\Users\demo\AppData\Roaming\RemovedGameHelper",
        "RemovedGameHelper",
        true,
        ScanRootKind::AppDataRoaming,
        80_000_000,
        Some("log"),
    );
    new_orphan.has_cache_or_log_signals = true;

    let report_v2 = recompute_report(
        vec![make_app(
            "vscode",
            "Visual Studio Code",
            Some("Microsoft"),
            Some(r"C:\Apps\VSCode"),
            None,
            InstallSource::RegistryUser,
        )],
        vec![
            make_unit(
                r"C:\Apps\VSCode",
                "VSCode",
                true,
                ScanRootKind::UserPrograms,
                200_000_000,
                Some("exe"),
            ),
            make_unit(
                r"C:\Users\demo\Downloads\BigModelWeights.gguf",
                "BigModelWeights.gguf",
                false,
                ScanRootKind::Downloads,
                4_500_000_000,
                Some("gguf"),
            ),
            new_orphan,
        ],
        &[],
        &UserRules::default(),
        vec!["v2".to_string()],
        12,
    );

    let snap1 = build_snapshot_from_report(&report_v1);
    let snap2 = build_snapshot_from_report(&report_v2);
    assert!(!snap1.top_large_units.is_empty());
    assert_eq!(snap1.orphan_residues.len(), 1);
    assert_eq!(snap2.orphan_residues.len(), 1);

    let diff = diff_snapshots(&snap1, &snap2);
    assert!(
        diff.new_large_units
            .iter()
            .any(|u| u.name == "BigModelWeights.gguf"),
        "应检测到新增大体积占用项 BigModelWeights.gguf: {:?}",
        diff.new_large_units
    );
    assert_eq!(diff.added_orphans.len(), 1);
    assert_eq!(diff.added_orphans[0].name, "RemovedGameHelper");
    assert_eq!(diff.removed_orphans.len(), 1);
    assert_eq!(diff.removed_orphans[0].name, "LegacyTool");
}

#[test]
fn filesystem_and_git_repo_scanner_reads_real_temp_tree() {
    let tmp = TempDir::new().expect("创建临时目录失败");
    let repo_dir = tmp.path().join("demo-repo");
    std::fs::create_dir_all(repo_dir.join(".git").join("logs")).unwrap();
    std::fs::write(repo_dir.join(".git").join("HEAD"), "ref: refs/heads/develop\n").unwrap();
    std::fs::write(
        repo_dir.join(".git").join("config"),
        "[remote \"origin\"]\n\turl = https://github.com/test/demo-repo.git\n",
    )
    .unwrap();
    std::fs::write(
        repo_dir.join(".git").join("logs").join("HEAD"),
        "0000 1111 dev <dev@local> 1700000000 +0800\tcommit: 实现核心功能\n",
    )
    .unwrap();
    std::fs::write(repo_dir.join("main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(tmp.path().join("notes.pdf"), vec![0u8; 4096]).unwrap();

    let git_info = inspect_git_repo(&repo_dir).expect("应能解析 .git 仓库信息");
    assert_eq!(git_info.branch, "develop");
    assert_eq!(
        git_info.remote_url.as_deref(),
        Some("https://github.com/test/demo-repo.git")
    );
    assert_eq!(
        git_info.last_commit_summary.as_deref(),
        Some("实现核心功能")
    );

    let units = scan_file_units(
        &[ScanRootSpec {
            path: tmp.path().to_path_buf(),
            kind: ScanRootKind::CustomDirectory,
            label: "测试目录".to_string(),
            expand_vendor_containers: false,
            only_dot_dirs: false,
        }],
        &ScanScopeConfig::default(),
    );
    assert_eq!(units.len(), 2);
    assert!(units.iter().any(|u| u.name == "demo-repo" && u.git_info.is_some()));
    assert!(units.iter().any(|u| u.name == "notes.pdf" && u.size_bytes == 4096));
}

#[test]
fn helper_utilities_work_correctly() {
    assert_eq!(format_bytes(0), "0 B");
    assert_eq!(format_bytes(1536), "1.5 KB");
    assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.00 GB");
    assert_eq!(format_signed_bytes(-2048), "-2.0 KB");
    assert_eq!(format_signed_bytes(1024), "+1.0 KB");

    assert_eq!(
        clean_icon_path(r#""C:\Program Files\App\app.exe",0"#).as_deref(),
        Some(r"C:\Program Files\App\app.exe")
    );
    assert_eq!(
        extract_dir_from_uninstall_command(r#""C:\Program Files\MyApp\unins000.exe" /SILENT"#)
            .as_deref(),
        Some(r"C:\Program Files\MyApp")
    );
    assert_eq!(
        extract_dir_from_uninstall_command("MsiExec.exe /X{1234}"),
        None
    );

    assert!(looks_like_installer_filename("VSCodeUserSetup-x64-1.95.exe"));
    assert!(looks_like_installer_filename("7z2408-x64.msi"));
    assert!(!looks_like_installer_filename("Everything.exe"));
}

#[test]
fn steam_vdf_and_acf_parser_and_nested_install_dirs_work() {
    use std::collections::HashSet;
    use win_software_mgr::format::normalize_path_ref;
    use win_software_mgr::scanner::filesystem::scan_additional_install_dirs;
    use win_software_mgr::scanner::is_safe_app_install_dir;
    use win_software_mgr::scanner::steam::{parse_appmanifest_acf, parse_library_folders_vdf};

    let vdf = r#"
"libraryfolders"
{
    "0"
    {
        "path"      "C:\\Program Files (x86)\\Steam"
    }
    "1"
    {
        "path"      "D:\\Steam"
    }
}
"#;
    let libs = parse_library_folders_vdf(vdf);
    assert_eq!(libs.len(), 2);
    assert_eq!(libs[1], PathBuf::from(r"D:\Steam"));

    let acf = r#"
"AppState"
{
    "appid"         "457140"
    "name"          "Oxygen Not Included"
    "installdir"    "OxygenNotIncluded"
    "SizeOnDisk"    "4298628651"
}
"#;
    let manifest = parse_appmanifest_acf(acf, &PathBuf::from(r"D:\Steam\steamapps"))
        .expect("应解析出 Steam 游戏清单");
    assert_eq!(manifest.appid, "457140");
    assert_eq!(
        manifest.install_dir,
        PathBuf::from(r"D:\Steam\steamapps\common\OxygenNotIncluded")
    );
    assert_eq!(manifest.size_on_disk, Some(4_298_628_651));

    // 验证不会把 Steam 图标缓存目录误当成游戏安装路径
    assert!(!is_safe_app_install_dir(
        r"c:\program files (x86)\steam\steam\games"
    ));
    assert!(is_safe_app_install_dir(
        r"d:\steam\steamapps\common\oxygennotincluded"
    ));

    // 验证嵌套游戏目录（如 WeGame 内嵌 DeltaForce）互不重复计费
    let tmp = TempDir::new().unwrap();
    let launcher_dir = tmp.path().join("WeGame");
    let game_dir = launcher_dir.join("WeGameApps").join("DeltaForce");
    std::fs::create_dir_all(&game_dir).unwrap();
    std::fs::write(launcher_dir.join("wegame.exe"), vec![0u8; 1024]).unwrap();
    std::fs::write(game_dir.join("delta.pak"), vec![0u8; 8192]).unwrap();

    let excluded: HashSet<String> = [
        normalize_path_ref(&launcher_dir),
        normalize_path_ref(&game_dir),
    ]
    .into_iter()
    .collect();
    let units = scan_additional_install_dirs(
        &[
            (launcher_dir.clone(), "应用安装目录".to_string()),
            (game_dir.clone(), "WeGame 游戏库".to_string()),
        ],
        &HashSet::new(),
        &excluded,
        &ScanScopeConfig::default(),
    );
    assert_eq!(units.len(), 2);
    let launcher_unit = units.iter().find(|u| u.name == "WeGame").unwrap();
    let game_unit = units.iter().find(|u| u.name == "DeltaForce").unwrap();
    assert_eq!(launcher_unit.size_bytes, 1024);
    assert_eq!(game_unit.size_bytes, 8192);
}

#[test]
fn bidirectional_convergence_subtree_inheritance_f02_dedup_and_conservation_end_to_end() {
    use win_software_mgr::classifier::classify_and_attribute_with_anchors;
    use win_software_mgr::classifier::convergence::{AttributionDecision, converge_volume_tree};
    use win_software_mgr::format::normalize_path_key;
    use win_software_mgr::fs_tree::{WalkOptions, walk_directory_to_tree};
    use win_software_mgr::scanner::anchors::{
        AuthorityAnchor, AuthorityAnchorSet, AuthorityAnchorSource, FileAssociationInfo,
    };
    use win_software_mgr::scanner::recompute_report_full;

    // 1. 构造真实临时磁盘目录树，验证全盘扫描 -> 三步双向交汇 -> 规则改写原地重算 -> 严格 0 B 守恒
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    let games_dir = root.join("Games").join("MyRPG");
    let soft_dir = root.join("Softwares").join("SoloPortable").join("bin");
    let work_dir = root.join("Work").join("3D");
    let custom_dir = root.join("CustomRuleRoot").join("Deep");
    std::fs::create_dir_all(&games_dir).unwrap();
    std::fs::create_dir_all(&soft_dir).unwrap();
    std::fs::create_dir_all(&work_dir).unwrap();
    std::fs::create_dir_all(&custom_dir).unwrap();

    std::fs::write(games_dir.join("rpg.pak"), vec![1u8; 4096]).unwrap();
    std::fs::write(soft_dir.join("solo.exe"), vec![2u8; 2048]).unwrap();
    std::fs::write(work_dir.join("hero.blend"), vec![3u8; 3072]).unwrap();
    std::fs::write(custom_dir.join("a.bin"), vec![4u8; 1024]).unwrap();
    std::fs::write(custom_dir.join("b.zip"), vec![5u8; 512]).unwrap();

    let tree = walk_directory_to_tree(root, &WalkOptions::default());
    assert_eq!(tree.stats.total_bytes, 4096 + 2048 + 3072 + 1024 + 512);

    let mut apps = vec![
        make_app(
            "blender",
            "Blender",
            Some("Blender Foundation"),
            Some(r"C:\Program Files\Blender"),
            None,
            InstallSource::RegistrySystem,
        ),
        make_app(
            "myrpg",
            "MyRPG",
            Some("Indie"),
            Some(&games_dir.to_string_lossy()),
            None,
            InstallSource::RegistrySystem,
        ),
    ];

    let mut anchors = AuthorityAnchorSet::default();
    anchors.insert_anchor(AuthorityAnchor {
        path_key: games_dir.to_string_lossy().into_owned(),
        app_id_hint: "myrpg".to_string(),
        app_name: "MyRPG".to_string(),
        source: AuthorityAnchorSource::GameLauncherManifest,
        role: AttributionRole::InstallFiles,
        confidence: 97,
        detail: "测试游戏清单锚点".to_string(),
    });
    anchors.file_associations.insert(
        "blend".to_string(),
        FileAssociationInfo {
            extension: "blend".to_string(),
            prog_id: "blendfile".to_string(),
            app_name: "Blender".to_string(),
            executable_path: Some(r"C:\Program Files\Blender\blender.exe".to_string()),
        },
    );

    let mut rules = UserRules::default();
    rules.path_app_overrides.insert(
        normalize_path_key(&root.join("CustomRuleRoot").to_string_lossy()),
        "blender".to_string(),
    );
    rules.path_non_app_overrides.insert(
        normalize_path_key(&custom_dir.join("b.zip").to_string_lossy()),
        NonAppCategory::Archives,
    );

    let graph = converge_volume_tree(tree, &mut apps, &anchors, &rules);
    assert!(graph.conservation.is_exact(), "全盘守恒误差必须严格为 0 B");
    assert_eq!(graph.conservation.promoted_portable_apps, 1);

    // 验证个人 .blend 作品附带 Blender 标注但不算入 Blender 归属体积
    let blend_id = graph
        .tree
        .find_node_by_path(&work_dir.join("hero.blend").to_string_lossy())
        .unwrap();
    match graph.decision_of(blend_id).unwrap() {
        AttributionDecision::NonApp {
            category,
            associated_app,
            ..
        } => {
            assert_eq!(*category, NonAppCategory::MediaAssets);
            assert_eq!(associated_app.as_deref(), Some("Blender"));
        }
        other => panic!("期望 NonApp(MediaAssets)，实际 {other:?}"),
    }

    // 验证父目录规则子树继承 + 子文件覆盖优先
    let a_id = graph
        .tree
        .find_node_by_path(&custom_dir.join("a.bin").to_string_lossy())
        .unwrap();
    let b_id = graph
        .tree
        .find_node_by_path(&custom_dir.join("b.zip").to_string_lossy())
        .unwrap();
    assert_eq!(graph.decision_of(a_id).and_then(|d| d.app_id()), Some("blender"));
    assert!(matches!(
        graph.decision_of(b_id),
        Some(AttributionDecision::NonApp {
            category: NonAppCategory::Archives,
            ..
        })
    ));

    // 2. 验证 F-02：同应用下 0 B 开始菜单同名空壳目录被过滤，不产生重复子单元
    let mut f02_apps = vec![make_app(
        "maple",
        "冒险岛online",
        Some("Shulong"),
        Some(r"D:\Games\冒险岛online"),
        None,
        InstallSource::RegistrySystem,
    )];
    let mut f02_units = vec![
        make_unit(
            r"D:\Games\冒险岛online",
            "冒险岛online",
            true,
            ScanRootKind::AppInstallLocation,
            10_000,
            None,
        ),
        make_unit(
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\冒险岛online",
            "冒险岛online",
            true,
            ScanRootKind::StartMenu,
            0,
            None,
        ),
    ];
    f02_units[1].file_count = 0;

    classify_and_attribute_with_anchors(&mut f02_apps, &mut f02_units, &[], &anchors, &UserRules::default());
    assert_eq!(
        f02_apps[0].attributed_unit_ids.len(),
        1,
        "F-02：0 B 空壳开始菜单同名目录应被去重，不重复挂在应用下"
    );

    // 3. 验证规则变更后 recompute_report_full 零读盘原地重算且守恒保持精确
    let report = recompute_report(apps.clone(), f02_units, &[], &rules, vec![], 10);
    let mut report_with_graph = report;
    report_with_graph.volume_graphs = vec![graph];
    report_with_graph.authority_anchors = anchors;

    let mut updated_rules = rules.clone();
    updated_rules.path_non_app_overrides.insert(
        normalize_path_key(&root.join("CustomRuleRoot").to_string_lossy()),
        NonAppCategory::PersonalDocuments,
    );
    updated_rules
        .path_app_overrides
        .remove(&normalize_path_key(&root.join("CustomRuleRoot").to_string_lossy()));

    let recomputed = recompute_report_full(report_with_graph, &updated_rules);
    assert_eq!(recomputed.volume_graphs.len(), 1);
    assert!(recomputed.volume_graphs[0].conservation.is_exact());
    let updated_a = recomputed.volume_graphs[0].decision_of(a_id).unwrap();
    assert!(matches!(
        updated_a,
        AttributionDecision::NonApp {
            category: NonAppCategory::PersonalDocuments,
            ..
        }
    ));
}
