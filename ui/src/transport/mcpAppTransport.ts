import type { App as McpApp } from '@modelcontextprotocol/ext-apps';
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
import type { WinAtlasTransport } from './types';

interface McpToolCallResultLike {
  isError?: boolean;
  structuredContent?: { data?: unknown; error?: string } & Record<string, unknown>;
  content?: Array<{ type: string; text?: string }>;
}

/**
 * SEP-1865 MCP App 通信层（用于 `app-platform` 右侧原生直显与 Antigravity Global / Aux Pane）：
 * 所有读写经 `app.callServerTool` 转发至纯 Rust 无头 `win-software-mgr-mcp.exe`，
 * 扫描进度使用自适应轮询（扫描中 450ms、空闲 3000ms、隐藏时暂停）彻底规避 30s 超时。
 */
export class McpAppTransport implements WinAtlasTransport {
  private readonly app: McpApp;

  constructor(app: McpApp) {
    this.app = app;
  }

  private async callTool<T>(name: string, args: Record<string, unknown> = {}): Promise<T> {
    const raw = (await this.app.callServerTool({
      name,
      arguments: args,
    })) as McpToolCallResultLike;

    if (raw?.isError) {
      const msg =
        (typeof raw.structuredContent?.error === 'string' && raw.structuredContent.error) ||
        raw.content?.find((c) => c.type === 'text')?.text ||
        `调用工具 ${name} 失败`;
      throw new Error(msg);
    }

    if (raw?.structuredContent && 'data' in raw.structuredContent) {
      return raw.structuredContent.data as T;
    }

    const text = raw?.content?.find((c) => c.type === 'text')?.text;
    if (text !== undefined && text !== 'ok') {
      return JSON.parse(text) as T;
    }
    return undefined as T;
  }

  async getLaunchHints(): Promise<DesktopLaunchHintsDto> {
    return { initialView: null, openSettingsTab: null, autoScan: true };
  }

  bootstrap(): Promise<BootstrapDto> {
    return this.callTool<BootstrapDto>('wa_ui_bootstrap');
  }

  getScanStatus(): Promise<ScanStatusDto> {
    return this.callTool<ScanStatusDto>('wa_ui_get_scan_status');
  }

  startScan(): Promise<ScanStatusDto> {
    return this.callTool<ScanStatusDto>('wa_ui_start_scan');
  }

  subscribeScanStatus(cb: (status: ScanStatusDto) => void): () => void {
    let disposed = false;
    let timerId: number | null = null;
    let lastJson = '';

    const scheduleNext = (delayMs: number) => {
      if (disposed) return;
      timerId = window.setTimeout(() => {
        void tick();
      }, delayMs);
    };

    const tick = async () => {
      if (disposed) return;
      if (typeof document !== 'undefined' && document.hidden) {
        scheduleNext(2000);
        return;
      }
      try {
        const status = await this.getScanStatus();
        if (disposed) return;
        const sig = JSON.stringify(status);
        if (sig !== lastJson) {
          lastJson = sig;
          cb(status);
        }
        scheduleNext(status.isScanning ? 450 : 3000);
      } catch {
        scheduleNext(3000);
      }
    };

    scheduleNext(500);

    return () => {
      disposed = true;
      if (timerId !== null) window.clearTimeout(timerId);
    };
  }

  getOverview(): Promise<OverviewDto | null> {
    return this.callTool<OverviewDto | null>('wa_ui_get_overview');
  }

  listApps(req: ListAppsReq): Promise<ListAppsDto> {
    return this.callTool<ListAppsDto>('wa_ui_list_apps', { req });
  }

  listAppFolders(req: ListAppFoldersReq): Promise<ListAppFoldersDto> {
    return this.callTool<ListAppFoldersDto>('wa_ui_list_app_folders', { req });
  }

  getAppIcons(appIds: string[]): Promise<Record<string, string | null>> {
    return this.callTool<Record<string, string | null>>('wa_ui_get_app_icons', { appIds });
  }

  listFileUnits(req: ListFileUnitsReq): Promise<ListFileUnitsDto> {
    return this.callTool<ListFileUnitsDto>('wa_ui_list_file_units', { req });
  }

  getDiskTreeChildren(
    volumeIdx: number,
    parentNodeId?: number,
    limit?: number,
  ): Promise<DiskTreeChildrenDto> {
    return this.callTool<DiskTreeChildrenDto>('wa_ui_disk_tree_children', {
      req: { volumeIdx, parentNodeId, limit },
    });
  }

  searchDiskTree(volumeIdx: number, query: string, limit?: number): Promise<DiskTreeSearchDto> {
    return this.callTool<DiskTreeSearchDto>('wa_ui_disk_tree_search', {
      req: { volumeIdx, query, limit },
    });
  }

  locatePathInTree(path: string): Promise<LocatePathDto> {
    return this.callTool<LocatePathDto>('wa_ui_locate_path_in_tree', { path });
  }

  inspectApp(appId: string): Promise<AppInspectorDto> {
    return this.callTool<AppInspectorDto>('wa_ui_inspect_app', { appId });
  }

  inspectFileUnit(unitId: string): Promise<FileUnitInspectorDto> {
    return this.callTool<FileUnitInspectorDto>('wa_ui_inspect_file_unit', { unitId });
  }

  inspectTreeNode(volumeIdx: number, nodeId: number): Promise<TreeNodeInspectorDto> {
    return this.callTool<TreeNodeInspectorDto>('wa_ui_inspect_tree_node', { volumeIdx, nodeId });
  }

  overrideAppFunction(appId: string, category: FunctionCategory): Promise<MutationRefreshDto> {
    return this.callTool<MutationRefreshDto>('wa_ui_override_app_function', { appId, category });
  }

  clearAppFunctionOverride(appId: string): Promise<MutationRefreshDto> {
    return this.callTool<MutationRefreshDto>('wa_ui_clear_app_function_override', { appId });
  }

  setAppNote(appId: string, note: string | null): Promise<MutationRefreshDto> {
    return this.callTool<MutationRefreshDto>('wa_ui_set_app_note', { appId, note });
  }

  overridePathApp(path: string, appId: string): Promise<MutationRefreshDto> {
    return this.callTool<MutationRefreshDto>('wa_ui_override_path_app', { path, appId });
  }

  overridePathNonApp(path: string, category: NonAppCategory): Promise<MutationRefreshDto> {
    return this.callTool<MutationRefreshDto>('wa_ui_override_path_non_app', { path, category });
  }

  clearPathOverride(path: string): Promise<MutationRefreshDto> {
    return this.callTool<MutationRefreshDto>('wa_ui_clear_path_override', { path });
  }

  toggleContainerDirectory(path: string): Promise<MutationRefreshDto> {
    return this.callTool<MutationRefreshDto>('wa_ui_toggle_container_directory', { path });
  }

  getCatalogState(): Promise<GitCatalogStateDto> {
    return this.callTool<GitCatalogStateDto>('wa_ui_get_catalog_state');
  }

  updateScopeConfig(config: ScanScopeConfig): Promise<GitCatalogStateDto> {
    return this.callTool<GitCatalogStateDto>('wa_ui_update_scope_config', { config });
  }

  toggleFullScanDrive(driveRoot: string): Promise<GitCatalogStateDto> {
    return this.callTool<GitCatalogStateDto>('wa_ui_toggle_full_scan_drive', { driveRoot });
  }

  addCustomDirectory(path: string): Promise<GitCatalogStateDto> {
    return this.callTool<GitCatalogStateDto>('wa_ui_add_custom_directory', { path });
  }

  removeCustomDirectory(path: string): Promise<GitCatalogStateDto> {
    return this.callTool<GitCatalogStateDto>('wa_ui_remove_custom_directory', { path });
  }

  commitGitSnapshot(note: string | null): Promise<CommitResultDto> {
    return this.callTool<CommitResultDto>('wa_ui_commit_git_snapshot', { note });
  }

  exportMarkdownReport(): Promise<ExportReportDto> {
    return this.callTool<ExportReportDto>('wa_ui_export_markdown_report');
  }

  previewCleanup(
    paths: string[],
    highRiskOverrides?: Record<string, string>,
  ): Promise<CleanupPlan> {
    return this.callTool<CleanupPlan>('wa_ui_preview_cleanup', {
      paths,
      highRiskOverrides: highRiskOverrides ?? {},
    });
  }

  executeCleanup(
    planId: string,
    digest: string,
    userConfirmed: boolean,
    confirmationNote: string,
  ): Promise<CleanupExecutionReport> {
    return this.callTool<CleanupExecutionReport>('wa_ui_execute_cleanup', {
      planId,
      digest,
      userConfirmed,
      confirmationNote,
    });
  }

  revealPath(path: string): Promise<void> {
    return this.callTool<void>('wa_ui_reveal_path', { path });
  }

  openInTerminal(path: string): Promise<void> {
    return this.callTool<void>('wa_ui_open_in_terminal', { path });
  }

  launchApp(exePath: string): Promise<void> {
    return this.callTool<void>('wa_ui_launch_app', { exePath });
  }

  openCatalogFolder(): Promise<void> {
    return this.callTool<void>('wa_ui_open_catalog_folder');
  }

  getPreferences(): Promise<AppPreferences> {
    return this.callTool<AppPreferences>('wa_ui_get_preferences');
  }

  savePreferences(prefs: AppPreferences): Promise<AppPreferences> {
    return this.callTool<AppPreferences>('wa_ui_save_preferences', { prefs });
  }
}
