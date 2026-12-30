export type ThemeId = 'light' | 'dark' | 'clean_white';
export type ActiveViewId = 'overview' | 'apps' | 'non_app' | 'files' | 'tree' | 'git';

/** 兼容旧版偏好中的 warm_beige，统一归一为 clean_white */
export function normalizeThemeId(raw: string | null | undefined): ThemeId {
  if (raw === 'dark') return 'dark';
  if (raw === 'clean_white' || raw === 'warm_beige') return 'clean_white';
  return 'light';
}

export type FunctionCategory =
  | 'development'
  | 'browser_and_network'
  | 'productivity_and_office'
  | 'communication'
  | 'creative_and_design'
  | 'media_and_audio'
  | 'gaming'
  | 'system_utilities'
  | 'security_and_drivers'
  | 'ai_and_automation'
  | 'runtimes_and_frameworks'
  | 'other_apps';

export type NonAppCategory =
  | 'orphaned_app_residue'
  | 'installers_and_images'
  | 'source_and_git_repos'
  | 'personal_documents'
  | 'media_assets'
  | 'archives'
  | 'system_and_runtimes'
  | 'temp_and_cache'
  | 'game_data_and_saves'
  | 'scripts_and_configs'
  | 'uncategorized';

export type InstallSource =
  | 'registry_system'
  | 'registry_user'
  | 'store_package'
  | 'portable'
  | 'downloaded_installer'
  | 'package_manager'
  | 'git_cloned';

export type SelectedTarget =
  | { kind: 'app'; appId: string }
  | { kind: 'file_unit'; unitId: string }
  | { kind: 'tree_node'; volumeIdx: number; nodeId: number };

export interface AppPreferences {
  theme: ThemeId;
  uiZoom: number;
  windowWidth: number;
  windowHeight: number;
  windowX: number | null;
  windowY: number | null;
  maximized: boolean;
  sidebarCollapsed: boolean;
  sidebarWidth: number;
  inspectorVisible: boolean;
  inspectorWidth: number;
  defaultView: ActiveViewId;
  autoScanOnStart: boolean;
}

export interface DesktopLaunchHintsDto {
  initialView: ActiveViewId | null;
  openSettingsTab: string | null;
  autoScan: boolean;
}

export interface CategoryMetaDto {
  id: FunctionCategory;
  label: string;
  shortLabel: string;
  description: string;
  accentHex: string;
}

export interface NonAppCategoryMetaDto {
  id: NonAppCategory;
  label: string;
  shortLabel: string;
  description: string;
  cleanabilityHint: string;
  isCleanupCandidate: boolean;
  accentHex: string;
}

export interface ScanProgressDto {
  stage: 'discovering_anchors' | 'indexing_volumes' | 'converging_ownership' | 'completed';
  stageIndex: number;
  stageLabel: string;
  currentTarget: string;
  scannedFiles: number;
  scannedDirs: number;
  scannedBytes: number;
  backendName: string;
  elapsedMs: number;
}

export interface ScanStatusDto {
  isScanning: boolean;
  hasReport: boolean;
  revision: number;
  progress: ScanProgressDto | null;
  lastScanDurationMs: number | null;
  lastScannedAt: string | null;
  lastError: string | null;
  statusNotice: string;
}

export interface FunctionBucketDto {
  category: FunctionCategory;
  id: FunctionCategory;
  label: string;
  shortLabel: string;
  accentHex: string;
  appCount: number;
  unitCount: number;
  totalBytes: number;
  fileCount: number;
}

export interface NonAppBucketDto {
  category: NonAppCategory;
  id: NonAppCategory;
  label: string;
  shortLabel: string;
  accentHex: string;
  isCleanupCandidate: boolean;
  unitCount: number;
  totalBytes: number;
  fileCount: number;
}

export interface AppListItemDto {
  id: string;
  name: string;
  version: string | null;
  publisher: string | null;
  installSource: InstallSource;
  installSourceLabel: string;
  functionCategory: FunctionCategory;
  functionLabel: string;
  functionShortLabel: string;
  accentHex: string;
  functionOverridden: boolean;
  installLocation: string | null;
  executablePath: string | null;
  displayBytes: number;
  attributedBytes: number;
  attributedUnitCount: number;
  attributedFileCount: number;
  missingInstallDir: boolean;
}

export interface FileUnitListItemDto {
  id: string;
  name: string;
  path: string;
  isDir: boolean;
  rootLabel: string;
  sizeBytes: number;
  fileCount: number;
  dirCount: number;
  modifiedTimestamp: number | null;
  dominantExtension: string | null;
  isGitRepo: boolean;
  isAttributed: boolean;
  ownerLabel: string;
  ownerSubLabel: string;
  ownerReason: string;
  confidence: number;
  accentHex: string;
  appId: string | null;
  nonAppCategory: NonAppCategory | null;
  isCleanupCandidate: boolean;
}

export interface VolumeConservationSummary {
  root_path: string;
  scanned_total_bytes: number;
  attributed_bytes: number;
  non_app_bytes: number;
  access_denied_bytes: number;
  recycle_bin_bytes: number;
  conservation_error_bytes: number;
  promoted_portable_apps: number;
  total_decisions: number;
}

export interface VolumeSummaryDto {
  volumeIdx: number;
  rootPath: string;
  totalNodes: number;
  totalFiles: number;
  totalDirs: number;
  accessDeniedDirs: number;
  hardlinkSavedBytes: number;
  backendName: string;
  conservation: VolumeConservationSummary;
}

export interface DevCacheEntry {
  kind: string;
  kind_label: string;
  path: string;
  volume_root: string;
  is_dir: boolean;
  project_root: string | null;
  project_name: string | null;
  size_bytes: number;
  file_count: number;
  age_days: number | null;
  is_dormant: boolean;
  activity_label: string;
  rebuild_hint: string;
}

export interface ExtractedArchiveCandidate {
  archive_path: string;
  archive_name: string;
  archive_size_bytes: number;
  is_split_archive: boolean;
  part_count: number;
  all_archive_paths: string[];
  extracted_dir_path: string;
  extracted_dir_bytes: number;
  extracted_file_count: number;
  review_hint: string;
}

export interface SplitArchiveGroup {
  base_name: string;
  directory: string;
  part_count: number;
  total_bytes: number;
  parts: string[];
}

export interface VolumeRecycleBinSummary {
  volume_root: string;
  recycle_bin_path: string | null;
  total_bytes: number;
  file_count: number;
}

export interface SystemReservedFileEntry {
  volume_root: string;
  name: string;
  path: string;
  size_bytes: number;
  explanation: string;
}

export interface AppHealthTip {
  app_or_area: string;
  path: string;
  size_bytes: number;
  tip_kind: string;
  safe_action_guide: string;
}

export interface BloatDiagnosticReport {
  dev_caches: DevCacheEntry[];
  dev_cache_total_bytes: number;
  dormant_dev_cache_bytes: number;
  duplicate_reclaimable_bytes: number;
  split_archive_groups: SplitArchiveGroup[];
  extracted_archive_candidates: ExtractedArchiveCandidate[];
  extracted_archive_total_bytes: number;
  recycle_bins: VolumeRecycleBinSummary[];
  recycle_bin_total_bytes: number;
  recycle_bin_total_files: number;
  system_reserved_files: SystemReservedFileEntry[];
  system_reserved_total_bytes: number;
  app_health_tips: AppHealthTip[];
}

export interface OverviewDto {
  scannedAt: string;
  durationMs: number;
  revision: number;
  totalApps: number;
  portableCount: number;
  gitAppCount: number;
  totalGitRepos: number;
  totalAttributedBytes: number;
  totalAttributedUnits: number;
  totalNonAppBytes: number;
  totalNonAppUnits: number;
  totalCleanupCandidateBytes: number;
  totalBytes: number;
  totalFileUnits: number;
  functionBuckets: FunctionBucketDto[];
  nonAppBuckets: NonAppBucketDto[];
  folderBuckets: FolderBucketDto[];
  topApps: AppListItemDto[];
  topNonAppUnits: FileUnitListItemDto[];
  volumeCount: number;
  volumes: VolumeSummaryDto[];
  bloat: BloatDiagnosticReport | null;
}

export interface ScanScopeConfig {
  scan_program_files: boolean;
  scan_app_data: boolean;
  scan_program_data: boolean;
  scan_downloads_and_desktop: boolean;
  scan_start_menu: boolean;
  scan_user_dot_dirs: boolean;
  custom_directories: string[];
  max_walk_depth: number;
  max_files_per_unit: number;
  full_scan_drives: string[];
  excluded_paths: string[];
  enable_index_cache: boolean;
  prefer_fast_channel: boolean;
}

export interface LocalDriveInfo {
  root_path: string;
  label: string;
  file_system: string;
  total_bytes: number;
  free_bytes: number;
  used_bytes: number;
}

export interface FastChannelStatus {
  everything_running: boolean;
  es_cli_path: string | null;
  mft_direct_readable: boolean;
  recommended_backend: string;
  summary_label: string;
}

export interface GitCommitEntry {
  short_hash: string;
  timestamp: string;
  message: string;
}

export interface SnapshotAppEntry {
  id: string;
  name: string;
  version: string | null;
  function_category: FunctionCategory;
  install_source: InstallSource;
  total_bytes: number;
}

export interface SnapshotUnitEntry {
  path: string;
  name: string;
  size_bytes: number;
  owner_label: string;
}

export interface SnapshotDiff {
  baseline_created_at: string | null;
  added_apps: SnapshotAppEntry[];
  removed_apps: SnapshotAppEntry[];
  recategorized_apps: Array<[string, FunctionCategory, FunctionCategory]>;
  attributed_bytes_delta: number;
  non_app_bytes_delta: number;
  cleanup_bytes_delta: number;
  new_large_units: SnapshotUnitEntry[];
  added_orphans: SnapshotUnitEntry[];
  removed_orphans: SnapshotUnitEntry[];
}

export interface RulesSummaryDto {
  appFunctionOverrideCount: number;
  pathAppOverrideCount: number;
  pathNonAppOverrideCount: number;
  containerDirectoryCount: number;
  containerDirectories: string[];
}

export interface OperationAuditRecord {
  batch_id: string;
  timestamp: string;
  operation_kind: 'organize_move' | 'organize_undo' | 'recycle_clean';
  source_path: string;
  target_path: string | null;
  is_dir: boolean;
  size_bytes: number;
  original_owner_label: string;
  status: 'succeeded' | 'skipped' | 'failed';
  detail: string;
}

export interface GitCatalogStateDto {
  catalogDir: string;
  cacheDir: string;
  gitAvailable: boolean;
  hasUncommitted: boolean;
  commits: GitCommitEntry[];
  snapshotDiff: SnapshotDiff;
  scopeConfig: ScanScopeConfig;
  availableDrives: LocalDriveInfo[];
  fastChannelStatus: FastChannelStatus;
  rulesSummary: RulesSummaryDto;
  recentAuditRecords: OperationAuditRecord[];
}

export interface BootstrapDto {
  appVersion: string;
  catalogDir: string;
  cacheDir: string;
  prefsDir: string;
  preferences: AppPreferences;
  scanStatus: ScanStatusDto;
  overview: OverviewDto | null;
  catalogState: GitCatalogStateDto;
  functionCategories: CategoryMetaDto[];
  nonAppCategories: NonAppCategoryMetaDto[];
  mcpConfigSnippet: string;
}

export interface ListAppsReq {
  functionCategory?: FunctionCategory | null;
  installSource?: InstallSource | null;
  query?: string;
  sortBy?: 'size_desc' | 'units_desc' | 'name_asc';
  offset?: number;
  limit?: number;
}

export interface ListAppsDto {
  items: AppListItemDto[];
  totalMatched: number;
  totalBytes: number;
  maxItemBytes: number;
  hasMore: boolean;
}

export type FolderGroupKind = 'apps' | 'mixed' | 'residue' | 'registry_only';

export interface FolderBucketDto {
  folderKey: string;
  folderPath: string;
  groupKind: FolderGroupKind;
  isCustomDirectory: boolean;
  appCount: number;
  residueCount: number;
  totalBytes: number;
}

export interface AppFolderGroupDto {
  folderKey: string;
  folderPath: string;
  groupKind: FolderGroupKind;
  isCustomDirectory: boolean;
  appCount: number;
  residueCount: number;
  appBytes: number;
  residueBytes: number;
  totalBytes: number;
  apps: AppListItemDto[];
  residueUnits: FileUnitListItemDto[];
}

export interface ListAppFoldersReq {
  kindFilter?: 'all' | 'apps' | 'residue' | 'custom';
  folderKey?: string | null;
  query?: string;
  sortBy?: 'size_desc' | 'count_desc' | 'path_asc';
}

export interface ListAppFoldersDto {
  groups: AppFolderGroupDto[];
  totalFolders: number;
  totalApps: number;
  totalResidueUnits: number;
  totalAppBytes: number;
  totalResidueBytes: number;
  maxItemBytes: number;
}

export interface ListFileUnitsReq {
  ownershipFilter?: 'all' | 'attributed' | 'non_app' | 'git_repos' | 'cleanup_candidates';
  nonAppCategory?: NonAppCategory | null;
  query?: string;
  sortBy?: 'size_desc' | 'files_desc' | 'name_asc' | 'modified_desc';
  offset?: number;
  limit?: number;
  includeDeepHits?: boolean;
}

export interface DeepSearchHitDto {
  volumeIdx: number;
  nodeId: number;
  name: string;
  fullPath: string;
  isDir: boolean;
  sizeBytes: number;
  ownerLabel: string;
  accentHex: string;
}

export interface ListFileUnitsDto {
  items: FileUnitListItemDto[];
  totalMatched: number;
  totalBytes: number;
  maxItemBytes: number;
  hasMore: boolean;
  deepHits: DeepSearchHitDto[];
}

export interface DiskTreeNodeDto {
  volumeIdx: number;
  nodeId: number;
  parentNodeId: number | null;
  name: string;
  fullPath: string;
  isDir: boolean;
  hasChildren: boolean;
  sizeBytes: number;
  fileCount: number;
  ratioOfParent: number;
  badgeText: string;
  badgeHex: string;
  jumpAppId: string | null;
  boundaryHint: string | null;
  isAccessDenied: boolean;
  isRecycleBin: boolean;
}

export interface DiskTreeChildrenDto {
  volumeIdx: number;
  parentNode: DiskTreeNodeDto | null;
  children: DiskTreeNodeDto[];
  totalChildren: number;
  hasMore: boolean;
}

export interface DiskTreeSearchDto {
  volumeIdx: number;
  query: string;
  hits: DiskTreeNodeDto[];
}

export interface LocatePathDto {
  found: boolean;
  volumeIdx: number;
  nodeId: number;
  ancestorIds: number[];
  message: string;
}

export interface RoleBreakdownDto {
  roleLabel: string;
  accentHex: string;
  bytes: number;
  ratio: number;
}

export interface OwnedUnitRowDto {
  id: string;
  name: string;
  path: string;
  sizeBytes: number;
  roleLabel: string;
  roleHex: string;
  confidence: number;
  evidence: string;
}

export interface CandidateAppDto {
  id: string;
  name: string;
  functionShortLabel: string;
  accentHex: string;
}

export interface AppOptimizationAdvice {
  uninstall_command_suggestion: string;
  winget_alternative: string | null;
  in_app_cleanup_guide: string | null;
  cross_drive_migration_advice: string | null;
}

export interface AppInspectorDto {
  id: string;
  name: string;
  version: string | null;
  publisher: string | null;
  installSourceLabel: string;
  functionCategory: FunctionCategory;
  functionLabel: string;
  accentHex: string;
  functionOverridden: boolean;
  functionReason: string;
  installLocation: string | null;
  executablePath: string | null;
  displayBytes: number;
  attributedBytes: number;
  estimatedRegistryBytes: number | null;
  attributedFileCount: number;
  attributedUnitCount: number;
  missingInstallDir: boolean;
  userNote: string | null;
  roleBreakdown: RoleBreakdownDto[];
  advice: AppOptimizationAdvice;
  ownedUnits: OwnedUnitRowDto[];
}

export interface FileSample {
  relative_path: string;
  size_bytes: number;
  extension: string;
}

export interface GitRepoInfo {
  branch: string;
  remote_url: string | null;
  is_dirty: boolean;
  last_commit_summary: string | null;
}

export interface FileUnitInspectorDto {
  id: string;
  name: string;
  path: string;
  isDir: boolean;
  rootLabel: string;
  sizeBytes: number;
  fileCount: number;
  dirCount: number;
  modifiedTimestamp: number | null;
  isGitRepo: boolean;
  gitInfo: GitRepoInfo | null;
  peProductName: string | null;
  peCompanyName: string | null;
  hasManualOverride: boolean;
  accentHex: string;
  ownerTitle: string;
  ownerDesc: string;
  ownerHint: string;
  linkedAppId: string | null;
  nonAppCategory: NonAppCategory | null;
  topFiles: FileSample[];
  candidateApps: CandidateAppDto[];
}

export interface TreeNodeInspectorDto {
  volumeIdx: number;
  nodeId: number;
  name: string;
  fullPath: string;
  isDir: boolean;
  sizeBytes: number;
  fileCount: number;
  dirCount: number;
  modifiedTimestamp: number | null;
  isAccessDenied: boolean;
  isRecycleBin: boolean;
  isContainerDir: boolean;
  hasManualOverride: boolean;
  accentHex: string;
  ownerTitle: string;
  ownerDesc: string;
  linkedAppId: string | null;
  nonAppCategory: NonAppCategory | null;
  boundaryLabel: string | null;
  fingerprintLabel: string | null;
  evidenceChain: string[];
  candidateApps: CandidateAppDto[];
}

export interface CleanupPlanItem {
  path: string;
  is_dir: boolean;
  size_bytes: number;
  file_count: number;
  risk_level: 'low_regenerable' | 'medium_review' | 'high_protected' | 'forbidden';
  risk_label: string;
  risk_code: string;
  owner_label: string;
  reason: string;
  review_hint: string;
  high_risk_override_reason: string | null;
  allowed: boolean;
  block_reason: string | null;
}

export interface CleanupPlan {
  plan_id: string;
  digest: string;
  created_at_unix: number;
  expires_at_unix: number;
  items: CleanupPlanItem[];
  allowed_count: number;
  blocked_count: number;
  estimated_reclaim_bytes: number;
}

export interface CleanupExecutionReport {
  batch_id: string;
  succeeded_count: number;
  skipped_count: number;
  failed_count: number;
  reclaimed_bytes: number;
  audit_commit: string | null;
  recovery_hint: string;
}

export interface CommitResultDto {
  commit: GitCommitEntry;
  catalogState: GitCatalogStateDto;
}

export interface ExportReportDto {
  exportPath: string;
}

export interface MutationRefreshDto {
  notice: string;
  overview: OverviewDto | null;
  catalogState: GitCatalogStateDto;
}
