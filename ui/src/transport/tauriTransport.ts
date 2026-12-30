import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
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

export class TauriTransport implements WinAtlasTransport {
  getLaunchHints(): Promise<DesktopLaunchHintsDto> {
    return invoke<DesktopLaunchHintsDto>('wa_get_launch_hints');
  }

  bootstrap(): Promise<BootstrapDto> {
    return invoke<BootstrapDto>('wa_bootstrap');
  }

  getScanStatus(): Promise<ScanStatusDto> {
    return invoke<ScanStatusDto>('wa_get_scan_status');
  }

  startScan(): Promise<ScanStatusDto> {
    return invoke<ScanStatusDto>('wa_start_scan');
  }

  subscribeScanStatus(cb: (status: ScanStatusDto) => void): () => void {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void listen<ScanStatusDto>('wa://scan-progress', (ev) => {
      if (!disposed) {
        cb(ev.payload);
      }
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlisten?.();
    };
  }

  getOverview(): Promise<OverviewDto | null> {
    return invoke<OverviewDto | null>('wa_get_overview');
  }

  listApps(req: ListAppsReq): Promise<ListAppsDto> {
    return invoke<ListAppsDto>('wa_list_apps', { req });
  }

  listAppFolders(req: ListAppFoldersReq): Promise<ListAppFoldersDto> {
    return invoke<ListAppFoldersDto>('wa_list_app_folders', { req });
  }

  getAppIcons(appIds: string[]): Promise<Record<string, string | null>> {
    return invoke<Record<string, string | null>>('wa_get_app_icons', { appIds });
  }

  listFileUnits(req: ListFileUnitsReq): Promise<ListFileUnitsDto> {
    return invoke<ListFileUnitsDto>('wa_list_file_units', { req });
  }

  getDiskTreeChildren(
    volumeIdx: number,
    parentNodeId?: number,
    limit?: number,
  ): Promise<DiskTreeChildrenDto> {
    return invoke<DiskTreeChildrenDto>('wa_disk_tree_children', {
      req: { volumeIdx, parentNodeId, limit },
    });
  }

  searchDiskTree(volumeIdx: number, query: string, limit?: number): Promise<DiskTreeSearchDto> {
    return invoke<DiskTreeSearchDto>('wa_disk_tree_search', {
      req: { volumeIdx, query, limit },
    });
  }

  locatePathInTree(path: string): Promise<LocatePathDto> {
    return invoke<LocatePathDto>('wa_locate_path_in_tree', { path });
  }

  inspectApp(appId: string): Promise<AppInspectorDto> {
    return invoke<AppInspectorDto>('wa_inspect_app', { appId });
  }

  inspectFileUnit(unitId: string): Promise<FileUnitInspectorDto> {
    return invoke<FileUnitInspectorDto>('wa_inspect_file_unit', { unitId });
  }

  inspectTreeNode(volumeIdx: number, nodeId: number): Promise<TreeNodeInspectorDto> {
    return invoke<TreeNodeInspectorDto>('wa_inspect_tree_node', { volumeIdx, nodeId });
  }

  overrideAppFunction(appId: string, category: FunctionCategory): Promise<MutationRefreshDto> {
    return invoke<MutationRefreshDto>('wa_override_app_function', { appId, category });
  }

  clearAppFunctionOverride(appId: string): Promise<MutationRefreshDto> {
    return invoke<MutationRefreshDto>('wa_clear_app_function_override', { appId });
  }

  setAppNote(appId: string, note: string | null): Promise<MutationRefreshDto> {
    return invoke<MutationRefreshDto>('wa_set_app_note', { appId, note });
  }

  overridePathApp(path: string, appId: string): Promise<MutationRefreshDto> {
    return invoke<MutationRefreshDto>('wa_override_path_app', { path, appId });
  }

  overridePathNonApp(path: string, category: NonAppCategory): Promise<MutationRefreshDto> {
    return invoke<MutationRefreshDto>('wa_override_path_non_app', { path, category });
  }

  clearPathOverride(path: string): Promise<MutationRefreshDto> {
    return invoke<MutationRefreshDto>('wa_clear_path_override', { path });
  }

  toggleContainerDirectory(path: string): Promise<MutationRefreshDto> {
    return invoke<MutationRefreshDto>('wa_toggle_container_directory', { path });
  }

  getCatalogState(): Promise<GitCatalogStateDto> {
    return invoke<GitCatalogStateDto>('wa_get_catalog_state');
  }

  updateScopeConfig(config: ScanScopeConfig): Promise<GitCatalogStateDto> {
    return invoke<GitCatalogStateDto>('wa_update_scope_config', { config });
  }

  toggleFullScanDrive(driveRoot: string): Promise<GitCatalogStateDto> {
    return invoke<GitCatalogStateDto>('wa_toggle_full_scan_drive', { driveRoot });
  }

  addCustomDirectory(path: string): Promise<GitCatalogStateDto> {
    return invoke<GitCatalogStateDto>('wa_add_custom_directory', { path });
  }

  removeCustomDirectory(path: string): Promise<GitCatalogStateDto> {
    return invoke<GitCatalogStateDto>('wa_remove_custom_directory', { path });
  }

  commitGitSnapshot(note: string | null): Promise<CommitResultDto> {
    return invoke<CommitResultDto>('wa_commit_git_snapshot', { note });
  }

  exportMarkdownReport(): Promise<ExportReportDto> {
    return invoke<ExportReportDto>('wa_export_markdown_report');
  }

  previewCleanup(
    paths: string[],
    highRiskOverrides?: Record<string, string>,
  ): Promise<CleanupPlan> {
    return invoke<CleanupPlan>('wa_preview_cleanup', {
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
    return invoke<CleanupExecutionReport>('wa_execute_cleanup', {
      planId,
      digest,
      userConfirmed,
      confirmationNote,
    });
  }

  revealPath(path: string): Promise<void> {
    return invoke<void>('wa_reveal_path', { path });
  }

  openInTerminal(path: string): Promise<void> {
    return invoke<void>('wa_open_in_terminal', { path });
  }

  launchApp(exePath: string): Promise<void> {
    return invoke<void>('wa_launch_app', { exePath });
  }

  openCatalogFolder(): Promise<void> {
    return invoke<void>('wa_open_catalog_folder');
  }

  getPreferences(): Promise<AppPreferences> {
    return invoke<AppPreferences>('wa_get_preferences');
  }

  savePreferences(prefs: AppPreferences): Promise<AppPreferences> {
    return invoke<AppPreferences>('wa_save_preferences', { prefs });
  }
}
