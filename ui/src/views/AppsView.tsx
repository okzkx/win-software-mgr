import React, { useEffect, useState } from 'react';
import { AppIcon } from '../components/AppIcon';
import type { WinAtlasTransport } from '../transport/types';
import type {
  CategoryMetaDto,
  FunctionCategory,
  InstallSource,
  ListAppsDto,
  SelectedTarget,
} from '../types';
import { formatBytes } from '../utils/format';

interface AppsViewProps {
  transport: WinAtlasTransport;
  revision: number;
  selectedFunction: FunctionCategory | null;
  functionCategories: CategoryMetaDto[];
  selectedTarget: SelectedTarget | null;
  onSelectTarget: (target: SelectedTarget) => void;
  onClearFunction: () => void;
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

const SORT_OPTIONS: Array<{ id: 'size_desc' | 'units_desc' | 'name_asc'; label: string }> = [
  { id: 'size_desc', label: '按空间' },
  { id: 'units_desc', label: '按归属项' },
  { id: 'name_asc', label: '按名称' },
];

export const AppsView: React.FC<AppsViewProps> = ({
  transport,
  revision,
  selectedFunction,
  functionCategories,
  selectedTarget,
  onSelectTarget,
  onClearFunction,
}) => {
  const [sourceFilter, setSourceFilter] = useState<InstallSource | null>(null);
  const [sortBy, setSortBy] = useState<'size_desc' | 'units_desc' | 'name_asc'>('size_desc');
  const [query, setQuery] = useState('');
  const [limit, setLimit] = useState(250);
  const [data, setData] = useState<ListAppsDto | null>(null);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    void transport
      .listApps({
        functionCategory: selectedFunction,
        installSource: sourceFilter,
        query: query.trim() || undefined,
        sortBy,
        offset: 0,
        limit,
      })
      .then((res) => {
        if (!cancelled) setData(res);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [transport, revision, selectedFunction, sourceFilter, sortBy, query, limit]);

  const meta = selectedFunction
    ? functionCategories.find((c) => c.id === selectedFunction)
    : null;
  const selectedAppId = selectedTarget?.kind === 'app' ? selectedTarget.appId : null;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%', minHeight: 0 }}>
      <div className="wa-pane-header">
        <div className="wa-pane-header-top">
          <div>
            <h2 className="wa-pane-title">
              {meta ? `功能领域 · ${meta.label}` : '全部已识别应用（按功能分类）'}
              {meta && (
                <button
                  type="button"
                  className="wa-btn wa-btn-sm wa-btn-subtle"
                  onClick={onClearFunction}
                >
                  查看全部领域
                </button>
              )}
            </h2>
            <div className="wa-pane-subtitle">
              {meta
                ? meta.description
                : '展示本机通过安装程序、商店、便携解压与 Git 克隆引入的全部软件及归属文件统计'}
            </div>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <input
              className="wa-input"
              style={{ width: 220 }}
              placeholder="筛选应用名、发行商或路径..."
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            {data && (
              <span className="wa-mono" style={{ fontSize: 12, color: 'var(--accent)', fontWeight: 600 }}>
                {data.totalMatched} 应用 · {formatBytes(data.totalBytes)}
              </span>
            )}
          </div>
        </div>

        <div className="wa-toolbar-row">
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
        {loading && !data ? (
          <div style={{ padding: 24, textAlign: 'center', color: 'var(--fg-muted)' }}>
            正在加载应用清单...
          </div>
        ) : !data || data.items.length === 0 ? (
          <div style={{ padding: 28, textAlign: 'center', color: 'var(--fg-muted)' }}>
            当前筛选条件下没有匹配的应用，试试清空搜索词或切换功能领域。
          </div>
        ) : (
          <>
            {data.items.map((app) => {
              const ratio = Math.min(100, Math.max(2, (app.displayBytes / data.maxItemBytes) * 100));
              return (
                <button
                  key={app.id}
                  type="button"
                  className={`wa-row-card ${selectedAppId === app.id ? 'is-selected' : ''}`}
                  onClick={() => onSelectTarget({ kind: 'app', appId: app.id })}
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
                      {app.functionOverridden && (
                        <span className="wa-badge is-ok">已手动归类</span>
                      )}
                      {app.missingInstallDir && (
                        <span className="wa-badge is-danger">目录已失效</span>
                      )}
                    </div>
                    <div className="wa-row-sub">
                      <span>{app.publisher || '未知发行商'}</span>
                      <span className="wa-mono">
                        {app.installLocation || app.executablePath || '仅注册表记录'}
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
