import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { WinAtlasWorkbench } from './App';
import type { HostBridge, HostThemeMode } from './host/types';
import type { WinAtlasTransport } from './transport/types';
import type { AppPreferences, BootstrapDto, CleanupPlan, OverviewDto } from './types';

function createMockBootstrap(prefsOverride?: Partial<AppPreferences>): BootstrapDto {
  const overview: OverviewDto = {
    scannedAt: '2026-12-24 15:00:00',
    durationMs: 420,
    revision: 2,
    totalApps: 2,
    portableCount: 1,
    gitAppCount: 0,
    totalGitRepos: 3,
    totalAttributedBytes: 1_250_000_000,
    totalAttributedUnits: 2,
    totalNonAppBytes: 350_000_000,
    totalNonAppUnits: 2,
    totalCleanupCandidateBytes: 250_000_000,
    totalBytes: 1_600_000_000,
    totalFileUnits: 4,
    functionBuckets: [
      {
        category: 'development',
        id: 'development',
        label: '开发与编程',
        shortLabel: '开发',
        accentHex: '#1d6fa5',
        appCount: 1,
        unitCount: 1,
        totalBytes: 350_000_000,
        fileCount: 200,
      },
      {
        category: 'gaming',
        id: 'gaming',
        label: '游戏与平台',
        shortLabel: '游戏',
        accentHex: '#4338ca',
        appCount: 1,
        unitCount: 1,
        totalBytes: 900_000_000,
        fileCount: 500,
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
        unitCount: 1,
        totalBytes: 250_000_000,
        fileCount: 120,
      },
    ],
    folderBuckets: [
      {
        folderKey: 'd:\\',
        folderPath: 'D:\\',
        groupKind: 'apps',
        isCustomDirectory: false,
        appCount: 1,
        residueCount: 0,
        totalBytes: 900_000_000,
      },
      {
        folderKey: 'c:\\users\\demo\\appdata\\local',
        folderPath: 'C:\\Users\\Demo\\AppData\\Local',
        groupKind: 'residue',
        isCustomDirectory: false,
        appCount: 0,
        residueCount: 1,
        totalBytes: 250_000_000,
      },
    ],
    topApps: [
      {
        id: 'steam',
        name: 'Steam',
        version: '2.10',
        publisher: 'Valve',
        installSource: 'registry_system',
        installSourceLabel: '系统安装',
        functionCategory: 'gaming',
        functionLabel: '游戏与平台',
        functionShortLabel: '游戏',
        accentHex: '#4338ca',
        functionOverridden: false,
        installLocation: 'D:\\Steam',
        executablePath: 'D:\\Steam\\steam.exe',
        displayBytes: 900_000_000,
        attributedBytes: 900_000_000,
        attributedUnitCount: 1,
        attributedFileCount: 500,
        missingInstallDir: false,
      },
    ],
    topNonAppUnits: [
      {
        id: 'orphan-1',
        name: 'OldToolCache',
        path: 'C:\\Users\\Demo\\AppData\\Local\\OldToolCache',
        isDir: true,
        rootLabel: 'AppData\\Local',
        sizeBytes: 250_000_000,
        fileCount: 120,
        dirCount: 4,
        modifiedTimestamp: 1760000000,
        dominantExtension: 'dat',
        isGitRepo: false,
        isAttributed: false,
        ownerLabel: '孤立软件残留',
        ownerSubLabel: '孤立残留',
        ownerReason: '未匹配到已安装应用',
        confidence: 88,
        accentHex: '#c82d4b',
        appId: null,
        nonAppCategory: 'orphaned_app_residue',
        isCleanupCandidate: true,
      },
    ],
    volumeCount: 0,
    volumes: [],
    bloat: null,
  };

  return {
    appVersion: '0.2.0',
    catalogDir: 'C:\\Users\\Demo\\AppData\\Local\\WinAtlas\\catalog',
    cacheDir: 'C:\\Users\\Demo\\AppData\\Local\\WinAtlas\\cache',
    prefsDir: 'C:\\Users\\Demo\\AppData\\Local\\WinAtlas\\desktop',
    preferences: {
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
      ...prefsOverride,
    },
    scanStatus: {
      isScanning: false,
      hasReport: true,
      revision: 2,
      progress: null,
      lastScanDurationMs: 420,
      lastScannedAt: '2026-12-24 15:00:00',
      lastError: null,
      statusNotice: '扫描完成：2 个应用',
    },
    overview,
    catalogState: {
      catalogDir: 'C:\\Users\\Demo\\AppData\\Local\\WinAtlas\\catalog',
      cacheDir: 'C:\\Users\\Demo\\AppData\\Local\\WinAtlas\\cache',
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
        custom_directories: [],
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
        recommended_backend: 'win32_parallel_walk',
        summary_label: '免管理员并发扫描',
      },
      rulesSummary: {
        appFunctionOverrideCount: 0,
        pathAppOverrideCount: 0,
        pathNonAppOverrideCount: 0,
        containerDirectoryCount: 0,
        containerDirectories: [],
      },
      recentAuditRecords: [],
    },
    functionCategories: [
      {
        id: 'development',
        label: '开发与编程',
        shortLabel: '开发',
        description: '开发工具',
        accentHex: '#1d6fa5',
      },
      {
        id: 'gaming',
        label: '游戏与平台',
        shortLabel: '游戏',
        description: '游戏',
        accentHex: '#4338ca',
      },
    ],
    nonAppCategories: [
      {
        id: 'orphaned_app_residue',
        label: '孤立软件残留',
        shortLabel: '孤立残留',
        description: '残留目录',
        cleanabilityHint: '建议核对后移入回收站',
        isCleanupCandidate: true,
        accentHex: '#c82d4b',
      },
    ],
    mcpConfigSnippet: '{"mcpServers":{"winatlas":{}}}',
  };
}

function createMockTransport(boot: BootstrapDto): WinAtlasTransport {
  const samplePlan: CleanupPlan = {
    plan_id: 'clean-test-001',
    digest: 'abc123',
    created_at_unix: 1760000000,
    expires_at_unix: 1999999999,
    items: [
      {
        path: 'C:\\Users\\Demo\\AppData\\Local\\OldToolCache',
        is_dir: true,
        size_bytes: 250_000_000,
        file_count: 120,
        risk_level: 'low_regenerable',
        risk_label: '低风险可再生',
        risk_code: 'CACHE',
        owner_label: '孤立软件残留',
        reason: '未匹配已安装应用',
        review_hint: '移入回收站可还原',
        high_risk_override_reason: null,
        allowed: true,
        block_reason: null,
      },
    ],
    allowed_count: 1,
    blocked_count: 0,
    estimated_reclaim_bytes: 250_000_000,
  };

  return {
    getLaunchHints: vi.fn().mockResolvedValue({
      initialView: null,
      openSettingsTab: null,
      autoScan: false,
    }),
    bootstrap: vi.fn().mockResolvedValue(boot),
    getScanStatus: vi.fn().mockResolvedValue(boot.scanStatus),
    startScan: vi.fn().mockResolvedValue(boot.scanStatus),
    subscribeScanStatus: vi.fn().mockReturnValue(() => {}),
    getOverview: vi.fn().mockResolvedValue(boot.overview),
    listApps: vi.fn().mockResolvedValue({
      items: boot.overview?.topApps ?? [],
      totalMatched: 1,
      totalBytes: 900_000_000,
      maxItemBytes: 900_000_000,
      hasMore: false,
    }),
    listAppFolders: vi.fn().mockResolvedValue({
      groups: [
        {
          folderKey: 'd:\\',
          folderPath: 'D:\\',
          groupKind: 'apps',
          isCustomDirectory: false,
          appCount: 1,
          residueCount: 0,
          appBytes: 900_000_000,
          residueBytes: 0,
          totalBytes: 900_000_000,
          apps: boot.overview?.topApps ?? [],
          residueUnits: [],
        },
        {
          folderKey: 'c:\\users\\demo\\appdata\\local',
          folderPath: 'C:\\Users\\Demo\\AppData\\Local',
          groupKind: 'residue',
          isCustomDirectory: false,
          appCount: 0,
          residueCount: 1,
          appBytes: 0,
          residueBytes: 250_000_000,
          totalBytes: 250_000_000,
          apps: [],
          residueUnits: boot.overview?.topNonAppUnits ?? [],
        },
      ],
      totalFolders: 2,
      totalApps: 1,
      totalResidueUnits: 1,
      totalAppBytes: 900_000_000,
      totalResidueBytes: 250_000_000,
      maxItemBytes: 900_000_000,
    }),
    getAppIcons: vi.fn().mockResolvedValue({
      steam: 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
    }),
    listFileUnits: vi.fn().mockResolvedValue({
      items: boot.overview?.topNonAppUnits ?? [],
      totalMatched: 1,
      totalBytes: 250_000_000,
      maxItemBytes: 250_000_000,
      hasMore: false,
      deepHits: [],
    }),
    getDiskTreeChildren: vi.fn(),
    searchDiskTree: vi.fn(),
    locatePathInTree: vi.fn().mockResolvedValue({
      found: false,
      volumeIdx: 0,
      nodeId: 0,
      ancestorIds: [],
      message: '未索引',
    }),
    inspectApp: vi.fn(),
    inspectFileUnit: vi.fn().mockResolvedValue({
      id: 'orphan-1',
      name: 'OldToolCache',
      path: 'C:\\Users\\Demo\\AppData\\Local\\OldToolCache',
      isDir: true,
      rootLabel: 'AppData\\Local',
      sizeBytes: 250_000_000,
      fileCount: 120,
      dirCount: 4,
      modifiedTimestamp: 1760000000,
      isGitRepo: false,
      gitInfo: null,
      peProductName: null,
      peCompanyName: null,
      hasManualOverride: false,
      accentHex: '#c82d4b',
      ownerTitle: '非应用分类：孤立软件残留',
      ownerDesc: '置信度 88%',
      ownerHint: '建议核对后移入回收站',
      linkedAppId: null,
      nonAppCategory: 'orphaned_app_residue',
      topFiles: [],
      candidateApps: [],
    }),
    inspectTreeNode: vi.fn(),
    overrideAppFunction: vi.fn(),
    clearAppFunctionOverride: vi.fn(),
    setAppNote: vi.fn(),
    overridePathApp: vi.fn(),
    overridePathNonApp: vi.fn(),
    clearPathOverride: vi.fn(),
    toggleContainerDirectory: vi.fn(),
    getCatalogState: vi.fn().mockResolvedValue(boot.catalogState),
    updateScopeConfig: vi.fn().mockResolvedValue(boot.catalogState),
    toggleFullScanDrive: vi.fn().mockResolvedValue(boot.catalogState),
    addCustomDirectory: vi.fn().mockResolvedValue(boot.catalogState),
    removeCustomDirectory: vi.fn().mockResolvedValue(boot.catalogState),
    commitGitSnapshot: vi.fn(),
    exportMarkdownReport: vi.fn(),
    previewCleanup: vi.fn().mockResolvedValue(samplePlan),
    executeCleanup: vi.fn().mockResolvedValue({
      batch_id: 'clean-test-001',
      succeeded_count: 1,
      skipped_count: 0,
      failed_count: 0,
      reclaimed_bytes: 250_000_000,
      audit_commit: null,
      recovery_hint: '可在 Windows 回收站中还原',
    }),
    revealPath: vi.fn().mockResolvedValue(undefined),
    openInTerminal: vi.fn().mockResolvedValue(undefined),
    launchApp: vi.fn().mockResolvedValue(undefined),
    openCatalogFolder: vi.fn().mockResolvedValue(undefined),
    getPreferences: vi.fn().mockResolvedValue(boot.preferences),
    savePreferences: vi.fn().mockImplementation(async (p) => p),
  };
}

function createMockHost(kind: 'tauri' | 'mcp', hostTheme: HostThemeMode | null = null): HostBridge {
  return {
    hostKind: kind,
    shortcutProfile: kind === 'tauri' ? 'desktop_full' : 'embedded_safe',
    canControlWindow: kind === 'tauri',
    canToggleTheme: kind === 'tauri',
    canZoomUi: kind === 'tauri',
    canPickDirectory: kind === 'tauri',
    minimizeWindow: vi.fn().mockResolvedValue(undefined),
    toggleMaximizeWindow: vi.fn().mockResolvedValue(undefined),
    closeWindow: vi.fn().mockResolvedValue(undefined),
    subscribeWindowMaximized: vi.fn().mockReturnValue(() => {}),
    setUiZoom: vi.fn().mockImplementation(async (z) => z),
    pickDirectory: vi.fn().mockResolvedValue(null),
    getHostThemeMode: () => hostTheme,
    subscribeHostThemeMode: () => () => {},
  };
}

describe('WinAtlasWorkbench 双宿 UI 契约', () => {
  it('桌面端默认渲染暖纸浅色、显示窗口三键、支持独立设置中心切主题与 130% 缩放', async () => {
    const boot = createMockBootstrap();
    const transport = createMockTransport(boot);
    const host = createMockHost('tauri');

    render(<WinAtlasWorkbench transport={transport} hostBridge={host} />);

    await waitFor(() => {
      expect(screen.getByText('已识别应用')).toBeInTheDocument();
    });

    expect(document.documentElement.dataset.theme).toBe('light');
    expect(screen.getByLabelText('关闭窗口')).toBeInTheDocument();

    // 打开独立双栏设置中心并切换到 130% 缩放与深色主题
    fireEvent.click(screen.getByLabelText('设置中心'));
    await waitFor(() => {
      expect(screen.getByRole('dialog', { name: '设置中心' })).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: '130%' }));
    await waitFor(() => {
      expect(host.setUiZoom).toHaveBeenCalledWith(1.3);
    });

    fireEvent.click(screen.getByText('深色模式'));
    await waitFor(() => {
      expect(document.documentElement.dataset.theme).toBe('dark');
    });
  });

  it('MCP 内嵌模式隐藏窗口三键、锁定宿主深色主题不被偏好覆盖，并降级设置为只读提示', async () => {
    const boot = createMockBootstrap({ theme: 'light' });
    const transport = createMockTransport(boot);
    const host = createMockHost('mcp', 'dark');

    render(<WinAtlasWorkbench transport={transport} hostBridge={host} />);

    await waitFor(() => {
      expect(screen.getByText('已识别应用')).toBeInTheDocument();
    });

    expect(screen.queryByLabelText('关闭窗口')).not.toBeInTheDocument();
    // 宿主下发 dark，即使私有偏好是 light 也绝不能被覆盖
    expect(document.documentElement.dataset.theme).toBe('dark');

    fireEvent.click(screen.getByLabelText('设置中心'));
    await waitFor(() => {
      expect(screen.getByText('由插件宿主自动同步')).toBeInTheDocument();
    });
  });

  it('两阶段回收站安全清理弹窗未勾选确认前禁止执行，勾选后才允许提交', async () => {
    const boot = createMockBootstrap();
    const transport = createMockTransport(boot);
    const host = createMockHost('tauri');

    render(<WinAtlasWorkbench transport={transport} hostBridge={host} />);
    await waitFor(() => {
      expect(screen.getByText('OldToolCache')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByText('OldToolCache'));
    await waitFor(() => {
      expect(screen.getByText('安全清理预览')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByText('安全清理预览'));
    await waitFor(() => {
      expect(screen.getByRole('dialog', { name: '两阶段安全清理预览与确认' })).toBeInTheDocument();
    });

    const confirmBtn = screen.getByRole('button', { name: '确认移入回收站' });
    expect(confirmBtn).toBeDisabled();

    fireEvent.click(screen.getByRole('checkbox'));
    expect(confirmBtn).not.toBeDisabled();

    fireEvent.click(confirmBtn);
    await waitFor(() => {
      expect(transport.executeCleanup).toHaveBeenCalledWith(
        'clean-test-001',
        'abc123',
        true,
        expect.any(String),
      );
    });
  });

  it('应用视图默认按文件夹展示应用与残留并批量请求真实图标，支持切回按功能视图', async () => {
    const boot = createMockBootstrap();
    const transport = createMockTransport(boot);
    const host = createMockHost('tauri');

    render(<WinAtlasWorkbench transport={transport} hostBridge={host} />);
    await waitFor(() => {
      expect(screen.getByText('已识别应用')).toBeInTheDocument();
    });

    // 切到应用页签，默认进入按文件夹视图并展示真实路径（不带猜测注释）与残留目录
    fireEvent.click(screen.getByRole('tab', { name: '应用' }));
    await waitFor(() => {
      expect(transport.listAppFolders).toHaveBeenCalled();
      expect(screen.getByText('按文件夹分类应用与残留')).toBeInTheDocument();
    });
    expect(screen.getByText('OldToolCache')).toBeInTheDocument();

    // 批量图标接口在防抖窗口后自动触发
    await waitFor(() => {
      expect(transport.getAppIcons).toHaveBeenCalled();
    });

    // 切到按文件夹视图，验证文件夹手风琴收起后卸载内部 DOM、重新点击立即展开
    const folderHeader = screen
      .getAllByText('C:\\Users\\Demo\\AppData\\Local')
      .map((el) => el.closest('[aria-expanded]'))
      .find(Boolean) as HTMLElement;
    expect(folderHeader).toHaveAttribute('aria-expanded', 'true');
    fireEvent.click(folderHeader);
    expect(folderHeader).toHaveAttribute('aria-expanded', 'false');
    await waitFor(() => {
      expect(screen.queryByText('OldToolCache')).not.toBeInTheDocument();
    });
    fireEvent.click(folderHeader);
    expect(folderHeader).toHaveAttribute('aria-expanded', 'true');
    await waitFor(() => {
      expect(screen.getByText('OldToolCache')).toBeInTheDocument();
    });

    // 切到按功能视图
    fireEvent.click(screen.getByRole('tab', { name: '按功能' }));
    await waitFor(() => {
      expect(transport.listApps).toHaveBeenCalled();
      expect(screen.getByText('按功能分类应用')).toBeInTheDocument();
    });
  });

  it('支持切换浅白模式（clean_white）并自动兼容升迁旧版 warm_beige 偏好', async () => {
    const boot = createMockBootstrap({
      theme: 'warm_beige' as unknown as AppPreferences['theme'],
    });
    const transport = createMockTransport(boot);
    const host = createMockHost('tauri');

    render(<WinAtlasWorkbench transport={transport} hostBridge={host} />);

    // 旧版 warm_beige 偏好应自动规范化为 clean_white
    await waitFor(() => {
      expect(document.documentElement.dataset.theme).toBe('clean_white');
    });

    // 打开设置中心切换回暖纸浅色再切浅白模式，关闭时进入 exit 退场态并最终卸载
    fireEvent.click(screen.getByLabelText('设置中心'));
    const dialog = await screen.findByRole('dialog', { name: '设置中心' });
    expect(dialog).toBeInTheDocument();

    fireEvent.click(screen.getByText('暖纸浅色'));
    await waitFor(() => {
      expect(document.documentElement.dataset.theme).toBe('light');
    });

    fireEvent.click(screen.getByText('浅白模式'));
    await waitFor(() => {
      expect(document.documentElement.dataset.theme).toBe('clean_white');
    });

    fireEvent.click(screen.getByLabelText('关闭设置中心'));
    expect(dialog).toHaveAttribute('data-state', 'exit');
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: '设置中心' })).not.toBeInTheDocument();
    });
  });

  it('全局自定义右键菜单在文件夹/空白区弹出、支持在终端中打开，并放行原生输入框', async () => {
    const boot = createMockBootstrap();
    const transport = createMockTransport(boot);
    const host = createMockHost('tauri');

    render(<WinAtlasWorkbench transport={transport} hostBridge={host} />);
    await waitFor(() => {
      expect(screen.getByText('已识别应用')).toBeInTheDocument();
    });

    // 切到按文件夹应用视图
    fireEvent.click(screen.getByRole('tab', { name: '应用' }));
    await waitFor(() => {
      expect(screen.getByText('按文件夹分类应用与残留')).toBeInTheDocument();
    });

    // 1. 右键点击文件夹卡片（C:\Users\Demo\AppData\Local）应弹出自定义右键菜单
    const folderHeading = screen.getAllByText('C:\\Users\\Demo\\AppData\\Local')[0];
    fireEvent.contextMenu(folderHeading);
    const menu = await screen.findByRole('menu', { name: '上下文操作菜单' });
    expect(menu).toBeInTheDocument();
    expect(screen.getByRole('menuitem', { name: '在资源管理器中打开' })).toBeInTheDocument();

    fireEvent.click(screen.getByRole('menuitem', { name: '在终端中打开' }));
    await waitFor(() => {
      expect(transport.openInTerminal).toHaveBeenCalledWith('C:\\Users\\Demo\\AppData\\Local');
    });

    // 2. 右键点击原生搜索框应放行原生菜单（不弹出自定义菜单）
    const searchInput = screen.getByPlaceholderText('筛选文件夹路径、应用名或残留...');
    fireEvent.contextMenu(searchInput);
    await waitFor(() => {
      expect(screen.queryByRole('menu', { name: '上下文操作菜单' })).not.toBeInTheDocument();
    });

    // 3. 右键点击空白区应弹出兜底菜单
    fireEvent.contextMenu(screen.getByText('按文件夹分类应用与残留'));
    await waitFor(() => {
      expect(screen.getByRole('menu', { name: '上下文操作菜单' })).toBeInTheDocument();
      expect(screen.getByRole('menuitem', { name: /重新扫描/ })).toBeInTheDocument();
    });
  });

  it('右侧检视器提供打开终端与原地 ✓ 已复制 确认反馈', async () => {
    const boot = createMockBootstrap();
    const transport = createMockTransport(boot);
    const host = createMockHost('tauri');

    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText },
      configurable: true,
    });

    render(<WinAtlasWorkbench transport={transport} hostBridge={host} />);
    await waitFor(() => {
      expect(screen.getByText('OldToolCache')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByText('OldToolCache'));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: '打开终端' })).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: '打开终端' }));
    expect(transport.openInTerminal).toHaveBeenCalledWith(
      'C:\\Users\\Demo\\AppData\\Local\\OldToolCache',
    );

    fireEvent.click(screen.getByRole('button', { name: '复制路径' }));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith('C:\\Users\\Demo\\AppData\\Local\\OldToolCache');
      expect(screen.getByRole('button', { name: '✓ 已复制' })).toBeInTheDocument();
    });
  });
});
