import React, { useEffect, useState } from 'react';
import type { WinAtlasTransport } from '../transport/types';
import type {
  FileUnitListItemDto,
  ListFileUnitsDto,
  SelectedTarget,
} from '../types';
import { formatBytes, formatCount } from '../utils/format';

interface FilesViewProps {
  transport: WinAtlasTransport;
  revision: number;
  initialQuery?: string;
  selectedTarget: SelectedTarget | null;
  onSelectTarget: (target: SelectedTarget) => void;
  onContextMenuUnit?: (e: React.MouseEvent, unit: FileUnitListItemDto) => void;
  onContextMenuPath?: (e: React.MouseEvent, title: string, fullPath: string, allowCleanup?: boolean) => void;
}

const OWNERSHIP_FILTERS: Array<{
  id: 'all' | 'attributed' | 'non_app' | 'git_repos' | 'cleanup_candidates';
  label: string;
}> = [
  { id: 'all', label: '全部单元' },
  { id: 'attributed', label: '已归属应用' },
  { id: 'non_app', label: '非应用文件' },
  { id: 'git_repos', label: 'Git 仓库' },
  { id: 'cleanup_candidates', label: '清理候选' },
];

const SORT_OPTIONS: Array<{
  id: 'size_desc' | 'files_desc' | 'name_asc' | 'modified_desc';
  label: string;
}> = [
  { id: 'size_desc', label: '按空间' },
  { id: 'files_desc', label: '按文件数' },
  { id: 'name_asc', label: '按名称' },
  { id: 'modified_desc', label: '按时间' },
];

export const FilesView: React.FC<FilesViewProps> = ({
  transport,
  revision,
  initialQuery = '',
  selectedTarget,
  onSelectTarget,
  onContextMenuUnit,
  onContextMenuPath,
}) => {
  const [ownershipFilter, setOwnershipFilter] = useState<
    'all' | 'attributed' | 'non_app' | 'git_repos' | 'cleanup_candidates'
  >('all');
  const [sortBy, setSortBy] = useState<'size_desc' | 'files_desc' | 'name_asc' | 'modified_desc'>(
    'size_desc',
  );
  const [query, setQuery] = useState(initialQuery);
  const [limit, setLimit] = useState(250);
  const [data, setData] = useState<ListFileUnitsDto | null>(null);

  useEffect(() => {
    if (initialQuery) setQuery(initialQuery);
  }, [initialQuery]);

  useEffect(() => {
    let cancelled = false;
    void transport
      .listFileUnits({
        ownershipFilter,
        query: query.trim() || undefined,
        sortBy,
        offset: 0,
        limit,
        includeDeepHits: true,
      })
      .then((res) => {
        if (!cancelled) setData(res);
      });
    return () => {
      cancelled = true;
    };
  }, [transport, revision, ownershipFilter, sortBy, query, limit]);

  const selectedUnitId = selectedTarget?.kind === 'file_unit' ? selectedTarget.unitId : null;
  const selectedTreeKey =
    selectedTarget?.kind === 'tree_node'
      ? `${selectedTarget.volumeIdx}:${selectedTarget.nodeId}`
      : null;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%', minHeight: 0 }}>
      <div className="wa-pane-header">
        <div className="wa-pane-header-top">
          <div>
            <h2 className="wa-pane-title">全部文件与目录归属明细表</h2>
            <div className="wa-pane-subtitle">
              输入单个文件名或后缀（如 .pak / .exe / .blend）可同时触发跨卷百万级单文件即时反查
            </div>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <input
              className="wa-input"
              style={{ width: 250 }}
              placeholder="搜索路径、归属应用或单个文件名..."
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            {data && (
              <span className="wa-mono" style={{ fontSize: 12, color: 'var(--accent)', fontWeight: 600 }}>
                {data.totalMatched} 单元 · {formatBytes(data.totalBytes)}
              </span>
            )}
          </div>
        </div>

        <div className="wa-toolbar-row">
          <div className="wa-chip-group">
            {OWNERSHIP_FILTERS.map((opt) => (
              <button
                key={opt.id}
                type="button"
                className={`wa-chip ${ownershipFilter === opt.id ? 'is-active' : ''}`}
                onClick={() => setOwnershipFilter(opt.id)}
              >
                {opt.label}
              </button>
            ))}
          </div>

          <div className="wa-chip-group">
            {SORT_OPTIONS.map((opt) => (
              <button
                key={opt.id}
                type="button"
                className={`wa-chip ${sortBy === opt.id ? 'is-active' : ''}`}
                onClick={() => setSortBy(opt.id)}
              >
                {opt.label}
              </button>
            ))}
          </div>
        </div>
      </div>

      <div className="wa-list-scroll">
        {data && data.deepHits.length > 0 && (
          <section
            className="wa-card"
            style={{ borderColor: 'var(--accent)', padding: 11, marginBottom: 6 }}
          >
            <div className="wa-card-header">
              <span className="wa-card-title" style={{ fontSize: 12.5 }}>
                <span className="wa-dot" style={{ background: 'var(--accent)' }} />
                全盘单文件反查命中（{data.deepHits.length} 条，点击右侧查看完整归属证据链）
              </span>
              <span className="wa-badge is-info">跨卷即时反查</span>
            </div>
            <div
              style={{
                display: 'flex',
                flexDirection: 'column',
                gap: 4,
                maxHeight: 220,
                overflowY: 'auto',
              }}
            >
              {data.deepHits.map((hit) => {
                const key = `${hit.volumeIdx}:${hit.nodeId}`;
                return (
                  <button
                    key={key}
                    type="button"
                    className={`wa-row-card ${selectedTreeKey === key ? 'is-selected' : ''}`}
                    style={{ padding: '6px 9px' }}
                    onClick={() =>
                      onSelectTarget({
                        kind: 'tree_node',
                        volumeIdx: hit.volumeIdx,
                        nodeId: hit.nodeId,
                      })
                    }
                    onContextMenu={(e) => onContextMenuPath?.(e, hit.name, hit.fullPath, true)}
                  >
                    <div className="wa-row-main">
                      <div className="wa-row-top">
                        <span className="wa-dot" style={{ background: hit.accentHex }} />
                        <span className="wa-row-title" style={{ fontSize: 12.5 }}>
                          {hit.name}
                        </span>
                        <span className="wa-badge">{hit.isDir ? '目录' : '单文件'}</span>
                        <span
                          className="wa-badge"
                          style={{
                            color: hit.accentHex,
                            background: `color-mix(in srgb, ${hit.accentHex} 12%, transparent)`,
                          }}
                        >
                          {hit.ownerLabel}
                        </span>
                      </div>
                      <div className="wa-row-sub wa-mono">{hit.fullPath}</div>
                    </div>
                    <span className="wa-size-num">{formatBytes(hit.sizeBytes)}</span>
                  </button>
                );
              })}
            </div>
          </section>
        )}

        {!data || data.items.length === 0 ? (
          <div style={{ padding: 28, textAlign: 'center', color: 'var(--fg-muted)' }}>
            {data && data.deepHits.length > 0
              ? '顶层文件单元无匹配项，上方已列出全盘单文件反查命中。'
              : '当前筛选条件下没有匹配的目录或文件单元。'}
          </div>
        ) : (
          <>
            {data.items.map((unit) => (
              <button
                key={unit.id}
                type="button"
                className={`wa-row-card ${selectedUnitId === unit.id ? 'is-selected' : ''}`}
                onClick={() => onSelectTarget({ kind: 'file_unit', unitId: unit.id })}
                onContextMenu={(e) => onContextMenuUnit?.(e, unit)}
              >
                <div className="wa-row-main">
                  <div className="wa-row-top">
                    <span className="wa-dot" style={{ background: unit.accentHex }} />
                    <span className="wa-row-title">{unit.name}</span>
                    <span
                      className="wa-badge"
                      style={{
                        color: unit.accentHex,
                        background: `color-mix(in srgb, ${unit.accentHex} 12%, transparent)`,
                      }}
                    >
                      {unit.isAttributed ? unit.ownerLabel : `非应用 · ${unit.ownerLabel}`}
                    </span>
                    <span className="wa-badge">{unit.ownerSubLabel}</span>
                  </div>
                  <div className="wa-row-sub">
                    <span>{unit.rootLabel}</span>
                    <span className="wa-mono">{unit.path}</span>
                  </div>
                </div>
                <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexShrink: 0 }}>
                  <span className="wa-mono" style={{ fontSize: 11, color: 'var(--fg-muted)' }}>
                    {formatCount(unit.fileCount)} 文件 · {unit.confidence}%
                  </span>
                  <span className="wa-size-num" style={{ minWidth: 74, textAlign: 'right' }}>
                    {formatBytes(unit.sizeBytes)}
                  </span>
                </div>
              </button>
            ))}
            {data.hasMore && (
              <div style={{ textAlign: 'center', padding: 8 }}>
                <button
                  type="button"
                  className="wa-btn"
                  onClick={() => setLimit((n) => n + 250)}
                >
                  加载更多（已显示 {data.items.length} / {data.totalMatched}）
                </button>
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
};
