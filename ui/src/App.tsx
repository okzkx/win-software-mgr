import React, { useCallback, useEffect, useRef, useState } from 'react';
import { AttributionBar } from './components/AttributionBar';
import { CleanupConfirmModal } from './components/CleanupConfirmModal';
import { CommandPalette } from './components/CommandPalette';
import { InspectorPanel } from './components/InspectorPanel';
import { SettingsPanel, type SettingsTabId } from './components/SettingsPanel';
import { ShortcutsModal } from './components/ShortcutsModal';
import { Sidebar } from './components/Sidebar';
import { StatusBar } from './components/StatusBar';
import { TopBar } from './components/TopBar';
import type { HostBridge } from './host/types';
import type { WinAtlasTransport } from './transport/types';
import {
  normalizeThemeId,
  type ActiveViewId,
  type AppPreferences,
  type BootstrapDto,
  type CleanupExecutionReport,
  type CleanupPlan,
  type FunctionCategory,
  type GitCatalogStateDto,
  type NonAppCategory,
  type OverviewDto,
  type ScanScopeConfig,
  type ScanStatusDto,
  type SelectedTarget,
  type ThemeId,
} from './types';
import { clampZoom } from './utils/format';
import { AppsView, type AppsGroupMode } from './views/AppsView';
import { DiskTreeView, type TreeLocateRequest } from './views/DiskTreeView';
import { FilesView } from './views/FilesView';
import { GitScopeView } from './views/GitScopeView';
import { NonAppView } from './views/NonAppView';
import { OverviewView } from './views/OverviewView';

const DEFAULT_PREFS: AppPreferences = {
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
  autoScanOnStart: true,
};

const EMPTY_SCAN_STATUS: ScanStatusDto = {
  isScanning: false,
  hasReport: false,
  revision: 0,
  progress: null,
  lastScanDurationMs: null,
  lastScannedAt: null,
  lastError: null,
  statusNotice: '正在初始化 WinAtlas 工作台...',
};

export interface WinAtlasWorkbenchProps {
  transport: WinAtlasTransport;
  hostBridge: HostBridge;
  initialViewOverride?: ActiveViewId | null;
}

export const WinAtlasWorkbench: React.FC<WinAtlasWorkbenchProps> = ({
  transport,
  hostBridge,
  initialViewOverride = null,
}) => {
  const [boot, setBoot] = useState<BootstrapDto | null>(null);
  const [prefs, setPrefs] = useState<AppPreferences>(DEFAULT_PREFS);
  const [prefsLoaded, setPrefsLoaded] = useState(false);
  const [activeTheme, setActiveTheme] = useState<ThemeId>(
    () => hostBridge.getHostThemeMode() ?? 'light',
  );
  const [windowMaximized, setWindowMaximized] = useState(false);

  const [scanStatus, setScanStatus] = useState<ScanStatusDto>(EMPTY_SCAN_STATUS);
  const [overview, setOverview] = useState<OverviewDto | null>(null);
  const [catalogState, setCatalogState] = useState<GitCatalogStateDto | null>(null);

  const [activeView, setActiveView] = useState<ActiveViewId>(initialViewOverride ?? 'overview');
  const [appsGroupMode, setAppsGroupMode] = useState<AppsGroupMode>('folder');
  const [selectedFolderKey, setSelectedFolderKey] = useState<string | null>(null);
  const [selectedFunction, setSelectedFunction] = useState<FunctionCategory | null>(null);
  const [selectedNonApp, setSelectedNonApp] = useState<NonAppCategory | null>(null);
  const [selectedTarget, setSelectedTarget] = useState<SelectedTarget | null>(null);
  const [filesSearchSeed, setFilesSearchSeed] = useState('');
  const [locateRequest, setLocateRequest] = useState<TreeLocateRequest | null>(null);

  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsTab, setSettingsTab] = useState<SettingsTabId>('appearance');
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [isNarrowPane, setIsNarrowPane] = useState<boolean>(
    () => typeof window !== 'undefined' && window.innerWidth <= 860,
  );
  const [narrowDrawer, setNarrowDrawer] = useState<'none' | 'sidebar' | 'inspector'>('none');

  const [cleanupPlan, setCleanupPlan] = useState<CleanupPlan | null>(null);
  const [cleanupExecuting, setCleanupExecuting] = useState(false);
  const [cleanupResult, setCleanupResult] = useState<CleanupExecutionReport | null>(null);
  const [cleanupError, setCleanupError] = useState<string | null>(null);

  const [notice, setNotice] = useState('正在初始化 WinAtlas 工作台...');

  // 访问历史栈（Alt+← / Alt+→）
  const [history, setHistory] = useState<ActiveViewId[]>(['overview']);
  const [historyIdx, setHistoryIdx] = useState(0);

  const lastRevisionRef = useRef<number>(0);
  const prefsRef = useRef(prefs);
  prefsRef.current = prefs;

  const navigateView = useCallback((view: ActiveViewId, pushHistory = true) => {
    setActiveView(view);
    if (pushHistory) {
      setHistory((prev) => {
        const sliced = prev.slice(0, historyIdx + 1);
        if (sliced[sliced.length - 1] === view) return sliced;
        const next = [...sliced, view];
        setHistoryIdx(next.length - 1);
        return next;
      });
    }
  }, [historyIdx]);

  const goBack = useCallback(() => {
    if (historyIdx > 0) {
      const nextIdx = historyIdx - 1;
      setHistoryIdx(nextIdx);
      setActiveView(history[nextIdx]);
    }
  }, [history, historyIdx]);

  const goForward = useCallback(() => {
    if (historyIdx < history.length - 1) {
      const nextIdx = historyIdx + 1;
      setHistoryIdx(nextIdx);
      setActiveView(history[nextIdx]);
    }
  }, [history, historyIdx]);

  // 同步文档主题（仅 MCP 宿主下禁止本地偏好覆盖宿主下发的 theme）
  useEffect(() => {
    document.documentElement.dataset.theme = activeTheme;
    document.documentElement.style.colorScheme = activeTheme === 'dark' ? 'dark' : 'light';
  }, [activeTheme]);

  useEffect(() => {
    const hostMode = hostBridge.getHostThemeMode();
    if (hostMode) {
      setActiveTheme(hostMode);
    }
    return hostBridge.subscribeHostThemeMode((mode) => {
      setActiveTheme(mode);
    });
  }, [hostBridge]);

  const updatePreferences = useCallback(
    (patch: Partial<AppPreferences>) => {
      setPrefs((prev) => {
        const next: AppPreferences = {
          ...prev,
          ...patch,
          uiZoom: clampZoom(patch.uiZoom ?? prev.uiZoom),
        };
        if (patch.theme && hostBridge.canToggleTheme) {
          setActiveTheme(patch.theme);
        }
        void transport.savePreferences(next).catch(() => {});
        return next;
      });
    },
    [hostBridge.canToggleTheme, transport],
  );

  // 监听窗口窄屏断点（<=860px 自动切单栏抽屉模式，兼容 AGY 480px 侧栏且不污染持久化偏好）
  useEffect(() => {
    const onResize = () => {
      const narrow = window.innerWidth <= 860;
      setIsNarrowPane(narrow);
      if (!narrow) setNarrowDrawer('none');
    };
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  const effectiveSidebarOpen = isNarrowPane ? narrowDrawer === 'sidebar' : !prefs.sidebarCollapsed;
  const effectiveInspectorOpen = isNarrowPane ? narrowDrawer === 'inspector' : prefs.inspectorVisible;

  const handleToggleSidebar = useCallback(() => {
    if (isNarrowPane) {
      setNarrowDrawer((prev) => (prev === 'sidebar' ? 'none' : 'sidebar'));
    } else {
      updatePreferences({ sidebarCollapsed: !prefsRef.current.sidebarCollapsed });
    }
  }, [isNarrowPane, updatePreferences]);

  const handleToggleInspector = useCallback(() => {
    if (isNarrowPane) {
      setNarrowDrawer((prev) => (prev === 'inspector' ? 'none' : 'inspector'));
    } else {
      updatePreferences({ inspectorVisible: !prefsRef.current.inspectorVisible });
    }
  }, [isNarrowPane, updatePreferences]);

  const handleSelectTargetAndReveal = useCallback(
    (t: SelectedTarget) => {
      setSelectedTarget(t);
      if (isNarrowPane) {
        setNarrowDrawer('inspector');
      } else if (!prefsRef.current.inspectorVisible) {
        updatePreferences({ inspectorVisible: true });
      }
    },
    [isNarrowPane, updatePreferences],
  );

  // 窗口最大化图标实时同步
  useEffect(() => {
    if (!hostBridge.canControlWindow) return;
    return hostBridge.subscribeWindowMaximized(setWindowMaximized);
  }, [hostBridge]);

  // 防启动闪烁铁律：仅在 prefsLoaded && canZoomUi 时调用原生 setUiZoom
  useEffect(() => {
    if (!prefsLoaded || !hostBridge.canZoomUi) return;
    void hostBridge.setUiZoom(prefs.uiZoom).catch(() => {});
  }, [prefsLoaded, prefs.uiZoom, hostBridge]);

  // 初始化引导 + 启动扫描订阅
  useEffect(() => {
    let disposed = false;

    const init = async () => {
      try {
        const [hints, bootDto] = await Promise.all([
          transport.getLaunchHints().catch(() => ({
            initialView: null,
            openSettingsTab: null,
            autoScan: true,
          })),
          transport.bootstrap(),
        ]);
        if (disposed) return;

        const normalizedPrefs: AppPreferences = {
          ...bootDto.preferences,
          theme: normalizeThemeId(bootDto.preferences.theme),
        };
        setBoot(bootDto);
        setPrefs(normalizedPrefs);
        setPrefsLoaded(true);

        // MCP 宿主优先使用宿主下发的 theme，绝不被私有默认/历史偏好覆盖
        if (hostBridge.hostKind !== 'mcp' || hostBridge.getHostThemeMode() === null) {
          setActiveTheme(normalizedPrefs.theme);
        }

        setScanStatus(bootDto.scanStatus);
        setOverview(bootDto.overview);
        setCatalogState(bootDto.catalogState);
        setNotice(bootDto.scanStatus.statusNotice);
        lastRevisionRef.current = bootDto.scanStatus.revision;

        const targetView =
          initialViewOverride ?? hints.initialView ?? bootDto.preferences.defaultView ?? 'overview';
        setActiveView(targetView);
        setHistory([targetView]);
        setHistoryIdx(0);

        if (hints.openSettingsTab) {
          const validTabs: SettingsTabId[] = ['appearance', 'layout', 'scan', 'host'];
          const tab = validTabs.includes(hints.openSettingsTab as SettingsTabId)
            ? (hints.openSettingsTab as SettingsTabId)
            : 'appearance';
          setSettingsTab(tab);
          setSettingsOpen(true);
        }

        if (
          hints.autoScan &&
          bootDto.preferences.autoScanOnStart &&
          !bootDto.scanStatus.hasReport &&
          !bootDto.scanStatus.isScanning
        ) {
          const started = await transport.startScan();
          if (!disposed) {
            setScanStatus(started);
            setNotice(started.statusNotice);
          }
        }
      } catch (e) {
        if (!disposed) {
          setNotice(`初始化失败：${e instanceof Error ? e.message : String(e)}`);
        }
      }
    };

    void init();

    const unsub = transport.subscribeScanStatus((status) => {
      if (disposed) return;
      setScanStatus(status);
      if (status.statusNotice) setNotice(status.statusNotice);

      if (status.revision !== lastRevisionRef.current) {
        lastRevisionRef.current = status.revision;
        void Promise.all([transport.getOverview(), transport.getCatalogState()])
          .then(([ov, cat]) => {
            if (disposed) return;
            setOverview(ov);
            setCatalogState(cat);
            if (ov && !selectedTarget) {
              const firstApp = ov.topApps[0];
              if (firstApp) setSelectedTarget({ kind: 'app', appId: firstApp.id });
            }
          })
          .catch(() => {});
      }
    });

    return () => {
      disposed = true;
      unsub();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [transport, hostBridge]);

  const handleStartScan = useCallback(async () => {
    try {
      const status = await transport.startScan();
      setScanStatus(status);
      setNotice(status.statusNotice);
    } catch (e) {
      setNotice(`启动扫描失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }, [transport]);

  // 全局快捷键与桌面原生 Ctrl+滚轮缩放
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();

      if (mod && key === 'k') {
        e.preventDefault();
        setPaletteOpen((v) => !v);
        return;
      }
      if (mod && key === '/') {
        e.preventDefault();
        setShortcutsOpen((v) => !v);
        return;
      }
      if (mod && key === 'b') {
        e.preventDefault();
        handleToggleSidebar();
        return;
      }
      if (mod && key === 'r') {
        e.preventDefault();
        void handleStartScan();
        return;
      }
      if (e.altKey && e.key === 'ArrowLeft') {
        e.preventDefault();
        goBack();
        return;
      }
      if (e.altKey && e.key === 'ArrowRight') {
        e.preventDefault();
        goForward();
        return;
      }
      if (mod && ['1', '2', '3', '4', '5', '6'].includes(e.key)) {
        e.preventDefault();
        const map: ActiveViewId[] = ['overview', 'apps', 'non_app', 'files', 'tree', 'git'];
        navigateView(map[Number(e.key) - 1]);
        return;
      }

      if (hostBridge.shortcutProfile === 'desktop_full' && mod && e.key === ',') {
        e.preventDefault();
        setSettingsOpen((v) => !v);
        return;
      }

      if (hostBridge.canZoomUi && mod) {
        if (e.key === '=' || e.key === '+' || e.code === 'NumpadAdd') {
          e.preventDefault();
          updatePreferences({ uiZoom: clampZoom(prefsRef.current.uiZoom + 0.1) });
        } else if (e.key === '-' || e.code === 'NumpadSubtract') {
          e.preventDefault();
          updatePreferences({ uiZoom: clampZoom(prefsRef.current.uiZoom - 0.1) });
        } else if (e.key === '0' || e.code === 'Numpad0') {
          e.preventDefault();
          updatePreferences({ uiZoom: 1.0 });
        }
      }
    };

    const onWheel = (e: WheelEvent) => {
      if (!hostBridge.canZoomUi || !(e.ctrlKey || e.metaKey)) return;
      e.preventDefault();
      const delta = e.deltaY < 0 ? 0.1 : -0.1;
      updatePreferences({ uiZoom: clampZoom(prefsRef.current.uiZoom + delta) });
    };

    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('wheel', onWheel, { passive: false });
    return () => {
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('wheel', onWheel);
    };
  }, [hostBridge, goBack, goForward, handleStartScan, handleToggleSidebar, navigateView, updatePreferences]);

  const applyMutationRefresh = useCallback(
    (res: { notice: string; overview: OverviewDto | null; catalogState: GitCatalogStateDto }) => {
      setNotice(res.notice);
      if (res.overview) {
        setOverview(res.overview);
        setScanStatus((prev) => ({ ...prev, revision: res.overview!.revision }));
      }
      setCatalogState(res.catalogState);
    },
    [],
  );

  const handleLocatePath = useCallback(
    async (path: string) => {
      const loc = await transport.locatePathInTree(path);
      setNotice(loc.message);
      if (loc.found) {
        navigateView('tree');
        setLocateRequest({
          nonce: Date.now(),
          volumeIdx: loc.volumeIdx,
          nodeId: loc.nodeId,
          ancestorIds: loc.ancestorIds,
        });
        setSelectedTarget({ kind: 'tree_node', volumeIdx: loc.volumeIdx, nodeId: loc.nodeId });
        if (!prefsRef.current.inspectorVisible) {
          updatePreferences({ inspectorVisible: true });
        }
      }
    },
    [transport, navigateView, updatePreferences],
  );

  const handlePreviewCleanup = useCallback(
    async (paths: string[]) => {
      setCleanupError(null);
      setCleanupResult(null);
      try {
        const plan = await transport.previewCleanup(paths);
        setCleanupPlan(plan);
      } catch (e) {
        setNotice(`生成安全清理预览失败：${e instanceof Error ? e.message : String(e)}`);
      }
    },
    [transport],
  );

  const handleConfirmCleanup = useCallback(
    async (note: string) => {
      if (!cleanupPlan) return;
      setCleanupExecuting(true);
      setCleanupError(null);
      try {
        const report = await transport.executeCleanup(
          cleanupPlan.plan_id,
          cleanupPlan.digest,
          true,
          note,
        );
        setCleanupResult(report);
        setNotice(`已安全移入回收站：成功 ${report.succeeded_count} 项`);
        const cat = await transport.getCatalogState();
        setCatalogState(cat);
      } catch (e) {
        setCleanupError(e instanceof Error ? e.message : String(e));
      } finally {
        setCleanupExecuting(false);
      }
    },
    [cleanupPlan, transport],
  );

  // 左右栏拖拽缩放
  const startDragWidth = (side: 'left' | 'right', startX: number) => {
    const initW = side === 'left' ? prefsRef.current.sidebarWidth : prefsRef.current.inspectorWidth;
    const onMove = (ev: MouseEvent) => {
      const dx = ev.clientX - startX;
      if (side === 'left') {
        const nextW = Math.min(360, Math.max(190, initW + dx));
        setPrefs((p) => ({ ...p, sidebarWidth: nextW }));
      } else {
        const nextW = Math.min(560, Math.max(300, initW - dx));
        setPrefs((p) => ({ ...p, inspectorWidth: nextW }));
      }
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
      void transport.savePreferences(prefsRef.current).catch(() => {});
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  const revision = overview?.revision ?? scanStatus.revision;

  return (
    <div className="wa-root" data-theme={activeTheme}>
      <TopBar
        activeView={activeView}
        sidebarCollapsed={!effectiveSidebarOpen}
        inspectorVisible={effectiveInspectorOpen}
        isScanning={scanStatus.isScanning}
        settingsOpen={settingsOpen}
        canGoBack={historyIdx > 0}
        canGoForward={historyIdx < history.length - 1}
        showWindowControls={hostBridge.canControlWindow}
        windowMaximized={windowMaximized}
        onGoBack={goBack}
        onGoForward={goForward}
        onToggleSidebar={handleToggleSidebar}
        onToggleInspector={handleToggleInspector}
        onSelectView={(v) => {
          navigateView(v);
          if (isNarrowPane) setNarrowDrawer('none');
        }}
        onStartScan={() => void handleStartScan()}
        onOpenPalette={() => setPaletteOpen(true)}
        onToggleSettings={() => setSettingsOpen((v) => !v)}
        onMinimizeWindow={() => void hostBridge.minimizeWindow()}
        onToggleMaximizeWindow={() => void hostBridge.toggleMaximizeWindow()}
        onCloseWindow={() => void hostBridge.closeWindow()}
      />

      <AttributionBar
        overview={overview}
        scanStatus={scanStatus}
        onJumpFunction={(cat) => {
          setAppsGroupMode('function');
          setSelectedFolderKey(null);
          setSelectedFunction(cat);
          navigateView('apps');
        }}
        onJumpNonApp={(cat) => {
          setSelectedNonApp(cat);
          navigateView('non_app');
        }}
        onSelectView={(v) => navigateView(v)}
      />

      <div className="wa-body">
        {isNarrowPane && narrowDrawer !== 'none' && (
          <div
            className="wa-drawer-backdrop"
            onClick={() => setNarrowDrawer('none')}
            aria-hidden="true"
          />
        )}

        {effectiveSidebarOpen && (
          <>
            <Sidebar
              width={prefs.sidebarWidth}
              activeView={activeView}
              appsGroupMode={appsGroupMode}
              selectedFolderKey={selectedFolderKey}
              selectedFunction={selectedFunction}
              selectedNonApp={selectedNonApp}
              overview={overview}
              gitCommitCount={catalogState?.commits.length ?? 0}
              onSelectView={(v) => {
                navigateView(v);
                if (isNarrowPane) setNarrowDrawer('none');
              }}
              onJumpFolder={(folderKey) => {
                setAppsGroupMode('folder');
                setSelectedFunction(null);
                setSelectedFolderKey(folderKey);
                navigateView('apps');
                if (isNarrowPane) setNarrowDrawer('none');
              }}
              onJumpFunction={(cat) => {
                setAppsGroupMode('function');
                setSelectedFolderKey(null);
                setSelectedFunction(cat);
                navigateView('apps');
                if (isNarrowPane) setNarrowDrawer('none');
              }}
              onJumpNonApp={(cat) => {
                setSelectedNonApp(cat);
                navigateView('non_app');
                if (isNarrowPane) setNarrowDrawer('none');
              }}
            />
            {!isNarrowPane && (
              <div
                className="wa-resizer"
                onMouseDown={(e) => startDragWidth('left', e.clientX)}
                aria-hidden="true"
              />
            )}
          </>
        )}

        <main className="wa-main">
          {activeView === 'overview' && (
            <OverviewView
              transport={transport}
              revision={revision}
              overview={overview}
              isScanning={scanStatus.isScanning}
              onStartScan={() => void handleStartScan()}
              onJumpFolder={(folderKey) => {
                setAppsGroupMode('folder');
                setSelectedFunction(null);
                setSelectedFolderKey(folderKey);
                navigateView('apps');
              }}
              onJumpFunction={(cat) => {
                setAppsGroupMode('function');
                setSelectedFolderKey(null);
                setSelectedFunction(cat);
                navigateView('apps');
              }}
              onJumpNonApp={(cat) => {
                setSelectedNonApp(cat);
                navigateView('non_app');
              }}
              onSelectTarget={handleSelectTargetAndReveal}
              onLocatePath={(p) => void handleLocatePath(p)}
            />
          )}

          {activeView === 'apps' && (
            <AppsView
              transport={transport}
              revision={revision}
              groupMode={appsGroupMode}
              selectedFolderKey={selectedFolderKey}
              selectedFunction={selectedFunction}
              functionCategories={boot?.functionCategories ?? []}
              selectedTarget={selectedTarget}
              canPickDirectory={hostBridge.canPickDirectory}
              onChangeGroupMode={(mode) => {
                setAppsGroupMode(mode);
                if (mode === 'folder') {
                  setSelectedFunction(null);
                } else {
                  setSelectedFolderKey(null);
                }
              }}
              onSelectTarget={handleSelectTargetAndReveal}
              onClearFolder={() => setSelectedFolderKey(null)}
              onClearFunction={() => setSelectedFunction(null)}
              onRevealPath={(p) =>
                void transport.revealPath(p).catch((e) => setNotice(String(e)))
              }
              onPreviewCleanup={handlePreviewCleanup}
              onAddCustomDir={async (p) => {
                try {
                  const nextCat = await transport.addCustomDirectory(p);
                  setCatalogState(nextCat);
                  setNotice(`已添加自定义文件夹：${p}，正在扫描更新...`);
                  await handleStartScan();
                } catch (e) {
                  setNotice(e instanceof Error ? e.message : String(e));
                }
              }}
              onRemoveCustomDir={async (p) => {
                try {
                  const nextCat = await transport.removeCustomDirectory(p);
                  setCatalogState(nextCat);
                  setNotice(`已移除自定义文件夹：${p}`);
                  await handleStartScan();
                } catch (e) {
                  setNotice(e instanceof Error ? e.message : String(e));
                }
              }}
              onPickDirectory={() => hostBridge.pickDirectory('选择要按文件夹归类扫描的应用目录')}
            />
          )}

          {activeView === 'non_app' && (
            <NonAppView
              transport={transport}
              revision={revision}
              selectedCategory={selectedNonApp}
              nonAppCategories={boot?.nonAppCategories ?? []}
              nonAppBuckets={overview?.nonAppBuckets ?? []}
              selectedTarget={selectedTarget}
              onSelectCategory={setSelectedNonApp}
              onSelectTarget={handleSelectTargetAndReveal}
            />
          )}

          {activeView === 'files' && (
            <FilesView
              transport={transport}
              revision={revision}
              initialQuery={filesSearchSeed}
              selectedTarget={selectedTarget}
              onSelectTarget={handleSelectTargetAndReveal}
            />
          )}

          {activeView === 'tree' && (
            <DiskTreeView
              transport={transport}
              revision={revision}
              volumes={overview?.volumes ?? []}
              availableDrives={catalogState?.availableDrives ?? []}
              selectedTarget={selectedTarget}
              locateRequest={locateRequest}
              onSelectTarget={handleSelectTargetAndReveal}
              onJumpToApp={(appId) => {
                setSelectedFunction(null);
                navigateView('apps');
                setSelectedTarget({ kind: 'app', appId });
              }}
              onToggleDriveAndScan={async (driveRoot) => {
                const nextCat = await transport.toggleFullScanDrive(driveRoot);
                setCatalogState(nextCat);
                await handleStartScan();
              }}
            />
          )}

          {activeView === 'git' && (
            <GitScopeView
              catalogState={catalogState}
              hasReport={Boolean(overview)}
              canPickDirectory={hostBridge.canPickDirectory}
              onCommitSnapshot={async (note) => {
                const res = await transport.commitGitSnapshot(note);
                setCatalogState(res.catalogState);
                setNotice(`已提交 Git 快照 [${res.commit.short_hash}] ${res.commit.message}`);
              }}
              onExportMarkdown={async () => {
                const res = await transport.exportMarkdownReport();
                setNotice(`已导出 Markdown 清单：${res.exportPath}`);
              }}
              onOpenCatalogFolder={() => void transport.openCatalogFolder()}
              onToggleDrive={async (driveRoot) => {
                const nextCat = await transport.toggleFullScanDrive(driveRoot);
                setCatalogState(nextCat);
                setNotice(`已更新全盘索引盘符配置：${driveRoot}`);
              }}
              onUpdateScopeConfig={async (cfg: ScanScopeConfig) => {
                const nextCat = await transport.updateScopeConfig(cfg);
                setCatalogState(nextCat);
                setNotice('扫描范围配置已保存到 config.toml');
              }}
              onAddCustomDir={async (p) => {
                try {
                  const nextCat = await transport.addCustomDirectory(p);
                  setCatalogState(nextCat);
                  setNotice(`已添加自定义目录：${p}`);
                } catch (e) {
                  setNotice(e instanceof Error ? e.message : String(e));
                }
              }}
              onRemoveCustomDir={async (p) => {
                const nextCat = await transport.removeCustomDirectory(p);
                setCatalogState(nextCat);
                setNotice(`已移除自定义目录：${p}`);
              }}
              onPickDirectory={() => hostBridge.pickDirectory('选择要纳入扫描的目录')}
              onStartScan={() => void handleStartScan()}
            />
          )}
        </main>

        {effectiveInspectorOpen && (
          <>
            {!isNarrowPane && (
              <div
                className="wa-resizer"
                onMouseDown={(e) => startDragWidth('right', e.clientX)}
                aria-hidden="true"
              />
            )}
            <InspectorPanel
              width={prefs.inspectorWidth}
              transport={transport}
              revision={revision}
              selectedTarget={selectedTarget}
              functionCategories={boot?.functionCategories ?? []}
              nonAppCategories={boot?.nonAppCategories ?? []}
              onSelectTarget={(t) => setSelectedTarget(t)}
              onLocatePath={(p) => void handleLocatePath(p)}
              onRevealPath={(p) =>
                void transport.revealPath(p).catch((e) => setNotice(String(e)))
              }
              onLaunchApp={(exe) =>
                void transport.launchApp(exe).catch((e) => setNotice(String(e)))
              }
              onOverrideAppFunction={async (appId, cat) => {
                applyMutationRefresh(await transport.overrideAppFunction(appId, cat));
              }}
              onClearAppFunctionOverride={async (appId) => {
                applyMutationRefresh(await transport.clearAppFunctionOverride(appId));
              }}
              onSetAppNote={async (appId, note) => {
                applyMutationRefresh(await transport.setAppNote(appId, note));
              }}
              onOverridePathApp={async (p, appId) => {
                applyMutationRefresh(await transport.overridePathApp(p, appId));
              }}
              onOverridePathNonApp={async (p, cat) => {
                applyMutationRefresh(await transport.overridePathNonApp(p, cat));
              }}
              onClearPathOverride={async (p) => {
                applyMutationRefresh(await transport.clearPathOverride(p));
              }}
              onToggleContainerDir={async (p) => {
                applyMutationRefresh(await transport.toggleContainerDirectory(p));
              }}
              onPreviewCleanup={handlePreviewCleanup}
            />
          </>
        )}
      </div>

      <StatusBar
        notice={notice}
        hostKind={hostBridge.hostKind}
        theme={activeTheme}
        uiZoom={prefs.uiZoom}
        canZoomUi={hostBridge.canZoomUi}
        onOpenAppearanceSettings={() => {
          setSettingsTab('appearance');
          setSettingsOpen(true);
        }}
        onOpenShortcuts={() => setShortcutsOpen(true)}
      />

      <SettingsPanel
        open={settingsOpen}
        initialTab={settingsTab}
        appVersion={boot?.appVersion ?? '0.2.0'}
        prefsDir={boot?.prefsDir ?? '—'}
        mcpConfigSnippet={boot?.mcpConfigSnippet ?? '{}'}
        preferences={prefs}
        catalogState={catalogState}
        hostBridge={hostBridge}
        onClose={() => setSettingsOpen(false)}
        onUpdatePreferences={updatePreferences}
        onUpdateScopeConfig={(cfg) => {
          void transport.updateScopeConfig(cfg).then((cat) => {
            setCatalogState(cat);
            setNotice('扫描加速选项已保存到 config.toml');
          });
        }}
        onOpenCatalogFolder={() => void transport.openCatalogFolder()}
        onOpenShortcuts={() => {
          setSettingsOpen(false);
          setShortcutsOpen(true);
        }}
        onNotify={setNotice}
      />

      <CommandPalette
        open={paletteOpen}
        transport={transport}
        revision={revision}
        overview={overview}
        onClose={() => setPaletteOpen(false)}
        onSelectView={(v) => navigateView(v)}
        onStartScan={() => void handleStartScan()}
        onOpenSettings={() => setSettingsOpen(true)}
        onSelectApp={(appId) => {
          setSelectedFunction(null);
          navigateView('apps');
          setSelectedTarget({ kind: 'app', appId });
        }}
        onGlobalSearch={(q) => {
          setFilesSearchSeed(q);
          navigateView('files');
        }}
      />

      <ShortcutsModal
        open={shortcutsOpen}
        isDesktopFull={hostBridge.shortcutProfile === 'desktop_full'}
        onClose={() => setShortcutsOpen(false)}
      />

      <CleanupConfirmModal
        plan={cleanupPlan}
        executing={cleanupExecuting}
        result={cleanupResult}
        error={cleanupError}
        onClose={() => {
          setCleanupPlan(null);
          setCleanupResult(null);
          setCleanupError(null);
        }}
        onConfirmExecute={(note) => void handleConfirmCleanup(note)}
      />
    </div>
  );
};
