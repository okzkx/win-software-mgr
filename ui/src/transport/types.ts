import type {
  AppInspectorDto,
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
  NonAppCategory,
  OverviewDto,
  ScanScopeConfig,
  ScanStatusDto,
  TreeNodeInspectorDto,
} from '../types';

export interface WinAtlasTransport {
  getLaunchHints(): Promise<DesktopLaunchHintsDto>;
  bootstrap(): Promise<BootstrapDto>;
  getScanStatus(): Promise<ScanStatusDto>;
  startScan(): Promise<ScanStatusDto>;
  subscribeScanStatus(cb: (status: ScanStatusDto) => void): () => void;

  getOverview(): Promise<OverviewDto | null>;
  listApps(req: ListAppsReq): Promise<ListAppsDto>;
  listAppFolders(req: ListAppFoldersReq): Promise<ListAppFoldersDto>;
  getAppIcons(appIds: string[]): Promise<Record<string, string | null>>;
  listFileUnits(req: ListFileUnitsReq): Promise<ListFileUnitsDto>;

  getDiskTreeChildren(
    volumeIdx: number,
    parentNodeId?: number,
    limit?: number,
  ): Promise<DiskTreeChildrenDto>;
  searchDiskTree(volumeIdx: number, query: string, limit?: number): Promise<DiskTreeSearchDto>;
  locatePathInTree(path: string): Promise<LocatePathDto>;

  inspectApp(appId: string): Promise<AppInspectorDto>;
  inspectFileUnit(unitId: string): Promise<FileUnitInspectorDto>;
  inspectTreeNode(volumeIdx: number, nodeId: number): Promise<TreeNodeInspectorDto>;

  overrideAppFunction(appId: string, category: FunctionCategory): Promise<MutationRefreshDto>;
  clearAppFunctionOverride(appId: string): Promise<MutationRefreshDto>;
  setAppNote(appId: string, note: string | null): Promise<MutationRefreshDto>;
  overridePathApp(path: string, appId: string): Promise<MutationRefreshDto>;
  overridePathNonApp(path: string, category: NonAppCategory): Promise<MutationRefreshDto>;
  clearPathOverride(path: string): Promise<MutationRefreshDto>;
  toggleContainerDirectory(path: string): Promise<MutationRefreshDto>;

  getCatalogState(): Promise<GitCatalogStateDto>;
  updateScopeConfig(config: ScanScopeConfig): Promise<GitCatalogStateDto>;
  toggleFullScanDrive(driveRoot: string): Promise<GitCatalogStateDto>;
  addCustomDirectory(path: string): Promise<GitCatalogStateDto>;
  removeCustomDirectory(path: string): Promise<GitCatalogStateDto>;
  commitGitSnapshot(note: string | null): Promise<CommitResultDto>;
  exportMarkdownReport(): Promise<ExportReportDto>;

  previewCleanup(
    paths: string[],
    highRiskOverrides?: Record<string, string>,
  ): Promise<CleanupPlan>;
  executeCleanup(
    planId: string,
    digest: string,
    userConfirmed: boolean,
    confirmationNote: string,
  ): Promise<CleanupExecutionReport>;

  revealPath(path: string): Promise<void>;
  openInTerminal(path: string): Promise<void>;
  launchApp(exePath: string): Promise<void>;
  openCatalogFolder(): Promise<void>;

  getPreferences(): Promise<AppPreferences>;
  savePreferences(prefs: AppPreferences): Promise<AppPreferences>;
}
