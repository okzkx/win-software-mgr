import React, { useState } from 'react';
import type {
  ActiveViewId,
  FolderBucketDto,
  FunctionCategory,
  NonAppCategory,
  OverviewDto,
} from '../types';
import { formatBytes } from '../utils/format';
import {
  IconApps,
  IconFolder,
  IconGit,
  IconOverview,
  IconTable,
  IconTree,
} from './Icons';

interface SidebarProps {
  width: number;
  activeView: ActiveViewId;
  appsGroupMode: 'folder' | 'function';
  selectedFolderKey: string | null;
  selectedFunction: FunctionCategory | null;
  selectedNonApp: NonAppCategory | null;
  overview: OverviewDto | null;
  gitCommitCount: number;
  onSelectView: (view: ActiveViewId) => void;
  onJumpFolder: (folderKey: string | null) => void;
  onJumpFunction: (cat: FunctionCategory | null) => void;
  onJumpNonApp: (cat: NonAppCategory | null) => void;
  onContextMenuFolderBucket?: (e: React.MouseEvent, bucket: FolderBucketDto) => void;
}

export const Sidebar: React.FC<SidebarProps> = ({
  width,
  activeView,
  appsGroupMode,
  selectedFolderKey,
  selectedFunction,
  selectedNonApp,
  overview,
  gitCommitCount,
  onSelectView,
  onJumpFolder,
  onJumpFunction,
  onJumpNonApp,
  onContextMenuFolderBucket,
}) => {
  const [showAllFolders, setShowAllFolders] = useState(false);

  const navItems: Array<{
    view: ActiveViewId;
    label: string;
    count: number;
    icon: React.ReactNode;
    onClick: () => void;
  }> = [
    {
      view: 'overview',
      label: '总览仪表盘',
      count: 0,
      icon: <IconOverview size={13} />,
      onClick: () => onSelectView('overview'),
    },
    {
      view: 'apps',
      label: '应用（文件夹 / 功能）',
      count: overview?.totalApps ?? 0,
      icon: <IconApps size={13} />,
      onClick: () => onJumpFolder(null),
    },
    {
      view: 'non_app',
      label: '非应用文件分类',
      count: overview?.totalNonAppUnits ?? 0,
      icon: <IconFolder size={13} />,
      onClick: () => onJumpNonApp(null),
    },
    {
      view: 'files',
      label: '全部文件归属表',
      count: overview?.totalFileUnits ?? 0,
      icon: <IconTable size={13} />,
      onClick: () => onSelectView('files'),
    },
    {
      view: 'tree',
      label: '全盘归属目录树',
      count: overview?.volumeCount ?? 0,
      icon: <IconTree size={13} />,
      onClick: () => onSelectView('tree'),
    },
    {
      view: 'git',
      label: 'Git 快照与范围',
      count: gitCommitCount,
      icon: <IconGit size={13} />,
      onClick: () => onSelectView('git'),
    },
  ];

  const folderBuckets = (overview?.folderBuckets ?? []).filter(
    (b) => b.groupKind !== 'registry_only',
  );
  const visibleFolders = showAllFolders ? folderBuckets : folderBuckets.slice(0, 10);

  return (
    <aside className="wa-sidebar" style={{ width }} aria-label="主导航与分类筛选">
      <div className="wa-nav-section">
        <div className="wa-nav-heading">工作视图</div>
        {navItems.map((item) => {
          const isActive =
            activeView === item.view &&
            !(item.view === 'apps' && (selectedFunction !== null || selectedFolderKey !== null)) &&
            !(item.view === 'non_app' && selectedNonApp !== null);
          return (
            <button
              key={item.view}
              type="button"
              className={`wa-nav-item ${isActive ? 'is-active' : ''}`}
              onClick={item.onClick}
            >
              <span className="wa-nav-item-label">
                {item.icon}
                <span>{item.label}</span>
              </span>
              {item.count > 0 && <span className="wa-nav-item-meta">{item.count}</span>}
            </button>
          );
        })}
      </div>

      {visibleFolders.length > 0 && (
        <div className="wa-nav-section">
          <div className="wa-nav-heading-row">
            <span className="wa-nav-heading" style={{ padding: 0 }}>
              按文件夹
            </span>
            {folderBuckets.length > 10 && (
              <button
                type="button"
                className="wa-nav-more-btn"
                onClick={() => setShowAllFolders((v) => !v)}
              >
                {showAllFolders ? '收起' : `全部 ${folderBuckets.length}`}
              </button>
            )}
          </div>
          {visibleFolders.map((bucket) => {
            const isActive =
              activeView === 'apps' &&
              appsGroupMode === 'folder' &&
              selectedFolderKey === bucket.folderKey;
            const dotColor =
              bucket.groupKind === 'residue'
                ? 'var(--st-danger)'
                : bucket.groupKind === 'mixed'
                  ? 'var(--st-warn)'
                  : 'var(--accent)';
            const metaText =
              bucket.appCount > 0 && bucket.residueCount > 0
                ? `${bucket.appCount}+${bucket.residueCount}`
                : bucket.residueCount > 0
                  ? `${bucket.residueCount}残留`
                  : String(bucket.appCount);

            return (
              <button
                key={bucket.folderKey}
                type="button"
                className={`wa-nav-item ${isActive ? 'is-active' : ''}`}
                onClick={() => onJumpFolder(bucket.folderKey)}
                onContextMenu={(e) => onContextMenuFolderBucket?.(e, bucket)}
                title={`${bucket.folderPath}（${bucket.appCount} 应用 / ${bucket.residueCount} 残留 · ${formatBytes(bucket.totalBytes)}）`}
              >
                <span className="wa-nav-item-label">
                  <span className="wa-dot" style={{ background: dotColor }} />
                  <span className="wa-mono" style={{ fontSize: 11.5 }}>
                    {bucket.folderPath}
                  </span>
                </span>
                <span
                  className="wa-nav-item-meta"
                  style={
                    bucket.groupKind === 'residue'
                      ? { color: 'var(--st-danger)' }
                      : undefined
                  }
                >
                  {metaText}
                </span>
              </button>
            );
          })}
        </div>
      )}

      {overview && overview.functionBuckets.length > 0 && (
        <div className="wa-nav-section">
          <div className="wa-nav-heading">功能领域</div>
          {overview.functionBuckets.map((bucket) => {
            const isActive =
              activeView === 'apps' &&
              appsGroupMode === 'function' &&
              selectedFunction === bucket.category;
            return (
              <button
                key={bucket.id}
                type="button"
                className={`wa-nav-item ${isActive ? 'is-active' : ''}`}
                onClick={() => onJumpFunction(bucket.category)}
              >
                <span className="wa-nav-item-label">
                  <span className="wa-dot" style={{ background: bucket.accentHex }} />
                  <span>{bucket.label}</span>
                </span>
                <span className="wa-nav-item-meta">{bucket.appCount}</span>
              </button>
            );
          })}
        </div>
      )}

      {overview && overview.nonAppBuckets.length > 0 && (
        <div className="wa-nav-section">
          <div className="wa-nav-heading">非应用文件分类</div>
          {overview.nonAppBuckets.map((bucket) => {
            const isActive = activeView === 'non_app' && selectedNonApp === bucket.category;
            return (
              <button
                key={bucket.id}
                type="button"
                className={`wa-nav-item ${isActive ? 'is-active' : ''}`}
                onClick={() => onJumpNonApp(bucket.category)}
              >
                <span className="wa-nav-item-label">
                  <span className="wa-dot" style={{ background: bucket.accentHex }} />
                  <span>{bucket.shortLabel}</span>
                </span>
                <span className="wa-nav-item-meta">{formatBytes(bucket.totalBytes)}</span>
              </button>
            );
          })}
        </div>
      )}
    </aside>
  );
};
