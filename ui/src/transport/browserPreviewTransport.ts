import type {
  AppFolderGroupDto,
  AppInspectorDto,
  AppListItemDto,
  AppPreferences,
  BootstrapDto,
  CleanupExecutionReport,
  CleanupPlan,
  CommitResultDto,
  DesktopLaunchHintsDto,
  DiskTreeChildrenDto,
  DiskTreeSearchDto,
  ExportReportDto,
  FileUnitInspectorDto,
  FileUnitListItemDto,
  FolderBucketDto,
  FunctionCategory,
  GitCatalogStateDto,
  ListAppFoldersDto,
  ListAppFoldersReq,
  ListAppsDto,
  ListAppsReq,
  ListFileUnitsDto,
  ListFileUnitsReq,
  LocatePathDto,
  MutationRefreshDto,
  OverviewDto,
  ScanScopeConfig,
  ScanStatusDto,
  TreeNodeInspectorDto,
} from '../types';
import { normalizeThemeId } from '../types';
import type { WinAtlasTransport } from './types';

function makeSvgIcon(bg: string, fg: string, glyph: string): string {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect x="2" y="2" width="28" height="28" rx="7" fill="${bg}"/><text x="16" y="21" text-anchor="middle" font-family="system-ui,sans-serif" font-size="14" font-weight="700" fill="${fg}">${glyph}</text></svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}

const PREVIEW_ICONS: Record<string, string | null> = {
  'git-scm': makeSvgIcon('#f05033', '#ffffff', 'G'),
  'jetbrains-rider': makeSvgIcon('#222430', '#ff318c', 'RD'),
  steam: makeSvgIcon('#1b2838', '#66c0f4', 'S'),
  '7zip': makeSvgIcon('#1f2937', '#f8fafc', '7z'),
  'win-software-mgr': makeSvgIcon('#1b568e', '#fcfcf3', 'W'),
  'agy-steps': makeSvgIcon('#16794f', '#ffffff', 'A'),
  'projects-mgr': makeSvgIcon('#0f6ca3', '#ffffff', 'P'),
  ripgrep: makeSvgIcon('#b45309', '#ffffff', 'rg'),
  comfyui: makeSvgIcon('#6d28d9', '#ffffff', 'C'),
  vscode: makeSvgIcon('#007acc', '#ffffff', 'VS'),
  cursor: makeSvgIcon('#111827', '#f8fafc', 'Cu'),
  discord: makeSvgIcon('#5865f2', '#ffffff', 'D'),
  'legacy-driver': null,
};

/**
 * 独立浏览器预览传输实现（仅在无 Tauri / 无 MCP 宿主时启用）：
 * 让本地 Vite 预览与 Harness 内置浏览器能够完整体验三主题、真实图标、按文件夹/残留分类、自定义右键菜单与全链路微动效。
 */
export class BrowserPreviewTransport implements WinAtlasTransport {
  private prefs: AppPreferences = {
    theme: 'light',
    uiZoom: 1.0,
    windowWidth: 1360,
    windowHeight: 840,
    windowX: null,
    windowY: null,
    maximized: false,
    sidebarCollapsed: false,
    sidebarWidth: 244,
    inspectorVisible: true,
    inspectorWidth: 380,
    defaultView: 'overview',
    autoScanOnStart: false,
  };

  private revision = 3;
  private customDirs: string[] = ['D:\\Workspace\\GithubSelf', 'D:\\Workspace\\Github'];
  private readonly apps: AppListItemDto[] = [
    {
      id: 'jetbrains-rider',
      name: 'JetBrains Rider',
      version: '2025.3',
      publisher: 'JetBrains s.r.o.',
      installSource: 'registry_system',
      installSourceLabel: '系统安装',
      functionCategory: 'development',
      functionLabel: '开发与编程',
      functionShortLabel: '开发',
      accentHex: '#1d6fa5',
      functionOverridden: false,
      installLocation: 'C:\\Program Files\\JetBrains\\JetBrains Rider 2025.3',
      executablePath: 'C:\\Program Files\\JetBrains\\JetBrains Rider 2025.3\\bin\\rider64.exe',
      displayBytes: 2_850_000_000,
      attributedBytes: 2_850_000_000,
      attributedUnitCount: 3,
      attributedFileCount: 8420,
      missingInstallDir: false,
    },
    {
      id: 'git-scm',
      name: 'Git',
      version: '2.49.0',
      publisher: 'The Git Development Community',
      installSource: 'registry_system',
      installSourceLabel: '系统安装',
      functionCategory: 'development',
      functionLabel: '开发与编程',
      functionShortLabel: '开发',
      accentHex: '#1d6fa5',
      functionOverridden: false,
      installLocation: 'C:\\Program Files\\Git',
      executablePath: 'C:\\Program Files\\Git\\git-bash.exe',
      displayBytes: 420_000_000,
      attributedBytes: 420_000_000,
      attributedUnitCount: 2,
      attributedFileCount: 3120,
      missingInstallDir: false,
    },
    {
      id: 'steam',
      name: 'Steam',
      version: '2.10',
      publisher: 'Valve Corporation',
      installSource: 'registry_system',
      installSourceLabel: '系统安装',
      functionCategory: 'gaming',
      functionLabel: '游戏与平台',
      functionShortLabel: '游戏',
      accentHex: '#4338ca',
      functionOverridden: false,
      installLocation: 'C:\\Program Files (x86)\\Steam',
      executablePath: 'C:\\Program Files (x86)\\Steam\\steam.exe',
      displayBytes: 1_960_000_000,
      attributedBytes: 1_960_000_000,
      attributedUnitCount: 2,
      attributedFileCount: 2200,
      missingInstallDir: false,
    },
    {
      id: '7zip',
      name: '7-Zip',
      version: '24.09',
      publisher: 'Igor Pavlov',
      installSource: 'registry_system',
      installSourceLabel: '系统安装',
      functionCategory: 'system_utilities',
      functionLabel: '系统工具与效率',
      functionShortLabel: '工具',
      accentHex: '#b45309',
      functionOverridden: false,
      installLocation: 'C:\\Program Files (x86)\\7-Zip',
      executablePath: 'C:\\Program Files (x86)\\7-Zip\\7zFM.exe',
      displayBytes: 12_000_000,
      attributedBytes: 12_000_000,
      attributedUnitCount: 1,
      attributedFileCount: 42,
      missingInstallDir: false,
    },
    {
      id: 'win-software-mgr',
      name: '电脑应用管理 (WinAtlas)',
      version: '0.2.0',
      publisher: 'GithubSelf',
      installSource: 'git_cloned',
      installSourceLabel: 'Git 克隆工具',
      functionCategory: 'system_utilities',
      functionLabel: '系统工具与效率',
      functionShortLabel: '工具',
      accentHex: '#b45309',
      functionOverridden: false,
      installLocation: 'D:\\Workspace\\GithubSelf\\win-software-mgr',
      executablePath: 'D:\\Workspace\\GithubSelf\\win-software-mgr\\target\\release\\win-software-mgr.exe',
      displayBytes: 340_000_000,
      attributedBytes: 340_000_000,
      attributedUnitCount: 1,
      attributedFileCount: 680,
      missingInstallDir: false,
    },
    {
      id: 'agy-steps',
      name: 'agy-steps',
      version: '0.4.1',
      publisher: 'GithubSelf',
      installSource: 'git_cloned',
      installSourceLabel: 'Git 克隆工具',
      functionCategory: 'development',
      functionLabel: '开发与编程',
      functionShortLabel: '开发',
      accentHex: '#1d6fa5',
      functionOverridden: false,
      installLocation: 'D:\\Workspace\\GithubSelf\\agy-steps',
      executablePath: null,
      displayBytes: 128_000_000,
      attributedBytes: 128_000_000,
      attributedUnitCount: 1,
      attributedFileCount: 310,
      missingInstallDir: false,
    },
    {
      id: 'comfyui',
      name: 'ComfyUI',
      version: '0.3.18',
      publisher: 'Open Source',
      installSource: 'git_cloned',
      installSourceLabel: 'Git 克隆工具',
      functionCategory: 'ai_and_automation',
      functionLabel: 'AI 与自动化',
      functionShortLabel: 'AI',
      accentHex: '#6d28d9',
      functionOverridden: false,
      installLocation: 'D:\\Workspace\\Github\\ComfyUI',
      executablePath: null,
      displayBytes: 2_100_000_000,
      attributedBytes: 2_100_000_000,
      attributedUnitCount: 1,
      attributedFileCount: 4210,
      missingInstallDir: false,
    },
    {
      id: 'ripgrep',
      name: 'ripgrep',
      version: '14.1.1',
      publisher: 'BurntSushi',
      installSource: 'git_cloned',
      installSourceLabel: 'Git 克隆工具',
      functionCategory: 'development',
      functionLabel: '开发与编程',
      functionShortLabel: '开发',
      accentHex: '#1d6fa5',
      functionOverridden: false,
      installLocation: 'D:\\Workspace\\Github\\ripgrep',
      executablePath: 'D:\\Workspace\\Github\\ripgrep\\target\\release\\rg.exe',
      displayBytes: 62_000_000,
      attributedBytes: 62_000_000,
      attributedUnitCount: 1,
      attributedFileCount: 240,
      missingInstallDir: false,
    },
    {
      id: 'vscode',
      name: 'Visual Studio Code',
      version: '1.99.0',
      publisher: 'Microsoft Corporation',
      installSource: 'registry_user',
      installSourceLabel: '用户安装',
      functionCategory: 'development',
      functionLabel: '开发与编程',
      functionShortLabel: '开发',
      accentHex: '#1d6fa5',
      functionOverridden: false,
      installLocation: 'C:\\Users\\zkx\\AppData\\Local\\Programs\\Microsoft VS Code',
      executablePath: 'C:\\Users\\zkx\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe',
      displayBytes: 640_000_000,
      attributedBytes: 640_000_000,
      attributedUnitCount: 2,
      attributedFileCount: 2810,
      missingInstallDir: false,
    },
    {
      id: 'cursor',
      name: 'Cursor',
      version: '0.49',
      publisher: 'Anysphere',
      installSource: 'registry_user',
      installSourceLabel: '用户安装',
      functionCategory: 'ai_and_automation',
      functionLabel: 'AI 与自动化',
      functionShortLabel: 'AI',
      accentHex: '#6d28d9',
      functionOverridden: false,
      installLocation: 'C:\\Users\\zkx\\AppData\\Local\\Programs\\cursor',
      executablePath: 'C:\\Users\\zkx\\AppData\\Local\\Programs\\cursor\\Cursor.exe',
      displayBytes: 790_000_000,
      attributedBytes: 790_000_000,
      attributedUnitCount: 2,
      attributedFileCount: 3100,
      missingInstallDir: false,
    },
    {
      id: 'discord',
      name: 'Discord',
      version: '1.0.9188',
      publisher: 'Discord Inc.',
      installSource: 'registry_user',
      installSourceLabel: '用户安装',
      functionCategory: 'communication',
      functionLabel: '即时通讯与社交',
      functionShortLabel: '通讯',
      accentHex: '#0f766e',
      functionOverridden: false,
      installLocation: 'C:\\Users\\zkx\\AppData\\Local\\Discord',
      executablePath: 'C:\\Users\\zkx\\AppData\\Local\\Discord\\Update.exe',
      displayBytes: 510_000_000,
      attributedBytes: 510_000_000,
      attributedUnitCount: 2,
      attributedFileCount: 1520,
      missingInstallDir: false,
    },
    {
      id: 'legacy-driver',
      name: 'Legacy Peripheral Utility',
      version: '1.2',
      publisher: 'Unknown',
      installSource: 'registry_system',
      installSourceLabel: '系统安装',
      functionCategory: 'other_apps',
      functionLabel: '其他应用',
      functionShortLabel: '其他',
      accentHex: '#78716c',
      functionOverridden: false,
      installLocation: null,
      executablePath: null,
      displayBytes: 18_000_000,
      attributedBytes: 0,
      attributedUnitCount: 0,
      attributedFileCount: 0,
      missingInstallDir: false,
    },
  ];

  private readonly residueUnits: FileUnitListItemDto[] = [
    {
      id: 'res-pf-old',
      name: 'OldCreativeSuite',
      path: 'C:\\Program Files\\OldCreativeSuite',
      isDir: true,
      rootLabel: 'Program Files',
      sizeBytes: 380_000_000,
      fileCount: 412,
      dirCount: 18,
      modifiedTimestamp: 1750000000,
      dominantExtension: 'dll',
      isGitRepo: false,
      isAttributed: false,
      ownerLabel: '孤立软件残留',
      ownerSubLabel: '孤立残留',
      ownerReason: '位于 Program Files 的孤立目录，未匹配到当前已安装软件',
      confidence: 86,
      accentHex: '#c82d4b',
      appId: null,
      nonAppCategory: 'orphaned_app_residue',
      isCleanupCandidate: true,
    },
    {
      id: 'res-local-old',
      name: 'OldElectronTool',
      path: 'C:\\Users\\zkx\\AppData\\Local\\OldElectronTool',
      isDir: true,
      rootLabel: 'AppData\\Local',
      sizeBytes: 260_000_000,
      fileCount: 189,
      dirCount: 9,
      modifiedTimestamp: 1752000000,
      dominantExtension: 'cache',
      isGitRepo: false,
      isAttributed: false,
      ownerLabel: '孤立软件残留',
      ownerSubLabel: '孤立残留',
      ownerReason: '位于 AppData\\Local 且包含缓存结构，但未匹配到已安装软件',
      confidence: 88,
      accentHex: '#c82d4b',
      appId: null,
      nonAppCategory: 'orphaned_app_residue',
      isCleanupCandidate: true,
    },
    {
      id: 'res-roaming-1',
      name: 'UninstalledChatClient',
      path: 'C:\\Users\\zkx\\AppData\\Roaming\\UninstalledChatClient',
      isDir: true,
      rootLabel: 'AppData\\Roaming',
      sizeBytes: 540_000_000,
      fileCount: 620,
      dirCount: 22,
      modifiedTimestamp: 1749000000,
      dominantExtension: 'db',
      isGitRepo: false,
      isAttributed: false,
      ownerLabel: '孤立软件残留',
      ownerSubLabel: '孤立残留',
      ownerReason: '位于 AppData\\Roaming 的卸载遗留数据目录',
      confidence: 90,
      accentHex: '#c82d4b',
      appId: null,
      nonAppCategory: 'orphaned_app_residue',
      isCleanupCandidate: true,
    },
    {
      id: 'res-programdata-1',
      name: 'OldSecuritySuite',
      path: 'C:\\ProgramData\\OldSecuritySuite',
      isDir: true,
      rootLabel: 'ProgramData',
      sizeBytes: 195_000_000,
      fileCount: 94,
      dirCount: 7,
      modifiedTimestamp: 1746000000,
      dominantExtension: 'log',
      isGitRepo: false,
      isAttributed: false,
      ownerLabel: '孤立软件残留',
      ownerSubLabel: '孤立残留',
      ownerReason: '位于 ProgramData 的未关联共享数据目录',
      confidence: 85,
      accentHex: '#c82d4b',
      appId: null,
      nonAppCategory: 'orphaned_app_residue',
      isCleanupCandidate: true,
    },
  ];

  private resolveFolder(path: string | null): { key: string; path: string; custom: boolean } {
    if (!path) {
      return {
        key: '__registry_only__',
        path: '仅注册表记录（无本地安装目录）',
        custom: false,
      };
    }
    const low = path.toLowerCase();
    for (const c of this.customDirs) {
      const cLow = c.toLowerCase();
      if (low.startsWith(`${cLow}\\`)) {
        return { key: cLow, path: c, custom: true };
      }
    }
    const anchors = [
      'C:\\Users\\zkx\\AppData\\Local\\Programs',
      'C:\\Users\\zkx\\AppData\\Local',
      'C:\\Users\\zkx\\AppData\\Roaming',
      'C:\\Program Files (x86)',
      'C:\\Program Files',
      'C:\\ProgramData',
    ];
    for (const a of anchors) {
      if (low.startsWith(`${a.toLowerCase()}\\`)) {
        return { key: a.toLowerCase(), path: a, custom: false };
      }
    }
    const idx = path.lastIndexOf('\\');
    const parent = idx > 2 ? path.slice(0, idx) : path;
    return { key: parent.toLowerCase(), path: parent, custom: false };
  }

  private buildFolderGroups(): AppFolderGroupDto[] {
    const map = new Map<string, AppFolderGroupDto>();
    for (const c of this.customDirs) {
      const key = c.toLowerCase();
      map.set(key, {
        folderKey: key,
        folderPath: c,
        groupKind: 'apps',
        isCustomDirectory: true,
        appCount: 0,
        residueCount: 0,
        appBytes: 0,
        residueBytes: 0,
        totalBytes: 0,
        apps: [],
        residueUnits: [],
      });
    }
    for (const app of this.apps) {
      const f = this.resolveFolder(app.installLocation);
      const entry = map.get(f.key) ?? {
        folderKey: f.key,
        folderPath: f.path,
        groupKind: f.key === '__registry_only__' ? 'registry_only' : 'apps',
        isCustomDirectory: f.custom,
        appCount: 0,
        residueCount: 0,
        appBytes: 0,
        residueBytes: 0,
        totalBytes: 0,
        apps: [],
        residueUnits: [],
      };
      entry.apps.push(app);
      entry.appCount += 1;
      entry.appBytes += app.displayBytes;
      entry.totalBytes = entry.appBytes + entry.residueBytes;
      map.set(f.key, entry);
    }
    for (const u of this.residueUnits) {
      const f = this.resolveFolder(u.path);
      const entry = map.get(f.key) ?? {
        folderKey: f.key,
        folderPath: f.path,
        groupKind: 'residue',
        isCustomDirectory: f.custom,
        appCount: 0,
        residueCount: 0,
        appBytes: 0,
        residueBytes: 0,
        totalBytes: 0,
        apps: [],
        residueUnits: [],
      };
      entry.residueUnits.push(u);
      entry.residueCount += 1;
      entry.residueBytes += u.sizeBytes;
      entry.totalBytes = entry.appBytes + entry.residueBytes;
      map.set(f.key, entry);
    }
    return Array.from(map.values())
      .map((g) => ({
        ...g,
        groupKind:
          g.folderKey === '__registry_only__'
            ? ('registry_only' as const)
            : g.appCount > 0 && g.residueCount > 0
              ? ('mixed' as const)
              : g.residueCount > 0
                ? ('residue' as const)
                : ('apps' as const),
      }))
      .sort((a, b) => {
        const ar = a.groupKind === 'registry_only' ? 1 : 0;
        const br = b.groupKind === 'registry_only' ? 1 : 0;
        if (ar !== br) return ar - br;
        return b.totalBytes - a.totalBytes;
      });
  }

  private buildOverview(): OverviewDto {
    const folderGroups = this.buildFolderGroups();
    const folderBuckets: FolderBucketDto[] = folderGroups.map((g) => ({
      folderKey: g.folderKey,
      folderPath: g.folderPath,
      groupKind: g.groupKind,
      isCustomDirectory: g.isCustomDirectory,
      appCount: g.appCount,
      residueCount: g.residueCount,
      totalBytes: g.totalBytes,
    }));
    const totalAttr = this.apps.reduce((acc, a) => acc + a.attributedBytes, 0);
    const totalRes = this.residueUnits.reduce((acc, u) => acc + u.sizeBytes, 0);

    return {
      scannedAt: '2026-12-31 03:30:00',
      durationMs: 380,
      revision: this.revision,
      totalApps: this.apps.length,
      portableCount: 0,
      gitAppCount: 4,
      totalGitRepos: 4,
      totalAttributedBytes: totalAttr,
      totalAttributedUnits: this.apps.reduce((acc, a) => acc + a.attributedUnitCount, 0),
      totalNonAppBytes: totalRes,
      totalNonAppUnits: this.residueUnits.length,
      totalCleanupCandidateBytes: totalRes,
      totalBytes: totalAttr + totalRes,
      totalFileUnits: this.residueUnits.length + 14,
      functionBuckets: [
        {
          category: 'development',
          id: 'development',
          label: '开发与编程',
          shortLabel: '开发',
          accentHex: '#1d6fa5',
          appCount: 5,
          unitCount: 9,
          totalBytes: 4_100_000_000,
          fileCount: 14900,
        },
        {
          category: 'ai_and_automation',
          id: 'ai_and_automation',
          label: 'AI 与自动化',
          shortLabel: 'AI',
          accentHex: '#6d28d9',
          appCount: 2,
          unitCount: 3,
          totalBytes: 2_890_000_000,
          fileCount: 7310,
        },
        {
          category: 'gaming',
          id: 'gaming',
          label: '游戏与平台',
          shortLabel: '游戏',
          accentHex: '#4338ca',
          appCount: 1,
          unitCount: 2,
          totalBytes: 1_960_000_000,
          fileCount: 2200,
        },
        {
          category: 'communication',
          id: 'communication',
          label: '即时通讯与社交',
          shortLabel: '通讯',
          accentHex: '#0f766e',
          appCount: 1,
          unitCount: 2,
          totalBytes: 510_000_000,
          fileCount: 1520,
        },
        {
          category: 'system_utilities',
          id: 'system_utilities',
          label: '系统工具与效率',
          shortLabel: '工具',
          accentHex: '#b45309',
          appCount: 2,
          unitCount: 2,
          totalBytes: 352_000_000,
          fileCount: 722,
        },
      ],
      nonAppBuckets: [
        {
          category: 'orphaned_app_residue',
          id: 'orphaned_app_residue',
          label: '孤立软件残留',
          shortLabel: '孤立残留',
          accentHex: '#c82d4b',
          isCleanupCandidate: true,
          unitCount: this.residueUnits.length,
          totalBytes: totalRes,
          fileCount: 1315,
        },
      ],
      folderBuckets,
      topApps: this.apps.slice(0, 8),
      topNonAppUnits: this.residueUnits,
      volumeCount: 0,
      volumes: [],
      bloat: null,
    };
  }

  private buildCatalogState(): GitCatalogStateDto {
    return {
      catalogDir: 'C:\\Users\\zkx\\AppData\\Local\\WinAtlas\\catalog',
      cacheDir: 'C:\\Users\\zkx\\AppData\\Local\\WinAtlas\\cache',
      gitAvailable: true,
      hasUncommitted: false,
      commits: [],
      snapshotDiff: {
        baseline_created_at: null,
        added_apps: [],
        removed_apps: [],
        recategorized_apps: [],
        attributed_bytes_delta: 0,
        non_app_bytes_delta: 0,
        cleanup_bytes_delta: 0,
        new_large_units: [],
        added_orphans: [],
        removed_orphans: [],
      },
      scopeConfig: {
        scan_program_files: true,
        scan_app_data: true,
        scan_program_data: true,
        scan_downloads_and_desktop: true,
        scan_start_menu: true,
        scan_user_dot_dirs: true,
        custom_directories: [...this.customDirs],
        max_walk_depth: 10,
        max_files_per_unit: 25000,
        full_scan_drives: [],
        excluded_paths: [],
        enable_index_cache: true,
        prefer_fast_channel: true,
      },
      availableDrives: [],
      fastChannelStatus: {
        everything_running: false,
        es_cli_path: null,
        mft_direct_readable: false,
        recommended_backend: 'browser_preview',
        summary_label: '浏览器预览模式（模拟本机典型目录数据）',
      },
      rulesSummary: {
        appFunctionOverrideCount: 0,
        pathAppOverrideCount: 0,
        pathNonAppOverrideCount: 0,
        containerDirectoryCount: 0,
        containerDirectories: [],
      },
      recentAuditRecords: [],
    };
  }

  async getLaunchHints(): Promise<DesktopLaunchHintsDto> {
    return { initialView: null, openSettingsTab: null, autoScan: false };
  }

  async bootstrap(): Promise<BootstrapDto> {
    return {
      appVersion: '0.2.0',
      catalogDir: 'C:\\Users\\zkx\\AppData\\Local\\WinAtlas\\catalog',
      cacheDir: 'C:\\Users\\zkx\\AppData\\Local\\WinAtlas\\cache',
      prefsDir: 'C:\\Users\\zkx\\AppData\\Local\\WinAtlas\\desktop',
      preferences: { ...this.prefs },
      scanStatus: {
        isScanning: false,
        hasReport: true,
        revision: this.revision,
        progress: null,
        lastScanDurationMs: 380,
        lastScannedAt: '2026-12-31 03:30:00',
        lastError: null,
        statusNotice: '浏览器预览就绪：12 个示例应用 · 4 项孤立残留',
      },
      overview: this.buildOverview(),
      catalogState: this.buildCatalogState(),
      functionCategories: [
        { id: 'development', label: '开发与编程', shortLabel: '开发', description: '代码编辑器与研发工具', accentHex: '#1d6fa5' },
        { id: 'ai_and_automation', label: 'AI 与自动化', shortLabel: 'AI', description: 'AI 应用与工作流', accentHex: '#6d28d9' },
        { id: 'gaming', label: '游戏与平台', shortLabel: '游戏', description: '游戏平台与游戏本体', accentHex: '#4338ca' },
        { id: 'communication', label: '即时通讯与社交', shortLabel: '通讯', description: '社交与会议客户端', accentHex: '#0f766e' },
        { id: 'system_utilities', label: '系统工具与效率', shortLabel: '工具', description: '压缩、搜索与磁盘管理', accentHex: '#b45309' },
        { id: 'other_apps', label: '其他应用', shortLabel: '其他', description: '其他软件', accentHex: '#78716c' },
      ],
      nonAppCategories: [
        {
          id: 'orphaned_app_residue',
          label: '孤立软件残留',
          shortLabel: '孤立残留',
          description: '卸载遗留目录',
          cleanabilityHint: '建议核对后移入回收站',
          isCleanupCandidate: true,
          accentHex: '#c82d4b',
        },
      ],
      mcpConfigSnippet: '{"mcpServers":{"winatlas":{"command":"./target/release/win-software-mgr-mcp.exe","args":["--mcp"]}}}',
    };
  }

  async getScanStatus(): Promise<ScanStatusDto> {
    return (await this.bootstrap()).scanStatus;
  }

  async startScan(): Promise<ScanStatusDto> {
    this.revision += 1;
    return (await this.bootstrap()).scanStatus;
  }

  subscribeScanStatus(): () => void {
    return () => {};
  }

  async getOverview(): Promise<OverviewDto | null> {
    return this.buildOverview();
  }

  async listApps(req: ListAppsReq): Promise<ListAppsDto> {
    const q = (req.query ?? '').trim().toLowerCase();
    const matched = this.apps.filter((a) => {
      if (req.functionCategory && a.functionCategory !== req.functionCategory) return false;
      if (req.installSource && a.installSource !== req.installSource) return false;
      if (q) {
        return (
          a.name.toLowerCase().includes(q) ||
          (a.installLocation ?? '').toLowerCase().includes(q) ||
          (a.publisher ?? '').toLowerCase().includes(q)
        );
      }
      return true;
    });
    const maxItem = Math.max(1, ...matched.map((a) => a.displayBytes));
    return {
      items: matched,
      totalMatched: matched.length,
      totalBytes: matched.reduce((acc, a) => acc + a.displayBytes, 0),
      maxItemBytes: maxItem,
      hasMore: false,
    };
  }

  async listAppFolders(req: ListAppFoldersReq): Promise<ListAppFoldersDto> {
    const filter = req.kindFilter ?? 'all';
    const q = (req.query ?? '').trim().toLowerCase();
    let groups = this.buildFolderGroups().filter((g) => {
      if (req.folderKey && g.folderKey !== req.folderKey) return false;
      if (filter === 'apps' && g.appCount === 0 && !g.isCustomDirectory) return false;
      if (filter === 'residue' && g.residueCount === 0) return false;
      if (filter === 'custom' && !g.isCustomDirectory) return false;
      return true;
    });
    if (q) {
      groups = groups
        .map((g) => {
          if (g.folderPath.toLowerCase().includes(q)) return g;
          const apps = g.apps.filter(
            (a) =>
              a.name.toLowerCase().includes(q) ||
              (a.installLocation ?? '').toLowerCase().includes(q),
          );
          const residueUnits = g.residueUnits.filter(
            (u) => u.name.toLowerCase().includes(q) || u.path.toLowerCase().includes(q),
          );
          const appBytes = apps.reduce((s, a) => s + a.displayBytes, 0);
          const residueBytes = residueUnits.reduce((s, u) => s + u.sizeBytes, 0);
          return {
            ...g,
            apps,
            residueUnits,
            appCount: apps.length,
            residueCount: residueUnits.length,
            appBytes,
            residueBytes,
            totalBytes: appBytes + residueBytes,
          };
        })
        .filter((g) => g.apps.length > 0 || g.residueUnits.length > 0);
    }
    if (req.sortBy === 'count_desc') {
      groups.sort((a, b) => b.appCount + b.residueCount - (a.appCount + a.residueCount));
    } else if (req.sortBy === 'path_asc') {
      groups.sort((a, b) => a.folderPath.localeCompare(b.folderPath));
    }
    const maxItem = Math.max(
      1,
      ...groups.flatMap((g) => [
        ...g.apps.map((a) => a.displayBytes),
        ...g.residueUnits.map((u) => u.sizeBytes),
      ]),
    );
    return {
      groups,
      totalFolders: groups.length,
      totalApps: groups.reduce((s, g) => s + g.appCount, 0),
      totalResidueUnits: groups.reduce((s, g) => s + g.residueCount, 0),
      totalAppBytes: groups.reduce((s, g) => s + g.appBytes, 0),
      totalResidueBytes: groups.reduce((s, g) => s + g.residueBytes, 0),
      maxItemBytes: maxItem,
    };
  }

  async getAppIcons(appIds: string[]): Promise<Record<string, string | null>> {
    const out: Record<string, string | null> = {};
    for (const id of appIds) {
      out[id] = Object.prototype.hasOwnProperty.call(PREVIEW_ICONS, id) ? PREVIEW_ICONS[id] : null;
    }
    return out;
  }

  async listFileUnits(req: ListFileUnitsReq): Promise<ListFileUnitsDto> {
    const q = (req.query ?? '').trim().toLowerCase();
    const items = this.residueUnits.filter(
      (u) => !q || u.name.toLowerCase().includes(q) || u.path.toLowerCase().includes(q),
    );
    return {
      items,
      totalMatched: items.length,
      totalBytes: items.reduce((s, u) => s + u.sizeBytes, 0),
      maxItemBytes: Math.max(1, ...items.map((u) => u.sizeBytes)),
      hasMore: false,
      deepHits: [],
    };
  }

  async getDiskTreeChildren(): Promise<DiskTreeChildrenDto> {
    return { volumeIdx: 0, parentNode: null, children: [], totalChildren: 0, hasMore: false };
  }

  async searchDiskTree(): Promise<DiskTreeSearchDto> {
    return { volumeIdx: 0, query: '', hits: [] };
  }

  async locatePathInTree(path: string): Promise<LocatePathDto> {
    return {
      found: false,
      volumeIdx: 0,
      nodeId: 0,
      ancestorIds: [],
      message: `预览模式未加载全盘目录树：${path}`,
    };
  }

  async inspectApp(appId: string): Promise<AppInspectorDto> {
    const app = this.apps.find((a) => a.id === appId) ?? this.apps[0];
    return {
      id: app.id,
      name: app.name,
      version: app.version,
      publisher: app.publisher,
      installSourceLabel: app.installSourceLabel,
      functionCategory: app.functionCategory,
      functionLabel: app.functionLabel,
      accentHex: app.accentHex,
      functionOverridden: app.functionOverridden,
      functionReason: '浏览器预览模式示例规则',
      installLocation: app.installLocation,
      executablePath: app.executablePath,
      displayBytes: app.displayBytes,
      attributedBytes: app.attributedBytes,
      estimatedRegistryBytes: app.displayBytes,
      attributedFileCount: app.attributedFileCount,
      attributedUnitCount: app.attributedUnitCount,
      missingInstallDir: app.missingInstallDir,
      userNote: null,
      roleBreakdown: [
        { roleLabel: '主程序目录', accentHex: '#1d6fa5', bytes: app.displayBytes, ratio: 1 },
      ],
      advice: {
        uninstall_command_suggestion: '预览模式：可在系统设置中正常卸载该软件',
        winget_alternative: null,
        in_app_cleanup_guide: null,
        cross_drive_migration_advice: null,
      },
      ownedUnits: [],
    };
  }

  async inspectFileUnit(unitId: string): Promise<FileUnitInspectorDto> {
    const u = this.residueUnits.find((item) => item.id === unitId) ?? this.residueUnits[0];
    return {
      id: u.id,
      name: u.name,
      path: u.path,
      isDir: u.isDir,
      rootLabel: u.rootLabel,
      sizeBytes: u.sizeBytes,
      fileCount: u.fileCount,
      dirCount: u.dirCount,
      modifiedTimestamp: u.modifiedTimestamp,
      isGitRepo: false,
      gitInfo: null,
      peProductName: null,
      peCompanyName: null,
      hasManualOverride: false,
      accentHex: u.accentHex,
      ownerTitle: `非应用分类：${u.ownerLabel}`,
      ownerDesc: `置信度 ${u.confidence}% · ${u.ownerReason}`,
      ownerHint: '建议核对后移入回收站',
      linkedAppId: null,
      nonAppCategory: u.nonAppCategory,
      topFiles: [],
      candidateApps: this.apps.slice(0, 4).map((a) => ({
        id: a.id,
        name: a.name,
        functionShortLabel: a.functionShortLabel,
        accentHex: a.accentHex,
      })),
    };
  }

  async inspectTreeNode(): Promise<TreeNodeInspectorDto> {
    throw new Error('预览模式暂未索引盘符目录树');
  }

  async overrideAppFunction(appId: string, category: FunctionCategory): Promise<MutationRefreshDto> {
    const target = this.apps.find((a) => a.id === appId);
    if (target) {
      target.functionCategory = category;
      target.functionOverridden = true;
    }
    this.revision += 1;
    return {
      notice: '预览模式：已更新应用功能分类',
      overview: this.buildOverview(),
      catalogState: this.buildCatalogState(),
    };
  }

  async clearAppFunctionOverride(): Promise<MutationRefreshDto> {
    this.revision += 1;
    return {
      notice: '预览模式：已恢复自动分类',
      overview: this.buildOverview(),
      catalogState: this.buildCatalogState(),
    };
  }

  async setAppNote(): Promise<MutationRefreshDto> {
    return {
      notice: '预览模式：已保存应用备注',
      overview: this.buildOverview(),
      catalogState: this.buildCatalogState(),
    };
  }

  async overridePathApp(): Promise<MutationRefreshDto> {
    return {
      notice: '预览模式：已更新路径归属',
      overview: this.buildOverview(),
      catalogState: this.buildCatalogState(),
    };
  }

  async overridePathNonApp(): Promise<MutationRefreshDto> {
    return {
      notice: '预览模式：已更新非应用分类',
      overview: this.buildOverview(),
      catalogState: this.buildCatalogState(),
    };
  }

  async clearPathOverride(): Promise<MutationRefreshDto> {
    return {
      notice: '预览模式：已恢复自动判定',
      overview: this.buildOverview(),
      catalogState: this.buildCatalogState(),
    };
  }

  async toggleContainerDirectory(): Promise<MutationRefreshDto> {
    return {
      notice: '预览模式：已切换容器标记',
      overview: this.buildOverview(),
      catalogState: this.buildCatalogState(),
    };
  }

  async getCatalogState(): Promise<GitCatalogStateDto> {
    return this.buildCatalogState();
  }

  async updateScopeConfig(config: ScanScopeConfig): Promise<GitCatalogStateDto> {
    this.customDirs = [...config.custom_directories];
    this.revision += 1;
    return this.buildCatalogState();
  }

  async toggleFullScanDrive(): Promise<GitCatalogStateDto> {
    return this.buildCatalogState();
  }

  async addCustomDirectory(path: string): Promise<GitCatalogStateDto> {
    const trimmed = path.trim();
    if (trimmed && !this.customDirs.some((d) => d.toLowerCase() === trimmed.toLowerCase())) {
      this.customDirs.push(trimmed);
      this.revision += 1;
    }
    return this.buildCatalogState();
  }

  async removeCustomDirectory(path: string): Promise<GitCatalogStateDto> {
    const low = path.trim().toLowerCase();
    this.customDirs = this.customDirs.filter((d) => d.toLowerCase() !== low);
    this.revision += 1;
    return this.buildCatalogState();
  }

  async commitGitSnapshot(): Promise<CommitResultDto> {
    return {
      commit: { short_hash: 'preview', timestamp: '2026-12-31', message: '预览快照' },
      catalogState: this.buildCatalogState(),
    };
  }

  async exportMarkdownReport(): Promise<ExportReportDto> {
    return { exportPath: 'preview-report.md' };
  }

  async previewCleanup(paths: string[]): Promise<CleanupPlan> {
    return {
      plan_id: 'preview-plan-1',
      digest: 'preview-digest',
      created_at_unix: 1760000000,
      expires_at_unix: 1999999999,
      items: paths.map((p) => ({
        path: p,
        is_dir: true,
        size_bytes: 260_000_000,
        file_count: 180,
        risk_level: 'low_regenerable',
        risk_label: '低风险可再生',
        risk_code: 'ORPHAN_RESIDUE',
        owner_label: '孤立软件残留',
        reason: '未关联已安装软件',
        review_hint: '移入 Windows 回收站后随时可还原',
        high_risk_override_reason: null,
        allowed: true,
        block_reason: null,
      })),
      allowed_count: paths.length,
      blocked_count: 0,
      estimated_reclaim_bytes: paths.length * 260_000_000,
    };
  }

  async executeCleanup(planId: string): Promise<CleanupExecutionReport> {
    return {
      batch_id: planId,
      succeeded_count: 1,
      skipped_count: 0,
      failed_count: 0,
      reclaimed_bytes: 260_000_000,
      audit_commit: 'preview',
      recovery_hint: '预览模式模拟完成',
    };
  }

  async revealPath(): Promise<void> {}
  async openInTerminal(): Promise<void> {}
  async launchApp(): Promise<void> {}
  async openCatalogFolder(): Promise<void> {}

  async getPreferences(): Promise<AppPreferences> {
    return { ...this.prefs };
  }

  async savePreferences(prefs: AppPreferences): Promise<AppPreferences> {
    this.prefs = { ...prefs, theme: normalizeThemeId(prefs.theme) };
    return { ...this.prefs };
  }
}
