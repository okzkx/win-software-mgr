import React, { useCallback, useEffect, useState } from 'react';
import { AppIcon } from '../components/AppIcon';
import { IconFolder, IconTrash } from '../components/Icons';
import { SmoothCollapsible } from '../components/SmoothCollapsible';
import type { WinAtlasTransport } from '../transport/types';
import type {
  AppFolderGroupDto,
  AppListItemDto,
  CategoryMetaDto,
  FileUnitListItemDto,
  FunctionCategory,
  InstallSource,
  ListAppFoldersDto,
  ListAppsDto,
  SelectedTarget,
} from '../types';
import { formatBytes } from '../utils/format';

export type AppsGroupMode = 'folder' | 'function';
type FolderKindFilter = 'all' | 'apps' | 'residue' | 'custom';
type FolderSortBy = 'size_desc' | 'count_desc' | 'path_asc';

/** 多文件夹总览下每张卡片首批渲染上限，避免单目录上百项残留拖慢首屏与手风琴切换 */
const DEFAULT_FOLDER_APP_LIMIT = 15;
const DEFAULT_FOLDER_RESIDUE_LIMIT = 10;

interface AppsViewProps {
  transport: WinAtlasTransport;
  revision: number;
  groupMode: AppsGroupMode;
  selectedFolderKey: string | null;
  selectedFunction: FunctionCategory | null;
  functionCategories: CategoryMetaDto[];
  selectedTarget: SelectedTarget | null;
  canPickDirectory: boolean;
  onChangeGroupMode: (mode: AppsGroupMode) => void;
  onSelectTarget: (target: SelectedTarget) => void;
  onClearFolder: () => void;
  onClearFunction: () => void;
  onRevealPath: (path: string) => void;
  onPreviewCleanup: (paths: string[]) => Promise<void>;
  onAddCustomDir: (path: string) => Promise<void>;
  onRemoveCustomDir: (path: string) => Promise<void>;
  onPickDirectory: () => Promise<string | null>;
  onContextMenuApp?: (e: React.MouseEvent, app: AppListItemDto) => void;
  onContextMenuFolder?: (e: React.MouseEvent, group: AppFolderGroupDto) => void;
  onContextMenuResidue?: (e: React.MouseEvent, unit: FileUnitListItemDto) => void;
}

const SOURCE_OPTIONS: Array<{ id: InstallSource | null; label: string }> = [
  { id: null, label: '全部来源' },
  { id: 'registry_system', label: '系统安装' },
  { id: 'registry_user', label: '用户安装' },
  { id: 'store_package', label: '商店应用' },
  { id: 'portable', label: '便携绿色' },
  { id: 'package_manager', label: '包管理器' },
  { id: 'git_cloned', label: 'Git 工具' },
];

const FUNC_SORT_OPTIONS: Array<{ id: 'size_desc' | 'units_desc' | 'name_asc'; label: string }> = [
  { id: 'size_desc', label: '按空间' },
  { id: 'units_desc', label: '按归属项' },
  { id: 'name_asc', label: '按名称' },
];

const FOLDER_FILTER_OPTIONS: Array<{ id: FolderKindFilter; label: string }> = [
  { id: 'all', label: '全部文件夹' },
  { id: 'apps', label: '应用文件夹' },
  { id: 'residue', label: '含残留文件夹' },
  { id: 'custom', label: '自定义文件夹' },
];

const FOLDER_SORT_OPTIONS: Array<{ id: FolderSortBy; label: string }> = [
  { id: 'size_desc', label: '按空间' },
  { id: 'count_desc', label: '按数量' },
  { id: 'path_asc', label: '按路径' },
];

interface AppRowItemProps {
  transport: WinAtlasTransport;
  revision: number;
  app: AppListItemDto;
  maxBytes: number;
  folderPrefix?: string;
  isSelected: boolean;
  onSelectTarget: (target: SelectedTarget) => void;
  onContextMenuApp?: (e: React.MouseEvent, app: AppListItemDto) => void;
}

const AppRowItem: React.FC<AppRowItemProps> = React.memo(
  ({
    transport,
    revision,
    app,
    maxBytes,
    folderPrefix,
    isSelected,
    onSelectTarget,
    onContextMenuApp,
  }) => {
    const ratio = Math.min(100, Math.max(2, (app.displayBytes / Math.max(1, maxBytes)) * 100));
    const displaySubPath = (() => {
      const raw = app.installLocation || app.executablePath;
      if (!raw) return '仅注册表记录';
      if (folderPrefix && raw.toLowerCase().startsWith(`${folderPrefix.toLowerCase()}\\`)) {
        return raw.slice(folderPrefix.length + 1);
      }
      return raw;
    })();

    return (
      <button
        type="button"
        className={`wa-row-card ${isSelected ? 'is-selected' : ''}`}
        onClick={() => onSelectTarget({ kind: 'app', appId: app.id })}
        onContextMenu={(e) => onContextMenuApp?.(e, app)}
      >
        <div className="wa-row-main">
          <div className="wa-row-top">
            <AppIcon
              transport={transport}
              revision={revision}
              appId={app.id}
              name={app.name}
              accentHex={app.accentHex}
              size={24}
            />
            <span className="wa-row-title">{app.name}</span>
            {app.version && (
              <span className="wa-mono" style={{ fontSize: 10.5, color: 'var(--fg-muted)' }}>
                v{app.version}
              </span>
            )}
            <span
              className="wa-badge"
              style={{
                color: app.accentHex,
                background: `color-mix(in srgb, ${app.accentHex} 12%, transparent)`,
              }}
            >
              {app.functionShortLabel}
            </span>
            <span className="wa-badge">{app.installSourceLabel}</span>
            {app.functionOverridden && <span className="wa-badge is-ok">已手动归类</span>}
            {app.missingInstallDir && <span className="wa-badge is-danger">目录已失效</span>}
          </div>
          <div className="wa-row-sub">
            {app.publisher && <span>{app.publisher}</span>}
            <span className="wa-mono" title={app.installLocation || app.executablePath || undefined}>
              {displaySubPath}
            </span>
          </div>
        </div>

        <div className="wa-row-right">
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <span className="wa-mono" style={{ fontSize: 11, color: 'var(--fg-muted)' }}>
              {app.attributedUnitCount} 单元
            </span>
            <span className="wa-size-num" style={{ minWidth: 74, textAlign: 'right' }}>
              {formatBytes(app.displayBytes)}
            </span>
          </div>
          <div className="wa-micro-bar" style={{ width: 118 }}>
            <div
              className="wa-micro-bar-fill"
              style={{ width: `${ratio}%`, background: app.accentHex }}
            />
          </div>
        </div>
      </button>
    );
  },
);

interface ResidueRowItemProps {
  unit: FileUnitListItemDto;
  maxBytes: number;
  isSelected: boolean;
  onSelectTarget: (target: SelectedTarget) => void;
  onPreviewCleanup: (paths: string[]) => Promise<void>;
  onContextMenuResidue?: (e: React.MouseEvent, unit: FileUnitListItemDto) => void;
}

const ResidueRowItem: React.FC<ResidueRowItemProps> = React.memo(
  ({
    unit,
    maxBytes,
    isSelected,
    onSelectTarget,
    onPreviewCleanup,
    onContextMenuResidue,
  }) => {
    const ratio = Math.min(100, Math.max(2, (unit.sizeBytes / Math.max(1, maxBytes)) * 100));
    return (
      <div
        role="button"
        tabIndex={0}
        className={`wa-row-card wa-residue-row ${isSelected ? 'is-selected' : ''}`}
        onClick={() => onSelectTarget({ kind: 'file_unit', unitId: unit.id })}
        onKeyDown={(e) => {
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            onSelectTarget({ kind: 'file_unit', unitId: unit.id });
          }
        }}
        onContextMenu={(e) => onContextMenuResidue?.(e, unit)}
      >
        <div className="wa-row-main">
          <div className="wa-row-top">
            <span className="wa-residue-icon" aria-hidden="true">
              <IconFolder size={13} />
            </span>
            <span className="wa-row-title">{unit.name}</span>
            <span className="wa-badge is-danger">孤立残留</span>
          </div>
          <div className="wa-row-sub">
            <span className="wa-mono" title={unit.path}>
              {unit.path}
            </span>
            <span>{unit.ownerReason}</span>
          </div>
        </div>

        <div className="wa-row-right">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <button
              type="button"
              className="wa-btn wa-btn-sm wa-btn-danger"
              onClick={(e) => {
                e.stopPropagation();
                void onPreviewCleanup([unit.path]);
              }}
              title="生成两阶段安全清理预览（移入 Windows 回收站）"
            >
              <IconTrash size={11} />
              <span>清理预览</span>
            </button>
            <span
              className="wa-size-num"
              style={{ minWidth: 74, textAlign: 'right', color: 'var(--st-danger)' }}
            >
              {formatBytes(unit.sizeBytes)}
            </span>
          </div>
          <div className="wa-micro-bar" style={{ width: 118 }}>
            <div
              className="wa-micro-bar-fill"
              style={{ width: `${ratio}%`, background: 'var(--st-danger)' }}
            />
          </div>
        </div>
      </div>
    );
  },
);

interface FolderCardProps {
  transport: WinAtlasTransport;
  revision: number;
  group: AppFolderGroupDto;
  maxItemBytes: number;
  isOpen: boolean;
  showAllItems: boolean;
  selectedAppId: string | null;
  selectedUnitId: string | null;
  onToggle: (folderKey: string) => void;
  onSelectTarget: (target: SelectedTarget) => void;
  onRevealPath: (path: string) => void;
  onPreviewCleanup: (paths: string[]) => Promise<void>;
  onRemoveCustomDir: (path: string) => Promise<void>;
  onContextMenuApp?: (e: React.MouseEvent, app: AppListItemDto) => void;
  onContextMenuFolder?: (e: React.MouseEvent, group: AppFolderGroupDto) => void;
  onContextMenuResidue?: (e: React.MouseEvent, unit: FileUnitListItemDto) => void;
}

/**
 * 独立 memo 化的文件夹分组卡片：
 * 折叠/展开某一张目录卡片或选中其中某一行时，仅重渲染受影响的该张卡片，绝不牵连其余十余个目录的数百行 DOM。
 */
const FolderCard: React.FC<FolderCardProps> = React.memo(
  ({
    transport,
    revision,
    group,
    maxItemBytes,
    isOpen,
    showAllItems,
    selectedAppId,
    selectedUnitId,
    onToggle,
    onSelectTarget,
    onRevealPath,
    onPreviewCleanup,
    onRemoveCustomDir,
    onContextMenuApp,
    onContextMenuFolder,
    onContextMenuResidue,
  }) => {
    const [showAllApps, setShowAllApps] = useState(false);
    const [showAllResidues, setShowAllResidues] = useState(false);
    const isRealDir = group.groupKind !== 'registry_only';

    const visibleApps =
      showAllItems || showAllApps || group.apps.length <= DEFAULT_FOLDER_APP_LIMIT
        ? group.apps
        : group.apps.slice(0, DEFAULT_FOLDER_APP_LIMIT);
    const hiddenAppCount = group.apps.length - visibleApps.length;

    const visibleResidues =
      showAllItems || showAllResidues || group.residueUnits.length <= DEFAULT_FOLDER_RESIDUE_LIMIT
        ? group.residueUnits
        : group.residueUnits.slice(0, DEFAULT_FOLDER_RESIDUE_LIMIT);
    const hiddenResidueCount = group.residueUnits.length - visibleResidues.length;

    return (
      <section
        className={`wa-folder-card ${group.groupKind === 'residue' ? 'is-residue-only' : ''} ${
          isOpen ? '' : 'is-collapsed'
        }`}
        onContextMenu={(e) => onContextMenuFolder?.(e, group)}
      >
        <div
          role="button"
          tabIndex={0}
          className="wa-folder-header"
          aria-expanded={isOpen}
          onClick={() => onToggle(group.folderKey)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              onToggle(group.folderKey);
            }
          }}
        >
          <div className="wa-folder-header-left">
            <span className={`wa-chevron ${isOpen ? 'is-open' : ''}`} aria-hidden="true">
              ▸
            </span>
            <span
              className={`wa-folder-icon ${group.groupKind === 'residue' ? 'is-residue' : ''}`}
              aria-hidden="true"
            >
              <IconFolder size={14} />
            </span>
            <span className="wa-folder-path wa-mono" title={group.folderPath}>
              {group.folderPath}
            </span>
            {group.appCount > 0 && <span className="wa-badge">{group.appCount} 应用</span>}
            {group.residueCount > 0 && (
              <span className="wa-badge is-danger">{group.residueCount} 残留</span>
            )}
            {group.isCustomDirectory && <span className="wa-badge is-info">自定义</span>}
          </div>

          <div className="wa-folder-header-right">
            {isRealDir && (
              <button
                type="button"
                className="wa-btn wa-btn-sm wa-btn-subtle"
                onClick={(e) => {
                  e.stopPropagation();
                  onRevealPath(group.folderPath);
                }}
                title="在资源管理器中打开此文件夹"
              >
                打开目录
              </button>
            )}
            {group.isCustomDirectory && (
              <button
                type="button"
                className="wa-btn wa-btn-sm wa-btn-subtle"
                onClick={(e) => {
                  e.stopPropagation();
                  void onRemoveCustomDir(group.folderPath);
                }}
                title="从自定义扫描目录列表中移除（不删除磁盘文件）"
              >
                移除
              </button>
            )}
            <span className="wa-size-num" style={{ minWidth: 74, textAlign: 'right' }}>
              {formatBytes(group.totalBytes)}
            </span>
          </div>
        </div>

        <SmoothCollapsible open={isOpen}>
          <div className="wa-folder-body">
            {visibleApps.map((app) => (
              <AppRowItem
                key={app.id}
                transport={transport}
                revision={revision}
                app={app}
                maxBytes={maxItemBytes}
                folderPrefix={isRealDir ? group.folderPath : undefined}
                isSelected={selectedAppId === app.id}
                onSelectTarget={onSelectTarget}
                onContextMenuApp={onContextMenuApp}
              />
            ))}

            {hiddenAppCount > 0 && (
              <button
                type="button"
                className="wa-btn wa-btn-sm wa-btn-subtle wa-folder-more-btn"
                onClick={() => setShowAllApps(true)}
              >
                展开其余 {hiddenAppCount} 个应用（共 {group.apps.length} 个）
              </button>
            )}

            {visibleResidues.length > 0 && (
              <>
                {group.apps.length > 0 && (
                  <div className="wa-residue-divider">
                    <span>
                      同目录孤立残留（{group.residueCount} 项 · {formatBytes(group.residueBytes)}）
                    </span>
                  </div>
                )}
                {visibleResidues.map((unit) => (
                  <ResidueRowItem
                    key={unit.id}
                    unit={unit}
                    maxBytes={maxItemBytes}
                    isSelected={selectedUnitId === unit.id}
                    onSelectTarget={onSelectTarget}
                    onPreviewCleanup={onPreviewCleanup}
                    onContextMenuResidue={onContextMenuResidue}
                  />
                ))}
                {hiddenResidueCount > 0 && (
                  <button
                    type="button"
                    className="wa-btn wa-btn-sm wa-btn-subtle wa-folder-more-btn"
                    onClick={() => setShowAllResidues(true)}
                  >
                    展开其余 {hiddenResidueCount} 项残留（共 {group.residueUnits.length} 项）
                  </button>
                )}
              </>
            )}

            {group.apps.length === 0 && group.residueUnits.length === 0 && (
              <div className="wa-folder-empty">
                当前目录内暂未扫描到应用或残留，可点击顶栏「重新扫描」更新索引。
              </div>
            )}
          </div>
        </SmoothCollapsible>
      </section>
    );
  },
);

export const AppsView: React.FC<AppsViewProps> = ({
  transport,
  revision,
  groupMode,
  selectedFolderKey,
  selectedFunction,
  functionCategories,
  selectedTarget,
  canPickDirectory,
  onChangeGroupMode,
  onSelectTarget,
  onClearFolder,
  onClearFunction,
  onRevealPath,
  onPreviewCleanup,
  onAddCustomDir,
  onRemoveCustomDir,
  onPickDirectory,
  onContextMenuApp,
  onContextMenuFolder,
  onContextMenuResidue,
}) => {
  // 按功能视图状态
  const [sourceFilter, setSourceFilter] = useState<InstallSource | null>(null);
  const [funcSortBy, setFuncSortBy] = useState<'size_desc' | 'units_desc' | 'name_asc'>('size_desc');
  const [funcLimit, setFuncLimit] = useState(250);
  const [funcData, setFuncData] = useState<ListAppsDto | null>(null);

  // 按文件夹视图状态
  const [folderFilter, setFolderFilter] = useState<FolderKindFilter>('all');
  const [folderSortBy, setFolderSortBy] = useState<FolderSortBy>('size_desc');
  const [folderData, setFolderData] = useState<ListAppFoldersDto | null>(null);
  const [collapsedFolders, setCollapsedFolders] = useState<Record<string, boolean>>({});
  const [addingFolderOpen, setAddingFolderOpen] = useState(false);
  const [customDirDraft, setCustomDirDraft] = useState('');
  const [addingBusy, setAddingBusy] = useState(false);

  const [query, setQuery] = useState('');
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    if (groupMode === 'folder') {
      void transport
        .listAppFolders({
          kindFilter: selectedFolderKey ? 'all' : folderFilter,
          folderKey: selectedFolderKey,
          query: query.trim() || undefined,
          sortBy: folderSortBy,
        })
        .then((res) => {
          if (!cancelled) setFolderData(res);
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    } else {
      void transport
        .listApps({
          functionCategory: selectedFunction,
          installSource: sourceFilter,
          query: query.trim() || undefined,
          sortBy: funcSortBy,
          offset: 0,
          limit: funcLimit,
        })
        .then((res) => {
          if (!cancelled) setFuncData(res);
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    }
    return () => {
      cancelled = true;
    };
  }, [
    transport,
    revision,
    groupMode,
    selectedFolderKey,
    folderFilter,
    folderSortBy,
    selectedFunction,
    sourceFilter,
    funcSortBy,
    funcLimit,
    query,
  ]);

  const handleToggleFolder = useCallback((folderKey: string) => {
    setCollapsedFolders((prev) => ({
      ...prev,
      [folderKey]: !prev[folderKey],
    }));
  }, []);

  const selectedAppId = selectedTarget?.kind === 'app' ? selectedTarget.appId : null;
  const selectedUnitId = selectedTarget?.kind === 'file_unit' ? selectedTarget.unitId : null;
  const funcMeta = selectedFunction
    ? functionCategories.find((c) => c.id === selectedFunction)
    : null;
  const focusedFolder =
    selectedFolderKey && folderData
      ? folderData.groups.find((g) => g.folderKey === selectedFolderKey) ?? null
      : null;
  const showAllInGroup = Boolean(selectedFolderKey || query.trim());

  const allExpanded =
    Boolean(folderData && folderData.groups.length > 0) &&
    folderData!.groups.every((g) => !collapsedFolders[g.folderKey]);

  const toggleAllFolders = () => {
    if (!folderData) return;
    if (allExpanded) {
      const next: Record<string, boolean> = {};
      for (const g of folderData.groups) {
        next[g.folderKey] = true;
      }
      setCollapsedFolders(next);
    } else {
      setCollapsedFolders({});
    }
  };

  const handleQuickAddFolder = async () => {
    if (canPickDirectory) {
      const picked = await onPickDirectory();
      if (picked) {
        setAddingBusy(true);
        try {
          await onAddCustomDir(picked);
        } finally {
          setAddingBusy(false);
        }
      }
    } else {
      setAddingFolderOpen((v) => !v);
    }
  };

  const handleSubmitInlineFolder = async () => {
    const trimmed = customDirDraft.trim();
    if (!trimmed) return;
    setAddingBusy(true);
    try {
      await onAddCustomDir(trimmed);
      setCustomDirDraft('');
      setAddingFolderOpen(false);
    } finally {
      setAddingBusy(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%', minHeight: 0 }}>
      <div className="wa-pane-header">
        <div className="wa-pane-header-top">
          <div style={{ minWidth: 0 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
              <div className="wa-seg-control" role="tablist" aria-label="应用分组方式">
                <button
                  type="button"
                  role="tab"
                  aria-selected={groupMode === 'folder'}
                  className={`wa-seg-btn ${groupMode === 'folder' ? 'is-active' : ''}`}
                  onClick={() => onChangeGroupMode('folder')}
                >
                  按文件夹
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={groupMode === 'function'}
                  className={`wa-seg-btn ${groupMode === 'function' ? 'is-active' : ''}`}
                  onClick={() => onChangeGroupMode('function')}
                >
                  按功能
                </button>
              </div>

              <h2 className="wa-pane-title">
                {groupMode === 'folder' ? (
                  focusedFolder ? (
                    <>
                      <span className="wa-mono" style={{ fontSize: 13.5 }}>
                        {focusedFolder.folderPath}
                      </span>
                      <button
                        type="button"
                        className="wa-btn wa-btn-sm wa-btn-subtle"
                        onClick={onClearFolder}
                      >
                        查看全部文件夹
                      </button>
                    </>
                  ) : (
                    '按文件夹分类应用与残留'
                  )
                ) : funcMeta ? (
                  <>
                    功能领域 · {funcMeta.label}
                    <button
                      type="button"
                      className="wa-btn wa-btn-sm wa-btn-subtle"
                      onClick={onClearFunction}
                    >
                      查看全部领域
                    </button>
                  </>
                ) : (
                  '按功能分类应用'
                )}
              </h2>
            </div>

            <div className="wa-pane-subtitle">
              {groupMode === 'folder'
                ? '按真实文件夹路径列出各目录内的应用与卸载残留；可随时添加自己的应用目录纳入扫描'
                : funcMeta
                  ? funcMeta.description
                  : '按 12 大功能领域查看已识别应用及归属文件占用'}
            </div>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <input
              className="wa-input"
              style={{ width: 224 }}
              placeholder={
                groupMode === 'folder'
                  ? '筛选文件夹路径、应用名或残留...'
                  : '筛选应用名、发行商或路径...'
              }
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            {groupMode === 'folder' && (
              <>
                <button
                  type="button"
                  className="wa-btn wa-btn-sm"
                  disabled={addingBusy}
                  onClick={() => void handleQuickAddFolder()}
                  title="添加自定义应用文件夹（如 D:\Workspace\GithubSelf）并立即扫描"
                >
                  + 添加文件夹
                </button>
                {folderData && folderData.groups.length > 1 && (
                  <button
                    type="button"
                    className="wa-btn wa-btn-sm wa-btn-subtle"
                    onClick={toggleAllFolders}
                  >
                    {allExpanded ? '全部折叠' : '全部展开'}
                  </button>
                )}
              </>
            )}
            {groupMode === 'folder' && folderData && (
              <span className="wa-mono" style={{ fontSize: 12, color: 'var(--accent)', fontWeight: 600 }}>
                {folderData.totalFolders} 目录 · {folderData.totalApps} 应用
                {folderData.totalResidueUnits > 0 ? ` · ${folderData.totalResidueUnits} 残留` : ''}
              </span>
            )}
            {groupMode === 'function' && funcData && (
              <span className="wa-mono" style={{ fontSize: 12, color: 'var(--accent)', fontWeight: 600 }}>
                {funcData.totalMatched} 应用 · {formatBytes(funcData.totalBytes)}
              </span>
            )}
          </div>
        </div>

        {groupMode === 'folder' && addingFolderOpen && (
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <input
              className="wa-input"
              style={{ flex: 1 }}
              placeholder="输入要归类展示的文件夹路径（例如 D:\Workspace\GithubSelf 或 D:\Workspace\Github）"
              value={customDirDraft}
              onChange={(e) => setCustomDirDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void handleSubmitInlineFolder();
              }}
            />
            <button
              type="button"
              className="wa-btn wa-btn-sm wa-btn-primary"
              disabled={addingBusy || !customDirDraft.trim()}
              onClick={() => void handleSubmitInlineFolder()}
            >
              添加并扫描
            </button>
            <button
              type="button"
              className="wa-btn wa-btn-sm wa-btn-subtle"
              onClick={() => setAddingFolderOpen(false)}
            >
              取消
            </button>
          </div>
        )}

        <div className="wa-toolbar-row">
          {groupMode === 'folder' ? (
            <>
              <div className="wa-chip-group">
                {FOLDER_FILTER_OPTIONS.map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    className={`wa-chip ${!selectedFolderKey && folderFilter === opt.id ? 'is-active' : ''}`}
                    onClick={() => {
                      if (selectedFolderKey) onClearFolder();
                      setFolderFilter(opt.id);
                    }}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
              <div className="wa-chip-group">
                {FOLDER_SORT_OPTIONS.map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    className={`wa-chip ${folderSortBy === opt.id ? 'is-active' : ''}`}
                    onClick={() => setFolderSortBy(opt.id)}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            </>
          ) : (
            <>
              <div className="wa-chip-group">
                {SOURCE_OPTIONS.map((opt) => (
                  <button
                    key={opt.label}
                    type="button"
                    className={`wa-chip ${sourceFilter === opt.id ? 'is-active' : ''}`}
                    onClick={() => setSourceFilter(opt.id)}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
              <div className="wa-chip-group">
                {FUNC_SORT_OPTIONS.map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    className={`wa-chip ${funcSortBy === opt.id ? 'is-active' : ''}`}
                    onClick={() => setFuncSortBy(opt.id)}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            </>
          )}
        </div>
      </div>

      <div className="wa-list-scroll">
        {groupMode === 'folder' ? (
          loading && !folderData ? (
            <div style={{ padding: 24, textAlign: 'center', color: 'var(--fg-muted)' }}>
              正在按文件夹整理应用与残留...
            </div>
          ) : !folderData || folderData.groups.length === 0 ? (
            <div style={{ padding: 28, textAlign: 'center', color: 'var(--fg-muted)' }}>
              当前筛选条件下没有匹配的文件夹，试试切换筛选标签或点击「+ 添加文件夹」。
            </div>
          ) : (
            folderData.groups.map((group) => {
              const isOpen = !collapsedFolders[group.folderKey];
              const scopedAppId =
                selectedAppId && group.apps.some((a) => a.id === selectedAppId)
                  ? selectedAppId
                  : null;
              const scopedUnitId =
                selectedUnitId && group.residueUnits.some((u) => u.id === selectedUnitId)
                  ? selectedUnitId
                  : null;

              return (
                <FolderCard
                  key={group.folderKey}
                  transport={transport}
                  revision={revision}
                  group={group}
                  maxItemBytes={folderData.maxItemBytes}
                  isOpen={isOpen}
                  showAllItems={showAllInGroup}
                  selectedAppId={scopedAppId}
                  selectedUnitId={scopedUnitId}
                  onToggle={handleToggleFolder}
                  onSelectTarget={onSelectTarget}
                  onRevealPath={onRevealPath}
                  onPreviewCleanup={onPreviewCleanup}
                  onRemoveCustomDir={onRemoveCustomDir}
                  onContextMenuApp={onContextMenuApp}
                  onContextMenuFolder={onContextMenuFolder}
                  onContextMenuResidue={onContextMenuResidue}
                />
              );
            })
          )
        ) : loading && !funcData ? (
          <div style={{ padding: 24, textAlign: 'center', color: 'var(--fg-muted)' }}>
            正在加载应用清单...
          </div>
        ) : !funcData || funcData.items.length === 0 ? (
          <div style={{ padding: 28, textAlign: 'center', color: 'var(--fg-muted)' }}>
            当前筛选条件下没有匹配的应用，试试清空搜索词或切换功能领域。
          </div>
        ) : (
          <>
            {funcData.items.map((app) => (
              <AppRowItem
                key={app.id}
                transport={transport}
                revision={revision}
                app={app}
                maxBytes={funcData.maxItemBytes}
                isSelected={selectedAppId === app.id}
                onSelectTarget={onSelectTarget}
                onContextMenuApp={onContextMenuApp}
              />
            ))}
            {funcData.hasMore && (
              <div style={{ textAlign: 'center', padding: 8 }}>
                <button
                  type="button"
                  className="wa-btn"
                  onClick={() => setFuncLimit((n) => n + 250)}
                >
                  加载更多（已显示 {funcData.items.length} / {funcData.totalMatched}）
                </button>
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
};
