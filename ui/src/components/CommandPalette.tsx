import React, { useEffect, useMemo, useRef, useState } from 'react';
import type { WinAtlasTransport } from '../transport/types';
import type { ActiveViewId, AppListItemDto, OverviewDto } from '../types';
import { formatBytes } from '../utils/format';
import { usePresence } from '../utils/presence';
import { AppIcon } from './AppIcon';
import { IconSearch } from './Icons';

interface CommandPaletteProps {
  open: boolean;
  transport: WinAtlasTransport;
  revision: number;
  overview: OverviewDto | null;
  onClose: () => void;
  onSelectView: (view: ActiveViewId) => void;
  onStartScan: () => void;
  onOpenSettings: () => void;
  onSelectApp: (appId: string) => void;
  onGlobalSearch: (query: string) => void;
}

interface PaletteEntry {
  id: string;
  label: string;
  meta: string;
  kind: string;
  app?: AppListItemDto;
  run: () => void;
}

export const CommandPalette: React.FC<CommandPaletteProps> = ({
  open,
  transport,
  revision,
  overview,
  onClose,
  onSelectView,
  onStartScan,
  onOpenSettings,
  onSelectApp,
  onGlobalSearch,
}) => {
  const [query, setQuery] = useState('');
  const [selectedIdx, setSelectedIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const { mounted, dataState } = usePresence(open, 150);

  useEffect(() => {
    if (open) {
      setQuery('');
      setSelectedIdx(0);
      window.setTimeout(() => inputRef.current?.focus(), 10);
    }
  }, [open]);

  const entries = useMemo<PaletteEntry[]>(() => {
    const q = query.trim().toLowerCase();
    const baseActions: PaletteEntry[] = [
      {
        id: 'view-overview',
        label: '切换到：总览仪表盘',
        meta: 'Ctrl+1',
        kind: '视图',
        run: () => onSelectView('overview'),
      },
      {
        id: 'view-apps',
        label: '切换到：按功能分类应用',
        meta: 'Ctrl+2',
        kind: '视图',
        run: () => onSelectView('apps'),
      },
      {
        id: 'view-nonapp',
        label: '切换到：非应用文件分类',
        meta: 'Ctrl+3',
        kind: '视图',
        run: () => onSelectView('non_app'),
      },
      {
        id: 'view-files',
        label: '切换到：全部文件归属表',
        meta: 'Ctrl+4',
        kind: '视图',
        run: () => onSelectView('files'),
      },
      {
        id: 'view-tree',
        label: '切换到：全盘归属目录树',
        meta: 'Ctrl+5',
        kind: '视图',
        run: () => onSelectView('tree'),
      },
      {
        id: 'view-git',
        label: '切换到：Git 快照与范围',
        meta: 'Ctrl+6',
        kind: '视图',
        run: () => onSelectView('git'),
      },
      {
        id: 'act-scan',
        label: '立即重新扫描本机应用与全盘归属',
        meta: 'Ctrl+R',
        kind: '操作',
        run: () => onStartScan(),
      },
      {
        id: 'act-settings',
        label: '打开设置中心（主题、缩放、MCP 集成）',
        meta: 'Ctrl+,',
        kind: '操作',
        run: () => onOpenSettings(),
      },
    ];

    const appItems: PaletteEntry[] = (overview?.topApps ?? []).map((app: AppListItemDto) => ({
      id: `app-${app.id}`,
      label: app.name,
      meta: `${app.functionShortLabel} · ${formatBytes(app.displayBytes)}`,
      kind: '应用',
      app,
      run: () => onSelectApp(app.id),
    }));

    const combined = [...baseActions, ...appItems].filter(
      (item) =>
        !q ||
        item.label.toLowerCase().includes(q) ||
        item.meta.toLowerCase().includes(q) ||
        item.kind.toLowerCase().includes(q),
    );

    if (q) {
      combined.unshift({
        id: 'search-all-files',
        label: `在全部文件与全盘目录树中反查 “${query.trim()}”`,
        meta: '跳转归属表并高亮单文件命中',
        kind: '深搜',
        run: () => onGlobalSearch(query.trim()),
      });
    }

    return combined.slice(0, 14);
  }, [query, overview, onSelectView, onStartScan, onOpenSettings, onSelectApp, onGlobalSearch]);

  if (!mounted) return null;

  const safeIdx = Math.min(selectedIdx, Math.max(0, entries.length - 1));

  return (
    <div
      className="wa-modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="全局检索与命令面板"
      aria-hidden={dataState === 'exit' || undefined}
      data-state={dataState}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="wa-dialog-card" data-state={dataState} style={{ width: 'min(560px, 92vw)' }}>
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            padding: '10px 14px',
            borderBottom: '1px solid var(--border)',
            background: 'var(--bg-surface)',
          }}
        >
          <IconSearch size={14} />
          <input
            ref={inputRef}
            className="wa-input"
            style={{ flex: 1, border: 'none', background: 'transparent', padding: 0 }}
            placeholder="搜索视图、应用名称，或输入文件名（如 .pak / .exe）全盘反查..."
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setSelectedIdx(0);
            }}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                onClose();
              } else if (e.key === 'ArrowDown') {
                e.preventDefault();
                setSelectedIdx((i) => Math.min(entries.length - 1, i + 1));
              } else if (e.key === 'ArrowUp') {
                e.preventDefault();
                setSelectedIdx((i) => Math.max(0, i - 1));
              } else if (e.key === 'Enter' && entries[safeIdx]) {
                e.preventDefault();
                entries[safeIdx].run();
                onClose();
              }
            }}
          />
          <span className="wa-kbd">Esc</span>
        </div>

        <div className="wa-dialog-body" style={{ padding: 10, gap: 4 }}>
          {entries.length === 0 ? (
            <div style={{ padding: 16, textAlign: 'center', color: 'var(--fg-muted)' }}>
              没有匹配的命令或应用
            </div>
          ) : (
            entries.map((item, idx) => (
              <button
                key={item.id}
                type="button"
                className={`wa-row-card ${idx === safeIdx ? 'is-selected' : ''}`}
                style={{ padding: '7px 10px' }}
                onMouseEnter={() => setSelectedIdx(idx)}
                onClick={() => {
                  item.run();
                  onClose();
                }}
              >
                <div className="wa-row-top">
                  {item.app ? (
                    <AppIcon
                      transport={transport}
                      revision={revision}
                      appId={item.app.id}
                      name={item.app.name}
                      accentHex={item.app.accentHex}
                      size={18}
                    />
                  ) : (
                    <span className="wa-badge is-info">{item.kind}</span>
                  )}
                  <span className="wa-row-title" style={{ fontSize: 12.5 }}>
                    {item.label}
                  </span>
                </div>
                <span className="wa-mono" style={{ fontSize: 11, color: 'var(--fg-muted)' }}>
                  {item.meta}
                </span>
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
