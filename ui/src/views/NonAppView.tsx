import React, { useEffect, useState } from 'react';
import type { WinAtlasTransport } from '../transport/types';
import type {
  FileUnitListItemDto,
  ListFileUnitsDto,
  NonAppBucketDto,
  NonAppCategory,
  NonAppCategoryMetaDto,
  SelectedTarget,
} from '../types';
import { formatBytes, formatCount } from '../utils/format';

interface NonAppViewProps {
  transport: WinAtlasTransport;
  revision: number;
  selectedCategory: NonAppCategory | null;
  nonAppCategories: NonAppCategoryMetaDto[];
  nonAppBuckets: NonAppBucketDto[];
  selectedTarget: SelectedTarget | null;
  onSelectCategory: (cat: NonAppCategory | null) => void;
  onSelectTarget: (target: SelectedTarget) => void;
  onContextMenuUnit?: (e: React.MouseEvent, unit: FileUnitListItemDto) => void;
}

const SORT_OPTIONS: Array<{
  id: 'size_desc' | 'files_desc' | 'name_asc' | 'modified_desc';
  label: string;
}> = [
  { id: 'size_desc', label: '按空间' },
  { id: 'files_desc', label: '按文件数' },
  { id: 'name_asc', label: '按名称' },
  { id: 'modified_desc', label: '按时间' },
];

export const NonAppView: React.FC<NonAppViewProps> = ({
  transport,
  revision,
  selectedCategory,
  nonAppCategories,
  nonAppBuckets,
  selectedTarget,
  onSelectCategory,
  onSelectTarget,
  onContextMenuUnit,
}) => {
  const [sortBy, setSortBy] = useState<'size_desc' | 'files_desc' | 'name_asc' | 'modified_desc'>(
    'size_desc',
  );
  const [query, setQuery] = useState('');
  const [limit, setLimit] = useState(250);
  const [data, setData] = useState<ListFileUnitsDto | null>(null);

  useEffect(() => {
    let cancelled = false;
    void transport
      .listFileUnits({
        ownershipFilter: 'non_app',
        nonAppCategory: selectedCategory,
        query: query.trim() || undefined,
        sortBy,
        offset: 0,
        limit,
        includeDeepHits: false,
      })
      .then((res) => {
        if (!cancelled) setData(res);
      });
    return () => {
      cancelled = true;
    };
  }, [transport, revision, selectedCategory, sortBy, query, limit]);

  const meta = selectedCategory
    ? nonAppCategories.find((c) => c.id === selectedCategory)
    : null;
  const selectedUnitId = selectedTarget?.kind === 'file_unit' ? selectedTarget.unitId : null;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%', minHeight: 0 }}>
      <div className="wa-pane-header">
        <div className="wa-pane-header-top">
          <div>
            <h2 className="wa-pane-title">
              {meta ? `非应用分类 · ${meta.label}` : '全部非应用文件与目录（11 类语义分类）'}
            </h2>
            <div className="wa-pane-subtitle">
              {meta
                ? `${meta.description} · ${meta.cleanabilityHint}`
                : '不属于任何当前已安装应用的残留目录、安装包、源码/Git 仓库、文档、素材与缓存'}
            </div>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <input
              className="wa-input"
              style={{ width: 210 }}
              placeholder="筛选名称、路径或原因..."
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            {data && (
              <span className="wa-mono" style={{ fontSize: 12, color: 'var(--st-warn)', fontWeight: 600 }}>
                {data.totalMatched} 项 · {formatBytes(data.totalBytes)}
              </span>
            )}
          </div>
        </div>

        <div className="wa-toolbar-row">
          <div className="wa-chip-group">
            <button
              type="button"
              className={`wa-chip ${selectedCategory === null ? 'is-active' : ''}`}
              onClick={() => onSelectCategory(null)}
            >
              全部
            </button>
            {nonAppBuckets.map((bucket) => (
              <button
                key={bucket.id}
                type="button"
                className={`wa-chip ${selectedCategory === bucket.category ? 'is-active' : ''}`}
                onClick={() => onSelectCategory(bucket.category)}
              >
                <span className="wa-dot" style={{ width: 6, height: 6, background: bucket.accentHex }} />
                <span>
                  {bucket.shortLabel} ({bucket.unitCount})
                </span>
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
        {!data || data.items.length === 0 ? (
          <div style={{ padding: 28, textAlign: 'center', color: 'var(--fg-muted)' }}>
            当前分类下没有匹配的非应用文件或目录。
          </div>
        ) : (
          <>
            {data.items.map((unit) => {
              const ratio = Math.min(100, Math.max(2, (unit.sizeBytes / data.maxItemBytes) * 100));
              const kindBadge = unit.isGitRepo ? 'Git 仓库' : unit.isDir ? '目录' : '文件';
              return (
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
                        {unit.ownerSubLabel}
                      </span>
                      <span className="wa-badge">{kindBadge}</span>
                      <span className="wa-badge">{unit.rootLabel}</span>
                    </div>
                    <div className="wa-row-sub">
                      <span>{unit.ownerReason}</span>
                      <span className="wa-mono">{unit.path}</span>
                    </div>
                  </div>
                  <div className="wa-row-right">
                    <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                      <span className="wa-mono" style={{ fontSize: 11, color: 'var(--fg-muted)' }}>
                        {formatCount(unit.fileCount)} 文件 · {unit.confidence}%
                      </span>
                      <span className="wa-size-num" style={{ minWidth: 74, textAlign: 'right' }}>
                        {formatBytes(unit.sizeBytes)}
                      </span>
                    </div>
                    <div className="wa-micro-bar" style={{ width: 118 }}>
                      <div
                        className="wa-micro-bar-fill"
                        style={{ width: `${ratio}%`, background: unit.accentHex }}
                      />
                    </div>
                  </div>
                </button>
              );
            })}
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
